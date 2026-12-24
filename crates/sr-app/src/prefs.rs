//! User preferences, kept as JSON next to the store (nothing secret in here).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Preview {
    /// Sender and message text.
    #[default]
    NameAndText,
    NameOnly,
    /// "新消息" only.
    Nothing,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub notify: bool,
    pub notify_preview: Preview,
    pub notify_sound: bool,
    pub dock_badge: bool,
    /// The chat list is put away (in a window wide enough to show it beside the chat).
    pub sidebar_hidden: bool,
    /// Calls always go through Signal's relays, so the other side never sees this machine's
    /// address (as Signal's "Always relay calls").
    pub always_relay_calls: bool,
    /// Calls to this Mac ring here (Signal's "Enable incoming calls"); off, they're only missed
    /// calls in the chat.
    pub incoming_calls: bool,
    /// Ringing and ringback tones (Signal's "Play calling sounds").
    pub call_sounds: bool,
    /// The microphone and speakers for calls (the helper's device ids); `None`: the system's.
    pub call_mic: Option<String>,
    pub call_speaker: Option<String>,
    /// The camera for video calls (AVFoundation's id); `None`: the system's.
    pub call_camera: Option<String>,
    pub launch_at_login: bool,
    /// Closing the window keeps sr running in the menu bar (and receiving).
    pub close_to_menubar: bool,
    /// Download new versions by themselves (installing still waits for a restart).
    pub auto_update: bool,
    /// Interface language.
    pub language: Language,
    pub menubar_icon: bool,
    /// Light or dark (or as the system is).
    pub theme: Theme,
    /// The theme's id (`ui::theme::PRESETS`).
    pub look: String,
    /// An accent picked over the theme's own, `#rrggbb`.
    pub accent: Option<String>,
    /// Chat text scale: 0.9, 1.0, 1.15, 1.3.
    pub text_scale: f32,
    /// Return inserts a newline and ⌘Return sends.
    pub cmd_enter_sends: bool,
    pub spellcheck: bool,
    pub auto_download_images: bool,
    /// Ask for the passphrase at launch and after `lock_after_min` minutes in the background.
    pub app_lock: bool,
    pub lock_after_min: u32,
    /// A message deleted for everyone keeps what it said on this Mac, marked deleted. Off (as
    /// Signal, and the default): only "This message was deleted" stays, and the stored row is
    /// blanked when the delete arrives.
    pub keep_deleted: bool,
    /// Most recent first, for the picker's "最近使用".
    pub recent_emoji: Vec<String>,
    /// Reactions, most recent first, for the message menu's strip.
    pub recent_reactions: Vec<String>,
    /// Default skin tone for emoji that take one (0: none, 1–5: light to dark).
    pub skin_tone: u8,
    /// Chats pinned here (after the phone's pins), phone pins taken down here, and chats
    /// marked unread here.
    pub pins: Vec<String>,
    pub unpins: Vec<String>,
    pub marked_unread: Vec<String>,
    /// Per-chat choices made here, by thread key (over what the phone synced).
    pub chats: std::collections::HashMap<String, ChatPref>,
    /// AI agents on this Mac may reach sr (MCP over a socket beside the store).
    pub agent_on: bool,
    /// They may see every chat; otherwise only `agent_chats` (thread keys).
    pub agent_all: bool,
    pub agent_chats: Vec<String>,
    /// Their messages go without asking the person first.
    pub agent_auto_send: bool,
    /// Chats an agent looks after, by thread key.
    pub tended: std::collections::HashMap<String, crate::tend::Tend>,
    /// Who summarizes unread messages, and each provider's model (empty: its affordable one)
    /// and, for "other", its address.
    pub ai_provider: crate::ai::Provider,
    pub ai_models: std::collections::HashMap<crate::ai::Provider, String>,
    pub ai_base: String,
    /// Voice messages turned into words, and by whom.
    pub stt_on: bool,
    pub stt: crate::ai::Stt,
    /// Playback volume for videos and voice notes (0.0 to 1.0).
    pub media_volume: f32,
}

/// Interface language: the system's (Chinese for a Chinese system, else English), or fixed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    System,
    Chinese,
    English,
}

