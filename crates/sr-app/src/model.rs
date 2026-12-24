//! Plain data the UI shows, and conversion from presage's `Content`.

use std::collections::HashMap;

use presage::libsignal_service::content::{Content, ContentBody, DataMessage};
use presage::proto::AttachmentPointer;
use presage::libsignal_service::prelude::Uuid;
use presage::proto::{ReceiptMessage, SyncMessage, data_message, receipt_message};
use presage::proto::sync_message::{Content as SyncContent, Sent};
use presage::store::{ContentExt as _, Thread};

/// Stable string key for a thread: `c:<service id>` or `g:<hex master key>`.
pub fn thread_key(thread: &Thread) -> String {
    match thread {
        Thread::Contact(id) => format!("c:{}", id.service_id_string()),
        Thread::Group(key) => format!("g:{}", hex::encode(key)),
    }
}

#[derive(Clone, Debug)]
pub struct ThreadRow {
    pub key: String,
    pub title: String,
    pub is_group: bool,
    /// Note to Self.
    pub is_self: bool,
    /// Under the title in the conversation header ("12 位成员").
    pub subtitle: String,
    pub last_ts: u64,
    pub preview: String,
    pub last_mine: bool,
    pub last_status: Status,
    pub unread: u32,
    /// A group we're no longer in (left, or removed).
    pub left: bool,
}

/// A contact that can start a chat from search.
#[derive(Clone, Debug)]
pub struct ContactRow {
    pub key: String,
    pub title: String,
    /// Their profile's about line (emoji first), when a profile is cached.
    pub about: String,
}

/// Someone to find on Signal who isn't in the list yet.
#[derive(Clone, Debug, PartialEq)]
pub enum FindBy {
    /// A username: a nickname, a dot and its digits ("name.42").
    Username(String),
    /// A phone number; without a "+" it's read in our own country.
    Phone(String),
}

impl FindBy {
    /// What the search box holds read as a phone number: digits (and spaces, dashes,
    /// brackets), at least five of them, optionally after a "+".
    pub fn phone(q: &str) -> Option<FindBy> {
        let q = q.trim();
        let rest = q.strip_prefix('+').unwrap_or(q);
        let digits = rest.chars().filter(char::is_ascii_digit).count();
        (digits >= 5 && rest.chars().all(|c| c.is_ascii_digit() || " -()".contains(c))).then(|| FindBy::Phone(q.to_string()))
    }

    /// … or as a username: ASCII letters, digits and underscores (not first a digit), a dot,
    /// then two or more digits (Signal's rules; case doesn't matter).
    pub fn username(q: &str) -> Option<FindBy> {
        let q = q.trim().trim_start_matches('@');
        let (nick, digits) = q.rsplit_once('.')?;
        let nick_ok = (3..=32).contains(&nick.chars().count()) && nick.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !nick.starts_with(|c: char| c.is_ascii_digit());
        (nick_ok && digits.len() >= 2 && digits.chars().all(|c| c.is_ascii_digit())).then(|| FindBy::Username(q.to_string()))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Received,
    Sending,
    Sent,
    Delivered,
    Read,
    Failed(String),
}

impl Status {
    pub fn rank(&self) -> u8 {
        match self {
            Status::Sent => 1,
            Status::Delivered => 2,
            Status::Read => 3,
            _ => 0,
        }
    }

    pub fn from_rank(rank: u8) -> Option<Status> {
        match rank {
            1 => Some(Status::Sent),
            2 => Some(Status::Delivered),
            3 => Some(Status::Read),
            _ => None,
        }
    }

    /// Receipts only move a sent message forward.
    pub fn advance(&mut self, to: Status) {
        let rank = |s: &Status| match s {
            Status::Sent => 1,
            Status::Delivered => 2,
            Status::Read => 3,
            _ => 0,
        };
        if rank(self) > 0 && rank(&to) > rank(self) {
            *self = to;
        }
    }
}

/// Videos up to this size download on sight (larger ones on a click).
pub const AUTO_VIDEO_BYTES: u32 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum AttKind {
    Image,
    Sticker,
    Voice,
    Video,
    File,
}

#[derive(Clone, Debug)]
pub struct Att {
    /// Cache key: the attachment digest (or the local path for our own pending sends).
    pub key: String,
    pub kind: AttKind,
    pub mime: String,
    pub name: Option<String>,
    pub size: u32,
    pub dims: Option<(u32, u32)>,
    /// Where to download it from; `None` for a local file we're sending.
    pub pointer: Option<AttachmentPointer>,
    pub local: Option<std::path::PathBuf>,
    /// A sticker's pack and place in it (a click opens the pack, as in Signal).
    pub sticker: Option<StickerRef>,
    /// A GIF: a video with Signal's GIF flag, or one we're sending from the GIF picker.
    pub gif: bool,
}

impl Att {
    pub fn label(&self) -> String {
        match self.kind {
            AttKind::Image => tr!("[图片]", "[Photo]").into(),
            AttKind::Sticker => tr!("[贴纸]", "[Sticker]").into(),
            AttKind::Voice => tr!("[语音]", "[Voice message]").into(),
            AttKind::Video => tr!("[视频]", "[Video]").into(),
            AttKind::File => trf!("[文件] {}", "[File] {}", self.name.as_deref().unwrap_or("")),
        }
    }

    /// Drawn inline (and so fetched as soon as it is listed).
    pub fn is_visual(&self) -> bool {
        matches!(self.kind, AttKind::Image | AttKind::Sticker)
    }

    /// Fetched as soon as it is listed: inline images, voice notes (small; their waveform
    /// and duration come from the audio), and short videos (for their first frame).
    pub fn is_auto(&self) -> bool {
        self.is_visual() || self.kind == AttKind::Voice || (self.kind == AttKind::Video && self.size <= AUTO_VIDEO_BYTES)
    }

    /// A GIF (sent as a looping silent video, as Signal does).
    pub fn is_gif(&self) -> bool {
        self.kind == AttKind::Video && self.gif
    }

    pub fn from_pointer(p: &AttachmentPointer, sticker: bool) -> Att {
        let mime = p.content_type.clone().unwrap_or_default();
        let kind = if sticker {
            AttKind::Sticker
        } else if p.flags.unwrap_or(0) & 1 == 1 || mime.starts_with("audio/") {
            AttKind::Voice
        } else if mime.starts_with("image/") {
            AttKind::Image
        } else if mime.starts_with("video/") {
            AttKind::Video
        } else {
            AttKind::File
        };
        let key = match &p.digest {
            Some(d) if !d.is_empty() => hex::encode(d),
            _ => format!("{:?}", p.attachment_identifier),
        };
        let gif = kind == AttKind::Video && p.flags.unwrap_or(0) & 8 != 0;
        Att {
            key,
            kind,
            mime,
            name: p.file_name.clone(),
            size: p.size.unwrap_or(0),
            dims: match (p.width, p.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                _ => None,
            },
            gif,
            pointer: Some(p.clone()),
            local: None,
            sticker: None,
        }
    }

    pub fn from_path(path: &std::path::Path, bytes: usize) -> Att {
        let mime = mime_guess::from_path(path).first_or_octet_stream().to_string();
        let kind = if mime.starts_with("image/") {
            AttKind::Image
        } else if mime.starts_with("video/") {
            AttKind::Video
        } else if mime.starts_with("audio/") {
            AttKind::Voice
        } else {
            AttKind::File
        };
        Att {
            key: format!("local:{}", path.display()),
            kind,
            mime,
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()),
            size: bytes as u32,
            dims: None,
            pointer: None,
            local: Some(path.to_path_buf()),
            sticker: None,
            gif: false,
        }
    }
}

pub fn atts_of(dm: &DataMessage) -> Vec<Att> {
    // A long message's full text rides as a text attachment; presage puts it in the body.
    let mut out: Vec<Att> = dm.attachments.iter().filter(|p| p.content_type() != "text/x-signal-plain").map(|p| Att::from_pointer(p, false)).collect();
    if let Some(p) = dm.sticker.as_ref().and_then(|s| s.data.as_ref()) {
        out.push(Att { sticker: sticker_of(dm), ..Att::from_pointer(p, true) });
    }
    out
}

pub fn human_size(bytes: u32) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", f64::from(b) / f64::from(1u32 << 20)),
        b if b >= 1 << 10 => format!("{:.0} KB", f64::from(b) / 1024.0),
        b => format!("{b} B"),
    }
}

/// The message a reply quotes.
#[derive(Clone, Debug)]
pub struct Quote {
    pub target_ts: u64,
    pub target_aci: String,
    pub author: String,
    pub text: String,
    /// `text` names what was quoted ("图片") rather than quoting words: drawn in italics.
    pub label: bool,
    /// The quoted photo's thumbnail, when the quote carries one.
    pub thumb: Option<Att>,
}

