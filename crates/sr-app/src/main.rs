//! sr: a self-use, unofficial Signal desktop client for macOS. presage for the protocol (on its
//! own thread, see `backend`), Rune for the window. Not affiliated with Signal Messenger LLC.

#![forbid(unsafe_code)]

#[macro_use]
mod i18n;
mod mem;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod paste_tests;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod sticker_tests;
#[cfg(test)]
mod gif_tests;
#[cfg(test)]
mod call_tests;
#[cfg(test)]
mod mem_tests;
mod agent;
mod ai;
mod tend;
mod backend;
mod cache;
mod call;
mod model;
mod demo_art;
mod prefs;
mod secrets;
mod shell;
mod store;
mod transfer;
mod ui;
mod voice;
mod gif;
mod groups;
mod update;

use backend::{Cmd, Event, Handle};
use model::{Att, ContactRow, Msg, Status, ThreadRow};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use rune::{App, AppSpec, TextEdit, Titlebar, Tx, Waker};

/// A sticker pack opened from a sticker in a chat (Signal's "表情包" preview): which pack,
/// and the pack once it's here (`failed` when it couldn't be had).
pub struct PackPreview {
    pub id: String,
    pub key: String,
    pub pack: Option<model::PackView>,
    pub failed: bool,
    /// Its link was copied (the button says so).
    pub copied: bool,
    /// "移除" was pressed: asking first, as Signal does.
    pub confirm_remove: bool,
    /// Being installed or removed (the backend answers with `Event::PackInstalled`).
    pub busy: bool,
}

/// The in-app photo viewer: which image, turned how many quarter turns clockwise, and the
/// turned copy of its pixels (zoom fits the turned shape).
pub struct Viewer {
    pub key: String,
    pub quarter: u8,
    pub turned: Option<rune::Pixels>,
    /// The whole picture, decoded while the viewer shows it (rows hold a smaller one).
    pub full: Option<rune::Image>,
    /// Whether `turned` was made from `full`.
    pub turned_full: bool,
    /// The whole picture's size in pixels, so the row's smaller one stands in at it.
    pub size: Option<(u32, u32)>,
}

/// Pictures in messages decode no larger than a bubble draws them (360 pt), at 2×; the viewer
/// decodes the whole picture while it shows it.
const PHOTO_PT: f32 = 400.0;
/// GIFs looping at once, at most (the rows near the screen rarely show more).
const MAX_GIFS: usize = 12;
/// The details page's media grid draws 132 pt cells.
const GRID_PT: f32 = 132.0;
/// Faces decode for the largest place they show (80 pt), at 2×.
const AVATAR_PT: f32 = 96.0;
/// Sticker picker cells (the one held large decodes whole, and moves).
const STICKER_PT: f32 = 80.0;

/// A voice message being recorded in the composer: the recorder, and the input level sampled
/// about twelve times a second (drawn as a waveform that scrolls in from the right).
pub struct VoiceRec {
    pub rec: rune::Recorder,
    pub levels: Vec<f32>,
    sampled: std::time::Instant,
}

/// Suggestions over the composer: group members after "@", or emoji after ":" (byte offset of
/// the trigger, (label, value) items, the highlighted one).
pub struct Suggest {
    pub mention: bool,
    pub start: usize,
    pub items: Vec<(String, String)>,
    pub sel: usize,
}

