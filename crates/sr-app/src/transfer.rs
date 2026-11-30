//! Link & Sync: right after linking, the phone can upload an encrypted archive of the chat
//! history for this device. Wait for it, download it, decrypt it with the ephemeral backup key
//! from the provisioning message, and save its messages into the presage store.
//!
//! Protocol (Signal-Desktop/Android/Server, libsignal v0.108.2):
//! - QR link carries `capabilities=backup5`; the phone then offers "Transfer message history".
//! - `GET /v1/devices/transfer_archive?timeout=N` (this device's credentials) answers 200 with
//!   `{"cdn": n, "key": "…"}` or `{"error": "RELINK_REQUESTED" | "CONTINUE_WITHOUT_UPLOAD"}`,
//!   204 on timeout.
//! - `https://cdn{n}.signal.org/attachments/{key}`: IV ‖ AES-CBC ‖ HMAC, gzip, varint frames.
//! - Keys: backupId = HKDF(eph, "20241024_SIGNAL_BACKUP_ID:" ‖ ACI); MessageBackupKey from both.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use futures::AsyncReadExt as _;
use libsignal_message_backup::frame::{FramesReader, VerifyHmac as _};
use libsignal_message_backup::key::MessageBackupKey;
use libsignal_message_backup::parse::VarintDelimitedReader;
use libsignal_message_backup::proto::backup as pb;
use presage::Manager;
use presage::libsignal_service::configuration::{Endpoint, ServiceCredentials, SignalServers};
use presage::libsignal_service::content::{Content, ContentBody, DataMessage, GroupContextV2, Metadata};
use presage::libsignal_service::prelude::Uuid;
use presage::libsignal_service::protocol::{DeviceId, ServiceId};
use presage::libsignal_service::push_service::{HttpAuthOverride, PushService};
use presage::manager::Registered;
use presage::proto::{AttachmentPointer, attachment_pointer::AttachmentIdentifier, data_message};
use presage::store::{ContentsStore as _, Thread};
use presage_store_sqlite::SqliteStore;
use protobuf::Message as _;

/// The QR link's query addition that makes the phone offer the transfer.
pub const LINK_CAPABILITIES: &str = "&capabilities=backup5";

pub struct Imported {
    pub messages: usize,
    pub chats: usize,
}

pub fn push_service(manager: &Manager<SqliteStore, Registered>) -> anyhow::Result<PushService> {
    let reg = manager.registration_data();
    let pn = &reg.phone_number;
    let e164: libsignal_core::E164 = format!("+{}{}", pn.code().value(), pn.national().value()).parse().map_err(|e| anyhow::anyhow!("{}", trf!("手机号：{e:?}", "Phone number: {e:?}")))?;
    // presage keeps the account password crate-private; it serializes with the rest.
    let json = serde_json::to_value(reg)?;
    let password = json.get("password").and_then(|p| p.as_str()).context("no account password")?.to_string();
    let creds = ServiceCredentials {
        aci: Some(reg.service_ids.aci),
        pni: Some(reg.service_ids.pni),
        phonenumber: e164,
        password: Some(password),
        device_id: Some(manager.device_id()),
    };
    Ok(PushService::new(SignalServers::Production, Some(creds), "presage-rs"))
}

/// Wait up to an hour for the phone's upload. `None`: the phone continues without one.
async fn wait_for_archive(push: &PushService, on_wait: &dyn Fn(Duration)) -> anyhow::Result<Option<(u32, String)>> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3600) {
        on_wait(started.elapsed());
        let resp = push
            .request(reqwest_get(), Endpoint::service("/v1/devices/transfer_archive?timeout=50"), HttpAuthOverride::NoOverride)?
            .send()
            .await?;
        match resp.status().as_u16() {
            204 => continue,
            200 => {
                let v: serde_json::Value = serde_json::from_slice(&resp.bytes().await?)?;
                if let (Some(cdn), Some(key)) = (v.get("cdn").and_then(|c| c.as_u64()), v.get("key").and_then(|k| k.as_str())) {
                    return Ok(Some((cdn as u32, key.to_string())));
                }
                match v.get("error").and_then(|e| e.as_str()) {
                    Some("CONTINUE_WITHOUT_UPLOAD") => return Ok(None),
                    Some(e) => anyhow::bail!("{}", trf!("手机端：{e}", "Phone: {e}")),
                    None => anyhow::bail!("{}", trf!("无法识别的回应：{v}", "Unrecognized response: {v}")),
                }
            }
            429 => tokio::time::sleep(Duration::from_secs(10)).await,
            s => bail!("transfer_archive HTTP {s}"),
        }
    }
    anyhow::bail!("{}", trf!("等了一小时也没收到历史包", "No history archive after an hour"))
}