/// What to call a quoted attachment that has no text.
pub fn kind_label(mime: &str, name: Option<&str>) -> String {
    match mime {
        m if m.starts_with("image/") => tr!("图片", "Images").into(),
        m if m.starts_with("video/") => tr!("视频", "Video").into(),
        m if m.starts_with("audio/") => tr!("语音消息", "Voice message").into(),
        _ => name.map(str::to_string).unwrap_or_else(|| tr!("文件", "File").into()),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub emoji: String,
    pub reactor_aci: String,
    pub reactor: String,
}

/// A reaction arriving (or being taken back) for a message named by author + sent time.
#[derive(Clone, Debug)]
pub struct React {
    pub emoji: String,
    pub remove: bool,
    pub target_aci: String,
    pub target_ts: u64,
    pub reactor_aci: String,
    pub reactor: String,
}

/// Apply a reaction to the message it targets, if it is in `msgs`. One reaction per person.
pub fn apply_reaction(msgs: &mut [Msg], r: &React) -> bool {
    let Some(m) = msgs.iter_mut().find(|m| m.ts == r.target_ts && m.sender_aci == r.target_aci) else { return false };
    m.reactions.retain(|x| x.reactor_aci != r.reactor_aci);
    if !r.remove {
        m.reactions.push(Reaction { emoji: r.emoji.clone(), reactor_aci: r.reactor_aci.clone(), reactor: r.reactor.clone() });
    }
    true
}

fn aci_of(text: Option<&String>, binary: Option<&Vec<u8>>) -> Option<Uuid> {
    text.and_then(|a| Uuid::parse_str(a).ok()).or_else(|| binary.and_then(|b| Uuid::from_slice(b).ok()))
}

/// A link preview the sender attached (title, summary, image), shown as a card.
#[derive(Clone, Debug)]
pub struct LinkPreview {
    pub url: String,
    pub title: String,
    pub description: String,
    pub image: Option<Att>,
}

impl LinkPreview {
    pub fn domain(&self) -> String {
        url::Url::parse(&self.url).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string())).unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub struct Msg {
    /// Row key, unique within a thread.
    pub id: String,
    /// Sent timestamp, ms since epoch.
    pub ts: u64,
    pub sender: String,
    /// The sender's ACI (receipts, quotes and reactions name messages by author + timestamp).
    pub sender_aci: String,
    pub mine: bool,
    pub body: String,
    pub atts: Vec<Att>,
    pub quote: Option<Quote>,
    pub preview: Option<LinkPreview>,
    pub reactions: Vec<Reaction>,
    pub status: Status,
    /// Disappearing-message timer in seconds (0: keeps).
    pub expire_secs: u32,
    /// A chat event line (timer changed), drawn centred without a bubble.
    pub notice: bool,
    /// Styled and mention ranges in `body` (byte offsets).
    pub ranges: Vec<TextRange>,
    /// The sender edited it (Signal's "已编辑").
    pub edited: bool,
    /// The sender deleted it for everyone: only the placeholder stays.
    pub deleted: bool,
    /// What else it is: a poll, contact cards, view-once media, or which kind of event line.
    pub extra: Extra,
}

/// The kinds of message beyond text and attachments.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Extra {
    #[default]
    None,
    Poll(Poll),
    Contacts(Vec<ContactCard>),
    /// Media meant to be seen once; `viewed` once it has been (here or on another device).
    ViewOnce { viewed: bool },
    /// An event line, by what it's about (picks its icon).
    Notice(NoticeKind),
    /// Someone changed their profile name (sr's own line, as Signal Desktop adds it): from
    /// what, to what. Its words come with the name sr calls them now (`name_change_text`).
    NameChange { old: String, new: String },
    /// "X 置顶了一条消息" (or took it down): the line, and what it pins.
    Pin { target_ts: u64, target_aci: String, pinned: bool, until: Option<u64> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoticeKind {
    Group,
    /// A call that came in (answered, or still to be told).
    Call,
    MissedCall,
    /// A call we made (answered or not).
    CallOut,
    Poll,
    /// The person's safety number changed (sr's own line, with a way to see the number).
    Identity,
}

/// Whether a send failed for the connection (it dropped, timed out, couldn't be made), by
/// libsignal-service's words for those: the message itself is fine and can go again.
pub fn connection_lost(error: &str) -> bool {
    let e = error.to_lowercase();
    ["websocket error", "websocket closing", "service request timed out", "error sending request", "connection reset", "connection refused", "connection closed", "network is unreachable", "dns error"].iter().any(|m| e.contains(m))
}

/// Whether the server refused this device's own connection (HTTP 401 or 403 on the
/// authenticated websocket): it was unlinked, as Signal Desktop takes it. Not any 403 (a group
/// we left answers 403 too), only the socket's.
pub fn deauthorized(error: &str) -> bool {
    let e = error.to_lowercase();
    e.contains("websocket upgrade failed") && (e.contains("status code: 401") || e.contains("status code: 403"))
}

/// A picture's size in pixels, upright (its EXIF), from its header alone.
pub fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    let sideways = matches!(
        decoder.orientation(),
        Ok(image::metadata::Orientation::Rotate90 | image::metadata::Orientation::Rotate270 | image::metadata::Orientation::Rotate90FlipH | image::metadata::Orientation::Rotate270FlipH)
    );
    (w > 0 && h > 0).then_some(if sideways { (h, w) } else { (w, h) })
}

/// The size to lay a picture of `shown` pixels out at, standing in for the whole one of
/// `whole` pixels: the same shape, as large as the whole one's longer side (never smaller).
pub fn stand_in_size(shown: (u32, u32), whole: Option<(u32, u32)>) -> [f32; 2] {
    let (w, h) = (shown.0.max(1) as f32, shown.1.max(1) as f32);
    let k = whole.map_or(1.0, |(ww, wh)| ww.max(wh) as f32 / w.max(h)).max(1.0);
    [w * k, h * k]
}

/// A picture's bytes as the clipboard takes them: decoded, turned upright (its EXIF), RGBA.
pub fn clipboard_picture(bytes: &[u8]) -> Option<rune::ClipboardImage> {
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        picture.apply_orientation(o);
    }
    let rgba = picture.to_rgba8();
    rune::ClipboardImage::from_rgba(rgba.width(), rgba.height(), &rgba)
}

/// The line a chat gets when the person's safety number changed, at `ts`.
pub fn key_change_line(name: &str, aci: &str, ts: u64) -> Msg {
    Msg {
        id: format!("keychange-{ts}"),
        ts,
        sender: name.to_string(),
        sender_aci: aci.to_string(),
        mine: false,
        body: trf!("{name}的安全码已改变", "Your safety number with {name} has changed"),
        atts: Vec::new(),
        quote: None,
        preview: None,
        reactions: Vec::new(),
        status: Status::Received,
        expire_secs: 0,
        notice: true,
        ranges: Vec::new(),
        edited: false,
        deleted: false,
        extra: Extra::Notice(NoticeKind::Identity),
    }
}

/// Signal Desktop's words for a profile name change: by the name we call them (`title`) when
/// they're in the phone's contacts, else by the old name alone, as for a stranger.
pub fn name_change_text(title: &str, in_contacts: bool, old: &str, new: &str) -> String {
    if in_contacts {
        trf!("{title}已将其昵称从{old}更改为{new}。", "{title} changed their profile name from {old} to {new}.")
    } else {
        trf!("{old}已将其昵称更改为{new}。", "{old} changed their profile name to {new}.")
    }
}

/// The line a chat gets when `aci` (now called `title`) changed their profile name from `old`
/// to `new`, at `ts`. (The timeline words it again by what it knows of them.)
pub fn name_change_line(title: &str, aci: &str, old: &str, new: &str, ts: u64) -> Msg {
    Msg {
        id: format!("namechange-{ts}-{aci}"),
        ts,
        sender: title.to_string(),
        sender_aci: aci.to_string(),
        mine: false,
        body: name_change_text(title, true, old, new),
        atts: Vec::new(),
        quote: None,
        preview: None,
        reactions: Vec::new(),
        status: Status::Received,
        expire_secs: 0,
        notice: true,
        ranges: Vec::new(),
        edited: false,
        deleted: false,
        extra: Extra::NameChange { old: old.to_string(), new: new.to_string() },
    }
}

/// A poll, with every vote so far (each voter's latest).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Poll {
    pub question: String,
    pub options: Vec<String>,
    pub multiple: bool,
    pub ended: bool,
    /// (voter ACI, voter name, chosen options, the vote's count: higher replaces lower).
    pub votes: Vec<(String, String, Vec<u32>, u32)>,
}

impl Poll {
    pub fn count(&self, option: u32) -> usize {
        self.votes.iter().filter(|v| v.2.contains(&option)).count()
    }
    pub fn voters(&self) -> usize {
        self.votes.iter().filter(|v| !v.2.is_empty()).count()
    }
    pub fn mine<'a>(&'a self, me: &str) -> Option<&'a (String, String, Vec<u32>, u32)> {
        self.votes.iter().find(|v| v.0 == me)
    }
}

/// A shared contact card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContactCard {
    pub name: String,
    pub numbers: Vec<String>,
    pub emails: Vec<String>,
    pub organization: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RangeKind {
    Bold,
    Italic,
    Spoiler,
    Strike,
    Mono,
    Mention,
}

/// A byte range of a message body with its style.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
    pub kind: RangeKind,
    /// A mention's person (their ACI), so an edit can put the mention back as it was.
    pub mention: Option<String>,
}

/// A body range as Signal sends it: UTF-16 offsets into the body, a style or a mention.
#[derive(Clone, Debug, PartialEq)]
pub struct WireRange {
    pub start: u32,
    pub len: u32,
    pub style: Option<RangeKind>,
    pub mention: Option<String>,
}

/// What the composer holds, as Signal sends it: each mention (a byte range and the ACI) becomes
/// one U+FFFC with a mention range, and styles (byte ranges) map to UTF-16 offsets of the result.
pub fn compose_body(text: &str, styles: &[(usize, usize, RangeKind)], mentions: &[(usize, usize, String)]) -> (String, Vec<WireRange>) {
    let mut body = String::new();
    let mut ranges = Vec::new();
    // UTF-16 offset in `body` of every byte offset of `text` (inside a mention: its start).
    let mut at = vec![0u32; text.len() + 1];
    let mut u16pos = 0u32;
    let mut i = 0;
    while i < text.len() {
        if let Some((s, e, aci)) = mentions.iter().find(|(s, e, _)| *s == i && *e > *s && *e <= text.len()) {
            for slot in at.iter_mut().take(*e).skip(*s) {
                *slot = u16pos;
            }
            body.push('\u{FFFC}');
            ranges.push(WireRange { start: u16pos, len: 1, style: None, mention: Some(aci.clone()) });
            u16pos += 1;
            i = *e;
            continue;
        }
        let Some(c) = text[i..].chars().next() else { break };
        for b in 0..c.len_utf8() {
            at[i + b] = u16pos;
        }
        body.push(c);
        u16pos += c.len_utf16() as u32;
        i += c.len_utf8();
    }
    at[text.len()] = u16pos;
    for (s, e, kind) in styles {
        let (s, e) = ((*s).min(text.len()), (*e).min(text.len()));
        // A style ending inside a mention covers it whole.
        let end = mentions.iter().find(|(ms, me, _)| e > *ms && e < *me).map_or(at[e], |(_, me, _)| at[*me]);
        if end > at[s] {
            ranges.push(WireRange { start: at[s], len: end - at[s], style: Some(*kind), mention: None });
        }
    }
    (body, ranges)
}

