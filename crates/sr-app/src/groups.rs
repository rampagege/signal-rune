//! Group changes made here, as Signal's apps make them: a change at the group's next revision,
//! signed by the groups server, saved to our copy of the group, then handed to the other
//! members so their apps update at once. Also creating a group.
//!
//! presage keeps its groups manager to itself, so these build one with our own push service.
//! Adding someone takes their profile key credential, fetched over REST (a second identified
//! websocket would displace the one receiving messages).

use anyhow::Context as _;
use presage::Manager;
use presage::libsignal_service::configuration::{ServiceConfiguration, SignalServers};
use presage::libsignal_service::groups_v2::{AccessRequired, Group, GroupMemberCandidate, GroupOperations, GroupsManager, InMemoryCredentialsCache, Role};
use presage::libsignal_service::prelude::{ProtobufMessage as _, Uuid};
use presage::libsignal_service::protocol::{Aci, ServiceId};
use presage::libsignal_service::push_service::{HttpAuthOverride, PushService};
use presage::libsignal_service::websocket::Unidentified;
use presage::libsignal_service::zkgroup::groups::{GroupMasterKey, GroupSecretParams};
use presage::libsignal_service::zkgroup::profiles::{ExpiringProfileKeyCredential, ProfileKey};
use presage::manager::Registered;
use presage::proto::{DataMessage, GroupContextV2, group_change};
use presage::store::{ContentsStore as _, Thread};
use presage_store_sqlite::SqliteStore;

/// What to change.
#[derive(Clone, Debug)]
pub enum Change {
    Title(String),
    Description(String),
    /// A JPEG to use as the group's photo.
    Avatar(Vec<u8>),
    Timer(u32),
    Admin { aci: String, admin: bool },
    Remove(String),
    Add(Vec<String>),
    /// Invite link on (anyone with it joins, or asks an admin when `approval`) or off.
    Link { on: bool, approval: bool },
    ResetLink,
}

fn server_params() -> presage::libsignal_service::zkgroup::ServerPublicParams {
    let cfg: ServiceConfiguration = SignalServers::Production.into();
    cfg.zkgroup_server_public_params
}

async fn groups_manager(manager: &Manager<SqliteStore, Registered>) -> anyhow::Result<GroupsManager<InMemoryCredentialsCache>> {
    let push = crate::transfer::push_service(manager)?;
    let mut anonymous = PushService::new(SignalServers::Production, None, "presage-rs");
    let ws = anonymous.ws::<Unidentified>("/v1/websocket/", "/v1/keepalive", &[], None).await?;
    Ok(GroupsManager::new(manager.registration_data().service_ids.clone(), push, ws, InMemoryCredentialsCache::default(), server_params()))
}

/// Someone's profile key credential (needed to add them), over REST.
async fn credential(push: &mut PushService, aci: Aci, key: ProfileKey) -> anyhow::Result<ExpiringProfileKeyCredential> {
    use rand::RngCore as _;
    #[derive(serde::Deserialize)]
    struct Answer {
        credential: Option<String>,
    }
    let params = server_params();
    let mut randomness = [0u8; 32];
    rand::rng().fill_bytes(&mut randomness);
    let context = params.create_profile_key_credential_request_context(randomness, aci, key);
    let request = hex::encode(bincode::serialize(&context.get_request())?);
    let version = bincode::serialize(&key.get_profile_key_version(aci))?;
    let version = std::str::from_utf8(&version)?.to_string();
    let path = format!("/v1/profile/{}/{version}/{request}?credentialType=expiringProfileKey", aci.service_id_string());
    let answer: Answer = push
        .request(http::Method::GET, presage::libsignal_service::configuration::Endpoint::service(path), HttpAuthOverride::NoOverride)?
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(answer.credential.context(tr!("没有拿到对方的资料凭证", "Got no profile credential for them"))?)?;
    let response: presage::libsignal_service::zkgroup::profiles::ExpiringProfileKeyCredentialResponse =
        presage::libsignal_service::zkgroup::deserialize(&bytes).map_err(|_| anyhow::anyhow!("{}", trf!("资料凭证格式不对", "Malformed profile credential")))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    params
        .receive_expiring_profile_key_credential(&context, &response, presage::libsignal_service::zkgroup::Timestamp::from_epoch_seconds(now))
        .map_err(|_| anyhow::anyhow!("{}", trf!("资料凭证无效", "Invalid profile credential")))
}

async fn profile_key(manager: &Manager<SqliteStore, Registered>, uuid: Uuid) -> Option<ProfileKey> {
    use presage::store::ContentsStore as _;
    manager.store().profile_key(&ServiceId::Aci(uuid.into())).await.ok().flatten()
}

