//! The presage side: one OS thread with a current-thread tokio runtime (presage's futures are
//! `!Send`). The UI sends `Cmd`s; the backend answers with `Event`s and wakes the window.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use anyhow::Context as _;
use futures::channel::oneshot;
use futures::{StreamExt, future, pin_mut};
use presage::Manager;
use presage::libsignal_service::configuration::SignalServers;
use presage::libsignal_service::content::DataMessage;
use presage::libsignal_service::protocol::ServiceId;
use presage::manager::Registered;
use presage::model::identity::OnNewIdentity;
use presage::model::messages::Received;
use presage::store::{ContentsStore as _, MessagesQueryParams, StateStore as _, Thread};
use crate::store::AppStore;
use rune::Waker;
use tokio::sync::mpsc as tmpsc;

use crate::model::{self, ContactRow, Msg, Names, Status, ThreadRow, thread_key};

/// Stored contents to read per thread at first (receipts and reactions are stored too), and
/// the messages an open chat should have when the thread holds that many (`read_enough`).
const HISTORY: u64 = 1500;
const HISTORY_MESSAGES: usize = 300;

pub enum Cmd {
    Unlock { passphrase: String, remember: bool },
    Link,
    OpenThread(String),
    /// `text` as sent (mentions as U+FFFC), with its styles and mentions.
    /// `ts`: the message's time; a send tried again keeps its first one, so whoever got it
    /// already sees it once (Signal knows a message by its sender and time).
    Send { thread: String, local_id: String, text: String, ranges: Vec<model::WireRange>, quote: Option<model::Quote>, ts: Option<u64> },
    React { thread: String, emoji: String, remove: bool, target_aci: String, target_ts: u64 },
    /// Send files (with `text` as the message body, may be empty).
    /// `kind`: plain files, one recorded voice message (AAC in MP4, flagged as a voice note),
    /// or one GIF (MP4, flagged as a GIF).
    SendFiles { thread: String, local_id: String, paths: Vec<PathBuf>, text: String, kind: model::SendKind, ts: Option<u64> },
    /// GIF search (trending without a query); answered with `Event::Gifs`.
    Gifs { seq: u64, query: Option<String>, offset: u32 },
    /// A file from Giphy's CDN; answered with `Event::GifBytes` under the same key.
    GifFetch { key: String, url: String },
    /// A call is starting: ask Signal for its relay servers; answered with `Event::CallRelays`.
    CallPrepare,
    /// Send a call's signaling to `to` (an ACI): to one of their devices, or all.
    CallSend { to: String, to_device: Option<u32>, call_id: u64, signal: crate::call::Signal },
    /// A call is over: its line in the chat, and in our other devices' call logs.
    CallLog(crate::call::Record),
    /// Download an attachment; answered with `Event::Fetched`.
    Fetch { key: String, pointer: Box<presage::proto::AttachmentPointer> },
    /// Download an attachment into the disk cache if it isn't there, without an answer: a
    /// chat's attachments are kept before the server drops them, but stay out of memory until
    /// a row shows them (then `Fetch` reads the cache).
    Prefetch { key: String, pointer: Box<presage::proto::AttachmentPointer> },
    ForgetPassphrase,
    /// Check a passphrase against the store (app lock); answered with `Event::Verified`.
    Verify(String),
    /// Verify, then keep the passphrase in the Keychain; answered with `Event::Keychain`.
    SavePassphrase(String),
    /// Remove this device from the account; the store is archived at next launch.
    UnlinkAndQuit,
    /// The same, then relaunch to link again (with history transfer).
    UnlinkAndRelink,
    /// Unlinking failed: archive the store and relink on this Mac without telling the server.
    RelinkHere,
    /// We read these incoming messages (sender ACI, sent timestamp): read receipts (if enabled)
    /// and a read sync to our other devices.
    /// `receipts`: false for a message request (no read receipts before accepting).
    MarkRead { entries: Vec<(String, u64)>, receipts: bool },
    /// Answer a message request: accept (share our profile), or delete.
    AnswerRequest { thread: String, accept: bool },
    /// Typing started/stopped in a thread (sent only if typing indicators are on).
    Typing { thread: String, started: bool },
    SetPrivacy { read_receipts: bool, typing: bool },
    /// Connect again now (the notice's "点击以进行重连"), not after the rest of the wait.
    Reconnect,
    /// Fill the sticker picker: installed packs and packs met in chats.
    LoadStickers,
    /// One pack for its preview (a sticker in a chat was clicked): answered with
    /// `Event::StickerPack`, then its stickers' images not in `held`.
    StickerPack { id: String, key: String, held: Vec<String> },
    /// Install a pack (`true`) or remove it, here and, by a sync message, on the account's
    /// other devices (as Signal's "添加表情" and "移除" do); answered by `Event::PackInstalled`.
    InstallPack { id: String, key: String, install: bool },
    /// A conversation's details page; answered with `Event::Details`.
    Details(String),
    /// Send a data message to a chat as it is (a vote, a poll's end, a pin); `what` names it in
    /// a failure notice.
    SendData { thread: String, message: Box<DataMessage>, what: String },
    /// Drop attachments from the encrypted cache (a view-once message, once seen).
    ForgetAttachments(Vec<String>),
    /// Tell our other devices we opened a view-once message (sender ACI, sent time).
    ViewOnceOpened { sender: String, ts: u64 },
    /// Change a group (name, photo, timer, members, roles, invite link).
    GroupChange { thread: String, change: crate::groups::Change },
    /// Create a group with these people (ACIs).
    CreateGroup { title: String, members: Vec<String> },
    /// Leave a group (Signal asks the only admin to hand over first).
    LeaveGroup(String),
    /// Block or unblock a contact or group (on the phone too, through a blocked-list sync).
    SetBlocked { thread: String, blocked: bool },
    /// Find messages containing `query`, in one chat or all; answered with `Event::SearchHits`
    /// (a newer search cancels an older one).
    Search { seq: u64, query: String, thread: Option<String> },
    /// Find someone by username or phone number; answered with `Event::Found`.
    Find(model::FindBy),
    /// A new profile photo (a square JPEG), or none.
    SetAvatar(Option<Vec<u8>>),
    /// Our profile (name, about); answered with `Event::MyProfile`.
    LoadProfile,
    /// The chat list again (its previews follow the interface language).
    RefreshThreads,
    /// Change our name and about (the avatar stays); the phone is told to refetch.
    SaveProfile { given: String, family: String, about: String, emoji: String },
    /// Delete a chat's messages and their cached attachments from this device.
    DeleteThread(String),
    /// A group's members, for @mentions and their labels; answered with `Event::Members`.
    Members(String),
    /// A chat's whole history (to reach an old search result).
    OpenThreadFull(String),
    /// Replace the text of our message sent at `target`.
    /// An edit of our message sent at `target`: its new words, with Signal's ranges.
    Edit { thread: String, target: u64, text: String, ranges: Vec<model::WireRange> },
    /// Delete our message sent at `target` for everyone.
    DeleteForEveryone { thread: String, target: u64 },
    /// Delete messages here only.
    DeleteLocal { thread: String, items: Vec<(u64, Vec<String>)> },
    /// Set a 1:1 chat's disappearing-message timer (seconds, 0 off).
    SetTimer { thread: String, secs: u32 },
    /// These disappearing messages ran out: delete them and their cached attachments.
    DeleteExpired { thread: String, items: Vec<(u64, Vec<String>)> },
    SendSticker { thread: String, local_id: String, sticker: model::StickerRef, ts: Option<u64> },
    /// An agent reads a chat's newest `limit` messages; answered with `Event::AgentRead`.
    AgentRead { req: u64, thread: String, limit: usize },
    /// An agent searches these chats; answered with `Event::AgentHits`.
    AgentSearch { req: u64, query: String, threads: Vec<String> },
}

pub enum Event {
    /// `new`: no store yet, so the passphrase entered now creates it.
    NeedPassphrase { error: Option<String>, new: bool },
    NeedLink,
    LinkUrl(String),
    /// Linked; a history transfer may follow (progress in `Status`).
    Linked,
    Ready { threads: Vec<ThreadRow> },
    Threads(Vec<ThreadRow>),
    /// Offline queue drained (`QueueEmpty`): everything that arrived while catching up, in one
    /// settled update so the list, open chat and notifications stay calm during catch-up.
    Synced {
        threads: Vec<ThreadRow>,
        touched: std::collections::HashSet<String>,
        incoming_ts: HashMap<String, Vec<u64>>,
        read_up_to: HashMap<String, u64>,
        receipts: HashMap<u64, u8>,
        viewed_once: Vec<String>,
        requests: Vec<(String, bool)>,
    },
    History { thread: String, msgs: Vec<Msg> },
    Incoming { thread: ThreadRow, msg: Msg },
    Reaction { thread: String, react: model::React },
    /// Receipts for our messages sent at these timestamps.
    Receipt { status: Status, timestamps: Vec<u64> },
    Contacts(Vec<ContactRow>),
    /// Who a `Cmd::Find` found: their chat key and the name to show, or why not.
    Found(Result<(String, String), String>),
    Fetched { key: String, result: Result<Vec<u8>, String> },
    Account { device_id: u32, number: String, aci: String },
    /// Whether the Keychain holds the passphrase now, with an error to show.
    /// `quiet`: the start-up check (no note in Settings; only an action's outcome gets one).
    Keychain { saved: bool, error: Option<String>, quiet: bool },
    Verified(bool),
    Unlinked(Result<(), String>),
    /// The server refused this device (another phone took the account, or the phone removed
    /// it): it has to be linked again. Not reconnecting.
    Deauthorized,
    /// Unlinked for a fresh link: restart the app.
    Relaunch,
    Typing { thread: String, name: String, aci: String, started: bool },
    /// Our other device read the thread up to this sent timestamp.
    ReadUpTo { thread: String, ts: u64 },
    Privacy { read_receipts: bool, typing: bool },
    /// A profile or group avatar for a thread key (`me` for our own).
    Avatar { key: String, bytes: Vec<u8> },
    /// A person's donor badge (thread key `c:<aci>`): name, and Signal's SVG for dark and
    /// light themes.
    Badge { key: String, name: String, dark: Vec<u8>, light: Vec<u8> },
    /// That person no longer shows a badge.
    NoBadge(String),
    /// The whole delivery-state index (sent timestamp → 1 sent, 2 delivered, 3 read).
    ReceiptIndex(HashMap<u64, u8>),
    /// A message was edited: thread, its sent time, author, new body and ranges.
    Edited { thread: String, ts: u64, author: String, body: String, ranges: Vec<model::TextRange> },
    /// A message was deleted for everyone.
    Deleted { thread: String, ts: u64 },
    /// Mute, archive and nickname per chat, from the storage service.
    ChatStates(HashMap<String, model::ChatSync>, Vec<String>, Vec<model::Folder>),
    Details(model::Details),
    SearchHits { seq: u64, hits: Vec<model::SearchHit> },
    Gifs { seq: u64, offset: u32, result: Result<Vec<model::Gif>, String> },
    GifBytes { key: String, result: Result<Vec<u8>, String> },
    /// We left this group.
    Left(String),
    /// A group changed here (refresh its details and the list), or was created.
    GroupChanged(String),
    GroupCreated(String),
    /// A group's members (ACI, name): for @mentions, and their order colours their names.
    /// (ACI, name) of each member; (ACI, label) of those with a member label.
    Members { thread: String, members: Vec<(String, String)>, labels: Vec<(String, String)> },
    /// A vote, poll end or admin delete for a message in `thread`.
    Aimed { thread: String, aimed: model::Aimed },
    /// Our profile photo changed here (the new one, or none).
    MyAvatar(Option<Vec<u8>>),
    /// Our profile: given name, family name, about, about emoji.
    MyProfile { given: String, family: String, about: String, emoji: String },
    /// The phone answered a message request.
    RequestAnswered { thread: String, accepted: bool },
    /// A view-once message was opened on another device (its row id).
    ViewedOnce(String),
    /// A block or unblock went through.
    Blocked { thread: String, blocked: bool },
    /// The sticker picker's contents: stickers we sent lately, and packs.
    Stickers { recent: Vec<model::StickerRef>, packs: Vec<model::PackView> },
    /// One sticker's image for the picker (key from `StickerRef::key`).
    StickerImage { key: String, bytes: Vec<u8> },
    /// A pack asked for with `Cmd::StickerPack`; `None` when it couldn't be had.
    StickerPack { id: String, pack: Option<model::PackView> },
    /// Linking stopped without a link: the codes expired unscanned (`error` none), or it
    /// failed. The link screen offers another code.
    LinkFailed { error: Option<String> },
    /// `Cmd::InstallPack` done: the pack is now installed or not; `ok` false when it failed
    /// (nothing changed).
    PackInstalled { id: String, install: bool, ok: bool },
    /// Someone's safety number changed: the line for their chat (shown now if it is open).
    KeyChanged { thread: String, msg: Msg },
    /// Someone changed their profile name: the line for a chat with them (shown now if open).
    NameChanged { thread: String, msg: Msg },
    /// Call signaling from `from` (an ACI), `age_ms` old, with the two accounts' identity
    /// keys (hex), which RingRTC binds the call's media keys to.
    CallSignal { from: String, device: u32, call_id: u64, signal: crate::call::Signal, age_ms: u64, their_key: String, our_key: String },
    /// Signal's relay servers for a call (none when it gave none).
    CallRelays(Vec<crate::call::IceServer>),
    /// A call of ours, now in the chat (`Cmd::CallLog`).
    CallLogged { thread: ThreadRow, msg: Msg },
    /// `lost`: it failed because the connection did (dropped, timed out): worth trying again.
    SendResult { thread: String, local_id: String, ts: u64, error: Option<String>, lost: bool },
    /// A chat read for an agent (`Cmd::AgentRead`).
    AgentRead { req: u64, msgs: Vec<Msg> },
    /// A search for an agent (`Cmd::AgentSearch`).
    AgentHits { req: u64, hits: Vec<model::SearchHit> },
    /// Connection state, shown by the title when not online.
    Status(String),
    /// A passing problem worth telling (not connection state).
    Notice(String),
}

pub struct Handle {
    pub cmds: tmpsc::UnboundedSender<Cmd>,
    pub events: mpsc::Receiver<Event>,
}

pub fn store_path() -> PathBuf {
    // A test or a headless run (snapshots, the release's checks) shares the Mac with the
    // person's running sr: everything kept beside the store (prefs, read marks, known chats)
    // points into a folder that is never made, so it reads defaults and writes nowhere.
    if cfg!(test) || rune::tooling::headless_run().is_some() {
        return std::env::temp_dir().join("sr-headless-no-store").join("presage.db3");
    }
    // Same store the backend spike linked, so an existing link carries over.
    directories::ProjectDirs::from("dev", "signal-rune", "sr-spike")
        .map(|d| d.data_dir().join("presage.db3"))
        .unwrap_or_else(|| PathBuf::from("presage.db3"))
}

fn archive_marker() -> PathBuf {
    store_path().with_file_name("archive-on-start")
}

/// After "unlink and quit": move the old store into `_Archive/<time>/` (never deleted).
fn archive_if_marked() {
    let marker = archive_marker();
    if !marker.exists() {
        return;
    }
    let path = store_path();
    if let Some(dir) = path.parent() {
        let dest = dir.join("_Archive").join(chrono::Local::now().format("%Y%m%d-%H%M%S").to_string());
        if std::fs::create_dir_all(&dest).is_ok()
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("presage.db3") {
                    let _ = std::fs::rename(e.path(), dest.join(name));
                }
            }
        }
    }
    let _ = std::fs::remove_file(marker);
}

pub fn start(waker: Waker, app_lock: bool) -> Handle {
    let (cmd_tx, cmd_rx) = tmpsc::unbounded_channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("presage".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            let local = tokio::task::LocalSet::new();
            let out = Out { tx: ev_tx, waker };
            local.block_on(&rt, async move {
                if let Err(e) = run(cmd_rx, out.clone(), app_lock).await {
                    out.send(Event::Notice(trf!("后台出错：{e:#}", "Background error: {e:#}")));
                }
            });
        })
        .expect("spawn presage thread");
    Handle { cmds: cmd_tx, events: ev_rx }
}

#[derive(Clone)]
struct Out {
    tx: mpsc::Sender<Event>,
    waker: Waker,
}

impl Out {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        (self.waker)();
    }
}