#[cfg(test)]
mod compose_tests {
    use super::*;

    #[test]
    fn mentions_become_placeholders_and_styles_shift() {
        // "hi @Bob 看 bold"  — @Bob is a mention, "bold" is bold.
        let text = "hi @Bob 看 bold";
        let m = text.find("@Bob").unwrap();
        let b = text.find("bold").unwrap();
        let (body, ranges) = compose_body(text, &[(b, b + 4, RangeKind::Bold)], &[(m, m + 4, "aci-1".into())]);
        assert_eq!(body, "hi \u{FFFC} 看 bold");
        assert_eq!(ranges[0], WireRange { start: 3, len: 1, style: None, mention: Some("aci-1".into()) });
        // "hi ￼ 看 " is 7 UTF-16 units.
        assert_eq!(ranges[1], WireRange { start: 7, len: 4, style: Some(RangeKind::Bold), mention: None });
    }

    #[test]
    fn emoji_count_two_utf16_units() {
        let text = "😀x";
        let (_, ranges) = compose_body(text, &[(4, 5, RangeKind::Italic)], &[]);
        assert_eq!(ranges[0].start, 2);
    }
}

/// A body with Signal's mentions written in (`@名字` for each U+FFFC) and its styles mapped from
/// UTF-16 offsets to byte ranges.
pub fn styled_body(dm: &DataMessage, names: &Names) -> (String, Vec<TextRange>) {
    use presage::proto::body_range::{AssociatedValue, Style};
    let raw = dm.body.clone().unwrap_or_default();
    if dm.body_ranges.is_empty() {
        return (raw, Vec::new());
    }
    let mut mentions: HashMap<u32, (String, Uuid)> = HashMap::new();
    for r in &dm.body_ranges {
        let uuid = match &r.associated_value {
            Some(AssociatedValue::MentionAci(a)) => a.parse::<Uuid>().ok(),
            Some(AssociatedValue::MentionAciBinary(b)) => Uuid::from_slice(b).ok(),
            _ => None,
        };
        if let (Some(u), Some(start)) = (uuid, r.start) {
            mentions.insert(start, (names.name(&u), u));
        }
    }
    let mut out = String::with_capacity(raw.len());
    let mut at: Vec<(u32, usize)> = Vec::new();
    let mut ranges = Vec::new();
    let mut u16i = 0u32;
    for ch in raw.chars() {
        at.push((u16i, out.len()));
        match mentions.get(&u16i) {
            Some((name, aci)) if ch == '\u{FFFC}' => {
                let start = out.len();
                out.push('@');
                out.push_str(name);
                ranges.push(TextRange { start, end: out.len(), kind: RangeKind::Mention, mention: Some(aci.to_string()) });
            }
            _ => out.push(ch),
        }
        u16i += ch.len_utf16() as u32;
    }
    at.push((u16i, out.len()));
    let byte_at = |u: u32| at.iter().rev().find(|(x, _)| *x <= u).map_or(0, |(_, b)| *b);
    for r in &dm.body_ranges {
        let Some(AssociatedValue::Style(style)) = r.associated_value else { continue };
        let kind = match Style::try_from(style) {
            Ok(Style::Bold) => RangeKind::Bold,
            Ok(Style::Italic) => RangeKind::Italic,
            Ok(Style::Spoiler) => RangeKind::Spoiler,
            Ok(Style::Strikethrough) => RangeKind::Strike,
            Ok(Style::Monospace) => RangeKind::Mono,
            _ => continue,
        };
        let start = r.start.unwrap_or(0);
        let (a, b) = (byte_at(start), byte_at(start + r.length.unwrap_or(0)));
        if b > a {
            ranges.push(TextRange { start: a, end: b, kind, mention: None });
        }
    }
    (out, ranges)
}

/// An edit of an earlier message: thread, the edited message's sent time, its author, and the
/// new body with its ranges.
pub fn edit(content: &Content, names: &Names) -> Option<(Thread, u64, String, String, Vec<TextRange>)> {
    use presage::proto::EditMessage;
    let thread = Thread::try_from(content).ok()?;
    let (target, dm, author) = match &content.body {
        ContentBody::EditMessage(EditMessage { target_sent_timestamp: Some(t), data_message: Some(dm) }) => (*t, dm, content.metadata.sender.raw_uuid()),
        ContentBody::SynchronizeMessage(SyncMessage {
            content: Some(SyncContent::Sent(Sent { edit_message: Some(EditMessage { target_sent_timestamp: Some(t), data_message: Some(dm) }), .. })),
            ..
        }) => (*t, dm, names.me?),
        _ => return None,
    };
    let (body, ranges) = styled_body(dm, names);
    Some((thread, target, author.to_string(), body, ranges))
}

/// A delete-for-everyone: thread and the deleted message's sent time.
pub fn remote_delete(content: &Content, names: &Names) -> Option<(Thread, u64)> {
    let (dm, _) = data_message_of(content, names)?;
    let ts = dm.delete.as_ref()?.target_sent_timestamp?;
    Some((Thread::try_from(content).ok()?, ts))
}

/// What a deleted message leaves in the timeline.
/// A message deleted for everyone: its placeholder.
pub fn deleted_text() -> &'static str {
    tr!("此消息已删除", "This message was deleted")
}

impl Msg {
    /// Every attachment the message's row can show: its own, its quote's thumbnail and its
    /// link preview's image.
    pub fn pictures(&self) -> impl Iterator<Item = &Att> {
        self.atts.iter().chain(self.quote.as_ref().and_then(|q| q.thumb.as_ref())).chain(self.preview.as_ref().and_then(|p| p.image.as_ref()))
    }

    /// Deleted for everyone. Unless deleted messages are kept (`keep`, Settings → Privacy),
    /// what it said goes too, as in Signal: only the placeholder stays.
    pub fn mark_deleted(&mut self, keep: bool) {
        self.deleted = true;
        if !keep {
            self.forget_content();
        }
    }

    /// Leaves only "This message was deleted": no words, pictures, quote, link, reactions or
    /// poll.
    pub fn forget_content(&mut self) {
        self.body = deleted_text().into();
        self.atts.clear();
        self.quote = None;
        self.preview = None;
        self.reactions.clear();
        self.ranges.clear();
        self.edited = false;
        self.extra = Extra::None;
    }

    /// True when this deleted message has no preserved original content (only a blank
    /// placeholder remains, e.g. deleted before sr kept originals).
    pub fn is_deleted_placeholder(&self) -> bool {
        self.deleted
            && self.atts.is_empty()
            && self.quote.is_none()
            && self.preview.is_none()
            && matches!(self.extra, Extra::None)
            && (self.body.is_empty() || self.body == deleted_text() || self.body == admin_deleted_text())
    }

    /// One line for the thread list.
    pub fn preview(&self) -> String {
        let text = self.body.lines().next().unwrap_or_default();
        let line = match &self.extra {
            Extra::Poll(p) => trf!("📊 投票：{}", "📊 Poll: {}", p.question),
            Extra::Contacts(c) => trf!("[联系人] {}", "[Contact] {}", c.first().map(|c| c.name.as_str()).unwrap_or_default()),
            Extra::ViewOnce { .. } => if self.atts.iter().any(|a| a.kind == AttKind::Video) { tr!("[一次性视频]", "[View-once video]").into() } else { tr!("[一次性照片]", "[View-once photo]").into() },
            _ => match self.atts.first() {
                Some(a) if text.is_empty() => a.label(),
                Some(a) => format!("{} {text}", a.label()),
                None => text.to_string(),
            },
        };
        if self.deleted && !self.is_deleted_placeholder() {
            format!("{}{line}", tr!("[已删除] ", "[Deleted] "))
        } else {
            line
        }
    }
}

impl Msg {
    /// Inside a bubble: the clock time.
    pub fn time_label(&self) -> String {
        message_time(self.ts, now_millis())
    }
}

/// A message's time, as Signal writes it under the message (`formatTime`): "刚刚" in its first
/// minute, "N分钟" within the hour, then the clock time.
pub fn message_time(ts: u64, now: u64) -> String {
    const MINUTE: u64 = 60_000;
    match now.saturating_sub(ts) {
        d if d < MINUTE => tr!("刚刚", "Now").into(),
        d if d < 60 * MINUTE => trf!("{}分钟", "{}m", d / MINUTE),
        _ => local(ts).map(|t| t.format("%H:%M").to_string()).unwrap_or_default(),
    }
}

/// When the next of these times changes its words ("刚刚" → "1分钟" → … → the clock), if any
/// of them is within the hour: the earliest next whole minute after one of them.
pub fn next_time_change(now: u64, stamps: impl IntoIterator<Item = u64>) -> Option<u64> {
    const MINUTE: u64 = 60_000;
    stamps
        .into_iter()
        .filter(|ts| *ts <= now && now - ts < 60 * MINUTE)
        .map(|ts| now + MINUTE - (now - ts) % MINUTE)
        .min()
}

/// Web addresses in message text, as Signal makes them links: `http://`, `https://` and
/// `www.` ones (byte range, and the address to open). One ends at a space or a character that
/// isn't plain ASCII (Chinese text runs straight on), and leaves out the punctuation that
/// closes a sentence around it.
pub fn find_links(body: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let bytes = body.as_bytes();
    let lower = body.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        // Addresses start at a character, not inside one (Chinese is several bytes).
        if !body.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &lower[i..];
        let scheme = ["https://", "http://", "www."].into_iter().find(|p| rest.starts_with(p));
        // A word boundary before it ("awww.x" isn't one).
        let starts = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.' || bytes[i - 1] == b'/');
        let Some(scheme) = scheme.filter(|_| starts) else {
            i += 1;
            continue;
        };
        let mut end = i;
        while end < bytes.len() && bytes[end].is_ascii_graphic() && !matches!(bytes[end], b'<' | b'>' | b'"') {
            end += 1;
        }
        // Closing punctuation, and a bracket with no opening one inside.
        loop {
            let Some(&last) = bytes[i..end].last() else { break };
            let open = |o: u8| bytes[i..end].iter().filter(|b| **b == o).count();
            let unbalanced = match last {
                b')' => open(b'(') < open(b')'),
                b']' => open(b'[') < open(b']'),
                _ => false,
            };
            if matches!(last, b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\'' | b'*' | b'_') || unbalanced {
                end -= 1;
            } else {
                break;
            }
        }
        let text = &body[i..end];
        // Something after the scheme, and a dot in a www. host.
        let host = &text[scheme.len().min(text.len())..];
        let ok = !host.is_empty() && (scheme != "www." || host.split('/').next().is_some_and(|h| h.contains('.') && !h.ends_with('.')));
        if ok {
            let url = if scheme == "www." { format!("https://{text}") } else { text.to_string() };
            out.push((i..end, url));
            i = end;
        } else {
            i += scheme.len();
        }
    }
    out
}