/// One chat's local choices: nickname, bubble colour, mute.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatPref {
    pub nickname: Option<String>,
    /// Index into the chat colour palette (`None`: Signal blue).
    pub color: Option<usize>,
    /// Muted until (ms); `Some(0)` unmuted here, `None` as synced.
    pub muted_until: Option<u64>,
    /// Archived (or not) here; `None` as synced.
    pub archived: Option<bool>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            notify: true,
            notify_preview: Preview::NameAndText,
            notify_sound: false,
            dock_badge: true,
            always_relay_calls: false,
            incoming_calls: true,
            call_sounds: true,
            call_mic: None,
            call_speaker: None,
            call_camera: None,
            sidebar_hidden: false,
            launch_at_login: false,
            close_to_menubar: true,
            auto_update: true,
            language: Language::System,
            menubar_icon: true,
            theme: Theme::System,
            look: "default".into(),
            accent: None,
            text_scale: 1.0,
            cmd_enter_sends: false,
            spellcheck: false,
            auto_download_images: true,
            app_lock: false,
            lock_after_min: 5,
            keep_deleted: false,
            recent_emoji: Vec::new(),
            recent_reactions: Vec::new(),
            skin_tone: 0,
            pins: Vec::new(),
            unpins: Vec::new(),
            marked_unread: Vec::new(),
            chats: std::collections::HashMap::new(),
            agent_on: false,
            agent_all: false,
            agent_chats: Vec::new(),
            agent_auto_send: false,
            tended: std::collections::HashMap::new(),
            ai_provider: crate::ai::Provider::Local,
            ai_models: std::collections::HashMap::new(),
            ai_base: String::new(),
            stt_on: true,
            stt: crate::ai::Stt::Local,
            media_volume: 1.0,
        }
    }
}

fn path() -> std::path::PathBuf {
    crate::backend::store_path().with_file_name("prefs.json")
}

/// `Prefs::keep_deleted` as last loaded or saved, for the backend's thread: the store decides
/// as each delete is saved.
static KEEP_DELETED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn keep_deleted() -> bool {
    KEEP_DELETED.load(std::sync::atomic::Ordering::Relaxed)
}

impl Prefs {
    pub fn load() -> Prefs {
        let mut p: Prefs = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        p.media_volume = if p.media_volume.is_finite() { p.media_volume.clamp(0.0, 1.0) } else { 1.0 };
        KEEP_DELETED.store(p.keep_deleted, std::sync::atomic::Ordering::Relaxed);
        p
    }

    pub fn save(&self) {
        KEEP_DELETED.store(self.keep_deleted, std::sync::atomic::Ordering::Relaxed);
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(path(), json);
        }
    }
}

const AGENT_LABEL: &str = "dev.signal-rune.sr";

fn agent_path() -> Option<std::path::PathBuf> {
    directories::BaseDirs::new().map(|d| d.home_dir().join("Library/LaunchAgents").join(format!("{AGENT_LABEL}.plist")))
}

/// The `.app` this process runs from, if any (`…/sr.app/Contents/MacOS/sr`).
pub fn bundle_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (app.extension().is_some_and(|e| e == "app")).then(|| app.to_path_buf())
}

/// Open at login through a per-user LaunchAgent that opens the bundle in the background.
pub fn set_launch_at_login(on: bool) -> Result<(), String> {
    let path = agent_path().ok_or(tr!("找不到主目录", "Can't find the home folder"))?;
    if !on {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    let app = bundle_path().ok_or(tr!("需要从 sr.app 启动（scripts/install-app.sh）才能开机启动", "Launch at login needs sr.app (scripts/install-app.sh)"))?;
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{AGENT_LABEL}</string>
  <key>ProgramArguments</key><array><string>/usr/bin/open</string><string>-g</string><string>{}</string></array>
  <key>RunAtLoad</key><true/>
</dict></plist>
"#,
        app.display()
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, plist).map_err(|e| e.to_string())
}