async fn run(mut cmds: tmpsc::UnboundedReceiver<Cmd>, out: Out, app_lock: bool) -> anyhow::Result<()> {
    archive_if_marked();
    let path = store_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }

    // 1. Unlock the store: the Keychain first, else ask.
    let new = !path.exists();
    let saved = crate::secrets::take_passphrase();
    let in_keychain = crate::secrets::passphrase_saved();
    // App lock: always ask, even when the Keychain could unlock.
    let saved = if app_lock { None } else { saved };
    let mut store = match saved {
        Some(p) => match open(&path, &p).await {
            Ok(s) => Some(s),
            Err(_) => None,
        },
        None => None,
    };
    if store.is_none() {
        out.send(Event::NeedPassphrase { error: None, new });
    }
    while store.is_none() {
        let Some(cmd) = cmds.recv().await else { return Ok(()) };
        if let Cmd::Unlock { passphrase, remember } = cmd {
            match open(&path, &passphrase).await {
                Ok(s) => {
                    if remember && !in_keychain {
                        let _ = crate::secrets::set_passphrase(Some(&passphrase));
                    }
                    store = Some(s);
                }
                Err(e) => out.send(Event::NeedPassphrase { error: Some(trf!("打不开本地库（口令不对？）：{e}", "Can't open the local store (wrong passphrase?): {e}")), new }),
            }
        }
    }
    let store = store.expect("unlocked above");

    // 2. Linked? Otherwise link with a QR.
    let manager = if store.is_registered().await {
        Manager::load_registered(store).await?
    } else {
        out.send(Event::NeedLink);
        if !link_asked(&mut cmds).await {
            return Ok(());
        }
        // Signal's server closes a linking code's connection after 90 s, and a phone that
        // scans it then gets "the server returned an invalid response". So a code that
        // expired unscanned makes way for a new one, a few times (as Signal Desktop rotates
        // its code); then the person asks for one. Any other failure says so, with a retry.
        let mut rotations = 0;
        let m = loop {
            let (url_tx, url_rx) = oneshot::channel();
            let o = out.clone();
            let (linked, ()) = future::join(
                Manager::link_secondary_device(store.clone(), SignalServers::Production, "sr (Mac)".into(), url_tx),
                async move {
                    if let Ok(url) = url_rx.await {
                        // Tell the phone this device can take a history transfer.
                        o.send(Event::LinkUrl(format!("{url}{}", crate::transfer::LINK_CAPABILITIES)));
                    }
                },
            )
            .await;
            let e = match linked {
                Ok(m) => break m,
                Err(e) => e,
            };
            let expired = link_expired(&e);
            if expired && rotations + 1 < LINK_ROTATIONS {
                rotations += 1;
                crate::prefs::diag(&format!("link: the code expired unscanned; a new one ({rotations})"));
                continue;
            }
            crate::prefs::diag(&format!("link: {}", if expired { "the codes expired unscanned".to_string() } else { format!("failed: {e}") }));
            out.send(Event::LinkFailed { error: (!expired).then(|| format!("{e}")) });
            if !link_asked(&mut cmds).await {
                return Ok(());
            }
            rotations = 0;
        };
        // The phone offered a history transfer: import it before anything else arrives.
        if let Some(eph) = m.registration_data().ephemeral_backup_key() {
            out.send(Event::Linked);
            let o = out.clone();
            match crate::transfer::run(&m, eph, &move |s| o.send(Event::Status(s))).await {
                Ok(Some(i)) => out.send(Event::Status(trf!("已导入 {} 条历史消息（{} 个会话）", "Imported {} messages ({} chats)", i.messages, i.chats))),
                Ok(None) => out.send(Event::Status(tr!("手机没有上传历史消息", "The phone didn't upload any history").into())),
                Err(e) => out.send(Event::Status(trf!("历史消息导入失败：{e:#}", "History import failed: {e:#}"))),
            }
        } else {
            out.send(Event::Status(tr!("已关联，正在同步联系人…", "Linked. Syncing contacts…").into()));
        }
        m
    };

    let mut names = load_names(&manager).await;
    tidy_activity(&manager, &names).await;
    let mut list = threads(&manager, &names).await;
    out.send(Event::Ready { threads: list.clone() });
    // Faces and badges from the last run, before any network: the list opens as it was left.
    faces::show_cached(&out);
    let reg = manager.registration_data();
    out.send(Event::Account {
        device_id: u32::from(manager.device_id()),
        number: reg.phone_number.to_string(),
        aci: reg.service_ids.aci.to_string(),
    });
    out.send(Event::Keychain { saved: crate::secrets::passphrase_saved(), error: None, quiet: true });
    let st = manager.settings();
    out.send(Event::Privacy { read_receipts: st.read_receipts, typing: st.typing_indicators });
    out.send(Event::Contacts(contacts(&manager, &names).await));

    // Contacts and groups from Storage Service, then refresh names and threads.
    match manager.sync_from_storage_service().await {
        Ok(()) => {
            names = load_names(&manager).await;
            list = threads(&manager, &names).await;
            out.send(Event::Threads(list.clone()));
            out.send(Event::Contacts(contacts(&manager, &names).await));
        }
        Err(e) => out.send(Event::Notice(trf!("同步联系人失败：{e}", "Couldn't sync contacts: {e}"))),
    }
    // Chats with someone still without a name: the one they gave themselves (their profile).
    let mut keys: Vec<String> = list.iter().map(|t| t.key.clone()).collect();
    if fetch_names(&mut manager.clone(), &keys, &names).await {
        names = load_names(&manager).await;
        list = threads(&manager, &names).await;
        keys = list.iter().map(|t| t.key.clone()).collect();
        out.send(Event::Threads(list));
        out.send(Event::Contacts(contacts(&manager, &names).await));
    }
    tokio::task::spawn_local(backfill_receipts(manager.clone(), keys.clone(), names.clone(), out.clone()));
    tokio::task::spawn_local(avatars(manager.clone(), keys, names.clone(), out.clone()));

    // Someone new named while receiving: the loop below reloads its names before the next command.
    let names_stale = std::rc::Rc::new(std::cell::Cell::new(false));
    // Someone renamed by the profile refresh: receiving reloads its names before the next message.
    let renamed = std::rc::Rc::new(std::cell::Cell::new(false));
    // Connect again at once, when asked (`Cmd::Reconnect`).
    let again = std::rc::Rc::new(tokio::sync::Notify::new());
    tokio::task::spawn_local(receive_forever(manager.clone(), names.clone(), out.clone(), names_stale.clone(), renamed.clone(), again.clone()));
    tokio::task::spawn_local(refresh_profiles(manager.clone(), out.clone(), names_stale.clone(), renamed));
    let cache = std::rc::Rc::new(crate::cache::Cache::open());
    // Attachments downloading now (so one isn't fetched twice), and how many `Prefetch`
    // downloads run at once (what the screen asks for doesn't queue behind a whole chat).
    let downloading: std::rc::Rc<std::cell::RefCell<std::collections::HashSet<String>>> = Default::default();
    let prefetch_slots = std::rc::Rc::new(tokio::sync::Semaphore::new(4));
    match chat_states(&manager).await {
        Ok((states, pinned, folders)) => out.send(Event::ChatStates(states, pinned, folders)),
        Err(e) => crate::prefs::diag(&format!("chat states: {e:#}")),
    }
    // The sticker shelf loads when the picker first shows it (`Cmd::LoadStickers`).

    // Everyone's identity key as it is now: the first run remembers them, later ones notice
    // a change made while sr was closed.
    for uuid in names.by_uuid.keys() {
        note_key_change(&manager, &names, *uuid, Some(&out)).await;
    }

    // A call's signaling goes out in the order RingRTC made it (the offer before its candidates).
    let (call_tx, mut call_rx) = tmpsc::unbounded_channel::<(String, presage::proto::CallMessage)>();
    tokio::task::spawn_local({
        let mut m = manager.clone();
        async move {
            while let Some((to, message)) = call_rx.recv().await {
                let Ok(uuid) = to.parse::<presage::libsignal_service::prelude::Uuid>() else { continue };
                if let Err(e) = m.send_message(ServiceId::Aci(uuid.into()), message, model::now_millis()).await {
                    crate::prefs::diag(&format!("call: signaling not sent: {e}"));
                }
            }
        }
    });

    let mut manager = manager;
    let mut searching: Option<tokio::task::JoinHandle<()>> = None;
    while let Some(cmd) = cmds.recv().await {
        if names_stale.replace(false) {
            names = load_names(&manager).await;
        }
        match cmd {
            Cmd::OpenThread(key) => {
                if let Some(thread) = parse_key(&key) {
                    // Their key may have changed with what we last sent them.
                    if let Thread::Contact(id) = &thread {
                        note_key_change(&manager, &names, id.raw_uuid(), Some(&out)).await;
                    }
                    let msgs = history(&manager, &thread, &names).await;
                    out.send(Event::History { thread: key, msgs });
                }
            }
            Cmd::AnswerRequest { thread, accept } => {
                use presage::proto::{SyncMessage, sync_message, sync_message::message_request_response::Type};
                let ts = model::now_millis();
                let me = manager.registration_data().service_ids.aci;
                let (aci, group_id) = match parse_key(&thread) {
                    Some(Thread::Contact(id)) => (Some(id.service_id_string()), None),
                    Some(Thread::Group(m)) => (None, Some(group_identifier(&m).to_vec())),
                    None => (None, None),
                };
                let r = sync_message::MessageRequestResponse { thread_aci: aci, group_id, r#type: Some(if accept { Type::Accept } else { Type::Delete } as i32), ..Default::default() };
                let sync = SyncMessage { content: Some(sync_message::Content::MessageRequestResponse(r)), ..Default::default() };
                let _ = manager.send_message(ServiceId::Aci(me.into()), sync, ts).await;
                // Accepting shares our profile key with them (a silent profile-key update).
                if accept && let Some(Thread::Contact(id)) = parse_key(&thread) {
                    let update = DataMessage { flags: Some(presage::proto::data_message::Flags::ProfileKeyUpdate as u32), timestamp: Some(ts), ..Default::default() };
                    if let Err(e) = manager.send_message(id, update, ts).await {
                        out.send(Event::Notice(trf!("接受失败：{e}", "Couldn't accept: {e}")));
                    }
                }
            }
            Cmd::SetAvatar(jpeg) => match set_avatar(&mut manager, jpeg.clone()).await {
                Ok(()) => {
                    // The face cache shows the new one from the next start on.
                    let mut faces = faces::Faces::open();
                    match &jpeg {
                        Some(bytes) => faces.avatar(&out, "me", bytes.clone()),
                        None => faces.forget("me"),
                    }
                    faces.save();
                    out.send(Event::MyAvatar(jpeg));
                    out.send(Event::Notice(tr!("头像已更新", "Profile photo updated").into()));
                }
                Err(e) => out.send(Event::Notice(trf!("更新头像失败：{e:#}", "Couldn't update the profile photo: {e:#}"))),
            },
            Cmd::RefreshThreads => out.send(Event::Threads(threads(&manager, &names).await)),
            Cmd::LoadProfile => match manager.retrieve_profile().await {
                Ok(p) => out.send(my_profile(&p)),
                Err(e) => out.send(Event::Notice(trf!("读取个人资料失败：{e}", "Couldn't read your profile: {e}"))),
            },
            Cmd::SaveProfile { given, family, about, emoji } => {
                use presage::libsignal_service::profile_name::ProfileName;
                use presage::proto::{SyncMessage, sync_message};
                let name = ProfileName { given_name: given, family_name: (!family.trim().is_empty()).then_some(family) };
                let about = (!about.trim().is_empty()).then_some(about);
                let emoji = (!emoji.trim().is_empty()).then_some(emoji);
                match manager.update_profile(name, about, emoji).await {
                    Ok(()) => {
                        // Our other devices (the phone) refetch it.
                        let me = manager.registration_data().service_ids.aci;
                        let fetch = sync_message::FetchLatest { r#type: Some(sync_message::fetch_latest::Type::LocalProfile as i32) };
                        let sync = SyncMessage { content: Some(sync_message::Content::FetchLatest(fetch)), ..Default::default() };
                        let _ = manager.send_message(ServiceId::Aci(me.into()), sync, model::now_millis()).await;
                        if let Ok(p) = manager.retrieve_profile().await {
                            out.send(my_profile(&p));
                        }
                        out.send(Event::Notice(tr!("个人资料已更新", "Profile updated").into()));
                    }
                    Err(e) => out.send(Event::Notice(trf!("更新个人资料失败：{e}", "Couldn't update your profile: {e}"))),
                }
            }
            Cmd::DeleteThread(key) => {
                if let Some(thread) = parse_key(&key) {
                    let mut keys = Vec::new();
                    if let Ok(iter) = manager.store().messages(&thread, MessagesQueryParams::from(..)).await {
                        for c in iter.flatten() {
                            if let Some((dm, _)) = model::data_message_of(&c, &names) {
                                keys.extend(dm.attachments.iter().filter_map(|p| p.digest.as_ref().map(hex::encode)));
                            }
                        }
                    }
                    let mut store = manager.store().clone();
                    let _ = store.clear_thread(&thread).await;
                    if let Some(c) = cache.as_ref() {
                        for k in &keys {
                            c.remove(k);
                        }
                    }
                    let mut known = crate::prefs::Known::load();
                    known.threads.retain(|t| *t != key);
                    known.activity.remove(&key);
                    known.save();
                    crate::prefs::diag(&format!("deleted a chat ({} attachment(s))", keys.len()));
                }
            }
            Cmd::Members(key) => {
                if let Some(Thread::Group(master)) = parse_key(&key)
                    && let Ok(Some(g)) = manager.store().group(master).await
                {
                    let mut labels = Vec::new();
                    let members = g.members.iter().map(|m| {
                        let u = ServiceId::Aci(m.aci).raw_uuid();
                        if let Some(label) = model::member_label(m.label.as_deref(), m.label_emoji.as_deref()) {
                            labels.push((u.to_string(), label));
                        }
                        (u.to_string(), names.name(&u))
                    }).collect();
                    crate::prefs::diag(&format!("members: {} in a group, {} with a label", g.members.len(), labels.len()));
                    out.send(Event::Members { thread: key, members, labels });
                }
            }
            Cmd::OpenThreadFull(key) => {
                if let Some(thread) = parse_key(&key) {
                    let msgs = with_key_changes(history_limit(&manager, &thread, &names, u64::MAX).await, &thread, &names);
                    out.send(Event::History { thread: key, msgs });
                }
            }
            Cmd::SendData { thread, message, what } => {
                let ts = model::now_millis();
                let message = DataMessage { timestamp: Some(ts), ..*message };
                let r = match parse_key(&thread) {
                    Some(Thread::Contact(id)) => manager.send_message(id, message, ts).await.map(|_| ()).map_err(|e| e.to_string()),
                    Some(Thread::Group(key)) => manager.send_message_to_group(&key, message, ts).await.map(|_| ()).map_err(|e| e.to_string()),
                    None => Err(tr!("未知会话", "Unknown chat").into()),
                };
                if let Err(e) = r {
                    out.send(Event::Notice(trf!("{what}失败：{e}", "{what} failed: {e}")));
                }
            }
            Cmd::ForgetAttachments(keys) => {
                if let Some(c) = cache.as_ref() {
                    for k in &keys {
                        c.remove(k);
                    }
                }
            }
            Cmd::ViewOnceOpened { sender, ts } => {
                use presage::proto::{SyncMessage, sync_message};
                if let Ok(uuid) = sender.parse::<presage::libsignal_service::prelude::Uuid>() {
                    let me = manager.registration_data().service_ids.aci;
                    let open = sync_message::ViewOnceOpen { sender_aci: Some(sender.clone()), timestamp: Some(ts), sender_aci_binary: Some(uuid.as_bytes().to_vec()) };
                    let sync = SyncMessage { content: Some(sync_message::Content::ViewOnceOpen(open)), ..Default::default() };
                    let _ = manager.send_message(ServiceId::Aci(me.into()), sync, model::now_millis()).await;
                }
            }
            Cmd::GroupChange { thread, change } => {
                if let Some(Thread::Group(master)) = parse_key(&thread) {
                    match crate::groups::change(&mut manager, master, change).await {
                        Ok(_) => {
                            out.send(Event::Threads(threads(&manager, &names).await));
                            out.send(Event::GroupChanged(thread));
                        }
                        Err(e) => out.send(Event::Notice(trf!("修改群组失败：{e:#}", "Couldn't change the group: {e:#}"))),
                    }
                }
            }
            Cmd::CreateGroup { title, members } => match crate::groups::create(&mut manager, &title, &members).await {
                Ok(master) => {
                    let key = thread_key(&Thread::Group(master));
                    // Listed at once, though nothing's been said in it yet.
                    let mut known = crate::prefs::Known::load();
                    if !known.threads.contains(&key) {
                        known.threads.push(key.clone());
                    }
                    known.activity.insert(key.clone(), model::now_millis());
                    known.save();
                    out.send(Event::Threads(threads(&manager, &names).await));
                    out.send(Event::GroupCreated(key));
                }
                Err(e) => out.send(Event::Notice(trf!("创建群组失败：{e:#}", "Couldn't create the group: {e:#}"))),
            },
            Cmd::LeaveGroup(thread) => match leave_group(&mut manager, &thread, &cache).await {
                Ok(()) => out.send(Event::Left(thread)),
                Err(e) => out.send(Event::Notice(trf!("退出群组失败：{e:#}", "Couldn't leave the group: {e:#}"))),
            },
            Cmd::SetBlocked { thread, blocked } => match set_blocked(&mut manager, &thread, blocked).await {
                Ok(()) => out.send(Event::Blocked { thread, blocked }),
                Err(e) => out.send(Event::Notice(trf!("{}失败：{e:#}", "{} failed: {e:#}", if blocked { tr!("屏蔽", "Block") } else { tr!("解除屏蔽", "Unblock") }))),
            },
            Cmd::Find(by) => {
                // Found people keep the name they were found by (until a profile gives one).
                match find(&mut manager, by).await {
                    Ok((uuid, key, title)) => {
                        names.by_uuid.entry(uuid).or_insert_with(|| title.clone());
                        let mut known = crate::prefs::Known::load();
                        known.names.entry(uuid.to_string()).or_insert_with(|| title.clone());
                        known.save();
                        out.send(Event::Found(Ok((key, title))));
                    }
                    Err(e) => out.send(Event::Found(Err(e))),
                }
            }
            Cmd::Search { seq, query, thread } => {
                if let Some(old) = searching.take() {
                    old.abort();
                }
                searching = Some(tokio::task::spawn_local(search(manager.clone(), names.clone(), seq, query, thread, out.clone())));
            }
            Cmd::AgentRead { req, thread, limit } => {
                let msgs = match parse_key(&thread) {
                    Some(th) => read_enough(HISTORY, limit, async |l| history_read(&manager, &th, &names, l).await).await,
                    None => Vec::new(),
                };
                out.send(Event::AgentRead { req, msgs });
            }
            Cmd::AgentSearch { req, query, threads } => {
                let (m, n, o) = (manager.clone(), names.clone(), out.clone());
                tokio::task::spawn_local(async move {
                    let hits = find_messages(&m, &n, &query, &threads).await;
                    o.send(Event::AgentHits { req, hits });
                });
            }
            Cmd::Send { thread, local_id, text, ranges, quote, ts } => {
                let ts = ts.unwrap_or_else(model::now_millis);
                crate::prefs::diag(&format!("send message {ts}"));
                // A quoted photo goes with a small thumbnail of it, as Signal's apps send.
                let mut thumbnail = None;
                if let Some(a) = quote.as_ref().and_then(|q| q.thumb.as_ref()) {
                    let bytes = match &a.local {
                        Some(p) => std::fs::read(p).ok(),
                        None => cache.as_ref().as_ref().and_then(|c| c.get(&a.key)),
                    };
                    if let Some(jpeg) = bytes.and_then(|b| quote_thumbnail(&b)) {
                        thumbnail = upload_thumbnail(&mut manager, jpeg).await;
                    }
                }
                let quote = quote.map(|q| presage::proto::data_message::Quote {
                    attachments: q.thumb.iter().map(|a| presage::proto::data_message::quote::QuotedAttachment {
                        content_type: Some(a.mime.clone()),
                        file_name: a.name.clone(),
                        thumbnail: thumbnail.clone(),
                    }).collect(),
                    id: Some(q.target_ts),
                    author_aci_binary: presage::libsignal_service::prelude::Uuid::parse_str(&q.target_aci).ok().map(|u| u.as_bytes().to_vec()),
                    author_aci: Some(q.target_aci),
                    text: if q.label { None } else { Some(q.text) },
                    r#type: Some(presage::proto::data_message::quote::Type::Normal as i32),
                    ..Default::default()
                });
                let body_ranges = ranges.iter().map(wire_range).collect();
                let message = DataMessage { body: Some(text), timestamp: Some(ts), quote, body_ranges, ..Default::default() };
                let result = match parse_key(&thread) {
                    Some(Thread::Contact(id)) => manager.send_message(id, message, ts).await.map(|_| ()),
                    Some(Thread::Group(key)) => manager.send_message_to_group(&key, message, ts).await.map(|_| ()),
                    None => Ok(()),
                };
                let error = result.err().map(|e| explain(&e));
                out.send(send_result(thread, local_id, ts, error));
            }
            Cmd::React { thread, emoji, remove, target_aci, target_ts } => {
                let ts = model::now_millis();
                let reaction = presage::proto::data_message::Reaction {
                    emoji: Some(emoji),
                    remove: Some(remove),
                    target_author_aci_binary: presage::libsignal_service::prelude::Uuid::parse_str(&target_aci).ok().map(|u| u.as_bytes().to_vec()),
                    target_author_aci: Some(target_aci),
                    target_sent_timestamp: Some(target_ts),
                };
                let message = DataMessage { reaction: Some(reaction), timestamp: Some(ts), ..Default::default() };
                let r = match parse_key(&thread) {
                    Some(Thread::Contact(id)) => manager.send_message(id, message, ts).await.map(|_| ()),
                    Some(Thread::Group(key)) => manager.send_message_to_group(&key, message, ts).await.map(|_| ()),
                    None => Ok(()),
                };
                if let Err(e) = r {
                    out.send(Event::Notice(trf!("表情回应发送失败：{e}", "Couldn't send the reaction: {e}")));
                }
            }
            Cmd::Fetch { key, pointer } => {
                let (m, o, c, busy) = (manager.clone(), out.clone(), cache.clone(), downloading.clone());
                tokio::task::spawn_local(async move {
                    let cached = |key: &str| c.as_ref().as_ref().and_then(|c| c.get(key));
                    let mut bytes = cached(&key);
                    // A prefetch has it on the way: take what it brings.
                    if bytes.is_none() && busy.borrow().contains(&key) {
                        while busy.borrow().contains(&key) {
                            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                        }
                        bytes = cached(&key);
                    }
                    if let Some(bytes) = bytes {
                        o.send(Event::Fetched { key, result: Ok(bytes) });
                        return;
                    }
                    busy.borrow_mut().insert(key.clone());
                    let result = download(&m, &pointer).await;
                    if let (Ok(bytes), Some(c)) = (&result, c.as_ref()) {
                        c.put(&key, bytes);
                    }
                    busy.borrow_mut().remove(&key);
                    o.send(Event::Fetched { key, result });
                });
            }
            Cmd::Prefetch { key, pointer } => {
                let (m, c, busy, slots) = (manager.clone(), cache.clone(), downloading.clone(), prefetch_slots.clone());
                tokio::task::spawn_local(async move {
                    let Some(c) = c.as_ref() else { return };
                    let Ok(_slot) = slots.acquire().await else { return };
                    if c.has(&key) || !busy.borrow_mut().insert(key.clone()) {
                        return;
                    }
                    if let Ok(bytes) = download(&m, &pointer).await {
                        c.put(&key, &bytes);
                    }
                    busy.borrow_mut().remove(&key);
                });
            }
            Cmd::Gifs { seq, query, offset } => {
                let o = out.clone();
                tokio::task::spawn_local(async move {
                    let result = crate::gif::search(query.as_deref(), offset).await.map_err(|e| format!("{e:#}"));
                    o.send(Event::Gifs { seq, offset, result });
                });
            }
            Cmd::CallPrepare => {
                let (m, o) = (manager.clone(), out.clone());
                tokio::task::spawn_local(async move {
                    let relays = match m.calling_relays().await {
                        Ok(list) => list,
                        Err(e) => {
                            crate::prefs::diag(&format!("call: no relay servers: {e}"));
                            Vec::new()
                        }
                    };
                    o.send(Event::CallRelays(ice_servers(relays)));
                });
            }
            Cmd::CallSend { to, to_device, call_id, signal } => {
                let _ = call_tx.send((to, crate::call::to_proto(call_id, &signal, to_device)));
            }
            Cmd::CallLog(record) => {
                if let Some((thread, msg)) = log_call(&mut manager, &names, &record).await {
                    let row = thread_row(&manager, &thread, &names, Some(&msg)).await;
                    out.send(Event::CallLogged { thread: row, msg });
                }
            }
            Cmd::GifFetch { key, url } => {
                let o = out.clone();
                tokio::task::spawn_local(async move {
                    let result = crate::gif::fetch(&url).await.map_err(|e| format!("{e:#}"));
                    o.send(Event::GifBytes { key, result });
                });
            }
            Cmd::SendFiles { thread, local_id, paths, text, kind, ts } => {
                let ts = ts.unwrap_or_else(model::now_millis);
                let result = send_files(&mut manager, &thread, paths, text, kind, ts).await;
                out.send(send_result(thread, local_id, ts, result.err().map(|e| format!("{e:#}"))));
            }
            Cmd::MarkRead { entries, receipts } => {
                if let Err(e) = mark_read(&mut manager, &names, entries, receipts).await {
                    out.send(Event::Notice(trf!("发送已读失败：{e:#}", "Couldn't send read receipts: {e:#}")));
                }
            }
            Cmd::Typing { thread, started } => {
                if manager.settings().typing_indicators {
                    let _ = send_typing(&mut manager, &thread, started).await;
                }
            }
            Cmd::Edit { thread, target, text, ranges } => {
                let ts = model::now_millis();
                let t = parse_key(&thread);
                // As Signal sends an edit: the message as it went (its pictures, quote, link
                // preview, timer) with the new words.
                let original = match &t {
                    Some(t) => manager.store().message(t, target).await.ok().flatten(),
                    None => None,
                };
                let was = original.as_ref().and_then(|c| model::data_message_of(c, &names)).map(|(dm, _)| dm.clone());
                let group = match &t {
                    Some(Thread::Group(key)) => Some((*key, manager.store().group(*key).await.ok().flatten().map(|g| g.revision))),
                    _ => None,
                };
                let edit = presage::proto::EditMessage { target_sent_timestamp: Some(target), data_message: Some(edited(was, text, &ranges, ts, group)) };
                let r = match parse_key(&thread) {
                    Some(Thread::Contact(id)) => manager.send_message(id, edit, ts).await.map(|_| ()).map_err(|e| e.to_string()),
                    Some(Thread::Group(key)) => manager.send_message_to_group(&key, edit, ts).await.map(|_| ()).map_err(|e| e.to_string()),
                    None => Err(tr!("未知会话", "Unknown chat").into()),
                };
                if let Err(e) = r {
                    out.send(Event::Notice(trf!("编辑失败：{e}", "Couldn't edit: {e}")));
                }
            }
            Cmd::DeleteForEveryone { thread, target } => {
                let ts = model::now_millis();
                let message = DataMessage {
                    delete: Some(presage::proto::data_message::Delete { target_sent_timestamp: Some(target) }),
                    timestamp: Some(ts),
                    ..Default::default()
                };
                let r = match parse_key(&thread) {
                    Some(Thread::Contact(id)) => manager.send_message(id, message, ts).await.map(|_| ()).map_err(|e| e.to_string()),
                    Some(Thread::Group(key)) => manager.send_message_to_group(&key, message, ts).await.map(|_| ()).map_err(|e| e.to_string()),
                    None => Err(tr!("未知会话", "Unknown chat").into()),
                };
                if let Err(e) = r {
                    out.send(Event::Notice(trf!("删除失败：{e}", "Couldn't delete: {e}")));
                } else {
                    crate::prefs::RemoteDeleted::add(&thread, target);
                }
            }
            Cmd::DeleteLocal { thread, items } => {
                if let Some(t) = parse_key(&thread) {
                    delete_messages(&manager, &t, &items, &cache).await;
                }
            }
            Cmd::SetTimer { thread, secs } => {
                let ts = model::now_millis();
                let message = DataMessage {
                    flags: Some(presage::proto::data_message::Flags::ExpirationTimerUpdate as u32),
                    expire_timer: Some(secs),
                    timestamp: Some(ts),
                    ..Default::default()
                };
                let result = match parse_key(&thread) {
                    Some(Thread::Contact(id)) => manager.send_message(id, message, ts).await.map(|_| ()).map_err(|e| format!("{e}")),
                    _ => Err(tr!("群组的限时消息需要在手机上修改", "Change a group's disappearing messages on your phone").into()),
                };
                if let Err(e) = result {
                    out.send(Event::Notice(trf!("修改限时消息失败：{e}", "Couldn't change disappearing messages: {e}")));
                }
                let d = details(&mut manager, &thread, &names).await;
                out.send(Event::Details(d));
            }
            Cmd::DeleteExpired { thread, items } => {
                if let Some(t) = parse_key(&thread) {
                    delete_messages(&manager, &t, &items, &cache).await;
                }
            }
            Cmd::Details(key) => {
                let d = details(&mut manager, &key, &names).await;
                out.send(Event::Details(d));
            }
            Cmd::LoadStickers => {
                let keys: Vec<String> = threads(&manager, &names).await.into_iter().map(|t| t.key).collect();
                tokio::task::spawn_local(load_stickers(manager.clone(), keys, names.clone(), out.clone(), cache.clone()));
            }
            Cmd::StickerPack { id, key, held } => {
                tokio::task::spawn_local(open_pack(manager.clone(), id, key, held, out.clone(), cache.clone()));
            }
            Cmd::InstallPack { id, key, install } => {
                let (mut m, o) = (manager.clone(), out.clone());
                tokio::task::spawn_local(async move {
                    let result = match (hex::decode(&id), hex::decode(&key)) {
                        (Ok(raw_id), Ok(raw_key)) if install => m.install_sticker_pack(&raw_id, &raw_key).await.map_err(|e| e.to_string()),
                        (Ok(raw_id), Ok(raw_key)) => m.remove_sticker_pack(&raw_id, &raw_key).await.map_err(|e| e.to_string()),
                        _ => Err("bad pack id or key".to_string()),
                    };
                    if let Err(e) = &result {
                        crate::prefs::diag(&format!("sticker pack: {} failed: {e}", if install { "install" } else { "remove" }));
                    }
                    o.send(Event::PackInstalled { id, install, ok: result.is_ok() });
                });
            }
            Cmd::SendSticker { thread, local_id, sticker, ts } => {
                let ts = ts.unwrap_or_else(model::now_millis);
                let result = send_sticker(&mut manager, &thread, &sticker, ts, &cache).await;
                out.send(send_result(thread, local_id, ts, result.err().map(|e| format!("{e:#}"))));
            }
            Cmd::Reconnect => again.notify_one(),
            Cmd::SetPrivacy { read_receipts, typing } => {
                let _ = manager.set_read_receipts(read_receipts).await;
                let _ = manager.set_typing_indicators(typing).await;
                let st = manager.settings();
                out.send(Event::Privacy { read_receipts: st.read_receipts, typing: st.typing_indicators });
            }
            Cmd::ForgetPassphrase => {
                let r = crate::secrets::set_passphrase(None);
                out.send(Event::Keychain { saved: crate::secrets::passphrase_saved(), error: r.err(), quiet: false });
            }
            Cmd::Verify(passphrase) => {
                out.send(Event::Verified(open(&path, &passphrase).await.is_ok()));
            }
            Cmd::SavePassphrase(passphrase) => {
                if open(&path, &passphrase).await.is_err() {
                    out.send(Event::Keychain { saved: false, error: Some(tr!("口令不对", "Wrong passphrase").into()), quiet: false });
                } else {
                    let r = crate::secrets::set_passphrase(Some(&passphrase));
                    out.send(Event::Keychain { saved: crate::secrets::passphrase_saved(), error: r.err(), quiet: false });
                }
            }
            Cmd::UnlinkAndRelink => {
                let r = unlink(&manager).await;
                if r.is_ok() {
                    let _ = std::fs::write(archive_marker(), b"");
                    let _ = crate::secrets::set_passphrase(None);
                    out.send(Event::Relaunch);
                } else {
                    out.send(Event::Unlinked(r));
                }
            }
            Cmd::RelinkHere => {
                // The server couldn't be told (unlinking failed): start again on this Mac only.
                // The old device stays on the account until the phone removes it.
                crate::prefs::diag("unlink: relinking on this Mac only");
                let _ = std::fs::write(archive_marker(), b"");
                let _ = crate::secrets::set_passphrase(None);
                out.send(Event::Relaunch);
            }
            Cmd::UnlinkAndQuit => {
                let r = unlink(&manager).await;
                if r.is_ok() {
                    let _ = std::fs::write(archive_marker(), b"");
                    let _ = crate::secrets::set_passphrase(None);
                }
                out.send(Event::Unlinked(r));
            }
            Cmd::Unlock { .. } | Cmd::Link => {}
        }
    }
    Ok(())
}

/// Remove this device from the account. A connection that fails to open is tried once more;
/// the reason (the server's answer) goes to the log and back to Settings.
async fn unlink(manager: &Manager<AppStore, Registered>) -> Result<(), String> {
    let mut tries = 0;
    loop {
        tries += 1;
        match manager.clone().unlink_self().await {
            Ok(()) => {
                crate::prefs::diag("unlink: done");
                return Ok(());
            }
            Err(e) => {
                let why = explain(&e);
                crate::prefs::diag(&format!("unlink: failed (try {tries}): {why}"));
                let connection = matches!(e, presage::Error::ServiceError(presage::libsignal_service::prelude::ServiceError::WsError(_)));
                if !connection || tries >= 2 {
                    return Err(why);
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}

/// An edit's message, as Signal sends one: the message as it went (its pictures, quote, link
/// preview, timer) with the new words. In a group it carries the group's context, which
/// presage adds to a plain message only: without it members take the edit for a 1:1 message
/// and never apply it.
fn edited(was: Option<DataMessage>, text: String, ranges: &[model::WireRange], ts: u64, group: Option<([u8; 32], Option<u32>)>) -> DataMessage {
    let mut data = was.unwrap_or_default();
    // A link preview stays while its link does.
    data.preview.retain(|p| p.url.as_deref().is_some_and(|u| text.contains(u)));
    data.body = Some(text);
    data.body_ranges = ranges.iter().map(wire_range).collect();
    data.timestamp = Some(ts);
    // The old long text would stand in for the new words.
    data.attachments.retain(|a| a.content_type.as_deref() != Some("text/x-signal-plain"));
    data.group_v2 = group.map(|(key, revision)| presage::libsignal_service::content::GroupContextV2 { master_key: Some(key.to_vec()), revision, group_change: None });
    data
}

/// How a send went; a failure says whether the connection was to blame (and goes in the log,
/// without what was sent or to whom).
fn send_result(thread: String, local_id: String, ts: u64, error: Option<String>) -> Event {
    // Refused as a device (unlinked) isn't a dropped connection: trying again won't help.
    let lost = error.as_deref().is_some_and(|e| model::connection_lost(e) && !model::deauthorized(e));
    if let Some(e) = &error {
        crate::prefs::diag(&format!("send: {ts} failed{}: {e}", if lost { " (connection)" } else { "" }));
    }
    Event::SendResult { thread, local_id, ts, error, lost }
}

/// An error and what it wraps. A websocket that the server refused says only "upgrade
/// failed"; the reason (its status code) is inside, where `ServiceError::WsError` doesn't pass
/// it on as a source.
fn explain<E: std::error::Error>(e: &presage::Error<E>) -> String {
    let mut out = e.to_string();
    let inner: Option<&dyn std::error::Error> = match e {
        presage::Error::ServiceError(presage::libsignal_service::prelude::ServiceError::WsError(ws)) => std::error::Error::source(&**ws),
        _ => std::error::Error::source(e),
    };
    let mut cur = inner;
    while let Some(c) = cur {
        out.push_str(&format!(" ({c})"));
        cur = c.source();
    }
    out
}

/// presage files each receipt under its sender's 1:1 thread, so a group message's receipts
/// are scattered over its members' threads. Read them all once into the delivery index.
async fn backfill_receipts(manager: Manager<AppStore, Registered>, keys: Vec<String>, names: Names, out: Out) {
    let mut found: HashMap<u64, u8> = HashMap::new();
    let (mut threads_n, mut contents_n, mut receipts_n, mut other_receipts) = (0, 0, 0, 0);
    let mut by: Vec<(u64, String, u8)> = Vec::new();
    // Every 1:1 thread a receipt could sit in: listed chats, contacts, and group members
    // (who may never have written to us directly).
    let mut people: std::collections::BTreeSet<presage::libsignal_service::prelude::Uuid> = names.by_uuid.keys().copied().collect();
    for key in keys.iter() {
        match parse_key(key) {
            Some(Thread::Contact(id)) => {
                people.insert(id.raw_uuid());
            }
            Some(Thread::Group(master)) => {
                if let Ok(Some(g)) = manager.store().group(master).await {
                    people.extend(g.members.iter().map(|m| ServiceId::Aci(m.aci).raw_uuid()));
                }
            }
            None => {}
        }
    }
    if let Some(me) = names.me {
        people.remove(&me);
    }
    for uuid in people {
        let thread = Thread::Contact(ServiceId::Aci(uuid.into()));
        let Ok(iter) = manager.store().messages(&thread, MessagesQueryParams::from(..).limit(5000)).await else { continue };
        threads_n += 1;
        for c in iter.flatten() {
            contents_n += 1;
            if matches!(c.body, presage::libsignal_service::content::ContentBody::ReceiptMessage(_)) {
                other_receipts += 1;
            }
            if let Some((status, timestamps)) = model::receipt(&c, &names) {
                receipts_n += 1;
                let who = c.metadata.sender.raw_uuid().to_string();
                for ts in timestamps {
                    let e = found.entry(ts).or_default();
                    *e = (*e).max(status.rank());
                    by.push((ts, who.clone(), status.rank()));
                }
            }
        }
    }
    for rank in 1..=3u8 {
        let ts: Vec<u64> = found.iter().filter(|(_, r)| **r == rank).map(|(t, _)| *t).collect();
        crate::prefs::Receipts::raise(&ts, rank);
    }
    crate::prefs::ReceiptsBy::raise(&by);
    crate::prefs::diag(&format!(
        "backfill: threads {threads_n}, contents {contents_n}, receipt contents {other_receipts}, from others {receipts_n}, messages covered {}",
        found.len()
    ));
    out.send(Event::ReceiptIndex(crate::prefs::Receipts::load()));
}

/// Profile and group avatars, one at a time (presage caches them in the store).
async fn avatars(mut manager: Manager<AppStore, Registered>, keys: Vec<String>, names: Names, out: Out) {
    use presage::libsignal_service::content::GroupContextV2;
    let mut faces = faces::Faces::open();
    if let Some(me) = names.me {
        let pk = manager.registration_data().profile_key();
        if let Ok(Some(bytes)) = manager.retrieve_profile_avatar_by_uuid(me, pk).await {
            faces.avatar(&out, "me", bytes);
        }
    }
    // Group members' faces for the timeline, with the profile keys the groups carry.
    let mut member_keys: Vec<(String, presage::libsignal_service::prelude::Uuid, presage::libsignal_service::prelude::ProfileKey)> = Vec::new();
    for key in &keys {
        if let Some(Thread::Group(master)) = parse_key(key)
            && let Ok(Some(g)) = manager.store().group(master).await
        {
            for m in g.members {
                let uuid = ServiceId::Aci(m.aci).raw_uuid();
                let k = thread_key(&Thread::Contact(ServiceId::Aci(m.aci)));
                if names.me != Some(uuid) && !keys.contains(&k) && !member_keys.iter().any(|(x, _, _)| *x == k) {
                    member_keys.push((k, uuid, m.profile_key));
                }
            }
        }
    }
    for key in keys.clone() {
        let bytes = match parse_key(&key) {
            Some(Thread::Contact(id)) if names.me.as_ref() != Some(&id.raw_uuid()) => {
                let Ok(Some(pk)) = manager.store().profile_key(&id).await else { continue };
                manager.retrieve_profile_avatar_by_uuid(id.raw_uuid(), pk).await.ok().flatten()
            }
            Some(Thread::Group(master)) => {
                let revision = manager.store().group(master).await.ok().flatten().map(|g| g.revision);
                let context = GroupContextV2 { master_key: Some(master.to_vec()), revision, ..Default::default() };
                manager.retrieve_group_avatar(context).await.ok().flatten()
            }
            _ => None,
        };
        if let Some(bytes) = bytes.filter(|b| !b.is_empty()) {
            faces.avatar(&out, &key, bytes);
        }
    }
    let mut people = Vec::new();
    for key in &keys {
        if let Some(Thread::Contact(id)) = parse_key(key)
            && names.me.as_ref() != Some(&id.raw_uuid())
            && let Ok(Some(pk)) = manager.store().profile_key(&id).await
        {
            people.push((key.clone(), id.raw_uuid(), pk));
        }
    }
    for (key, uuid, pk) in &member_keys {
        if let Ok(Some(bytes)) = manager.retrieve_profile_avatar_by_uuid(*uuid, *pk).await
            && !bytes.is_empty()
        {
            faces.avatar(&out, key, bytes);
        }
    }
    people.extend(member_keys);
    badges(&manager, people, &out, &mut faces).await;
    faces.save();
}

/// Delete messages (by sent timestamp) from the store, and their attachments from the cache.
async fn delete_messages(manager: &Manager<AppStore, Registered>, thread: &Thread, items: &[(u64, Vec<String>)], cache: &Option<crate::cache::Cache>) {
    let mut store = manager.store().clone();
    for (ts, keys) in items {
        let _ = store.delete_message(thread, *ts).await;
        if let Some(c) = cache {
            for k in keys {
                c.remove(k);
            }
        }
    }
    crate::prefs::diag(&format!("disappearing: deleted {} message(s)", items.len()));
}

/// Mute, archive and nickname per chat as the storage service holds them (presage's sync
/// keeps neither).
async fn chat_states(manager: &Manager<AppStore, Registered>) -> anyhow::Result<(HashMap<String, model::ChatSync>, Vec<String>, Vec<model::Folder>)> {
    use presage::libsignal_service::StorageService;
    use presage::libsignal_service::master_key::StorageServiceKey;
    use presage::libsignal_service::prelude::Uuid;
    use presage::libsignal_service::proto::{manifest_record, storage_record};
    let master = manager.store().fetch_master_key().await.map_err(|e| anyhow::anyhow!("{e}"))?.context(tr!("没有主密钥", "No master key"))?;
    let push = crate::transfer::push_service(manager)?;
    let storage = StorageService::new(push, StorageServiceKey::from_master_key(&master)).await?;
    let manifest = storage.manifest().await?;
    use manifest_record::identifier::Type;
    let ids: Vec<Vec<u8>> = manifest.identifiers.iter().filter(|id| matches!(id.r#type(), Type::Contact | Type::Groupv2 | Type::Account | Type::ChatFolder)).map(|id| id.raw.clone()).collect();
    let mut folders: Vec<model::Folder> = Vec::new();
    let mut out = HashMap::new();
    let mut pinned = Vec::new();
    let mut store = manager.store().clone();
    for chunk in ids.chunks(100) {
        let Ok(records) = storage.read_items(chunk.to_vec(), Some(&manifest.record_ikm)).await else { continue };
        for r in records {
            match r.record {
                Some(storage_record::Record::Contact(c)) => {
                    let uuid = c.aci.parse::<Uuid>().ok().or_else(|| Uuid::from_slice(&c.aci_binary).ok());
                    let Some(uuid) = uuid else { continue };
                    let nickname = c.nickname.as_ref().map(|n| format!("{} {}", n.given, n.family).trim().to_string()).filter(|n| !n.is_empty());
                    let thread = Thread::Contact(ServiceId::Aci(uuid.into()));
                    // presage drops messages from what its store calls blocked: keep it as the phone has it.
                    let _ = store.set_blocked(&thread, c.blocked).await;
                    let in_contacts = !c.system_given_name.trim().is_empty() || !c.system_family_name.trim().is_empty();
                    out.insert(thread_key(&thread), model::ChatSync { muted_until: c.muted_until_timestamp, archived: c.archived, nickname, blocked: c.blocked, whitelisted: c.whitelisted, in_contacts });
                }
                Some(storage_record::Record::Account(a)) => {
                    use presage::libsignal_service::proto::account_record::pinned_conversation::Identifier;
                    for p in &a.pinned_conversations {
                        let key = match &p.identifier {
                            Some(Identifier::Contact(c)) => c.service_id.parse::<Uuid>().ok().or_else(|| Uuid::from_slice(&c.service_id_binary).ok()).map(|u| thread_key(&Thread::Contact(ServiceId::Aci(u.into())))),
                            Some(Identifier::GroupMasterKey(k)) => <[u8; 32]>::try_from(k.as_slice()).ok().map(|m| thread_key(&Thread::Group(m))),
                            _ => None,
                        };
                        pinned.extend(key);
                    }
                }
                Some(storage_record::Record::ChatFolder(f)) => {
                    use presage::libsignal_service::proto::{chat_folder_record::FolderType, recipient::Identifier};
                    // The default "All chats" one is our "全部"; deleted ones are gone.
                    if f.deleted_at_timestamp_ms > 0 || f.folder_type == FolderType::All as i32 {
                        continue;
                    }
                    let keys = |list: &[presage::libsignal_service::proto::Recipient]| -> Vec<String> {
                        list.iter()
                            .filter_map(|r| match &r.identifier {
                                Some(Identifier::Contact(c)) => c.service_id.parse::<Uuid>().ok().or_else(|| Uuid::from_slice(&c.service_id_binary).ok()).map(|u| thread_key(&Thread::Contact(ServiceId::Aci(u.into())))),
                                Some(Identifier::GroupMasterKey(k)) => <[u8; 32]>::try_from(k.as_slice()).ok().map(|m| thread_key(&Thread::Group(m))),
                                _ => None,
                            })
                            .collect()
                    };
                    folders.push(model::Folder {
                        name: f.name.clone(),
                        position: f.position,
                        only_unread: f.show_only_unread,
                        show_muted: f.show_muted_chats,
                        all_individual: f.include_all_individual_chats,
                        all_groups: f.include_all_group_chats,
                        include: keys(&f.included_recipients),
                        exclude: keys(&f.excluded_recipients),
                    });
                }
                Some(storage_record::Record::GroupV2(g)) => {
                    let Ok(master) = <[u8; 32]>::try_from(g.master_key.as_slice()) else { continue };
                    let _ = store.set_blocked(&Thread::Group(master), g.blocked).await;
                    out.insert(thread_key(&Thread::Group(master)), model::ChatSync { muted_until: g.muted_until_timestamp, archived: g.archived, nickname: None, blocked: g.blocked, whitelisted: g.whitelisted, in_contacts: false });
                }
                _ => {}
            }
        }
    }
    let muted = out.values().filter(|c| c.muted_until > model::now_millis()).count();
    crate::prefs::diag(&format!("chat states: {} in the phone's contacts", out.values().filter(|c| c.in_contacts).count()));
    crate::prefs::diag(&format!("chat states: {} chats, {muted} muted, {} archived, {} pinned, {} not accepted", out.len(), out.values().filter(|c| c.archived).count(), pinned.len(), out.values().filter(|c| !c.whitelisted).count()));
    folders.sort_by_key(|f| f.position);
    crate::prefs::diag(&format!("chat folders: {}", folders.len()));
    Ok((out, pinned, folders))
}

/// A quote's thumbnail: the photo at most 150 pt on its long side, as JPEG.
fn quote_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let small = img.thumbnail(150, 150).to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75).encode_image(&small).ok()?;
    Some(out.into_inner())
}

async fn upload_thumbnail(manager: &mut Manager<AppStore, Registered>, jpeg: Vec<u8>) -> Option<presage::proto::AttachmentPointer> {
    use presage::libsignal_service::sender::AttachmentSpec;
    let spec = AttachmentSpec { content_type: "image/jpeg".into(), length: jpeg.len(), file_name: None, preview: None, voice_note: None, borderless: None, width: None, height: None, caption: None, blur_hash: None };
    manager.upload_attachments(vec![(spec, jpeg)]).await.ok()?.into_iter().next()?.ok()
}

/// Change our profile photo, as Signal's apps do (libsignal-service leaves this out): write
/// the profile again (name and about as they are) asking for a photo slot, encrypt the photo
/// with our profile key, and upload it to the CDN with the form the server gave; then our other
/// devices refetch the profile.
async fn set_avatar(manager: &mut Manager<AppStore, Registered>, jpeg: Option<Vec<u8>>) -> anyhow::Result<()> {
    use base64::Engine as _;
    use presage::libsignal_service::configuration::Endpoint;
    use presage::libsignal_service::profile_cipher::ProfileCipher;
    use presage::libsignal_service::profile_name::ProfileName;
    use presage::libsignal_service::push_service::{AttachmentV2UploadAttributes, HttpAuthOverride};
    use presage::proto::{SyncMessage, sync_message};
    let reg = manager.registration_data();
    let aci = reg.service_ids.aci();
    let key = reg.profile_key();
    let me = reg.service_ids.aci;
    let current = manager.retrieve_profile().await?;
    let cipher = ProfileCipher::new(key);
    let mut rng = rand::rng();
    let given = current.name.as_ref().map(|n| n.given_name.clone()).unwrap_or_default();
    let family = current.name.as_ref().and_then(|n| n.family_name.clone());
    let name = cipher.encrypt_name(ProfileName { given_name: given.as_str(), family_name: family.as_deref() }, &mut rng).map_err(|e| anyhow::anyhow!("{e}"))?;
    let about = cipher.encrypt_about(current.about.clone().unwrap_or_default(), &mut rng).map_err(|e| anyhow::anyhow!("{e}"))?;
    let emoji = cipher.encrypt_emoji(current.about_emoji.clone().unwrap_or_default(), &mut rng).map_err(|e| anyhow::anyhow!("{e}"))?;
    let version = bincode::serialize(&key.get_profile_key_version(aci))?;
    let commitment = bincode::serialize(&key.get_commitment(aci))?;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let body = serde_json::json!({
        "version": std::str::from_utf8(&version)?,
        "name": b64(&name),
        "about": b64(&about),
        "aboutEmoji": b64(&emoji),
        "avatar": jpeg.is_some(),
        "sameAvatar": false,
        "commitment": b64(&commitment),
    });
    let mut push = crate::transfer::push_service(manager)?;
    let response = push
        .request(http::Method::PUT, Endpoint::service("/v1/profile"), HttpAuthOverride::NoOverride)?
        .json(&body)
        .send()
        .await?
        .error_for_status()?;
    let uploaded = jpeg.is_some();
    if let Some(jpeg) = jpeg {
        let form: AttachmentV2UploadAttributes = response.json().await.context(tr!("服务器没有给上传地址", "The server gave no upload form"))?;
        let sealed = seal_avatar(&key.get_bytes(), &jpeg)?;
        push.upload_to_cdn0("", form, "file".into(), std::io::Cursor::new(sealed)).await?;
    }
    // presage's copy of our profile (and so the photo it fetches) follows: writing the same name
    // again keeps the new photo and stores the profile fresh.
    // (Only after an upload: "keep the photo" with none there would point at an empty slot.)
    if uploaded && let Some(name) = current.name.clone() {
        let _ = manager.update_profile(name, current.about.clone(), current.about_emoji.clone()).await;
    }
    let fetch = sync_message::FetchLatest { r#type: Some(sync_message::fetch_latest::Type::LocalProfile as i32) };
    let sync = SyncMessage { content: Some(sync_message::Content::FetchLatest(fetch)), ..Default::default() };
    let _ = manager.send_message(ServiceId::Aci(me.into()), sync, model::now_millis()).await;
    crate::prefs::diag("profile photo changed");
    Ok(())
}

/// A profile photo as Signal stores it: a random 12-byte nonce, then the photo sealed with
/// AES-256-GCM under the profile key (what `ProfileCipher::decrypt_avatar` opens).
fn seal_avatar(key: &[u8; 32], plain: &[u8]) -> anyhow::Result<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit};
    use rand::RngCore as _;
    let cipher = aes_gcm::Aes256Gcm::new(key.into());
    let mut nonce = [0u8; 12];
    rand::rng().fill_bytes(&mut nonce);
    let sealed = cipher.encrypt(&nonce.into(), plain).map_err(|_| anyhow::anyhow!("{}", trf!("头像加密失败", "Couldn't encrypt the photo")))?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&sealed);
    Ok(out)
}

#[cfg(test)]
mod avatar_tests {
    /// What we seal, libsignal-service's profile cipher opens.
    #[test]
    fn sealed_avatar_opens_with_the_profile_cipher() {
        use presage::libsignal_service::profile_cipher::ProfileCipher;
        use presage::libsignal_service::zkgroup::profiles::ProfileKey;
        let bytes = [7u8; 32];
        let photo = b"\xff\xd8\xff\xe0 a jpeg, more or less \xff\xd9".to_vec();
        let sealed = super::seal_avatar(&bytes, &photo).unwrap();
        let opened = ProfileCipher::new(ProfileKey::create(bytes)).decrypt_avatar(&sealed).unwrap();
        assert_eq!(opened, photo);
    }
}

fn my_profile(p: &presage::libsignal_service::Profile) -> Event {
    let (given, family) = p.name.as_ref().map(|n| (n.given_name.clone(), n.family_name.clone().unwrap_or_default())).unwrap_or_default();
    Event::MyProfile { given, family, about: p.about.clone().unwrap_or_default(), emoji: p.about_emoji.clone().unwrap_or_default() }
}

fn wire_range(r: &model::WireRange) -> presage::proto::BodyRange {
    use presage::proto::body_range::{AssociatedValue, Style};
    let value = match (&r.mention, r.style) {
        (Some(aci), _) => AssociatedValue::MentionAci(aci.clone()),
        (None, Some(k)) => AssociatedValue::Style(match k {
            model::RangeKind::Bold => Style::Bold,
            model::RangeKind::Italic => Style::Italic,
            model::RangeKind::Spoiler => Style::Spoiler,
            model::RangeKind::Strike => Style::Strikethrough,
            model::RangeKind::Mono => Style::Monospace,
            model::RangeKind::Mention => Style::None,
        } as i32),
        (None, None) => AssociatedValue::Style(Style::None as i32),
    };
    presage::proto::BodyRange { start: Some(r.start), length: Some(r.len), associated_value: Some(value) }
}

/// Leave a group: remove ourselves on the groups server (a signed change at the next revision),
/// then hand the change to the other members so their apps update at once.
async fn leave_group(manager: &mut Manager<AppStore, Registered>, key: &str, cache: &Option<crate::cache::Cache>) -> anyhow::Result<()> {
    use presage::libsignal_service::configuration::{ServiceConfiguration, SignalServers};
    use presage::libsignal_service::groups_v2::{GroupOperations, GroupsManager, InMemoryCredentialsCache, Role};
    use presage::libsignal_service::proto::{GroupContextV2, group_change};
    use presage::libsignal_service::push_service::PushService;
    use presage::libsignal_service::websocket::Unidentified;
    use presage::libsignal_service::zkgroup::groups::{GroupMasterKey, GroupSecretParams};
    use presage::libsignal_service::prelude::ProtobufMessage as _;
    let Some(Thread::Group(master)) = parse_key(key) else { anyhow::bail!("{}", trf!("不是群组", "Not a group")) };
    let reg = manager.registration_data();
    let me = reg.service_ids.aci();
    let push = crate::transfer::push_service(manager)?;
    let mut anonymous = PushService::new(SignalServers::Production, None, "presage-rs");
    let ws = anonymous.ws::<Unidentified>("/v1/websocket/", "/v1/keepalive", &[], None).await?;
    let cfg: ServiceConfiguration = SignalServers::Production.into();
    let mut groups = GroupsManager::new(reg.service_ids.clone(), push, ws, InMemoryCredentialsCache::default(), cfg.zkgroup_server_public_params);
    let mut rng = rand::rng();
    let ops = GroupOperations::new(GroupSecretParams::derive_from_master_key(GroupMasterKey::new(master)));
    let group = ops.decrypt_group(groups.fetch_encrypted_group(&mut rng, &master).await?).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    anyhow::ensure!(group.members.iter().any(|m| m.aci == me), "{}", trf!("你已经不在这个群组里了", "You're no longer in this group"));
    let admins = group.members.iter().filter(|m| m.role == Role::Administrator).count();
    let my_role = group.members.iter().find(|m| m.aci == me).map(|m| m.role);
    anyhow::ensure!(
        !(my_role == Some(Role::Administrator) && admins == 1 && group.members.len() > 1),
        tr!("你是唯一的管理员，请先在手机上指定新管理员", "You're the only admin: make someone else an admin on your phone first")
    );
    let revision = group.version + 1;
    let actions = group_change::Actions {
        version: revision,
        delete_members: vec![ops.build_remove_member_action(me).map_err(|e| anyhow::anyhow!("{e:?}"))?],
        ..Default::default()
    };
    let change = groups.modify_group(&mut rng, &master, actions).await?;
    // Our copy: no longer a member.
    let mut mine = group.clone();
    mine.version = revision;
    mine.members.retain(|m| m.aci != me);
    let _ = manager.store().save_group(master, mine).await;
    // The others: the signed change, in a group-context message (presage files a copy in
    // each 1:1 chat; those copies go).
    let ts = model::now_millis();
    let message = DataMessage {
        group_v2: Some(GroupContextV2 { master_key: Some(master.to_vec()), revision: Some(revision), group_change: Some(change.encode_to_vec()) }),
        timestamp: Some(ts),
        ..Default::default()
    };
    let mut told = 0;
    for m in group.members.iter().filter(|m| m.aci != me) {
        let to = ServiceId::Aci(m.aci);
        if manager.send_message(to, message.clone(), ts).await.is_ok() {
            told += 1;
        }
        delete_messages(manager, &Thread::Contact(to), &[(ts, Vec::new())], cache).await;
    }
    crate::prefs::diag(&format!("left a group at revision {revision}; told {told} member(s)"));
    Ok(())
}

/// Block or unblock: the phone takes a blocked-list sync as the whole list (anyone left out is
/// unblocked), so the list is read fresh and complete from the storage service, where the phone
/// keeps it, and nothing is sent unless every record came back.
async fn set_blocked(manager: &mut Manager<AppStore, Registered>, key: &str, blocked: bool) -> anyhow::Result<()> {
    use presage::libsignal_service::StorageService;
    use presage::libsignal_service::master_key::StorageServiceKey;
    use presage::libsignal_service::prelude::Uuid;
    use presage::libsignal_service::proto::{SyncMessage, manifest_record, storage_record, sync_message};
    let thread = parse_key(key).context(tr!("未知会话", "Unknown chat"))?;
    let master = manager.store().fetch_master_key().await.map_err(|e| anyhow::anyhow!("{e}"))?.context(tr!("没有主密钥", "No master key"))?;
    let push = crate::transfer::push_service(manager)?;
    let storage = StorageService::new(push, StorageServiceKey::from_master_key(&master)).await?;
    let manifest = storage.manifest().await?;
    use manifest_record::identifier::Type;
    let ids: Vec<Vec<u8>> = manifest.identifiers.iter().filter(|id| matches!(id.r#type(), Type::Contact | Type::Groupv2 | Type::Groupv1)).map(|id| id.raw.clone()).collect();
    let mut list = sync_message::Blocked::default();
    let mut read = 0usize;
    // The contact's number, as its record has it (a block by number has to go too).
    let target = match &thread {
        Thread::Contact(id) => Some(id.raw_uuid()),
        Thread::Group(_) => None,
    };
    let mut target_number = None;
    for chunk in ids.chunks(100) {
        let records = storage.read_items(chunk.to_vec(), Some(&manifest.record_ikm)).await.context(tr!("读取屏蔽列表", "Reading the block list"))?;
        read += records.len();
        for r in records {
            match r.record {
                Some(storage_record::Record::Contact(c)) => {
                    let uuid = c.aci.parse::<Uuid>().ok().or_else(|| Uuid::from_slice(&c.aci_binary).ok());
                    if uuid.is_some() && uuid == target && !c.e164.is_empty() {
                        target_number = Some(c.e164.clone());
                    }
                    if !c.blocked {
                        continue;
                    }
                    if let Some(u) = uuid {
                        list.acis.push(u.to_string());
                        list.acis_binary.push(u.as_bytes().to_vec());
                    }
                    if !c.e164.is_empty() {
                        list.numbers.push(c.e164.clone());
                    }
                }
                Some(storage_record::Record::GroupV2(g)) if g.blocked => {
                    if let Ok(m) = <[u8; 32]>::try_from(g.master_key.as_slice()) {
                        list.group_ids.push(group_identifier(&m).to_vec());
                    }
                }
                Some(storage_record::Record::GroupV1(g)) if g.blocked => list.group_ids.push(g.id.clone()),
                _ => {}
            }
        }
    }
    anyhow::ensure!(read == ids.len(), "{}", trf!("屏蔽列表不完整（{read}/{}），没有改动", "The block list came back incomplete ({read}/{}); nothing changed", ids.len()));
    match &thread {
        Thread::Contact(id) => {
            let uuid = id.raw_uuid();
            let (s, b) = (uuid.to_string(), uuid.as_bytes().to_vec());
            list.acis.retain(|a| *a != s);
            list.acis_binary.retain(|a| *a != b);
            if let Some(n) = &target_number {
                list.numbers.retain(|x| x != n);
            }
            if blocked {
                list.acis.push(s);
                list.acis_binary.push(b);
            }
        }
        Thread::Group(m) => {
            let gid = group_identifier(m).to_vec();
            list.group_ids.retain(|g| *g != gid);
            if blocked {
                list.group_ids.push(gid);
            }
        }
    }
    let mut store = manager.store().clone();
    store.set_blocked(&thread, blocked).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    let me = manager.registration_data().service_ids.aci;
    let now = model::now_millis();
    let sync = SyncMessage { content: Some(sync_message::Content::Blocked(list)), ..Default::default() };
    manager.send_message(ServiceId::Aci(me.into()), sync, now).await?;
    crate::prefs::diag(&format!("{} a chat; blocked-list sync sent", if blocked { "blocked" } else { "unblocked" }));
    Ok(())
}

/// A conversation's details: profile about, safety number and shared groups for a person;
/// description, members and requests for a group.
async fn details(manager: &mut Manager<AppStore, Registered>, key: &str, names: &Names) -> model::Details {
    let mut d = model::Details { key: key.to_string(), ..Default::default() };
    match parse_key(key) {
        Some(Thread::Contact(id)) => {
            let uuid = id.raw_uuid();
            if let Ok(Some(pk)) = manager.store().profile_key(&id).await
                && let Ok(p) = manager.retrieve_profile_by_uuid(uuid, pk).await
            {
                d.about = [p.about_emoji.unwrap_or_default(), p.about.unwrap_or_default()].join(" ").trim().to_string();
            }
            d.safety = safety_number(manager, uuid).await;
            d.timer = manager.store().expire_timer(&Thread::Contact(id)).await.ok().flatten().map_or(0, |(t, _)| t);
            if let Ok(groups) = manager.store().groups().await {
                for (master, g) in groups.flatten() {
                    if g.members.iter().any(|m| ServiceId::Aci(m.aci).raw_uuid() == uuid) {
                        d.common_groups.push((thread_key(&Thread::Group(master)), g.title));
                    }
                }
            }
        }
        Some(Thread::Group(master)) => {
            if let Ok(Some(g)) = manager.store().group(master).await {
                d.description = g.description.clone().unwrap_or_default();
                d.requests = g.pending_members.len() + g.requesting_members.len();
                d.timer = g.disappearing_messages_timer.as_ref().map_or(0, |t| t.duration);
                for m in &g.members {
                    let uuid = ServiceId::Aci(m.aci).raw_uuid();
                    let me = names.me == Some(uuid);
                    d.members.push(model::MemberRow {
                        key: thread_key(&Thread::Contact(ServiceId::Aci(m.aci))),
                        name: if me { tr!("您", "You").into() } else { names.name(&uuid) },
                        admin: m.role == presage::libsignal_service::groups_v2::Role::Administrator,
                        label: model::member_label(m.label.as_deref(), m.label_emoji.as_deref()).unwrap_or_default(),
                        me,
                    });
                }
                // Signal's order: you, then admins, then everyone by name.
                d.members.sort_by(|a, b| b.me.cmp(&a.me).then(b.admin.cmp(&a.admin)).then(a.name.cmp(&b.name)));
                use presage::libsignal_service::groups_v2::AccessRequired as A;
                d.admin = d.members.iter().any(|m| m.me && m.admin);
                if let Some(ac) = &g.access_control {
                    d.edit_admin_only = ac.attributes == A::Administrator;
                    d.add_admin_only = ac.members == A::Administrator;
                    d.link = crate::groups::invite_link(master, &g.invite_link_password, &ac.add_from_invite_link);
                    d.link_approval = ac.add_from_invite_link == A::Administrator;
                }
            }
        }
        None => {}
    }
    d
}

/// A finished call as Signal's call log has it (`CallEvent`): told to our other devices, so the
/// phone's log has it too, and kept in the chat. Kept here even when telling them fails.
async fn log_call(manager: &mut Manager<AppStore, Registered>, names: &Names, record: &crate::call::Record) -> Option<(Thread, Msg)> {
    use presage::libsignal_service::prelude::Uuid;
    use presage::proto::sync_message::{CallEvent, call_event};
    let peer: Uuid = record.peer.parse().ok()?;
    let event = CallEvent {
        conversation_id: Some(peer.as_bytes().to_vec()),
        call_id: Some(record.call_id),
        timestamp: Some(record.started_ms),
        r#type: Some(if record.media == crate::call::Media::Video { call_event::Type::VideoCall } else { call_event::Type::AudioCall } as i32),
        direction: Some(if record.incoming { call_event::Direction::Incoming } else { call_event::Direction::Outgoing } as i32),
        event: Some(if record.accepted { call_event::Event::Accepted } else { call_event::Event::NotAccepted } as i32),
    };
    let content = match manager.send_call_event(event.clone()).await {
        Ok(content) => content,
        Err(e) => {
            crate::prefs::diag(&format!("call: couldn't tell our other devices: {e}"));
            let me = manager.registration_data().service_ids.aci;
            let at = chrono::DateTime::from_timestamp_millis(record.started_ms as i64).unwrap_or_default();
            let content = presage::libsignal_service::content::Content {
                metadata: presage::libsignal_service::content::Metadata {
                    sender: ServiceId::Aci(me.into()),
                    sender_device: manager.device_id(),
                    destination: ServiceId::Aci(me.into()),
                    server_guid: None,
                    client_timestamp: at,
                    server_timestamp: at,
                    needs_receipt: false,
                    unidentified_sender: false,
                    was_plaintext: false,
                    pni_verified: None,
                },
                body: presage::libsignal_service::content::ContentBody::SynchronizeMessage(presage::proto::SyncMessage { content: Some(presage::proto::sync_message::Content::CallEvent(event)), ..Default::default() }),
            };
            let thread = Thread::Contact(ServiceId::Aci(peer.into()));
            let store = manager.store().clone();
            if let Err(e) = store.save_message(&thread, content.clone()).await {
                crate::prefs::diag(&format!("call: couldn't keep the call's line: {e}"));
            }
            content
        }
    };
    let (thread, msg) = model::call_line(&content, names)?;
    Some((thread?, msg))
}

/// Signal's relay servers as RingRTC takes them, as Signal Desktop lists them: each relay
/// by its addresses under its host name (so TLS checks the name), then by its names.
fn ice_servers(relays: Vec<presage::libsignal_service::websocket::calling::TurnServer>) -> Vec<crate::call::IceServer> {
    relays
        .into_iter()
        .flat_map(|r| {
            let by_ip = crate::call::IceServer { username: r.username.clone(), password: r.password.clone(), hostname: r.hostname.clone().unwrap_or_default(), urls: r.urls_with_ips };
            let by_name = crate::call::IceServer { username: r.username, password: r.password, hostname: String::new(), urls: r.urls };
            [by_ip, by_name]
        })
        .filter(|s| !s.urls.is_empty())
        .collect()
}

/// The call signaling in `content`, each piece as an `Event::CallSignal` (none for a message
/// meant for another of our devices).
async fn call_signals(manager: &Manager<AppStore, Registered>, content: &presage::libsignal_service::content::Content) -> Vec<Event> {
    use presage::libsignal_service::content::ContentBody;
    use presage::libsignal_service::protocol::{IdentityKeyStore as _, ProtocolAddress};
    use presage::store::Store as _;
    let ContentBody::CallMessage(cm) = &content.body else { return Vec::new() };
    let ours = u32::from(manager.device_id());
    if cm.destination_device_id.is_some_and(|d| d != ours) {
        return Vec::new();
    }
    let signals = crate::call::from_proto(cm);
    if signals.is_empty() {
        return Vec::new();
    }
    // The identity keys without their type byte, as RingRTC (and Signal Desktop) take them.
    let ps = manager.store().aci_protocol_store();
    let sender = &content.metadata.sender;
    let their = ps.get_identity(&ProtocolAddress::new(sender.service_id_string(), content.metadata.sender_device)).await.ok().flatten();
    let our = ps.get_identity_key_pair().await.ok();
    let (Some(their), Some(our)) = (their, our) else {
        crate::prefs::diag("call: signaling dropped: an identity key is missing");
        return Vec::new();
    };
    let (their_key, our_key) = (hex::encode(their.public_key().public_key_bytes()), hex::encode(our.identity_key().public_key().public_key_bytes()));
    let age_ms = model::now_millis().saturating_sub(content.metadata.server_timestamp.timestamp_millis().max(0) as u64);
    let from = sender.raw_uuid().to_string();
    let device = u32::from(content.metadata.sender_device);
    signals.into_iter().map(|(call_id, signal)| Event::CallSignal { from: from.clone(), device, call_id, signal, age_ms, their_key: their_key.clone(), our_key: our_key.clone() }).collect()
}

/// The safety number with a person (version 2, ACI-based, as Signal shows it).
async fn safety_number(manager: &Manager<AppStore, Registered>, uuid: presage::libsignal_service::prelude::Uuid) -> Option<String> {
    use presage::libsignal_service::protocol::{DeviceId, Fingerprint, IdentityKeyStore as _, ProtocolAddress};
    use presage::store::Store as _;
    let me = names_me(manager)?;
    let ps = manager.store().aci_protocol_store();
    let local = ps.get_identity_key_pair().await.ok()?;
    let remote_addr = ProtocolAddress::new(ServiceId::Aci(uuid.into()).service_id_string(), DeviceId::try_from(1u32).ok()?);
    let remote = ps.get_identity(&remote_addr).await.ok()??;
    let local_id = ServiceId::Aci(me.into()).service_id_binary();
    let remote_id = ServiceId::Aci(uuid.into()).service_id_binary();
    let fp = Fingerprint::new(2, 5200, &local_id, local.identity_key(), &remote_id, &remote).ok()?;
    let digits = fp.display.to_string();
    Some(digits.as_bytes().chunks(5).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(" "))
}

fn names_me(manager: &Manager<AppStore, Registered>) -> Option<presage::libsignal_service::prelude::Uuid> {
    Some(manager.registration_data().service_ids.aci)
}

/// One badge image from Signal's static badge server (its own CA, so through libsignal's
/// client), kept in the encrypted cache.
async fn badge_file(push: &presage::libsignal_service::push_service::PushService, file: &str, cache: Option<&crate::cache::Cache>) -> Option<Vec<u8>> {
    use presage::libsignal_service::configuration::Endpoint;
    use presage::libsignal_service::push_service::HttpAuthOverride;
    let ck = format!("badge-{file}");
    if let Some(b) = cache.and_then(|c| c.get(&ck)) {
        return Some(b);
    }
    let url = url::Url::parse(&format!("https://updates2.signal.org/static/badges/{file}")).ok()?;
    let resp = push.request(crate::transfer::reqwest_get(), Endpoint::Absolute(url), HttpAuthOverride::Unidentified).ok()?.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?.to_vec();
    if let Some(c) = cache {
        c.put(&ck, &bytes);
    }
    Some(bytes)
}

/// Donor badges: presage's decrypted profile drops them, so read the profile's `badges` from
/// the server's answer directly, and the badge image from Signal's static CDN.
async fn badges(
    manager: &Manager<AppStore, Registered>,
    people: Vec<(String, presage::libsignal_service::prelude::Uuid, presage::libsignal_service::prelude::ProfileKey)>,
    out: &Out,
    faces: &mut faces::Faces,
) {
    use presage::libsignal_service::configuration::Endpoint;
    use presage::libsignal_service::protocol::Aci;
    use presage::libsignal_service::push_service::HttpAuthOverride;
    let Ok(push) = crate::transfer::push_service(manager) else { return };
    let cache = crate::cache::Cache::open();
    let mut images: HashMap<String, (Vec<u8>, Vec<u8>)> = HashMap::new();
    let (mut asked, mut with_badge) = (0, 0);
    let mut seen: Vec<String> = Vec::new();
    for (key, uuid, pk) in people {
        let aci = Aci::from(uuid);
        let Ok(version) = bincode::serialize(&pk.get_profile_key_version(aci)) else { continue };
        let Ok(version) = String::from_utf8(version) else { continue };
        let path = format!("/v1/profile/{}/{version}", aci.service_id_string());
        let Ok(req) = push.request(crate::transfer::reqwest_get(), Endpoint::service(path), HttpAuthOverride::NoOverride) else { continue };
        let Ok(resp) = req.send().await else { continue };
        asked += 1;
        if !resp.status().is_success() {
            continue;
        }
        let Ok(body) = resp.bytes().await else { continue };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) else { continue };
        // Read this profile: whatever badge it lacks now goes.
        seen.push(key.clone());
        // Others' profiles list only the badges they show (no `visible` field).
        let Some(b) = v["badges"].as_array().and_then(|bs| bs.iter().find(|b| b["visible"].as_bool().unwrap_or(true))) else { continue };
        let id = b["id"].as_str().unwrap_or_default().to_string();
        let name = b["name"].as_str().unwrap_or_default().to_string();
        // Signal Desktop's avatar badge: the largest of `svgs` (16, 24, 36 pt), per theme.
        let Some(svg) = b["svgs"].as_array().and_then(|s| s.last()) else { continue };
        let (Some(dark), Some(light)) = (svg["dark"].as_str(), svg["light"].as_str()) else { continue };
        with_badge += 1;
        if !images.contains_key(&id) {
            let (Some(d), Some(l)) = (badge_file(&push, dark, cache.as_ref()).await, badge_file(&push, light, cache.as_ref()).await) else {
                crate::prefs::diag("badges: image download failed");
                continue;
            };
            images.insert(id.clone(), (d, l));
        }
        let (d, l) = images[&id].clone();
        faces.badge(out, &key, faces::BadgeRef { name: name.clone(), dark: dark.to_string(), light: light.to_string() }, d, l);
    }
    // Badges gone from profiles we could read leave the cache too.
    faces.drop_badges_except(&seen, out);
    crate::prefs::diag(&format!("badges: profiles asked {asked}, with a badge {with_badge}"));
}

async fn mark_read(manager: &mut Manager<AppStore, Registered>, names: &Names, entries: Vec<(String, u64)>, receipts: bool) -> anyhow::Result<()> {
    use presage::proto::{ReceiptMessage, SyncMessage, receipt_message, sync_message};
    let now = model::now_millis();
    if receipts && manager.settings().read_receipts {
        let mut by_sender: HashMap<String, Vec<u64>> = HashMap::new();
        for (aci, ts) in &entries {
            by_sender.entry(aci.clone()).or_default().push(*ts);
        }
        for (aci, timestamps) in by_sender {
            if let Some(id) = ServiceId::parse_from_service_id_string(&aci) {
                let receipt = ReceiptMessage { r#type: Some(receipt_message::Type::Read as i32), timestamp: timestamps };
                manager.send_message(id, receipt, now).await?;
            }
        }
    }
    // Tell our other devices (the phone) these are read.
    if let Some(me) = names.me {
        let read = entries
            .iter()
            .filter_map(|(aci, ts)| {
                let uuid = presage::libsignal_service::prelude::Uuid::parse_str(aci).ok()?;
                Some(sync_message::Read { sender_aci: Some(aci.clone()), sender_aci_binary: Some(uuid.as_bytes().to_vec()), timestamp: Some(*ts) })
            })
            .collect();
        let sync = SyncMessage { read, ..Default::default() };
        manager.send_message(ServiceId::Aci(me.into()), sync, now).await?;
    }
    Ok(())
}

async fn send_typing(manager: &mut Manager<AppStore, Registered>, thread: &str, started: bool) -> anyhow::Result<()> {
    use presage::proto::{TypingMessage, typing_message};
    let now = model::now_millis();
    let action = if started { typing_message::Action::Started } else { typing_message::Action::Stopped } as i32;
    match parse_key(thread) {
        Some(Thread::Contact(id)) => {
            manager.send_message(id, TypingMessage { timestamp: Some(now), action: Some(action), group_id: None }, now).await?;
        }
        Some(Thread::Group(key)) => {
            let id = group_identifier(&key).to_vec();
            manager.send_message_to_group(&key, TypingMessage { timestamp: Some(now), action: Some(action), group_id: Some(id) }, now).await?;
        }
        None => {}
    }
    Ok(())
}

fn group_identifier(master: &[u8; 32]) -> [u8; 32] {
    use presage::libsignal_service::zkgroup::groups::{GroupMasterKey, GroupSecretParams};
    GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*master)).get_group_identifier()
}

async fn send_files(
    manager: &mut Manager<AppStore, Registered>,
    thread: &str,
    paths: Vec<PathBuf>,
    text: String,
    kind: model::SendKind,
    ts: u64,
) -> anyhow::Result<()> {
    use model::SendKind;
    let voice = kind == SendKind::Voice;
    use presage::libsignal_service::sender::AttachmentSpec;
    let mut specs = Vec::new();
    for path in paths {
        let data = std::fs::read(&path).with_context(|| trf!("读取 {}", "Reading {}", path.display()))?;
        // Voice notes go as the phones send theirs: "audio/aac", no file name, the voice flag.
        let (width, height) = match kind {
            SendKind::Gif(w, h) => (Some(w), Some(h)),
            _ => (None, None),
        };
        let spec = AttachmentSpec {
            content_type: match kind {
                SendKind::Voice => "audio/aac".into(),
                SendKind::Gif(..) => "video/mp4".into(),
                SendKind::Files => mime_guess::from_path(&path).first_or_octet_stream().to_string(),
            },
            length: data.len(),
            file_name: if kind == SendKind::Files { path.file_name().map(|n| n.to_string_lossy().into_owned()) } else { None },
            preview: None,
            voice_note: voice.then_some(true),
            borderless: None,
            width,
            height,
            caption: None,
            blur_hash: None,
        };
        specs.push((spec, data));
    }
    let mut pointers = manager
        .upload_attachments(specs)
        .await?
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| anyhow::anyhow!("{}", trf!("上传失败：{e:?}", "Upload failed: {e:?}")))?;
    // AttachmentPointer.Flags.GIF: the apps loop it silently, as a GIF.
    if matches!(kind, SendKind::Gif(..)) {
        for p in &mut pointers {
            p.flags = Some(p.flags.unwrap_or(0) | 8);
        }
    }
    let message = DataMessage {
        body: (!text.is_empty()).then_some(text),
        attachments: pointers,
        timestamp: Some(ts),
        ..Default::default()
    };
    match parse_key(thread) {
        Some(Thread::Contact(id)) => manager.send_message(id, message, ts).await.map(|_| ())?,
        Some(Thread::Group(key)) => manager.send_message_to_group(&key, message, ts).await.map(|_| ())?,
        None => anyhow::bail!("{}", trf!("未知会话", "Unknown chat")),
    }
    Ok(())
}

/// Messages containing `query` (any case), newest first, in one chat or in all: the text as
/// shown (latest edit), leaving out deleted and expired ones.
async fn search(manager: Manager<AppStore, Registered>, names: Names, seq: u64, query: String, thread: Option<String>, out: Out) {
    let keys: Vec<String> = match thread {
        Some(k) => vec![k],
        None => threads(&manager, &names).await.into_iter().map(|t| t.key).collect(),
    };
    let hits = find_messages(&manager, &names, &query, &keys).await;
    out.send(Event::SearchHits { seq, hits });
}

/// The messages in these chats containing `query`, newest first (at most 300).
async fn find_messages(manager: &Manager<AppStore, Registered>, names: &Names, query: &str, keys: &[String]) -> Vec<model::SearchHit> {
    const MAX: usize = 300;
    let started = std::time::Instant::now();
    let starts = crate::prefs::Expiry::load();
    let now = model::now_millis();
    let (mut hits, mut scanned) = (Vec::new(), 0usize);
    for key in keys {
        let Some(th) = parse_key(key) else { continue };
        let Ok(iter) = manager.store().messages(&th, MessagesQueryParams::from(..)).await else { continue };
        let mut msgs = Vec::new();
        let mut edits: HashMap<u64, (u64, String, String)> = HashMap::new();
        for c in iter.flatten() {
            scanned += 1;
            if let Some((_, target, author, body, _)) = model::edit(&c, names) {
                let at = c.metadata.client_timestamp.timestamp_millis() as u64;
                if edits.get(&target).is_none_or(|(t, ..)| *t < at) {
                    edits.insert(target, (at, author, body));
                }
            } else if let Some((_, m)) = model::text_message(&c, names) {
                msgs.push(m);
            }
        }
        for mut m in msgs {
            if let Some((_, author, body)) = edits.get(&m.ts)
                && *author == m.sender_aci
            {
                m.body = body.clone();
            }
            if !m.notice && !m.deleted && !model::expired(&m, starts.get(&m.id).copied(), now) && model::contains_folded(&m.body, query) {
                hits.push(model::SearchHit { thread: key.clone(), id: m.id, ts: m.ts, sender: m.sender, sender_aci: m.sender_aci, mine: m.mine, body: m.body });
            }
        }
        tokio::task::yield_now().await;
    }
    hits.sort_by_key(|h| std::cmp::Reverse(h.ts));
    hits.truncate(MAX);
    crate::prefs::diag(&format!("search: {} chats, {scanned} rows, {} hits, {} ms", keys.len(), hits.len(), started.elapsed().as_millis()));
    hits
}

/// Linking codes shown in a row before the person asks for another (Signal Desktop's six).
const LINK_ROTATIONS: u32 = 6;

/// Wait for "show a linking code"; false when the app is gone.
async fn link_asked(cmds: &mut tmpsc::UnboundedReceiver<Cmd>) -> bool {
    loop {
        match cmds.recv().await {
            Some(Cmd::Link) => return true,
            Some(_) => continue,
            None => return false,
        }
    }
}

/// A linking attempt that ended with its code unscanned: the server closed the code's
/// connection (it does after 90 s) before a phone sent anything.
fn link_expired<E: std::error::Error>(e: &presage::Error<E>) -> bool {
    use presage::libsignal_service::provisioning::ProvisioningError as P;
    matches!(e, presage::Error::NoProvisioningMessageReceived | presage::Error::ProvisioningError(P::MissingMessage | P::WsClosing | P::WsError { .. }))
}

/// Installed packs come with their images; packs only met in chats (most recent first, up to a
/// limit) are fetched from the sticker CDN and kept in the encrypted cache. Nothing is installed
/// here unasked: installing also installs on the phone (only a pack's "添加表情" does).
async fn load_stickers(
    manager: Manager<AppStore, Registered>,
    keys: Vec<String>,
    names: Names,
    out: Out,
    cache: std::rc::Rc<Option<crate::cache::Cache>>,
) {
    const MET_PACKS: usize = 24;
    let mut packs: Vec<model::PackView> = Vec::new();
    let mut images: Vec<(String, Vec<u8>)> = Vec::new();
    if let Ok(iter) = manager.store().sticker_packs().await {
        for pack in iter.flatten() {
            let (id, key) = (hex::encode(&pack.id), hex::encode(&pack.key));
            for st in &pack.manifest.stickers {
                if let Some(b) = &st.bytes {
                    images.push((format!("stk:{id}:{}", st.id), b.clone()));
                }
            }
            packs.push(pack_view(&id, &key, &pack.manifest, true));
        }
    }
    // Stickers in chats, newest first.
    let mut seen: Vec<(u64, model::StickerRef, bool)> = Vec::new();
    for key in &keys {
        let Some(thread) = parse_key(key) else { continue };
        let Ok(iter) = manager.store().messages(&thread, MessagesQueryParams::from(..).limit(HISTORY)).await else { continue };
        for c in iter.flatten() {
            if let Some((dm, mine)) = model::data_message_of(&c, &names)
                && let Some(st) = model::sticker_of(dm)
            {
                use presage::store::ContentExt as _;
                seen.push((c.timestamp(), st, mine));
            }
        }
    }
    seen.sort_by(|a, b| b.0.cmp(&a.0));
    let mut recent: Vec<model::StickerRef> = Vec::new();
    for (_, st, mine) in &seen {
        if *mine && !recent.contains(st) && recent.len() < 16 {
            recent.push(st.clone());
        }
    }
    let mut met: Vec<(String, String)> = Vec::new();
    for (_, st, _) in &seen {
        if !packs.iter().any(|p| p.id == st.pack_id) && !met.iter().any(|(id, _)| *id == st.pack_id) && met.len() < MET_PACKS {
            met.push((st.pack_id.clone(), st.pack_key.clone()));
        }
    }
    for st in &recent {
        if !met.iter().any(|(id, _)| *id == st.pack_id) && !packs.iter().any(|p| p.id == st.pack_id) {
            met.push((st.pack_id.clone(), st.pack_key.clone()));
        }
    }
    let mut met_views = Vec::new();
    for (id, key) in &met {
        let Some(manifest) = pack_manifest(&manager, id, key, &cache).await else { continue };
        met_views.push(pack_view(id, key, &manifest, false));
    }
    let installed = packs.len();
    packs.extend(met_views);
    crate::prefs::diag(&format!("stickers: installed packs {installed}, packs met in chats {}, stickers seen {}, recent mine {}", packs.len() - installed, seen.len(), recent.len()));
    out.send(Event::Stickers { recent: recent.clone(), packs: packs.clone() });
    for (key, bytes) in images {
        out.send(Event::StickerImage { key, bytes });
    }
    // Covers and recent ones first, so the shelf fills in where the eye is.
    let mut wanted: Vec<model::StickerRef> = recent;
    wanted.extend(packs.iter().filter_map(|p| p.cover.clone().or_else(|| p.stickers.first().cloned())));
    wanted.extend(packs.iter().flat_map(|p| p.stickers.iter().cloned()));
    let mut done = std::collections::HashSet::new();
    for st in wanted {
        if !done.insert(st.key()) {
            continue;
        }
        if let Some(bytes) = sticker_bytes(&manager, &st, &cache).await {
            out.send(Event::StickerImage { key: st.key(), bytes });
        }
    }
}

fn pack_view(id: &str, key: &str, m: &presage::store::StickerPackManifest, installed: bool) -> model::PackView {
    model::PackView {
        id: id.to_string(),
        title: m.title.clone(),
        author: m.author.clone(),
        cover: m.cover.as_ref().map(|c| model::StickerRef { pack_id: id.into(), pack_key: key.into(), id: c.id, emoji: c.emoji.clone().unwrap_or_default() }),
        stickers: m.stickers.iter().map(|st| model::StickerRef { pack_id: id.into(), pack_key: key.into(), id: st.id, emoji: st.emoji.clone().unwrap_or_default() }).collect(),
        installed,
    }
}

/// A pack for its preview: installed (with its images), else from the sticker CDN (kept in
/// the encrypted cache). Then each sticker's image the app doesn't hold, cover first.
async fn open_pack(
    manager: Manager<AppStore, Registered>,
    id: String,
    key: String,
    held: Vec<String>,
    out: Out,
    cache: std::rc::Rc<Option<crate::cache::Cache>>,
) {
    let installed = match hex::decode(&id) {
        Ok(raw) => manager.store().sticker_pack(&raw).await.ok().flatten(),
        Err(_) => None,
    };
    let is_installed = installed.is_some();
    let manifest = match installed {
        Some(p) => Some(p.manifest),
        None => pack_manifest(&manager, &id, &key, &cache).await,
    };
    let Some(manifest) = manifest else {
        crate::prefs::diag("sticker pack: couldn't load a pack's manifest");
        out.send(Event::StickerPack { id, pack: None });
        return;
    };
    let pack = pack_view(&id, &key, &manifest, is_installed);
    out.send(Event::StickerPack { id, pack: Some(pack.clone()) });
    let mut wanted: Vec<model::StickerRef> = pack.cover.clone().into_iter().collect();
    wanted.extend(pack.stickers.iter().cloned());
    let mut done: std::collections::HashSet<String> = held.into_iter().collect();
    for st in wanted {
        if !done.insert(st.key()) {
            continue;
        }
        if let Some(bytes) = sticker_bytes(&manager, &st, &cache).await {
            out.send(Event::StickerImage { key: st.key(), bytes });
        }
    }
}

/// An attachment from the server.
async fn download(m: &Manager<AppStore, Registered>, pointer: &presage::proto::AttachmentPointer) -> Result<Vec<u8>, String> {
    // presage checks the ciphertext digest; history-transfer pointers have none or one for
    // another upload. The attachment HMAC authenticates either way.
    let presage_first = pointer.digest.as_ref().is_some_and(|d| !d.is_empty());
    let mut result = if presage_first { m.get_attachment(pointer).await.map_err(|e| e.to_string()) } else { Err(String::new()) };
    if result.is_err() {
        result = crate::transfer::download_attachment(m, pointer).await.map_err(|e| format!("{e:#}"));
    }
    result
}

async fn pack_manifest(
    manager: &Manager<AppStore, Registered>,
    id: &str,
    key: &str,
    cache: &Option<crate::cache::Cache>,
) -> Option<presage::store::StickerPackManifest> {
    let ck = format!("stkpack-{id}");
    if let Some(m) = cache.as_ref().and_then(|c| c.get(&ck)).and_then(|b| serde_json::from_slice(&b).ok()) {
        return Some(m);
    }
    let m = manager.sticker_pack_manifest(&hex::decode(id).ok()?, &hex::decode(key).ok()?).await.ok()?;
    if let (Some(c), Ok(b)) = (cache.as_ref(), serde_json::to_vec(&m)) {
        c.put(&ck, &b);
    }
    Some(m)
}

/// A sticker's image: installed pack, then the cache, then the sticker CDN.
async fn sticker_bytes(manager: &Manager<AppStore, Registered>, st: &model::StickerRef, cache: &Option<crate::cache::Cache>) -> Option<Vec<u8>> {
    let id = hex::decode(&st.pack_id).ok()?;
    if let Ok(Some(pack)) = manager.store().sticker_pack(&id).await
        && let Some(b) = pack.manifest.stickers.iter().find(|s| s.id == st.id).and_then(|s| s.bytes.clone())
    {
        return Some(b);
    }
    let ck = format!("stk-{}-{}", st.pack_id, st.id);
    if let Some(b) = cache.as_ref().and_then(|c| c.get(&ck)) {
        return Some(b);
    }
    let b = manager.download_sticker(&id, &hex::decode(&st.pack_key).ok()?, st.id).await.ok()?;
    if let Some(c) = cache.as_ref() {
        c.put(&ck, &b);
    }
    Some(b)
}

async fn send_sticker(
    manager: &mut Manager<AppStore, Registered>,
    thread: &str,
    st: &model::StickerRef,
    ts: u64,
    cache: &Option<crate::cache::Cache>,
) -> anyhow::Result<()> {
    use presage::libsignal_service::sender::AttachmentSpec;
    let bytes = sticker_bytes(manager, st, cache).await.context(tr!("取不到贴纸", "Couldn't fetch the sticker"))?;
    let content_type = if bytes.starts_with(b"\x89PNG") { "image/png" } else { "image/webp" };
    let spec = AttachmentSpec {
        content_type: content_type.into(),
        length: bytes.len(),
        file_name: None,
        preview: None,
        voice_note: None,
        borderless: Some(true),
        width: None,
        height: None,
        caption: None,
        blur_hash: None,
    };
    let pointer = manager
        .upload_attachments(vec![(spec, bytes)])
        .await?
        .into_iter()
        .next()
        .context(tr!("上传失败", "Upload failed"))?
        .map_err(|e| anyhow::anyhow!("{}", trf!("上传失败：{e:?}", "Upload failed: {e:?}")))?;
    let message = DataMessage {
        sticker: Some(presage::proto::data_message::Sticker {
            pack_id: Some(hex::decode(&st.pack_id)?),
            pack_key: Some(hex::decode(&st.pack_key)?),
            sticker_id: Some(st.id),
            data: Some(pointer),
            emoji: (!st.emoji.is_empty()).then(|| st.emoji.clone()),
        }),
        timestamp: Some(ts),
        ..Default::default()
    };
    match parse_key(thread) {
        Some(Thread::Contact(id)) => manager.send_message(id, message, ts).await.map(|_| ())?,
        Some(Thread::Group(key)) => manager.send_message_to_group(&key, message, ts).await.map(|_| ())?,
        None => anyhow::bail!("{}", trf!("未知会话", "Unknown chat")),
    }
    Ok(())
}

pub async fn open(path: &std::path::Path, passphrase: &str) -> anyhow::Result<AppStore> {
    let store = AppStore::open_with_passphrase(&path.to_string_lossy(), Some(passphrase), OnNewIdentity::Trust).await?;
    // SQLCipher reports a wrong key on first read.
    store.is_registered().await;
    store.load_registration_data().await.map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(store)
}

/// The waits between tries to connect, in seconds: Signal Desktop's.
const RECONNECT_WAITS: [u64; 9] = [1, 2, 3, 5, 8, 13, 21, 34, 55];
/// A try to connect still unanswered by then is given up (a dead route can hang it).
const CONNECT_WITHIN: Duration = Duration::from_secs(30);

/// Show the background-sync banner only when catch-up actually takes a moment (avoids
/// flashing it on a nearly empty queue), then update it at a calm cadence.
const CATCHUP_SHOW_AFTER: Duration = Duration::from_millis(300);
const CATCHUP_SHOW_COUNT: usize = 15;
const CATCHUP_REPORT_EVERY: Duration = Duration::from_millis(200);

/// Everything gathered while draining the server's offline queue (before `QueueEmpty`),
/// flushed to disk and the UI in one batch so the chat list, open chat and notifications
/// stay calm until the queue is caught up.
struct CatchUp {
    started: std::time::Instant,
    last_report: Option<std::time::Instant>,
    envelopes: usize,
    touched: std::collections::HashSet<String>,
    incoming_ts: HashMap<String, Vec<u64>>,
    known_threads: std::collections::HashSet<String>,
    receipts: HashMap<u64, u8>,
    receipts_by: Vec<(u64, String, u8)>,
    read_up_to: HashMap<String, u64>,
    viewed_once: Vec<String>,
    requests: Vec<(String, bool)>,
}

impl CatchUp {
    fn new(now: std::time::Instant) -> Self {
        Self {
            started: now,
            last_report: None,
            envelopes: 0,
            touched: Default::default(),
            incoming_ts: Default::default(),
            known_threads: Default::default(),
            receipts: Default::default(),
            receipts_by: Vec::new(),
            read_up_to: Default::default(),
            viewed_once: Vec::new(),
            requests: Vec::new(),
        }
    }

    fn is_empty(&self) -> bool {
        self.envelopes == 0
    }

    fn record_receipt(&mut self, timestamps: &[u64], who: &str, rank: u8) {
        for &ts in timestamps {
            let e = self.receipts.entry(ts).or_default();
            *e = (*e).max(rank);
            self.receipts_by.push((ts, who.to_string(), rank));
        }
    }

    fn record_read(&mut self, thread: String, ts: u64) {
        let e = self.read_up_to.entry(thread).or_default();
        *e = (*e).max(ts);
    }

    fn record_message(&mut self, thread: String, msg: &Msg) {
        self.known_threads.insert(thread.clone());
        self.touched.insert(thread.clone());
        if !msg.mine && !msg.notice {
            self.incoming_ts.entry(thread).or_default().push(msg.ts);
        }
    }

    fn should_report(&mut self, now: std::time::Instant) -> bool {
        if self.envelopes == 0 {
            return false;
        }
        let due = match self.last_report {
            None => self.envelopes >= CATCHUP_SHOW_COUNT || now.saturating_duration_since(self.started) >= CATCHUP_SHOW_AFTER,
            Some(last) => now.saturating_duration_since(last) >= CATCHUP_REPORT_EVERY,
        };
        if due {
            self.last_report = Some(now);
        }
        due
    }

    fn status_text(&self) -> String {
        trf!("正在同步消息…（已处理 {} 条）", "Syncing messages… ({} so far)", self.envelopes)
    }
}

async fn flush_catchup(catchup: CatchUp, manager: &Manager<AppStore, Registered>, names: &Names, out: &Out) {
    if catchup.is_empty() {
        return;
    }
    if !catchup.known_threads.is_empty() {
        crate::prefs::Known::add_threads(catchup.known_threads);
    }
    crate::prefs::Receipts::raise_map(&catchup.receipts);
    crate::prefs::ReceiptsBy::raise(&catchup.receipts_by);
    crate::prefs::ViewedOnce::add_all(&catchup.viewed_once);
    crate::prefs::diag(&format!(
        "receive: caught up {} envelope(s) across {} chat(s) in {} ms",
        catchup.envelopes,
        catchup.touched.len(),
        catchup.started.elapsed().as_millis(),
    ));
    let threads = threads(manager, names).await;
    out.send(Event::Synced {
        threads,
        touched: catchup.touched,
        incoming_ts: catchup.incoming_ts,
        read_up_to: catchup.read_up_to,
        receipts: catchup.receipts,
        viewed_once: catchup.viewed_once,
        requests: catchup.requests,
    });
}

/// Receive for as long as sr runs, connecting again when the connection drops: after a wait
/// that grows with each failed try, or at once when asked (`again`) or when the network comes
/// back (`way_back`), as Signal Desktop does.
async fn receive_forever(mut manager: Manager<AppStore, Registered>, mut names: Names, out: Out, names_stale: std::rc::Rc<std::cell::Cell<bool>>, renamed: std::rc::Rc<std::cell::Cell<bool>>, again: std::rc::Rc<tokio::sync::Notify>) {
    let mut tries = 0usize;
    // People looked up once already (named or not).
    let mut looked_up: std::collections::HashSet<presage::libsignal_service::prelude::Uuid> = std::collections::HashSet::new();
    loop {
        let wait = RECONNECT_WAITS[tries.min(RECONNECT_WAITS.len() - 1)];
        let attempt = tokio::select! {
            r = tokio::time::timeout(CONNECT_WITHIN, manager.receive_messages()) => r,
            () = again.notified() => {
                crate::prefs::diag("receive: connecting again now");
                tries = 0;
                continue;
            }
        };
        match attempt {
            Ok(Ok(stream)) => {
                tries = 0;
                crate::prefs::diag("receive: connected");
                out.send(Event::Status(tr!("在线", "Online").into()));
                // Before the server's `QueueEmpty`, envelopes are an offline backlog: drain
                // them quietly into the store and flush one settled update at `QueueEmpty`,
                // so the sidebar, open chat and notifications don't thrash.
                let mut catchup = Some(CatchUp::new(std::time::Instant::now()));
                pin_mut!(stream);
                while let Some(item) = stream.next().await {
                    match item {
                        Received::QueueEmpty => {
                            if let Some(c) = catchup.take() {
                                flush_catchup(c, &manager, &names, &out).await;
                            }
                            out.send(Event::Status(tr!("在线 · 已同步", "Online · synced").into()));
                        }
                        Received::DecryptionError(_) => {}
                        Received::Content(content) => {
                            if renamed.replace(false) {
                                names = load_names(&manager).await;
                            }
                            // Someone new (or the other side of a call we made elsewhere): their
                            // name, before their message is shown by it.
                            let mut who = vec![content.metadata.sender.raw_uuid()];
                            if let Some((Some(Thread::Contact(id)), _)) = model::call_line(&content, &names) {
                                who.push(id.raw_uuid());
                            }
                            for u in who {
                                if names.me != Some(u) && !names.by_uuid.contains_key(&u) && looked_up.insert(u) {
                                    let name = match stored_name(&manager, u).await {
                                        Some(name) => Some(name),
                                        None => fetched_name(&mut manager, u).await,
                                    };
                                    if let Some(name) = name {
                                        names.by_uuid.insert(u, name);
                                        names_stale.set(true);
                                    }
                                }
                            }
                            // A call's signaling goes to the call (stale offers are ignored by age).
                            for signal in call_signals(&manager, &content).await {
                                out.send(signal);
                            }
                            if let Some(c) = catchup.as_mut() {
                                c.envelopes += 1;
                                if let Some(th) = note_key_change(&manager, &names, content.metadata.sender.raw_uuid(), None).await {
                                    c.touched.insert(th);
                                }
                                if let Some((status, timestamps)) = model::receipt(&content, &names) {
                                    let who = content.metadata.sender.raw_uuid().to_string();
                                    c.record_receipt(&timestamps, &who, status.rank());
                                } else if model::typing(&content, &names).is_some() {
                                    // Stale offline typing indicators aren't shown.
                                } else if let Some(reads) = model::read_sync(&content, &names) {
                                    for (sender, ts) in reads {
                                        if let Ok(Some(t)) = manager.store().thread_for_sender_and_timestamp(&ServiceId::Aci(sender.into()), ts).await {
                                            c.record_read(thread_key(&t), ts);
                                        }
                                    }
                                } else if let Some((thread, ..)) = model::edit(&content, &names) {
                                    c.touched.insert(thread_key(&thread));
                                } else if let Some((thread, _)) = model::remote_delete(&content, &names) {
                                    c.touched.insert(thread_key(&thread));
                                } else if let Some((thread, _)) = model::reaction(&content, &names) {
                                    c.touched.insert(thread_key(&thread));
                                } else if let Some((key, accepted)) = model::request_answered(&content, &names) {
                                    c.requests.push((key, accepted));
                                } else if let Some(id) = model::view_once_opened(&content, &names) {
                                    c.viewed_once.push(id);
                                } else if let Some((thread, aimed)) = model::aimed(&content, &names) {
                                    let end = matches!(aimed, model::Aimed::End { .. });
                                    c.touched.insert(thread_key(&thread));
                                    if end && let Some((thread, msg)) = model::text_message(&content, &names) {
                                        c.record_message(thread_key(&thread), &msg);
                                    }
                                } else if let Some((Some(thread), msg)) = model::call_line(&content, &names) {
                                    c.record_message(thread_key(&thread), &msg);
                                } else if let Some((thread, msg)) = model::text_message(&content, &names) {
                                    c.record_message(thread_key(&thread), &msg);
                                }
                                if c.should_report(std::time::Instant::now()) {
                                    out.send(Event::Status(c.status_text()));
                                }
                                continue;
                            }
                            // A message from someone is when their key would have changed.
                            note_key_change(&manager, &names, content.metadata.sender.raw_uuid(), Some(&out)).await;
                            if let Some((status, timestamps)) = model::receipt(&content, &names) {
                                crate::prefs::diag(&format!("receipt {:?} for {} message(s), newest {}", status, timestamps.len(), timestamps.iter().max().copied().unwrap_or(0)));
                                crate::prefs::Receipts::raise(&timestamps, status.rank());
                                let who = content.metadata.sender.raw_uuid().to_string();
                                crate::prefs::ReceiptsBy::raise(&timestamps.iter().map(|t| (*t, who.clone(), status.rank())).collect::<Vec<_>>());
                                out.send(Event::Receipt { status, timestamps });
                            } else if let Some((thread, name, aci, started)) = model::typing(&content, &names) {
                                out.send(Event::Typing { thread, name, aci, started });
                            } else if let Some(reads) = model::read_sync(&content, &names) {
                                let mut latest: HashMap<String, u64> = HashMap::new();
                                for (sender, ts) in reads {
                                    if let Ok(Some(t)) = manager.store().thread_for_sender_and_timestamp(&ServiceId::Aci(sender.into()), ts).await {
                                        let e = latest.entry(thread_key(&t)).or_default();
                                        *e = (*e).max(ts);
                                    }
                                }
                                for (thread, ts) in latest {
                                    out.send(Event::ReadUpTo { thread, ts });
                                }
                            } else if let Some((thread, ts, author, body, ranges)) = model::edit(&content, &names) {
                                out.send(Event::Edited { thread: thread_key(&thread), ts, author, body, ranges });
                            } else if let Some((thread, ts)) = model::remote_delete(&content, &names) {
                                out.send(Event::Deleted { thread: thread_key(&thread), ts });
                            } else if let Some((thread, react)) = model::reaction(&content, &names) {
                                out.send(Event::Reaction { thread: thread_key(&thread), react });
                            } else if let Some((key, accepted)) = model::request_answered(&content, &names) {
                                out.send(Event::RequestAnswered { thread: key, accepted });
                            } else if let Some(id) = model::view_once_opened(&content, &names) {
                                crate::prefs::ViewedOnce::add(&id);
                                out.send(Event::ViewedOnce(id));
                            } else if let Some((thread, aimed)) = model::aimed(&content, &names) {
                                let end = matches!(aimed, model::Aimed::End { .. });
                                out.send(Event::Aimed { thread: thread_key(&thread), aimed });
                                if end && let Some((thread, msg)) = model::text_message(&content, &names) {
                                    let row = thread_row(&manager, &thread, &names, Some(&msg)).await;
                                    out.send(Event::Incoming { thread: row, msg });
                                }
                            } else if let Some((Some(thread), msg)) = model::call_line(&content, &names) {
                                crate::prefs::Known::add_thread(&thread_key(&thread));
                                let row = thread_row(&manager, &thread, &names, Some(&msg)).await;
                                out.send(Event::Incoming { thread: row, msg });
                            } else if let Some((thread, msg)) = model::text_message(&content, &names) {
                                crate::prefs::Known::add_thread(&thread_key(&thread));
                                let row = thread_row(&manager, &thread, &names, Some(&msg)).await;
                                out.send(Event::Incoming { thread: row, msg });
                            }
                        }
                    }
                }
                // Dropped mid-catch-up: still show what already made it into the store.
                if let Some(c) = catchup.take() {
                    flush_catchup(c, &manager, &names, &out).await;
                }
                crate::prefs::diag("receive: stream ended");
                out.send(Event::Status(tr!("连接断开，正在重连…", "Disconnected, reconnecting…").into()));
            }
            Ok(Err(e)) => {
                // Refused as a device, not a network failure: as Signal Desktop does, stop
                // and ask for a relink.
                let why = explain(&e);
                if model::deauthorized(&why) {
                    crate::prefs::diag("receive: the server refused this device (unlinked); not reconnecting");
                    out.send(Event::Deauthorized);
                    return;
                }
                crate::prefs::diag(&format!("receive: couldn't connect, again in {wait} s: {why}"));
                out.send(Event::Status(trf!("连接失败：{e}，{wait}s 后重试", "Couldn't connect: {e}; retrying in {wait}s")));
            }
            Err(_) => {
                crate::prefs::diag(&format!("receive: no answer in {} s, again in {wait} s", CONNECT_WITHIN.as_secs()));
                out.send(Event::Status(trf!("连接失败：{} 秒内没有响应，{wait}s 后重试", "Couldn't connect: no answer in {} s; retrying in {wait}s", CONNECT_WITHIN.as_secs())));
            }
        }
        // After a connection that dropped, the first wait (tries is 0 again).
        let wait = RECONNECT_WAITS[tries.min(RECONNECT_WAITS.len() - 1)];
        tries += 1;
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(wait)) => {}
            () = again.notified() => {
                crate::prefs::diag("receive: connecting again now");
                tries = 0;
            }
            () = way_back() => {
                crate::prefs::diag("receive: network back, connecting now");
                tries = 0;
            }
        }
    }
}