/// `e` in the chosen default skin tone, where it takes one.
pub fn toned(e: &'static emojis::Emoji, tone: u8) -> &'static str {
    use emojis::SkinTone as T;
    let t = match tone {
        1 => T::Light,
        2 => T::MediumLight,
        3 => T::Medium,
        4 => T::MediumDark,
        5 => T::Dark,
        _ => return e.as_str(),
    };
    e.with_skin_tone(t).map_or(e.as_str(), |x| x.as_str())
}

/// Choosing people: for a new group (with its name), or to add to a group.
pub struct PeoplePick {
    pub add_to: Option<String>,
    pub title: TextEdit,
    pub query: TextEdit,
    pub chosen: Vec<String>,
}

/// Signal's New chat panel, in place of the chat list: search contacts and groups, or find
/// someone by username or phone number.
/// The chat menu's pages: its list, or the choices of one of its entries.
#[derive(Clone, Copy, PartialEq)]
pub enum ChatMenu {
    Main,
    Timer,
    Mute,
}

/// The narrowest the window goes, and the width under which it shows one column: the chat,
/// or the list in its place.
pub const MIN_SIZE: (f32, f32) = (480.0, 600.0);
pub const ONE_COLUMN_UNDER: f32 = 760.0;

pub struct MsgMenu {
    pub id: String,
    pub x: f32,
    pub y: f32,
}

pub struct NewChat {
    pub page: NewChatPage,
    /// The panel's search box.
    pub query: TextEdit,
    /// The username / phone number on those pages.
    pub field: TextEdit,
    /// A lookup is out.
    pub finding: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NewChatPage {
    Home,
    Username,
    Phone,
}

/// Where the updater is.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(update::Release),
    Downloading(String),
    /// Downloaded and checked: a restart swaps it in.
    Ready { version: String, notes: String, app: std::path::PathBuf },
    Failed(String),
}

enum UpdateMsg {
    Checked(Result<Option<update::Release>, String>, bool),
    Downloaded(Result<std::path::PathBuf, String>, update::Release),
}

/// A video playing in the overlay.
pub struct VideoView {
    pub key: String,
    pub player: rune::Player,
    /// GIFs loop silently with no audio track.
    pub gif: bool,
}

/// Signal's longest voice message.
const VOICE_MAX_SECS: f64 = 3600.0;
const VOICE_SAMPLE: std::time::Duration = std::time::Duration::from_millis(80);

/// The details page's views.
#[derive(Clone, Copy, PartialEq)]
pub enum DetailsPage {
    Main,
    Media,
    Safety,
}

/// The composer's picker: emoji, stickers or GIFs.
#[derive(Clone, Copy, PartialEq)]
pub enum PickerTab {
    Emoji,
    Sticker,
    Gif,
}

#[derive(Clone, Copy, PartialEq)]
pub enum SettingsPage {
    Account,
    General,
    Notifications,
    Appearance,
    Chats,
    Calls,
    Privacy,
    Ai,
    About,
}

#[derive(Default, Clone)]
pub struct Account {
    pub device_id: u32,
    pub number: String,
    pub aci: String,
}

#[derive(PartialEq)]
pub enum Screen {
    Starting,
    Unlock,
    Link,
    Main,
}

pub struct State {
    pub screen: Screen,
    /// AI agents on this Mac (MCP): the socket, and what they did and asked (the Agent chat).
    pub agent: agent::Agent,
    /// Settings → AI: the chat picker for sharing chats with agents is open.
    pub agent_pick: bool,
    /// Which agent's connect line Settings → AI shows (0: Claude Code).
    pub agent_tab: usize,
    /// Chats an agent looks after: new messages waiting, runs going on.
    pub tender: tend::Tender,
    /// The Agent chat: the entry whose details are out, and the rows of squares listed whole
    /// (by their first entry).
    pub agent_open: Option<u64>,
    pub agent_listed: HashSet<u64>,
    /// The open chat's 托管 panel is out, with its instructions being edited.
    pub tend_open: bool,
    pub tend_note: TextEdit,
    /// Whether Antigravity has sr among its MCP servers (checked when it's picked to look after a chat).
    pub agy_sr: Option<Result<bool, String>>,
    /// Settings → AI: the agents on this Mac and whether sr is connected to them; why a
    /// connect didn't work; the hand-made commands shown.
    pub clis: Vec<(agent::Cli, agent::CliState)>,
    pub cli_note: Option<String>,
    pub agent_manual: bool,
    /// Voice to text and unread summaries: results, jobs, the summary shown.
    pub ai: ai::Ai,
    /// Settings → AI: the key, model and address being typed for the chosen provider.
    pub ai_key_edit: TextEdit,
    pub ai_model_edit: TextEdit,
    pub ai_base_edit: TextEdit,
    /// The xAI key for voice to text through Grok (when summaries go elsewhere).
    pub stt_key_edit: TextEdit,
    pub passphrase: TextEdit,
    /// Second entry when creating a store.
    pub confirm: TextEdit,
    /// No store yet: the passphrase entered creates it.
    pub new_store: bool,
    pub remember: bool,
    pub show_passphrase: bool,
    pub unlock_error: Option<String>,
    pub unlocking: bool,
    /// QR modules of the provisioning link, row-major.
    pub qr: Option<Vec<Vec<bool>>>,
    pub linking: bool,
    /// Linking stopped: `Some(None)` its codes expired unscanned, `Some(Some(e))` it failed.
    pub link_failed: Option<Option<String>>,
    pub threads: Vec<ThreadRow>,
    pub contacts: Vec<ContactRow>,
    pub search: TextEdit,
    pub settings_open: bool,
    pub settings_page: SettingsPage,
    pub settings_note: String,
    pub prefs: prefs::Prefs,
    pub account: Account,
    pub keychain_saved: bool,
    /// Passphrase field in Privacy for saving to the Keychain.
    pub keychain_edit: TextEdit,
    /// App lock: the main screen is covered until the passphrase is entered again.
    pub locked: bool,
    pub lock_edit: TextEdit,
    pub lock_error: Option<String>,
    blurred_at: Option<std::time::Instant>,
    pub unlink_armed: bool,
    pub relink_armed: bool,
    /// Unlinking failed (the server couldn't be reached or refused): relinking on this Mac is
    /// offered, armed by a first click.
    pub unlink_failed: bool,
    /// The server refused this device: the chat list says so, and a click offers a relink.
    pub unlinked: bool,
    /// Asking whether to relink now (from the list's notice).
    pub relink_ask: bool,
    /// The sticker pack a sticker in a chat opened.
    pub sticker_pack: Option<PackPreview>,
    pub relink_here_armed: bool,
    pub focused: bool,
    /// Headless `--scene icon`: render the app icon only.
    pub icon_mode: bool,
    /// Headless `--scene status-icons`: the delivery-state icons, for design checks.
    pub icons_preview: bool,
    tray: Option<rune::Tray>,
    last_badge: u32,
    frame_saved: bool,
    /// Notification ids posted per thread, to take back when it's read.
    notified: HashMap<String, Vec<String>>,
    /// Per thread: newest incoming message already marked read.
    read_marks: HashMap<String, u64>,
    /// When each disappearing message we received started its timer (by message id).
    expiry: HashMap<String, u64>,
    /// Who is typing in which thread, until when.
    pub typing_in: HashMap<String, (String, std::time::Instant)>,
    /// Who it is (their ACI), for the face beside a group's typing bubble.
    pub typing_who: HashMap<String, String>,
    /// Phone's privacy settings (synced): send read receipts, send typing indicators.
    pub read_receipts: bool,
    pub typing_indicators: bool,
    /// Our own typing: the thread we told, when we last said "started", last keystroke.
    typing_out: Option<(String, std::time::Instant)>,
    last_keystroke: Option<std::time::Instant>,
    pub selected: Option<String>,
    pub msgs: Vec<Msg>,
    pub composer: TextEdit,
    /// The text of the composer's last copy or cut, so pasting it back keeps its formatting
    /// (Signal's own clipboard form) while a paste from elsewhere brings only its words.
    pub composer_copy: Option<String>,
    /// The message the next send replies to.
    pub replying: Option<Msg>,
    /// Our message the composer is editing (its text replaces the old on send).
    pub editing: Option<Msg>,
    /// Messages whose spoilers were clicked open.
    pub revealed: HashSet<String>,
    /// Files waiting in the composer (picked, dropped or pasted), sent with the text.
    pub staged: Vec<std::path::PathBuf>,
    /// A voice message being recorded (the composer shows the recording bar instead).
    pub recording: Option<VoiceRec>,
    /// A stopped recording to listen to before sending (as a local voice attachment).
    pub voice_draft: Option<Att>,
    pub update: UpdateState,
    update_tx: std::sync::mpsc::Sender<UpdateMsg>,
    update_rx: std::sync::mpsc::Receiver<UpdateMsg>,
    update_next: Option<std::time::Instant>,
    pub suggest: Option<Suggest>,
    /// Editing a group's name and description (thread key, fields).
    pub group_edit: Option<(String, TextEdit, TextEdit)>,
    pub people_pick: Option<PeoplePick>,
    pub new_chat: Option<NewChat>,
    /// Our profile (given, family, about, emoji), once read; and its editor while open.
    pub my_profile: Option<(String, String, String, String)>,
    pub profile_edit: Option<(TextEdit, TextEdit, TextEdit)>,
    /// The phone's chat states have arrived (until then nothing counts as a message request).
    chat_sync_loaded: bool,
    /// A destructive action waiting for "确定" (deleting a chat).
    pub confirm_delete_chat: Option<String>,
    /// Choosing messages (Signal's "选择"): the chosen row ids.
    pub selecting: Option<HashSet<String>>,
    /// More messages to forward after `forwarding` (forwarding a selection).
    forward_more: Vec<Msg>,
    /// An attachment to offer "另存为" for once it has downloaded.
    save_after: Option<String>,
    /// "信息" open for this message (row id), with the receipts read when it opened.
    pub info: Option<(String, HashMap<String, u8>)>,
    /// Group members (ACI, name) by thread key, for @mentions.
    pub members: HashMap<String, Vec<(String, String)>>,
    /// Group → member ACI → the label they gave themselves there (Signal's member label).
    pub labels: HashMap<String, HashMap<String, String>>,
    /// When a time on screen next changes its words ("刚刚" → "1分钟"): redraw then.
    pub clock_due: Option<u64>,
    /// The view-once message open in the viewer (closing it uses it up), or waiting to open.
    viewing_once: Option<String>,
    open_once_after: Option<String>,
    /// Which pinned message the bar shows (they cycle on click).
    pub pin_index: usize,
    /// Unsent text per chat (Signal keeps a draft per conversation), kept in the encrypted
    /// cache a moment after typing stops.
    pub drafts: HashMap<String, String>,
    drafts_dirty: Option<std::time::Instant>,
    disk: Option<cache::Cache>,
    /// The GIF tab: results (search, a category, or trending), whether more pages follow,
    /// loading and failure; stills land in `images` as `gifstill:<id>`; the hovered one plays
    /// its preview; GIFs being fetched to send.
    pub gif_results: Vec<model::Gif>,
    pub gif_cat: usize,
    pub gifs_more: bool,
    pub gifs_loading: bool,
    pub gifs_error: Option<String>,
    gifs_seq: u64,
    gifs_due: Option<std::time::Instant>,
    gif_asked: HashSet<String>,
    pub gif_hover: Option<String>,
    pub gif_previews: HashMap<String, rune::Player>,
    gif_sending: HashMap<String, model::Gif>,
    /// The oldest loaded message's time in the open chat (older ones arriving re-lay the timeline).
    msgs_first_ts: Option<u64>,
    /// The list shows the archived chats instead.
    pub show_archived: bool,
    /// The phone's chat folders, and the one the list shows (`None`: all chats).
    pub folders: Vec<model::Folder>,
    pub folder: Option<usize>,
    /// Unread messages when the open chat was opened, and the first of them (the "未读消息"
    /// divider goes above it; the chat opens scrolled to it).
    unread_at_open: u32,
    pub unread_from: Option<(String, u32)>,
    scroll_to_unread: bool,
    /// The person just sent something in the open chat: it goes down to it, wherever it was
    /// scrolled, as Signal goes to a message just sent.
    scroll_down: bool,
    /// "点击以进行重连" pressed: "连接中……" shows for a few seconds, as Signal's does.
    reconnecting_at: Option<std::time::Instant>,
    /// In-chat search: the chat the sidebar's search is limited to.
    pub search_in: Option<String>,
    /// Messages found for `hits_query`, newest first; `searching` while a newer query runs.
    pub hits: Vec<model::SearchHit>,
    pub hits_query: String,
    pub searching: bool,
    search_seq: u64,
    search_asked: String,
    search_due: Option<std::time::Instant>,
    /// A search result to bring into view once its chat has loaded (whether the whole history
    /// was asked for, and since when we've waited).
    jump_to: Option<(model::SearchHit, bool, std::time::Instant)>,
    /// The message flashing after a jump.
    pub flash: Option<(String, std::time::Instant)>,
    /// The timeline is scrolled well up from its end (shows "jump to latest").
    pub far_from_bottom: bool,
    /// Messages that arrived while scrolled up.
    pub unseen_below: u32,
    /// Bumped when rows leave the timeline (deleted, expired), so its layout starts over.
    pub timeline_epoch: u32,
    /// The message being forwarded, with the chat picker open.
    pub forwarding: Option<Msg>,
    pub forward_query: TextEdit,
    /// Pinned chats in the phone's order.
    pub pinned: Vec<String>,
    pub emoji_open: bool,
    /// A message's right-click menu (reactions over actions), open at a window point.
    pub msg_menu: Option<MsgMenu>,
    /// "删除消息？" for this message.
    pub confirm_delete_msg: Option<String>,
    /// The picker opened from the menu's "more" to react to this message, at this point.
    pub react_to: Option<(String, f32, f32)>,
    pub viewer: Option<Viewer>,
    pub zoom: rune_kit::ImageZoom,
    /// The conversation's details page instead of its messages.
    pub details_open: bool,
    pub details_page: DetailsPage,
    pub details: Option<model::Details>,
    pub members_all: bool,
    pub member_query: Option<TextEdit>,
    pub nickname_edit: Option<TextEdit>,
    /// Mute, archive and nickname per chat as the phone synced them.
    pub chat_sync: HashMap<String, model::ChatSync>,
    pub picker_tab: PickerTab,
    pub emoji_query: TextEdit,
    /// Sticker picker contents (recent ones we sent, packs), once loaded.
    pub sticker_recent: Vec<model::StickerRef>,
    pub sticker_packs: Vec<model::PackView>,
    stickers_requested: bool,
    /// A sticker pressed in the picker, and since when: held past `STICKER_HOLD` it previews.
    pub sticker_press: Option<(model::StickerRef, std::time::Instant)>,
    /// The sticker shown large while the press is held (Signal's press-and-hold preview).
    pub sticker_preview: Option<model::StickerRef>,
    /// Decoded images (stickers, photos) by attachment key.
    pub images: HashMap<String, rune::Image>,
    /// Profile and group avatars by thread key (`me` for ours).
    pub avatars: HashMap<String, rune::Image>,
    /// Donor badges by thread key (`c:<aci>`).
    pub badges: HashMap<String, ui::Badge>,
    avatars_pending: HashSet<String>,
    /// Downloaded attachment bytes by key, for opening in another app.
    pub blobs: HashMap<String, Arc<[u8]>>,
    /// Cells built this frame that show a picture (`mount_images`), decoded by the next polls.
    mounted: std::cell::RefCell<HashSet<String>>,
    /// Pictures of the message rows on screen or kept built near it (`rows_visible`).
    visible: HashSet<String>,
    /// Every attachment of those rows: the ones whose bytes stay in memory.
    near: HashSet<String>,
    /// The rows on screen (1-based, as `rows_visible` gets them): GIFs nearest them play first.
    screen_rows: std::ops::Range<usize>,
    /// Attachments already asked into the disk cache (`Cmd::Prefetch`).
    prefetched: HashSet<String>,
    /// Pictures asked for whose bytes aren't downloaded: not asked for again every frame.
    undecodable: HashSet<String>,
    /// The sticker picker's stickers as they came (WebP, small): decoded while it shows them.
    pub sticker_bytes: HashMap<String, Arc<[u8]>>,
    /// Whether any of them is decoded (dropped when the picker closes).
    stickers_decoded: bool,
    /// When the next memory line goes to the diagnostics log.
    mem_log_at: std::time::Instant,
    pub fetching: HashSet<String>,
    pub failed: HashSet<String>,
    /// Gone from the server (history-transfer attachments older than its retention).
    pub expired: HashSet<String>,
    /// Attachments to open once their download lands.
    open_after: HashSet<String>,
    /// Images whose size the view waits for (rows lay out from it).
    awaiting_size: HashSet<String>,
    image_cache: Option<rune::ImageCache>,
    /// Voice notes: waveform and duration once analysed; players once played.
    pub voice: HashMap<String, voice::VoiceInfo>,
    pub players: HashMap<String, rune::Player>,
    pub playing: Option<String>,
    /// Voice note speed (Signal's 1× / 1.5× / 2×).
    pub voice_rate: f32,
    /// Muted state for video and voice playback, and the non-zero volume to return to on unmute.
    pub media_muted: bool,
    volume_restore: f32,
    /// Videos: first frames by attachment key (and which are still decoding), the decrypted
    /// files AVFoundation plays (kept out of memory), GIFs looping inline, the overlay player.
    pub thumbs: HashMap<String, rune::Thumbnails>,
    thumbs_pending: HashSet<String>,
    pub media_files: HashMap<String, std::path::PathBuf>,
    pub gifs: HashMap<String, rune::Player>,
    pub video: Option<VideoView>,
    play_video_after: Option<String>,
    play_after: Option<String>,
    voice_tx: std::sync::mpsc::Sender<(String, Option<voice::VoiceInfo>)>,
    voice_rx: std::sync::mpsc::Receiver<(String, Option<voice::VoiceInfo>)>,
    waker: Option<Waker>,
    pub status: String,
    /// A passing problem (send or sync failure), shown at the foot of the thread list.
    pub notice: Option<String>,
    /// In a one-column window: the settings' list of pages shows in the page's place.
    pub settings_menu: bool,
    /// In a one-column window: the list shows in the chat's place.
    pub list_over_chat: bool,
    /// The open chat's menu (the ⋯ at its top right), and which of its pages shows.
    pub chat_menu: Option<ChatMenu>,
    /// "屏蔽 X？" for this chat.
    pub confirm_block: Option<String>,
    /// A group member's card, opened from their face or name in the group (their ACI and name).
    pub member_card: Option<(String, String)>,
    /// Each member's place in the open group's name colours (`ui::member_colors`).
    pub name_places: HashMap<String, usize>,
    /// The call on screen, and its helper process while there is one.
    pub calls: call::Calls,
    /// The ring or ringback playing (whether it is the incoming one, and its player).
    call_tone: Option<(bool, rune::Player)>,
    /// What the log last said of the call (so each step is said once).
    call_logged: String,
    /// The call fills the chat area (Signal's call screen); off, it is a pill over the chat.
    pub call_full: bool,
    /// The device menu over the call screen (microphone and speakers).
    pub call_device_menu: bool,
    /// A call waiting on the system's microphone prompt: the answer as it lands, and what it's for.
    mic_wait: Option<(Arc<std::sync::Mutex<Option<rune::MicPermission>>>, MicFor)>,
    /// "允许访问麦克风": a call needs the microphone and macOS has it refused.
    pub mic_needed: bool,
    /// Waiting on macOS about the camera (the helper asks it), for this.
    camera_wait: Option<(Arc<std::sync::Mutex<Option<bool>>>, MicFor)>,
    /// "允许访问摄像头": a video call needs the camera and macOS has it refused.
    pub camera_needed: bool,
    /// Settings > Calls: the microphones and speakers, as the helper lists them (off the main
    /// thread; `None` until asked).
    pub call_devices: Option<Result<call::Devices, String>>,
    call_devices_rx: Option<std::sync::mpsc::Receiver<Result<call::Devices, String>>>,
    /// Which device list of Settings > Calls is open ("mic" or "speaker").
    pub device_select: Option<&'static str>,
    /// Sends kept until they went out, for "重试发送", by local id.
    outbox: HashMap<String, Outbox>,
    /// Receipts that came while a send was still going out, by message time: a group's quick
    /// readers answer before the send to everyone is done, so before the message on screen
    /// has its time (`SendResult`). Kept only while sends are in flight.
    early_receipts: HashMap<u64, Status>,
    /// System appearance, mirrored from the view so lazily built rows can read it.
    pub dark: std::cell::Cell<bool>,
    backend: Option<Handle>,
    next_local: u64,
    quit_requested: bool,
    /// Grow a small window to the default size on the next poll (link and main screens).
    ensure_size: bool,
    pub window_size: std::cell::Cell<(f32, f32)>,
}

impl Default for State {
    fn default() -> Self {
        let (voice_tx, voice_rx) = std::sync::mpsc::channel();
        let (update_tx, update_rx) = std::sync::mpsc::channel();
        let prefs = prefs::Prefs::load();
        let media_muted = prefs.media_volume <= 0.0;
        let volume_restore = if prefs.media_volume > 0.0 { prefs.media_volume } else { 1.0 };
        State {
            screen: Screen::Starting,
            agent: agent::Agent::default(),
            agent_pick: false,
            agent_tab: 0,
            tender: tend::Tender::default(),
            agent_open: None,
            agent_listed: HashSet::new(),
            tend_open: false,
            tend_note: TextEdit::new(""),
            agy_sr: None,
            clis: Vec::new(),
            cli_note: None,
            agent_manual: false,
            ai: ai::Ai::default(),
            ai_key_edit: TextEdit::new(""),
            ai_model_edit: TextEdit::new(""),
            ai_base_edit: TextEdit::new(""),
            stt_key_edit: TextEdit::new(""),
            passphrase: TextEdit::new(""),
            confirm: TextEdit::new(""),
            new_store: false,
            remember: true,
            show_passphrase: false,
            unlock_error: None,
            unlocking: false,
            qr: None,
            linking: false,
            link_failed: None,
            threads: Vec::new(),
            contacts: Vec::new(),
            search: TextEdit::new(""),
            settings_open: false,
            settings_page: SettingsPage::Account,
            settings_note: String::new(),
            prefs,
            account: Account::default(),
            keychain_saved: false,
            keychain_edit: TextEdit::new(""),
            locked: false,
            lock_edit: TextEdit::new(""),
            lock_error: None,
            blurred_at: None,
            unlink_armed: false,
            relink_armed: false,
            unlink_failed: false,
            unlinked: false,
            relink_ask: false,
            sticker_pack: None,
            relink_here_armed: false,
            focused: true,
            icon_mode: false,
            icons_preview: false,
            tray: None,
            last_badge: 0,
            frame_saved: false,
            notified: HashMap::new(),
            read_marks: prefs::load_read_marks(),
            expiry: prefs::Expiry::load(),
            typing_in: HashMap::new(),
            typing_who: HashMap::new(),
            read_receipts: true,
            typing_indicators: true,
            typing_out: None,
            last_keystroke: None,
            selected: None,
            msgs: Vec::new(),
            composer: composer_edit(""),
            composer_copy: None,
            replying: None,
            editing: None,
            revealed: HashSet::new(),
            staged: Vec::new(),
            recording: None,
            voice_draft: None,
            update: UpdateState::Idle,
            update_tx,
            update_rx,
            update_next: None,
            suggest: None,
            confirm_delete_chat: None,
            chat_sync_loaded: false,
            my_profile: None,
            group_edit: None,
            people_pick: None,
            new_chat: None,
            profile_edit: None,
            selecting: None,
            forward_more: Vec::new(),
            save_after: None,
            info: None,
            members: HashMap::new(),
            labels: HashMap::new(),
            clock_due: None,
            viewing_once: None,
            open_once_after: None,
            pin_index: 0,
            drafts: HashMap::new(),
            drafts_dirty: None,
            disk: None,
            gif_results: Vec::new(),
            gif_cat: 0,
            gifs_more: false,
            gifs_loading: false,
            gifs_error: None,
            gifs_seq: 0,
            gifs_due: None,
            gif_asked: HashSet::new(),
            gif_hover: None,
            gif_previews: HashMap::new(),
            gif_sending: HashMap::new(),
            msgs_first_ts: None,
            show_archived: false,
            folders: Vec::new(),
            folder: None,
            unread_at_open: 0,
            unread_from: None,
            scroll_to_unread: false,
            scroll_down: false,
            reconnecting_at: None,
            search_in: None,
            hits: Vec::new(),
            hits_query: String::new(),
            searching: false,
            search_seq: 0,
            search_asked: String::new(),
            search_due: None,
            jump_to: None,
            flash: None,
            far_from_bottom: false,
            unseen_below: 0,
            timeline_epoch: 0,
            forwarding: None,
            forward_query: TextEdit::new(""),
            pinned: Vec::new(),
            emoji_open: false,
            msg_menu: None,
            confirm_delete_msg: None,
            react_to: None,
            viewer: None,
            zoom: rune_kit::ImageZoom::new(),
            details_open: false,
            details_page: DetailsPage::Main,
            details: None,
            members_all: false,
            member_query: None,
            nickname_edit: None,
            chat_sync: HashMap::new(),
            picker_tab: PickerTab::Emoji,
            emoji_query: TextEdit::new(""),
            sticker_recent: Vec::new(),
            sticker_packs: Vec::new(),
            stickers_requested: false,
            sticker_press: None,
            sticker_preview: None,
            images: HashMap::new(),
            avatars: HashMap::new(),
            badges: HashMap::new(),
            avatars_pending: HashSet::new(),
            blobs: HashMap::new(),
            mounted: Default::default(),
            visible: HashSet::new(),
            near: HashSet::new(),
            screen_rows: 0..0,
            prefetched: HashSet::new(),
            undecodable: HashSet::new(),
            sticker_bytes: HashMap::new(),
            stickers_decoded: false,
            mem_log_at: std::time::Instant::now() + std::time::Duration::from_secs(60),
            fetching: HashSet::new(),
            failed: HashSet::new(),
            expired: HashSet::new(),
            open_after: HashSet::new(),
            awaiting_size: HashSet::new(),
            image_cache: None,
            voice: HashMap::new(),
            thumbs: HashMap::new(),
            voice_rate: 1.0,
            media_muted,
            volume_restore,
            thumbs_pending: HashSet::new(),
            media_files: HashMap::new(),
            gifs: HashMap::new(),
            video: None,
            play_video_after: None,
            players: HashMap::new(),
            playing: None,
            play_after: None,
            voice_tx,
            voice_rx,
            waker: None,
            status: starting_status().into(),
            notice: None,
            settings_menu: true,
            list_over_chat: false,
            chat_menu: None,
            confirm_block: None,
            member_card: None,
            name_places: HashMap::new(),
            calls: call::Calls::default(),
            call_tone: None,
            call_logged: String::new(),
            call_full: true,
            call_device_menu: false,
            mic_wait: None,
            mic_needed: false,
            camera_wait: None,
            camera_needed: false,
            call_devices: None,
            call_devices_rx: None,
            device_select: None,
            outbox: HashMap::new(),
            early_receipts: HashMap::new(),
            dark: std::cell::Cell::new(true),
            backend: None,
            next_local: 0,
            quit_requested: false,
            ensure_size: false,
            window_size: std::cell::Cell::new((1100.0, 760.0)),
        }
    }
}

/// What a call waits on the microphone (and, with video, the camera) for: placing one to a
/// chat, answering (with our camera on or not), or turning the camera on during one.
#[derive(Clone, Debug, PartialEq)]
enum MicFor {
    Place(String, call::Media),
    Answer { video: bool },
    Camera,
}

impl MicFor {
    fn wants_camera(&self) -> bool {
        matches!(self, MicFor::Place(_, call::Media::Video) | MicFor::Answer { video: true } | MicFor::Camera)
    }
}

/// What a send was, to send it again.
#[derive(Clone)]
enum Outgoing {
    Text { text: String, ranges: Vec<model::WireRange>, quote: Option<Box<model::Quote>> },
    Files { paths: Vec<std::path::PathBuf>, text: String, kind: model::SendKind },
    Sticker(model::StickerRef),
}

/// A send kept until it went: its chat, what it was, its time once tried (a try again keeps
/// it), the tries on a lost connection and when the next is due, and the message once it
/// failed for good (shown again when the chat is opened again, with "重试发送").
struct Outbox {
    thread: String,
    what: Outgoing,
    ts: Option<u64>,
    tries: u8,
    again_at: Option<std::time::Instant>,
    failed: Option<Msg>,
}

/// After a lost connection a send goes again by itself after these waits (about a minute in
/// all), as Signal keeps a message "sending" through a dropped connection; then it's failed.
const SEND_AGAIN_AFTER: [u64; 5] = [2, 4, 8, 16, 30];

impl State {
    fn cmd(&self, c: Cmd) {
        if let Some(b) = &self.backend {
            let _ = b.cmds.send(c);
        }
    }

    /// Send a message, keeping what it was until it has gone (to send it again).
    fn send_out(&mut self, thread: String, local_id: String, what: Outgoing) {
        self.send_out_as(thread, local_id, what, true);
    }

    /// `mine`: the person sent it (so what waited for an agent there is theirs now); not an
    /// agent's reply.
    fn send_out_as(&mut self, thread: String, local_id: String, what: Outgoing, mine: bool) {
        if mine {
            self.tend_handled(&thread);
            if self.selected.as_deref() == Some(thread.as_str()) {
                self.scroll_down = true;
            }
        }
        self.outbox.insert(local_id.clone(), Outbox { thread, what, ts: None, tries: 0, again_at: None, failed: None });
        self.send_again(&local_id);
    }

    /// (Re)send what the outbox holds under `local_id`, at its first time if it was tried.
    fn send_again(&mut self, local_id: &str) {
        let Some(out) = self.outbox.get_mut(local_id) else { return };
        out.again_at = None;
        let (thread, local_id, ts) = (out.thread.clone(), local_id.to_string(), out.ts);
        let cmd = match out.what.clone() {
            Outgoing::Text { text, ranges, quote } => Cmd::Send { thread, local_id, text, ranges, quote: quote.map(|q| *q), ts },
            Outgoing::Files { paths, text, kind } => Cmd::SendFiles { thread, local_id, paths, text, kind, ts },
            Outgoing::Sticker(sticker) => Cmd::SendSticker { thread, local_id, sticker, ts },
        };
        self.cmd(cmd);
    }

    /// Sends whose next try is due go again; says when the next one is (to wake then).
    fn send_due(&mut self) -> Option<std::time::Duration> {
        let now = std::time::Instant::now();
        let due: Vec<String> = self.outbox.iter().filter(|(_, o)| o.again_at.is_some_and(|at| at <= now)).map(|(id, _)| id.clone()).collect();
        for id in due {
            self.send_again(&id);
        }
        self.outbox.values().filter_map(|o| o.again_at).min().map(|at| at.saturating_duration_since(now))
    }

    /// Whether a message that didn't go can be sent again from here.
    pub fn can_retry(&self, m: &Msg) -> bool {
        matches!(m.status, Status::Failed(_)) && self.outbox.get(&m.id).is_some_and(|o| o.again_at.is_none())
    }

    /// Send again a message that failed (Signal's "重试发送"), with its tries anew.
    pub fn retry_send(&mut self, local_id: &str) {
        let Some(out) = self.outbox.get_mut(local_id) else { return };
        out.tries = 0;
        out.failed = None;
        let thread = out.thread.clone();
        if let Some(m) = self.msgs.iter_mut().find(|m| m.id == local_id) {
            m.status = Status::Sending;
        }
        if let Some(row) = self.threads.iter_mut().find(|t| t.key == thread && t.last_mine) {
            row.last_status = Status::Sending;
        }
        self.send_again(local_id);
    }

    pub fn unlock(&mut self) {
        let passphrase = self.passphrase.text.clone();
        if passphrase.is_empty() || self.unlocking {
            return;
        }
        if self.new_store {
            if passphrase.chars().count() < 8 {
                self.unlock_error = Some(tr!("口令至少 8 个字符", "The passphrase needs at least 8 characters").into());
                return;
            }
            if passphrase != self.confirm.text {
                self.unlock_error = Some(tr!("两次输入不一致，请重新输入", "The two entries differ; try again").into());
                self.confirm.clear();
                return;
            }
        }
        self.unlocking = true;
        self.unlock_error = None;
        // Diagnostics only: shape of what the field holds, never the passphrase itself.
        eprintln!(
            "unlock: {} chars, non-ascii {}, whitespace {}",
            passphrase.chars().count(),
            passphrase.chars().filter(|c| !c.is_ascii()).count(),
            passphrase.chars().filter(|c| c.is_whitespace()).count(),
        );
        self.cmd(Cmd::Unlock { passphrase, remember: self.remember });
        self.passphrase.clear();
        self.confirm.clear();
    }

    pub fn start_link(&mut self) {
        self.linking = true;
        self.link_failed = None;
        self.cmd(Cmd::Link);
    }

    pub fn select(&mut self, key: &str) {
        // In a one-column window the chat takes the list's place: also when it is the chat
        // that was open before the list came out (going back to it is a click on it).
        self.list_over_chat = false;
        if self.selected.as_deref() == Some(key) {
            return;
        }
        // Each chat keeps its own unsent text.
        if let Some(old) = self.selected.clone() {
            self.stash_draft(&old);
        }
        self.tend_open = false;
        self.tend_handled(key);
        // The group's name colours from the members last known; the list is asked for again below.
        self.name_places = self.members.get(key).map(|m| ui::member_colors(m.iter().map(|(aci, _)| aci))).unwrap_or_default();
        self.composer = composer_edit(self.drafts.get(key).cloned().unwrap_or_default());
        let end = self.composer.text.len();
        self.composer.set_caret(end);
        self.stop_typing();
        self.replying = None;
        self.details_open = false;
        if self.search_in.as_ref().is_some_and(|k| k != key) {
            self.end_chat_search();
        }
        self.staged.clear();
        self.cancel_recording();
        self.discard_draft();
        self.editing = None;
        self.far_from_bottom = false;
        self.unseen_below = 0;
        self.selected = Some(key.to_string());
        self.settings_open = false;
        self.msgs.clear();
        self.msgs_first_ts = None;
        self.jump_to = None;
        self.unread_from = None;
        self.unread_at_open = 0;
        self.selecting = None;
        self.info = None;
        self.gifs.clear();
        self.close_video();
        if let Some(t) = self.threads.iter_mut().find(|t| t.key == key) {
            self.unread_at_open = t.unread;
            t.unread = 0;
        }
        if self.prefs.marked_unread.iter().any(|x| x == key) {
            self.prefs.marked_unread.retain(|x| x != key);
            self.prefs.save();
            self.unread_at_open = 0;
        }
        self.clear_notified(key);
        self.sync_badge();
        self.composer.focused = true;
        self.suggest = None;
        if key == agent::KEY {
            self.agent_seen();
            return;
        }
        // A group's members ahead of its messages: their order colours the senders' names.
        if key.starts_with("g:") && !self.members.contains_key(key) {
            self.cmd(Cmd::Members(key.to_string()));
        }
        self.cmd(Cmd::OpenThread(key.to_string()));
    }

    /// Return in the search field: open the first match.
    pub fn open_first_search_hit(&mut self) {
        if self.search_in.is_some() {
            if let Some(h) = self.hits.first().cloned() {
                self.open_hit(&h);
            }
            return;
        }
        match ui_items_first(self) {
            Some(Hit::Thread(key)) => self.select(&key),
            Some(Hit::Contact(key, title)) => self.open_contact(&key, &title),
            None => {}
        }
    }

    /// Start (or open) a 1:1 chat with a contact from search.
    pub fn open_contact(&mut self, key: &str, title: &str) {
        if !self.threads.iter().any(|t| t.key == key) {
            self.threads.insert(0, ThreadRow {
                key: key.to_string(),
                title: title.to_string(),
                is_group: false,
                is_self: false,
                subtitle: String::new(),
                last_ts: 0,
                preview: String::new(),
                last_mine: false,
                last_status: Status::Received,
                unread: 0,
                left: false,
            });
        }
        self.search.clear();
        self.select(key);
    }

    /// A chat's attachments, as it opens and as messages arrive: downloaded into the disk cache
    /// before the server drops them, but not loaded; a row loads what it shows
    /// (`rows_visible`). Without a disk cache they load now: there is nowhere else to keep them.
    fn request_atts(&mut self, msgs: &[Msg]) {
        if !self.prefs.auto_download_images {
            return;
        }
        let wanted: Vec<Att> = msgs.iter().flat_map(Msg::pictures).filter(|a| a.is_auto()).cloned().collect();
        for a in wanted {
            if self.disk.is_none() {
                self.fetch(&a);
            } else if let Some(p) = &a.pointer
                && !self.blobs.contains_key(&a.key)
                && !self.fetching.contains(&a.key)
                && self.prefetched.insert(a.key.clone())
            {
                self.cmd(Cmd::Prefetch { key: a.key.clone(), pointer: Box::new(p.clone()) });
            }
        }
    }

    /// Click on an image that isn't loaded (auto-download off, or a failed download).
    pub fn load_att(&mut self, a: &Att) {
        self.failed.remove(&a.key);
        self.fetch(a);
    }

    fn fetch(&mut self, a: &Att) {
        if self.images.contains_key(&a.key) || self.blobs.contains_key(&a.key) || self.fetching.contains(&a.key) || self.failed.contains(&a.key) {
            return;
        }
        if let Some(p) = &a.pointer {
            // Snapshot scenes and tests have no backend: straight from their disk cache.
            if self.backend.is_none() {
                if let Some(bytes) = self.disk.as_ref().and_then(|d| d.get(&a.key)) {
                    self.apply(Event::Fetched { key: a.key.clone(), result: Ok(bytes) });
                }
                return;
            }
            self.fetching.insert(a.key.clone());
            self.cmd(Cmd::Fetch { key: a.key.clone(), pointer: Box::new(p.clone()) });
        }
    }

    /// Whether the window is too narrow for the list beside the chat.
    /// What shows beside the chat list's title: as in Signal, nothing while connected or still
    /// starting up; the status while something is wrong (disconnected, can't connect), or a
    /// first link's progress.
    /// What the chat list tells about the connection, as Signal's notices above it: unlinked,
    /// the connection down, or something else under way (a history import). Nothing while
    /// connected or starting.
    pub fn conn_note(&self) -> Option<ConnNote<'_>> {
        if self.unlinked {
            return Some(ConnNote::Unlinked);
        }
        let s = self.status.as_str();
        let fine = s.is_empty() || s == starting_status() || s.starts_with("在线") || s.starts_with("Online");
        if fine {
            return None;
        }
        let down = ["连接失败", "连接断开", "Couldn't connect", "Disconnected"].iter().any(|p| s.starts_with(p));
        if down && self.reconnecting_at.is_some_and(|at| at.elapsed() < RECONNECTING_FOR) {
            return Some(ConnNote::Connecting);
        }
        if s.starts_with("正在同步消息") || s.starts_with("Syncing messages") {
            return Some(ConnNote::Syncing(s));
        }
        Some(if down { ConnNote::Down(s) } else { ConnNote::Other(s) })
    }

    /// From the notice: connect again now, not after the rest of the wait.
    pub fn reconnect(&mut self) {
        self.reconnecting_at = Some(std::time::Instant::now());
        self.cmd(Cmd::Reconnect);
    }

    /// From the list's notice: archive the store and relink on this Mac (the server has
    /// already let this device go, so there's nothing to tell it).
    pub fn relink_now(&mut self) {
        self.relink_ask = false;
        self.cmd(Cmd::RelinkHere);
        self.status = tr!("正在重启…", "Restarting…").into();
    }

    pub fn one_column(&self) -> bool {
        self.window_size.get().0 < ONE_COLUMN_UNDER
    }

    /// Whether the chat list shows. With no chat open, or a new chat being started (which
    /// happens there), it does; else as chosen: put away or not in a wide window, in the
    /// chat's place or not in a narrow one.
    pub fn list_shown(&self) -> bool {
        self.selected.is_none() || self.new_chat.is_some() || if self.one_column() { self.list_over_chat } else { !self.prefs.sidebar_hidden }
    }

    /// Bring the list out (for something done there: search, say).
    pub fn show_list(&mut self) {
        if self.one_column() {
            self.list_over_chat = true;
        } else if self.prefs.sidebar_hidden {
            self.prefs.sidebar_hidden = false;
            self.prefs.save();
        }
    }

    /// Put the list away, or bring it out (⌃⌘S). It stays while there is no chat to show.
    pub fn toggle_list(&mut self) {
        if !self.list_shown() {
            return self.show_list();
        }
        if self.selected.is_none() {
            return;
        }
        self.new_chat = None;
        if self.one_column() {
            self.list_over_chat = false;
        } else {
            self.prefs.sidebar_hidden = true;
            self.prefs.save();
        }
    }

    /// The open chat's menu. Its timer entry needs the chat's details (the timer now, and
    /// in a group whether we may change it), so they are asked for.
    pub fn open_chat_menu(&mut self) {
        let Some(key) = self.selected.clone() else { return };
        self.close_picker();
        self.chat_menu = Some(ChatMenu::Main);
        if self.details.as_ref().is_none_or(|d| d.key != key) {
            self.cmd(Cmd::Details(key));
        }
    }

    /// Choose messages, starting with none chosen.
    pub fn start_choosing(&mut self) {
        self.selecting = Some(HashSet::new());
    }

    /// The open chat's media page.
    pub fn open_media(&mut self) {
        self.open_details();
        self.details_page = DetailsPage::Media;
    }

    /// The open chat's safety number page (from a "safety number changed" line).
    pub fn view_safety_number(&mut self) {
        self.open_details();
        self.details_page = DetailsPage::Safety;
    }

    /// Someone's card, from their face or name in a group: message them, call them, see more.
    pub fn open_member_card(&mut self, aci: &str, name: &str) {
        if !aci.is_empty() && aci != self.account.aci {
            self.member_card = Some((aci.to_string(), name.to_string()));
        }
    }

    /// From the card: their own chat, and then (`call`) a voice call or (`details`) their page.
    pub fn member_card_go(&mut self, call: bool, details: bool) {
        let Some((aci, name)) = self.member_card.take() else { return };
        let key = format!("c:{aci}");
        self.details_open = false;
        self.open_contact(&key, &name);
        if call {
            self.start_call();
        }
        if details {
            self.open_details();
        }
    }

    /// A sender's place in the open group's name colours (the first for someone not in it).
    pub fn name_place(&self, aci: &str) -> usize {
        self.name_places.get(aci).copied().unwrap_or(0)
    }

    /// The label a member of the open group gave themselves there.
    pub fn member_label(&self, aci: &str) -> Option<&str> {
        self.labels.get(self.selected.as_deref()?)?.get(aci).map(String::as_str)
    }

    // ---------- calls ----------

    /// How the call's helper is started for this device (it borrows nothing: it runs while
    /// `calls` is being changed).
    fn call_helper(&self) -> impl FnOnce(std::sync::mpsc::Sender<call::HelperEvent>) -> std::io::Result<call::Helper> + use<> {
        let (device, waker, video) = (self.account.device_id, self.waker.clone(), self.calls.video.clone());
        let choice = call::Choice { mic: self.prefs.call_mic.clone(), speaker: self.prefs.call_speaker.clone(), camera: self.prefs.call_camera.clone() };
        move |events| {
            call::Helper::start(device, true, &choice, Some(video), events, move || {
                if let Some(w) = &waker {
                    w();
                }
            })
        }
    }

    /// Whether a call with this chat hides this machine's address behind Signal's relays: when
    /// set so, and with anyone whose chat isn't accepted yet (as Signal does).
    fn call_hides_ip(&self, key: &str) -> bool {
        self.prefs.always_relay_calls || self.is_request(key) || !self.threads.iter().any(|t| t.key == key)
    }

    /// Whether the open chat is someone to call: one person, accepted, not blocked, not us.
    pub fn can_call(&self) -> bool {
        let Some(key) = self.selected.as_deref() else { return false };
        let Some(peer) = key.strip_prefix("c:") else { return false };
        self.account.device_id != 0 && peer != self.account.aci && !self.is_blocked(key) && !self.is_request(key)
    }

    /// Call the person of the open chat (voice), once the microphone may be used.
    pub fn start_call(&mut self) {
        self.place_call(call::Media::Audio);
    }

    /// A video call to the person of the open chat, once the microphone and camera may be used.
    pub fn start_video_call(&mut self) {
        self.place_call(call::Media::Video);
    }

    fn place_call(&mut self, media: call::Media) {
        if !self.can_call() {
            return;
        }
        let Some(key) = self.selected.clone() else { return };
        self.with_mic(MicFor::Place(key, media));
    }

    /// Answer the call that is ringing (a video call with our camera on), once the microphone
    /// (and camera) may be used.
    pub fn call_accept(&mut self) {
        let video = self.calls.call.as_ref().is_some_and(|c| c.media == call::Media::Video);
        self.with_mic(MicFor::Answer { video });
    }

    /// Answer a video call with our camera off (Signal's "接听但不开视频").
    pub fn call_accept_without_video(&mut self) {
        self.with_mic(MicFor::Answer { video: false });
    }

    /// Our camera on or off during the call (on once macOS allows it).
    pub fn call_camera(&mut self) {
        let Some(c) = &self.calls.call else { return };
        if c.camera {
            let steps = self.calls.set_camera(false);
            self.call_do(steps);
        } else {
            self.with_camera(MicFor::Camera);
        }
    }

    /// Video needs the camera: ask macOS through the helper (it asks the person the first
    /// time), off the main thread, and go on in `poll_camera`.
    fn with_camera(&mut self, then: MicFor) {
        // Tests and snapshots never touch the camera: they take it as allowed.
        if cfg!(test) || rune::tooling::headless_run().is_some() {
            self.camera_go(then, true);
            return;
        }
        let answer = Arc::new(std::sync::Mutex::new(None));
        let (slot, waker) = (answer.clone(), self.waker.clone());
        std::thread::spawn(move || {
            *slot.lock().unwrap() = Some(call::camera_access());
            if let Some(w) = &waker {
                w();
            }
        });
        self.camera_wait = Some((answer, then));
    }

    fn poll_camera(&mut self) -> bool {
        let Some((answer, _)) = &self.camera_wait else { return false };
        let Some(ok) = *answer.lock().unwrap() else { return false };
        let Some((_, then)) = self.camera_wait.take() else { return false };
        self.camera_go(then, ok);
        true
    }

    /// The camera's answer: a video call goes on with it, or (refused) a call is placed with
    /// none but answered without video, and a dialog says how to allow it.
    fn camera_go(&mut self, then: MicFor, ok: bool) {
        if !ok {
            prefs::diag("call: no camera access");
            self.camera_needed = true;
        }
        match then {
            MicFor::Place(..) if !ok => {}
            MicFor::Answer { .. } if !ok => self.call_go(MicFor::Answer { video: false }),
            MicFor::Camera if ok => {
                let steps = self.calls.set_camera(true);
                self.call_do(steps);
            }
            MicFor::Camera => {}
            then => self.call_go(then),
        }
    }

    /// A call needs the microphone: go on when macOS allows it, ask when it hasn't been asked
    /// (the call waits for the answer), and say how to allow it when it was refused. Without
    /// this the call would connect and the other side hear nothing.
    fn with_mic(&mut self, then: MicFor) {
        use rune::MicPermission as P;
        match rune::Recorder::permission() {
            P::Granted => self.mic_go(then),
            P::Undetermined => {
                let answer = Arc::new(std::sync::Mutex::new(None));
                let (slot, waker) = (answer.clone(), self.waker.clone());
                rune::Recorder::request_permission(move |p| {
                    *slot.lock().unwrap() = Some(p);
                    if let Some(w) = &waker {
                        w();
                    }
                });
                self.mic_wait = Some((answer, then));
            }
            P::Denied | P::Restricted => {
                prefs::diag("call: no microphone access");
                self.mic_needed = true;
            }
        }
    }

    /// macOS answered about the microphone: go on with the call that waited, or say how to allow it.
    fn poll_mic(&mut self) -> bool {
        let Some((answer, _)) = &self.mic_wait else { return false };
        let Some(p) = *answer.lock().unwrap() else { return false };
        let Some((_, then)) = self.mic_wait.take() else { return false };
        if p == rune::MicPermission::Granted {
            self.mic_go(then);
        } else {
            self.mic_needed = true;
        }
        true
    }

    fn mic_go(&mut self, then: MicFor) {
        if then.wants_camera() {
            self.with_camera(then);
        } else {
            self.call_go(then);
        }
    }

    /// Place or answer the call, the microphone (and camera, for video) allowed.
    fn call_go(&mut self, then: MicFor) {
        let mut steps = match &then {
            MicFor::Place(key, media) => {
                let peer = key.trim_start_matches("c:").to_string();
                let (hide_ip, start) = (self.call_hides_ip(key), self.call_helper());
                let mut steps = self.calls.place(&peer, *media, hide_ip, start);
                // Our camera shows from the start of a video call, as it rings.
                if *media == call::Media::Video && !steps.is_empty() {
                    steps.extend(self.calls.set_camera(true));
                }
                steps
            }
            MicFor::Answer { video } => self.calls.accept(*video),
            MicFor::Camera => self.calls.set_camera(true),
        };
        if !steps.is_empty() && !matches!(then, MicFor::Camera) {
            self.call_full = true;
            self.call_device_menu = false;
        }
        steps.dedup();
        self.call_do(steps);
    }

    /// System Settings at Privacy & Security > Camera.
    pub fn open_camera_settings(&mut self) {
        self.camera_needed = false;
        let _ = std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera").spawn();
    }

    /// System Settings at Privacy & Security > Microphone.
    pub fn open_mic_settings(&mut self) {
        self.mic_needed = false;
        let _ = std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone").spawn();
    }

    /// The call screen or the pill over the chat.
    pub fn toggle_call_view(&mut self) {
        self.call_full = !self.call_full;
        self.call_device_menu = false;
    }

    /// Another microphone (`mic`) or speakers: for this call, and kept for the next ones.
    pub fn pick_call_device(&mut self, mic: bool, id: &str) {
        self.calls.switch_device(mic, id);
        let id = Some(id.to_string());
        self.set_prefs(|p| if mic { p.call_mic = id } else { p.call_speaker = id });
        if let Some(Ok(d)) = &mut self.call_devices {
            if mic { d.input = self.prefs.call_mic.clone() } else { d.output = self.prefs.call_speaker.clone() }
        }
    }

    /// Another camera: for this call (when ours is on), and kept for the next ones.
    pub fn pick_call_camera(&mut self, id: &str) {
        self.calls.switch_camera(id);
        self.set_prefs(|p| p.call_camera = Some(id.to_string()));
        if let Some(Ok(d)) = &mut self.call_devices {
            d.camera = self.prefs.call_camera.clone();
        }
    }

    /// List the microphones and speakers for Settings > Calls (the helper, on another thread).
    pub fn list_call_devices(&mut self) {
        if self.call_devices_rx.is_some() || rune::tooling::headless_run().is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let _ = tx.send(call::Devices::list());
            if let Some(w) = &waker {
                w();
            }
        });
        self.call_devices_rx = Some(rx);
    }

    fn poll_call_devices(&mut self) -> bool {
        let Some(rx) = &self.call_devices_rx else { return false };
        let Ok(mut listed) = rx.try_recv() else { return false };
        self.call_devices_rx = None;
        // What's chosen here, when it's still there; else the system's.
        if let Ok(d) = &mut listed {
            let there = |list: &[call::Device], id: &Option<String>| id.clone().filter(|id| list.iter().any(|x| &x.id == id));
            d.input = there(&d.inputs, &self.prefs.call_mic).or(d.default_input.clone());
            d.output = there(&d.outputs, &self.prefs.call_speaker).or(d.default_output.clone());
            d.camera = there(&d.cameras, &self.prefs.call_camera).or(d.default_camera.clone());
        }
        self.call_devices = Some(listed);
        true
    }

    /// Hang up, or decline the call that is ringing.
    pub fn call_hangup(&mut self) {
        let steps = self.calls.hangup();
        self.call_do(steps);
    }

    pub fn call_mute(&mut self) {
        let steps = self.calls.toggle_mute();
        self.call_do(steps);
    }

    /// Carry out what the call asked for; true when there was anything.
    fn call_do(&mut self, steps: Vec<call::Do>) -> bool {
        let any = !steps.is_empty();
        for step in steps {
            match step {
                call::Do::Send { to, to_device, call_id, signal } => {
                    prefs::diag(&format!("call: send {}{}", signal.name(), to_device.map_or(String::new(), |d| format!(" to device {d}"))));
                    self.cmd(Cmd::CallSend { to, to_device, call_id, signal });
                }
                call::Do::Prepare => self.cmd(Cmd::CallPrepare),
                call::Do::Notice(text) => self.notice = Some(text),
                call::Do::Changed => self.call_changed(),
                call::Do::Log(record) => {
                    prefs::diag(&format!("call: logged ({}, {})", if record.incoming { "incoming" } else { "outgoing" }, if record.accepted { "answered" } else { "not answered" }));
                    self.cmd(Cmd::CallLog(record));
                }
            }
        }
        any
    }

    /// The call moved on: the sound for where it is now, a notification for one coming in,
    /// and a line in the log (what kind and which step; never who).
    fn call_changed(&mut self) {
        let call = self.calls.call.clone();
        if call.is_none() {
            self.call_device_menu = false;
        }
        let sounds = self.prefs.call_sounds;
        let tone = call.as_ref().filter(|_| sounds).and_then(|c| match c.phase {
            call::Phase::Ringing if c.incoming => Some(true),
            call::Phase::Starting | call::Phase::Ringing if !c.incoming => Some(false),
            _ => None,
        });
        if tone != self.call_tone.as_ref().map(|(incoming, _)| *incoming) {
            if let Some((_, player)) = self.call_tone.take() {
                player.pause();
            }
            if let Some(incoming) = tone
                && rune::tooling::headless_run().is_none()
                && let Some(path) = voice::call_tone(incoming)
            {
                let player = rune::Player::audio(path.to_string_lossy().into_owned());
                player.set_looping(true);
                player.play();
                self.call_tone = Some((incoming, player));
            }
        }
        let Some(c) = call else {
            self.call_logged.clear();
            return;
        };
        let step = match c.phase {
            call::Phase::Starting => "starting",
            call::Phase::Ringing => "ringing",
            call::Phase::Connecting => "connecting",
            call::Phase::Connected { .. } => "connected",
            call::Phase::Ended { .. } => "ended",
        };
        let line = format!(
            "call: {} {:?}, {step}{}{}{}",
            if c.incoming { "incoming" } else { "outgoing" },
            c.media,
            if c.hide_ip { ", address hidden" } else { "" },
            c.relayed.map_or(String::new(), |r| if r { ", relayed".into() } else { ", direct".into() }),
            c.reason.as_ref().map_or(String::new(), |r| format!(" ({r})")),
        );
        if line == self.call_logged {
            return;
        }
        prefs::diag(&line);
        self.call_logged = line;
        // A call coming in starts ringing: say so, in case sr isn't in front.
        if c.incoming && c.phase == call::Phase::Ringing && rune::tooling::headless_run().is_none() {
            let key = format!("c:{}", c.peer);
            let name = self.title_of(&key, &self.threads.iter().find(|t| t.key == key).map(|t| t.title.clone()).unwrap_or_default());
            shell::notify(&format!("call-{}", c.call_id), &key, &name, tr!("语音来电", "Incoming voice call"), false);
        }
    }

    /// What the UI holds in memory, by kind (counts and sizes).
    pub fn memory(&self) -> mem::Memory {
        let decoded = |images: &HashMap<String, rune::Image>| (images.len(), images.values().map(|i| i.decoded_bytes()).sum());
        let held = |bytes: &HashMap<String, Arc<[u8]>>| (bytes.len(), bytes.values().map(|b| b.len()).sum());
        mem::Memory {
            pictures: decoded(&self.images),
            bytes: held(&self.blobs),
            faces: decoded(&self.avatars),
            stickers: held(&self.sticker_bytes),
            video_frames: self.thumbs.len(),
            gifs: self.gifs.len(),
            messages: self.msgs.len(),
        }
    }

    /// An attachment's bytes: those in memory, else the disk cache's (read and decrypted here).
    fn bytes_of(&self, key: &str) -> Option<Arc<[u8]>> {
        self.blobs.get(key).cloned().or_else(|| self.disk.as_ref()?.get(key).map(Arc::from))
    }

    /// Whether the attachment is downloaded (in memory or in the disk cache).
    fn has_bytes(&self, key: &str) -> bool {
        self.blobs.contains_key(key) || self.disk.as_ref().is_some_and(|d| d.has(key))
    }

    /// Keep bytes in memory, decoding them as a picture now when `decode`.
    fn store_bytes(&mut self, key: String, bytes: Arc<[u8]>, decode: bool) {
        self.blobs.insert(key.clone(), bytes);
        if decode {
            self.images.remove(&key);
            self.decode(&key);
        }
    }

    /// Cells built this frame show these pictures (the media grid's `grid:` and a key, the
    /// sticker picker's stickers): the next frames decode them.
    pub fn mount_images<'a>(&self, keys: impl IntoIterator<Item = &'a str>) {
        let mut wake = false;
        let mut mounted = self.mounted.borrow_mut();
        for k in keys {
            if !self.images.contains_key(k) && !self.undecodable.contains(k) && mounted.insert(k.to_string()) {
                wake = true;
            }
        }
        // Built after this frame's poll: wake for the next one, which decodes them.
        if wake && let Some(w) = &self.waker {
            w();
        }
    }

    /// Decode a dozen of the cells `mount_images` was told of; true when more wait.
    fn decode_mounted(&mut self) -> bool {
        let batch: Vec<String> = self.mounted.borrow().iter().take(12).cloned().collect();
        for k in &batch {
            self.mounted.borrow_mut().remove(k);
            if !self.images.contains_key(k) {
                self.decode(k);
            }
        }
        !self.mounted.borrow().is_empty()
    }

    /// The picker (or a pack's preview) closed: its decoded stickers go (their bytes stay, to
    /// decode again). A sticker the chat shows (one just sent from the picker has the
    /// picker's key) stays.
    fn release_picker(&mut self) {
        if self.stickers_decoded && !self.emoji_open && self.sticker_pack.is_none() {
            self.stickers_decoded = false;
            let (stickers, shown) = (&self.sticker_bytes, &self.visible);
            self.images.retain(|k, _| shown.contains(k) || !stickers.contains_key(k.strip_prefix("big:").unwrap_or(k)));
        }
    }

    /// The message list shows rows `range` (row `i` is message `i - 1`). What those rows and
    /// the rows kept built around them (about two screens either side) show is loaded and
    /// decoded; the rest of the chat's pictures, bytes and video frames are let go (the disk
    /// cache has them). So memory follows the screen, not the chat's length.
    pub fn rows_visible(&mut self, range: std::ops::Range<usize>) -> bool {
        let n = range.len().max(1);
        let (lo, hi) = (range.start.saturating_sub(2 * n + 2), range.end + 2 * n + 2);
        let near: Vec<Att> = self.msgs.iter().enumerate().filter(|(j, _)| (lo..hi).contains(&(j + 1))).flat_map(|(_, m)| m.pictures()).cloned().collect();
        let keys: HashSet<String> = near.iter().map(|a| a.key.clone()).collect();
        if keys == self.near {
            return false;
        }
        self.near = keys;
        self.screen_rows = range.clone();
        self.visible = near.iter().filter(|a| a.is_visual()).map(|a| a.key.clone()).collect();
        self.release_media();
        // Load what the rows show: pictures' bytes, voice notes not yet measured, and a
        // video's first frame (from its file, when it was downloaded before).
        if self.prefs.auto_download_images {
            for a in near.iter().filter(|a| a.is_auto()) {
                let file = a.local.clone().or_else(|| self.media_files.get(&a.key).cloned());
                match a.kind {
                    model::AttKind::Video => match file {
                        Some(path) if !self.thumbs.contains_key(&a.key) => self.start_thumb(&a.key, &path),
                        Some(_) => {}
                        None => self.fetch(a),
                    },
                    model::AttKind::Voice if self.voice.contains_key(&a.key) => {}
                    _ => self.fetch(a),
                }
            }
        }
        let wanted: Vec<String> = self.visible.iter().filter(|k| !self.images.contains_key(*k)).cloned().collect();
        for k in wanted {
            self.decode(&k);
        }
        self.sync_gifs();
        // SR_MEM=1: what memory holds after each move, on stderr (`scripts/mem-check.sh`).
        if std::env::var_os("SR_MEM").is_some() {
            eprintln!("{}", self.memory().line());
        }
        true
    }

    /// Let go of what the open chat's rows no longer show: decoded pictures, and (when the
    /// disk cache can give them back) bytes and video frames. What isn't the chat's stays:
    /// staged files, the picker's pictures, faces.
    fn release_media(&mut self) {
        let chat: HashSet<&str> = self.msgs.iter().flat_map(Msg::pictures).map(|a| a.key.as_str()).collect();
        let viewing = self.viewer.as_ref().map(|v| v.key.as_str()).or(self.video.as_ref().map(|v| v.key.as_str()));
        let (visible, near, grid) = (&self.visible, &self.near, self.details_open);
        self.images.retain(|k, _| match k.strip_prefix("grid:") {
            Some(_) => grid,
            None => !chat.contains(k.as_str()) || visible.contains(k) || viewing == Some(k.as_str()),
        });
        if self.disk.is_some() {
            let keep = |k: &String| !chat.contains(k.as_str()) || near.contains(k) || k.starts_with("local:") || viewing == Some(k.as_str());
            self.blobs.retain(|k, _| keep(k));
            self.thumbs.retain(|k, _| keep(k));
        }
    }

    /// Decode a picture for where it shows, no larger than it draws there: a message's picture
    /// (stickers and GIF or WebP images whole, so they move), a media grid cell (`grid:`), a
    /// picker sticker, or the sticker held large (`big:`, whole). False when its bytes aren't
    /// downloaded.
    fn decode(&mut self, key: &str) -> bool {
        let Some(cache) = &self.image_cache else { return false };
        let img = if let Some(base) = key.strip_prefix("grid:") {
            self.bytes_of(base).map(|b| cache.load_scaled(b, GRID_PT, 2.0))
        } else if let Some(base) = key.strip_prefix("big:") {
            self.sticker_bytes.get(base).map(|b| cache.load(b.clone()))
        } else if let Some(b) = self.sticker_bytes.get(key) {
            self.stickers_decoded = true;
            Some(cache.load_scaled(b.clone(), STICKER_PT, 2.0))
        } else {
            let whole = self.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == key).is_some_and(|a| a.kind == model::AttKind::Sticker || matches!(a.mime.as_str(), "image/gif" | "image/webp"));
            self.blobs.get(key).map(|b| if whole { cache.load(b.clone()) } else { cache.load_scaled(b.clone(), PHOTO_PT, 2.0) })
        };
        match img {
            Some(img) => {
                if key.starts_with("big:") {
                    self.stickers_decoded = true;
                }
                self.images.insert(key.to_string(), img);
                self.awaiting_size.insert(key.to_string());
                true
            }
            None => {
                self.undecodable.insert(key.to_string());
                false
            }
        }
    }

    /// Click on an attachment: open it with the default app (downloading first if needed).
    pub fn open_att(&mut self, a: &Att) {
        if let Some(path) = a.local.as_ref().or_else(|| self.media_files.get(&a.key)) {
            let _ = std::process::Command::new("open").arg(path).spawn();
            return;
        }
        match self.bytes_of(&a.key) {
            Some(bytes) => open_bytes(&a.key, a.name.as_deref(), &a.mime, &bytes),
            None => {
                self.open_after.insert(a.key.clone());
                self.failed.remove(&a.key);
                self.fetch(a);
            }
        }
    }

    /// Play a video in the overlay, with sound (downloading it first if needed).
    pub fn play_video(&mut self, a: &Att) {
        let Some(path) = a.local.clone().or_else(|| self.media_files.get(&a.key).cloned()) else {
            self.play_video_after = Some(a.key.clone());
            self.failed.remove(&a.key);
            self.fetch(a);
            return;
        };
        if let Some(cur) = self.playing.take()
            && let Some(p) = self.players.get(&cur)
        {
            p.pause();
        }
        let player = rune::Player::file(path);
        if let Some(w) = &self.waker {
            player.set_waker(w.clone());
        }
        // A GIF goes on looping, silently, large as in its bubble.
        let gif = a.is_gif();
        player.set_looping(gif);
        player.set_volume(self.effective_volume());
        player.set_muted(gif || self.is_media_muted());
        player.play();
        self.video = Some(VideoView { key: a.key.clone(), player, gif });
    }

    pub fn close_video(&mut self) {
        if let Some(v) = self.video.take() {
            v.player.pause();
        }
        self.finish_view_once();
    }

    pub fn close_viewer(&mut self) {
        self.viewer = None;
        self.finish_view_once();
    }

    /// Open a view-once photo or video (downloading it first if needed).
    pub fn open_view_once(&mut self, id: &str) {
        let Some(a) = self.msgs.iter().find(|m| m.id == id).and_then(|m| m.atts.first()).cloned() else { return };
        match a.kind {
            model::AttKind::Video => {
                self.viewing_once = Some(id.to_string());
                self.play_video(&a);
            }
            _ if self.has_bytes(&a.key) || self.images.get(&a.key).is_some_and(|i| i.is_ready()) => {
                self.viewing_once = Some(id.to_string());
                self.view_image(&a.key);
            }
            _ => {
                self.open_once_after = Some(id.to_string());
                self.load_att(&a);
            }
        }
    }

    /// The viewer closed on a view-once message: it's used up, here and on our other devices.
    fn finish_view_once(&mut self) {
        let Some(id) = self.viewing_once.take() else { return };
        let Some(m) = self.msgs.iter().find(|m| m.id == id) else { return };
        let (sender, ts) = (m.sender_aci.clone(), m.ts);
        self.mark_viewed_once(&id);
        self.cmd(Cmd::ViewOnceOpened { sender, ts });
    }

    /// Send a data message (a vote, a poll's end, a pin) to the open chat.
    fn send_data(&mut self, message: presage::proto::DataMessage, what: &str) {
        let Some(thread) = self.selected.clone() else { return };
        self.cmd(Cmd::SendData { thread, message: Box::new(message), what: what.to_string() });
    }

    /// Vote in a poll: tap an option to choose it (or take it back); a single-choice poll
    /// moves the vote. Signal counts each new vote above the last.
    pub fn vote(&mut self, id: &str, option: u32) {
        let me = self.account.aci.clone();
        let Some(m) = self.msgs.iter().find(|m| m.id == id) else { return };
        let model::Extra::Poll(p) = &m.extra else { return };
        if p.ended {
            return;
        }
        let (current, count) = p.mine(&me).map(|v| (v.2.clone(), v.3)).unwrap_or_default();
        let options: Vec<u32> = if current.contains(&option) {
            current.iter().copied().filter(|o| *o != option).collect()
        } else if p.multiple {
            let mut o = current.clone();
            o.push(option);
            o.sort_unstable();
            o
        } else {
            vec![option]
        };
        let (target_ts, target_aci) = (m.ts, m.sender_aci.clone());
        let Ok(target_uuid) = target_aci.parse::<presage::libsignal_service::prelude::Uuid>() else { return };
        let count = count + 1;
        model::apply_aimed(&mut self.msgs, &model::Aimed::Vote { target_ts, target_aci, voter_aci: me, voter: tr!("你", "You").into(), options: options.clone(), count });
        let vote = presage::proto::data_message::PollVote { target_author_aci_binary: Some(target_uuid.as_bytes().to_vec()), target_sent_timestamp: Some(target_ts), option_indexes: options, vote_count: Some(count) };
        self.send_data(presage::proto::DataMessage { poll_vote: Some(vote), ..Default::default() }, tr!("投票", "Vote"));
    }

    /// End our poll.
    pub fn end_poll(&mut self, id: &str) {
        let Some(m) = self.msgs.iter_mut().find(|m| m.id == id && m.mine) else { return };
        let model::Extra::Poll(p) = &mut m.extra else { return };
        p.ended = true;
        let ts = m.ts;
        let end = presage::proto::data_message::PollTerminate { target_sent_timestamp: Some(ts) };
        self.send_data(presage::proto::DataMessage { poll_terminate: Some(end), ..Default::default() }, tr!("结束投票", "End poll"));
    }

    /// Pin a message in the chat (or take it down), for everyone in it.
    pub fn set_pinned(&mut self, id: &str, pin: bool) {
        use presage::proto::data_message::{PinMessage, UnpinMessage, pin_message::PinDuration};
        let Some(m) = self.msgs.iter().find(|m| m.id == id) else { return };
        let (target_ts, target_aci) = (m.ts, m.sender_aci.clone());
        let Ok(uuid) = target_aci.parse::<presage::libsignal_service::prelude::Uuid>() else { return };
        let author = Some(uuid.as_bytes().to_vec());
        let message = if pin {
            presage::proto::DataMessage { pin_message: Some(PinMessage { target_author_aci_binary: author, target_sent_timestamp: Some(target_ts), pin_duration: Some(PinDuration::PinDurationForever(true)) }), ..Default::default() }
        } else {
            presage::proto::DataMessage { unpin_message: Some(UnpinMessage { target_author_aci_binary: author, target_sent_timestamp: Some(target_ts) }), ..Default::default() }
        };
        // The line and the bar change at once.
        let now = model::now_millis();
        self.msgs.push(Msg {
            id: format!("{now}-{}", self.account.aci),
            ts: now,
            sender: tr!("我", "Me").into(),
            sender_aci: self.account.aci.clone(),
            mine: true,
            body: if pin { tr!("你置顶了一条消息", "You pinned a message").into() } else { tr!("你取消置顶了一条消息", "You unpinned a message").into() },
            atts: Vec::new(),
            quote: None,
            preview: None,
            reactions: Vec::new(),
            status: Status::Sent,
            expire_secs: 0,
            notice: true,
            ranges: Vec::new(),
            edited: false,
            deleted: false,
            extra: model::Extra::Pin { target_ts, target_aci, pinned: pin, until: None },
        });
        self.pin_index = 0;
        self.send_data(message, if pin { tr!("置顶", "Pin") } else { tr!("取消置顶", "Unpin") });
    }

    /// Pinned messages now, newest pin first: (row id of the pinned message).
    pub fn pinned_msgs(&self) -> Vec<String> {
        let now = model::now_millis();
        let mut pins: Vec<(String, Option<u64>)> = Vec::new();
        for m in &self.msgs {
            if let model::Extra::Pin { target_ts, target_aci, pinned, until } = &m.extra {
                let id = format!("{target_ts}-{target_aci}");
                pins.retain(|(p, _)| *p != id);
                if *pinned {
                    pins.insert(0, (id, *until));
                }
            }
        }
        pins.into_iter().filter(|(id, until)| until.is_none_or(|u| u > now) && self.msgs.iter().any(|m| m.id == *id && !m.deleted)).map(|(id, _)| id).collect()
    }

    pub fn toggle_video(&mut self) {
        if let Some(v) = &self.video {
            if v.player.is_playing() {
                v.player.pause();
            } else {
                v.player.play();
            }
        }
    }

    /// GIFs loop silently in their bubbles while sr has focus, as Signal's do: the ones the
    /// rows near the screen show, from their files (a dozen at most). In the background they
    /// pause; scrolled away, they go.
    pub fn sync_gifs(&mut self) {
        let mid = (self.screen_rows.start + self.screen_rows.end) / 2;
        let mut wanted: Vec<(usize, String, std::path::PathBuf)> = self.msgs.iter().enumerate()
            .flat_map(|(j, m)| m.pictures().map(move |a| (j + 1, a)))
            .filter(|(_, a)| a.is_gif() && self.near.contains(&a.key))
            .filter_map(|(row, a)| a.local.clone().or_else(|| self.media_files.get(&a.key).cloned()).map(|p| (row, a.key.clone(), p)))
            .collect();
        wanted.sort_by_key(|(row, ..)| row.abs_diff(mid));
        wanted.truncate(MAX_GIFS);
        self.gifs.retain(|k, _| wanted.iter().any(|(_, key, _)| key == k));
        if self.focused {
            for (_, key, path) in wanted {
                self.gifs.entry(key).or_insert_with(|| {
                    let p = rune::Player::file(path);
                    p.set_looping(true);
                    p.set_muted(true);
                    p
                });
            }
        }
        for p in self.gifs.values() {
            if self.focused && !p.is_playing() {
                p.play();
            } else if !self.focused && p.is_playing() {
                p.pause();
            }
        }
    }

    /// A downloaded video: to a temp file (not kept in memory), its first frame, a GIF's loop,
    /// and whatever was waiting on it.
    fn video_landed(&mut self, a: &Att, bytes: &[u8]) {
        let ext = if a.mime.contains("quicktime") { "mov" } else { "mp4" };
        let Some(path) = voice::media_file(&a.key, bytes, ext) else { return };
        self.media_files.insert(a.key.clone(), path.clone());
        self.start_thumb(&a.key, &path);
        if a.is_gif() {
            self.sync_gifs();
        }
        if self.play_video_after.as_deref() == Some(a.key.as_str()) {
            self.play_video_after = None;
            self.play_video(a);
        }
        if self.open_after.remove(&a.key) {
            let _ = std::process::Command::new("open").arg(&path).spawn();
        }
    }

    fn start_thumb(&mut self, key: &str, path: &std::path::Path) {
        if self.thumbs.contains_key(key) {
            return;
        }
        let mut req = rune::Thumbnails::request(path.to_path_buf()).at(0.0).max_size(720);
        if let Some(w) = &self.waker {
            req = req.waker(w.clone());
        }
        self.thumbs.insert(key.to_string(), req.start());
        self.thumbs_pending.insert(key.to_string());
    }

    /// Play or pause a voice note (downloading it first if needed); one plays at a time.
    pub fn toggle_voice(&mut self, a: &Att) {
        if let Some(cur) = self.playing.take() {
            if let Some(p) = self.players.get(&cur) {
                p.pause();
            }
            if cur == a.key {
                return;
            }
        }
        match self.bytes_of(&a.key) {
            Some(bytes) => self.start_voice(a, &bytes),
            None => {
                self.play_after = Some(a.key.clone());
                self.failed.remove(&a.key);
                self.fetch(a);
            }
        }
    }

    fn start_voice(&mut self, a: &Att, bytes: &[u8]) {
        if !self.players.contains_key(&a.key) {
            let Some(path) = voice::temp_file(&a.key, bytes, &a.mime) else { return };
            let p = rune::Player::audio(path.to_string_lossy().into_owned());
            if let Some(w) = &self.waker {
                p.set_waker(w.clone());
            }
            self.players.insert(a.key.clone(), p);
        }
        if let Some(p) = self.players.get(&a.key) {
            p.set_rate(self.voice_rate);
            p.set_volume(self.effective_volume());
            p.set_muted(self.is_media_muted());
            p.play();
            self.playing = Some(a.key.clone());
        }
    }

    /// Current effective playback volume for videos and voice notes (0.0 when muted).
    pub fn effective_volume(&self) -> f32 {
        if self.media_muted { 0.0 } else { self.prefs.media_volume.clamp(0.0, 1.0) }
    }

    /// Whether media playback is effectively silent.
    pub fn is_media_muted(&self) -> bool {
        self.media_muted || self.prefs.media_volume <= 0.0
    }

    /// Set playback volume for active and future video/voice playback (`save` persists to prefs).
    pub fn set_media_volume(&mut self, volume: f32, save: bool) {
        if !volume.is_finite() {
            return;
        }
        let v = volume.clamp(0.0, 1.0);
        if v <= 0.005 {
            if self.prefs.media_volume > 0.01 {
                self.volume_restore = self.prefs.media_volume;
            }
            self.media_muted = true;
            self.prefs.media_volume = 0.0;
        } else {
            self.media_muted = false;
            self.prefs.media_volume = v;
            self.volume_restore = v;
        }
        self.apply_media_volume();
        if save {
            self.prefs.save();
        }
    }

    /// Mute or unmute video/voice playback, restoring the last non-zero volume on unmute.
    pub fn toggle_media_mute(&mut self) {
        if self.is_media_muted() {
            let v = if self.volume_restore > 0.01 { self.volume_restore } else { 1.0 };
            self.set_media_volume(v, true);
        } else {
            if self.prefs.media_volume > 0.01 {
                self.volume_restore = self.prefs.media_volume;
            }
            self.media_muted = true;
            self.apply_media_volume();
        }
    }

    /// Nudge playback volume by `delta` (e.g. ±0.1 with ↑ / ↓ keys).
    pub fn step_media_volume(&mut self, delta: f32) {
        self.set_media_volume((self.effective_volume() + delta).clamp(0.0, 1.0), true);
    }

    fn apply_media_volume(&self) {
        let muted = self.is_media_muted();
        let vol = self.effective_volume();
        if let Some(v) = &self.video
            && !v.gif
        {
            v.player.set_volume(vol);
            v.player.set_muted(muted);
        }
        if let Some(p) = self.playing.as_ref().and_then(|k| self.players.get(k)) {
            p.set_volume(vol);
            p.set_muted(muted);
        }
    }

    /// 1× → 1.5× → 2× → 1×, for the note playing now and the ones after.
    pub fn cycle_voice_rate(&mut self) {
        self.voice_rate = if self.voice_rate < 1.25 { 1.5 } else if self.voice_rate < 1.75 { 2.0 } else { 1.0 };
        if let Some(p) = self.playing.as_ref().and_then(|k| self.players.get(k)) {
            p.set_rate(self.voice_rate);
        }
    }

    /// A voice note ended: the next message, if it's a voice note too, plays on (as in Signal).
    fn play_next_voice(&mut self, ended: &str) {
        let Some(i) = self.msgs.iter().position(|m| m.atts.iter().any(|a| a.key == ended)) else { return };
        let next = self.msgs.get(i + 1).and_then(|m| m.atts.iter().find(|a| a.kind == model::AttKind::Voice)).cloned();
        if let Some(a) = next {
            if let Some(p) = self.players.get(&a.key) {
                p.seek(0.0);
            }
            self.toggle_voice(&a);
        }
    }

    /// Decode a downloaded voice note for its waveform, off the UI thread.
    fn analyze_voice(&self, a: &Att, bytes: Arc<[u8]>) {
        if self.voice.contains_key(&a.key) {
            return;
        }
        let (tx, key, mime, waker) = (self.voice_tx.clone(), a.key.clone(), a.mime.clone(), self.waker.clone());
        std::thread::spawn(move || {
            let _ = tx.send((key, voice::analyze(&bytes, &mime)));
            if let Some(w) = waker {
                w();
            }
        });
    }

    pub fn insert_emoji(&mut self, e: &str) {
        self.composer.insert(e);
        self.composer.focused = true;
        let recent = &mut self.prefs.recent_emoji;
        recent.retain(|x| x != e);
        recent.insert(0, e.to_string());
        recent.truncate(24);
        self.prefs.save();
    }

    /// An emoji picked: my reaction when the picker opened to react, else into the composer.
    pub fn pick_emoji(&mut self, e: &str) {
        match self.react_to.take() {
            Some((id, _, _)) => {
                self.emoji_open = false;
                self.react(&id, e);
            }
            None => self.insert_emoji(e),
        }
    }

    pub fn close_picker(&mut self) {
        self.emoji_open = false;
        self.react_to = None;
    }

    /// Right-click on a message: its menu at the pointer.
    pub fn open_msg_menu(&mut self, id: &str, x: f32, y: f32) {
        self.close_picker();
        self.msg_menu = Some(MsgMenu { id: id.to_string(), x, y });
    }

    /// The menu's "more": the emoji picker, there, reacting to the message.
    pub fn react_more(&mut self, id: &str, x: f32, y: f32) {
        self.msg_menu = None;
        self.react_to = Some((id.to_string(), x, y));
        self.picker_tab = PickerTab::Emoji;
        self.emoji_query.clear();
        self.emoji_open = true;
    }

    /// The menu's six quick reactions: recent ones first, then Signal's defaults, with mine
    /// among them; each with whether it is mine.
    pub fn quick_reactions(&self, id: &str) -> Vec<(String, bool)> {
        const SIGNAL: [&str; 6] = ["❤️", "👍", "👎", "😂", "😮", "😢"];
        let me = &self.account.aci;
        let mine = self.msgs.iter().find(|m| m.id == id).and_then(|m| m.reactions.iter().find(|r| &r.reactor_aci == me)).map(|r| r.emoji.clone());
        let mut list: Vec<String> = Vec::new();
        for e in self.prefs.recent_reactions.iter().map(String::as_str).chain(SIGNAL) {
            if list.len() < SIGNAL.len() && !list.iter().any(|x| x == e) {
                list.push(e.to_string());
            }
        }
        if let Some(m) = &mine
            && !list.contains(m)
            && let Some(last) = list.last_mut()
        {
            *last = m.clone();
        }
        list.into_iter().map(|e| {
            let on = mine.as_ref() == Some(&e);
            (e, on)
        }).collect()
    }

    pub fn toggle_picker(&mut self) {
        self.react_to = None;
        self.emoji_open = !self.emoji_open;
        if self.emoji_open {
            self.emoji_query.clear();
            match self.picker_tab {
                PickerTab::Sticker => self.load_stickers(),
                PickerTab::Gif if self.gif_results.is_empty() => self.load_gifs(0),
                _ => {}
            }
        } else {
            self.close_gif_previews();
        }
    }

    pub fn picker_tab(&mut self, tab: PickerTab) {
        self.picker_tab = tab;
        self.emoji_query.clear();
        match tab {
            PickerTab::Sticker => self.load_stickers(),
            PickerTab::Gif => {
                self.gif_cat = 0;
                self.load_gifs(0);
            }
            PickerTab::Emoji => {}
        }
    }

    // ---------- GIFs ----------

    /// What the GIF tab asks Giphy: the typed search, else the category's (trending: none).
    fn gif_query(&self) -> Option<String> {
        let typed = self.emoji_query.text.trim();
        if !typed.is_empty() {
            return Some(typed.to_string());
        }
        let cat = gif::CATEGORIES[self.gif_cat.min(gif::CATEGORIES.len() - 1)].2;
        (!cat.is_empty()).then(|| cat.to_string())
    }

    pub fn load_gifs(&mut self, offset: u32) {
        self.gifs_seq += 1;
        self.gifs_loading = true;
        self.gifs_error = None;
        if offset == 0 {
            self.gif_results.clear();
            self.close_gif_previews();
        }
        let query = self.gif_query();
        self.cmd(Cmd::Gifs { seq: self.gifs_seq, query, offset });
    }

    pub fn more_gifs(&mut self) {
        if !self.gifs_loading && self.gifs_more {
            self.load_gifs(self.gif_results.len() as u32);
        }
    }

    pub fn set_gif_cat(&mut self, i: usize) {
        self.gif_cat = i;
        self.emoji_query.clear();
        self.load_gifs(0);
    }

    /// The picker's search changed: on the GIF tab, ask Giphy once typing pauses.
    pub fn picker_query_changed(&mut self) {
        if self.picker_tab == PickerTab::Gif {
            self.gifs_due = Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
            self.gifs_loading = true;
        }
    }

    /// The pointer over a GIF: its preview plays (fetched the first time); off it, it pauses.
    pub fn gif_hovered(&mut self, id: &str, inside: bool) {
        if inside {
            self.gif_hover = Some(id.to_string());
            match self.gif_previews.get(id) {
                Some(p) => p.play(),
                None => {
                    let key = format!("prev:{id}");
                    if let Some(g) = self.gif_results.iter().find(|g| g.id == id)
                        && self.gif_asked.insert(key.clone())
                    {
                        let url = g.preview.clone();
                        self.cmd(Cmd::GifFetch { key, url });
                    }
                }
            }
        } else if self.gif_hover.as_deref() == Some(id) {
            self.gif_hover = None;
            if let Some(p) = self.gif_previews.get(id) {
                p.pause();
            }
        }
    }

    fn close_gif_previews(&mut self) {
        self.gif_previews.clear();
        self.gif_hover = None;
        self.gif_asked.retain(|k| !k.starts_with("prev:"));
    }

    /// Send a GIF: fetch the full one, then it goes like a file, flagged as a GIF.
    pub fn send_gif(&mut self, g: &model::Gif) {
        self.emoji_open = false;
        self.close_gif_previews();
        self.gif_sending.insert(g.id.clone(), g.clone());
        self.cmd(Cmd::GifFetch { key: format!("send:{}", g.id), url: g.mp4.clone() });
    }

    fn gif_landed(&mut self, key: &str, bytes: Vec<u8>) {
        if let Some(id) = key.strip_prefix("still:") {
            self.store_bytes(format!("gifstill:{id}"), bytes.into(), true);
        } else if let Some(id) = key.strip_prefix("prev:") {
            if let Some(path) = voice::media_file(&format!("gifprev{id}"), &bytes, "mp4") {
                let p = rune::Player::file(path);
                p.set_looping(true);
                p.set_muted(true);
                if self.gif_hover.as_deref() == Some(id) {
                    p.play();
                }
                if let Some(w) = &self.waker {
                    p.set_waker(w.clone());
                }
                self.gif_previews.insert(id.to_string(), p);
            }
        } else if let Some(id) = key.strip_prefix("send:")
            && let Some(g) = self.gif_sending.remove(id)
            && let Some(path) = voice::media_file(&format!("gif{id}"), &bytes, "mp4")
        {
            self.send_paths(vec![path], model::SendKind::Gif(g.size.0, g.size.1));
        }
    }

    // ---------- photo viewer ----------

    pub fn view_image(&mut self, key: &str) {
        // The whole picture, from memory or the disk cache; else it downloads and lands in `Fetched`.
        let bytes = self.bytes_of(key);
        let att = self.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == key).cloned();
        // Its size from the file's header, else from the message.
        let size = bytes
            .as_deref()
            .and_then(model::picture_size)
            .or_else(|| att.as_ref().and_then(|a| a.local.as_ref()).and_then(|p| std::fs::read(p).ok()).and_then(|b| model::picture_size(&b)))
            .or_else(|| att.as_ref().and_then(|a| a.dims));
        let full = bytes.zip(self.image_cache.as_ref()).map(|(b, cache)| cache.load(b));
        if full.is_none()
            && let Some(a) = att
        {
            self.failed.remove(key);
            self.fetch(&a);
        }
        self.viewer = Some(Viewer { key: key.to_string(), quarter: 0, turned: None, full, turned_full: false, size });
        self.zoom.reset();
        self.emoji_open = false;
    }

    /// Photos of this conversation in order (downloaded ones), for ← and →.
    fn viewable(&self) -> Vec<String> {
        self.msgs
            .iter()
            .filter(|m| !matches!(m.extra, model::Extra::ViewOnce { .. }))
            .flat_map(|m| m.atts.iter())
            .filter(|a| a.kind == model::AttKind::Image && (self.has_bytes(&a.key) || self.images.get(&a.key).is_some_and(|i| i.is_ready())))
            .map(|a| a.key.clone())
            .collect()
    }

    pub fn step_view(&mut self, by: i32) {
        let Some(v) = &self.viewer else { return };
        let list = self.viewable();
        let Some(i) = list.iter().position(|k| *k == v.key) else { return };
        let j = i as i32 + by;
        if j >= 0 && (j as usize) < list.len() {
            let key = list[j as usize].clone();
            self.view_image(&key);
        }
    }

    /// Turn the photo a quarter turn (`by` = 1 clockwise, -1 counter-clockwise).
    pub fn turn_view(&mut self, by: i8) {
        let Some(v) = &mut self.viewer else { return };
        let full = v.full.as_ref().filter(|i| i.is_ready());
        let Some(img) = full.or_else(|| self.images.get(&v.key).filter(|i| i.is_ready())) else { return };
        v.quarter = ((v.quarter as i8 + by).rem_euclid(4)) as u8;
        v.turned = if v.quarter == 0 { None } else { turned(img.pixels(), v.quarter) };
        v.turned_full = full.is_some();
        self.zoom.reset();
    }

    // ---------- per-chat state: mute, nickname, colour ----------

    /// Muted until (ms), local choice over the phone's.
    pub fn muted_until(&self, key: &str) -> u64 {
        match self.prefs.chats.get(key).and_then(|c| c.muted_until) {
            Some(t) => t,
            None => self.chat_sync.get(key).map_or(0, |c| c.muted_until),
        }
    }

    pub fn is_muted(&self, key: &str) -> bool {
        self.muted_until(key) > model::now_millis()
    }

    pub fn set_muted_until(&mut self, key: &str, until: u64) {
        self.prefs.chats.entry(key.to_string()).or_default().muted_until = Some(until);
        self.prefs.save();
        self.sync_badge();
    }

    /// The name to show: our nickname, the phone's nickname, or the profile name.
    pub fn title_of(&self, key: &str, fallback: &str) -> String {
        self.prefs
            .chats
            .get(key)
            .and_then(|c| c.nickname.clone())
            .or_else(|| self.chat_sync.get(key).and_then(|c| c.nickname.clone()))
            .unwrap_or_else(|| fallback.to_string())
    }

    /// The nickname for a chat: ours, else the one the phone synced.
    pub fn nickname_of(&self, key: &str) -> Option<String> {
        self.prefs.chats.get(key).and_then(|c| c.nickname.clone()).or_else(|| self.chat_sync.get(key).and_then(|c| c.nickname.clone()))
    }

    /// A profile name change line in Signal Desktop's words: by the name we call them now when
    /// the phone's contacts have them, by the old name when they don't.
    pub fn name_change_text(&self, m: &Msg) -> String {
        let model::Extra::NameChange { old, new } = &m.extra else { return m.body.clone() };
        let key = format!("c:{}", m.sender_aci);
        let fallback = self.threads.iter().find(|t| t.key == key).map_or_else(|| m.sender.clone(), |t| t.title.clone());
        let in_contacts = self.chat_sync.get(&key).is_some_and(|c| c.in_contacts);
        model::name_change_text(&self.title_of(&key, &fallback), in_contacts, old, new)
    }

    /// From a name change line (Signal's "更新"): their chat's page, with the nickname being
    /// edited, to keep it or change it to go with the new name.
    pub fn edit_nickname_of(&mut self, aci: &str, name: &str) {
        let key = format!("c:{aci}");
        if self.selected.as_deref() != Some(key.as_str()) {
            self.details_open = false;
            self.open_contact(&key, name);
        }
        self.open_details();
        let mut e = rune::TextEdit::new(self.nickname_of(&key).unwrap_or_default());
        e.focused = true;
        self.nickname_edit = Some(e);
    }

    pub fn set_nickname(&mut self, key: &str, name: Option<String>) {
        self.prefs.chats.entry(key.to_string()).or_default().nickname = name.filter(|n| !n.trim().is_empty()).map(|n| n.trim().to_string());
        self.prefs.save();
        self.nickname_edit = None;
    }

    pub fn set_chat_color(&mut self, key: &str, color: Option<usize>) {
        self.prefs.chats.entry(key.to_string()).or_default().color = color;
        self.prefs.save();
    }

    /// Hidden from the list: archived on the phone, until something new arrives.
    /// Archived chats leave the list until a new message brings them back (as in Signal).
    pub fn is_archived(&self, t: &ThreadRow) -> bool {
        t.unread == 0
            && self.prefs.chats.get(&t.key).and_then(|c| c.archived).unwrap_or_else(|| self.chat_sync.get(&t.key).is_some_and(|c| c.archived))
    }

    /// Change the open group.
    pub fn group_change(&mut self, change: groups::Change) {
        let Some(thread) = self.selected.clone().filter(|k| k.starts_with("g:")) else { return };
        self.cmd(Cmd::GroupChange { thread, change });
    }

    pub fn open_group_edit(&mut self) {
        let Some(key) = self.selected.clone() else { return };
        let title = self.threads.iter().find(|t| t.key == key).map(|t| t.title.clone()).unwrap_or_default();
        let desc = self.details.as_ref().filter(|d| d.key == key).map(|d| d.description.clone()).unwrap_or_default();
        let mut t = TextEdit::new(title);
        t.focused = true;
        self.group_edit = Some((key, t, TextEdit::new(desc)));
    }

    pub fn save_group_edit(&mut self) {
        let Some((key, t, d)) = self.group_edit.take() else { return };
        let old_title = self.threads.iter().find(|x| x.key == key).map(|x| x.title.clone()).unwrap_or_default();
        let old_desc = self.details.as_ref().filter(|x| x.key == key).map(|x| x.description.clone()).unwrap_or_default();
        let (title, desc) = (t.text.trim().to_string(), d.text.trim().to_string());
        if title.is_empty() {
            self.notice = Some(tr!("群名不能为空", "The group needs a name").into());
            return;
        }
        if title != old_title {
            self.cmd(Cmd::GroupChange { thread: key.clone(), change: groups::Change::Title(title) });
        }
        if desc != old_desc {
            self.cmd(Cmd::GroupChange { thread: key, change: groups::Change::Description(desc) });
        }
    }

    /// A new group photo from a file.
    pub fn pick_group_avatar(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions { title: tr!("选择群头像", "Choose a group photo").into(), ..Default::default() }.filter(tr!("图片", "Images"), &["jpg", "jpeg", "png", "heic", "webp", "gif"]);
        tx.open_file(options, |s: &mut State, result, _| {
            if let Ok(Some(path)) = result {
                match groups::avatar_jpeg(&path) {
                    Some(jpeg) => s.group_change(groups::Change::Avatar(jpeg)),
                    None => s.notice = Some(tr!("这张图片读不了", "Can't read that image").into()),
                }
            }
        });
    }

    /// Choose people: for a new group (`None`) or to add to one.
    pub fn open_people_pick(&mut self, add_to: Option<String>) {
        let mut title = TextEdit::new("");
        let mut query = TextEdit::new("");
        if add_to.is_none() {
            title.focused = true;
        } else {
            query.focused = true;
        }
        self.people_pick = Some(PeoplePick { add_to, title, query, chosen: Vec::new() });
    }

    pub fn toggle_pick(&mut self, key: &str) {
        if let Some(p) = &mut self.people_pick {
            if let Some(i) = p.chosen.iter().position(|k| k == key) {
                p.chosen.remove(i);
            } else {
                p.chosen.push(key.to_string());
            }
        }
    }

    pub fn finish_pick(&mut self) {
        let Some(p) = self.people_pick.take() else { return };
        let acis: Vec<String> = p.chosen.iter().filter_map(|k| k.strip_prefix("c:")).map(str::to_string).collect();
        match p.add_to {
            Some(thread) if !acis.is_empty() => self.cmd(Cmd::GroupChange { thread, change: groups::Change::Add(acis) }),
            None => {
                let title = p.title.text.trim().to_string();
                if title.is_empty() {
                    self.notice = Some(tr!("请给群组起个名字", "Give the group a name").into());
                    self.people_pick = Some(PeoplePick { title: p.title, query: p.query, chosen: p.chosen, add_to: None });
                    return;
                }
                self.notice = Some(tr!("正在创建群组…", "Creating the group…").into());
                self.cmd(Cmd::CreateGroup { title, members: acis });
            }
            _ => {}
        }
    }

    /// Open the New chat panel (the compose button, ⌘N).
    pub fn open_new_chat(&mut self) {
        self.settings_open = false;
        let mut query = TextEdit::new("");
        query.focused = true;
        self.new_chat = Some(NewChat { page: NewChatPage::Home, query, field: TextEdit::new(""), finding: false, error: None });
    }

    /// Its username or phone page, the field holding `prefill`.
    pub fn new_chat_page(&mut self, page: NewChatPage, prefill: &str) {
        if let Some(n) = &mut self.new_chat {
            n.page = page;
            n.error = None;
            n.finding = false;
            n.field = TextEdit::new(prefill);
            n.field.set_caret(prefill.len());
            n.field.focused = true;
            n.query.focused = false;
        }
    }

    /// Back: from a page to the panel, from the panel to the chat list.
    pub fn new_chat_back(&mut self) {
        match &mut self.new_chat {
            Some(n) if n.page != NewChatPage::Home => {
                n.page = NewChatPage::Home;
                n.error = None;
                n.finding = false;
                n.field.focused = false;
                n.query.focused = true;
            }
            _ => self.new_chat = None,
        }
    }

    /// Look up what the page's field holds (or `by`, from a search-box suggestion).
    pub fn new_chat_find(&mut self, by: Option<model::FindBy>) {
        if self.new_chat.is_none() {
            return;
        }
        if let Some(by) = &by {
            let (page, text) = match by {
                model::FindBy::Username(t) => (NewChatPage::Username, t.clone()),
                model::FindBy::Phone(t) => (NewChatPage::Phone, t.clone()),
            };
            self.new_chat_page(page, &text);
        }
        let Some(n) = &mut self.new_chat else { return };
        let text = n.field.text.trim().to_string();
        if n.finding || text.is_empty() {
            return;
        }
        let by = match n.page {
            NewChatPage::Username => model::FindBy::Username(text),
            NewChatPage::Phone => model::FindBy::Phone(text),
            NewChatPage::Home => return,
        };
        n.finding = true;
        n.error = None;
        self.cmd(Cmd::Find(by));
    }

    /// A contact, group or Note to Self from the panel: open it and leave the panel.
    pub fn new_chat_open(&mut self, key: &str, title: &str) {
        self.new_chat = None;
        self.open_contact(key, title);
    }

    /// A paste into the composer, as Signal does it: files or a picture wait to be sent; text
    /// copied from the composer pastes back with its formatting; text from anywhere else
    /// pastes as words only (its colours, sizes and lists stay behind). `true` when taken.
    pub fn paste_into_composer(&mut self, content: &rune::ClipboardContent) -> bool {
        // An edit changes words only (Signal hides attaching while editing).
        if self.editing.is_some() && (!content.files().is_empty() || content.image().is_some()) {
            return true;
        }
        if !content.files().is_empty() {
            self.stage(content.files());
            return true;
        }
        if let Some(img) = content.image() {
            self.stage_png(img.png());
            return true;
        }
        if content.html().is_none() || content.has_own_pills() || self.composer_copy.as_deref() == Some(content.text()) {
            return false;
        }
        if !content.text().is_empty() {
            self.composer.paste(content.text());
        }
        true
    }

    /// A paste with no text field focused: files or a picture go to the open chat's composer.
    pub fn paste_outside(&mut self, content: &rune::ClipboardContent) {
        let Some(key) = self.selected.clone() else { return };
        let open = self.threads.iter().any(|t| t.key == key && !t.left);
        if self.screen != Screen::Main || self.locked || self.settings_open || !open || self.is_blocked(&key) || self.is_request(&key) || self.selecting.is_some() {
            return;
        }
        if !content.files().is_empty() {
            self.stage(content.files());
        } else if let Some(img) = content.image() {
            self.stage_png(img.png());
        }
    }

    /// A new profile photo from a file (the centre square, 640 px), shown here at once.
    pub fn pick_my_avatar(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions { title: tr!("选择头像", "Choose a profile photo").into(), ..Default::default() }.filter(tr!("图片", "Images"), &["jpg", "jpeg", "png", "heic", "heif", "webp", "gif"]);
        tx.open_file(options, |s: &mut State, result, _| {
            if let Ok(Some(path)) = result {
                match groups::open_image(&path).and_then(|img| groups::square_jpeg(&img, 640)) {
                    Some(jpeg) => {
                        s.notice = Some(tr!("正在更新头像…", "Updating your profile photo…").into());
                        s.cmd(Cmd::SetAvatar(Some(jpeg)));
                    }
                    None => s.notice = Some(tr!("这张图片读不了", "Can't read that image").into()),
                }
            }
        });
    }

    pub fn remove_my_avatar(&mut self) {
        self.cmd(Cmd::SetAvatar(None));
    }

    /// Switch the interface language; what's on screen follows at once.
    pub fn set_language(&mut self, language: prefs::Language) {
        self.set_prefs(|p| p.language = language);
        i18n::apply(language);
        self.timeline_epoch += 1;
        self.cmd(Cmd::RefreshThreads);
    }

    // ---------- updates ----------

    /// Run an update task off the UI thread; its answer comes back through `poll`.
    fn update_task(&self, work: impl std::future::Future<Output = UpdateMsg> + Send + 'static) {
        let (tx, waker) = (self.update_tx.clone(), self.waker.clone());
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            let _ = tx.send(rt.block_on(work));
            if let Some(w) = waker {
                w();
            }
        });
    }

    /// Look for a new version (`manual`: asked for in Settings, so say when there's none).
    pub fn check_update(&mut self, manual: bool) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::Ready { .. }) {
            return;
        }
        self.update = UpdateState::Checking;
        self.update_task(async move { UpdateMsg::Checked(update::check().await.map_err(|e| format!("{e:#}")), manual) });
    }

    pub fn download_update(&mut self, release: update::Release) {
        self.update = UpdateState::Downloading(release.version.clone());
        self.update_task(async move {
            let r = update::download(&release).await.map_err(|e| format!("{e:#}"));
            UpdateMsg::Downloaded(r, release)
        });
    }

    /// Swap in the downloaded version and start it.
    pub fn restart_to_update(&mut self) {
        let UpdateState::Ready { app, .. } = &self.update else { return };
        match update::install_after_quit(app) {
            Ok(()) => {
                // The Keychain needn't ask the new version: this one hands it the secrets
                // (the swap waits for this process to quit).
                match secrets::hand_over(&app.join("Contents/MacOS/sr")) {
                    Ok(()) => prefs::diag("secrets: handed to the new version"),
                    Err(e) => prefs::diag(&format!("secrets: not handed to the new version ({e}): the Keychain asks once")),
                }
                self.quit_requested = true;
            }
            Err(e) => self.update = UpdateState::Failed(format!("{e:#}")),
        }
    }

    /// Answers from the updater, and the next scheduled check (soon after start, then every
    /// six hours).
    fn poll_update(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.update_rx.try_recv() {
            changed = true;
            match msg {
                UpdateMsg::Checked(Ok(Some(release)), manual) => {
                    prefs::diag(&format!("update check: {} available (running {})", release.version, update::current()));
                    // Without its bundle (a dev build) it can't swap itself, so only offer.
                    if (self.prefs.auto_update || manual) && update::running_bundle().is_some() {
                        self.download_update(release);
                    } else {
                        self.update = UpdateState::Available(release);
                    }
                }
                UpdateMsg::Checked(Ok(None), _) => {
                    prefs::diag(&format!("update check: up to date ({})", update::current()));
                    self.update = UpdateState::UpToDate;
                }
                UpdateMsg::Checked(Err(e), manual) => {
                    prefs::diag("update check failed");
                    self.update = if manual { UpdateState::Failed(e) } else { UpdateState::Idle };
                }
                UpdateMsg::Downloaded(Ok(app), r) => {
                    prefs::diag(&format!("update {} downloaded and checked", r.version));
                    self.update = UpdateState::Ready { version: r.version, notes: r.notes, app };
                }
                UpdateMsg::Downloaded(Err(e), _) => {
                    prefs::diag("update download failed");
                    self.update = UpdateState::Failed(e);
                }
            }
        }
        let now = std::time::Instant::now();
        match self.update_next {
            Some(at) if now >= at => {
                self.update_next = Some(now + std::time::Duration::from_secs(6 * 3600));
                if update::running_bundle().is_some() {
                    self.check_update(false);
                }
            }
            Some(at) => tx.wake_after(at - now),
            None => {}
        }
        changed
    }

    /// Edit our name and about.
    pub fn edit_profile(&mut self) {
        let (g, f, a, _) = self.my_profile.clone().unwrap_or_default();
        let mut given = TextEdit::new(g);
        given.focused = true;
        self.profile_edit = Some((given, TextEdit::new(f), TextEdit::new(a)));
    }

    pub fn save_profile(&mut self) {
        let Some((g, f, a)) = self.profile_edit.take() else { return };
        let given = g.text.trim().to_string();
        if given.is_empty() {
            self.notice = Some(tr!("名字不能为空", "The name can't be empty").into());
            self.profile_edit = Some((g, f, a));
            return;
        }
        let emoji = self.my_profile.as_ref().map(|p| p.3.clone()).unwrap_or_default();
        self.cmd(Cmd::SaveProfile { given, family: f.text.trim().to_string(), about: a.text.trim().to_string(), emoji });
    }

    /// A message request: someone (or a group) we haven't accepted and haven't written to.
    pub fn is_request(&self, key: &str) -> bool {
        if !self.chat_sync_loaded || self.is_blocked(key) || self.chat_sync.get(key).is_some_and(|c| c.whitelisted) {
            return false;
        }
        let Some(t) = self.threads.iter().find(|t| t.key == key) else { return false };
        if t.is_self || t.left || t.last_mine {
            return false;
        }
        // Anything we sent there means we're talking already (and until its history is in,
        // the open chat isn't judged).
        let open = self.selected.as_deref() == Some(key);
        if open && self.msgs_first_ts.is_none() {
            return false;
        }
        !(open && self.msgs.iter().any(|m| m.mine && !m.notice))
    }

    /// Accept a message request: they can see our name and photo, and get read receipts.
    pub fn accept_request(&mut self, key: &str) {
        self.chat_sync.entry(key.to_string()).or_default().whitelisted = true;
        self.cmd(Cmd::AnswerRequest { thread: key.to_string(), accept: true });
        // Receipts held back while it was a request go now.
        self.read_marks.remove(key);
        self.mark_read_if_seen();
    }

    /// Delete a message request: the chat goes, here and on the phone.
    pub fn delete_request(&mut self, key: &str) {
        self.cmd(Cmd::AnswerRequest { thread: key.to_string(), accept: false });
        self.delete_chat(key);
    }

    /// Blocked, as the phone has it (or as we set it here).
    pub fn is_blocked(&self, key: &str) -> bool {
        self.chat_sync.get(key).is_some_and(|c| c.blocked)
    }

    /// A view-once message was seen: it closes for good, its media gone from here.
    pub fn mark_viewed_once(&mut self, id: &str) {
        prefs::ViewedOnce::add(id);
        if let Some(m) = self.msgs.iter_mut().find(|m| m.id == id) {
            m.extra = model::Extra::ViewOnce { viewed: true };
            let keys: Vec<String> = m.atts.drain(..).map(|a| a.key).collect();
            for k in &keys {
                self.blobs.remove(k);
                self.images.remove(k);
                if let Some(p) = self.media_files.remove(k) {
                    let _ = std::fs::remove_file(p);
                }
            }
            if !keys.is_empty() {
                self.cmd(Cmd::ForgetAttachments(keys));
            }
        }
    }

    /// Open "信息" for a message: when it was sent, and who has it / has read it.
    pub fn show_info(&mut self, id: &str) {
        let Some(m) = self.msgs.iter().find(|m| m.id == id) else { return };
        let by = prefs::ReceiptsBy::load().remove(&m.ts).unwrap_or_default();
        self.info = Some((id.to_string(), by));
        if let Some(key) = self.selected.clone()
            && key.starts_with("g:")
            && !self.members.contains_key(&key)
        {
            self.cmd(Cmd::Members(key));
        }
    }

    pub fn leave_group(&mut self, key: &str) {
        self.cmd(Cmd::LeaveGroup(key.to_string()));
    }

    pub fn set_blocked(&mut self, key: &str, blocked: bool) {
        self.cmd(Cmd::SetBlocked { thread: key.to_string(), blocked });
    }

    /// Move to the chat above or below in the list (only unread ones when asked).
    pub fn step_chat(&mut self, by: i32, unread_only: bool) {
        let keys = ui::list_keys(self);
        let unread: HashSet<String> = self.threads.iter().filter(|t| t.unread > 0).map(|t| t.key.clone()).collect();
        let at = self.selected.as_ref().and_then(|k| keys.iter().position(|x| x == k));
        let mut i = at.map_or(if by > 0 { -1 } else { keys.len() as i32 }, |i| i as i32);
        loop {
            i += by;
            if i < 0 || i >= keys.len() as i32 {
                return;
            }
            let k = &keys[i as usize];
            if !unread_only || unread.contains(k) {
                let k = k.clone();
                self.settings_open = false;
                self.select(&k);
                return;
            }
        }
    }

    /// Pinned chats in list order: the phone's (less any taken down here), then ours.
    pub fn pinned_keys(&self) -> Vec<String> {
        let mut out: Vec<String> = self.pinned.iter().filter(|k| !self.prefs.unpins.contains(k)).cloned().collect();
        for k in &self.prefs.pins {
            if !out.contains(k) {
                out.push(k.clone());
            }
        }
        out
    }

    pub fn set_chat_pinned(&mut self, key: &str, pin: bool) {
        let k = key.to_string();
        self.prefs.pins.retain(|x| *x != k);
        self.prefs.unpins.retain(|x| *x != k);
        if pin {
            if !self.pinned.contains(&k) {
                self.prefs.pins.push(k);
            }
        } else if self.pinned.contains(&k) {
            self.prefs.unpins.push(k);
        }
        self.prefs.save();
    }

    /// Mark a chat unread (a dot until opened), or read.
    pub fn set_marked_unread(&mut self, key: &str, unread: bool) {
        self.prefs.marked_unread.retain(|x| x != key);
        if unread {
            self.prefs.marked_unread.push(key.to_string());
        }
        self.prefs.save();
        if let Some(t) = self.threads.iter_mut().find(|t| t.key == key) {
            t.unread = if unread { t.unread.max(1) } else { 0 };
        }
        self.sync_badge();
    }

    /// Delete a chat's messages from this device (after "确定").
    pub fn delete_chat(&mut self, key: &str) {
        self.threads.retain(|t| t.key != key);
        self.prefs.pins.retain(|x| x != key);
        self.prefs.save();
        self.drafts.remove(key);
        if self.selected.as_deref() == Some(key) {
            self.selected = None;
            self.msgs.clear();
            self.details_open = false;
        }
        self.cmd(Cmd::DeleteThread(key.to_string()));
    }

    pub fn set_archived(&mut self, key: &str, archived: bool) {
        self.prefs.chats.entry(key.to_string()).or_default().archived = Some(archived);
        self.prefs.save();
        if archived && self.selected.as_deref() == Some(key) {
            self.details_open = false;
        }
    }

    pub fn open_details(&mut self) {
        let Some(key) = self.selected.clone() else { return };
        self.details_open = true;
        // Media that wasn't downloaded last time may be now.
        self.undecodable.clear();
        self.details_page = DetailsPage::Main;
        self.members_all = false;
        self.member_query = None;
        self.nickname_edit = None;
        if self.details.as_ref().is_none_or(|d| d.key != key) {
            self.details = None;
        }
        self.cmd(Cmd::Details(key));
    }

    pub fn stickers_loading(&self) -> bool {
        self.stickers_requested && self.sticker_packs.is_empty() && self.sticker_recent.is_empty()
    }

    fn load_stickers(&mut self) {
        if !self.stickers_requested {
            self.stickers_requested = true;
            self.cmd(Cmd::LoadStickers);
        }
    }

    /// Send a sticker from the picker (shown at once; the backend uploads and sends it).
    pub fn send_sticker(&mut self, st: model::StickerRef) {
        let Some(thread) = self.selected.clone() else { return };
        self.emoji_open = false;
        self.sticker_recent.retain(|x| *x != st);
        self.sticker_recent.insert(0, st.clone());
        self.sticker_recent.truncate(16);
        let att = Att { key: st.key(), kind: model::AttKind::Sticker, mime: "image/webp".into(), name: None, size: 0, dims: None, pointer: None, local: None, sticker: Some(st.clone()), gif: false };
        self.next_local += 1;
        let local_id = format!("local-{}", self.next_local);
        let msg = Msg { id: local_id.clone(), ts: model::now_millis(), sender: tr!("我", "Me").into(), sender_aci: self.account.aci.clone(), mine: true, body: String::new(), atts: vec![att], quote: None, preview: None, reactions: Vec::new(), status: Status::Sending, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None };
        let preview = msg.preview();
        self.msgs.push(msg);
        if let Some(i) = self.threads.iter().position(|t| t.key == thread) {
            let mut row = self.threads.remove(i);
            row.preview = preview;
            row.last_ts = model::now_millis();
            row.last_mine = true;
            row.last_status = Status::Sending;
            self.threads.insert(0, row);
        }
        self.send_out(thread, local_id, Outgoing::Sticker(st));
    }

    /// A sticker in a chat was clicked: its pack, as Signal shows it (from the picker's
    /// packs at once when it's there; the backend brings it and its images either way).
    pub fn open_sticker_pack(&mut self, st: &model::StickerRef) {
        let pack = self.sticker_packs.iter().find(|p| p.id == st.pack_id).cloned();
        self.sticker_pack = Some(PackPreview { id: st.pack_id.clone(), key: st.pack_key.clone(), pack, failed: false, copied: false, confirm_remove: false, busy: false });
        let held: Vec<String> = self.sticker_bytes.keys().filter(|k| k.starts_with(&format!("stk:{}:", st.pack_id))).cloned().collect();
        self.cmd(Cmd::StickerPack { id: st.pack_id.clone(), key: st.pack_key.clone(), held });
    }

    /// The open pack's "添加表情" (`true`) or its confirmed "移除": here and on the phone.
    pub fn install_pack(&mut self, install: bool) {
        let Some(pv) = self.sticker_pack.as_mut() else { return };
        pv.confirm_remove = false;
        if pv.busy || pv.pack.as_ref().is_none_or(|p| p.installed == install) {
            return;
        }
        pv.busy = true;
        let (id, key) = (pv.id.clone(), pv.key.clone());
        self.cmd(Cmd::InstallPack { id, key, install });
    }

    /// Files picked from "+": send them, with the composer text as the message body.
    pub fn send_files(&mut self, paths: Vec<std::path::PathBuf>) {
        self.send_paths(paths, model::SendKind::Files);
    }

    /// The search box changed: search messages a moment after typing stops.
    pub fn search_changed(&mut self) {
        if self.search.text.trim().is_empty() {
            self.hits.clear();
            self.hits_query.clear();
            self.searching = false;
            self.search_due = None;
            return;
        }
        self.searching = true;
        self.search_due = Some(std::time::Instant::now() + std::time::Duration::from_millis(250));
    }

    /// Search this chat (the details page's 搜索): the sidebar's search, limited to it.
    pub fn search_chat(&mut self) {
        let Some(key) = self.selected.clone() else { return };
        self.show_list();
        self.search_in = Some(key);
        self.details_open = false;
        self.settings_open = false;
        self.search.focused = true;
        self.search_changed();
    }

    /// Back to searching everything.
    pub fn end_chat_search(&mut self) {
        self.search_in = None;
        self.search_changed();
    }

    /// Open a search result: its chat, scrolled to the message, which flashes.
    pub fn open_hit(&mut self, h: &model::SearchHit) {
        self.select(&h.thread);
        self.details_open = false;
        self.settings_open = false;
        self.jump_to = Some((h.clone(), false, std::time::Instant::now()));
    }

    /// First frames that finished; the overlay's clock while it plays; a due GIF search.
    fn poll_video(&mut self, tx: &mut Tx) -> bool {
        if let Some(due) = self.gifs_due {
            let now = std::time::Instant::now();
            if now >= due {
                self.gifs_due = None;
                self.load_gifs(0);
            } else {
                tx.wake_after(due - now);
            }
        }
        let before = self.thumbs_pending.len();
        let thumbs = &self.thumbs;
        self.thumbs_pending.retain(|k| thumbs.get(k).is_some_and(|t| !t.is_done()));
        let mut changed = self.thumbs_pending.len() != before;
        if !self.thumbs_pending.is_empty() {
            tx.wake_after(std::time::Duration::from_millis(100));
        }
        if let Some(v) = &self.video {
            changed = true;
            if v.player.is_playing() || v.player.state() == rune::PlayerState::Loading {
                tx.wake_after(std::time::Duration::from_millis(250));
            }
        }
        changed
    }

    /// Send a due search; bring a result into view once it's loaded; end a flash.
    fn poll_search(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        if let Some(due) = self.search_due {
            let now = std::time::Instant::now();
            if now >= due {
                self.search_due = None;
                self.search_seq += 1;
                self.search_asked = self.search.text.trim().to_string();
                self.cmd(Cmd::Search { seq: self.search_seq, query: self.search_asked.clone(), thread: self.search_in.clone() });
            } else {
                tx.wake_after(due - now);
            }
        }
        if std::mem::take(&mut self.scroll_to_unread)
            && let Some((id, _)) = &self.unread_from
        {
            tx.scroll_key_to(id.clone(), 0.0);
        }
        if let Some((h, full, since)) = &mut self.jump_to {
            if self.selected.as_deref() != Some(h.thread.as_str()) || since.elapsed() > std::time::Duration::from_secs(20) {
                self.jump_to = None;
            } else if let Some(id) = self.msgs.iter().find(|m| m.id == h.id || (h.mine && m.mine && m.ts == h.ts)).map(|m| m.id.clone()) {
                // (Our own message by its time too: one sent here may carry another row id.)
                tx.scroll_center(id.clone());
                self.flash = Some((id, std::time::Instant::now()));
                self.jump_to = None;
                changed = true;
            } else {
                // Loaded, but older than what a chat opens with: load all of it, once.
                if !self.msgs.is_empty() && !*full {
                    *full = true;
                    let key = h.thread.clone();
                    self.cmd(Cmd::OpenThreadFull(key));
                }
                tx.wake_after(std::time::Duration::from_millis(100));
            }
        }
        if let Some((_, at)) = &self.flash {
            const FLASH: std::time::Duration = std::time::Duration::from_millis(1600);
            if at.elapsed() >= FLASH {
                self.flash = None;
                changed = true;
            } else {
                tx.wake_after(FLASH - at.elapsed());
            }
        }
        changed
    }

    /// Start recording a voice message (macOS asks for the microphone the first time).
    pub fn start_recording(&mut self) {
        if self.recording.is_some() || self.selected.is_none() {
            return;
        }
        if let Some(cur) = self.playing.take()
            && let Some(p) = self.players.get(&cur)
        {
            p.pause();
        }
        let dir = std::env::temp_dir().join("sr-voice");
        let _ = std::fs::create_dir_all(&dir);
        let rec = rune::Recorder::to_file(dir.join(format!("voice-{}.m4a", model::now_millis())));
        if let Some(w) = &self.waker {
            rec.set_waker(w.clone());
        }
        rec.start();
        self.recording = Some(VoiceRec { rec, levels: Vec::new(), sampled: std::time::Instant::now() });
    }

    /// Throw the recording away.
    pub fn cancel_recording(&mut self) {
        if let Some(r) = self.recording.take() {
            r.rec.cancel();
        }
    }

    /// Stop recording and send it as a voice message (Signal drops ones under a second).
    pub fn finish_recording(&mut self) {
        let Some(r) = self.recording.take() else { return };
        match r.rec.stop() {
            Ok(note) if note.duration >= 1.0 => self.send_paths(vec![note.path], model::SendKind::Voice),
            Ok(note) => {
                let _ = std::fs::remove_file(&note.path);
                self.notice = Some(tr!("语音消息太短，没有发送", "Voice message too short; not sent").into());
            }
            Err(e) => self.notice = Some(trf!("录音失败：{e}", "Recording failed: {e}")),
        }
    }

    /// Stop recording and keep it as a draft to play back first (Signal's draft voice message).
    pub fn stop_to_draft(&mut self) {
        let Some(r) = self.recording.take() else { return };
        match r.rec.stop() {
            Ok(note) if note.duration >= 1.0 => {
                let bytes: Arc<[u8]> = std::fs::read(&note.path).unwrap_or_default().into();
                let mut att = Att::from_path(&note.path, bytes.len());
                att.kind = model::AttKind::Voice;
                att.mime = "audio/aac".into();
                att.name = None;
                self.analyze_voice(&att, bytes.clone());
                self.blobs.insert(att.key.clone(), bytes);
                self.voice_draft = Some(att);
            }
            Ok(note) => {
                let _ = std::fs::remove_file(&note.path);
                self.notice = Some(tr!("语音消息太短，没有保存", "Voice message too short; not kept").into());
            }
            Err(e) => self.notice = Some(trf!("录音失败：{e}", "Recording failed: {e}")),
        }
    }

    fn pause_if_playing(&mut self, key: &str) {
        if self.playing.as_deref() == Some(key) {
            if let Some(p) = self.players.get(key) {
                p.pause();
            }
            self.playing = None;
        }
    }

    pub fn discard_draft(&mut self) {
        let Some(a) = self.voice_draft.take() else { return };
        self.pause_if_playing(&a.key);
        self.players.remove(&a.key);
        self.blobs.remove(&a.key);
        if let Some(p) = &a.local {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn send_draft(&mut self) {
        let Some(a) = self.voice_draft.take() else { return };
        self.pause_if_playing(&a.key);
        if let Some(p) = a.local {
            self.send_paths(vec![p], model::SendKind::Voice);
        }
    }

    /// Sample the level for the waveform; stop at Signal's limit; report a failed start.
    /// Whether the bar needs drawing again.
    fn poll_recording(&mut self, tx: &mut Tx) -> bool {
        let Some(r) = &mut self.recording else { return false };
        match r.rec.state() {
            rune::RecorderState::Failed(e) => {
                self.recording = None;
                self.notice = Some(if e.contains("denied") {
                    tr!("没有麦克风权限：请在「系统设置 > 隐私与安全性 > 麦克风」中允许 sr", "No microphone access: allow sr in System Settings > Privacy & Security > Microphone").into()
                } else {
                    trf!("无法录音：{e}", "Can't record: {e}")
                });
                return true;
            }
            rune::RecorderState::Recording => {
                if r.sampled.elapsed() >= VOICE_SAMPLE {
                    r.sampled = std::time::Instant::now();
                    r.levels.push(r.rec.level().meter());
                    if r.levels.len() > 400 {
                        r.levels.drain(..200);
                    }
                }
                if r.rec.elapsed() >= VOICE_MAX_SECS {
                    self.finish_recording();
                    return true;
                }
            }
            _ => {}
        }
        tx.wake_after(VOICE_SAMPLE);
        true
    }

    fn send_paths(&mut self, paths: Vec<std::path::PathBuf>, kind: model::SendKind) {
        let voice = kind == model::SendKind::Voice;
        let Some(thread) = self.selected.clone() else { return };
        if paths.is_empty() {
            return;
        }
        // A voice message or GIF goes alone; what's typed stays in the composer.
        let files = kind == model::SendKind::Files;
        let text = if files { self.composer.text.trim_end().to_string() } else { String::new() };
        let mut atts = Vec::new();
        for p in &paths {
            let bytes: Arc<[u8]> = std::fs::read(p).unwrap_or_default().into();
            let mut att = Att::from_path(p, bytes.len());
            if voice {
                att.kind = model::AttKind::Voice;
                att.mime = "audio/aac".into();
                att.name = None;
            }
            if let model::SendKind::Gif(w, h) = kind {
                att.kind = model::AttKind::Video;
                att.mime = "video/mp4".into();
                att.name = None;
                att.dims = Some((w, h));
                // It loops in its bubble as soon as its row shows (`sync_gifs`).
                att.gif = true;
            }
            if att.kind == model::AttKind::Video {
                self.start_thumb(&att.key.clone(), p);
            }
            if att.is_visual() {
                self.store_bytes(att.key.clone(), bytes, true);
            } else if voice {
                // Playable and drawn at once, before the round trip.
                self.analyze_voice(&att, bytes.clone());
                self.blobs.insert(att.key.clone(), bytes);
            }
            atts.push(att);
        }
        self.next_local += 1;
        let local_id = format!("local-{}", self.next_local);
        let msg = Msg { id: local_id.clone(), ts: model::now_millis(), sender: tr!("我", "Me").into(), sender_aci: self.account.aci.clone(), mine: true, body: text.clone(), atts, quote: None, preview: None, reactions: Vec::new(), status: Status::Sending, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None };
        let preview = msg.preview();
        self.msgs.push(msg);
        if files {
            self.composer.clear();
        }
        if let Some(i) = self.threads.iter().position(|t| t.key == thread) {
            let mut row = self.threads.remove(i);
            row.preview = preview;
            row.last_ts = model::now_millis();
            row.last_mine = true;
            row.last_status = Status::Sending;
            self.threads.insert(0, row);
        }
        self.send_out(thread, local_id, Outgoing::Files { paths, text, kind });
    }

    /// Files into the composer, to go with the next send (as Signal stages attachments).
    pub fn stage(&mut self, paths: &[std::path::PathBuf]) {
        for p in paths {
            if p.is_file() && !self.staged.contains(p) {
                // Pictures show as thumbnails (the key the sent bubble will use too).
                if mime_guess::from_path(p).first().is_some_and(|m| m.type_() == "image")
                    && let Ok(bytes) = std::fs::read(p)
                {
                    self.store_bytes(format!("local:{}", p.display()), bytes.into(), true);
                }
                self.staged.push(p.clone());
            }
        }
        self.composer.focused = true;
    }

    /// A pasted image: written to the paste folder (cleared at launch), then staged.
    pub fn stage_png(&mut self, png: &[u8]) {
        let dir = std::env::temp_dir().join("sr-paste");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(trf!("粘贴的图片-{}.png", "Pasted image-{}.png", chrono::Local::now().format("%H%M%S%3f")));
        if std::fs::write(&path, png).is_ok() {
            self.stage(&[path]);
        }
    }

    /// Forward a message to another chat: its text, and its attachments if they're here.
    pub fn forward_to(&mut self, thread: &str) {
        let Some(m) = self.forwarding.take() else { return };
        self.forward_query.clear();
        // A selection goes oldest first, one message after another.
        let rest = std::mem::take(&mut self.forward_more);
        self.forward_one(m, thread);
        for m in rest {
            self.forward_one(m, thread);
        }
    }

    fn forward_one(&mut self, m: Msg, thread: &str) {
        let dir = std::env::temp_dir().join("sr-paste");
        let _ = std::fs::create_dir_all(&dir);
        let mut paths = Vec::new();
        for a in &m.atts {
            if let Some(local) = a.local.as_ref().or_else(|| self.media_files.get(&a.key)) {
                paths.push(local.clone());
            } else if let Some(bytes) = self.bytes_of(&a.key) {
                let name = a.name.clone().unwrap_or_else(|| format!("{}.{}", a.key.chars().take(12).collect::<String>(), a.mime.rsplit('/').next().unwrap_or("bin")));
                let path = dir.join(name);
                if std::fs::write(&path, bytes).is_ok() {
                    paths.push(path);
                }
            }
        }
        self.next_local += 1;
        let local_id = format!("local-{}", self.next_local);
        let text = m.body.clone();
        if paths.is_empty() {
            // Its styles go along (mentions stay as written text).
            let styles: Vec<(usize, usize, model::RangeKind)> = m.ranges.iter().filter(|r| r.kind != model::RangeKind::Mention).map(|r| (r.start, r.end, r.kind)).collect();
            let (wire, ranges) = model::compose_body(&text, &styles, &[]);
            self.send_out(thread.to_string(), local_id, Outgoing::Text { text: wire, ranges, quote: None });
        } else {
            self.send_out(thread.to_string(), local_id, Outgoing::Files { paths, text: text.clone(), kind: model::SendKind::Files });
        }
        if let Some(i) = self.threads.iter().position(|t| t.key == thread) {
            let mut row = self.threads.remove(i);
            row.preview = if text.is_empty() { m.preview() } else { text.lines().next().unwrap_or_default().to_string() };
            row.last_ts = model::now_millis();
            row.last_mine = true;
            row.last_status = Status::Sending;
            self.threads.insert(0, row);
        }
        self.notice = Some(trf!("已转发到「{}」", "Forwarded to “{}”", self.threads.iter().find(|t| t.key == thread).map(|t| self.title_of(&t.key, &t.title)).unwrap_or_default()));
    }

    /// Edit our message: its words into the composer, with their formatting and mentions; the
    /// next send replaces it. A draft waits until the edit is done.
    pub fn start_edit(&mut self, id: &str) {
        let Some(m) = self.msgs.iter().find(|m| m.id == id).cloned() else { return };
        self.replying = None;
        self.composer = composer_from(&m.body, &m.ranges);
        self.composer.set_caret(self.composer.text.len());
        self.composer.focused = true;
        self.editing = Some(m);
    }

    /// The edit is done (sent or cancelled): the chat's draft, if any, comes back.
    pub fn end_edit(&mut self) {
        self.editing = None;
        let draft = self.selected.as_ref().and_then(|k| self.drafts.get(k)).cloned().unwrap_or_default();
        self.composer = composer_edit(draft);
        self.composer.set_caret(self.composer.text.len());
        self.composer.focused = true;
    }

    /// Signal's rule for editing: ours, sent, not deleted, with words, and within a day (in
    /// Note to Self, any time). A message with pictures or files edits its words.
    pub fn can_edit(&self, m: &Msg) -> bool {
        let to_self = self.selected.as_ref().is_some_and(|k| self.threads.iter().any(|t| &t.key == k && t.is_self));
        m.mine
            && !m.deleted
            && !m.notice
            && !m.body.is_empty()
            && !matches!(m.status, Status::Sending | Status::Failed(_))
            && (to_self || model::now_millis().saturating_sub(m.ts) < 24 * 3600 * 1000)
    }

    /// ↑ in an empty composer: edit our last message that can be, as in Signal.
    fn edit_last(&mut self) -> bool {
        if !self.composer.text.is_empty() || self.composer.is_composing() || !self.staged.is_empty() || self.replying.is_some() || self.editing.is_some() {
            return false;
        }
        let Some(id) = self.msgs.iter().rev().find(|m| self.can_edit(m)).map(|m| m.id.clone()) else { return false };
        self.start_edit(&id);
        true
    }

    pub fn delete_for_everyone(&mut self, id: &str) {
        let Some(thread) = self.selected.clone() else { return };
        let keep = self.prefs.keep_deleted;
        let Some(m) = self.msgs.iter_mut().find(|m| m.id == id) else { return };
        let target = m.ts;
        m.mark_deleted(keep);
        let preview = m.preview();
        if let Some(t) = self.threads.iter_mut().find(|t| t.key == thread && t.last_ts == target) {
            t.preview = preview;
        }
        self.cmd(Cmd::DeleteForEveryone { thread, target });
    }

    /// Start choosing messages, with this one chosen.
    pub fn start_selecting(&mut self, id: &str) {
        self.selecting = Some(HashSet::from([id.to_string()]));
    }

    pub fn toggle_selected(&mut self, id: &str) {
        if let Some(sel) = &mut self.selecting
            && !sel.remove(id)
        {
            sel.insert(id.to_string());
        }
    }

    /// Forward the chosen messages (the chat picker opens).
    pub fn forward_selected(&mut self) {
        let Some(sel) = self.selecting.take() else { return };
        let mut chosen: Vec<Msg> = self.msgs.iter().filter(|m| sel.contains(&m.id) && !m.notice && !m.deleted).cloned().collect();
        if chosen.is_empty() {
            return;
        }
        let first = chosen.remove(0);
        self.forwarding = Some(first);
        self.forward_more = chosen;
        self.forward_query = TextEdit::new("");
        self.forward_query.focused = true;
    }

    /// Delete the chosen messages from this device.
    pub fn delete_selected(&mut self) {
        let Some(sel) = self.selecting.take() else { return };
        let Some(thread) = self.selected.clone() else { return };
        let mut items = Vec::new();
        self.msgs.retain(|m| {
            if sel.contains(&m.id) {
                items.push((m.ts, m.atts.iter().map(|a| a.key.clone()).collect::<Vec<_>>()));
                false
            } else {
                true
            }
        });
        for (_, keys) in &items {
            for k in keys {
                self.images.remove(k);
                self.blobs.remove(k);
            }
        }
        if !items.is_empty() {
            self.timeline_epoch += 1;
            self.cmd(Cmd::DeleteLocal { thread, items });
        }
    }

    /// An attachment's bytes, if they're here (a local file, a decrypted video, or in memory).
    /// Copy a picture from a message, whole and upright (its menu's "复制图片").
    pub fn copy_picture(&mut self, a: &Att, tx: &mut Tx) {
        let Some(bytes) = self.att_bytes(a) else {
            self.notice = Some(tr!("图片还没下载完，稍后再试", "The picture hasn't downloaded yet; try again in a moment").into());
            return;
        };
        match model::clipboard_picture(&bytes) {
            Some(picture) => tx.copy_rich(rune::ClipboardContent::default().with_image(picture)),
            None => self.notice = Some(tr!("无法复制这张图片", "Couldn't copy this picture").into()),
        }
    }

    /// The viewer's picture: its bytes and a file name, for its menu's "图片另存为…".
    pub fn viewer_source(&self) -> Option<(Arc<[u8]>, String)> {
        let key = &self.viewer.as_ref()?.key;
        let att = self.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| &a.key == key)?;
        let bytes: Arc<[u8]> = self.att_bytes(att)?.into();
        let ext = att.mime.rsplit('/').next().filter(|e| !e.is_empty()).unwrap_or("jpg").replace("jpeg", "jpg");
        let name = att.name.clone().unwrap_or_else(|| format!("Signal {}.{ext}", chrono::Local::now().format("%Y-%m-%d %H.%M.%S")));
        Some((bytes, name))
    }

    fn att_bytes(&self, a: &Att) -> Option<Vec<u8>> {
        if let Some(p) = a.local.as_ref().or_else(|| self.media_files.get(&a.key)) {
            return std::fs::read(p).ok();
        }
        self.bytes_of(&a.key).map(|b| b.to_vec())
    }

    /// "另存为…": a Save dialog for the attachment (downloading it first if needed).
    pub fn save_att(&mut self, a: &Att, tx: &mut Tx) {
        let Some(bytes) = self.att_bytes(a) else {
            self.save_after = Some(a.key.clone());
            self.failed.remove(&a.key);
            self.fetch(a);
            return;
        };
        let ext = mime_guess::get_mime_extensions_str(&a.mime).and_then(|e| e.first()).copied().unwrap_or("bin");
        let name = a.name.clone().unwrap_or_else(|| format!("signal-{}.{ext}", chrono::Local::now().format("%Y-%m-%d-%H%M%S")));
        let options = rune::FileDialogOptions { title: tr!("另存为", "Save As").into(), file_name: Some(name), ..Default::default() };
        tx.save_file(options, move |s: &mut State, result, _| match result {
            Ok(Some(path)) => {
                if let Err(e) = std::fs::write(&path, &bytes) {
                    s.notice = Some(trf!("保存失败：{e}", "Couldn't save: {e}"));
                }
            }
            Ok(None) => {}
            Err(e) => s.notice = Some(trf!("保存失败：{e}", "Couldn't save: {e}")),
        });
    }

    pub fn delete_local(&mut self, id: &str) {
        let Some(thread) = self.selected.clone() else { return };
        let Some(i) = self.msgs.iter().position(|m| m.id == id) else { return };
        let m = self.msgs.remove(i);
        // A send that failed goes for good (no "重试发送" for it any more).
        self.outbox.remove(&m.id);
        let keys: Vec<String> = m.atts.iter().map(|a| a.key.clone()).collect();
        for k in &keys {
            self.images.remove(k);
            self.blobs.remove(k);
        }
        self.timeline_epoch += 1;
        self.cmd(Cmd::DeleteLocal { thread, items: vec![(m.ts, keys)] });
    }

    pub fn start_reply(&mut self, id: &str) {
        self.replying = self.msgs.iter().find(|m| m.id == id).cloned();
        self.composer.focused = true;
    }

    /// Add `emoji` as my reaction to message `id`, or take it back if it is already mine.
    pub fn react(&mut self, id: &str, emoji: &str) {
        let Some(thread) = self.selected.clone() else { return };
        let me = self.account.aci.clone();
        let Some(m) = self.msgs.iter().find(|m| m.id == id) else { return };
        if m.sender_aci.is_empty() || m.status == Status::Sending {
            return;
        }
        let remove = m.reactions.iter().any(|r| r.reactor_aci == me && r.emoji == emoji);
        if !remove {
            let recent = &mut self.prefs.recent_reactions;
            recent.retain(|x| x != emoji);
            recent.insert(0, emoji.to_string());
            recent.truncate(12);
            self.prefs.save();
        }
        let r = model::React {
            emoji: emoji.to_string(),
            remove,
            target_aci: m.sender_aci.clone(),
            target_ts: m.ts,
            reactor_aci: me,
            reactor: tr!("我", "Me").into(),
        };
        model::apply_reaction(&mut self.msgs, &r);
        self.cmd(Cmd::React { thread, emoji: r.emoji, remove, target_aci: r.target_aci, target_ts: r.target_ts });
    }

    /// The composer changed: tell the other side we're typing (at most every 10 s).
    /// The composer's text as `key`'s draft (none when empty).
    fn stash_draft(&mut self, key: &str) {
        let text = self.composer.text.trim_end().to_string();
        let changed = if text.trim().is_empty() { self.drafts.remove(key).is_some() } else { self.drafts.insert(key.to_string(), text.clone()).as_deref() != Some(text.as_str()) };
        if changed {
            self.drafts_dirty = Some(std::time::Instant::now());
        }
    }

    fn save_drafts(&mut self) {
        self.drafts_dirty = None;
        if let (Some(disk), Ok(json)) = (&self.disk, serde_json::to_vec(&self.drafts)) {
            disk.put("drafts", &json);
        }
    }

    /// What to suggest at the caret: members after "@" in a group, emoji after ":".
    fn update_suggest(&mut self) {
        self.suggest = None;
        let (a, b) = self.composer.range();
        if a != b {
            return;
        }
        let Some(thread) = self.selected.clone() else { return };
        let before = &self.composer.text[..b];
        let starts_word = |at: usize| at == 0 || before[..at].ends_with(char::is_whitespace);
        if let Some(at) = before.rfind('@')
            && starts_word(at)
        {
            let q = before[at + 1..].to_lowercase();
            if !q.contains(char::is_whitespace) && q.chars().count() <= 24 {
                let me = self.account.aci.clone();
                let items: Vec<(String, String)> = self
                    .members
                    .get(&thread)
                    .map(|list| list.iter().filter(|(aci, name)| *aci != me && name.to_lowercase().contains(&q)).take(8).map(|(aci, name)| (name.clone(), aci.clone())).collect())
                    .unwrap_or_default();
                if !items.is_empty() {
                    self.suggest = Some(Suggest { mention: true, start: at, items, sel: 0 });
                    return;
                }
            }
        }
        if let Some(at) = before.rfind(':')
            && starts_word(at)
        {
            let q = &before[at + 1..];
            if q.len() >= 2 && q.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-')) {
                let q = q.to_ascii_lowercase();
                let tone = self.prefs.skin_tone;
                let mut items: Vec<(String, String)> = Vec::new();
                for prefix in [true, false] {
                    for e in emojis::iter().filter(ui::picker_shown) {
                        if items.len() >= 8 {
                            break;
                        }
                        let hit = e.shortcodes().find(|sc| if prefix { sc.starts_with(&q) } else { !sc.starts_with(&q) && sc.contains(&q) });
                        let value = toned(e, tone).to_string();
                        if let Some(sc) = hit
                            && !items.iter().any(|(_, v)| *v == value)
                        {
                            items.push((format!(":{sc}:"), value));
                        }
                    }
                }
                if !items.is_empty() {
                    self.suggest = Some(Suggest { mention: false, start: at, items, sel: 0 });
                }
            }
        }
    }

    /// Arrow keys, Return, Tab and Esc while suggestions show.
    fn suggest_key(&mut self, key: &rune::KeyEvent) -> bool {
        let Some(sg) = &mut self.suggest else { return false };
        let n = sg.items.len();
        match key.key {
            rune::Key::Up => sg.sel = (sg.sel + n - 1) % n,
            rune::Key::Down => sg.sel = (sg.sel + 1) % n,
            rune::Key::Enter | rune::Key::Tab if !key.mods.shift => {
                let i = sg.sel;
                self.accept_suggest(i);
            }
            rune::Key::Escape => self.suggest = None,
            _ => return false,
        }
        true
    }

    /// Put a suggestion in: a member as an @mention pill, or the emoji.
    pub fn accept_suggest(&mut self, i: usize) {
        let Some(sg) = self.suggest.take() else { return };
        let Some((label, value)) = sg.items.get(i).cloned() else { return };
        let (_, b) = self.composer.range();
        if sg.mention {
            self.composer.replace_with_pill(sg.start..b, value, &format!("@{label}"));
            self.composer.insert(" ");
        } else {
            self.composer.set_selection(sg.start, b);
            self.composer.insert(&value);
        }
        self.composer.focused = true;
        if let Some(thread) = self.selected.clone() {
            self.stash_draft(&thread);
        }
    }

    pub fn composer_changed(&mut self) {
        // Colour is only the app's own inks for spoiler and monospace; any other (dropped in,
        // or pasted from elsewhere) goes.
        if self.composer.marks().iter().any(|m| matches!(&m.mark, rune::Mark::Color(c) if !c.eq_ignore_ascii_case(SPOILER_INK) && !c.eq_ignore_ascii_case(MONO_INK))) {
            let marks = self.composer.marks().iter().filter(|m| !matches!(&m.mark, rune::Mark::Color(c) if !c.eq_ignore_ascii_case(SPOILER_INK) && !c.eq_ignore_ascii_case(MONO_INK))).cloned().collect();
            self.composer.set_marks(marks);
        }
        let Some(thread) = self.selected.clone() else { return };
        // An edit's words aren't the chat's draft (that one waits until the edit is done).
        if self.editing.is_none() {
            self.stash_draft(&thread);
        }
        self.update_suggest();
        let now = std::time::Instant::now();
        self.last_keystroke = Some(now);
        if self.composer.text.trim().is_empty() {
            self.stop_typing();
            return;
        }
        let fresh = match &self.typing_out {
            Some((t, at)) => t != &thread || at.elapsed() >= std::time::Duration::from_secs(10),
            None => true,
        };
        if fresh {
            if let Some((old, _)) = self.typing_out.take()
                && old != thread
            {
                self.cmd(Cmd::Typing { thread: old, started: false });
            }
            self.cmd(Cmd::Typing { thread: thread.clone(), started: true });
            self.typing_out = Some((thread, now));
        }
    }

    fn stop_typing(&mut self) {
        if let Some((thread, _)) = self.typing_out.take() {
            self.cmd(Cmd::Typing { thread, started: false });
        }
    }

    pub fn set_privacy(&mut self, read_receipts: bool, typing: bool) {
        self.read_receipts = read_receipts;
        self.typing_indicators = typing;
        self.cmd(Cmd::SetPrivacy { read_receipts, typing });
    }

    /// The open thread is on screen: mark its new incoming messages read.
    fn mark_read_if_seen(&mut self) {
        if self.screen != Screen::Main || !self.focused || self.locked || self.settings_open {
            return;
        }
        let Some(thread) = self.selected.clone() else { return };
        let mark = self.read_marks.get(&thread).copied().unwrap_or(0);
        let fresh: Vec<(String, u64)> = self
            .msgs
            .iter()
            .filter(|m| !m.mine && m.ts > mark && !m.sender_aci.is_empty())
            .map(|m| (m.sender_aci.clone(), m.ts))
            .collect();
        if let Some(newest) = fresh.iter().map(|(_, ts)| *ts).max() {
            let receipts = !self.is_request(&thread);
            self.read_marks.insert(thread, newest);
            prefs::save_read_marks(&self.read_marks);
            self.cmd(Cmd::MarkRead { entries: fresh, receipts });
            self.start_expiry(newest);
        }
    }

    /// Start the timers of disappearing messages received up to `upto` that are read now.
    fn start_expiry(&mut self, upto: u64) {
        let now = model::now_millis();
        let mut changed = false;
        for m in self.msgs.iter().filter(|m| !m.mine && m.expire_secs > 0 && m.ts <= upto) {
            if !self.expiry.contains_key(&m.id) {
                self.expiry.insert(m.id.clone(), now);
                changed = true;
            }
        }
        if changed {
            prefs::Expiry::save(&self.expiry);
        }
    }

    /// Drop disappearing messages that ran out (here and in the store); returns whether any
    /// went, and asks for a wake at the next one due.
    fn expire_due(&mut self, tx: &mut Tx) -> bool {
        let now = model::now_millis();
        let Some(thread) = self.selected.clone() else { return false };
        let mut gone: Vec<(u64, Vec<String>)> = Vec::new();
        let mut next: Option<u64> = None;
        let expiry = &self.expiry;
        self.msgs.retain(|m| {
            let start = model::expiry_start(m, expiry.get(&m.id).copied());
            match start {
                Some(st) => {
                    let due = st + u64::from(m.expire_secs) * 1000;
                    if due <= now {
                        gone.push((m.ts, m.atts.iter().map(|a| a.key.clone()).collect()));
                        false
                    } else {
                        next = Some(next.map_or(due, |n: u64| n.min(due)));
                        true
                    }
                }
                None => true,
            }
        });
        if let Some(due) = next {
            tx.wake_after(std::time::Duration::from_millis((due - now).clamp(200, 60_000)));
        }
        if gone.is_empty() {
            return false;
        }
        for (_, keys) in &gone {
            for k in keys {
                self.images.remove(k);
                self.blobs.remove(k);
            }
        }
        // The list row shows what's left.
        let last = self.msgs.iter().rev().find(|m| !m.notice).cloned();
        if let Some(row) = self.threads.iter_mut().find(|t| t.key == thread) {
            row.preview = last.as_ref().map(Msg::preview).unwrap_or_default();
            row.last_mine = last.as_ref().is_some_and(|m| m.mine);
        }
        self.timeline_epoch += 1;
        self.cmd(Cmd::DeleteExpired { thread, items: gone });
        true
    }

    /// Set the open 1:1 chat's disappearing-message timer.
    pub fn set_timer(&mut self, secs: u32) {
        let Some(thread) = self.selected.clone() else { return };
        if let Some(d) = self.details.as_mut().filter(|d| d.key == thread) {
            d.timer = secs;
        }
        let body = if secs == 0 { tr!("你关闭了限时消息", "You turned off disappearing messages").to_string() } else { trf!("你将限时消息设置为 {}", "You set disappearing messages to {}", model::timer_label(secs)) };
        self.msgs.push(Msg { id: format!("timer-{}", model::now_millis()), ts: model::now_millis(), sender: tr!("我", "Me").into(), sender_aci: self.account.aci.clone(), mine: true, body, atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Sent, expire_secs: 0, notice: true, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None });
        self.cmd(Cmd::SetTimer { thread, secs });
    }

    fn clear_notified(&mut self, key: &str) {
        if let Some(ids) = self.notified.remove(key) {
            shell::clear_notifications(&ids);
        }
    }

    pub fn set_menubar_icon(&mut self, on: bool) {
        self.set_prefs(|p| p.menubar_icon = on);
        self.tray = if on { self.tray.take().or_else(shell::tray) } else { None };
    }

    pub fn set_launch_at_login(&mut self, on: bool) {
        match prefs::set_launch_at_login(on) {
            Ok(()) => {
                self.set_prefs(|p| p.launch_at_login = on);
                self.settings_note = if on { tr!("已设为开机启动", "sr now opens at login").into() } else { tr!("已取消开机启动", "sr no longer opens at login").into() };
            }
            Err(e) => self.settings_note = e,
        }
    }

    pub fn test_notification(&mut self) {
        if shell::notifications_available() {
            shell::notify("sr-test", "", "sr", tr!("通知正常 ✅", "Notifications work ✅"), self.prefs.notify_sound);
            self.settings_note = tr!("已发送测试通知（第一次会请求权限）", "Test notification sent (macOS asks for permission the first time)").into();
        } else {
            self.settings_note = tr!("通知不可用：需要从 ~/Applications/sr.app 启动（scripts/install-app.sh）", "Notifications need sr to run from ~/Applications/sr.app (scripts/install-app.sh)").into();
        }
    }

    fn post_notification(&mut self, thread: &ThreadRow, msg: &Msg) {
        if !self.prefs.notify || self.is_muted(&thread.key) {
            return;
        }
        let (title, body) = match self.prefs.notify_preview {
            prefs::Preview::NameAndText => {
                let name = self.title_of(&thread.key, &thread.title);
                let title = if thread.is_group { format!("{} · {name}", self.title_of(&format!("c:{}", msg.sender_aci), &msg.sender)) } else { name };
                (title, msg.preview())
            }
            prefs::Preview::NameOnly => (self.title_of(&thread.key, &thread.title), tr!("新消息", "New message").to_string()),
            prefs::Preview::Nothing => ("sr".to_string(), tr!("新消息", "New message").to_string()),
        };
        let id = format!("n-{}", msg.id);
        shell::notify(&id, &thread.key, &title, &body, self.prefs.notify_sound);
        self.notified.entry(thread.key.clone()).or_default().push(id);
    }

    pub fn forget_passphrase(&mut self) {
        self.cmd(Cmd::ForgetPassphrase);
    }

    pub fn save_passphrase(&mut self) {
        let p = self.keychain_edit.text.clone();
        if !p.is_empty() {
            self.cmd(Cmd::SavePassphrase(p));
            self.keychain_edit.clear();
        }
    }

    pub fn set_prefs(&mut self, f: impl FnOnce(&mut prefs::Prefs)) {
        f(&mut self.prefs);
        self.prefs.save();
        self.sync_badge();
    }

    /// Total unread count for the Dock icon and menu-bar tray (muted chats stay out, as in Signal).
    pub fn badge_count(&self) -> u32 {
        if !self.prefs.dock_badge {
            return 0;
        }
        self.threads.iter().filter(|t| !self.is_muted(&t.key)).map(|t| t.unread).sum::<u32>()
            + if self.prefs.agent_on { self.agent.waiting() } else { 0 }
    }

    /// Push the current unread count to the Dock icon and menu-bar tray whenever it changed.
    pub fn sync_badge(&mut self) {
        let unread = self.badge_count();
        if unread != self.last_badge {
            self.last_badge = unread;
            shell::set_badge(unread);
            if let Some(t) = &self.tray {
                t.set_title(if unread > 0 { unread.to_string() } else { String::new() });
            }
        }
    }

    /// Keep (or stop keeping) what deleted messages said. Kept ones already stored show again
    /// once it's on, and hide once it's off: the chat list and the open chat are read again.
    pub fn set_keep_deleted(&mut self, on: bool) {
        self.set_prefs(|p| p.keep_deleted = on);
        self.cmd(Cmd::RefreshThreads);
        if let Some(key) = self.selected.clone() {
            self.cmd(Cmd::OpenThread(key));
        }
    }

    pub fn lock_now(&mut self) {
        self.locked = true;
        self.lock_error = None;
        self.lock_edit.focused = true;
    }

    pub fn try_unlock_screen(&mut self) {
        let p = self.lock_edit.text.clone();
        if !p.is_empty() {
            self.cmd(Cmd::Verify(p));
            self.lock_edit.clear();
        }
    }

    pub fn relink_with_history(&mut self) {
        if self.relink_armed {
            self.cmd(Cmd::UnlinkAndRelink);
            self.settings_note = tr!("正在解除关联，马上重启…", "Unlinking, restarting…").into();
        } else {
            self.relink_armed = true;
        }
    }

    /// After a failed unlink: archive the store and relink here, the server untold.
    pub fn relink_here(&mut self) {
        if self.relink_here_armed {
            self.cmd(Cmd::RelinkHere);
            self.settings_note = tr!("正在重启…", "Restarting…").into();
        } else {
            self.relink_here_armed = true;
        }
    }

    pub fn unlink(&mut self) {
        if self.unlink_armed {
            self.cmd(Cmd::UnlinkAndQuit);
            self.settings_note = tr!("正在解除关联…", "Unlinking…").into();
        } else {
            self.unlink_armed = true;
        }
    }

    /// ⌘Return-to-send mode: Return inserts a newline, ⌘Return sends.
    pub fn composer_key(&mut self, key: &rune::KeyEvent) -> bool {
        // Signal Desktop's formatting chords beyond ⌘B / ⌘I (which the field does itself).
        if let Some(c) = key.edit_command() {
            let ink = match (c, key.mods.shift) {
                ('x', true) => {
                    self.composer.toggle_mark(rune::Mark::Strike);
                    return true;
                }
                ('e', false) => MONO_INK,
                ('b', true) => SPOILER_INK,
                _ => return self.suggest_key(key),
            };
            let on = self.composer.active_color().is_some_and(|c| c.eq_ignore_ascii_case(ink));
            self.composer.set_color(if on { None } else { Some(ink) });
            return true;
        }
        if self.suggest_key(key) {
            return true;
        }
        let bare = !key.mods.cmd && !key.mods.shift && !key.mods.alt && !key.mods.ctrl;
        if key.key == rune::Key::Up && bare && self.edit_last() {
            return true;
        }
        if !self.prefs.cmd_enter_sends || key.key != rune::Key::Enter {
            return false;
        }
        if key.mods.cmd {
            self.send();
        } else if !key.mods.shift {
            self.composer.insert("\n");
        } else {
            return false;
        }
        true
    }

    pub fn send(&mut self) {
        let text = self.composer.text.trim_end().to_string();
        let Some(thread) = self.selected.clone() else { return };
        if let Some(e) = self.editing.clone() {
            // An edit (it can't empty the message): the bubble takes the new words at once; the
            // edit goes out as Signal's EditMessage, with its styles and mentions.
            if text.trim().is_empty() {
                return;
            }
            let (styles, mentions) = composer_ranges(&self.composer, text.len());
            let shown = shown_ranges(&styles, &mentions);
            // Nothing changed: nothing to send (Signal greys Send out).
            if text != e.body.trim_end() || !same_ranges(&shown, &e.ranges) {
                let (wire, wire_ranges) = model::compose_body(&text, &styles, &mentions);
                if let Some(m) = self.msgs.iter_mut().find(|m| m.id == e.id) {
                    m.body = text.clone();
                    m.ranges = shown;
                    m.edited = true;
                }
                if let Some(t) = self.threads.iter_mut().find(|t| t.key == thread && t.last_ts == e.ts) {
                    t.preview = text.lines().next().unwrap_or_default().to_string();
                }
                self.cmd(Cmd::Edit { thread, target: e.ts, text: wire, ranges: wire_ranges });
            }
            self.end_edit();
            return;
        }
        if text.trim().is_empty() && self.staged.is_empty() {
            return;
        }
        if self.drafts.remove(&thread).is_some() {
            self.drafts_dirty = Some(std::time::Instant::now());
        }
        if !self.staged.is_empty() {
            let files = std::mem::take(&mut self.staged);
            self.send_files(files);
            return;
        }
        self.next_local += 1;
        let local_id = format!("local-{}", self.next_local);
        let quote = self.replying.take().map(|m| {
            let first = m.atts.first();
            let label = m.body.is_empty() && first.is_some();
            model::Quote {
                target_ts: m.ts,
                target_aci: m.sender_aci.clone(),
                author: if m.mine { tr!("您", "You").into() } else { m.sender.clone() },
                text: if label { first.map(|a| model::kind_label(&a.mime, a.name.as_deref())).unwrap_or_default() } else { m.body.clone() },
                label,
                thumb: first.filter(|a| a.is_visual()).cloned(),
            }
        });
        // Styles and mentions: shown here as written, sent as Signal encodes them.
        let (styles, mentions) = composer_ranges(&self.composer, text.len());
        let (wire, wire_ranges) = model::compose_body(&text, &styles, &mentions);
        let shown = shown_ranges(&styles, &mentions);
        self.msgs.push(Msg {
            id: local_id.clone(),
            ts: model::now_millis(),
            sender: tr!("我", "Me").into(),
            sender_aci: self.account.aci.clone(),
            mine: true,
            body: text.clone(),
            atts: Vec::new(),
            quote: quote.clone(),
            preview: None,
            reactions: Vec::new(),
            status: Status::Sending,
            expire_secs: 0,
            notice: false,
            ranges: shown,
            edited: false,
            deleted: false, extra: model::Extra::None,
        });
        self.composer.clear();
        self.typing_out = None;
        if let Some(i) = self.threads.iter().position(|t| t.key == thread) {
            let mut row = self.threads.remove(i);
            row.preview = text.lines().next().unwrap_or_default().to_string();
            row.last_ts = model::now_millis();
            row.last_mine = true;
            row.last_status = Status::Sending;
            self.threads.insert(0, row);
        }
        self.send_out(thread, local_id, Outgoing::Text { text: wire, ranges: wire_ranges, quote: quote.map(Box::new) });
    }

    fn touch_thread(&mut self, row: ThreadRow, unread: bool) {
        let mut row = row;
        if let Some(i) = self.threads.iter().position(|t| t.key == row.key) {
            let old = self.threads.remove(i);
            row.unread = old.unread + u32::from(unread);
        } else {
            row.unread = u32::from(unread);
        }
        self.threads.insert(0, row);
    }

    fn apply(&mut self, e: Event) {
        match e {
            Event::NeedPassphrase { error, new } => {
                self.screen = Screen::Unlock;
                self.new_store = new;
                self.unlocking = false;
                self.unlock_error = error;
                self.passphrase.focused = true;
            }
            Event::NeedLink => {
                self.screen = Screen::Link;
                self.ensure_size = true;
            }
            Event::Linked => {
                self.qr = None;
                self.linking = true;
            }
            Event::Relaunch => {
                if let Some(app) = shell::APP.get() {
                    app.relaunch();
                }
            }
            Event::LinkFailed { error } => {
                self.qr = None;
                self.linking = false;
                self.link_failed = Some(error);
            }
            Event::LinkUrl(url) => {
                self.link_failed = None;
                self.qr = qrcode::QrCode::new(url.as_bytes()).ok().map(|code| {
                    let w = code.width();
                    let colors = code.to_colors();
                    (0..w).map(|y| (0..w).map(|x| colors[y * w + x] == qrcode::Color::Dark).collect()).collect()
                });
            }
            Event::Ready { threads } => {
                self.screen = Screen::Main;
                self.ensure_size = true;
                self.threads = threads;
                for t in &mut self.threads {
                    if self.prefs.marked_unread.contains(&t.key) {
                        t.unread = t.unread.max(1);
                    }
                }
                self.qr = None;
                if self.selected.is_none()
                    && let Some(first) = self.threads.first().map(|t| t.key.clone())
                {
                    self.select(&first);
                }
            }
            Event::Threads(threads) => {
                let unread: std::collections::HashMap<_, _> = self.threads.iter().map(|t| (t.key.clone(), t.unread)).collect();
                self.threads = threads;
                for t in &mut self.threads {
                    t.unread = unread.get(&t.key).copied().unwrap_or(0);
                    if self.prefs.marked_unread.contains(&t.key) {
                        t.unread = t.unread.max(1);
                    }
                }
            }
            Event::Synced { threads, touched, incoming_ts, read_up_to, receipts, viewed_once, requests } => {
                for id in viewed_once {
                    self.mark_viewed_once(&id);
                }
                for (thread, accepted) in requests {
                    if accepted {
                        self.chat_sync.entry(thread).or_default().whitelisted = true;
                    }
                }
                // Apply read syncs from our other devices first so unread counts exclude
                // messages already read on the phone.
                let mut marks_changed = false;
                for (thread, ts) in &read_up_to {
                    let mark = self.read_marks.entry(thread.clone()).or_default();
                    if *ts > *mark {
                        *mark = *ts;
                        marks_changed = true;
                    }
                    if self.selected.as_deref() == Some(thread.as_str()) {
                        self.start_expiry(*ts);
                    }
                    self.clear_notified(thread);
                }
                if marks_changed {
                    prefs::save_read_marks(&self.read_marks);
                }
                let prev: HashMap<String, (u32, u64)> = self.threads.iter().map(|t| (t.key.clone(), (t.unread, t.last_ts))).collect();
                let seen_key = (self.focused && !self.locked && !self.settings_open).then(|| self.selected.clone()).flatten();
                self.threads = threads;
                for t in &mut self.threads {
                    let (old_unread, old_last_ts) = prev.get(&t.key).copied().unwrap_or((0, 0));
                    let read_clears_old = read_up_to.get(&t.key).is_some_and(|&rts| rts >= old_last_ts);
                    let base = if read_clears_old { 0 } else { old_unread };
                    let mark = self.read_marks.get(&t.key).copied().unwrap_or(0);
                    let fresh = incoming_ts.get(&t.key).map_or(0, |list| list.iter().filter(|&&ts| ts > mark).count() as u32);
                    if seen_key.as_deref() == Some(t.key.as_str()) {
                        t.unread = 0;
                    } else {
                        t.unread = base + fresh;
                    }
                    if self.prefs.marked_unread.contains(&t.key) {
                        t.unread = t.unread.max(1);
                    }
                    if t.last_mine
                        && let Some(st) = receipts.get(&t.last_ts).and_then(|r| Status::from_rank(*r))
                    {
                        t.last_status.advance(st);
                    }
                }
                if !receipts.is_empty() {
                    if self.outbox.values().any(|o| o.failed.is_none()) {
                        for (&ts, &rank) in &receipts {
                            if let Some(st) = Status::from_rank(rank) {
                                self.early_receipts.entry(ts).or_insert(Status::Sent).advance(st);
                            }
                        }
                    }
                    for m in self.msgs.iter_mut().filter(|m| m.mine) {
                        if let Some(st) = receipts.get(&m.ts).and_then(|r| Status::from_rank(*r)) {
                            m.status.advance(st);
                        }
                    }
                    model::carry_receipts_back(&mut self.msgs);
                }
                if self.selected.is_none() {
                    if let Some(first) = self.threads.first().map(|t| t.key.clone()) {
                        self.select(&first);
                    }
                } else if let Some(sel) = self.selected.clone()
                    && touched.contains(&sel)
                {
                    if self.far_from_bottom {
                        let mark = self.read_marks.get(&sel).copied().unwrap_or(0);
                        let fresh = incoming_ts.get(&sel).map_or(0, |list| list.iter().filter(|&&ts| ts > mark).count() as u32);
                        self.unseen_below += fresh;
                    }
                    self.cmd(Cmd::OpenThread(sel));
                }
            }
            Event::Members { thread, members, labels } => {
                if self.selected.as_deref() == Some(thread.as_str()) {
                    self.name_places = ui::member_colors(members.iter().map(|(aci, _)| aci));
                }
                self.labels.insert(thread.clone(), labels.into_iter().collect());
                self.members.insert(thread, members);
            }
            Event::Aimed { thread, aimed } => {
                if self.selected.as_deref() == Some(thread.as_str()) {
                    model::apply_aimed(&mut self.msgs, &aimed);
                    // A group admin's delete: not kept, only the placeholder shows.
                    if let model::Aimed::AdminDelete { target_ts, target_aci } = &aimed
                        && !self.prefs.keep_deleted
                        && let Some(m) = self.msgs.iter_mut().find(|m| m.ts == *target_ts && m.sender_aci == *target_aci && m.deleted)
                    {
                        m.forget_content();
                    }
                }
            }
            Event::ViewedOnce(id) => self.mark_viewed_once(&id),
            Event::GroupChanged(thread) => {
                self.members.remove(&thread);
                if self.selected.as_deref() == Some(thread.as_str()) {
                    self.cmd(Cmd::Members(thread.clone()));
                    if self.details_open {
                        self.cmd(Cmd::Details(thread));
                    }
                }
            }
            Event::GroupCreated(thread) => {
                self.notice = Some(tr!("群组已创建", "Group created").into());
                self.select(&thread);
            }
            Event::Left(thread) => {
                if let Some(t) = self.threads.iter_mut().find(|t| t.key == thread) {
                    t.left = true;
                }
                self.notice = Some(tr!("已退出群组", "Left the group").into());
            }
            Event::Blocked { thread, blocked } => {
                self.chat_sync.entry(thread).or_default().blocked = blocked;
            }
            Event::Gifs { seq, offset, result } => {
                if seq == self.gifs_seq {
                    self.gifs_loading = false;
                    match result {
                        Ok(list) => {
                            self.gifs_more = list.len() as u32 == gif::PAGE;
                            let fresh: Vec<(String, String)> = list.iter().map(|g| (format!("still:{}", g.id), g.still.clone())).collect();
                            if offset == 0 {
                                self.gif_results = list;
                            } else {
                                self.gif_results.extend(list);
                            }
                            for (key, url) in fresh {
                                if self.gif_asked.insert(key.clone()) {
                                    self.cmd(Cmd::GifFetch { key, url });
                                }
                            }
                        }
                        Err(e) => self.gifs_error = Some(e),
                    }
                }
            }
            Event::GifBytes { key, result } => match result {
                Ok(bytes) => self.gif_landed(&key, bytes),
                Err(e) => {
                    self.gif_asked.remove(&key);
                    if let Some(id) = key.strip_prefix("send:") {
                        self.gif_sending.remove(id);
                        self.notice = Some(trf!("GIF 下载失败：{e}", "Couldn't download the GIF: {e}"));
                    }
                }
            },
            Event::AgentRead { req, msgs } => {
                self.agent_read(req, msgs);
            }
            Event::AgentHits { req, hits } => {
                self.agent_hits(req, hits);
            }
            Event::SearchHits { seq, hits } => {
                if seq == self.search_seq {
                    self.hits = hits;
                    self.hits_query = self.search_asked.clone();
                    self.searching = self.search_due.is_some();
                }
            }
            Event::History { thread, msgs } => {
                if self.selected.as_deref() == Some(thread.as_str()) {
                    // The chat we left: its downloads go (they're cached on disk) unless this one has them too.
                    let keys = |msgs: &[Msg]| -> HashSet<String> { msgs.iter().flat_map(Msg::pictures).map(|a| a.key.clone()).collect() };
                    let mut keep = keys(&msgs);
                    keep.extend(keys(&self.msgs.iter().filter(|m| m.status == Status::Sending).cloned().collect::<Vec<_>>()));
                    for k in keys(&self.msgs).difference(&keep) {
                        self.blobs.remove(k);
                        self.images.remove(k);
                        self.images.remove(&format!("grid:{k}"));
                        // Its GIFs stop looping (and free their slots) and its video frames go.
                        self.gifs.remove(k);
                        self.thumbs.remove(k);
                    }
                    self.undecodable.clear();
                    // Any row before the end changed (older history loaded, sliding window moved
                    // after catch-up, or a message dropped/inserted): lay out the append-only
                    // timeline fresh.
                    let persisted = self.msgs.iter().filter(|m| !matches!(m.status, Status::Sending | Status::Failed(_)));
                    let prefix_changed = !self.msgs.is_empty() && persisted.enumerate().any(|(i, old)| msgs.get(i).is_none_or(|new| new.id != old.id));
                    // Keep sends still in flight.
                    let pending: Vec<Msg> = self.msgs.drain(..).filter(|m| m.status == Status::Sending).collect();
                    self.request_atts(&msgs);
                    if !self.read_marks.contains_key(&thread)
                        && let Some(newest) = msgs.iter().filter(|m| !m.mine).map(|m| m.ts).max()
                    {
                        // First time we see this thread: what came before is old news, no receipts.
                        self.read_marks.insert(thread.clone(), newest);
                        prefs::save_read_marks(&self.read_marks);
                    }
                    if prefix_changed || self.msgs_first_ts.is_some_and(|first| msgs.first().is_some_and(|m| m.ts < first)) {
                        self.timeline_epoch += 1;
                    }
                    self.msgs_first_ts = msgs.first().map(|m| m.ts);
                    self.msgs = msgs;
                    self.msgs.extend(pending);
                    // Sends that failed in this chat stay (with "重试发送") until they go.
                    let mut failed: Vec<Msg> = self.outbox.values().filter(|o| o.thread == thread).filter_map(|o| o.failed.clone()).filter(|m| !self.msgs.iter().any(|x| x.id == m.id)).collect();
                    failed.sort_by_key(|m| m.ts);
                    self.msgs.extend(failed);
                    // Where the unread ones start: the earliest of the last N incoming.
                    if self.unread_at_open > 0 && self.unread_from.is_none() {
                        let n = self.unread_at_open as usize;
                        if let Some(first) = self.msgs.iter().rev().filter(|m| !m.mine && !m.notice).take(n).last() {
                            self.unread_from = Some((first.id.clone(), self.unread_at_open));
                            self.scroll_to_unread = self.jump_to.is_none();
                        }
                    }
                    // What was already read (here or elsewhere) has its timer running.
                    let mark = self.read_marks.get(&thread).copied().unwrap_or(0);
                    self.start_expiry(mark);
                }
            }
            Event::Incoming { thread, msg } => {
                if !msg.mine {
                    self.typing_in.remove(&thread.key);
                }
                let open = self.selected.as_deref() == Some(thread.key.as_str());
                if open && self.far_from_bottom && !msg.mine {
                    self.unseen_below += 1;
                }
                let seen = open && self.focused && !self.locked && !self.settings_open;
                let key = thread.key.clone();
                self.transcribe_for_tend(&key, &msg);
                self.tend_incoming(&key, &msg);
                if !msg.mine && !seen {
                    self.post_notification(&thread, &msg);
                }
                self.touch_thread(thread, !seen && !msg.mine);
                if open && !self.msgs.iter().any(|m| m.id == msg.id) {
                    self.request_atts(std::slice::from_ref(&msg));
                    self.msgs.push(msg);
                }
                if self.selected.is_none() {
                    self.select(&key);
                }
            }
            Event::SendResult { thread, local_id, ts, error, lost } => {
                // Signal counts Note to Self as read once sent.
                let to_self = self.threads.iter().any(|t| t.key == thread && t.is_self);
                if error.is_none() {
                    self.outbox.remove(&local_id);
                    self.agent_send_result(&local_id, ts, None);
                }
                // Receipts that beat this result here (`early_receipts`).
                let early = if error.is_none() { self.early_receipts.remove(&ts) } else { None };
                if !self.outbox.values().any(|o| o.failed.is_none()) {
                    self.early_receipts.clear();
                }
                // The connection dropped: it stays "sending" and goes again by itself, at the
                // same time, a few times.
                if let Some(out) = self.outbox.get_mut(&local_id) {
                    out.ts = Some(ts);
                    out.again_at = None;
                    if lost && let Some(wait) = SEND_AGAIN_AFTER.get(usize::from(out.tries)) {
                        out.tries += 1;
                        out.again_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(*wait));
                        prefs::diag(&format!("send: {ts} goes again in {wait} s (try {} of {})", out.tries + 1, SEND_AGAIN_AFTER.len() + 1));
                        if let Some(m) = self.msgs.iter_mut().find(|m| m.id == local_id) {
                            m.ts = ts;
                        }
                        return;
                    }
                }
                if error.as_deref().is_some_and(model::deauthorized) {
                    self.unlinked = true;
                }
                let error = error.map(|e| {
                    if model::deauthorized(&e) {
                        tr!("这台 Mac 已不再关联，重新关联后才能发送", "This Mac is no longer linked; relink it to send").into()
                    } else if lost {
                        trf!("网络连接中断（{e}）", "The connection dropped ({e})")
                    } else {
                        e
                    }
                });
                if let Some(e) = &error {
                    self.agent_send_result(&local_id, ts, Some(e));
                }
                if let Some(m) = self.msgs.iter_mut().find(|m| m.id == local_id) {
                    m.ts = ts;
                    m.status = match error {
                        None if to_self => Status::Read,
                        None => Status::Sent,
                        Some(e) => Status::Failed(e),
                    };
                    if let Some(st) = early.clone() {
                        m.status.advance(st);
                    }
                    if let Some(out) = self.outbox.get_mut(&local_id) {
                        out.failed = Some(m.clone());
                    }
                    let status = m.status.clone();
                    if let Some(row) = self.threads.iter_mut().find(|t| t.key == thread) {
                        row.last_ts = ts;
                        row.last_status = status;
                    }
                }
                if early.is_some() {
                    model::carry_receipts_back(&mut self.msgs);
                }
            }
            Event::Receipt { status, timestamps } => {
                if self.outbox.values().any(|o| o.failed.is_none()) {
                    for ts in &timestamps {
                        self.early_receipts.entry(*ts).or_insert(Status::Sent).advance(status.clone());
                    }
                }
                for m in self.msgs.iter_mut().filter(|m| m.mine && timestamps.contains(&m.ts)) {
                    m.status.advance(status.clone());
                }
                model::carry_receipts_back(&mut self.msgs);
                for t in self.threads.iter_mut().filter(|t| t.last_mine && timestamps.contains(&t.last_ts)) {
                    t.last_status.advance(status.clone());
                }
            }
            Event::Contacts(contacts) => self.contacts = contacts,
            Event::Found(result) => match result {
                // Only for a lookup still waited on (not one left with Back).
                Ok((key, title)) => {
                    if self.new_chat.as_ref().is_some_and(|n| n.finding) {
                        self.new_chat_open(&key, &title);
                    }
                }
                Err(e) => {
                    if let Some(n) = self.new_chat.as_mut().filter(|n| n.finding) {
                        n.finding = false;
                        n.error = Some(e);
                    }
                }
            },
            Event::Account { device_id, number, aci } => self.account = Account { device_id, number, aci },
            Event::Keychain { saved, error, quiet } => {
                self.keychain_saved = saved;
                if quiet && error.is_none() {
                    return;
                }
                self.settings_note = match error {
                    Some(e) => trf!("钥匙串：{e}", "Keychain: {e}"),
                    None if saved => tr!("已保存到钥匙串", "Saved to the Keychain").into(),
                    None => tr!("钥匙串里没有口令，启动时会要求输入", "No passphrase in the Keychain; sr will ask for it at launch").into(),
                };
            }
            Event::Verified(ok) => {
                if ok {
                    self.locked = false;
                    self.lock_error = None;
                    self.composer.focused = true;
                } else {
                    self.lock_error = Some(tr!("口令不对", "Wrong passphrase").into());
                    self.lock_edit.focused = true;
                }
            }
            Event::Unlinked(r) => match r {
                Ok(()) => {
                    self.settings_note = tr!("已解除关联。退出后本地库会归档，下次启动重新关联。", "Unlinked. The local store is archived when sr quits; link again at the next launch.").into();
                    self.quit_requested = true;
                }
                Err(e) => {
                    self.settings_note = trf!("解除关联失败：{e}", "Couldn't unlink: {e}");
                    self.unlink_failed = true;
                    self.unlink_armed = false;
                    self.relink_armed = false;
                }
            },
            Event::Fetched { key, result } => {
                self.fetching.remove(&key);
                match result {
                    Ok(bytes) => {
                        let visual = self.msgs.iter().flat_map(Msg::pictures).any(|a| a.key == key && a.is_visual());
                        self.undecodable.remove(&key);
                        self.undecodable.remove(&format!("grid:{key}"));
                        let video_att = self.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == key && a.kind == model::AttKind::Video).cloned();
                        if let Some(a) = video_att {
                            self.video_landed(&a, &bytes);
                            return;
                        }
                        let bytes: Arc<[u8]> = bytes.into();
                        // A picture decodes if a row shows it; the viewer, waiting for it, takes it whole.
                        self.store_bytes(key.clone(), bytes.clone(), visual && self.visible.contains(&key));
                        if let (Some(v), Some(cache)) = (&mut self.viewer, &self.image_cache)
                            && v.key == key
                            && v.full.is_none()
                        {
                            v.full = Some(cache.load(bytes.clone()));
                            v.size = model::picture_size(&bytes).or(v.size);
                        }
                        // Asked for words ("转文字"), or a looked-after chat's voice message.
                        if let Some((a, asked)) = self.ai.after_fetch.remove(&key) {
                            self.blobs.entry(key.clone()).or_insert_with(|| bytes.clone());
                            self.transcribe_voice(&a, bytes.clone(), asked);
                        }
                        let voice_att = self.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == key && a.kind == model::AttKind::Voice).cloned();
                        if let Some(a) = voice_att {
                            self.analyze_voice(&a, bytes.clone());
                            self.transcribe_voice(&a, bytes.clone(), false);
                            if self.play_after.as_deref() == Some(key.as_str()) {
                                self.play_after = None;
                                self.start_voice(&a, &bytes);
                            }
                        }
                        if self.open_after.remove(&key)
                            && let Some(a) = self.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == key)
                        {
                            open_bytes(&key, a.name.as_deref(), &a.mime, &bytes);
                        }
                    }
                    Err(e) => {
                        if e.contains("过期") || e.contains("expired") {
                            self.expired.insert(key.clone());
                        }
                        self.failed.insert(key.clone());
                        self.open_after.remove(&key);
                    }
                }
            }
            Event::Reaction { thread, react } => {
                if self.selected.as_deref() == Some(thread.as_str()) {
                    model::apply_reaction(&mut self.msgs, &react);
                }
            }
            Event::Typing { thread, name, aci, started } => {
                if started && self.typing_indicators {
                    self.typing_who.insert(thread.clone(), aci);
                    self.typing_in.insert(thread, (name, std::time::Instant::now() + std::time::Duration::from_secs(15)));
                } else {
                    self.typing_in.remove(&thread);
                }
            }
            Event::ReadUpTo { thread, ts } => {
                if let Some(t) = self.threads.iter_mut().find(|t| t.key == thread)
                    && t.last_ts <= ts
                {
                    t.unread = 0;
                }
                let mark = self.read_marks.entry(thread.clone()).or_default();
                if ts > *mark {
                    *mark = ts;
                    prefs::save_read_marks(&self.read_marks);
                }
                // Read on another device: their timers start too.
                if self.selected.as_deref() == Some(thread.as_str()) {
                    self.start_expiry(ts);
                }
                self.clear_notified(&thread);
            }
            Event::ReceiptIndex(index) => {
                for m in self.msgs.iter_mut().filter(|m| m.mine) {
                    if let Some(st) = index.get(&m.ts).and_then(|r| Status::from_rank(*r)) {
                        m.status.advance(st);
                    }
                }
                model::carry_receipts_back(&mut self.msgs);
                for t in self.threads.iter_mut().filter(|t| t.last_mine) {
                    if let Some(st) = index.get(&t.last_ts).and_then(|r| Status::from_rank(*r)) {
                        t.last_status.advance(st);
                    }
                }
            }
            Event::ChatStates(states, pinned, folders) => {
                self.chat_sync = states;
                self.pinned = pinned;
                if self.folder.is_some_and(|i| i >= folders.len()) {
                    self.folder = None;
                }
                self.folders = folders;
                self.chat_sync_loaded = true;
            }
            Event::MyAvatar(jpeg) => match (jpeg, &self.image_cache) {
                (Some(bytes), Some(cache)) => {
                    self.avatars.insert("me".into(), cache.load_scaled(bytes, AVATAR_PT, 2.0));
                    self.avatars_pending.insert("me".into());
                }
                (None, _) => {
                    self.avatars.remove("me");
                }
                _ => {}
            },
            Event::MyProfile { given, family, about, emoji } => {
                self.my_profile = Some((given, family, about, emoji));
            }
            Event::RequestAnswered { thread, accepted } => {
                if accepted {
                    self.chat_sync.entry(thread).or_default().whitelisted = true;
                }
            }
            Event::Edited { thread, ts, author, body, ranges } => {
                if self.selected.as_deref() == Some(thread.as_str())
                    && let Some(m) = self.msgs.iter_mut().find(|m| m.ts == ts && (m.sender_aci == author || (m.mine && author == self.account.aci)))
                {
                    m.body = body.clone();
                    m.ranges = ranges;
                    m.edited = true;
                }
                if let Some(t) = self.threads.iter_mut().find(|t| t.key == thread && t.last_ts == ts) {
                    t.preview = body.lines().next().unwrap_or_default().to_string();
                }
            }
            Event::Deleted { thread, ts } => {
                let keep = self.prefs.keep_deleted;
                let mut updated_preview = None;
                if self.selected.as_deref() == Some(thread.as_str())
                    && let Some(m) = self.msgs.iter_mut().find(|m| m.ts == ts)
                {
                    m.mark_deleted(keep);
                    updated_preview = Some(m.preview());
                }
                if let Some(t) = self.threads.iter_mut().find(|t| t.key == thread && t.last_ts == ts) {
                    if let Some(p) = updated_preview {
                        t.preview = p;
                    } else if !keep {
                        t.preview = model::deleted_text().into();
                    } else if !t.preview.is_empty() && !t.preview.starts_with("[已删除]") && !t.preview.starts_with("[Deleted]") {
                        t.preview = format!("{}{}", tr!("[已删除] ", "[Deleted] "), t.preview);
                    }
                }
            }
            Event::Details(d) => {
                if self.selected.as_deref() == Some(d.key.as_str()) {
                    self.details = Some(d);
                }
            }
            Event::Stickers { recent, packs } => {
                self.stickers_requested = true;
                // Keep what we sent this session at the front.
                for st in recent {
                    if !self.sticker_recent.contains(&st) && self.sticker_recent.len() < 16 {
                        self.sticker_recent.push(st);
                    }
                }
                self.sticker_packs = packs;
            }
            Event::CallSignal { from, device, call_id, signal, age_ms, their_key, our_key } => {
                // Someone blocked doesn't ring here (their calls get no answer).
                let key = format!("c:{from}");
                if self.is_blocked(&key) || self.account.device_id == 0 {
                    return;
                }
                prefs::diag(&format!("call: got {} from device {device}, {age_ms} ms old", signal.name()));
                // With incoming calls off (Settings > Calls) one doesn't ring here; the chat
                // still gets its line.
                let idle = self.calls.call.as_ref().is_none_or(|c| matches!(c.phase, call::Phase::Ended { .. }));
                if idle && !self.prefs.incoming_calls && matches!(signal, call::Signal::Offer { .. }) {
                    prefs::diag("call: incoming calls are off here");
                    return;
                }
                let (hide_ip, start) = (self.call_hides_ip(&key), self.call_helper());
                let steps = self.calls.received(&from, device, call_id, signal, age_ms, &their_key, &our_key, hide_ip, start);
                self.call_do(steps);
            }
            Event::CallLogged { thread, msg } => {
                // The call's line: in place of the offer's when there is one (same call id),
                // else where its time puts it. Ours; no notification.
                if self.selected.as_deref() == Some(thread.key.as_str()) {
                    match self.msgs.iter().position(|m| m.id == msg.id) {
                        Some(i) => self.msgs[i] = Msg { ts: self.msgs[i].ts, ..msg },
                        None => {
                            let at = self.msgs.iter().rposition(|m| m.ts <= msg.ts).map_or(0, |i| i + 1);
                            if at < self.msgs.len() {
                                self.timeline_epoch += 1;
                            }
                            self.msgs.insert(at, msg);
                        }
                    }
                }
                self.touch_thread(thread, false);
            }
            Event::KeyChanged { thread, msg } | Event::NameChanged { thread, msg } => {
                if self.selected.as_deref() == Some(thread.as_str()) && !self.msgs.iter().any(|m| m.id == msg.id) {
                    self.msgs.push(msg);
                }
            }
            Event::CallRelays(servers) => {
                prefs::diag(&format!("call: {} relay server entries", servers.len()));
                let steps = self.calls.relays(servers);
                self.call_do(steps);
            }
            Event::StickerPack { id, pack } => {
                if let Some(p) = self.sticker_pack.as_mut().filter(|p| p.id == id) {
                    p.failed = pack.is_none() && p.pack.is_none();
                    if pack.is_some() {
                        p.pack = pack;
                    }
                }
            }
            Event::PackInstalled { id, install, ok } => {
                let mut shown = None;
                if let Some(pv) = self.sticker_pack.as_mut().filter(|p| p.id == id) {
                    pv.busy = false;
                    if let Some(p) = pv.pack.as_mut().filter(|_| ok) {
                        p.installed = install;
                        shown = Some(p.clone());
                    }
                }
                if !ok {
                    self.notice = Some(if install { tr!("无法安装表情包", "Sticker pack could not be installed") } else { tr!("无法移除表情包", "Sticker pack could not be removed") }.into());
                    return;
                }
                // The picker's shelf: installed packs first, then ones met in chats.
                let pack = match self.sticker_packs.iter().position(|p| p.id == id) {
                    Some(i) => Some(self.sticker_packs.remove(i)),
                    None => shown.filter(|_| install),
                };
                if let Some(mut pack) = pack {
                    pack.installed = install;
                    let at = self.sticker_packs.iter().take_while(|p| p.installed).count();
                    self.sticker_packs.insert(at, pack);
                }
            }
            Event::StickerImage { key, bytes } => {
                // Kept as it came; the picker decodes the ones it shows (`mount_images`).
                self.undecodable.remove(&key);
                self.sticker_bytes.insert(key, bytes.into());
            }
            Event::NoBadge(key) => {
                self.badges.remove(&key);
            }
            Event::Badge { key, name, dark, light } => {
                if let Some(cache) = &self.image_cache {
                    // Rasterized for the largest place it shows (the details page), at 2×.
                    let badge = ui::Badge { name, dark: cache.svg(dark, 40.0, 2.0), light: cache.svg(light, 40.0, 2.0) };
                    self.badges.insert(key.clone(), badge);
                    self.awaiting_size.insert(format!("badge:{key}"));
                }
            }
            Event::Avatar { key, bytes } => {
                if let Some(cache) = &self.image_cache {
                    self.avatars.insert(key.clone(), cache.load_scaled(bytes, AVATAR_PT, 2.0));
                    self.avatars_pending.insert(key);
                }
            }
            Event::Privacy { read_receipts, typing } => {
                self.read_receipts = read_receipts;
                self.typing_indicators = typing;
            }
            Event::Status(s) => self.status = s,
            Event::Deauthorized => {
                self.unlinked = true;
                self.status.clear();
            }
            Event::Notice(n) => self.notice = Some(n),
        }
    }
}