/// Make a change to a group; returns the group as it now is.
pub async fn change(manager: &mut Manager<SqliteStore, Registered>, master: [u8; 32], what: Change) -> anyhow::Result<Group> {
    let me = manager.registration_data().service_ids.aci();
    let mut groups = groups_manager(manager).await?;
    let mut rng = rand::rng();
    let ops = GroupOperations::new(GroupSecretParams::derive_from_master_key(GroupMasterKey::new(master)));
    let decode = |e: presage::libsignal_service::groups_v2::GroupDecodingError| anyhow::anyhow!("{e:?}");
    let group = ops.decrypt_group(groups.fetch_encrypted_group(&mut rng, &master).await?).map_err(decode)?;
    let version = group.version + 1;
    let mut actions = group_change::Actions { version, ..Default::default() };
    let parse = |aci: &str| -> anyhow::Result<Aci> { Ok(Aci::from(aci.parse::<Uuid>()?)) };
    match what {
        Change::Title(t) => actions.modify_title = Some(ops.build_modify_title_action(t.trim(), &mut rng)),
        Change::Description(d) => actions.modify_description = Some(ops.build_modify_description_action(d.trim(), &mut rng)),
        Change::Avatar(jpeg) => {
            let key = groups.upload_avatar(&mut rng, &master, &jpeg).await?;
            actions.modify_avatar = Some(ops.build_modify_avatar_action(key));
        }
        Change::Timer(secs) => actions.modify_disappearing_message_timer = Some(ops.build_modify_disappearing_messages_timer_action(secs, &mut rng)),
        Change::Admin { aci, admin } => {
            actions.modify_member_roles.push(ops.build_modify_member_role_action(parse(&aci)?, if admin { Role::Administrator } else { Role::Default }).map_err(decode)?);
        }
        Change::Remove(aci) => actions.delete_members.push(ops.build_remove_member_action(parse(&aci)?).map_err(decode)?),
        Change::Add(list) => {
            let mut push = crate::transfer::push_service(manager)?;
            for aci in list {
                let uuid: Uuid = aci.parse()?;
                let who = Aci::from(uuid);
                if group.members.iter().any(|m| m.aci == who) {
                    continue;
                }
                // With their profile key they join at once; without it, an invite.
                match profile_key(manager, uuid).await {
                    Some(key) => {
                        let cred = credential(&mut push, who, key).await?;
                        actions.add_members.push(ops.build_add_member_action_with_credential(&cred, Role::Default, &server_params()));
                    }
                    None => actions.add_members_pending_profile_key.push(ops.build_add_pending_member_action(ServiceId::Aci(who), me, Role::Default).map_err(decode)?),
                }
            }
        }
        Change::Link { on, approval } => {
            let access = if !on {
                AccessRequired::Unsatisfiable
            } else if approval {
                AccessRequired::Administrator
            } else {
                AccessRequired::Any
            };
            actions.modify_add_from_invite_link_access = Some(ops.build_modify_invite_link_access_action(access));
            if on && group.invite_link_password.is_empty() {
                actions.modify_invite_link_password = Some(ops.build_modify_invite_link_password_action(new_password()));
            }
        }
        Change::ResetLink => actions.modify_invite_link_password = Some(ops.build_modify_invite_link_password_action(new_password())),
    }
    let signed = groups.modify_group(&mut rng, &master, actions).await?;
    let fresh = ops.decrypt_group(groups.fetch_encrypted_group(&mut rng, &master).await?).map_err(decode)?;
    let _ = manager.store().save_group(master, fresh.clone()).await;
    tell_members(manager, master, &group, &fresh, Some(signed.encode_to_vec())).await;
    Ok(fresh)
}

fn new_password() -> Vec<u8> {
    use rand::RngCore as _;
    let mut p = vec![0u8; 16];
    rand::rng().fill_bytes(&mut p);
    p
}

/// Hand a change (or a new group) to everyone in it before and after, one by one; presage files
/// a copy of each in its 1:1 chat, and those copies go.
async fn tell_members(manager: &mut Manager<SqliteStore, Registered>, master: [u8; 32], before: &Group, after: &Group, change: Option<Vec<u8>>) {
    let me = manager.registration_data().service_ids.aci();
    let ts = crate::model::now_millis();
    let message = DataMessage {
        group_v2: Some(GroupContextV2 { master_key: Some(master.to_vec()), revision: Some(after.version), group_change: change }),
        timestamp: Some(ts),
        ..Default::default()
    };
    let mut people: Vec<Aci> = before.members.iter().chain(after.members.iter()).map(|m| m.aci).filter(|a| *a != me).collect();
    people.sort_by_key(|a| a.service_id_string());
    people.dedup();
    for aci in people {
        let to = ServiceId::Aci(aci);
        let _ = manager.send_message(to, message.clone(), ts).await;
        let mut store = manager.store().clone();
        let _ = store.delete_message(&Thread::Contact(to), ts).await;
    }
}