pub(crate) fn reqwest_get() -> http::Method {
    http::Method::GET
}

async fn download(push: &mut PushService, cdn: u32, key: String) -> anyhow::Result<Vec<u8>> {
    let ptr = AttachmentPointer { cdn_number: Some(cdn), attachment_identifier: Some(AttachmentIdentifier::CdnKey(key)), ..Default::default() };
    let mut dl = push.get_attachment(&ptr).await?;
    let mut bytes = Vec::with_capacity(dl.content_length.unwrap_or(0) as usize);
    dl.stream.read_to_end(&mut bytes).await?;
    Ok(bytes)
}

enum Rec {
    Contact(Uuid),
    Group([u8; 32]),
    Me,
    Other,
}

/// Whole flow: wait, download, decrypt, import. `status` reports progress to the UI.
pub async fn run(manager: &Manager<SqliteStore, Registered>, eph: [u8; 32], status: &dyn Fn(String)) -> anyhow::Result<Option<Imported>> {
    let mut push = push_service(manager)?;
    status(tr!("等待手机打包历史消息…（手机上请保持 Signal 打开）", "Waiting for the phone to pack the history… (keep Signal open on the phone)").into());
    let Some((cdn, key)) = wait_for_archive(&push, &|t| {
        if t.as_secs() >= 60 {
            status(trf!("等待手机打包历史消息…已等 {} 分钟", "Waiting for the phone to pack the history… {} min so far", t.as_secs() / 60));
        }
    })
    .await?
    else {
        return Ok(None);
    };
    status(tr!("正在下载历史消息…", "Downloading the history…").into());
    let bytes = download(&mut push, cdn, key).await?;
    status(trf!("正在导入历史消息（{:.1} MB）…", "Importing the history ({:.1} MB)…", bytes.len() as f64 / 1_048_576.0));
    let imported = import(manager, eph, &bytes, status).await?;
    Ok(Some(imported))
}

async fn import(manager: &Manager<SqliteStore, Registered>, eph: [u8; 32], bytes: &[u8], status: &dyn Fn(String)) -> anyhow::Result<Imported> {
    let me = manager.registration_data().service_ids.aci;
    let parsed = parse(eph, me, manager.device_id(), bytes).await?;
    let total = parsed.items.len();
    for (i, (thread, content)) in parsed.items.into_iter().enumerate() {
        manager.store().save_message(&thread, content).await?;
        if i % 500 == 499 {
            status(trf!("正在导入历史消息…{}/{total}", "Importing the history… {}/{total}", i + 1));
        }
    }
    parsed.known.save();
    for rank in 1..=3u8 {
        let ts: Vec<u64> = parsed.receipts.iter().filter(|(_, r)| *r == rank).map(|(t, _)| *t).collect();
        crate::prefs::Receipts::raise(&ts, rank);
    }
    Ok(Imported { messages: parsed.messages, chats: parsed.chats })
}

struct Parsed {
    receipts: Vec<(u64, u8)>,
    items: Vec<(Thread, Content)>,
    messages: usize,
    chats: usize,
    known: crate::prefs::Known,
}