enum Hit {
    Thread(String),
    Contact(String, String),
}

/// `px` turned `quarter` quarter turns clockwise, as a new image.
fn turned(px: &rune::Pixels, quarter: u8) -> Option<rune::Pixels> {
    let (w, h, rgba) = px.to_rgba()?;
    let (w, h) = (w as usize, h as usize);
    let (nw, nh) = if quarter % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; rgba.len()];
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = match quarter {
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x),
            };
            let (src, dst) = ((y * w + x) * 4, (ny * nw + nx) * 4);
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    let p = rune::Pixels::new();
    p.set(nw as u32, nh as u32, out);
    Some(p)
}

/// Spoilers are written in the composer as this colour (a field has no spoiler mark), and
/// monospace as this one (the field's code font has no Chinese, so a code mark would blank it).
pub const SPOILER_INK: &str = "#8e8e93";
pub const MONO_INK: &str = "#d9822b";

/// The composer's styles and mentions (byte ranges, within the first `len` bytes).
fn composer_ranges(edit: &TextEdit, len: usize) -> (Vec<(usize, usize, model::RangeKind)>, Vec<(usize, usize, String)>) {
    use model::RangeKind as K;
    let mut styles = Vec::new();
    let mut mentions = Vec::new();
    for m in edit.marks() {
        let (s, e) = (m.start.min(len), m.end.min(len));
        if e <= s {
            continue;
        }
        match &m.mark {
            rune::Mark::Bold => styles.push((s, e, K::Bold)),
            rune::Mark::Italic => styles.push((s, e, K::Italic)),
            rune::Mark::Strike => styles.push((s, e, K::Strike)),
            rune::Mark::Code => styles.push((s, e, K::Mono)),
            rune::Mark::Color(c) if c.eq_ignore_ascii_case(SPOILER_INK) => styles.push((s, e, K::Spoiler)),
            rune::Mark::Color(c) if c.eq_ignore_ascii_case(MONO_INK) => styles.push((s, e, K::Mono)),
            rune::Mark::Pill(aci) if m.end <= len => mentions.push((m.start, m.end, aci.clone())),
            _ => {}
        }
    }
    (styles, mentions)
}