fn local(ts: u64) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone as _;
    chrono::Local.timestamp_millis_opt(ts as i64).single()
}

fn weekday(i: usize) -> &'static str {
    match i {
        0 => tr!("周一", "Mon"),
        1 => tr!("周二", "Tue"),
        2 => tr!("周三", "Wed"),
        3 => tr!("周四", "Thu"),
        4 => tr!("周五", "Fri"),
        5 => tr!("周六", "Sat"),
        _ => tr!("周日", "Sun"),
    }
}

/// Thread list time: "刚刚", "43分钟", "12:47", "昨天", "周一", "11月3日", "2025/11/3".
pub fn list_time(ts: u64) -> String {
    use chrono::Datelike as _;
    if ts == 0 {
        return String::new();
    }
    let Some(t) = local(ts) else { return String::new() };
    let now = chrono::Local::now();
    let mins = (now - t).num_minutes();
    let days = (now.date_naive() - t.date_naive()).num_days();
    match () {
        _ if (0..1).contains(&mins) => tr!("刚刚", "Now").into(),
        _ if (1..60).contains(&mins) => trf!("{mins}分钟", "{mins} min"),
        _ if days == 0 => t.format("%H:%M").to_string(),
        _ if days == 1 => tr!("昨天", "Yesterday").into(),
        _ if (2..7).contains(&days) => weekday(t.weekday().num_days_from_monday() as usize).into(),
        _ if t.year() == now.year() => trf!("{}月{}日", "{}/{}", t.month(), t.day()),
        _ => format!("{}/{}/{}", t.year(), t.month(), t.day()),
    }
}

/// Day separator in the timeline: "今天", "昨天", "周一", "11月3日".
pub fn day_label(ts: u64) -> String {
    use chrono::Datelike as _;
    let Some(t) = local(ts) else { return String::new() };
    let now = chrono::Local::now();
    match (now.date_naive() - t.date_naive()).num_days() {
        0 => tr!("今天", "Today").into(),
        1 => tr!("昨天", "Yesterday").into(),
        d if (2..7).contains(&d) => weekday(t.weekday().num_days_from_monday() as usize).into(),
        _ if t.year() == now.year() => trf!("{}月{}日", "{}/{}", t.month(), t.day()),
        _ => trf!("{}年{}月{}日", "{}/{}/{}", t.year(), t.month(), t.day()),
    }
}

pub fn same_day(a: u64, b: u64) -> bool {
    matches!((local(a), local(b)), (Some(x), Some(y)) if x.date_naive() == y.date_naive())
}

/// Names known for senders, by ACI.
#[derive(Default, Clone)]
pub struct Names {
    pub me: Option<Uuid>,
    pub by_uuid: HashMap<Uuid, String>,
    /// Group identifier (what typing messages carry) → master key (what threads use).
    pub group_ids: HashMap<Vec<u8>, [u8; 32]>,
}

impl Names {
    pub fn name(&self, uuid: &Uuid) -> String {
        if self.me.as_ref() == Some(uuid) {
            return tr!("我", "Me").into();
        }
        self.by_uuid.get(uuid).cloned().unwrap_or_else(|| {
            let s = uuid.to_string();
            format!("{}…", &s[..8])
        })
    }
}

/// A message to show in `content` (text, attachments, sticker), with its thread, or `None` for
/// everything else (receipts, typing, calls, reactions, edits: not shown in this version).
pub fn text_message(content: &Content, names: &Names) -> Option<(Thread, Msg)> {
    let thread = Thread::try_from(content).ok()?;
    let sender_uuid = content.metadata.sender.raw_uuid();
    let ts = content.timestamp();
    let (dm, mine) = match &content.body {
        ContentBody::DataMessage(dm) => (dm, names.me.as_ref() == Some(&sender_uuid)),
        ContentBody::SynchronizeMessage(SyncMessage {
            content: Some(SyncContent::Sent(Sent { message: Some(dm), .. })),
            ..
        }) => (dm, true),
        _ => return None,
    };
    let sender = if mine { tr!("我", "Me").into() } else { names.name(&sender_uuid) };
    let expire_secs = dm.expire_timer.unwrap_or(0);
    // A timer change: Signal's event line ("你将限时消息设置为 1 天").
    if dm.flags.unwrap_or(0) & data_message::Flags::ExpirationTimerUpdate as u32 != 0 {
        let who = if mine { tr!("你", "You").to_string() } else { sender.clone() };
        let body = if expire_secs == 0 { trf!("{who}关闭了限时消息", "{who} turned off disappearing messages") } else { trf!("{who}将限时消息设置为 {}", "{who} set disappearing messages to {}", timer_label(expire_secs)) };
        let id = format!("{ts}-{sender_uuid}");
        let msg = Msg { id, ts, sender, sender_aci: sender_uuid.to_string(), mine, body, atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Received, expire_secs: 0, notice: true, ranges: Vec::new(), edited: false, deleted: false, extra: Extra::None };
        return Some((thread, msg));
    }
    let who = if mine { tr!("你", "You").to_string() } else { sender.clone() };
    let line = |body: String, extra: Extra| Msg {
        id: format!("{ts}-{sender_uuid}"),
        ts,
        sender: sender.clone(),
        sender_aci: sender_uuid.to_string(),
        mine,
        body,
        atts: Vec::new(),
        quote: None,
        preview: None,
        reactions: Vec::new(),
        status: Status::Received,
        expire_secs: 0,
        notice: true,
        ranges: Vec::new(),
        edited: false,
        deleted: false,
        extra,
    };
    // Votes and admin deletes change other messages (applied where history is built).
    if dm.poll_vote.is_some() || dm.admin_delete.is_some() {
        return None;
    }
    if dm.poll_terminate.is_some() {
        return Some((thread, line(trf!("{who}结束了投票", "{who} ended the poll"), Extra::Notice(NoticeKind::Poll))));
    }
    if let Some(p) = &dm.pin_message {
        use data_message::pin_message::PinDuration;
        let target_aci = p.target_author_aci_binary.as_deref().and_then(|b| Uuid::from_slice(b).ok())?.to_string();
        let until = match p.pin_duration {
            Some(PinDuration::PinDurationSeconds(secs)) if secs > 0 => Some(ts + u64::from(secs) * 1000),
            _ => None,
        };
        return Some((thread, line(trf!("{who}置顶了一条消息", "{who} pinned a message"), Extra::Pin { target_ts: p.target_sent_timestamp?, target_aci, pinned: true, until })));
    }
    if let Some(p) = &dm.unpin_message {
        let target_aci = p.target_author_aci_binary.as_deref().and_then(|b| Uuid::from_slice(b).ok())?.to_string();
        return Some((thread, line(trf!("{who}取消置顶了一条消息", "{who} unpinned a message"), Extra::Pin { target_ts: p.target_sent_timestamp?, target_aci, pinned: false, until: None })));
    }
    if dm.group_call_update.is_some() {
        return Some((thread, line(trf!("{who}发起了群组通话", "{who} started a group call"), Extra::Notice(NoticeKind::Call))));
    }
    if dm.payment.is_some() {
        return Some((thread, line(trf!("{who}发送了一笔付款，请在手机上查看", "{who} sent a payment; see it on your phone"), Extra::Notice(NoticeKind::Group))));
    }
    if dm.gift_badge.is_some() {
        return Some((thread, line(trf!("{who}赠送了一枚徽章，请在手机上查看", "{who} gifted a badge; see it on your phone"), Extra::Notice(NoticeKind::Group))));
    }
    if let Some(p) = &dm.poll_create {
        let poll = Poll { question: p.question.clone().unwrap_or_default(), options: p.options.clone(), multiple: p.allow_multiple.unwrap_or(false), ended: false, votes: Vec::new() };
        let mut m = line(String::new(), Extra::Poll(poll));
        m.notice = false;
        m.status = if mine { Status::Sent } else { Status::Received };
        m.expire_secs = expire_secs;
        return Some((thread, m));
    }
    let (body, ranges) = styled_body(dm, names);
    let atts = atts_of(dm);
    if body.is_empty() && atts.is_empty() && dm.contact.is_empty() {
        // A group update ("X 添加了 Y", "X 修改了群名"…).
        if let Some(text) = group_change_line(dm, names) {
            return Some((thread, line(text, Extra::Notice(NoticeKind::Group))));
        }
        return None;
    }
    let extra = if dm.is_view_once == Some(true) && !atts.is_empty() {
        Extra::ViewOnce { viewed: false }
    } else if !dm.contact.is_empty() {
        Extra::Contacts(dm.contact.iter().map(contact_card).collect())
    } else {
        Extra::None
    };
    let id = format!("{ts}-{sender_uuid}");
    let sender_aci = sender_uuid.to_string();
    let quote = dm.quote.as_ref().and_then(|q| {
        let target = aci_of(q.author_aci.as_ref(), q.author_aci_binary.as_ref())?;
        let first = q.attachments.first();
        let (text, label) = match (&q.text, first) {
            (Some(t), _) if !t.is_empty() => (t.clone(), false),
            (_, Some(a)) => (kind_label(a.content_type.as_deref().unwrap_or(""), a.file_name.as_deref()), true),
            _ => (String::new(), false),
        };
        let thumb = first.and_then(|a| a.thumbnail.as_ref()).map(|p| Att { kind: AttKind::Image, ..Att::from_pointer(p, false) });
        let author = if names.me.as_ref() == Some(&target) { tr!("您", "You").to_string() } else { names.name(&target) };
        Some(Quote { target_ts: q.id?, target_aci: target.to_string(), author, text, label, thumb })
    });
    let preview = dm.preview.iter().find_map(|p| {
        let url = p.url.clone()?;
        Some(LinkPreview {
            title: p.title.clone().unwrap_or_default(),
            description: p.description.clone().unwrap_or_default(),
            image: p.image.as_ref().map(|i| Att { kind: AttKind::Image, ..Att::from_pointer(i, false) }),
            url,
        })
    });
    Some((thread, Msg { id, ts, sender, sender_aci, mine, body, atts, quote, preview, reactions: Vec::new(), status: if mine { Status::Sent } else { Status::Received }, expire_secs, notice: false, ranges, edited: false, deleted: false, extra }))
}