/// Whether a chat item puts its chat in the list. A group's: as Signal Desktop decides on
/// import (`shouldChatItemAffectChatListPresence`): not a name or safety number change, a new
/// number, a merge, an accepted request, members only leaving. A person's: only a message or
/// a call, since sr shows no other line there: a group member's chat holding only "X changed
/// their name" or "X joined Signal" would list empty.
fn lists_its_chat(item: &pb::ChatItem, group: bool) -> bool {
    use pb::chat_update_message::Update as U;
    use pb::group_change_chat_update::update::Update as G;
    use pb::simple_chat_update::Type as T;
    let Some(pb::chat_item::Item::UpdateMessage(u)) = &item.item else { return true };
    if !group {
        return matches!(u.update, Some(U::IndividualCall(_)));
    }
    match &u.update {
        Some(U::ProfileChange(_) | U::LearnedProfileChange(_) | U::SessionSwitchover(_) | U::ThreadMerge(_)) => false,
        Some(U::GroupChange(g)) => !g.updates.iter().all(|x| matches!(x.update, Some(G::GroupMemberLeftUpdate(_) | G::GroupV2MigrationUpdate(_)))),
        Some(U::SimpleUpdate(s)) => !matches!(s.type_.enum_value(), Ok(T::IDENTITY_UPDATE | T::IDENTITY_VERIFIED | T::IDENTITY_DEFAULT | T::CHANGE_NUMBER | T::MESSAGE_REQUEST_ACCEPTED | T::REPORTED_SPAM | T::UNKNOWN) | Err(_)),
        _ => true,
    }
}