/// A message's words back in the composer, as they were written: styles as the composer
/// marks them (monospace and spoiler as their inks) and mentions as pills.
pub fn composer_from(body: &str, ranges: &[model::TextRange]) -> TextEdit {
    use model::RangeKind as K;
    let mut edit = composer_edit(body);
    let marks = ranges
        .iter()
        .filter(|r| r.start < r.end && r.end <= body.len() && body.is_char_boundary(r.start) && body.is_char_boundary(r.end))
        .filter_map(|r| {
            let mark = match r.kind {
                K::Bold => rune::Mark::Bold,
                K::Italic => rune::Mark::Italic,
                K::Strike => rune::Mark::Strike,
                K::Mono => rune::Mark::Color(MONO_INK.into()),
                K::Spoiler => rune::Mark::Color(SPOILER_INK.into()),
                K::Mention => rune::Mark::Pill(r.mention.clone()?),
            };
            Some(rune::MarkRange::new(r.start..r.end, mark))
        })
        .collect();
    edit.set_marks(marks);
    edit
}

/// The composer's styles and mentions as a message shows them.
fn shown_ranges(styles: &[(usize, usize, model::RangeKind)], mentions: &[(usize, usize, String)]) -> Vec<model::TextRange> {
    let mut shown: Vec<model::TextRange> = styles.iter().map(|(s, e, k)| model::TextRange { start: *s, end: *e, kind: *k, mention: None }).collect();
    shown.extend(mentions.iter().map(|(s, e, aci)| model::TextRange { start: *s, end: *e, kind: model::RangeKind::Mention, mention: Some(aci.clone()) }));
    shown
}