fn contact_card(c: &data_message::Contact) -> ContactCard {
    let name = c.name.as_ref().map(|n| {
        let full = [n.family_name.as_deref(), n.given_name.as_deref()].into_iter().flatten().collect::<Vec<_>>().join("");
        if full.is_empty() { n.nickname.clone().unwrap_or_default() } else { full }
    });
    ContactCard {
        name: name.filter(|n| !n.is_empty()).or_else(|| c.organization.clone()).unwrap_or_else(|| tr!("联系人", "Contact").into()),
        numbers: c.number.iter().filter_map(|p| p.value.clone()).collect(),
        emails: c.email.iter().filter_map(|e| e.value.clone()).collect(),
        organization: c.organization.clone().unwrap_or_default(),
    }
}

/// The event line for a group update carried in a message: who did what, as Signal words it.
fn group_change_line(dm: &DataMessage, names: &Names) -> Option<String> {
    use presage::libsignal_service::groups_v2::{GroupChange as C, GroupOperations, Role};
    use presage::libsignal_service::prelude::ProtobufMessage as _;
    use presage::libsignal_service::zkgroup::groups::{GroupMasterKey, GroupSecretParams};
    let ctx = dm.group_v2.as_ref()?;
    let master: [u8; 32] = ctx.master_key.as_deref()?.try_into().ok()?;
    let change = presage::proto::GroupChange::decode(ctx.group_change.as_deref()?).ok()?;
    let ops = GroupOperations::new(GroupSecretParams::derive_from_master_key(GroupMasterKey::new(master)));
    let changes = ops.decrypt_group_change(change).ok()?;
    let name = |u: Uuid| if names.me == Some(u) { tr!("你", "You").to_string() } else { names.name(&u) };
    let editor_uuid: Uuid = changes.editor.into();
    let editor = name(editor_uuid);
    let mut lines: Vec<String> = Vec::new();
    for c in &changes.changes {
        let line = match c {
            C::NewMember(m) => {
                let u: Uuid = m.aci.into();
                if u == editor_uuid { trf!("{editor}通过邀请链接加入了群组", "{editor} joined via the group link") } else { trf!("{editor}添加了{}", "{editor} added {}", name(u)) }
            }
            C::DeleteMember(aci) => {
                let u: Uuid = (*aci).into();
                if u == editor_uuid { trf!("{}退出了群组", "{} left the group", name(u)) } else { trf!("{editor}将{}移出了群组", "{editor} removed {}", name(u)) }
            }
            C::ModifyMemberRole { aci, role } => {
                let who = name((*aci).into());
                if *role == Role::Administrator { trf!("{editor}将{who}设为管理员", "{editor} made {who} an admin") } else { trf!("{editor}取消了{who}的管理员身份", "{editor} revoked admin from {who}") }
            }
            C::NewPendingMember(_) => trf!("{editor}邀请了 1 人加入群组", "{editor} invited 1 person"),
            C::DeletePendingMember(_) => trf!("{editor}撤销了一个邀请", "{editor} revoked an invitation"),
            C::PromotePendingMember { address, .. } => trf!("{}接受邀请加入了群组", "{} accepted the invitation", name(address.raw_uuid())),
            C::Title(t) => trf!("{editor}将群名改为“{t}”", "{editor} renamed the group to “{t}”"),
            C::Avatar(_) => trf!("{editor}更换了群头像", "{editor} changed the group photo"),
            C::Timer(Some(t)) if t.duration > 0 => trf!("{editor}将限时消息设置为 {}", "{editor} set disappearing messages to {}", timer_label(t.duration)),
            C::Timer(_) => trf!("{editor}关闭了限时消息", "{editor} turned off disappearing messages"),
            C::Description(Some(_)) => trf!("{editor}修改了群简介", "{editor} changed the group description"),
            C::Description(None) => trf!("{editor}删除了群简介", "{editor} removed the group description"),
            C::AttributeAccess(_) | C::MemberAccess(_) => trf!("{editor}修改了群组权限", "{editor} changed the group permissions"),
            C::InviteLinkAccess(_) => trf!("{editor}修改了邀请链接设置", "{editor} changed the group link settings"),
            C::InviteLinkPassword(_) => trf!("{editor}重置了邀请链接", "{editor} reset the group link"),
            C::NewRequestingMember(r) => trf!("{}申请加入群组", "{} asked to join", name(r.aci.into())),
            C::DeleteRequestingMember(aci) => {
                let u: Uuid = (*aci).into();
                if u == editor_uuid { trf!("{}撤回了入群申请", "{} withdrew their request to join", name(u)) } else { trf!("{editor}拒绝了{}的入群申请", "{editor} declined {}'s request to join", name(u)) }
            }
            C::PromoteRequestingMember { aci, .. } => trf!("{editor}批准了{}的入群申请", "{editor} approved {}'s request to join", name((*aci).into())),
            C::AnnouncementOnly(true) => trf!("{editor}设置为仅管理员可发消息", "{editor} let only admins send messages"),
            C::AnnouncementOnly(false) => trf!("{editor}设置为所有成员可发消息", "{editor} let all members send messages"),
            _ => continue,
        };
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    (!lines.is_empty()).then(|| lines.join(tr!("；", "; ")))
}

/// A vote, poll end or admin delete: it changes another message.
#[derive(Clone, Debug)]
pub enum Aimed {
    Vote { target_ts: u64, target_aci: String, voter_aci: String, voter: String, options: Vec<u32>, count: u32 },
    End { target_ts: u64, author_aci: String },
    AdminDelete { target_ts: u64, target_aci: String },
}

pub fn aimed(content: &Content, names: &Names) -> Option<(Thread, Aimed)> {
    let thread = Thread::try_from(content).ok()?;
    let (dm, mine) = data_message_of(content, names)?;
    let sender = content.metadata.sender.raw_uuid();
    let uuid = |b: &Option<Vec<u8>>| b.as_deref().and_then(|b| Uuid::from_slice(b).ok()).map(|u| u.to_string());
    if let Some(v) = &dm.poll_vote {
        let voter = if mine { tr!("你", "You").to_string() } else { names.name(&sender) };
        return Some((thread, Aimed::Vote { target_ts: v.target_sent_timestamp?, target_aci: uuid(&v.target_author_aci_binary)?, voter_aci: sender.to_string(), voter, options: v.option_indexes.clone(), count: v.vote_count.unwrap_or(0) }));
    }
    if let Some(t) = &dm.poll_terminate {
        return Some((thread, Aimed::End { target_ts: t.target_sent_timestamp?, author_aci: sender.to_string() }));
    }
    if let Some(d) = &dm.admin_delete {
        return Some((thread, Aimed::AdminDelete { target_ts: d.target_sent_timestamp?, target_aci: uuid(&d.target_author_aci_binary)? }));
    }
    None
}

pub fn admin_deleted_text() -> &'static str {
    tr!("此消息已被管理员删除", "An admin deleted this message")
}

/// Apply a vote, poll end or admin delete to the messages it aims at; whether one changed.
pub fn apply_aimed(msgs: &mut [Msg], a: &Aimed) -> bool {
    match a {
        Aimed::Vote { target_ts, target_aci, voter_aci, voter, options, count } => {
            let Some(m) = msgs.iter_mut().find(|m| m.ts == *target_ts && m.sender_aci == *target_aci) else { return false };
            let Extra::Poll(p) = &mut m.extra else { return false };
            match p.votes.iter_mut().find(|v| v.0 == *voter_aci) {
                Some(v) if v.3 > *count => return false,
                Some(v) => *v = (voter_aci.clone(), voter.clone(), options.clone(), *count),
                None => p.votes.push((voter_aci.clone(), voter.clone(), options.clone(), *count)),
            }
            true
        }
        Aimed::End { target_ts, author_aci } => {
            let Some(m) = msgs.iter_mut().find(|m| m.ts == *target_ts && m.sender_aci == *author_aci) else { return false };
            let Extra::Poll(p) = &mut m.extra else { return false };
            p.ended = true;
            true
        }
        Aimed::AdminDelete { target_ts, target_aci } => {
            let Some(m) = msgs.iter_mut().find(|m| m.ts == *target_ts && m.sender_aci == *target_aci) else { return false };
            m.deleted = true;
            true
        }
    }
}

/// Whether a call's line (`call_line`'s words, in either language) is a video call's.
pub fn is_video_call_line(body: &str) -> bool {
    body.contains("视频") || body.contains("video")
}