/// Where the connection goes; a plain TCP connection to it says the way there is open.
const SERVER: &str = "chat.signal.org:443";
const PROBE_EVERY: Duration = Duration::from_secs(3);

/// While waiting to connect again: returns once the way to the server comes back after being
/// gone (a TCP connection to it every few seconds, nothing sent), so sr connects at once then,
/// as Signal Desktop does when the system says it's online again. A server that answers but
/// won't take us never returns it: that waits out the back-off.
async fn way_back() {
    way_back_to(SERVER, PROBE_EVERY).await;
}

async fn way_back_to(addr: &str, every: Duration) {
    let mut gone = false;
    loop {
        tokio::time::sleep(every).await;
        let open = matches!(tokio::time::timeout(every, tokio::net::TcpStream::connect(addr)).await, Ok(Ok(_)));
        if open && gone {
            return;
        }
        gone |= !open;
    }
}

/// What to call someone the names don't know yet, from the store: their contact's name (saved
/// on first sight, or by a storage sync since), else their stored profile's, as Signal falls
/// back to the name they gave themselves. None when there's nothing better than their id.
async fn stored_name(manager: &Manager<AppStore, Registered>, uuid: presage::libsignal_service::prelude::Uuid) -> Option<String> {
    let id = ServiceId::Aci(uuid.into());
    if let Ok(Some(c)) = manager.store().contact_by_id(&id).await
        && !c.name.trim().is_empty()
    {
        return Some(c.name);
    }
    let pk = manager.store().profile_key(&id).await.ok().flatten()?;
    profile_display_name(manager.store().profile(uuid, pk).await.ok().flatten()?)
}