/// The same styles and mentions, in whatever order.
fn same_ranges(a: &[model::TextRange], b: &[model::TextRange]) -> bool {
    let key = |r: &model::TextRange| (r.start, r.end, format!("{:?}", r.kind), r.mention.clone());
    let mut a: Vec<_> = a.iter().map(key).collect();
    let mut b: Vec<_> = b.iter().map(key).collect();
    a.sort();
    b.sort();
    a == b
}

/// The composer's text model: rich, with the marks Signal can send (⌘B, ⌘I, and the app's
/// chords for strikethrough, monospace and spoiler), and pills for @mentions. No lists,
/// headings or quotes: Signal can't send them.
pub fn composer_edit(text: impl Into<String>) -> TextEdit {
    TextEdit::new(text)
        .rich()
        .allow_marks([rune::Mark::Bold, rune::Mark::Italic, rune::Mark::Strike, rune::Mark::Code])
        .allow_color(true)
        .allow_blocks([rune::Block::Paragraph])
}

/// A snapshot fixture file in the crate, found at run time (`cargo` sets the manifest dir;
/// otherwise from the repo root), so no build path ends up in the binary.
fn fixture(rel: &str) -> std::path::PathBuf {
    let base = std::env::var_os("CARGO_MANIFEST_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("crates/sr-app"));
    base.join(rel)
}

/// Signal Desktop's keyboard shortcuts.
fn app_key(s: &mut State, key: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if s.screen != Screen::Main || s.locked {
        return false;
    }
    let m = key.mods;
    // ⌥⌘↑/↓ (and ⌃Tab / ⌃⇧Tab): previous / next chat; with ⇧: previous / next unread chat.
    let step = match key.key {
        rune::Key::Up if m.cmd && m.alt => Some(-1),
        rune::Key::Down if m.cmd && m.alt => Some(1),
        rune::Key::Tab if m.ctrl => Some(if m.shift { -1 } else { 1 }),
        _ => None,
    };
    if let Some(by) = step {
        let unread_only = m.shift && key.key != rune::Key::Tab;
        s.step_chat(by, unread_only);
        return true;
    }
    if key.key == rune::Key::Escape {
        if s.react_to.is_some() {
            s.close_picker();
            return true;
        }
        if std::mem::take(&mut s.mic_needed) || std::mem::take(&mut s.camera_needed) || std::mem::take(&mut s.call_device_menu) || s.device_select.take().is_some() || std::mem::take(&mut s.agent_pick) || std::mem::take(&mut s.relink_ask) || s.sticker_pack.as_mut().is_some_and(|p| std::mem::take(&mut p.confirm_remove)) || s.sticker_pack.take().is_some() {
            return true;
        }
        if s.chat_menu.take().is_some() || s.confirm_block.take().is_some() || s.msg_menu.take().is_some() || s.member_card.take().is_some() || s.confirm_delete_msg.take().is_some() || s.selecting.take().is_some() || s.info.take().is_some() || s.confirm_delete_chat.take().is_some() {
            return true;
        }
        if s.new_chat.is_some() {
            s.new_chat_back();
            return true;
        }
        if s.details_open {
            s.details_open = false;
            return true;
        }
        if s.tend_open && !s.settings_open {
            s.tend_open = false;
            return true;
        }
        if s.settings_open {
            s.settings_open = false;
            return true;
        }
        return false;
    }
    let Some(c) = key.edit_command() else { return false };
    // ⌃⌘S: the chat list, as macOS apps toggle a sidebar.
    if c == 's' && m.ctrl {
        s.settings_open = false;
        s.toggle_list();
        return true;
    }
    match (c, m.shift) {
        // ⌘F search; ⌘⇧F search this chat; ⌘N new chat.
        ('f', false) => {
            s.settings_open = false;
            s.new_chat = None;
            s.show_list();
            s.search.focused = true;
        }
        ('n', false) => s.open_new_chat(),
        ('f', true) => s.search_chat(),
        // ⌘⇧J emoji, ⌘⇧G stickers (the picker).
        ('j', true) | ('g', true) => {
            let tab = if c == 'j' { PickerTab::Emoji } else { PickerTab::Sticker };
            if !s.emoji_open {
                s.toggle_picker();
            }
            s.picker_tab(tab);
        }
        // ⌘U attach a file.
        ('u', false) => {
            let options = rune::FileDialogOptions { title: tr!("选择要发送的文件", "Choose files to send").into(), ..Default::default() };
            tx.open_files(options, |s: &mut State, result, _tx| {
                if let Ok(Some(paths)) = result {
                    s.stage(&paths);
                }
            });
        }
        // ⌘, settings.
        (',', false) => {
            s.settings_open = !s.settings_open;
            s.settings_menu = true;
        }
        // ⌘1–⌘9: the nth chat in the list.
        (d @ '1'..='9', false) => {
            let n = d as usize - '1' as usize;
            let keys: Vec<String> = ui::list_keys(s);
            if let Some(k) = keys.get(n) {
                let k = k.clone();
                s.select(&k);
            }
        }
        _ => return false,
    }
    true
}

fn ui_items_first(s: &State) -> Option<Hit> {
    ui::first_search_hit(s).map(|(key, title, contact)| if contact { Hit::Contact(key, title) } else { Hit::Thread(key) })
}

fn setup(s: &mut State, waker: Waker) {
    i18n::name_runes_words();
    // Headless snapshots (`--snap --scene demo`) use fixture data and never touch the store.
    s.image_cache = Some(rune::ImageCache::new(waker.clone()));
    s.waker = Some(waker.clone());
    s.calls.video.set_waker(waker.clone());
    if rune::tooling::headless_run().is_none() {
        // The app's own leftovers from its last run: decrypted media, pasted pictures. Only the
        // app: a headless run (snapshots, the release checks) shares the temporary folder with
        // a running sr, and would take a picture pasted there but not yet sent.
        voice::clear_temp();
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("sr-paste"));
    }
    if rune::tooling::headless_run().is_some() {
        // The app icon (scripts/bundle.sh snapshots the `icon` scene at 512 pt × 2).
        if s.icon_mode
            && let Some(cache) = &s.image_cache
        {
            let img = cache.svg(include_bytes!("../assets/icon.svg").to_vec(), 512.0, 2.0);
            // The snapshot is one frame: rasterize it first.
            let _ = img.wait();
            s.images.insert("app-icon".into(), img);
        }
        // Snapshot fixtures: staged pictures get their thumbnails; videos their first frames.
        let staged = std::mem::take(&mut s.staged);
        s.stage(&staged);
        let stills: Vec<String> = s.gif_results.iter().map(|g| format!("gifstill:{}", g.id)).collect();
        if !stills.is_empty() {
            let photo: Arc<[u8]> = std::fs::read(fixture("assets/demo-photo.png")).unwrap_or_default().into();
            for key in stills {
                s.store_bytes(key, photo.clone(), true);
            }
        }
        let videos: Vec<(String, std::path::PathBuf)> = s.msgs.iter().flat_map(|m| m.atts.iter()).filter(|a| a.kind == model::AttKind::Video).filter_map(|a| a.local.clone().map(|p| (a.key.clone(), p))).collect();
        for (key, path) in videos {
            s.start_thumb(&key, &path);
            if let Some(t) = s.thumbs.get(&key) {
                t.wait();
            }
        }
        // Snapshot fixtures: a photo for the viewer scenes.
        if let Some(cache) = &s.image_cache
            && s.viewer.is_some()
        {
            let img = cache.load(include_bytes!("../assets/demo-photo.png").to_vec());
            s.images.insert("demo-photo".into(), img);
        }
        // Snapshot fixtures: a donor badge on Alice, in the list and on her faces.
        if let Some(cache) = &s.image_cache
            && s.threads.iter().any(|t| t.key == "c:a")
        {
            let img = cache.load(include_bytes!("../assets/demo-badge.png").to_vec());
            let badge = ui::Badge { name: "示例徽章".into(), dark: img.clone(), light: img };
            s.badges.insert("c:a".into(), badge.clone());
            s.badges.insert("c:aci-Alice Wang".into(), badge);
        }
        return;
    }
    s.disk = cache::Cache::open();
    if let Some(json) = s.disk.as_ref().and_then(|d| d.get("drafts")) {
        s.drafts = serde_json::from_slice(&json).unwrap_or_default();
    }
    s.agent.load(s.disk.as_ref());
    s.agent_listen();
    s.backend = Some(backend::start(waker, s.prefs.app_lock));
    s.cmd(Cmd::LoadProfile);
    s.update_next = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
    if s.prefs.menubar_icon {
        s.tray = shell::tray();
    }
}