/// Per thread: the newest incoming message we have told the sender (and our devices) we read.
pub fn load_read_marks() -> std::collections::HashMap<String, u64> {
    std::fs::read(path().with_file_name("read_marks.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_read_marks(marks: &std::collections::HashMap<String, u64>) {
    if let Ok(json) = serde_json::to_vec(marks) {
        let _ = std::fs::write(path().with_file_name("read_marks.json"), json);
    }
}

/// Threads and names learned outside the contact list (history import, strangers writing in).
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pub threads: Vec<String>,
    pub names: std::collections::HashMap<String, String>,
    /// Newest activity per chat from the history transfer (calls and chat updates too, the
    /// ones Signal lists a chat by), so a chat whose last item isn't a message still lists.
    pub activity: std::collections::HashMap<String, u64>,
    /// `activity` keeps to Signal's rule (from 0.1.13). Before, any item counted: see
    /// `backend::tidy_activity`.
    pub activity_by_rule: bool,
}

impl Known {
    fn file() -> std::path::PathBuf {
        path().with_file_name("known.json")
    }

    pub fn load() -> Known {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_vec(self) {
            let _ = std::fs::write(Self::file(), json);
        }
    }

    pub fn add_thread(key: &str) {
        let mut k = Known::load();
        if !k.threads.iter().any(|t| t == key) {
            k.threads.push(key.to_string());
            k.save();
        }
    }

    /// Add several thread keys in one read/write (offline catch-up).
    pub fn add_threads(keys: impl IntoIterator<Item = String>) {
        let mut k = Known::load();
        let mut changed = false;
        for key in keys {
            if !k.threads.iter().any(|t| t == &key) {
                k.threads.push(key);
                changed = true;
            }
        }
        if changed {
            k.save();
        }
    }
}

/// Delivery state of our sent messages by sent timestamp: 1 sent, 2 delivered, 3 read.
/// Receipts come once; this keeps them across conversation switches and restarts.
pub struct Receipts;

impl Receipts {
    fn file() -> std::path::PathBuf {
        path().with_file_name("receipts.json")
    }

    pub fn load() -> std::collections::HashMap<u64, u8> {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Raise the state of these messages to `rank` (never lowers it).
    pub fn raise(timestamps: &[u64], rank: u8) {
        let mut map = Self::load();
        let mut changed = false;
        for ts in timestamps {
            let e = map.entry(*ts).or_insert(0);
            if rank > *e {
                *e = rank;
                changed = true;
            }
        }
        if changed && let Ok(json) = serde_json::to_vec(&map) {
            let _ = std::fs::write(Self::file(), json);
        }
    }

    /// Raise each message timestamp's state in one read/write (offline catch-up).
    pub fn raise_map(ranks: &std::collections::HashMap<u64, u8>) {
        if ranks.is_empty() {
            return;
        }
        let mut map = Self::load();
        let mut changed = false;
        for (&ts, &rank) in ranks {
            let e = map.entry(ts).or_insert(0);
            if rank > *e {
                *e = rank;
                changed = true;
            }
        }
        if changed && let Ok(json) = serde_json::to_vec(&map) {
            let _ = std::fs::write(Self::file(), json);
        }
    }
}

/// Receipts per recipient: for each message we sent (by time), each person's best state
/// (1 sent, 2 delivered, 3 read), for "信息".
pub struct ReceiptsBy;

impl ReceiptsBy {
    fn file() -> std::path::PathBuf {
        path().with_file_name("receipts_by.json")
    }

    pub fn load() -> std::collections::HashMap<u64, std::collections::HashMap<String, u8>> {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Raise each (message time, person, state); written once.
    pub fn raise(entries: &[(u64, String, u8)]) {
        if entries.is_empty() {
            return;
        }
        let mut map = Self::load();
        let mut changed = false;
        for (ts, who, rank) in entries {
            let e = map.entry(*ts).or_default().entry(who.clone()).or_insert(0);
            if *rank > *e {
                *e = *rank;
                changed = true;
            }
        }
        if changed && let Ok(json) = serde_json::to_vec(&map) {
            let _ = std::fs::write(Self::file(), json);
        }
    }
}

/// One line of diagnostics (counts and states only, never content) to ~/Library/Logs/sr/diag.log.
pub fn diag(line: &str) {
    use std::io::Write as _;
    // Tests and headless runs (snapshots, release checks) run the same code: they don't write
    // in the person's log.
    if cfg!(test) || rune::tooling::headless_run().is_some() {
        return;
    }
    let Some(home) = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()) else { return };
    let dir = home.join("Library/Logs/sr");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("diag.log")) {
        let _ = writeln!(f, "{} {line}", chrono::Local::now().format("%m-%d %H:%M:%S"));
    }
}

/// When this device was linked (ms): the history transfer wrote `known.json` then.
pub fn linked_at() -> u64 {
    let path = path().with_file_name("known.json");
    std::fs::metadata(path)
        .and_then(|m| m.created())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Each person's identity key as sr last saw it (a short hash of it), by ACI. A different
/// key later means their safety number changed: they reinstalled Signal or moved to another
/// device (or someone is in the middle), which Signal says in the chat.
pub struct Identities;

impl Identities {
    fn file() -> std::path::PathBuf {
        path().with_file_name("identities.json")
    }

    /// Remember `key` as `aci`'s; true when a different one was remembered before. The first
    /// sight of someone is no change.
    pub fn changed(aci: &str, key: &[u8]) -> bool {
        static SEEN: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> = std::sync::Mutex::new(None);
        let mut guard = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let seen = guard.get_or_insert_with(|| std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
        let (changed, save) = remember(seen, aci, key);
        if save && let Ok(json) = serde_json::to_vec(&seen) {
            let _ = std::fs::write(Self::file(), json);
        }
        changed
    }
}

/// `Identities::changed` on a map: (whether the key changed, whether the map did).
fn remember(seen: &mut std::collections::HashMap<String, String>, aci: &str, key: &[u8]) -> (bool, bool) {
    use sha2::{Digest, Sha256};
    let hash = hex::encode(&Sha256::digest(key)[..8]);
    match seen.insert(aci.to_string(), hash.clone()) {
        Some(old) if old == hash => (false, false),
        Some(_) => (true, true),
        None => (false, true),
    }
}

/// The profile name sr last saw for each person, by ACI: what tells a change of name (Signal
/// Desktop's "X 已将其昵称从 A 更改为 B").
pub struct ProfileNames;

impl ProfileNames {
    fn file() -> std::path::PathBuf {
        path().with_file_name("profile_names.json")
    }

    /// Remember `name` as `aci`'s profile name; the name remembered before when it was a
    /// different one. Seeing someone first, or a name before which there was none, is no change.
    pub fn changed(aci: &str, name: &str) -> Option<String> {
        static SEEN: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> = std::sync::Mutex::new(None);
        let mut guard = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let seen = guard.get_or_insert_with(|| std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
        let (old, save) = remember_name(seen, aci, name);
        if save && let Ok(json) = serde_json::to_vec(&seen) {
            let _ = std::fs::write(Self::file(), json);
        }
        old
    }
}

/// `ProfileNames::changed` on a map: (the different name before, whether the map changed).
fn remember_name(seen: &mut std::collections::HashMap<String, String>, aci: &str, name: &str) -> (Option<String>, bool) {
    if name.is_empty() {
        return (None, false);
    }
    match seen.insert(aci.to_string(), name.to_string()) {
        Some(old) if old == name => (None, false),
        Some(old) => (Some(old), true),
        None => (None, true),
    }
}

/// A change of profile name sr noticed, for one chat (the person's own, and each group with
/// them), to show again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NameChange {
    pub thread: String,
    pub ts: u64,
    pub aci: String,
    pub old: String,
    pub new: String,
}

pub struct NameChanges;

impl NameChanges {
    fn file() -> std::path::PathBuf {
        path().with_file_name("name_changes.json")
    }

    pub fn load() -> Vec<NameChange> {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn add(changes: &[NameChange]) {
        let mut all = Self::load();
        all.extend_from_slice(changes);
        if let Ok(json) = serde_json::to_vec(&all) {
            let _ = std::fs::write(Self::file(), json);
        }
    }
}

/// Safety number changes sr noticed, to show in the chats again: (thread key, when, in ms).
/// They are sr's own lines, not Signal messages, so the store doesn't have them.
pub struct KeyChanges;

impl KeyChanges {
    fn file() -> std::path::PathBuf {
        path().with_file_name("key_changes.json")
    }

    pub fn load() -> Vec<(String, u64)> {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn add(thread: &str, ts: u64) {
        let mut all = Self::load();
        all.push((thread.to_string(), ts));
        if let Ok(json) = serde_json::to_vec(&all) {
            let _ = std::fs::write(Self::file(), json);
        }
    }
}

/// View-once messages already opened (here, or on another device), by message id.
pub struct ViewedOnce;

impl ViewedOnce {
    fn file() -> std::path::PathBuf {
        path().with_file_name("viewed_once.json")
    }

    pub fn load() -> std::collections::HashSet<String> {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn add(id: &str) {
        let mut set = Self::load();
        if set.insert(id.to_string())
            && let Ok(json) = serde_json::to_vec(&set)
        {
            let _ = std::fs::write(Self::file(), json);
        }
    }

    /// Record several opened view-once ids in one read/write (offline catch-up).
    pub fn add_all(ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let mut set = Self::load();
        let mut changed = false;
        for id in ids {
            changed |= set.insert(id.clone());
        }
        if changed && let Ok(json) = serde_json::to_vec(&set) {
            let _ = std::fs::write(Self::file(), json);
        }
    }
}

/// When each disappearing message we received started its timer (read here or on another
/// device), by message id, in ms.
pub struct Expiry;

impl Expiry {
    fn file() -> std::path::PathBuf {
        path().with_file_name("expiry.json")
    }

    pub fn load() -> std::collections::HashMap<String, u64> {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(map: &std::collections::HashMap<String, u64>) {
        if let Ok(json) = serde_json::to_vec(map) {
            let _ = std::fs::write(Self::file(), json);
        }
    }
}

/// Messages deleted for everyone whose original content sr kept in the store:
/// thread key → set of sent timestamps (no message text is written here).
pub struct RemoteDeleted;

impl RemoteDeleted {
    fn file() -> std::path::PathBuf {
        path().with_file_name("remote_deleted.json")
    }

    pub fn load() -> std::collections::HashMap<String, std::collections::BTreeSet<u64>> {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save(map: &std::collections::HashMap<String, std::collections::BTreeSet<u64>>) {
        if let Ok(json) = serde_json::to_vec(map) {
            let _ = std::fs::write(Self::file(), json);
        }
    }

    pub fn for_thread(thread: &str) -> std::collections::BTreeSet<u64> {
        Self::load().remove(thread).unwrap_or_default()
    }

    pub fn add(thread: &str, ts: u64) {
        let mut map = Self::load();
        if map.entry(thread.to_string()).or_default().insert(ts) {
            Self::save(&map);
        }
    }

    pub fn remove(thread: &str, timestamps: &[u64]) {
        if timestamps.is_empty() {
            return;
        }
        let mut map = Self::load();
        let mut changed = false;
        if let Some(set) = map.get_mut(thread) {
            for ts in timestamps {
                changed |= set.remove(ts);
            }
            if set.is_empty() {
                map.remove(thread);
            }
        }
        if changed {
            Self::save(&map);
        }
    }

    pub fn clear_thread(thread: &str) {
        let mut map = Self::load();
        if map.remove(thread).is_some() {
            Self::save(&map);
        }
    }

    pub fn clear_all() {
        let _ = std::fs::remove_file(Self::file());
    }
}

#[cfg(test)]
mod identity_tests {
    use super::remember;

    #[test]
    fn a_different_key_later_is_a_change_and_the_first_sight_is_not() {
        let mut seen = std::collections::HashMap::new();
        assert_eq!(remember(&mut seen, "a", b"key one"), (false, true), "first sight: remembered, no change");
        assert_eq!(remember(&mut seen, "a", b"key one"), (false, false), "the same key again: nothing");
        assert_eq!(remember(&mut seen, "b", b"key one"), (false, true), "someone else with it: their first");
        assert_eq!(remember(&mut seen, "a", b"key two"), (true, true), "a's key is another now");
        assert_eq!(remember(&mut seen, "a", b"key two"), (false, false), "said once");
        assert!(seen.values().all(|hash| hash.len() == 16), "a short hash, not the key");
    }
}

#[cfg(test)]
mod profile_name_tests {
    use super::remember_name;

    #[test]
    fn another_name_later_is_a_change_from_the_one_before() {
        let mut seen = std::collections::HashMap::new();
        assert_eq!(remember_name(&mut seen, "a", "Ann"), (None, true), "first sight: remembered, no change");
        assert_eq!(remember_name(&mut seen, "a", "Ann"), (None, false), "the same name again: nothing");
        assert_eq!(remember_name(&mut seen, "a", ""), (None, false), "no name (a profile not read): the old one stays");
        assert_eq!(remember_name(&mut seen, "a", "Annie"), (Some("Ann".into()), true), "Ann is Annie now");
        assert_eq!(remember_name(&mut seen, "a", "Annie"), (None, false), "said once");
    }
}