/// Their profile's name, fetched (and stored) with their profile key, for someone the store
/// has no name for.
async fn fetched_name(manager: &mut Manager<AppStore, Registered>, uuid: presage::libsignal_service::prelude::Uuid) -> Option<String> {
    let pk = manager.store().profile_key(&ServiceId::Aci(uuid.into())).await.ok().flatten()?;
    profile_display_name(manager.retrieve_profile_by_uuid(uuid, pk).await.ok()?)
}

fn profile_display_name(p: presage::libsignal_service::Profile) -> Option<String> {
    let n = p.name?;
    let name = model::combine_names(&n.given_name, n.family_name.as_deref().unwrap_or(""));
    (!name.is_empty()).then_some(name)
}

async fn load_names(manager: &Manager<AppStore, Registered>) -> Names {
    let mut by_uuid = HashMap::new();
    if let Ok(contacts) = manager.store().contacts().await {
        let mut rejoined = 0;
        for mut c in contacts.flatten() {
            // presage joins a profile's name as "given family"; Signal writes Chinese, Japanese
            // and Korean names family first, unspaced. A name from elsewhere (the phone's
            // contacts, a nickname) is left as it is.
            if let Ok(key) = <[u8; 32]>::try_from(c.profile_key.as_slice())
                && let Ok(Some(p)) = manager.store().profile(c.uuid, presage::libsignal_service::prelude::ProfileKey::create(key)).await
                && let Some(n) = p.name
                && let Some(family) = n.family_name.as_deref().filter(|f| !f.is_empty())
                && c.name == format!("{} {}", n.given_name, family)
            {
                let name = model::combine_names(&n.given_name, family);
                if name != c.name {
                    rejoined += 1;
                    c.name = name;
                }
            }
            if !c.name.is_empty() {
                by_uuid.insert(c.uuid, c.name);
            }
        }
        if rejoined > 0 {
            crate::prefs::diag(&format!("names: {rejoined} profile name(s) written family name first, as Signal does"));
        }
    }
    let mut group_ids = HashMap::new();
    if let Ok(groups) = manager.store().groups().await {
        for (key, _) in groups.flatten() {
            group_ids.insert(group_identifier(&key).to_vec(), key);
        }
    }
    // Everyone else the app shows (one-to-one chats, group members) by the name they gave
    // themselves, when their profile is stored.
    let mut unnamed: Vec<presage::libsignal_service::prelude::Uuid> = Vec::new();
    if let Ok(contacts) = manager.store().contacts().await {
        unnamed.extend(contacts.flatten().filter(|c| c.name.trim().is_empty()).map(|c| c.uuid));
    }
    unnamed.extend(crate::prefs::Known::load().threads.iter().filter_map(|k| k.strip_prefix("c:")).filter_map(|u| presage::libsignal_service::prelude::Uuid::parse_str(u).ok()));
    if let Ok(groups) = manager.store().groups().await {
        for (_, g) in groups.flatten() {
            unnamed.extend(g.members.iter().map(|m| ServiceId::Aci(m.aci).raw_uuid()));
        }
    }
    let me = manager.registration_data().service_ids.aci;
    for (uuid, name) in crate::prefs::Known::load().names {
        if let Ok(u) = presage::libsignal_service::prelude::Uuid::parse_str(&uuid) {
            by_uuid.entry(u).or_insert(name);
        }
    }
    for u in unnamed {
        if u != me
            && !by_uuid.contains_key(&u)
            && let Some(name) = stored_name(manager, u).await
        {
            by_uuid.insert(u, name);
        }
    }
    Names { me: Some(me), by_uuid, group_ids }
}