/// Closing the window: stay in the menu bar (and keep receiving), or quit.
fn close_request(s: &mut State, tx: &mut Tx) -> rune::CloseResponse {
    if !s.prefs.close_to_menubar {
        tx.quit();
    }
    rune::CloseResponse::Close
}

fn lock_after(s: &State) -> std::time::Duration {
    std::time::Duration::from_secs(u64::from(s.prefs.lock_after_min) * 60)
}

/// App lock: remember when the window lost focus; lock if it was away long enough. GIFs
/// play only while the window has focus.
fn on_focus(s: &mut State, focused: bool, tx: &mut Tx) {
    s.focused = focused;
    s.sync_gifs();
    if focused
        && !s.locked
        && let Some(key) = s.selected.clone()
    {
        if let Some(t) = s.threads.iter_mut().find(|t| t.key == key) {
            t.unread = 0;
        }
        s.clear_notified(&key);
        s.sync_badge();
    }
    if !s.prefs.app_lock || s.screen != Screen::Main {
        return;
    }
    if focused {
        if s.blurred_at.take().is_some_and(|t| t.elapsed() >= lock_after(s)) {
            s.lock_now();
        }
    } else {
        s.blurred_at = Some(std::time::Instant::now());
        tx.wake_after(lock_after(s));
    }
}