/// A call in `content`: someone's offer, or a call the phone recorded (answered, missed,
/// outgoing). The row id is the call's, so an offer and its record make one line.
pub fn call_line(content: &Content, names: &Names) -> Option<(Option<Thread>, Msg)> {
    use presage::proto::sync_message::call_event::{Direction, Event as E, Type};
    let ts = content.timestamp();
    let (id, body, kind, thread) = match &content.body {
        ContentBody::CallMessage(cm) => {
            let offer = cm.offer.as_ref()?;
            let video = offer.r#type == Some(presage::proto::call_message::offer::Type::OfferVideoCall as i32);
            // In their chat, so without their name (Signal's words).
            (offer.id?, if video { tr!("视频来电", "Incoming video call") } else { tr!("语音来电", "Incoming voice call") }.to_string(), NoticeKind::Call, Thread::try_from(content).ok())
        }
        ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::CallEvent(ev)), .. }) => {
            let event = ev.event.unwrap_or(0);
            if event == E::Delete as i32 {
                return None;
            }
            let kind_ = ev.r#type.unwrap_or(0);
            let what = if kind_ == Type::VideoCall as i32 { tr!("视频", "video") } else if kind_ == Type::GroupCall as i32 || kind_ == Type::AdHocCall as i32 { tr!("群组", "group") } else { tr!("语音", "voice") };
            let outgoing = ev.direction == Some(Direction::Outgoing as i32);
            let answered = event != E::NotAccepted as i32;
            // Signal Desktop's words for a call's line.
            let (body, kind) = match (outgoing, answered) {
                (true, true) => (trf!("拨出{what}通话", "Outgoing {what} call"), NoticeKind::CallOut),
                (true, false) => (trf!("未接{what}通话", "Unanswered {what} call"), NoticeKind::CallOut),
                (false, false) => (trf!("未接{what}来电", "Missed {what} call"), NoticeKind::MissedCall),
                (false, true) => (trf!("{what}来电", "Incoming {what} call"), NoticeKind::Call),
            };
            let thread = ev.conversation_id.as_deref().and_then(|c| Uuid::from_slice(c).ok()).map(|u| Thread::Contact(presage::libsignal_service::protocol::ServiceId::Aci(u.into())));
            (ev.call_id?, body, kind, thread)
        }
        _ => return None,
    };
    let sender = content.metadata.sender.raw_uuid();
    let msg = Msg {
        id: format!("call-{id}"),
        ts,
        sender: names.name(&sender),
        sender_aci: sender.to_string(),
        mine: false,
        body,
        atts: Vec::new(),
        quote: None,
        preview: None,
        reactions: Vec::new(),
        status: Status::Received,
        expire_secs: 0,
        notice: true,
        ranges: Vec::new(),
        edited: false,
        deleted: false,
        extra: Extra::Notice(kind),
    };
    Some((thread, msg))
}

/// A reaction in `content` (ours from another device included), with its thread.
pub fn reaction(content: &Content, names: &Names) -> Option<(Thread, React)> {
    let thread = Thread::try_from(content).ok()?;
    let sender = content.metadata.sender.raw_uuid();
    let dm = match &content.body {
        ContentBody::DataMessage(dm) => dm,
        ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::Sent(Sent { message: Some(dm), .. })), .. }) => dm,
        _ => return None,
    };
    let r = dm.reaction.as_ref()?;
    let target = aci_of(r.target_author_aci.as_ref(), r.target_author_aci_binary.as_ref())?;
    Some((thread, React {
        emoji: r.emoji.clone().unwrap_or_default(),
        remove: r.remove.unwrap_or(false),
        target_aci: target.to_string(),
        target_ts: r.target_sent_timestamp?,
        reactor_aci: sender.to_string(),
        reactor: names.name(&sender),
    }))
}

/// Someone started or stopped typing: (thread key, their name, started).
/// Someone started or stopped typing: the thread, their name and ACI, and which.
pub fn typing(content: &Content, names: &Names) -> Option<(String, String, String, bool)> {
    let ContentBody::TypingMessage(t) = &content.body else { return None };
    let sender = content.metadata.sender.raw_uuid();
    if names.me.as_ref() == Some(&sender) {
        return None;
    }
    let thread = match &t.group_id {
        Some(id) => Thread::Group(*names.group_ids.get(id)?),
        None => Thread::Contact(content.metadata.sender),
    };
    let started = t.action.unwrap_or(0) == presage::proto::typing_message::Action::Started as i32;
    Some((thread_key(&thread), names.name(&sender), sender.to_string(), started))
}

/// Our other device read these messages: (sender ACI, sent timestamp).
pub fn read_sync(content: &Content, names: &Names) -> Option<Vec<(Uuid, u64)>> {
    if names.me.as_ref() != Some(&content.metadata.sender.raw_uuid()) {
        return None;
    }
    let ContentBody::SynchronizeMessage(SyncMessage { read, .. }) = &content.body else { return None };
    let out: Vec<(Uuid, u64)> = read
        .iter()
        .filter_map(|r| {
            let aci = r.sender_aci.as_deref().and_then(|a| Uuid::parse_str(a).ok())
                .or_else(|| r.sender_aci_binary.as_deref().and_then(|b| Uuid::from_slice(b).ok()))?;
            Some((aci, r.timestamp?))
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

/// Our phone answered a message request: (thread key, accepted).
pub fn request_answered(content: &Content, names: &Names) -> Option<(String, bool)> {
    use presage::proto::sync_message::message_request_response::Type;
    if names.me.as_ref() != Some(&content.metadata.sender.raw_uuid()) {
        return None;
    }
    let ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::MessageRequestResponse(r)), .. }) = &content.body else { return None };
    let key = match (&r.thread_aci, &r.group_id) {
        (Some(aci), _) => format!("c:{aci}"),
        _ => return None,
    };
    Some((key, r.r#type == Some(Type::Accept as i32)))
}

/// Our other device opened a view-once message: its row id.
pub fn view_once_opened(content: &Content, names: &Names) -> Option<String> {
    if names.me.as_ref() != Some(&content.metadata.sender.raw_uuid()) {
        return None;
    }
    let ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::ViewOnceOpen(v)), .. }) = &content.body else { return None };
    let sender = v.sender_aci.as_deref().and_then(|a| Uuid::parse_str(a).ok()).or_else(|| v.sender_aci_binary.as_deref().and_then(|b| Uuid::from_slice(b).ok()))?;
    Some(format!("{}-{sender}", v.timestamp?))
}

/// A delivery or read receipt from someone else for messages we sent at `timestamps`.
pub fn receipt(content: &Content, names: &Names) -> Option<(Status, Vec<u64>)> {
    if names.me.as_ref() == Some(&content.metadata.sender.raw_uuid()) {
        return None;
    }
    let ContentBody::ReceiptMessage(ReceiptMessage { r#type, timestamp }) = &content.body else { return None };
    let status = match receipt_message::Type::try_from(r#type.unwrap_or_default()) {
        Ok(receipt_message::Type::Delivery) => Status::Delivered,
        Ok(receipt_message::Type::Read | receipt_message::Type::Viewed) => Status::Read,
        Err(_) => return None,
    };
    Some((status, timestamp.clone()))
}

pub fn now_millis() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Receipts are per message, but opening a chat reads everything in it: when a later message
/// of ours is read (or delivered), the earlier ones are too. Fill states the record lacks.
pub fn carry_receipts_back(msgs: &mut [Msg]) {
    let mut best = Status::Sent;
    for m in msgs.iter_mut().rev().filter(|m| m.mine) {
        if m.status.rank() > best.rank() {
            best = m.status.clone();
        } else if m.status.rank() > 0 {
            m.status.advance(best.clone());
        }
    }
}

/// One sticker of a pack, by pack id and sticker id (hex pack id, as Signal's URLs write it).
#[derive(Clone, Debug, PartialEq)]
pub struct StickerRef {
    pub pack_id: String,
    pub pack_key: String,
    pub id: u32,
    pub emoji: String,
}

impl StickerRef {
    /// Image key in `State::images`.
    pub fn key(&self) -> String {
        format!("stk:{}:{}", self.pack_id, self.id)
    }
}

/// A sticker pack for the picker: installed, or met in a chat.
#[derive(Clone, Debug)]
pub struct PackView {
    pub id: String,
    pub title: String,
    pub author: String,
    pub cover: Option<StickerRef>,
    pub stickers: Vec<StickerRef>,
    /// In the account's installed packs (the picker's shelf, here and on the phone).
    pub installed: bool,
}

/// A pack's link, as Signal's "链接" copies it (hex id and key).
pub fn sticker_link(pack_id: &str, pack_key: &str) -> String {
    format!("https://signal.art/addstickers#pack_id={pack_id}&pack_key={pack_key}")
}

/// The sticker in a message, if any (pack, key, id, emoji).
pub fn sticker_of(dm: &DataMessage) -> Option<StickerRef> {
    let s = dm.sticker.as_ref()?;
    Some(StickerRef {
        pack_id: hex::encode(s.pack_id.as_ref()?),
        pack_key: hex::encode(s.pack_key.as_ref()?),
        id: s.sticker_id?,
        emoji: s.emoji.clone().unwrap_or_default(),
    })
}

/// Fill delivery states the record lacks for messages from before this device was linked (the
/// history transfer carried none): a reply from the other side means they opened the chat, so
/// they read ours before it; anything older than the link was delivered.
pub fn infer_old_receipts(msgs: &mut [Msg], linked_at: u64) {
    let mut replied = false;
    for m in msgs.iter_mut().rev() {
        if !m.mine {
            replied = true;
            continue;
        }
        if m.ts >= linked_at || m.status != Status::Sent {
            continue;
        }
        m.status = if replied { Status::Read } else { Status::Delivered };
    }
}

/// The data message in `content` (ours via a sync transcript too), and whether it is ours.
pub fn data_message_of<'a>(content: &'a Content, names: &Names) -> Option<(&'a DataMessage, bool)> {
    match &content.body {
        ContentBody::DataMessage(dm) => Some((dm, names.me.as_ref() == Some(&content.metadata.sender.raw_uuid()))),
        ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::Sent(Sent { message: Some(dm), .. })), .. }) => Some((dm, true)),
        _ => None,
    }
}

/// How many emoji `text` is, if it is nothing but emoji (spaces allowed): Signal draws one to
/// five of them large, without a bubble.
pub fn emoji_only_count(text: &str) -> Option<usize> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let mut n = 0;
    let mut i = 0;
    while i < t.len() {
        let rest = &t[i..];
        if let Some(c) = rest.chars().next()
            && c.is_whitespace()
        {
            i += c.len_utf8();
            continue;
        }
        // Longest emoji sequence starting here (ZWJ families and flags run long).
        let mut ends: Vec<usize> = rest.char_indices().map(|(j, c)| j + c.len_utf8()).take(12).collect();
        ends.reverse();
        let len = ends.into_iter().find(|&e| emojis::get(&rest[..e]).is_some())?;
        i += len;
        n += 1;
        if n > 5 {
            return None;
        }
    }
    Some(n)
}