/// One-to-one chats with no name yet: their profile's, fetched (a few dozen at most). True
/// when any came.
async fn fetch_names(manager: &mut Manager<AppStore, Registered>, keys: &[String], names: &Names) -> bool {
    let mut found = 0;
    for key in keys.iter().take(400) {
        let Some(u) = key.strip_prefix("c:").and_then(|u| presage::libsignal_service::prelude::Uuid::parse_str(u).ok()) else { continue };
        if names.me == Some(u) || names.by_uuid.contains_key(&u) {
            continue;
        }
        if fetched_name(manager, u).await.is_some() {
            found += 1;
        }
        if found >= 40 {
            break;
        }
    }
    if found > 0 {
        crate::prefs::diag(&format!("names: {found} from profiles"));
    }
    found > 0
}

async fn threads(manager: &Manager<AppStore, Registered>, names: &Names) -> Vec<ThreadRow> {
    let store = manager.store();
    let mut all = Vec::new();
    if let Some(me) = names.me {
        all.push(Thread::Contact(ServiceId::Aci(me.into())));
    }
    if let Ok(contacts) = store.contacts().await {
        for c in contacts.flatten() {
            all.push(Thread::Contact(ServiceId::Aci(c.uuid.into())));
        }
    }
    if let Ok(groups) = store.groups().await {
        for (key, _) in groups.flatten() {
            all.push(Thread::Group(key));
        }
    }
    all.extend(crate::prefs::Known::load().threads.iter().filter_map(|k| parse_key(k)));
    let mut rows: Vec<ThreadRow> = Vec::new();
    for t in all {
        let row = thread_row(manager, &t, names, None).await;
        // Like Signal's list: a chat shows once it has activity; Note to Self always.
        if (row.is_self || row.last_ts > 0) && !rows.iter().any(|r| r.key == row.key) {
            rows.push(row);
        }
    }
    rows.sort_by(|a, b| b.last_ts.cmp(&a.last_ts).then_with(|| a.title.cmp(&b.title)));
    rows
}