/// Decrypt and read an archive into contents to store (messages and their reactions).
async fn parse(eph: [u8; 32], me: Uuid, my_device: DeviceId, bytes: &[u8]) -> anyhow::Result<Parsed> {
    // Link & Sync keys are version 1 (no forward-secrecy token).
    let backup_key = libsignal_account_keys::BackupKey::<1>(eph);
    let backup_id = backup_key.derive_backup_id(&libsignal_core::Aci::from(me));
    let mbk = MessageBackupKey::derive(&backup_key, &backup_id, None);
    let frames = FramesReader::new(&mbk, libsignal_message_backup::frame::CursorFactory::new(&bytes))
        .await
        .map_err(|e| anyhow::anyhow!("{}", trf!("解密历史包失败：{e:?}", "Couldn't decrypt the history archive: {e:?}")))?;
    let mut reader = VarintDelimitedReader::new(frames);
    let _info = reader.read_next().await?.context(tr!("空的历史包", "The history archive is empty"))?;

    let mut recipients: HashMap<u64, Rec> = HashMap::new();
    let mut known = crate::prefs::Known::load();
    let mut chats: HashMap<u64, u64> = HashMap::new();
    let mut count = 0usize;
    let mut items: Vec<(Thread, Content)> = Vec::new();
    let mut receipts: Vec<(u64, u8)> = Vec::new();
    let other_device = DeviceId::try_from(1u32).expect("device 1");

    while let Some(frame) = reader.read_next().await? {
        let frame = pb::Frame::parse_from_bytes(&frame)?;
        match frame.item {
            Some(pb::frame::Item::Recipient(r)) => {
                let rec = match r.destination {
                    Some(pb::recipient::Destination::Contact(c)) => {
                        let aci = c.aci.as_deref().and_then(|a| Uuid::from_slice(a).ok());
                        if let (Some(u), Some(name)) = (aci, contact_name(&c)) {
                            known.names.entry(u.to_string()).or_insert(name);
                        }
                        aci.map_or(Rec::Other, Rec::Contact)
                    }
                    Some(pb::recipient::Destination::Group(g)) => g.masterKey.as_slice().try_into().map_or(Rec::Other, Rec::Group),
                    Some(pb::recipient::Destination::Self_(_)) => Rec::Me,
                    _ => Rec::Other,
                };
                recipients.insert(r.id, rec);
            }
            Some(pb::frame::Item::Chat(c)) => {
                chats.insert(c.id, c.recipientId);
                let key = match recipients.get(&c.recipientId) {
                    Some(Rec::Contact(u)) => Some(crate::model::thread_key(&Thread::Contact(ServiceId::Aci((*u).into())))),
                    Some(Rec::Group(k)) => Some(crate::model::thread_key(&Thread::Group(*k))),
                    _ => None,
                };
                if let Some(key) = key
                    && !known.threads.contains(&key)
                {
                    known.threads.push(key);
                }
            }
            Some(pb::frame::Item::ChatItem(item)) => {
                let Some(thread) = chats.get(&item.chatId).and_then(|r| recipients.get(r)).and_then(|r| match r {
                    Rec::Contact(u) => Some(Thread::Contact(ServiceId::Aci((*u).into()))),
                    Rec::Group(k) => Some(Thread::Group(*k)),
                    Rec::Me => Some(Thread::Contact(ServiceId::Aci(me.into()))),
                    Rec::Other => None,
                }) else {
                    continue;
                };
                if lists_its_chat(&item, matches!(thread, Thread::Group(_))) {
                    let key = crate::model::thread_key(&thread);
                    let e = known.activity.entry(key).or_default();
                    *e = (*e).max(item.dateSent);
                }
                let author = match recipients.get(&item.authorId) {
                    Some(Rec::Contact(u)) => *u,
                    Some(Rec::Me) => me,
                    _ => continue,
                };
                let aci_of = |id: u64| match recipients.get(&id) {
                    Some(Rec::Contact(u)) => Some(*u),
                    Some(Rec::Me) => Some(me),
                    _ => None,
                };
                let outgoing = matches!(item.directionalDetails, Some(pb::chat_item::DirectionalDetails::Outgoing(_)));
                // How far our message got: the best state among its recipients.
                if let Some(pb::chat_item::DirectionalDetails::Outgoing(o)) = &item.directionalDetails {
                    use pb::send_status::DeliveryStatus as D;
                    let rank = o.sendStatus.iter().filter_map(|st| match &st.deliveryStatus {
                        Some(D::Read(_)) | Some(D::Viewed(_)) => Some(3u8),
                        Some(D::Delivered(_)) => Some(2),
                        Some(D::Sent(_)) => Some(1),
                        _ => None,
                    }).max();
                    if let Some(rank) = rank {
                        receipts.push((item.dateSent, rank));
                    }
                }
                let server_ts = match &item.directionalDetails {
                    Some(pb::chat_item::DirectionalDetails::Incoming(i)) => i.dateServerSent.unwrap_or(item.dateSent),
                    _ => item.dateSent,
                };
                let group_v2 = match &thread {
                    Thread::Group(k) => Some(GroupContextV2 { master_key: Some(k.to_vec()), revision: Some(0), ..Default::default() }),
                    _ => None,
                };
                let (dm, reactions) = match item.item {
                    Some(pb::chat_item::Item::StandardMessage(sm)) => {
                        let quote = sm.quote.as_ref().and_then(|q| {
                            let target = aci_of(q.authorId)?;
                            Some(data_message::Quote {
                                id: q.targetSentTimestamp,
                                author_aci: Some(target.to_string()),
                                author_aci_binary: Some(target.as_bytes().to_vec()),
                                text: q.text.as_ref().map(|t| t.body.clone()).filter(|t| !t.is_empty()),
                                attachments: q.attachments.iter().map(|a| data_message::quote::QuotedAttachment {
                                    content_type: a.contentType.clone(),
                                    file_name: a.fileName.clone(),
                                    thumbnail: a.thumbnail.as_ref().and_then(|t| t.pointer.as_ref()).and_then(pointer),
                                }).collect(),
                                r#type: Some(data_message::quote::Type::Normal as i32),
                                ..Default::default()
                            })
                        });
                        let dm = DataMessage {
                            body: sm.text.as_ref().map(|t| t.body.clone()).filter(|b| !b.is_empty()),
                            attachments: sm.attachments.iter().filter_map(|a| a.pointer.as_ref().and_then(pointer)).collect(),
                            quote,
                            preview: sm.linkPreview.iter().map(|lp| presage::proto::Preview {
                                url: Some(lp.url.clone()),
                                title: lp.title.clone(),
                                image: lp.image.as_ref().and_then(pointer),
                                description: lp.description.clone(),
                                date: lp.date,
                            }).collect(),
                            ..Default::default()
                        };
                        (dm, sm.reactions.clone())
                    }
                    Some(pb::chat_item::Item::StickerMessage(st)) => {
                        let Some(s) = st.sticker.as_ref() else { continue };
                        let dm = DataMessage {
                            sticker: Some(data_message::Sticker {
                                pack_id: Some(s.packId.clone()),
                                pack_key: Some(s.packKey.clone()),
                                sticker_id: Some(s.stickerId),
                                data: s.data.as_ref().and_then(pointer),
                                emoji: s.emoji.clone(),
                            }),
                            ..Default::default()
                        };
                        (dm, st.reactions.clone())
                    }
                    _ => continue,
                };
                let destination = match &thread {
                    Thread::Contact(id) if outgoing => *id,
                    _ => ServiceId::Aci(me.into()),
                };
                let content = |sender: Uuid, ts: u64, body: DataMessage| Content {
                    metadata: Metadata {
                        sender: ServiceId::Aci(sender.into()),
                        destination,
                        sender_device: if sender == me { my_device } else { other_device },
                        pni_verified: None,
                        client_timestamp: chrono::DateTime::from_timestamp_millis(ts as i64).unwrap_or_default(),
                        server_timestamp: chrono::DateTime::from_timestamp_millis(server_ts as i64).unwrap_or_default(),
                        needs_receipt: false,
                        unidentified_sender: false,
                        was_plaintext: false,
                        server_guid: None,
                    },
                    body: ContentBody::DataMessage(body),
                };
                let ts = item.dateSent;
                let message = DataMessage { timestamp: Some(ts), group_v2: group_v2.clone(), ..dm };
                items.push((thread.clone(), content(author, ts, message)));
                count += 1;
                for r in reactions {
                    let Some(reactor) = aci_of(r.authorId) else { continue };
                    let reaction = DataMessage {
                        timestamp: Some(r.sentTimestamp),
                        group_v2: group_v2.clone(),
                        reaction: Some(data_message::Reaction {
                            emoji: Some(r.emoji.clone()),
                            remove: Some(false),
                            target_author_aci: Some(author.to_string()),
                            target_author_aci_binary: Some(author.as_bytes().to_vec()),
                            target_sent_timestamp: Some(ts),
                        }),
                        ..Default::default()
                    };
                    items.push((thread.clone(), content(reactor, r.sentTimestamp, reaction)));
                }
            }
            _ => {}
        }
    }
    reader.into_inner().verify_hmac().await.map_err(|e| anyhow::anyhow!("{}", trf!("历史包校验失败：{e:?}", "The history archive failed verification: {e:?}")))?;
    known.activity_by_rule = true;
    Ok(Parsed { items, messages: count, chats: chats.len(), known, receipts })
}