#[cfg(test)]
mod emoji_tests {
    use super::emoji_only_count;

    #[test]
    fn counts_emoji_only_text() {
        assert_eq!(emoji_only_count("😅"), Some(1));
        assert_eq!(emoji_only_count("😀 😀"), Some(2));
        assert_eq!(emoji_only_count("❤️"), Some(1));
        assert_eq!(emoji_only_count("👨‍👩‍👧‍👦"), Some(1));
        assert_eq!(emoji_only_count("🇨🇳👍"), Some(2));
        assert_eq!(emoji_only_count("好😀"), None);
        assert_eq!(emoji_only_count("😀😀😀😀😀😀"), None);
        assert_eq!(emoji_only_count(""), None);
    }
}

/// A chat folder from the phone (Signal's folder tabs over the chat list).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    pub name: String,
    pub position: u32,
    pub only_unread: bool,
    pub show_muted: bool,
    pub all_individual: bool,
    pub all_groups: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

impl Folder {
    /// Whether a chat (key, group?, unread?, muted?) belongs in it.
    pub fn holds(&self, key: &str, group: bool, unread: bool, muted: bool) -> bool {
        if self.exclude.iter().any(|k| k == key) || (self.only_unread && !unread) || (!self.show_muted && muted) {
            return false;
        }
        (group && self.all_groups) || (!group && self.all_individual) || self.include.iter().any(|k| k == key)
    }
}

/// Per-chat state from Signal's storage service (as the phone set it).
#[derive(Clone, Debug, Default)]
pub struct ChatSync {
    /// Muted until this time (ms); `u64::MAX`-ish for "always".
    pub muted_until: u64,
    pub archived: bool,
    pub nickname: Option<String>,
    pub blocked: bool,
    /// Accepted (our profile shared): not a message request.
    pub whitelisted: bool,
    /// A person the phone's contacts have a name for (Signal's `isInSystemContacts`).
    pub in_contacts: bool,
}

/// A person's name from its two halves, as Signal Desktop writes it (`combineNames`): family
/// name first and no space when both are all Chinese, Japanese or Korean (閒人 + 老王 →
/// 閒人老王), else "given family".
pub fn combine_names(given: &str, family: &str) -> String {
    let (given, family) = (given.trim(), family.trim());
    match (given.is_empty(), family.is_empty()) {
        (true, _) => family.to_string(),
        (false, true) => given.to_string(),
        _ if all_cjkv(family) && all_cjkv(given) => format!("{family}{given}"),
        _ => format!("{given} {family}"),
    }
}

/// Every character CJK, kana or hangul (or a space), by Signal Desktop's ranges.
fn all_cjkv(name: &str) -> bool {
    name.chars().all(|c| {
        matches!(c as u32,
            0x20
            | 0x1100..=0x11FF // Hangul Jamo
            | 0x2E80..=0x2EFF // CJK Radicals Supplement
            | 0x2F00..=0x2FDF // Kangxi Radicals
            | 0x2FF0..=0x2FFF // Ideographic Description Characters
            | 0x3000..=0x303F // CJK Symbols and Punctuation
            | 0x3040..=0x309F // Hiragana
            | 0x30A0..=0x30FF // Katakana
            | 0x3130..=0x318F // Hangul Compatibility Jamo
            | 0x31C0..=0x31EF // CJK Strokes
            | 0x31F0..=0x31FF // Katakana Phonetic Extensions
            | 0x3200..=0x32FF // Enclosed CJK Letters and Months
            | 0x3300..=0x33FF // CJK Compatibility
            | 0x3400..=0x4DBF // Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xA960..=0xA97F // Hangul Jamo Extended-A
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xD7B0..=0xD7FF // Hangul Jamo Extended-B
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0xFE30..=0xFE4F // CJK Compatibility Forms
            | 0x20000..=0x2EBEF // Extensions B to F
            | 0x2F800..=0x2FA1F // Compatibility Ideographs Supplement
            | 0x30000..=0x323AF) // Extensions G and H
    })
}

/// A group member's label (Signal's per-group tag, set by the member), as Signal shows it:
/// its emoji, then its words. `None` when it has no words.
pub fn member_label(words: Option<&str>, emoji: Option<&str>) -> Option<String> {
    let words = words.map(str::trim).filter(|w| !w.is_empty())?;
    Some(match emoji.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => format!("{e} {words}"),
        None => words.to_string(),
    })
}

/// One member row on a group's details page.
#[derive(Clone, Debug)]
pub struct MemberRow {
    pub key: String,
    pub name: String,
    pub admin: bool,
    /// The group's member label (Signal's newer per-group tag).
    pub label: String,
    pub me: bool,
}

/// A Giphy result: its still and preview (small, for the grid) and the GIF itself (to send).
#[derive(Clone, Debug, PartialEq)]
pub struct Gif {
    pub id: String,
    pub title: String,
    pub still: String,
    pub preview: String,
    pub preview_size: (u32, u32),
    pub mp4: String,
    pub size: (u32, u32),
}

/// How files go out: as files, as one voice message, or as one GIF (a looping silent MP4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SendKind {
    Files,
    Voice,
    Gif(u32, u32),
}

/// A message found by search.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub thread: String,
    /// The timeline row's id (`Msg::id`).
    pub id: String,
    pub ts: u64,
    pub sender: String,
    pub sender_aci: String,
    pub mine: bool,
    pub body: String,
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Where `needle` first appears in `hay`, ignoring case, as a char index.
fn find_folded(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()].iter().zip(needle).all(|(a, b)| fold(*a) == *b))
}

/// Whether `body` contains `query`, ignoring case and surrounding spaces.
pub fn contains_folded(body: &str, query: &str) -> bool {
    let needle: Vec<char> = query.trim().chars().map(fold).collect();
    let hay: Vec<char> = body.chars().collect();
    find_folded(&hay, &needle).is_some()
}

/// A search result's line: the text around the first match on one line (a little before it,
/// more after), and the match's byte range in that line.
pub fn snippet(body: &str, query: &str) -> (String, Option<(usize, usize)>) {
    const BEFORE: usize = 10;
    const LINE: usize = 80;
    let flat: Vec<char> = body.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    let needle: Vec<char> = query.trim().chars().map(fold).collect();
    let Some(at) = find_folded(&flat, &needle) else {
        return (flat.iter().take(LINE).collect(), None);
    };
    let from = at.saturating_sub(BEFORE);
    let to = (from + LINE).max(at + needle.len()).min(flat.len());
    let mut line = String::new();
    if from > 0 {
        line.push('…');
    }
    let head: String = flat[from..at].iter().collect();
    line.push_str(&head);
    let start = line.len();
    let hit: String = flat[at..at + needle.len()].iter().collect();
    line.push_str(&hit);
    let end = line.len();
    line.extend(&flat[at + needle.len()..to]);
    if to < flat.len() {
        line.push('…');
    }
    (line, Some((start, end)))
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn finds_any_case_and_marks_the_match() {
        assert!(contains_folded("Hello World", " world "));
        assert!(!contains_folded("Hello", "help"));
        let (line, at) = snippet("周六一起去 Hiking 吧", "hiking");
        let (a, b) = at.unwrap();
        assert_eq!(&line[a..b], "Hiking");
    }

    #[test]
    fn trims_long_text_around_the_match() {
        let body = format!("{}目标{}", "前".repeat(50), "后".repeat(200));
        let (line, at) = snippet(&body, "目标");
        let (a, b) = at.unwrap();
        assert_eq!(&line[a..b], "目标");
        assert!(line.starts_with('…') && line.ends_with('…'));
        assert!(line.chars().count() <= 82);
    }
}

/// What a conversation's details page shows beyond the thread row.
#[derive(Clone, Debug, Default)]
pub struct Details {
    pub key: String,
    /// Profile "about" (1:1).
    pub about: String,
    /// The 60-digit safety number (1:1), in twelve groups of five.
    pub safety: Option<String>,
    /// Groups we share with this person: (thread key, title).
    pub common_groups: Vec<(String, String)>,
    /// Group description.
    pub description: String,
    pub members: Vec<MemberRow>,
    /// Pending invites plus join requests.
    pub requests: usize,
    /// Disappearing-message timer in seconds (0: off).
    pub timer: u32,
    /// Groups: we're an admin; only admins may edit the name/photo/timer, or add people; the
    /// invite link while it's on, and whether joining by it needs an admin's approval.
    pub admin: bool,
    pub edit_admin_only: bool,
    pub add_admin_only: bool,
    pub link: Option<String>,
    pub link_approval: bool,
}

impl Details {
    pub fn can_edit(&self) -> bool {
        self.admin || !self.edit_admin_only
    }
    pub fn can_add(&self) -> bool {
        self.admin || !self.add_admin_only
    }
}

/// A disappearing-message duration as Signal words it.
pub fn timer_label(secs: u32) -> String {
    match secs {
        0 => tr!("关", "Off").into(),
        s if crate::i18n::en() => match s {
            s if s % 604800 == 0 => crate::i18n::count(s / 604800, "week", "weeks"),
            s if s % 86400 == 0 => crate::i18n::count(s / 86400, "day", "days"),
            s if s % 3600 == 0 => crate::i18n::count(s / 3600, "hour", "hours"),
            s if s % 60 == 0 => crate::i18n::count(s / 60, "minute", "minutes"),
            s => crate::i18n::count(s, "second", "seconds"),
        },
        s if s % 604800 == 0 => format!("{} 周", s / 604800),
        s if s % 86400 == 0 => format!("{} 天", s / 86400),
        s if s % 3600 == 0 => format!("{} 小时", s / 3600),
        s if s % 60 == 0 => format!("{} 分钟", s / 60),
        s => format!("{s} 秒"),
    }
}

/// When a disappearing message's timer started: ours on sending, theirs once read (`read_at`).
pub fn expiry_start(m: &Msg, read_at: Option<u64>) -> Option<u64> {
    if m.expire_secs == 0 {
        None
    } else if m.mine {
        Some(m.ts)
    } else {
        read_at
    }
}

/// Whether it has run out by `now`.
pub fn expired(m: &Msg, read_at: Option<u64>, now: u64) -> bool {
    expiry_start(m, read_at).is_some_and(|start| start + u64::from(m.expire_secs) * 1000 <= now)
}