/// Once: a history transfer before 0.1.13 counted any item as a chat's activity, so the chats
/// of people only met in groups listed, empty (their name or safety number changes made the
/// activity). A person's chat with activity but no message here loses it; groups keep theirs.
/// (A chat of only calls goes too: the phone's calls aren't imported; its next call lists it.)
async fn tidy_activity(manager: &Manager<AppStore, Registered>, names: &Names) {
    let mut known = crate::prefs::Known::load();
    if known.activity_by_rule {
        return;
    }
    let people: Vec<String> = known.activity.keys().filter(|k| k.starts_with("c:")).cloned().collect();
    let mut dropped = 0;
    for key in people {
        let Some(thread) = parse_key(&key) else { continue };
        let messages = read_enough(30, 1, async |limit| history_read(manager, &thread, names, limit).await).await;
        if messages.is_empty() {
            known.activity.remove(&key);
            dropped += 1;
        }
    }
    known.activity_by_rule = true;
    known.save();
    crate::prefs::diag(&format!("list: {dropped} chat(s) from the history transfer had no messages; off the list"));
}

async fn thread_row(manager: &Manager<AppStore, Registered>, thread: &Thread, names: &Names, last: Option<&Msg>) -> ThreadRow {
    let store = manager.store();
    let is_self = matches!(thread, Thread::Contact(id) if names.me.as_ref() == Some(&id.raw_uuid()));
    let mut left = false;
    let (title, subtitle, is_group) = match thread {
        _ if is_self => (tr!("备忘录", "Note to Self").to_string(), tr!("官方聊天号", "Official chat").to_string(), false),
        Thread::Contact(id) => {
            let u = id.raw_uuid();
            let title = match names.by_uuid.get(&u) {
                Some(name) => name.clone(),
                // Saved since the names were loaded (a first message, a storage sync).
                None => stored_name(manager, u).await.unwrap_or_else(|| names.name(&u)),
            };
            (title, String::new(), false)
        }
        Thread::Group(key) => match store.group(*key).await.ok().flatten() {
            Some(g) => {
                left = names.me.is_some_and(|me| !g.members.iter().any(|m| ServiceId::Aci(m.aci).raw_uuid() == me));
                (g.title, if crate::i18n::en() { crate::i18n::count(g.members.len() as u64, "member", "members") } else { format!("{} 位成员", g.members.len()) }, true)
            }
            None => (tr!("群聊", "Group").into(), String::new(), true),
        },
    };
    // The newest message, however many receipts were stored after it.
    let last = match last {
        Some(m) => Some(m.clone()),
        None => read_enough(30, 1, async |limit| history_read(manager, thread, names, limit).await).await.pop(),
    };
    // A chat whose newest item wasn't a message (a call, a chat update) still lists by it.
    let activity = crate::prefs::Known::load().activity.get(&thread_key(thread)).copied().unwrap_or(0);
    ThreadRow {
        key: thread_key(thread),
        title,
        is_group,
        is_self,
        subtitle,
        last_ts: last.as_ref().map_or(0, |m| m.ts).max(activity),
        preview: last.as_ref().map(Msg::preview).unwrap_or_default(),
        last_mine: last.as_ref().is_some_and(|m| m.mine),
        last_status: last.map_or(Status::Received, |m| m.status),
        unread: 0,
        left,
    }
}