/// The best display name a backup gives a contact.
fn contact_name(c: &pb::Contact) -> Option<String> {
    let join = |a: &str, b: &str| format!("{a} {b}").trim().to_string();
    let candidates = [
        c.nickname.as_ref().map(|n| join(&n.given, &n.family)),
        Some(join(&c.systemGivenName, &c.systemFamilyName)),
        Some(join(c.profileGivenName.as_deref().unwrap_or(""), c.profileFamilyName.as_deref().unwrap_or(""))),
        c.e164.map(|n| format!("+{n}")),
    ];
    candidates.into_iter().flatten().find(|n| !n.is_empty())
}

/// A backup FilePointer as a normal attachment pointer (transit tier), when downloadable.
fn pointer(fp: &pb::FilePointer) -> Option<AttachmentPointer> {
    let li = fp.locatorInfo.as_ref()?;
    let key = li.transitCdnKey.clone()?;
    let digest = match &li.integrityCheck {
        Some(pb::file_pointer::locator_info::IntegrityCheck::EncryptedDigest(d)) => Some(d.clone()),
        _ => None,
    };
    Some(AttachmentPointer {
        cdn_number: li.transitCdnNumber,
        attachment_identifier: Some(AttachmentIdentifier::CdnKey(key)),
        key: Some(li.key.clone()),
        digest,
        size: Some(li.size),
        content_type: fp.contentType.clone(),
        file_name: fp.fileName.clone(),
        width: fp.width,
        height: fp.height,
        caption: fp.caption.clone(),
        blur_hash: fp.blurHash.clone(),
        incremental_mac: fp.incrementalMac.clone(),
        upload_timestamp: li.transitTierUploadTimestamp,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// libsignal's legacy-format vector (no header, no forward-secrecy token) is the Link & Sync
    /// format; its backup key stands in for the ephemeral key.
    #[tokio::test]
    async fn decrypts_and_reads_libsignal_legacy_vector() {
        let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join(".cargo/git/checkouts/libsignal-2a193a9867decbc4/956e1ca/rust/message-backup/tests/res/test-cases/valid-encrypted");
        let Ok(bytes) = std::fs::read(dir.join("legacy-account.binproto.encrypted")) else {
            eprintln!("vector not found, skipping");
            return;
        };
        let aep = "m".repeat(64);
        let key = libsignal_account_keys::BackupKey::derive_from_account_entropy_pool(&aep.parse().unwrap());
        let me = Uuid::from_bytes([0x11; 16]);
        let parsed = parse(key.0, me, DeviceId::try_from(2u32).unwrap(), &bytes).await.expect("decrypts and parses");
        eprintln!("chats {} messages {} items {}", parsed.chats, parsed.messages, parsed.items.len());
        assert!(parsed.chats > 0);
        let mut wrong = key.0;
        wrong[0] ^= 1;
        assert!(parse(wrong, me, DeviceId::try_from(2u32).unwrap(), &bytes).await.is_err(), "a wrong key fails the HMAC");
    }

    fn update(u: pb::chat_update_message::Update) -> pb::ChatItem {
        let mut m = pb::ChatUpdateMessage::new();
        m.update = Some(u);
        let mut item = pb::ChatItem::new();
        item.item = Some(pb::chat_item::Item::UpdateMessage(m));
        item
    }

    fn simple(t: pb::simple_chat_update::Type) -> pb::ChatItem {
        let mut s = pb::SimpleChatUpdate::new();
        s.type_ = t.into();
        update(pb::chat_update_message::Update::SimpleUpdate(s))
    }

    /// A person's chat lists by a message or a call only; a group's by Signal Desktop's rule
    /// (not a name or safety number change; joining Signal does).
    #[test]
    fn only_what_signal_lists_by_lists_a_chat() {
        use pb::simple_chat_update::Type as T;
        let mut message = pb::ChatItem::new();
        message.item = Some(pb::chat_item::Item::StandardMessage(pb::StandardMessage::new()));
        let call = update(pb::chat_update_message::Update::IndividualCall(pb::IndividualCall::new()));
        let renamed = update(pb::chat_update_message::Update::ProfileChange(pb::ProfileChangeChatUpdate::new()));
        for group in [false, true] {
            assert!(lists_its_chat(&message, group) && lists_its_chat(&call, group));
            assert!(!lists_its_chat(&renamed, group));
            for t in [T::IDENTITY_UPDATE, T::IDENTITY_VERIFIED, T::CHANGE_NUMBER, T::MESSAGE_REQUEST_ACCEPTED] {
                assert!(!lists_its_chat(&simple(t), group), "{t:?}");
            }
        }
        assert!(lists_its_chat(&simple(T::JOINED_SIGNAL), true));
        assert!(!lists_its_chat(&simple(T::JOINED_SIGNAL), false), "a person's chat would list empty");
    }
}

/// Download and decrypt an attachment that has no ciphertext digest (history-transfer pointers
/// carry a plaintext hash instead), which presage's `get_attachment` refuses. The attachment
/// cipher's own HMAC still authenticates the bytes.
pub async fn download_attachment(manager: &Manager<SqliteStore, Registered>, ptr: &AttachmentPointer) -> anyhow::Result<Vec<u8>> {
    let mut push = push_service(manager)?;
    let mut dl = push.get_attachment(ptr).await.map_err(|e| {
        let e = e.to_string();
        if e.contains("404") || e.to_lowercase().contains("not found") {
            anyhow::anyhow!("{}", trf!("附件已过期（服务器只保留一段时间）", "Attachment expired (the server keeps them only for a while)"))
        } else {
            anyhow::anyhow!(e)
        }
    })?;
    let mut bytes = Vec::with_capacity(ptr.size.unwrap_or(0) as usize);
    dl.stream.read_to_end(&mut bytes).await?;
    let key: [u8; 64] = ptr.key.as_deref().unwrap_or_default().try_into().map_err(|_| anyhow::anyhow!("{}", trf!("附件密钥无效", "Invalid attachment key")))?;
    presage::libsignal_service::attachment_cipher::decrypt_in_place(key, &mut bytes).map_err(|e| anyhow::anyhow!("{}", trf!("附件解密失败：{e:?}", "Couldn't decrypt the attachment: {e:?}")))?;
    if let Some(len) = ptr.size.map(|l| l as usize)
        && len < bytes.len()
    {
        bytes.truncate(len);
    }
    Ok(bytes)
}