/// The README's picture (`readme` scene): back to the hiking group after a while, its unread
/// messages summed up by AI above them, a voice note in words, the chat looked after by Claude
/// Code (which has a reply waiting in the Agent chat), a shared photo with reactions; the list
/// with a video call's line. Sample words in English in either language; the app's own words
/// (and the summary, which follows the app's language) follow it.
fn demo_readme(s: &mut State) {
    demo(s);
    s.replying = None;
    s.composer = composer_edit("");
    let now = model::now_millis();
    let min = 60_000;
    let row = |key: &str, title: &str, members: Option<u32>, ago: u64, preview: &str, mine: bool, status: Status, unread: u32| ThreadRow {
        key: key.into(),
        title: title.into(),
        is_group: members.is_some(),
        is_self: key == "c:me",
        subtitle: match members {
            Some(n) => trf!("{n} 位成员", "{n} members"),
            None if key == "c:me" => tr!("官方聊天号", "Official chat").into(),
            None => String::new(),
        },
        last_ts: now - ago,
        preview: preview.into(),
        last_mine: mine,
        last_status: status,
        unread,
        left: false,
    };
    s.threads = vec![
        row("g:1", "Weekend Hikers", Some(6), 3 * min, "Carol: What time do we meet on Saturday?", false, Status::Received, 0),
        row("c:a", "Alice Wang", None, 12 * min, "Bringing the trail map 🧭", false, Status::Received, 2),
        row("c:b", "Bob", None, 48 * min, tr!("拨出视频通话", "Outgoing video call"), false, Status::Received, 0),
        row("c:me", tr!("备忘录", "Note to Self"), None, 95 * min, "Packing list: water, headlamp, snacks", true, Status::Read, 0),
        row("g:2", "Climbing Gym", Some(14), 5 * 60 * min, "Carol: Tuesday 7 pm works for me", false, Status::Received, 0),
        row("c:c", "Carol Diaz", None, 26 * 60 * min, "Thanks for the photos!", false, Status::Received, 0),
    ];
    s.selected = Some("g:1".into());
    // Looked after by Claude Code, which has a reply waiting (the Agent chat, first in the list).
    s.prefs.agent_on = true;
    s.prefs.tended.insert("g:1".into(), tend::Tend { on: true, engine: tend::Engine::ClaudeCode, note: "Answer questions about Saturday's hike (time, place, what to bring). If unsure, don't reply; tell me.".into(), auto_send: false, tier: tend::Tier::Affordable, trigger: tend::Trigger::Mentioned, gap_min: 0 });
    demo_agent(s);
    let msg = |id: &str, ago: u64, sender: &str, body: &str, status: Status| {
        let mine = sender == "me";
        Msg {
            id: id.into(),
            ts: now - ago,
            sender: if mine { tr!("我", "Me").into() } else { sender.into() },
            sender_aci: if mine { "me".into() } else { format!("aci-{sender}") },
            mine,
            body: body.into(),
            atts: Vec::new(),
            quote: None,
            preview: None,
            reactions: Vec::new(),
            status,
            expire_secs: 0,
            notice: false,
            ranges: Vec::new(),
            edited: false,
            deleted: false,
            extra: model::Extra::None,
        }
    };
    s.disk = cache::Cache::scratch();
    let att = |key: &str, file: &str, size: usize, dims: Option<(u32, u32)>, kind: model::AttKind| {
        let mut a = Att::from_path(std::path::Path::new(file), size);
        a.key = key.into();
        a.local = None;
        a.dims = dims;
        a.pointer = Some(Default::default());
        a.kind = kind;
        a
    };
    let react = |emoji: &str, who: &str| model::Reaction { emoji: emoji.into(), reactor_aci: format!("aci-{who}"), reactor: who.into() };

    let photo_png = demo_art::sunrise(640, 330);
    if let Some(disk) = &s.disk {
        disk.put("readme-photo", &photo_png);
    }
    let mut photo = msg("r1", 40 * min, "Bob", "Last year's view from the top 🏔️", Status::Received);
    photo.atts = vec![att("readme-photo", "/demo/summit.png", photo_png.len(), Some((640, 330)), model::AttKind::Image)];
    photo.reactions = vec![react("❤️", "Alice Wang"), react("❤️", "Carol"), react("🔥", "Carol")];

    let mut voice = msg("r2", 20 * min, "Alice Wang", "", Status::Received);
    voice.atts = vec![att("readme-voice", "/demo/voice.m4a", 48_000, None, model::AttKind::Voice)];
    s.voice.insert("readme-voice".into(), voice::VoiceInfo { bars: demo_art::voice_bars(voice::BARS), duration: 14.0 });
    s.ai.texts.insert("readme-voice".into(), "I'm running ten minutes late. Start without me and I'll catch up at the first viewpoint.".into());

    let question = msg("r3", 3 * min, "Carol", "What time do we meet on Saturday?", Status::Received);
    s.msgs = vec![photo, voice, question];

    // Away a while: the three are unread, summed up above them.
    s.unread_from = Some(("r1".into(), 3));
    s.scroll_to_unread = true;
    let points = vec![
        ai::Point { text: tr!("Bob 分享了去年在山顶拍的日出。", "Bob shared last year's sunrise from the top.").into(), msg: Some("r1".into()) },
        ai::Point { text: tr!("Alice 会晚十分钟，在第一个观景台追上。", "Alice is ten minutes late and will catch up at the first viewpoint.").into(), msg: Some("r2".into()) },
        ai::Point { text: tr!("Carol 问周六几点集合。", "Carol asks what time you meet on Saturday.").into(), msg: Some("r3".into()) },
    ];
    s.ai.summary = Some(ai::Summary { thread: "g:1".into(), state: ai::SummaryState::Done(points), by: tr!("本机", "This Mac").into(), open: true });
}

/// Fictional data for headless layout checks.
/// Bob's chat for the call scenes: a few words, then his calls' lines (English samples; the
/// lines are the app's own words).
fn demo_call_chat(s: &mut State) {
    let now = model::now_millis();
    let at = |mins: u64| now - mins * 60_000;
    let msg = |id: &str, mine: bool, ts: u64, body: &str, extra: model::Extra| Msg { id: id.into(), ts, sender: if mine { "Me".into() } else { "Bob".into() }, sender_aci: if mine { s.account.aci.clone() } else { "b".into() }, mine, body: body.into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 0, notice: !matches!(extra, model::Extra::None), ranges: Vec::new(), edited: false, deleted: false, extra };
    use model::{Extra, NoticeKind as N};
    s.msgs = vec![
        msg("b1", false, at(95), "Free for a quick call about Saturday?", Extra::None),
        msg("b2", true, at(94), "Sure, calling you now", Extra::None),
        msg("call-1", false, at(93), tr!("拨出语音通话", "Outgoing voice call"), Extra::Notice(N::CallOut)),
        msg("call-2", false, at(40), tr!("未接语音来电", "Missed voice call"), Extra::Notice(N::MissedCall)),
        msg("call-3", false, at(12), tr!("未接语音通话", "Unanswered voice call"), Extra::Notice(N::CallOut)),
        msg("b3", false, at(5), "Sorry, was driving. Call me back?", Extra::None),
    ];
}

/// Microphones and speakers for the call scenes (sample names).
/// What Claude Code did in the demo's chats (the `agent` scene).
fn demo_agent(s: &mut State) {
    use agent::{SendState, What};
    let min = 60_000;
    let now = model::now_millis();
    let at = |ago: u64| now - ago * min;
    let e = |id: u64, ago: u64, what: What| agent::Entry { id, at: at(ago), client: "Claude Code".into(), what };
    s.agent.log = vec![
        e(1, 30, What::Connected),
        e(2, 29, What::Listed),
        e(3, 28, What::Read { chat: "g:1".into(), title: "Weekend Hikers".into(), count: 40 }),
        e(4, 27, What::Searched { query: "trail map".into(), hits: 3 }),
        e(5, 25, What::Send { chat: "c:a".into(), title: "Alice Wang".into(), text: "8:00 at the north gate. Bring water, the trail has no shop.".into(), state: SendState::Sent { auto: false, ts: at(25) }, tended: false, run: None }),
        e(6, 20, What::Tended { chat: "g:1".into(), title: "Weekend Hikers".into(), new: 2, sent: 0, secs: 18, said: "No reply needed: they were only confirming the time.".into(), error: None, seen: vec!["[2026-12-01 10:02] Chen: So 8:00 at the north gate then?".into(), "[2026-12-01 10:03] Bob: Yes, 8:00".into()], note: "Answer questions about Saturday's hike. If unsure, don't reply.".into(), model: "haiku".into(), running: false }),
        e(7, 12, What::Tended { chat: "g:1".into(), title: "Weekend Hikers".into(), new: 1, sent: 0, secs: 3, said: String::new(), error: Some("Not logged in · Please run /login".into()), seen: vec!["[2026-12-01 10:10] Dana: Can anyone pick me up?".into()], note: String::new(), model: "haiku".into(), running: false }),
        e(9, 3, What::Tended { chat: "g:1".into(), title: "Weekend Hikers".into(), new: 2, sent: 1, secs: 14, said: "Chen asked about the meeting time; I answered from the plan in the chat.".into(), error: None, seen: vec!["[2026-12-01 10:40] Chen: @Me what time do we meet on Saturday?".into(), "[2026-12-01 10:40] Chen: and do we need to bring lunch?".into()], note: "Answer questions about Saturday's hike (time, place, what to bring). If unsure, don't reply; tell me.".into(), model: "haiku".into(), running: false }),
        e(8, 2, What::Send { chat: "g:1".into(), title: "Weekend Hikers".into(), text: "8:00 at the north gate. Bring water, the trail has no shop.".into(), state: SendState::Waiting, tended: true, run: Some(9) }),
    ];
    s.agent.connected.insert("Claude Code".into(), 1);
}

fn demo_devices() -> call::Devices {
    let d = |id: &str, name: &str| call::Device { id: id.into(), name: name.into() };
    call::Devices {
        inputs: vec![d("mic-mac", "MacBook Pro Microphone"), d("mic-pods", "AirPods Pro")],
        outputs: vec![d("spk-mac", "MacBook Pro Speakers"), d("spk-pods", "AirPods Pro"), d("spk-ext", "External Headphones")],
        cameras: vec![d("cam-mac", "MacBook Pro Camera"), d("cam-desk", "Desk View Camera")],
        input: Some("mic-pods".into()),
        output: Some("spk-pods".into()),
        camera: Some("cam-mac".into()),
        default_input: Some("mic-mac".into()),
        default_output: Some("spk-mac".into()),
        default_camera: Some("cam-mac".into()),
    }
}

fn demo(s: &mut State) {
    // The demo group's six members; in ACI order Bob is the fourth (Signal's orange-red).
    s.members.insert("g:1".into(), ["aci-A1", "aci-A2", "aci-Alice Wang", "aci-Bob", "aci-Carol", "me"].iter().map(|aci| (aci.to_string(), aci.to_string())).collect());
    s.name_places = ui::member_colors(s.members["g:1"].iter().map(|(aci, _)| aci));
    s.labels.insert("g:1".into(), [("aci-Bob".to_string(), "🥾 Trail lead".to_string())].into_iter().collect());
    let now = model::now_millis();
    let min = 60_000;
    let row = |key: &str, title: &str, is_group: bool, is_self: bool, ago: u64, preview: &str, mine: bool, status: Status, unread: u32| ThreadRow {
        key: key.into(),
        title: title.into(),
        is_group,
        is_self,
        subtitle: if is_self { tr!("官方聊天号", "Official chat").into() } else if is_group { tr!("6 位成员", "6 members").into() } else { String::new() },
        last_ts: now - ago,
        preview: preview.into(),
        last_mine: mine,
        last_status: status,
        unread,
        left: false,
    };
    s.screen = Screen::Main;
    s.status = tr!("在线 · 已同步", "Online · synced").into();
    s.threads = vec![
        row("c:a", "Alice Wang", false, false, 43 * min, "Dinner tonight?", false, Status::Received, 2),
        row("c:me", tr!("备忘录", "Note to Self"), false, true, 90 * min, "Hello from Rune 🎉", true, Status::Read, 0),
        row("g:1", "Weekend Hikers", true, false, 5 * 60 * min, "Too long, I gave up last time", true, Status::Delivered, 0),
        row("c:b", "Bob", false, false, 3 * 24 * 60 * min, "OK", false, Status::Received, 0),
    ];
    s.selected = Some("g:1".into());
    let msg = |i: u32, ago: u64, sender: &str, mine: bool, body: &str, status: Status| Msg {
        id: format!("m{i}"),
        ts: now - ago,
        sender: sender.into(),
        sender_aci: if mine { "me".into() } else { format!("aci-{sender}") },
        mine,
        body: body.into(),
        atts: Vec::new(),
        quote: None,
        preview: None,
        reactions: Vec::new(),
        status,
        expire_secs: 0,
        notice: false,
        ranges: Vec::new(),
        edited: false,
        deleted: false, extra: model::Extra::None,
    };
    s.msgs = vec![
        msg(1, 26 * 60 * min, "Alice Wang", false, "Hiking on Saturday? The forecast says sunny ☀️", Status::Received),
        msg(2, 26 * 60 * min - min, "Alice Wang", false, "Meet at the subway station at 8", Status::Received),
        msg(3, 25 * 60 * min, tr!("我", "Me"), true, "Sure, I'll bring water and snacks", Status::Read),
        msg(4, 6 * 60 * min, "Bob", false, "I might be half an hour late, go ahead without me. The route is here: https://example.com/route/very/long/link/that/should/wrap", Status::Received),
        msg(5, 5 * 60 * min, tr!("我", "Me"), true, "Too long, I gave up last time", Status::Delivered),
        msg(6, 2 * min, tr!("我", "Me"), true, "On its way", Status::Sending),
        msg(7, min, tr!("我", "Me"), true, "Sent", Status::Sent),
        msg(8, min / 2, tr!("我", "Me"), true, "😅", Status::Read),
        msg(9, min / 3, "Bob", false, "😀👍", Status::Received),
    ];
    let mut sticker = Att::from_path(std::path::Path::new("/demo/sticker.webp"), 30_000);
    sticker.kind = model::AttKind::Sticker;
    let photo = Att { dims: Some((1600, 1200)), ..Att::from_path(std::path::Path::new("/demo/photo.jpg"), 820_000) };
    let file = Att::from_path(std::path::Path::new("/demo/Itinerary.pdf"), 245_000);
    let voice = Att { kind: model::AttKind::Voice, ..Att::from_path(std::path::Path::new("/demo/voice.m4a"), 48_000) };
    let with = |i: u32, mine: bool, sender: &str, body: &str, atts: Vec<Att>| Msg {
        id: format!("a{i}"),
        ts: now - 30 * 60 * min + u64::from(i) * min,
        sender: sender.into(),
        sender_aci: String::new(),
        mine,
        body: body.into(),
        atts,
        quote: None,
        preview: None,
        reactions: Vec::new(),
        status: if mine { Status::Delivered } else { Status::Received },
        expire_secs: 0,
        notice: false,
        ranges: Vec::new(),
        edited: false,
        deleted: false, extra: model::Extra::None,
    };
    s.msgs.extend([
        with(1, false, "Alice Wang", "", vec![sticker]),
        with(2, false, "Bob", "View from the top", vec![photo]),
        with(3, true, tr!("我", "Me"), "", vec![file]),
        with(4, false, "Alice Wang", "", vec![voice]),
        with(5, true, tr!("我", "Me"), "", vec![Att { kind: model::AttKind::Voice, ..Att::from_path(std::path::Path::new("/demo/voice.m4a"), 48_000) }]),
    ]);
    s.msgs.sort_by_key(|m| m.ts);
    s.voice.insert(
        "local:/demo/voice.m4a".into(),
        voice::VoiceInfo { bars: (0..voice::BARS).map(|i| (((i * 37) % 11) as f32 / 10.0).max(0.15)).collect(), duration: 6.0 },
    );
    s.account.aci = "me".into();
    if let Some(m) = s.msgs.iter_mut().find(|m| m.id == "m3") {
        m.reactions = vec![
            model::Reaction { emoji: "👍".into(), reactor_aci: "a".into(), reactor: "Alice Wang".into() },
            model::Reaction { emoji: "👍".into(), reactor_aci: "b".into(), reactor: "Bob".into() },
            model::Reaction { emoji: "❤️".into(), reactor_aci: "me".into(), reactor: tr!("我", "Me").into() },
        ];
    }
    if let Some(m) = s.msgs.iter_mut().find(|m| m.id == "m5") {
        m.quote = Some(model::Quote { target_ts: 0, target_aci: String::new(), author: "Bob".into(), text: "I might be half an hour late, go ahead without me".into(), label: false, thumb: None });
    }
    if let Some(m) = s.msgs.iter_mut().find(|m| m.id == "m3") {
        m.quote = Some(model::Quote { target_ts: 0, target_aci: "me".into(), author: tr!("您", "You").into(), text: tr!("图片", "Photo").into(), label: true, thumb: None });
    }
    if let Some(m) = s.msgs.iter_mut().find(|m| m.id == "m4") {
        m.preview = Some(model::LinkPreview {
            url: "https://www.example.com/route/very/long/link".into(),
            title: "Saturday hike: the North Ridge loop (about 14 km)".into(),
            description: "900 m of climbing, about 6 hours. Start before 8 am, bring plenty of water, and a warm layer for the windy top.".into(),
            image: None,
        });
    }
    s.replying = s.msgs.iter().find(|m| m.id == "m4").cloned();
    s.emoji_open = false;
    s.composer = composer_edit("See you at 8");
    // Snapshots in a theme: SR_LOOK=<id>, SR_ACCENT=#rrggbb, SR_MODE=light|dark.
    match std::env::var("SR_MODE").as_deref() {
        Ok("light") => s.prefs.theme = prefs::Theme::Light,
        Ok("dark") => s.prefs.theme = prefs::Theme::Dark,
        _ => {}
    }
    if let Ok(look) = std::env::var("SR_LOOK") {
        s.prefs.look = look;
    }
    if let Ok(accent) = std::env::var("SR_ACCENT") {
        s.prefs.accent = Some(accent);
    }
}

fn poll(s: &mut State, _now: f64, tx: &mut Tx) -> bool {
    if s.quit_requested {
        tx.quit();
        return false;
    }
    if std::mem::take(&mut s.ensure_size) {
        let (w, h) = s.window_size.get();
        if w < MIN_SIZE.0 || h < MIN_SIZE.1 {
            tx.resize_window((1100.0, 760.0));
            tx.center_window();
        }
    }
    if !s.frame_saved && rune::tooling::headless_run().is_none() {
        s.frame_saved = rune_mac::remember_frame("main");
    }
    let mut clicked = false;
    if let Some(key) = shell::take_clicked() {
        s.settings_open = false;
        s.select(&key);
        clicked = true;
    }
    let mut voice_changed = false;
    while let Ok((key, info)) = s.voice_rx.try_recv() {
        if let Some(info) = info {
            s.voice.insert(key, info);
            voice_changed = true;
        }
    }
    if let Some(key) = s.playing.clone() {
        match s.players.get(&key).map(|p| p.state()) {
            Some(rune::PlayerState::Ended) => {
                s.playing = None;
                s.play_next_voice(&key);
            }
            Some(rune::PlayerState::Failed(_)) | None => {
                s.playing = None;
            }
            _ => tx.wake_after(std::time::Duration::from_millis(50)),
        }
        voice_changed = true;
    }
    s.mark_read_if_seen();
    let mut preview_changed = false;
    if s.sticker_preview.is_none()
        && let Some((st, since)) = &s.sticker_press
    {
        if since.elapsed() >= ui::STICKER_HOLD {
            s.sticker_preview = Some(st.clone());
            preview_changed = true;
        } else {
            tx.wake_after(ui::STICKER_HOLD.saturating_sub(since.elapsed()));
        }
    }
    let now = std::time::Instant::now();
    let before = s.typing_in.len();
    s.typing_in.retain(|_, (_, until)| *until > now);
    let mut typing_changed = s.typing_in.len() != before;
    if !s.typing_in.is_empty() {
        tx.wake_after(std::time::Duration::from_secs(1));
    }
    if s.typing_out.is_some() {
        if s.last_keystroke.is_some_and(|k| k.elapsed() >= std::time::Duration::from_secs(5)) {
            s.stop_typing();
            typing_changed = true;
        } else {
            tx.wake_after(std::time::Duration::from_secs(1));
        }
    }
    if s.prefs.app_lock && !s.locked && s.blurred_at.is_some_and(|t| t.elapsed() >= lock_after(s)) {
        s.lock_now();
        return true;
    }
    // A line of what memory holds, a minute in and then every ten (when there are frames).
    if s.mem_log_at <= std::time::Instant::now() && rune::tooling::headless_run().is_none() {
        s.mem_log_at = std::time::Instant::now() + std::time::Duration::from_secs(600);
        prefs::diag(&s.memory().line());
    }
    // Cells built last frame decode now, a dozen a frame (the media grid reads each from the
    // disk cache); the message list asks in `rows_visible`.
    if s.decode_mounted() {
        tx.wake_after(std::time::Duration::from_millis(8));
    }
    s.release_picker();
    let mut changed_view = false;
    // An image that finished decoding gives its row a real size.
    // Avatars draw once decoded: rebuild the view when one lands.
    let decoded: Vec<String> = s.avatars_pending.iter().filter(|k| s.avatars.get(*k).is_some_and(|i| i.is_ready())).cloned().collect();
    let avatar_landed = !decoded.is_empty();
    for k in decoded {
        s.avatars_pending.remove(&k);
    }
    if !s.avatars_pending.is_empty() {
        tx.wake_after(std::time::Duration::from_millis(100));
    }
    let ready: Vec<String> = s
        .awaiting_size
        .iter()
        .filter(|k| match k.strip_prefix("badge:") {
            Some(key) => s.badges.get(key).is_some_and(|b| b.dark.is_ready() && b.light.is_ready()),
            None => s.images.get(*k).is_some_and(|i| i.is_ready()),
        })
        .cloned()
        .collect();
    // Drop ones that failed to decode; poll again while some are still decoding.
    s.awaiting_size.retain(|k| match k.strip_prefix("badge:") {
        Some(key) => s.badges.get(key).is_some_and(|b| b.dark.error().is_none()),
        None => s.images.get(k).is_some_and(|i| i.error().is_none()),
    });
    if s.awaiting_size.len() > ready.len() {
        tx.wake_after(std::time::Duration::from_millis(100));
    }
    // A turn asked for before the photo decoded (snapshot scenes) lands once it has.
    // The whole picture replaces the row's smaller one once it decodes, turned too.
    if let Some(v) = &mut s.viewer
        && v.quarter != 0
        && !v.turned_full
    {
        let full = v.full.as_ref().filter(|i| i.is_ready());
        if let Some(img) = full.or_else(|| s.images.get(&v.key).filter(|i| i.is_ready()))
            && (v.turned.is_none() || full.is_some())
        {
            v.turned = turned(img.pixels(), v.quarter);
            v.turned_full = full.is_some();
            changed_view = true;
        }
    }
    if s.viewer.as_ref().is_some_and(|v| v.full.as_ref().is_some_and(|i| !i.is_ready() && i.error().is_none())) {
        tx.wake_after(std::time::Duration::from_millis(50));
    }
    // "另存为" asked for before the file downloaded: the dialog, once it has.
    if let Some(key) = s.save_after.clone() {
        let att = s.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == key).cloned();
        match att {
            Some(a) if s.att_bytes(&a).is_some() => {
                s.save_after = None;
                s.save_att(&a, tx);
            }
            Some(a) if !s.failed.contains(&a.key) => tx.wake_after(std::time::Duration::from_millis(200)),
            _ => s.save_after = None,
        }
    }
    // A view-once photo asked for before it downloaded opens once it has.
    if let Some(id) = s.open_once_after.clone() {
        let key = s.msgs.iter().find(|m| m.id == id).and_then(|m| m.atts.first()).map(|a| a.key.clone());
        match key {
            Some(k) if s.has_bytes(&k) || s.images.get(&k).is_some_and(|i| i.is_ready()) => {
                s.open_once_after = None;
                s.open_view_once(&id);
            }
            Some(k) if !s.failed.contains(&k) => tx.wake_after(std::time::Duration::from_millis(150)),
            _ => s.open_once_after = None,
        }
    }
    // The call: what its helper said since; its clock while it runs; an ended one cleared.
    let mut call_moved = false;
    if s.calls.active() {
        let steps = s.calls.poll();
        call_moved = s.call_do(steps);
        match s.calls.call.as_ref().map(|c| c.phase) {
            Some(call::Phase::Connected { .. }) => {
                call_moved = true;
                tx.wake_after(std::time::Duration::from_millis(500));
            }
            Some(call::Phase::Ended { .. }) => tx.wake_after(std::time::Duration::from_millis(250)),
            _ => {}
        }
    }
    // Settings > Calls open (however it was reached): its devices, listed once.
    if s.settings_open && s.settings_page == SettingsPage::Calls && s.call_devices.is_none() {
        s.list_call_devices();
    }
    call_moved |= s.poll_mic() | s.poll_camera() | s.poll_call_devices();
    if std::mem::take(&mut s.scroll_down) {
        tx.scroll_to_bottom("scroller");
    }
    if let Some(at) = s.reconnecting_at {
        match RECONNECTING_FOR.checked_sub(at.elapsed()) {
            Some(left) if !left.is_zero() => tx.wake_after(left),
            _ => s.reconnecting_at = None,
        }
    }
    // Sends waiting out a dropped connection go again when due.
    if let Some(wait) = s.send_due() {
        tx.wake_after(wait + std::time::Duration::from_millis(20));
    }
    let zoom_moved = s.viewer.is_some() && s.zoom.poll(tx.clock(), tx);
    let expired_now = s.expire_due(tx);
    let recording = s.poll_recording(tx) | s.poll_search(tx) | s.poll_video(tx) | s.poll_update(tx);
    if let Some(at) = s.drafts_dirty {
        const SETTLE: std::time::Duration = std::time::Duration::from_millis(800);
        if at.elapsed() >= SETTLE {
            s.save_drafts();
        } else {
            tx.wake_after(SETTLE - at.elapsed());
        }
    }
    // Times within the hour read "刚刚", "N分钟": redraw as they change.
    let now_ms = model::now_millis();
    let ticked = s.clock_due.is_some_and(|due| now_ms >= due);
    let stamps = s.threads.iter().map(|t| t.last_ts).chain(s.msgs.iter().rev().map(|m| m.ts).take_while(|ts| now_ms.saturating_sub(*ts) < 3_600_000));
    s.clock_due = model::next_time_change(now_ms, stamps);
    if let Some(due) = s.clock_due {
        tx.wake_after(std::time::Duration::from_millis(due - now_ms + 50));
    }
    // Agents' calls, and sends that waited for the person long enough.
    let (agent_moved, agent_next) = s.poll_agent();
    if let Some(wait) = agent_next {
        tx.wake_after(wait + std::time::Duration::from_millis(20));
    }
    // Chats an agent looks after: runs due, runs done.
    let (tend_moved, tend_next) = s.poll_tend();
    if let Some(wait) = tend_next {
        tx.wake_after(wait + std::time::Duration::from_millis(20));
    }
    let agent_moved = agent_moved | tend_moved | s.poll_ai();
    let mut changed = !ready.is_empty() || avatar_landed || preview_changed || zoom_moved || expired_now || recording || changed_view || call_moved || ticked || agent_moved;
    for k in ready {
        s.awaiting_size.remove(&k);
    }
    let events: Vec<Event> = match &s.backend {
        Some(b) => b.events.try_iter().collect(),
        None => {
            s.sync_badge();
            return changed || clicked || typing_changed || voice_changed;
        }
    };
    changed |= !events.is_empty() || clicked || typing_changed || voice_changed;
    for e in events {
        s.apply(e);
    }
    s.sync_badge();
    changed
}

/// Write downloaded bytes to a temp file and open it with the default app.
fn open_bytes(key: &str, name: Option<&str>, mime: &str, bytes: &[u8]) {
    let ext = mime_guess::get_mime_extensions_str(mime).and_then(|e| e.first().copied()).unwrap_or("bin");
    let short: String = key.chars().filter(|c| c.is_ascii_alphanumeric()).take(16).collect();
    let file = name.map(str::to_string).unwrap_or_else(|| format!("sr-{short}.{ext}"));
    let dir = std::env::temp_dir().join("sr-attachments").join(short);
    if std::fs::create_dir_all(&dir).is_ok() {
        let path = dir.join(file);
        if std::fs::write(&path, bytes).is_ok() {
            let _ = std::process::Command::new("open").arg(path).spawn();
        }
    }
}

/// The status before the backend's first word (shown in Settings, not as a warning).
/// What the chat list says about the connection (see `State::conn_note`).
#[derive(Debug, PartialEq)]
pub enum ConnNote<'a> {
    Unlinked,
    /// Down, retrying by itself: the status, with its error.
    Down(&'a str),
    /// Down, and asked to connect again just now.
    Connecting,
    /// Draining an offline backlog in the background (before `QueueEmpty`).
    Syncing(&'a str),
    Other(&'a str),
}

/// How long "连接中……" shows after "点击以进行重连" (Signal's five seconds).
const RECONNECTING_FOR: std::time::Duration = std::time::Duration::from_secs(5);

pub fn starting_status() -> &'static str {
    tr!("启动中…", "Starting…")
}

/// Open a web address from a message in the browser: http and https only.
pub fn open_link(url: &str) {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
    }
}