async fn contacts(manager: &Manager<AppStore, Registered>, names: &Names) -> Vec<ContactRow> {
    let store = manager.store();
    let mut rows = Vec::new();
    for (uuid, name) in &names.by_uuid {
        if names.me.as_ref() == Some(uuid) {
            continue;
        }
        let id = ServiceId::Aci((*uuid).into());
        // The about line from the cached profile only: no network for a list.
        let mut about = String::new();
        if let Ok(Some(pk)) = store.profile_key(&id).await
            && let Ok(Some(p)) = store.profile(*uuid, pk).await
        {
            about = [p.about_emoji.unwrap_or_default(), p.about.unwrap_or_default()].join(" ").trim().to_string();
        }
        rows.push(ContactRow { key: thread_key(&Thread::Contact(id)), title: name.clone(), about });
    }
    rows.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    rows
}

/// Look someone up: a username through the unidentified websocket, a phone number through
/// contact discovery (both on presage's shared sockets, so receiving isn't displaced).
/// Gives their ACI, chat key and the name to show for now.
async fn find(manager: &mut Manager<AppStore, Registered>, by: model::FindBy) -> Result<(presage::libsignal_service::prelude::Uuid, String, String), String> {
    use presage::libsignal_service::prelude::phonenumber;
    let (aci, title) = match by {
        model::FindBy::Username(name) => {
            let name = name.trim().trim_start_matches('@').to_string();
            if presage::libsignal_service::protocol::Username::new(&name).is_err() {
                return Err(tr!("用户名格式不对：昵称后面要有一个点和至少两位数字，例如 alice.42", "That isn't a username: a nickname, a dot and at least two digits, like alice.42").into());
            }
            match manager.lookup_username(&name).await {
                Ok(Some(aci)) => (aci, name),
                Ok(None) => return Err(trf!("没有人使用用户名 {name}", "No one has the username {name}")),
                Err(e) => return Err(trf!("查找失败：{e}", "Couldn't look it up: {e}")),
            }
        }
        model::FindBy::Phone(raw) => {
            // Without a "+", in our own country (as the phone reads a number).
            let own = manager.registration_data().phone_number.country().id();
            let number = phonenumber::parse(if raw.trim().starts_with('+') { None } else { own }, raw.trim())
                .ok()
                .filter(phonenumber::is_valid)
                .ok_or_else(|| tr!("这不是一个有效的手机号码", "That isn't a valid phone number").to_string())?;
            let shown = number.format().mode(phonenumber::Mode::International).to_string();
            match manager.discover_contacts_by_phone_number([&number]).await {
                Ok(found) => match found.into_iter().next().and_then(|(_, id)| id) {
                    Some(ServiceId::Aci(aci)) => (aci, shown),
                    _ => return Err(trf!("{shown} 没有使用 Signal", "{shown} isn't on Signal")),
                },
                Err(e) => return Err(trf!("查找失败：{e}", "Couldn't look it up: {e}")),
            }
        }
    };
    let uuid: presage::libsignal_service::prelude::Uuid = aci.into();
    Ok((uuid, thread_key(&Thread::Contact(ServiceId::Aci(aci))), title))
}

async fn history(manager: &Manager<AppStore, Registered>, thread: &Thread, names: &Names) -> Vec<Msg> {
    with_key_changes(read_enough(HISTORY, HISTORY_MESSAGES, async |limit| history_read(manager, thread, names, limit).await).await, thread, names)
}

/// A chat's messages with sr's own lines among them: the safety number and profile name
/// changes noticed since its oldest message here. (Not for the chat list: such a line isn't
/// activity.)
fn with_key_changes(mut msgs: Vec<Msg>, thread: &Thread, names: &Names) -> Vec<Msg> {
    let Some(oldest) = msgs.first().map(|m| m.ts) else { return msgs };
    let key = thread_key(thread);
    let mut lines: Vec<Msg> = Vec::new();
    if let Thread::Contact(id) = thread {
        let uuid = id.raw_uuid();
        lines.extend(crate::prefs::KeyChanges::load().into_iter().filter(|(t, ts)| *t == key && *ts >= oldest).map(|(_, ts)| model::key_change_line(&names.name(&uuid), &uuid.to_string(), ts)));
    }
    lines.extend(crate::prefs::NameChanges::load().into_iter().filter(|c| c.thread == key && c.ts >= oldest).map(|c| name_change_line(&c, names)));
    if !lines.is_empty() {
        msgs.extend(lines);
        msgs.sort_by_key(|m| m.ts);
    }
    msgs
}

/// Sees whether `uuid`'s identity key is the one sr last saw. A different one is a safety
/// number change: a line for their chat, remembered so it shows again, and sent to the UI
/// (unless `out` is `None` during catch-up, when the caller reloads the chat once).
async fn note_key_change(manager: &Manager<AppStore, Registered>, names: &Names, uuid: presage::libsignal_service::prelude::Uuid, out: Option<&Out>) -> Option<String> {
    use presage::libsignal_service::protocol::{DeviceId, IdentityKeyStore as _, ProtocolAddress};
    use presage::store::Store as _;
    if names.me == Some(uuid) {
        return None;
    }
    let Ok(device) = DeviceId::try_from(1u32) else { return None };
    let address = ProtocolAddress::new(ServiceId::Aci(uuid.into()).service_id_string(), device);
    let Ok(Some(identity)) = manager.store().aci_protocol_store().get_identity(&address).await else { return None };
    if crate::prefs::Identities::changed(&uuid.to_string(), identity.public_key().public_key_bytes()) {
        let ts = model::now_millis();
        let thread = thread_key(&Thread::Contact(ServiceId::Aci(uuid.into())));
        crate::prefs::KeyChanges::add(&thread, ts);
        crate::prefs::diag("identity: a contact's safety number changed");
        if let Some(out) = out {
            out.send(Event::KeyChanged { thread: thread.clone(), msg: model::key_change_line(&names.name(&uuid), &uuid.to_string(), ts) });
        }
        return Some(thread);
    }
    None
}

/// A profile name change's line, by the name sr calls them now (as Signal Desktop words it,
/// with their current title).
fn name_change_line(c: &crate::prefs::NameChange, names: &Names) -> Msg {
    let title = presage::libsignal_service::prelude::Uuid::parse_str(&c.aci).map_or_else(|_| c.new.clone(), |u| names.name(&u));
    model::name_change_line(&title, &c.aci, &c.old, &c.new, c.ts)
}

/// Signal Desktop's routine profile refresh, for its profile name changes: a minute after
/// start and then hourly, up to 50 people whose profiles weren't fetched in 3 days (longest
/// first) are fetched again; everyone's stored profile is compared with the name sr saw before.
async fn refresh_profiles(mut manager: Manager<AppStore, Registered>, out: Out, names_stale: std::rc::Rc<std::cell::Cell<bool>>, renamed: std::rc::Rc<std::cell::Cell<bool>>) {
    let mut wait = Duration::from_secs(60);
    loop {
        tokio::time::sleep(wait).await;
        wait = Duration::from_secs(60 * 60);
        let names = load_names(&manager).await;
        if check_profiles(&mut manager, &names, &out).await > 0 {
            names_stale.set(true);
            renamed.set(true);
            let names = load_names(&manager).await;
            out.send(Event::Threads(threads(&manager, &names).await));
            out.send(Event::Contacts(contacts(&manager, &names).await));
        }
    }
}

/// One pass of the refresh: the profile names changed since sr last saw them get a line in
/// the person's chat and each group with them, and a name of theirs that came from their old
/// profile (not a nickname or the phone's) follows. How many people changed theirs.
async fn check_profiles(manager: &mut Manager<AppStore, Registered>, names: &Names, out: &Out) -> usize {
    const FETCH_AT_MOST: usize = 50;
    let stale = chrono::Utc::now() - chrono::TimeDelta::days(3);
    let mut people = Vec::new();
    for &uuid in names.by_uuid.keys() {
        if names.me == Some(uuid) {
            continue;
        }
        let Ok(Some(key)) = manager.store().profile_key(&ServiceId::Aci(uuid.into())).await else { continue };
        let fetched = manager.store().profile_fetched_at(uuid, key).await.ok().flatten();
        people.push((uuid, key, fetched));
    }
    people.sort_by_key(|(_, _, fetched)| *fetched);
    let mut fetches = 0;
    let mut renamed = Vec::new();
    let as_sr_writes = |p: &presage::libsignal_service::Profile| p.name.as_ref().map(|n| model::combine_names(&n.given_name, n.family_name.as_deref().unwrap_or("")));
    for (uuid, key, fetched) in people {
        let aci = uuid.to_string();
        let stored = manager.store().profile(uuid, key).await.ok().flatten();
        let profile = if fetches < FETCH_AT_MOST && fetched.is_none_or(|at| at < stale) {
            fetches += 1;
            // The name stored before is what the fetched one changes from, even the first time
            // sr looks (a change since sr last fetched it is still a change).
            if let Some(before) = stored.as_ref().and_then(as_sr_writes) {
                crate::prefs::ProfileNames::changed(&aci, &before);
            }
            manager.retrieve_profile_by_uuid(uuid, key).await.ok()
        } else {
            stored
        };
        let Some(name) = profile.and_then(|p| p.name) else { continue };
        let family = name.family_name.as_deref().unwrap_or("");
        let new = model::combine_names(&name.given_name, family);
        if let Some(old) = crate::prefs::ProfileNames::changed(&aci, &new) {
            let joined = if family.trim().is_empty() { name.given_name.clone() } else { format!("{} {family}", name.given_name) };
            renamed.push((uuid, old, new, joined));
        }
    }
    if fetches > 0 {
        crate::prefs::diag(&format!("profiles: {fetches} refreshed, {} renamed", renamed.len()));
    }
    if renamed.is_empty() {
        return 0;
    }
    let groups: Vec<([u8; 32], Vec<presage::libsignal_service::prelude::Uuid>)> = match manager.store().groups().await {
        Ok(groups) => groups.flatten().map(|(key, g)| (key, g.members.iter().map(|m| ServiceId::Aci(m.aci).raw_uuid()).collect())).collect(),
        Err(_) => Vec::new(),
    };
    let mut changes = Vec::new();
    for (uuid, old, new, joined) in &renamed {
        let id = ServiceId::Aci((*uuid).into());
        // The name sr shows was their old profile's: it becomes the new one.
        if let Ok(Some(mut c)) = manager.store().contact_by_id(&id).await
            && was_profile_name(&c.name, old)
        {
            c.name = joined.clone();
            let _ = manager.store().clone().save_contact(&c).await;
        }
        let ts = model::now_millis();
        let threads = std::iter::once(Thread::Contact(id)).chain(groups.iter().filter(|(_, members)| members.contains(uuid)).map(|(key, _)| Thread::Group(*key)));
        changes.extend(threads.map(|t| crate::prefs::NameChange { thread: thread_key(&t), ts, aci: uuid.to_string(), old: old.clone(), new: new.clone() }));
    }
    crate::prefs::NameChanges::add(&changes);
    let names = load_names(manager).await;
    for c in &changes {
        out.send(Event::NameChanged { thread: c.thread.clone(), msg: name_change_line(c, &names) });
    }
    renamed.len()
}

/// Whether `contact_name` is what `old` (a profile name, as sr joins one) was stored as: the
/// same, or presage's "given family" of it.
fn was_profile_name(contact_name: &str, old: &str) -> bool {
    contact_name == old || contact_name.match_indices(' ').any(|(i, _)| model::combine_names(&contact_name[..i], &contact_name[i + 1..]) == old)
}

/// A thread's newest messages: at least `want` of them when it has that many.
///
/// The store keeps more than messages in a thread: receipts, reactions, edits. A busy group
/// fills each member's own chat with the receipts they send for the group's messages, so how
/// many stored items hold `want` messages isn't known ahead. `read(limit)` gives the messages
/// among the newest `limit` items and how many items there were; this reads four times as
/// many until enough are messages or the thread is read whole. (Reading a fixed 30 once made
/// a chat with over 30 receipts after its last message look empty, and drop off the list.)
async fn read_enough(first: u64, want: usize, read: impl AsyncFn(u64) -> (Vec<Msg>, usize)) -> Vec<Msg> {
    const MOST: u64 = 400_000;
    let mut limit = first;
    loop {
        let (msgs, items) = read(limit).await;
        if msgs.len() >= want || (items as u64) < limit || limit >= MOST {
            if limit > first {
                crate::prefs::diag(&format!("history: read {limit} stored items for {} message(s) (asked for {want})", msgs.len()));
            }
            return msgs;
        }
        limit = limit.saturating_mul(4);
    }
}