/// Create a group with these people (by ACI); returns its master key.
pub async fn create(manager: &mut Manager<SqliteStore, Registered>, title: &str, people: &[String]) -> anyhow::Result<[u8; 32]> {
    use rand::RngCore as _;
    let reg = manager.registration_data();
    let me = reg.service_ids.aci();
    let my_key = reg.profile_key();
    let mut groups = groups_manager(manager).await?;
    let mut push = crate::transfer::push_service(manager)?;
    let mut rng = rand::rng();
    let mut master = [0u8; 32];
    rng.fill_bytes(&mut master);
    let mine = credential(&mut push, me, my_key).await?;
    let mut candidates = Vec::new();
    for aci in people {
        let uuid: Uuid = aci.parse()?;
        let who = Aci::from(uuid);
        let cred = match profile_key(manager, uuid).await {
            Some(key) => credential(&mut push, who, key).await.ok(),
            None => None,
        };
        candidates.push(GroupMemberCandidate { service_id: ServiceId::Aci(who), credential: cred });
    }
    let ops = GroupOperations::new(GroupSecretParams::derive_from_master_key(GroupMasterKey::new(master)));
    let group = ops
        .encrypt_group_with_credentials(title.trim(), None, None, None, &mine, &candidates, &server_params(), String::new(), &mut rng)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    groups.create_group(&mut rng, &master, group).await?;
    let fresh = ops.decrypt_group(groups.fetch_encrypted_group(&mut rng, &master).await?).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let _ = manager.store().save_group(master, fresh.clone()).await;
    tell_members(manager, master, &fresh, &fresh, None).await;
    Ok(master)
}

/// A group's invite link, when it's on.
pub fn invite_link(master: [u8; 32], password: &[u8], access: &AccessRequired) -> Option<String> {
    if password.is_empty() || !matches!(access, AccessRequired::Any | AccessRequired::Administrator) {
        return None;
    }
    Some(presage::libsignal_service::groups_v2::GroupInviteLink { master_key: master, password: password.to_vec() }.to_url())
}

/// A photo, as a group or profile avatar wants it: the centre square, at most `side` px, as JPEG.
pub fn square_jpeg(img: &image::DynamicImage, side: u32) -> Option<Vec<u8>> {
    let (w, h) = (img.width(), img.height());
    let s = w.min(h);
    let square = img.crop_imm((w - s) / 2, (h - s) / 2, s, s);
    let small = if s > side { square.resize_exact(side, side, image::imageops::FilterType::Lanczos3) } else { square };
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&small.to_rgb8()).ok()?;
    Some(out.into_inner())
}

/// An image file, whatever macOS can open: HEIC (iPhone photos) goes through `sips` first.
pub fn open_image(path: &std::path::Path) -> Option<image::DynamicImage> {
    if let Some(img) = std::fs::read(path).ok().and_then(|b| image::load_from_memory(&b).ok()) {
        return Some(img);
    }
    let out = std::env::temp_dir().join(format!("sr-avatar-{}.jpg", crate::model::now_millis()));
    let ok = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "jpeg"]).arg(path).arg("--out").arg(&out).output().is_ok_and(|o| o.status.success());
    let img = ok.then(|| std::fs::read(&out).ok().and_then(|b| image::load_from_memory(&b).ok())).flatten();
    let _ = std::fs::remove_file(&out);
    img
}

/// A group photo: up to 512 px square.
pub fn avatar_jpeg(path: &std::path::Path) -> Option<Vec<u8>> {
    square_jpeg(&open_image(path)?, 512)
}

#[cfg(test)]
mod tests {
    /// An iPhone-style HEIC opens (through sips) and comes out as a square JPEG.
    #[test]
    fn heic_becomes_a_square_jpeg() {
        let dir = std::env::temp_dir().join(format!("sr-heic-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let heic = dir.join("photo.heic");
        let png = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/demo-photo.png");
        let made = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "heic", png, "--out"]).arg(&heic).output().unwrap();
        assert!(made.status.success());
        let img = super::open_image(&heic).expect("opens");
        let jpeg = super::square_jpeg(&img, 64).expect("encodes");
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!(back.width(), back.height());
        assert!(back.width() <= 64);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