#[cfg(test)]
mod expiry_tests {
    use super::*;

    fn msg(mine: bool, ts: u64, secs: u32) -> Msg {
        Msg { id: format!("{ts}"), ts, sender: String::new(), sender_aci: String::new(), mine, body: "x".into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Sent, expire_secs: secs, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: Extra::None }
    }

    #[test]
    fn ours_run_from_sending_theirs_from_reading() {
        let ours = msg(true, 1_000, 60);
        assert!(!expired(&ours, None, 60_999));
        assert!(expired(&ours, None, 61_000));
        let theirs = msg(false, 1_000, 60);
        assert!(!expired(&theirs, None, 10_000_000), "unread never runs out");
        assert!(!expired(&theirs, Some(5_000), 64_999));
        assert!(expired(&theirs, Some(5_000), 65_000));
        assert!(!expired(&msg(true, 1_000, 0), None, u64::MAX), "no timer keeps");
    }

    #[test]
    fn timer_words() {
        assert_eq!(timer_label(0), "关");
        assert_eq!(timer_label(30), "30 秒");
        assert_eq!(timer_label(300), "5 分钟");
        assert_eq!(timer_label(8 * 3600), "8 小时");
        assert_eq!(timer_label(86400), "1 天");
        assert_eq!(timer_label(28 * 86400), "4 周");
    }
}

#[cfg(test)]
mod styled_tests {
    use super::*;
    use presage::proto::BodyRange;
    use presage::proto::body_range::{AssociatedValue, Style};

    #[test]
    fn mentions_written_in_and_styles_mapped_past_them() {
        let alice = Uuid::from_u128(7);
        let names = Names { me: None, by_uuid: [(alice, "Alice".to_string())].into(), group_ids: HashMap::new() };
        // "😀 \u{FFFC} 好的 bold": the emoji is two UTF-16 units, the mention one.
        let body = "😀 \u{FFFC} 好的 bold".to_string();
        let dm = DataMessage {
            body: Some(body),
            body_ranges: vec![
                BodyRange { start: Some(3), length: Some(1), associated_value: Some(AssociatedValue::MentionAci(alice.to_string())) },
                BodyRange { start: Some(8), length: Some(4), associated_value: Some(AssociatedValue::Style(Style::Bold as i32)) },
            ],
            ..Default::default()
        };
        let (text, ranges) = styled_body(&dm, &names);
        assert_eq!(text, "😀 @Alice 好的 bold");
        let mention = ranges.iter().find(|r| r.kind == RangeKind::Mention).unwrap();
        assert_eq!(&text[mention.start..mention.end], "@Alice");
        let bold = ranges.iter().find(|r| r.kind == RangeKind::Bold).unwrap();
        assert_eq!(&text[bold.start..bold.end], "bold");
    }
}

#[cfg(test)]
mod find_tests {
    use super::FindBy;

    #[test]
    fn reads_what_the_box_holds() {
        assert_eq!(FindBy::phone("+86 138-0013 8000"), Some(FindBy::Phone("+86 138-0013 8000".into())));
        assert_eq!(FindBy::phone("13800138000"), Some(FindBy::Phone("13800138000".into())));
        assert_eq!(FindBy::phone("1234"), None);
        assert_eq!(FindBy::phone("Alice"), None);
        assert_eq!(FindBy::username("@alice.42"), Some(FindBy::Username("alice.42".into())));
        assert_eq!(FindBy::username("Ming_01.07"), Some(FindBy::Username("Ming_01.07".into())));
        assert_eq!(FindBy::username("小明明.07"), None);
        assert_eq!(FindBy::username("alice"), None);
        assert_eq!(FindBy::username("al.42"), None);
        assert_eq!(FindBy::username("alice.4"), None);
        assert_eq!(FindBy::username("1alice.42"), None);
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn links_are_found_as_signal_finds_them() {
        let urls = |body: &str| find_links(body).into_iter().map(|(r, u)| (body[r].to_string(), u)).collect::<Vec<_>>();
        let x = "https://x.com/elonmusk/status/212710878195608791?a=n6stvtr2GBfmgDfRcac&s=46";
        assert_eq!(urls(x), vec![(x.to_string(), x.to_string())]);
        // Chinese runs straight on, either side.
        assert_eq!(urls("路线发群里了：https://example.com/route看看"), vec![("https://example.com/route".into(), "https://example.com/route".into())]);
        // A sentence's closing punctuation and an unopened bracket stay out; a balanced one stays in.
        assert_eq!(urls("see https://example.com/a."), vec![("https://example.com/a".into(), "https://example.com/a".into())]);
        assert_eq!(urls("(https://example.com/a)"), vec![("https://example.com/a".into(), "https://example.com/a".into())]);
        let wiki = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
        assert_eq!(urls(wiki), vec![(wiki.into(), wiki.into())]);
        assert_eq!(urls("go to www.example.com/x, now"), vec![("www.example.com/x".into(), "https://www.example.com/x".into())]);
        assert_eq!(urls("HTTPS://EXAMPLE.COM"), vec![("HTTPS://EXAMPLE.COM".into(), "HTTPS://EXAMPLE.COM".into())]);
        // Two in one message.
        assert_eq!(find_links("a http://a.io b https://b.io").len(), 2);
        // Not links: a bare scheme, "www." alone, inside a word, other schemes.
        for none in ["https://", "www.", "awww.example.com", "ftp://example.com", "javascript:alert(1)", "no links here"] {
            assert!(find_links(none).is_empty(), "{none}");
        }
    }

    #[test]
    fn message_times_read_as_signal_writes_them() {
        let now = 1_800_000_000_000;
        assert_eq!(message_time(now - 5_000, now), "刚刚");
        assert_eq!(message_time(now - 60_000, now), "1分钟");
        assert_eq!(message_time(now - 59 * 60_000 - 59_000, now), "59分钟");
        assert!(message_time(now - 60 * 60_000, now).contains(':'));
        // A clock that runs behind the sender's: still "just now".
        assert_eq!(message_time(now + 3_000, now), "刚刚");
    }

    #[test]
    fn times_change_on_the_minute() {
        let now = 1_800_000_000_000;
        // 20 s old: "刚刚" until it is a minute old.
        assert_eq!(next_time_change(now, [now - 20_000]), Some(now + 40_000));
        // The soonest of several (1 min 50 s old: "1分钟" for 10 s more); an hour-old one no
        // longer changes.
        assert_eq!(next_time_change(now, [now - 20_000, now - 110_000, now - 3_600_000]), Some(now + 10_000));
        assert_eq!(next_time_change(now, [now - 3_600_000, 0]), None);
    }

    #[test]
    fn names_join_as_signal_joins_them() {
        assert_eq!(combine_names("老王", "閒人"), "閒人老王");
        assert_eq!(combine_names("三", "张"), "张三");
        assert_eq!(combine_names("太郎", "山田"), "山田太郎");
        assert_eq!(combine_names("민준", "김"), "김민준");
        assert_eq!(combine_names("Alice", "Wang"), "Alice Wang");
        // Mixed scripts: as written, with a space.
        assert_eq!(combine_names("Alice", "王"), "Alice 王");
        assert_eq!(combine_names("老王", ""), "老王");
        assert_eq!(combine_names("", "閒人"), "閒人");
    }

    #[test]
    fn labels_read_as_signal_shows_them() {
        assert_eq!(member_label(Some("每年長長一毫米"), Some("🥾")).as_deref(), Some("🥾 每年長長一毫米"));
        assert_eq!(member_label(Some(" 领队 "), None).as_deref(), Some("领队"));
        assert_eq!(member_label(Some(""), Some("🥾")), None);
        assert_eq!(member_label(None, None), None);
    }
}

#[cfg(test)]
mod picture_tests {
    /// A picture copies whole and upright: a JPEG taken sideways (EXIF orientation 6) comes out
    /// turned, so its width and height swap; not a picture copies nothing.
    #[test]
    fn a_picture_copies_upright() {
        let img = image::RgbImage::from_fn(40, 20, |x, _| image::Rgb([(x * 6) as u8, 80, 160]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img.clone()).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let copied = super::clipboard_picture(&png).expect("a png");
        assert_eq!(copied.size(), (40, 20));

        let mut jpeg = Vec::new();
        image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
        // An APP1 Exif segment right after SOI: big-endian TIFF, one entry, Orientation = 6.
        let tiff: [u8; 26] = [b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0];
        let mut app1 = vec![0xFF, 0xE1];
        let len = (2 + 6 + tiff.len()) as u16;
        app1.extend_from_slice(&len.to_be_bytes());
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);
        let mut turned = jpeg[..2].to_vec();
        turned.extend(app1);
        turned.extend_from_slice(&jpeg[2..]);
        assert_eq!(super::clipboard_picture(&turned).expect("a jpeg").size(), (20, 40));

        assert!(super::clipboard_picture(b"not a picture").is_none());
    }
}

#[cfg(test)]
mod viewer_size_tests {
    use super::{picture_size, stand_in_size};

    #[test]
    fn stand_in_takes_the_whole_size() {
        // The row's 800 × 450 stands in for a 4000 × 2250 photo: laid out at the photo's size.
        assert_eq!(stand_in_size((800, 450), Some((4000, 2250))), [4000.0, 2250.0]);
        // Turned a quarter: same longer side, the shown shape.
        assert_eq!(stand_in_size((450, 800), Some((4000, 2250))), [2250.0, 4000.0]);
        // The message said it the other way round (before its EXIF): the longer side still holds.
        assert_eq!(stand_in_size((800, 450), Some((2250, 4000))), [4000.0, 2250.0]);
        // Unknown, or no larger: as shown.
        assert_eq!(stand_in_size((800, 450), None), [800.0, 450.0]);
        assert_eq!(stand_in_size((800, 450), Some((400, 225))), [800.0, 450.0]);
    }

    #[test]
    fn picture_size_reads_the_header() {
        assert_eq!(picture_size(include_bytes!("../assets/demo-photo.png")), Some((320, 180)));
        assert_eq!(picture_size(b"not a picture"), None);
    }
}