/// The newest `limit` stored contents of a thread, as messages oldest first, with the
/// reactions among them applied to the messages they target.
async fn history_limit(manager: &Manager<AppStore, Registered>, thread: &Thread, names: &Names, limit: u64) -> Vec<Msg> {
    history_read(manager, thread, names, limit).await.0
}

/// `history_limit`, and how many stored contents there were to read (fewer than `limit` when
/// the thread has no more).
async fn history_read(manager: &Manager<AppStore, Registered>, thread: &Thread, names: &Names, limit: u64) -> (Vec<Msg>, usize) {
    let Ok(iter) = manager.store().messages(thread, MessagesQueryParams::from(..).limit(limit)).await else {
        return (Vec::new(), 0);
    };
    let mut contents: Vec<_> = iter.flatten().collect();
    let items = contents.len();
    contents.reverse();
    let mut msgs = Vec::new();
    let mut reacts = Vec::new();
    let mut aims = Vec::new();
    let mut by: Vec<(u64, String, u8)> = Vec::new();
    // Edits by target: (edit time, author, body, ranges); the newest wins.
    let mut edits: HashMap<u64, (u64, String, String, Vec<model::TextRange>)> = HashMap::new();
    let mut ranks = crate::prefs::Receipts::load();
    for c in &contents {
        if let Some((_, target, author, body, ranges)) = model::edit(c, names) {
            let at = c.metadata.client_timestamp.timestamp_millis() as u64;
            if edits.get(&target).is_none_or(|(t, ..)| *t < at) {
                edits.insert(target, (at, author, body, ranges));
            }
        } else if crate::store::is_remote_delete_blank(c) {
            // A message already blanked before sr kept originals: keep Signal's placeholder line.
            use presage::store::ContentExt as _;
            let ts = c.timestamp();
            msgs.push(Msg { id: format!("{ts}-deleted"), ts, sender: String::new(), sender_aci: String::new(), mine: false, body: model::deleted_text().into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Received, expire_secs: 0, notice: true, ranges: Vec::new(), edited: false, deleted: true, extra: model::Extra::None });
        } else if let Some((_, a)) = model::aimed(c, names) {
            // A poll's end is also a line of its own.
            if matches!(a, model::Aimed::End { .. })
                && let Some((_, m)) = model::text_message(c, names)
            {
                msgs.push(m);
            }
            aims.push(a);
        } else if let Some((_, m)) = model::call_line(c, names) {
            // An offer and the phone's record of the same call make one line (the record's words).
            match msgs.iter().position(|x| x.id == m.id) {
                Some(i) => {
                    let ts = msgs[i].ts;
                    msgs[i] = model::Msg { ts, ..m };
                }
                None => msgs.push(m),
            }
        } else if let Some((_, r)) = model::reaction(c, names) {
            reacts.push(r);
        } else if let Some((status, timestamps)) = model::receipt(c, names) {
            // presage stores receipts too (1:1 ones land in this thread).
            let who = c.metadata.sender.raw_uuid().to_string();
            for ts in timestamps {
                let e = ranks.entry(ts).or_default();
                *e = (*e).max(status.rank());
                by.push((ts, who.clone(), status.rank()));
            }
        } else if let Some((_, m)) = model::text_message(c, names) {
            msgs.push(m);
        }
    }
    for r in &reacts {
        model::apply_reaction(&mut msgs, r);
    }
    for a in &aims {
        model::apply_aimed(&mut msgs, a);
    }
    crate::prefs::ReceiptsBy::raise(&by);
    // View-once: opened ones (here or elsewhere) stay closed; our own can't be opened.
    let viewed = crate::prefs::ViewedOnce::load();
    for m in msgs.iter_mut() {
        if let model::Extra::ViewOnce { viewed: v } = &mut m.extra {
            *v = m.mine || viewed.contains(&m.id);
            if *v {
                m.atts.clear();
            }
        }
    }
    for m in msgs.iter_mut() {
        if let Some((_, author, body, ranges)) = edits.get(&m.ts)
            && *author == m.sender_aci
        {
            m.body = body.clone();
            m.ranges = ranges.clone();
            m.edited = true;
        }
    }
    let remote_deleted = crate::prefs::RemoteDeleted::for_thread(&thread_key(thread));
    if !remote_deleted.is_empty() {
        for m in msgs.iter_mut() {
            if remote_deleted.contains(&m.ts) {
                m.deleted = true;
            }
        }
    }
    // Deleted by the sender or a group admin: not kept, only the placeholder shows.
    if !crate::prefs::keep_deleted() {
        for m in msgs.iter_mut().filter(|m| m.deleted) {
            m.forget_content();
        }
    }
    for m in msgs.iter_mut().filter(|m| m.mine) {
        if let Some(st) = ranks.get(&m.ts).and_then(|r| Status::from_rank(*r)) {
            m.status.advance(st);
        }
    }
    // Disappearing messages that ran out while we weren't looking go now, store and all.
    let starts = crate::prefs::Expiry::load();
    let now = model::now_millis();
    let mut gone: Vec<(u64, Vec<String>)> = Vec::new();
    msgs.retain(|m| {
        let out = model::expired(m, starts.get(&m.id).copied(), now);
        if out {
            gone.push((m.ts, m.atts.iter().map(|a| a.key.clone()).collect()));
        }
        !out
    });
    if !gone.is_empty() {
        delete_messages(manager, thread, &gone, &crate::cache::Cache::open()).await;
    }
    model::carry_receipts_back(&mut msgs);
    if matches!(thread, Thread::Contact(id) if names.me.as_ref() == Some(&id.raw_uuid())) {
        // Note to Self: Signal shows what we sent there as read.
        for m in msgs.iter_mut().filter(|m| m.mine) {
            m.status.advance(Status::Read);
        }
    } else {
        model::infer_old_receipts(&mut msgs, crate::prefs::linked_at());
    }
    (msgs, items)
}

fn parse_key(key: &str) -> Option<Thread> {
    if let Some(id) = key.strip_prefix("c:") {
        ServiceId::parse_from_service_id_string(id).map(Thread::Contact)
    } else if let Some(hex_key) = key.strip_prefix("g:") {
        hex::decode(hex_key).ok()?.try_into().ok().map(Thread::Group)
    } else {
        None
    }
}

/// The faces cache: avatar bytes and badge choices from the last run, in the encrypted cache,
/// shown at launch and refreshed in the background (sent again only when they change, so a
/// face never drops back to initials while it re-decodes).
mod faces {
    use std::collections::HashMap;

    use serde::{Deserialize, Serialize};

    use super::{Event, Out};

    #[derive(Clone, PartialEq, Serialize, Deserialize)]
    pub struct BadgeRef {
        pub name: String,
        pub dark: String,
        pub light: String,
    }

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default)]
    struct Index {
        avatars: Vec<String>,
        badges: HashMap<String, BadgeRef>,
    }

    const INDEX: &str = "faces-index";

    fn face_key(key: &str) -> String {
        format!("face-{key}")
    }

    pub fn show_cached(out: &Out) {
        let Some(cache) = crate::cache::Cache::open() else { return };
        let index: Index = cache.get(INDEX).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for key in &index.avatars {
            if let Some(bytes) = cache.get(&face_key(key)) {
                out.send(Event::Avatar { key: key.clone(), bytes });
            }
        }
        for (key, b) in &index.badges {
            if let (Some(dark), Some(light)) = (cache.get(&format!("badge-{}", b.dark)), cache.get(&format!("badge-{}", b.light))) {
                out.send(Event::Badge { key: key.clone(), name: b.name.clone(), dark, light });
            }
        }
    }

    pub struct Faces {
        cache: Option<crate::cache::Cache>,
        index: Index,
        /// Badges confirmed this run.
        confirmed: Vec<String>,
    }

    impl Faces {
        pub fn open() -> Faces {
            let cache = crate::cache::Cache::open();
            let index = cache.as_ref().and_then(|c| c.get(INDEX)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            Faces { cache, index, confirmed: Vec::new() }
        }

        /// A fresh avatar: sent and kept if it differs from the cached one.
        pub fn avatar(&mut self, out: &Out, key: &str, bytes: Vec<u8>) {
            let fk = face_key(key);
            if let Some(c) = &self.cache {
                if c.get(&fk).as_deref() == Some(bytes.as_slice()) {
                    return;
                }
                c.put(&fk, &bytes);
            }
            if !self.index.avatars.iter().any(|k| k == key) {
                self.index.avatars.push(key.to_string());
            }
            out.send(Event::Avatar { key: key.to_string(), bytes });
        }

        /// No avatar any more (removed).
        pub fn forget(&mut self, key: &str) {
            if let Some(c) = &self.cache {
                c.remove(&face_key(key));
            }
            self.index.avatars.retain(|k| k != key);
        }

        pub fn badge(&mut self, out: &Out, key: &str, b: BadgeRef, dark: Vec<u8>, light: Vec<u8>) {
            self.confirmed.push(key.to_string());
            if self.index.badges.get(key) == Some(&b) {
                return;
            }
            out.send(Event::Badge { key: key.to_string(), name: b.name.clone(), dark, light });
            self.index.badges.insert(key.to_string(), b);
        }

        /// Profiles read this run (`read`) that no longer show a badge lose it.
        pub fn drop_badges_except(&mut self, read: &[String], out: &Out) {
            let gone: Vec<String> = self.index.badges.keys().filter(|k| read.contains(k) && !self.confirmed.contains(k)).cloned().collect();
            for k in gone {
                self.index.badges.remove(&k);
                out.send(Event::NoBadge(k));
            }
        }

        pub fn save(&self) {
            if let (Some(c), Ok(b)) = (&self.cache, serde_json::to_vec(&self.index)) {
                c.put(INDEX, &b);
            }
        }
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    fn message(ts: u64) -> Msg {
        Msg { id: ts.to_string(), ts, sender: String::new(), sender_aci: String::new(), mine: false, body: "hi".into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Received, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None }
    }

    /// A thread as the store has it, oldest first: `true` is a message, `false` a receipt.
    /// Reading its newest `limit` items gives the messages among them and how many items.
    fn read(thread: &[bool], limit: u64, reads: &std::cell::RefCell<Vec<u64>>) -> (Vec<Msg>, usize) {
        reads.borrow_mut().push(limit);
        let newest = &thread[thread.len().saturating_sub(limit as usize)..];
        (newest.iter().enumerate().filter(|(_, is_message)| **is_message).map(|(i, _)| message(i as u64)).collect(), newest.len())
    }

    fn run(thread: &[bool], first: u64, want: usize) -> (usize, Vec<u64>) {
        let reads = std::cell::RefCell::new(Vec::new());
        let rt = tokio::runtime::Builder::new_current_thread().build().expect("runtime");
        let msgs = rt.block_on(read_enough(first, want, async |limit| read(thread, limit, &reads)));
        (msgs.len(), reads.into_inner())
    }

    /// The chat that dropped off the list: one message, then the receipts a group member
    /// sent for a day of group messages. Its newest message is still found.
    #[test]
    fn a_message_under_many_receipts_is_found() {
        let mut thread = vec![true];
        thread.extend(std::iter::repeat_n(false, 200));
        assert_eq!(run(&thread, 30, 1), (1, vec![30, 120, 480]));
    }

    #[test]
    fn a_chat_with_enough_messages_is_read_once() {
        let thread = vec![true; 2000];
        assert_eq!(run(&thread, 30, 1), (30, vec![30]));
        assert_eq!(run(&thread, 1500, 300), (1500, vec![1500]));
    }

    #[test]
    fn an_open_chat_gets_its_messages_from_under_receipts() {
        // 400 messages, each followed by nine receipts: 1500 items hold 150 of them.
        let thread: Vec<bool> = (0..4000).map(|i| i % 10 == 0).collect();
        let (messages, reads) = run(&thread, 1500, 300);
        assert_eq!((messages, reads), (400, vec![1500, 6000]));
    }

    #[test]
    fn a_thread_without_messages_is_read_whole_and_no_more() {
        assert_eq!(run(&[false; 100], 30, 1), (0, vec![30, 120]));
        assert_eq!(run(&[], 30, 1), (0, vec![30]));
    }
}

#[cfg(test)]
mod edit_message_tests {
    use super::*;
    use presage::proto::{AttachmentPointer, Preview};

    fn ptr(mime: &str) -> AttachmentPointer {
        AttachmentPointer { content_type: Some(mime.into()), ..Default::default() }
    }

    /// The message as it went, with new words: its picture, quote and timer stay; the old long
    /// text and a preview whose link is gone don't; a group's edit names its group.
    #[test]
    fn an_edit_is_the_message_with_new_words() {
        let was = DataMessage {
            body: Some("see https://a.example and https://b.example".into()),
            timestamp: Some(1),
            attachments: vec![ptr("image/jpeg"), ptr("text/x-signal-plain")],
            preview: vec![Preview { url: Some("https://a.example".into()), ..Default::default() }, Preview { url: Some("https://b.example".into()), ..Default::default() }],
            quote: Some(presage::proto::data_message::Quote { id: Some(7), ..Default::default() }),
            expire_timer: Some(3600),
            ..Default::default()
        };
        let bold = model::WireRange { start: 0, len: 3, style: Some(model::RangeKind::Bold), mention: None };
        let key = [9u8; 32];
        let dm = edited(Some(was), "see https://b.example".into(), &[bold], 2, Some((key, Some(4))));
        assert_eq!(dm.body.as_deref(), Some("see https://b.example"));
        assert_eq!(dm.timestamp, Some(2));
        assert_eq!(dm.body_ranges.len(), 1);
        assert_eq!(dm.attachments.iter().map(|a| a.content_type.clone().unwrap_or_default()).collect::<Vec<_>>(), ["image/jpeg"]);
        assert_eq!(dm.preview.iter().map(|p| p.url.clone().unwrap_or_default()).collect::<Vec<_>>(), ["https://b.example"]);
        assert_eq!(dm.quote.and_then(|q| q.id), Some(7));
        assert_eq!(dm.expire_timer, Some(3600));
        let g = dm.group_v2.expect("a group's edit names its group");
        assert_eq!((g.master_key.as_deref(), g.revision), (Some(&key[..]), Some(4)));
        // In a 1:1 chat, or with the original gone from the store: the words, no group.
        let dm = edited(None, "hi".into(), &[], 3, None);
        assert_eq!((dm.body.as_deref(), dm.timestamp, dm.group_v2.is_none()), (Some("hi"), Some(3), true));
    }
}

#[cfg(test)]
mod reconnect_tests {
    use super::*;

    /// The way to the server (here a port on this Mac) closed, then open: it says so; open all
    /// along (a server that won't take us), it never does.
    #[test]
    fn the_way_back_is_noticed() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        rt.block_on(async {
            let every = Duration::from_millis(40);
            let open = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            let addr = open.local_addr().expect("addr").to_string();
            let along = tokio::time::timeout(Duration::from_millis(400), way_back_to(&addr, every)).await;
            assert!(along.is_err(), "open all along: no way back to notice");

            drop(open);
            let back = tokio::spawn({
                let addr = addr.clone();
                async move { way_back_to(&addr, every).await }
            });
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert!(!back.is_finished(), "still gone");
            let _open = std::net::TcpListener::bind(&addr).expect("bind again");
            tokio::time::timeout(Duration::from_secs(2), back).await.expect("noticed").expect("task");
        });
    }
}

#[cfg(test)]
mod link_tests {
    use super::*;
    use presage::libsignal_service::provisioning::ProvisioningError as P;

    type E = presage::Error<std::io::Error>;

    /// A code whose connection the server closed unscanned is replaced; a failure isn't
    /// taken for one (it is said, with a retry).
    #[test]
    fn an_unscanned_code_that_expired_is_told_apart() {
        for expired in [E::NoProvisioningMessageReceived, E::ProvisioningError(P::MissingMessage), E::ProvisioningError(P::WsClosing), E::ProvisioningError(P::WsError { reason: "closed".into() })] {
            assert!(link_expired(&expired), "{expired}");
        }
        for failed in [E::ProvisioningError(P::MissingUrl), E::ProvisioningError(P::MismatchedMac), E::LinkingError] {
            assert!(!link_expired(&failed), "{failed}");
        }
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;
    use presage::libsignal_service::{Profile, profile_name::ProfileName};

    fn profile(given: &str, family: Option<&str>) -> Profile {
        Profile { name: Some(ProfileName { given_name: given.into(), family_name: family.map(Into::into) }), about: None, about_emoji: None, avatar: None, unrestricted_unidentified_access: false }
    }

    /// Someone known only by their profile is called by the name they gave themselves (written
    /// as Signal writes it); an empty one is no name.
    #[test]
    fn a_profile_names_someone_unnamed() {
        assert_eq!(profile_display_name(profile("Alice", Some("Wang"))).as_deref(), Some("Alice Wang"));
        assert_eq!(profile_display_name(profile("雷", Some("李"))).as_deref(), Some("李雷"));
        assert_eq!(profile_display_name(profile("Bob", None)).as_deref(), Some("Bob"));
        assert_eq!(profile_display_name(profile(" ", None)), None);
        assert_eq!(profile_display_name(Profile { name: None, ..profile("", None) }), None);
    }

    /// A contact's name follows a new profile name only when it was their old profile's, as
    /// presage stored it ("given family") or as sr writes it; a nickname or the phone's stays.
    #[test]
    fn only_a_name_from_the_old_profile_follows_it() {
        assert!(was_profile_name("Alice Wang", "Alice Wang"));
        assert!(was_profile_name("雷 李", "李雷"), "presage's order for a Chinese name");
        assert!(was_profile_name("Mary Ann Smith", "Mary Ann Smith"));
        assert!(!was_profile_name("Mom", "Alice Wang"));
        assert!(!was_profile_name("李雷", "韩梅梅"));
    }

    /// Signal Desktop's line: who (by today's name), from what, to what; one per chat.
    #[test]
    fn a_name_change_line_says_both_names() {
        let c = crate::prefs::NameChange { thread: "c:x".into(), ts: 5, aci: "not-a-uuid".into(), old: "Ann".into(), new: "Annie".into() };
        let m = name_change_line(&c, &Names::default());
        assert!(m.notice && !m.mine);
        assert_eq!(m.extra, model::Extra::NameChange { old: "Ann".into(), new: "Annie".into() });
        assert!(m.body.contains("Ann") && m.body.contains("Annie"));
        assert_eq!(m.id, "namechange-5-not-a-uuid");
    }
}

#[cfg(test)]
mod catchup_tests {
    use super::*;

    fn msg(ts: u64, mine: bool, notice: bool) -> Msg {
        Msg { id: ts.to_string(), ts, sender: String::new(), sender_aci: String::new(), mine, body: "hi".into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Received, expire_secs: 0, notice, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None }
    }

    /// A tiny queue that drains fast doesn't flash the syncing banner; a bigger or slower one
    /// reports at a throttled cadence.
    #[test]
    fn progress_banner_waits_for_a_real_backlog_and_throttles() {
        let t0 = std::time::Instant::now();
        let mut c = CatchUp::new(t0);
        assert!(!c.should_report(t0), "empty queue never reports");
        c.envelopes = 3;
        assert!(!c.should_report(t0 + Duration::from_millis(50)), "small fast queue stays silent");
        assert!(c.should_report(t0 + CATCHUP_SHOW_AFTER), "taking longer shows the banner");
        assert!(!c.should_report(t0 + CATCHUP_SHOW_AFTER + Duration::from_millis(50)), "throttled");
        assert!(c.should_report(t0 + CATCHUP_SHOW_AFTER + CATCHUP_REPORT_EVERY), "next tick reports");

        let mut big = CatchUp::new(t0);
        big.envelopes = CATCHUP_SHOW_COUNT;
        assert!(big.should_report(t0 + Duration::from_millis(10)), "many envelopes show right away");
    }

    /// Receipts keep the highest rank per sent timestamp; read syncs keep the newest timestamp;
    /// only non-mine non-notice messages count toward unread timestamps.
    #[test]
    fn catchup_merges_receipts_reads_and_incoming_timestamps() {
        let mut c = CatchUp::new(std::time::Instant::now());
        c.record_receipt(&[100, 200], "alice", 2);
        c.record_receipt(&[100], "alice", 3);
        c.record_receipt(&[100], "bob", 1);
        assert_eq!(c.receipts.get(&100), Some(&3));
        assert_eq!(c.receipts.get(&200), Some(&2));
        assert_eq!(c.receipts_by.len(), 4);

        c.record_read("c:a".into(), 50);
        c.record_read("c:a".into(), 30);
        c.record_read("c:a".into(), 90);
        assert_eq!(c.read_up_to.get("c:a"), Some(&90));

        c.record_message("c:a".into(), &msg(10, false, false));
        c.record_message("c:a".into(), &msg(20, true, false));
        c.record_message("c:a".into(), &msg(30, false, true));
        c.record_message("c:a".into(), &msg(40, false, false));
        assert!(c.known_threads.contains("c:a"));
        assert!(c.touched.contains("c:a"));
        assert_eq!(c.incoming_ts.get("c:a").map(Vec::as_slice), Some(&[10, 40][..]));
    }
}