fn main() {
    // Release tooling (scripts/release.sh): `--release-keygen` makes the update signing key once,
    // `--release-sign <zip>` signs a release.
    let args: Vec<String> = std::env::args().collect();
    let tool = match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("--release-keygen"), _) => Some(update::release::keygen()),
        (Some("--release-sign"), Some(file)) => Some(update::release::sign(std::path::Path::new(file))),
        // The call helper beside this program: two of them call each other (no Signal, no microphone).
        // What an AI agent starts (`claude mcp add sr -- <this program> mcp`): MCP on stdin and
        // stdout, the calls handed to the running sr.
        (Some("mcp"), _) => Some(agent::serve_stdio()),
        // Start an agent as a hosting run would, on a prompt that touches nothing.
        (Some("--tend-probe"), Some(which)) => Some(tend::probe(which).map(|r| println!("{r}"))),
        // Voice to text and a summary on this Mac, as sr does them.
        (Some("--ai-probe"), Some(audio)) => Some(ai::probe(audio).map(|r| println!("{r}"))),
        (Some("--call-selftest"), _) => Some(call::selftest().map(|line| println!("{line}")).map_err(|e| anyhow::anyhow!("call-selftest: {e}"))),
        // An update the Keychain needn't ask about (see `secrets`): the build that is leaving
        // gives the secrets to the one at this path, which is started to take them.
        (Some(secrets::HAND_OVER), Some(exe)) => Some(secrets::hand_over(std::path::Path::new(exe)).map(|()| println!("secrets handed over")).map_err(|e| anyhow::anyhow!("secrets not handed over: {e}"))),
        (Some(secrets::ADOPT), _) => Some(secrets::adopt().map(|()| println!("adopted")).map_err(|e| anyhow::anyhow!("secrets not taken: {e}"))),
        #[cfg(debug_assertions)]
        (Some("--secrets-seed"), _) => Some(secrets::seed().map(|()| println!("seeded")).map_err(|e| anyhow::anyhow!("secrets: {e}"))),
        #[cfg(debug_assertions)]
        (Some("--secrets-check"), _) => Some(secrets::check().map(|line| println!("secrets: {line}")).map_err(|e| anyhow::anyhow!("secrets: {e}"))),
        // Fetch, check and unpack the latest release (whatever its version), without installing.
        (Some("--update-selftest"), _) => Some((|| {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
            rt.block_on(async {
                let r = update::latest().await?.ok_or_else(|| anyhow::anyhow!("no release yet"))?;
                let app = update::download(&r).await?;
                println!("update-selftest: {} downloaded, signature and bundle check out: {}", r.version, app.display());
                Ok(())
            })
        })()),
        _ => None,
    };
    if let Some(result) = tool {
        if let Err(e) = result {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
        return;
    }
    // Diagnostics: `SR_CHECK_STORE=<path> SR_DB_PASSPHRASE=... sr-app` opens a store with the same
    // code the window uses, prints the outcome and exits.
    if let (Some(path), Some(pass)) = (std::env::var_os("SR_CHECK_STORE"), std::env::var_os("SR_DB_PASSPHRASE")) {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let pass = pass.to_string_lossy().into_owned();
        match rt.block_on(backend::open(std::path::Path::new(&path), &pass)) {
            Ok(_) => println!("check-store: opened"),
            Err(e) => println!("check-store: failed: {e:#}"),
        }
        return;
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    // Chinese text in Simplified Chinese fonts (PingFang SC), as Signal Desktop draws it:
    // full-width punctuation such as ？ and ！ sits as Chinese typesetting sets it.
    rune::text::set_language(Some("zh-Hans"));
    i18n::apply(prefs::Prefs::load().language);
    let spec = AppSpec {
        scenes: &[
            ("demo", demo),
            ("settings-account", |s| {
                demo(s);
                s.settings_open = true;
                s.account = Account { device_id: 5, number: "+15550100123".into(), aci: "12345678-aaaa-bbbb-cccc-1234567890ab".into() };
            }),
            ("staged", |s| {
                // A pasted photo and a file waiting to go, with the + to add more.
                demo(s);
                s.replying = None;
                let dir = std::env::temp_dir().join("sr-staged-scene");
                let _ = std::fs::create_dir_all(&dir);
                let photo = dir.join("Pasted image-171813193.png");
                let img = image::RgbaImage::from_fn(240, 160, |x, y| image::Rgba([(x / 2) as u8 + 60, (y * 3 / 2) as u8, 140, 255]));
                let _ = img.save(&photo);
                let doc = dir.join("Itinerary.pdf");
                let _ = std::fs::write(&doc, b"%PDF-1.4");
                s.stage(&[photo, doc]);
                s.composer = composer_edit("Guess the price");
            }),
            ("settings-appearance", |s| {
                demo(s);
                s.settings_open = true;
                s.settings_page = SettingsPage::Appearance;
            }),
            ("settings-unlink-failed", |s| {
                // Unlinking couldn't reach the server: relinking here is offered.
                demo(s);
                s.settings_open = true;
                s.account = Account { device_id: 5, number: "+15550100123".into(), aci: "12345678-aaaa-bbbb-cccc-1234567890ab".into() };
                s.apply(Event::Unlinked(Err("libsignal-service error: Websocket error: websocket upgrade failed (unexpected status code: 403 Forbidden)".into())));
            }),
            ("settings-calls", |s| {
                demo(s);
                s.settings_open = true;
                s.settings_page = SettingsPage::Calls;
                s.call_devices = Some(Ok(demo_devices()));
                if std::env::var("SR_X").as_deref() == Ok("open") {
                    s.device_select = Some("mic");
                }
            }),
            ("editing", |s| {
                // Our last message that can be edited, back in the composer (as ↑ does).
                demo(s);
                s.drafts.insert(s.selected.clone().unwrap_or_default(), s.composer.text.clone());
                if let Some(id) = s.msgs.iter().rev().find(|m| s.can_edit(m)).map(|m| m.id.clone()) {
                    s.start_edit(&id);
                }
            }),
            // The link screen: its codes expired unscanned (SR_X=failed: linking failed).
            ("link", |s| {
                s.screen = Screen::Link;
                s.link_failed = Some((std::env::var("SR_X").as_deref() == Ok("failed")).then(|| "Websocket error: connection reset".to_string()));
            }),
            ("unlinked", |s| {
                // The server refused this device: the notice above the list (SR_X=ask: its
                // relink question; SR_X=down: the connection down instead).
                demo(s);
                match std::env::var("SR_X").as_deref() {
                    Ok("down") => s.status = "连接失败：libsignal-service error: Websocket error: connection reset，4s 后重试".into(),
                    x => {
                        s.unlinked = true;
                        s.relink_ask = x == Ok("ask");
                    }
                }
            }),
            ("settings-ai", |s| {
                // Settings → AI with agents on, two chats shared (SR_X=pick: the chat picker).
                demo(s);
                s.settings_open = true;
                s.settings_page = SettingsPage::Ai;
                s.prefs.agent_on = true;
                s.prefs.agent_chats = vec!["c:a".into(), "g:1".into()];
                s.agent_pick = std::env::var("SR_X").as_deref() == Ok("pick");
                // The agents on this Mac, as a Mac with all three might have them.
                s.clis = vec![
                    (agent::Cli::Claude, agent::CliState { installed: true, connected: true }),
                    (agent::Cli::Codex, agent::CliState { installed: true, connected: false }),
                    (agent::Cli::Agy, agent::CliState { installed: false, connected: false }),
                ];
                s.agent_manual = std::env::var("SR_X").as_deref() == Ok("manual");
                // SR_X=claude: summaries through Claude (its key and model fields).
                if std::env::var("SR_X").as_deref() == Ok("claude") {
                    s.prefs.ai_provider = ai::Provider::Claude;
                } else {
                    s.ai.local = Some(Ok(String::new()));
                }
            }),
            ("tend", |s| {
                // Weekend Hikers looked after by Claude Code, its panel out (SR_X=codex: by
                // Codex; SR_X=settings: Settings → AI's list).
                demo(s);
                s.prefs.agent_on = true;
                let engine = if std::env::var("SR_X").as_deref() == Ok("codex") { tend::Engine::Codex } else { tend::Engine::ClaudeCode };
                s.prefs.tended.insert("g:1".into(), tend::Tend { on: true, engine, note: "Answer questions about Saturday's hike (time, place, what to bring). If unsure, don't reply; tell me.".into(), auto_send: false, tier: tend::Tier::Affordable, trigger: tend::Trigger::Mentioned, gap_min: 0 });
                demo_agent(s);
                if std::env::var("SR_X").as_deref() == Ok("settings") {
                    s.settings_open = true;
                    s.settings_page = SettingsPage::Ai;
                } else {
                    s.open_tend("g:1");
                }
            }),
            ("agent", |s| {
                // The Agent chat: what Claude Code did, a send it was let through, one waiting
                // (SR_X=empty: nothing yet; SR_X=sent: the sent message in Alice's chat).
                demo(s);
                s.prefs.agent_on = true;
                s.prefs.agent_chats = vec!["c:a".into(), "g:1".into()];
                if std::env::var("SR_X").as_deref() != Ok("empty") {
                    demo_agent(s);
                }
                // SR_X=square: a run's details under its square, all listed; card: a reply's details.
                match std::env::var("SR_X").as_deref() {
                    Ok("square") => {
                        s.agent_open = Some(6);
                        s.agent_listed.insert(6);
                    }
                    Ok("card") => s.agent_open = Some(8),
                    // An old looked-after reply: sent, no run linked, no record of what it saw.
                    Ok("old") => {
                        if let Some(agent::Entry { what: agent::What::Send { state, run, .. }, .. }) = s.agent.entry(8) {
                            *state = agent::SendState::Sent { auto: false, ts: model::now_millis() - 120_000 };
                            *run = None;
                        }
                        s.agent_open = Some(8);
                    }
                    _ => {}
                }
                if std::env::var("SR_X").as_deref() == Ok("sent") {
                    s.selected = Some("c:a".into());
                    let ts = s.msgs.iter().rev().find(|m| m.mine).map(|m| m.ts).unwrap_or(0);
                    if let Some(agent::Entry { what: agent::What::Send { state, chat, .. }, .. }) = s.agent.log.iter_mut().find(|e| matches!(e.what, agent::What::Send { state: agent::SendState::Sent { .. }, .. })) {
                        *state = agent::SendState::Sent { auto: false, ts };
                        *chat = "c:a".into();
                    }
                } else {
                    s.select(agent::KEY);
                }
            }),
            ("failed", |s| {
                // A message that didn't go, with "重试发送".
                demo(s);
                s.replying = None;
                let thread = s.selected.clone().unwrap_or_default();
                let mut m = s.msgs.iter().rev().find(|m| m.mine && !m.notice).cloned().expect("a message of mine");
                m.id = "local-9".into();
                m.ts = model::now_millis();
                m.body = "Running 10 minutes late, start without me".into();
                m.atts.clear();
                m.quote = None;
                m.reactions.clear();
                m.status = Status::Failed("Network unreachable".into());
                s.outbox.insert(m.id.clone(), Outbox { thread, what: Outgoing::Text { text: m.body.clone(), ranges: Vec::new(), quote: None }, ts: Some(m.ts), tries: 0, again_at: None, failed: Some(m.clone()) });
                s.msgs.push(m);
            }),
            ("settings-privacy", |s| {
                demo(s);
                s.settings_open = true;
                s.settings_page = SettingsPage::Privacy;
                s.prefs.app_lock = true;
            }),
            ("picker", |s| {
                demo(s);
                s.replying = None;
                s.emoji_open = true;
                s.prefs.recent_emoji = vec!["😅".into(), "👍".into(), "❤️".into()];
            }),
            ("picker-stickers", |s| {
                demo(s);
                s.replying = None;
                s.emoji_open = true;
                s.picker_tab = PickerTab::Sticker;
            }),
            ("picker-preview", |s| {
                demo(s);
                s.replying = None;
                s.emoji_open = true;
                s.picker_tab = PickerTab::Sticker;
                let st = |id| model::StickerRef { pack_id: "demo".into(), pack_key: String::new(), id, emoji: String::new() };
                s.sticker_packs = vec![model::PackView { id: "demo".into(), title: "示例贴纸".into(), author: String::new(), cover: None, stickers: (0..8).map(st).collect(), installed: true }];
                s.sticker_preview = Some(st(2));
            }),
            // A sticker's pack, opened from the chat (SR_X=loading or failed for those states).
            ("sticker-pack", |s| {
                demo(s);
                s.replying = None;
                let st = |id| model::StickerRef { pack_id: "demo".into(), pack_key: "00".into(), id, emoji: if id % 3 == 0 { String::new() } else { "🙂".into() } };
                let x = std::env::var("SR_X").ok();
                let n = if x.as_deref() == Some("long") { 38 } else { 13 };
                let pack = model::PackView { id: "demo".into(), title: "Sample Stickers".into(), author: "Demo Studio".into(), cover: Some(st(0)), stickers: (0..n).map(st).collect(), installed: x.as_deref() != Some("met") };
                // Round faces in a few colours; the last two still on their way.
                for i in 0..n - 2 {
                    let hue = [(240, 180, 60), (90, 170, 230), (230, 110, 140), (120, 200, 120)][i as usize % 4];
                    let img = image::RgbaImage::from_fn(160, 160, |x, y| {
                        let (dx, dy) = (x as f32 - 80.0, y as f32 - 80.0);
                        if dx * dx + dy * dy < 70.0 * 70.0 { image::Rgba([hue.0, hue.1, hue.2, 255]) } else { image::Rgba([0, 0, 0, 0]) }
                    });
                    let mut out = std::io::Cursor::new(Vec::new());
                    let _ = img.write_to(&mut out, image::ImageFormat::Png);
                    s.sticker_bytes.insert(st(i).key(), out.into_inner().into());
                }
                s.sticker_pack = Some(PackPreview {
                    id: "demo".into(),
                    key: "00".into(),
                    pack: if matches!(x.as_deref(), Some("loading" | "failed")) { None } else { Some(pack) },
                    failed: x.as_deref() == Some("failed"),
                    copied: false,
                    confirm_remove: x.as_deref() == Some("confirm"),
                    busy: false,
                });
            }),
            ("self", |s| {
                demo(s);
                s.replying = None;
                s.selected = Some("c:me".into());
                s.msgs.retain(|m| m.id == "m8");
            }),
            ("details-group", |s| {
                demo(s);
                s.replying = None;
                s.details_open = true;
                let key = s.selected.clone().unwrap_or_default();
                let member = |key: &str, name: &str, admin: bool, label: &str, me: bool| model::MemberRow { key: key.into(), name: name.into(), admin, label: label.into(), me };
                s.details = Some(model::Details {
                    key: key.clone(),
                    description: "Weekend climbs. Routes and meeting times go here.".into(),
                    members: vec![
                        member("me", "您", false, "", true),
                        member("c:a", "Alice Wang", true, "", false),
                        member("c:aci-Alice Wang", "Bob", false, "🥾 Trail lead", false),
                        member("c:x1", "Carol", false, "", false),
                        member("c:x2", "Dave", false, "", false),
                        member("c:x3", "Erin", false, "", false),
                    ],
                    requests: 2,
                    ..Default::default()
                });
                s.prefs.chats.insert(key.clone(), prefs::ChatPref { muted_until: Some(i64::MAX as u64), ..Default::default() });
                if std::env::var("SR_ADMIN").is_ok() {
                    if let Some(d) = &mut s.details {
                        d.admin = true;
                        d.link = Some("https://signal.group/#CjQKIA".into());
                        d.members[0].admin = true;
                    }
                }
            }),
            ("extras", |s| {
                demo(s);
                s.replying = None;
                let which = std::env::var("SR_X").unwrap_or_default();
                let group = s.threads.iter().find(|t| t.is_group).map(|t| t.key.clone()).unwrap_or_default();
                s.members.insert(group.clone(), vec![("b".into(), "Bob".into()), ("c".into(), "Carol".into()), ("x".into(), "Bobby 陈".into())]);
                match which.as_str() {
                    "suggest" => {
                        s.composer = composer_edit("周六 @Bo");
                        s.composer.set_caret(s.composer.text.len());
                        s.update_suggest();
                    }
                    "emoji" => {
                        s.composer = composer_edit("好的 :thumbs");
                        s.composer.set_caret(s.composer.text.len());
                        s.update_suggest();
                    }
                    "format" => {
                        s.composer = composer_edit("加粗 斜体 删除线 等宽 剧透");
                        s.composer.set_selection(0, "加粗".len());
                        s.composer.toggle_mark(rune::Mark::Bold);
                        s.composer.set_selection("加粗 ".len(), "加粗 斜体".len());
                        s.composer.toggle_mark(rune::Mark::Italic);
                        s.composer.set_selection("加粗 斜体 ".len(), "加粗 斜体 删除线".len());
                        s.composer.toggle_mark(rune::Mark::Strike);
                        s.composer.set_selection("加粗 斜体 删除线 ".len(), "加粗 斜体 删除线 等宽".len());
                        s.composer.set_color(Some(MONO_INK));
                        s.composer.set_selection("加粗 斜体 删除线 等宽 ".len(), s.composer.text.len());
                        s.composer.set_color(Some(SPOILER_INK));
                        let pill_at = s.composer.text.len();
                        s.composer.set_caret(pill_at);
                        s.composer.insert(" ");
                        s.composer.insert_pill("b", "@Bob");
                    }
                    "select" => {
                        let ids: Vec<String> = s.msgs.iter().filter(|m| !m.notice).map(|m| m.id.clone()).take(3).collect();
                        s.selecting = Some(ids.into_iter().skip(1).collect());
                    }
                    "info" => {
                        if let Some(m) = s.msgs.iter().find(|m| m.mine && m.status == Status::Read) {
                            let id = m.id.clone();
                            s.selected = Some(group.clone());
                            s.info = Some((id, HashMap::from([("b".to_string(), 3u8), ("c".to_string(), 2u8)])));
                        }
                    }
                    "request" => {
                        s.chat_sync_loaded = true;
                        s.msgs.retain(|m| !m.mine);
                        s.msgs_first_ts = s.msgs.first().map(|m| m.ts);
                        if let Some(t) = s.threads.iter_mut().find(|t| t.key == group) {
                            t.last_mine = false;
                        }
                    }
                    "folders" => {
                        s.folders = vec![
                            model::Folder { name: "家人".into(), all_individual: false, include: vec!["c:a".into()], show_muted: true, ..Default::default() },
                            model::Folder { name: "群组".into(), all_groups: true, show_muted: true, ..Default::default() },
                        ];
                        s.folder = Some(1);
                    }
                    "people" => {
                        s.contacts = vec![
                            model::ContactRow { key: "c:a".into(), title: "Alice Wang".into(), about: String::new() },
                            model::ContactRow { key: "c:b".into(), title: "Bob".into(), about: String::new() },
                            model::ContactRow { key: "c:c".into(), title: "Carol".into(), about: String::new() },
                        ];
                        s.open_people_pick(None);
                        if let Some(p) = &mut s.people_pick {
                            p.title = TextEdit::new("周末羽毛球");
                            p.chosen = vec!["c:a".into(), "c:c".into()];
                        }
                    }
                    "url" => {
                        if let Some(m) = s.msgs.iter_mut().rev().find(|m| m.mine && !m.notice) {
                            m.body = "https://item.taobao.com/item.htm?id=655523687130&mi_id=0000OEha4eJS82Tj_5N8FiBhVQmlWJwZBh7pknDFeA714d-468f-a965-cdbf2978cc11&scm=1007.71991.516719.0&skuId=5118665402539&xxc=home_recommend ++这不是现成的吗".into();
                            m.ranges.clear();
                        }
                    }
                    "newchat" | "newchat-q" | "newchat-phone" => {
                        s.contacts = vec![
                            model::ContactRow { key: "c:a".into(), title: "Alice Wang".into(), about: "🏸 周末打球".into() },
                            model::ContactRow { key: "c:b".into(), title: "Bob".into(), about: String::new() },
                            model::ContactRow { key: "c:c".into(), title: "Carol".into(), about: "在山里，回复慢".into() },
                        ];
                        s.open_new_chat();
                        match which.as_str() {
                            "newchat-q" => {
                                if let Some(n) = &mut s.new_chat {
                                    n.query = TextEdit::new("+86 138");
                                }
                            }
                            "newchat-phone" => {
                                s.new_chat_page(NewChatPage::Phone, "+1 555 010 0199");
                                if let Some(n) = &mut s.new_chat {
                                    n.error = Some(tr!("+1 555-010-0199 没有使用 Signal", "+1 555-010-0199 isn't on Signal").into());
                                }
                            }
                            _ => {}
                        }
                    }
                    "general" => {
                        s.settings_open = true;
                        s.settings_page = SettingsPage::General;
                    }
                    // The chat list put away in a wide window (SR_X=list-hidden), as its button does.
                    "list-hidden" => {
                        s.replying = None;
                        s.prefs.sidebar_hidden = true;
                    }
                    // A narrow window (run with --size 520x720): the list in the chat's place.
                    "list-over" => {
                        s.replying = None;
                        s.list_over_chat = true;
                    }
                    // The chat's menu at the top right: its list, and the timer's choices.
                    "chat-menu" | "chat-menu-timer" => {
                        s.replying = None;
                        s.account.device_id = 2;
                        s.selected = Some("c:b".into());
                        s.chat_menu = Some(if which == "chat-menu" { ChatMenu::Main } else { ChatMenu::Timer });
                    }
                    // Bob's card, as a click on his face in the group opens it.
                    "card" => {
                        s.replying = None;
                        s.account.device_id = 2;
                        s.member_card = Some(("aci-Bob".into(), "Bob".into()));
                    }
                    // Bob is typing in the group: the bubble under the messages.
                    "typing" => {
                        s.replying = None;
                        s.typing_who.insert("g:1".into(), "aci-Bob".into());
                        s.typing_in.insert("g:1".into(), ("Bob".into(), std::time::Instant::now() + std::time::Duration::from_secs(15)));
                    }
                    // A call with Bob: coming in, placed and ringing there, connected (full, small,
                    // muted, with its devices), over; his chat's call lines; the microphone refused.
                    // With video: one coming in, ours ringing (our camera behind), connected (his
                    // video, ours in the corner; his camera off), the camera refused.
                    "call-idle" | "call-in" | "call-out" | "call-on" | "call-pill" | "call-muted" | "call-devices" | "call-ended" | "call-log" | "mic-needed" | "call-video-in" | "call-video-out" | "call-video" | "call-video-off" | "camera-needed" => {
                        s.replying = None;
                        s.account.device_id = 2;
                        s.selected = Some("c:b".into());
                        demo_call_chat(s);
                        let now = std::time::Instant::now();
                        let phase = match which.as_str() {
                            "call-on" | "call-pill" | "call-muted" | "call-devices" | "call-video" | "call-video-off" => call::Phase::Connected { since: now - std::time::Duration::from_secs(192) },
                            "call-ended" => call::Phase::Ended { at: now },
                            _ => call::Phase::Ringing,
                        };
                        if !matches!(which.as_str(), "call-idle" | "call-log" | "mic-needed" | "camera-needed") {
                            let mut c = call::Call::demo("b", matches!(which.as_str(), "call-in" | "call-video-in"), phase);
                            c.muted = which == "call-muted";
                            if which.starts_with("call-video") {
                                c.media = call::Media::Video;
                                c.camera = which != "call-video-in";
                                c.remote_video = which == "call-video";
                                // Test bars for the two cameras.
                                let _ = s.calls.video.theirs.push_bytes(rune::native_surface::synthetic(640, 480, 0), 1);
                                let _ = s.calls.video.ours.push_bytes(rune::native_surface::synthetic(640, 480, 3), 1);
                            }
                            if which == "call-ended" {
                                c.answered = true;
                                c.reason = Some("RemoteHangup".into());
                            }
                            s.calls.call = Some(c);
                        }
                        s.call_full = which != "call-pill";
                        if which == "call-devices" {
                            s.calls.devices = Some(demo_devices());
                            s.call_device_menu = true;
                        }
                        s.mic_needed = which == "mic-needed";
                        s.camera_needed = which == "camera-needed";
                    }
                    // An update ready, with real notes (both languages; one shows).
                    "update" => {
                        s.settings_open = true;
                        s.settings_page = SettingsPage::About;
                        s.update = UpdateState::Ready { version: "0.1.6".into(), notes: include_str!("../../../docs/releases/0.1.6.md").trim().into(), app: "/nowhere/sr.app".into() };
                    }
                    "profile" => {
                        s.settings_open = true;
                        s.my_profile = Some(("小明".into(), "王".into(), "周末在山里".into(), "⛰️".into()));
                    }
                    _ => {}
                }
            }),
            ("details-dm", |s| {
                demo(s);
                s.replying = None;
                s.selected = Some("c:a".into());
                s.details_open = true;
                s.details = Some(model::Details {
                    key: "c:a".into(),
                    about: "🏔 周末在山里".into(),
                    safety: Some("05812 33490 18273 66410 92837 41029 38475 61023 88471 20394 57610 33829".into()),
                    common_groups: vec![("g:demo".into(), "Weekend Hikers".into())],
                    ..Default::default()
                });
                if std::env::var("SR_DETAILS_PAGE").as_deref() == Ok("safety") {
                    s.details_page = DetailsPage::Safety;
                }
            }),
            ("glyphs", |s| {
                demo(s);
                s.replying = None;
                let now = model::now_millis();
                s.msgs.push(Msg { id: "n1".into(), ts: now - 2000, sender: "Bob".into(), sender_aci: "b".into(), mine: false, body: "Bob将限时消息设置为 1 天".into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Received, expire_secs: 0, notice: true, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None });
                s.msgs.push(Msg { id: "t1".into(), ts: now - 1500, sender: "我".into(), sender_aci: "me".into(), mine: true, body: "这条会在一天后消失".into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 86400, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None });
                {
                    use model::{RangeKind as K, TextRange as R};
                    let body = "@Alice 周六 粗体 斜体 代码 剧透内容".to_string();
                    let at = |w: &str| { let i = body.find(w).unwrap(); (i, i + w.len()) };
                    let r = |w: &str, kind| { let (start, end) = at(w); R { start, end, kind, mention: None } };
                    let ranges = vec![r("@Alice", K::Mention), r("粗体", K::Bold), r("斜体", K::Italic), r("代码", K::Mono), r("剧透内容", K::Spoiler)];
                    s.msgs.push(Msg { id: "f1".into(), ts: now - 1400, sender: "Bob".into(), sender_aci: "b".into(), mine: false, body: body.clone(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Received, expire_secs: 0, notice: false, ranges, edited: true, deleted: false, extra: model::Extra::None });
                    s.msgs.push(Msg { id: "d1".into(), ts: now - 1300, sender: "我".into(), sender_aci: "me".into(), mine: true, body: model::deleted_text().into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: true, extra: model::Extra::None });
                }
                for (i, body) in ["快不快？", "快不快?", "好的！真的吗？", "好的!真的吗?", "OK？对吧?"].iter().enumerate() {
                    s.msgs.push(Msg { id: format!("g{i}"), ts: now - 1000 + i as u64, sender: "我".into(), sender_aci: "me".into(), mine: true, body: (*body).into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None });
                }
            }),
            ("viewer", |s| {
                demo(s);
                s.replying = None;
                let quarter = std::env::var("SR_VIEW_TURN").ok().and_then(|q| q.parse().ok()).unwrap_or(0);
                // The row's 320 px picture standing in for a 1600 px one that's still decoding.
                s.viewer = Some(Viewer { key: "demo-photo".into(), quarter, turned: None, full: None, turned_full: false, size: Some((1600, 900)) });
            }),
            ("forward", |s| {
                demo(s);
                s.replying = None;
                s.forwarding = s.msgs.first().cloned();
            }),
            // Photos in the disk cache only (a throwaway one): the rows on screen load and decode them.
            ("photos", |s| {
                demo(s);
                s.replying = None;
                // SR_PHOTOS: a folder of pictures to use instead, one message each (to measure memory).
                let mut files: Vec<Arc<[u8]>> = std::env::var("SR_PHOTOS")
                    .ok()
                    .and_then(|dir| std::fs::read_dir(dir).ok())
                    .map(|d| {
                        let mut paths: Vec<_> = d.flatten().map(|e| e.path()).collect();
                        paths.sort();
                        paths.iter().filter_map(|p| std::fs::read(p).ok()).map(Arc::from).collect()
                    })
                    .unwrap_or_default();
                if files.is_empty() {
                    files = vec![include_bytes!("../assets/demo-photo.png").to_vec().into(); 3];
                }
                s.disk = cache::Cache::scratch();
                let now = model::now_millis();
                for (i, bytes) in files.into_iter().enumerate() {
                    let i = i as u64;
                    let mut a = Att::from_path(std::path::Path::new("/demo/photo.png"), bytes.len());
                    a.key = format!("photo-{i}");
                    a.local = None;
                    a.dims = Some((640, 400));
                    a.pointer = Some(Default::default());
                    if let Some(disk) = &s.disk {
                        disk.put(&a.key, &bytes);
                    }
                    s.msgs.push(Msg { id: format!("p{i}"), ts: now + i, sender: "Bob".into(), sender_aci: "b".into(), mine: false, body: String::new(), atts: vec![a], quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None });
                }
            }),
            ("staged", |s| {
                demo(s);
                s.replying = None;
                s.staged = vec![fixture("assets/demo-photo.png"), fixture("Cargo.toml")];
                s.far_from_bottom = true;
                s.unseen_below = 3;
                s.pinned = vec!["c:b".into()];
            }),
            ("recording", |s| {
                demo(s);
                s.replying = None;
                let rec = rune::Recorder::to_file(std::env::temp_dir().join("sr-demo-voice.m4a")).fake(rune::FakeMicrophone::sine(220.0, 0.4));
                rec.start();
                let levels = (0..40).map(|i| (((i * 37) % 13) as f32 / 12.0).max(0.08)).collect();
                s.recording = Some(VoiceRec { rec, levels, sampled: std::time::Instant::now() });
            }),
            ("search", |s| {
                demo(s);
                s.search = TextEdit::new("路线");
                let t = s.threads.iter().find(|t| t.is_group).map(|t| t.key.clone()).unwrap_or_default();
                let a = s.threads.first().map(|t| t.key.clone()).unwrap_or_default();
                s.hits_query = "路线".into();
                s.hits = vec![
                    model::SearchHit { thread: t.clone(), id: "x1".into(), ts: model::now_millis() - 3_600_000, sender: "Bob".into(), sender_aci: "b".into(), mine: false, body: "我可能晚到半小时，你们先走。路线发群里了：https://example.com/route".into() },
                    model::SearchHit { thread: a, id: "x2".into(), ts: model::now_millis() - 86_400_000 * 3, sender: "Alice Wang".into(), sender_aci: String::new(), mine: true, body: "上次那条徒步路线挺好的，周末再走一次？".into() },
                ];
                if std::env::var("SR_SEARCH_IN").is_ok() {
                    s.search_in = Some(t);
                    s.hits.truncate(1);
                    if let Some(m) = s.msgs.iter().find(|m| m.id == "m4") {
                        s.flash = Some((m.id.clone(), std::time::Instant::now()));
                        s.hits[0].id = m.id.clone();
                    }
                }
            }),
            ("video", |s| {
                demo(s);
                s.replying = None;
                let path = fixture("assets/demo-video.mp4");
                let mut big = Att::from_path(std::path::Path::new("/demo/big.mp4"), 23_400_000);
                big.local = None;
                big.dims = Some((1920, 1080));
                let now = model::now_millis();
                let msg = |id: &str, mine: bool, atts: Vec<Att>, body: &str| Msg { id: id.into(), ts: now, sender: "Bob".into(), sender_aci: "b".into(), mine, body: body.into(), atts, quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None };
                s.msgs.push(msg("v1", false, vec![Att::from_path(&path, 174_138)], ""));
                s.msgs.push(msg("v2", true, vec![big], "原片太大了，点一下再下"));
                if std::env::var("SR_VIDEO_PLAY").is_ok() {
                    let key = format!("local:{}", path.display());
                    let player = rune::Player::file(path);
                    s.video = Some(VideoView { key, player, gif: false });
                }
            }),
            ("unread", |s| {
                demo(s);
                s.replying = None;
                // Fixture only: never saved.
                s.prefs.chats.entry("c:b".into()).or_default().archived = Some(true);
                if std::env::var("SR_ARCHIVED").is_ok() {
                    s.show_archived = true;
                }
                if let Some(m) = s.msgs.iter().find(|m| m.id == "m4") {
                    s.unread_from = Some((m.id.clone(), 3));
                }
            }),
            ("ai", |s| {
                // The unread line's summary (SR_X=working: still at it; failed: didn't come),
                // and voice messages with their words.
                demo(s);
                s.replying = None;
                s.ai.texts.insert("local:/demo/voice.m4a".into(), "I'm running ten minutes late. Start without me and I'll catch up at the first viewpoint.".into());
                if let Some(m) = s.msgs.iter().find(|m| m.id == "m4") {
                    s.unread_from = Some((m.id.clone(), 6));
                    s.scroll_to_unread = true;
                }
                let thread = s.selected.clone().unwrap_or_default();
                let at = |n: usize| s.msgs.get(n).map(|m| m.id.clone());
                let points = vec![
                    ai::Point { text: tr!("周六 8:00 北门集合，下午 2 点后可能下雨。", "Saturday: meet at 8:00 at the north gate; rain likely after 2 pm.").into(), msg: at(4) },
                    ai::Point { text: tr!("Bob 会晚到半小时，路线发在了链接里。", "Bob will be half an hour late; the route is in his link.").into(), msg: at(5) },
                    ai::Point { text: tr!("Alice 发了语音：晚十分钟，在第一个观景台追上。", "Alice's voice message: ten minutes late, catching up at the first viewpoint.").into(), msg: None },
                ];
                let state = match std::env::var("SR_X").as_deref() {
                    Ok("working") => ai::SummaryState::Working,
                    Ok("failed") => ai::SummaryState::Failed("HTTP 401: invalid x-api-key".into()),
                    _ => ai::SummaryState::Done(points),
                };
                s.ai.summary = Some(ai::Summary { thread, state, by: tr!("本机", "This Mac").into(), open: true });
            }),
            ("blocked", |s| {
                demo(s);
                s.replying = None;
                if let Some(k) = s.selected.clone() {
                    s.chat_sync.entry(k).or_default().blocked = true;
                }
            }),
            ("picker-gif", |s| {
                demo(s);
                s.replying = None;
                s.emoji_open = true;
                s.picker_tab = PickerTab::Gif;
                s.gifs_more = true;
                s.gif_results = [(200, 150), (200, 260), (200, 200), (200, 112), (200, 300), (200, 180)]
                    .iter()
                    .enumerate()
                    .map(|(i, &(w, h))| model::Gif { id: format!("g{i}"), title: String::new(), still: String::new(), preview: String::new(), preview_size: (w, h), mp4: String::new(), size: (w * 2, h * 2) })
                    .collect();
            }),
            ("voice-draft", |s| {
                demo(s);
                s.replying = None;
                s.composer = composer_edit("");
                let mut a = Att::from_path(std::path::Path::new("/demo/voice.m4a"), 48_000);
                a.kind = model::AttKind::Voice;
                s.voice_draft = Some(a);
            }),
            ("left", |s| {
                demo(s);
                s.replying = None;
                if let Some(t) = s.threads.iter_mut().find(|t| t.is_group) {
                    t.left = true;
                }
            }),
            ("kinds", |s| {
                demo(s);
                s.replying = None;
                let now = model::now_millis();
                let base = |id: &str, mine: bool, sender: &str, aci: &str, body: &str, extra: model::Extra, notice: bool| Msg { id: id.into(), ts: now, sender: sender.into(), sender_aci: aci.into(), mine, body: body.into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 0, notice, ranges: Vec::new(), edited: false, deleted: false, extra };
                use model::{Extra, NoticeKind as N};
                s.msgs.retain(|m| m.id == "m4");
                if let Some(m) = s.msgs.first_mut() {
                    m.sender_aci = "b".into();
                    m.id = format!("{}-b", m.ts);
                }
                let pinned_id = s.msgs.first().map(|m| (m.ts, m.sender_aci.clone()));
                s.msgs.push(base("n-g", false, "Bob", "b", "Bob添加了Carol；Bob将群名改为“Weekend Hikers”", Extra::Notice(N::Group), true));
                s.msgs.push(base("n-c", false, "Bob", "b", "未接语音来电", Extra::Notice(N::MissedCall), true));
                s.msgs.push(model::key_change_line("Bob", "b", model::now_millis()));
                s.msgs.push(model::name_change_line("Bob", "b", "Bobby", "Bob", model::now_millis()));
                s.chat_sync.insert("c:b".into(), model::ChatSync { in_contacts: true, ..Default::default() });
                s.prefs.chats.entry("c:b".into()).or_default().nickname = Some("Bob (hiking)".into());
                if let Some((ts, aci)) = pinned_id {
                    s.msgs.push(base("n-p", false, "Bob", "b", "Bob置顶了一条消息", Extra::Pin { target_ts: ts, target_aci: aci, pinned: true, until: None }, true));
                }
                let poll = model::Poll { question: "周六几点集合？".into(), options: vec!["早上 7 点".into(), "早上 8 点".into(), "早上 9 点".into()], multiple: false, ended: false, votes: vec![("b".into(), "Bob".into(), vec![1], 1), ("c".into(), "Carol".into(), vec![1], 1), (s.account.aci.clone(), "你".into(), vec![0], 1)] };
                s.msgs.push(base("p1", false, "Bob", "b", "", Extra::Poll(poll), false));
                let card = model::ContactCard { name: "王小明".into(), numbers: vec!["+86 138 0000 0000".into()], emails: vec!["xm@example.com".into()], organization: String::new() };
                s.msgs.push(base("c1", true, "我", "", "", Extra::Contacts(vec![card]), false));
                let photo = Att::from_path(std::path::Path::new("/demo/once.jpg"), 1000);
                let mut once = base("o1", false, "Bob", "b", "", Extra::ViewOnce { viewed: false }, false);
                once.atts = vec![photo];
                s.msgs.push(once);
                s.msgs.push(base("o2", false, "Bob", "b", "", Extra::ViewOnce { viewed: true }, false));
            }),
            ("readme", demo_readme),
            ("composer-empty", |s| {
                demo(s);
                s.replying = None;
                s.composer = composer_edit("");
            }),
            ("icon", |s| s.icon_mode = true),
            ("status-icons", |s| s.icons_preview = true),
            ("locked", |s| {
                demo(s);
                s.locked = true;
            }),
        ],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(app_key),
        // Never start tiny: a restored frame below the minimum falls back to the default.
        min_size: Some(MIN_SIZE),
        ..AppSpec::new(
            tr!("sr（非官方 Signal 客户端）", "sr (unofficial Signal client)"),
            rune_mac::saved_size("main").filter(|(w, h)| *w >= MIN_SIZE.0 && *h >= MIN_SIZE.1).unwrap_or((1100.0, 760.0)),
            State::default,
            ui::view,
        )
    };
    // The app draws a 52 pt titlebar band (sidebar and conversation headers); the traffic lights
    // sit in it and `Cx::chrome_insets` says how much room they take.
    // Rendering the app icon headless needs transparent corners.
    let icon_snap = std::env::args().collect::<Vec<_>>().windows(2).any(|w| w[0] == "--scene" && w[1] == "icon");
    let mut app = App::new(spec);
    if icon_snap {
        app = app.window_options(rune::WindowOptions { transparent: true, ..Default::default() });
    }
    let app = app
        .titlebar(Titlebar::new(ui::TITLEBAR))
        .on_focus(on_focus)
        .keep_running()
        .on_close_request(close_request)
        .on_ready(shell::remember_window);
    let _ = shell::APP.set(app.handle());
    shell::install_click_handler();
    app.run();
}
