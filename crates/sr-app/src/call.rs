//! Calls, one to one. sr carries the signaling over Signal and draws the call; the media is
//! `sr-call`'s (helper/sr-call: RingRTC, in a process run only while a call is on).
//!
//! [`Calls`] is the call as the UI knows it. It is fed the helper's events and the signaling
//! Signal delivers, and says what to do next ([`Do`]): send signaling, ask for relay servers,
//! ring. Everything here is plain data and one child process, so it is tested without Signal
//! (`tests`) and, when the helper is built, with two real helpers calling each other.

use std::io::{BufRead, Write};
use std::sync::mpsc::{Receiver, Sender, channel};

use presage::proto::{CallMessage, call_message};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Media {
    Audio,
    Video,
}

/// One piece of a call's signaling: what Signal's `CallMessage` carries, as the helper speaks
/// it (bytes in hex).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Signal {
    Offer { media: Media, opaque: String },
    Answer { opaque: String },
    Ice { candidates: Vec<String> },
    /// `kind` is Signal's hangup type (0 normal; 1 to 3 accepted, declined or busy on another
    /// device, which `device` names; 4 need permission).
    Hangup { kind: i32, device: u32 },
    Busy,
}

impl Signal {
    /// Its kind, for the log.
    pub fn name(&self) -> &'static str {
        match self {
            Signal::Offer { .. } => "offer",
            Signal::Answer { .. } => "answer",
            Signal::Ice { .. } => "ice",
            Signal::Hangup { .. } => "hangup",
            Signal::Busy => "busy",
        }
    }
}

/// The signaling in a received `CallMessage`, each with its call's id.
pub fn from_proto(cm: &CallMessage) -> Vec<(u64, Signal)> {
    let hex = |b: &Option<Vec<u8>>| hex::encode(b.as_deref().unwrap_or_default());
    let mut out = Vec::new();
    if let Some(o) = &cm.offer
        && let Some(id) = o.id
    {
        let media = if o.r#type == Some(call_message::offer::Type::OfferVideoCall as i32) { Media::Video } else { Media::Audio };
        out.push((id, Signal::Offer { media, opaque: hex(&o.opaque) }));
    }
    if let Some(a) = &cm.answer
        && let Some(id) = a.id
    {
        out.push((id, Signal::Answer { opaque: hex(&a.opaque) }));
    }
    // A message's candidates are one call's; grouped by id all the same.
    let mut ice: Vec<(u64, Vec<String>)> = Vec::new();
    for update in &cm.ice_update {
        let Some(id) = update.id else { continue };
        match ice.iter_mut().find(|(i, _)| *i == id) {
            Some((_, list)) => list.push(hex(&update.opaque)),
            None => ice.push((id, vec![hex(&update.opaque)])),
        }
    }
    out.extend(ice.into_iter().map(|(id, candidates)| (id, Signal::Ice { candidates })));
    if let Some(h) = &cm.hangup
        && let Some(id) = h.id
    {
        out.push((id, Signal::Hangup { kind: h.r#type.unwrap_or(0), device: h.device_id.unwrap_or(0) }));
    }
    if let Some(id) = cm.busy.as_ref().and_then(|b| b.id) {
        out.push((id, Signal::Busy));
    }
    out
}

/// A `CallMessage` to send: `signal` of call `call_id`, for one of the peer's devices or all.
pub fn to_proto(call_id: u64, signal: &Signal, to_device: Option<u32>) -> CallMessage {
    let bytes = |h: &String| Some(hex::decode(h).unwrap_or_default());
    let mut cm = CallMessage { destination_device_id: to_device, ..Default::default() };
    match signal {
        Signal::Offer { media, opaque } => {
            let kind = if *media == Media::Video { call_message::offer::Type::OfferVideoCall } else { call_message::offer::Type::OfferAudioCall };
            cm.offer = Some(call_message::Offer { id: Some(call_id), r#type: Some(kind as i32), opaque: bytes(opaque) });
        }
        Signal::Answer { opaque } => cm.answer = Some(call_message::Answer { id: Some(call_id), opaque: bytes(opaque) }),
        Signal::Ice { candidates } => cm.ice_update = candidates.iter().map(|c| call_message::IceUpdate { id: Some(call_id), opaque: bytes(c) }).collect(),
        Signal::Hangup { kind, device } => cm.hangup = Some(call_message::Hangup { id: Some(call_id), r#type: Some(*kind), device_id: Some(*device) }),
        Signal::Busy => cm.busy = Some(call_message::Busy { id: Some(call_id) }),
    }
    cm
}

/// A relay (TURN) server of Signal's, with the short-lived credentials it gave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IceServer {
    pub username: String,
    pub password: String,
    pub hostname: String,
    pub urls: Vec<String>,
}

/// A microphone or speakers, as the helper lists them. `id` is the system's (it stays the same
/// across restarts, so a choice can be kept).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// The microphones, speakers and cameras there are, the ones in use, and the system's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Devices {
    pub inputs: Vec<Device>,
    pub outputs: Vec<Device>,
    #[serde(default)]
    pub cameras: Vec<Device>,
    pub input: Option<String>,
    pub output: Option<String>,
    #[serde(default)]
    pub camera: Option<String>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
    #[serde(default)]
    pub default_camera: Option<String>,
}

impl Devices {
    /// Ones with a name (the system lists a nameless one or two): the ones to offer.
    pub fn named(list: &[Device]) -> impl Iterator<Item = &Device> {
        list.iter().filter(|d| !d.name.trim().is_empty())
    }

    /// What the helper lists without a call (`sr-call --devices`); a few seconds at most.
    /// Run off the main thread.
    pub fn list() -> Result<Devices, String> {
        let program = Helper::program().ok_or("no sr-call")?;
        let out = std::process::Command::new(program).arg("--devices").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
        let line = String::from_utf8_lossy(&out.stdout);
        match serde_json::from_str::<HelperEvent>(line.lines().next().unwrap_or("")) {
            Ok(HelperEvent::Devices(d)) => Ok(d),
            Ok(HelperEvent::Error { what }) => Err(what),
            _ => Err("no answer".into()),
        }
    }
}

/// The microphone, speakers and camera to use (ids from [`Devices`]); `None` is the system's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub mic: Option<String>,
    pub speaker: Option<String>,
    pub camera: Option<String>,
}

/// Whether sr may use the camera (`sr-call --camera-request`: macOS asks the first time, and
/// this waits for the answer). Run off the main thread.
pub fn camera_access() -> bool {
    let Some(program) = Helper::program() else { return false };
    let Ok(out) = std::process::Command::new(program).arg("--camera-request").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output() else { return false };
    String::from_utf8_lossy(&out.stdout).contains("\"granted\"")
}

/// A call's video: theirs, and our camera's (its preview, mirrored as a mirror is), each the
/// newest frame the helper sent. Clones share the frames.
#[derive(Clone)]
pub struct Video {
    pub theirs: rune::NativeSurface,
    pub ours: rune::NativeSurface,
}

impl Default for Video {
    fn default() -> Self {
        let ours = rune::NativeSurface::new();
        ours.set_mirrored(true);
        Video { theirs: rune::NativeSurface::new(), ours }
    }
}

impl Video {
    /// Redraw with each frame.
    pub fn set_waker(&self, waker: rune::Waker) {
        self.theirs.set_waker(waker.clone());
        self.ours.set_waker(waker);
    }

    fn clear(&self) {
        self.theirs.clear();
        self.ours.clear();
    }

    /// Read the helper's frames (`frames.rs` there) into the surfaces until it closes.
    fn read(self, listener: std::os::unix::net::UnixListener, path: std::path::PathBuf) {
        use rune::native_surface::{ByteFrame, ColorInfo, Format, Matrix, Transfer};
        use std::io::Read;
        let stream = (|| {
            let _ = listener.set_nonblocking(true);
            let since = std::time::Instant::now();
            while since.elapsed() < std::time::Duration::from_secs(20) {
                match listener.accept() {
                    Ok((stream, _)) => return Some(stream),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(20)),
                    Err(_) => return None,
                }
            }
            None
        })();
        let _ = std::fs::remove_file(&path);
        let Some(mut stream) = stream else { return };
        let _ = stream.set_nonblocking(false);
        let mut header = [0u8; 16];
        let mut id = 0u64;
        while stream.read_exact(&mut header).is_ok() {
            let word = |i: usize| u32::from_le_bytes([header[i], header[i + 1], header[i + 2], header[i + 3]]);
            let (kind, format, w, h, len) = (header[0], header[1], word(4), word(8), word(12) as usize);
            if len > 64 << 20 {
                return;
            }
            let mut data = vec![0u8; len];
            if stream.read_exact(&mut data).is_err() {
                return;
            }
            let n = w as usize * h as usize;
            let frame = match format {
                0 if len == n * 4 => ByteFrame { width: w, height: h, format: Format::Bgra, color: ColorInfo::default(), planes: [data, Vec::new()] },
                1 if len == n * 3 / 2 => {
                    let uv = data.split_off(n);
                    ByteFrame { width: w, height: h, format: Format::Nv12Full, color: ColorInfo { matrix: Matrix::Bt601, transfer: Transfer::Bt709 }, planes: [data, uv] }
                }
                _ => continue,
            };
            id += 1;
            let surface = if kind == 0 { &self.theirs } else { &self.ours };
            let _ = surface.push_bytes(frame, id);
        }
    }
}

/// To the helper (a JSON line on its stdin).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Command {
    Call { peer: String, call_id: u64, video: bool },
    Proceed { call_id: u64, hide_ip: bool, ice: Vec<IceServer> },
    Accept { call_id: u64 },
    Hangup,
    Mute { on: bool },
    /// Switch to another microphone or speakers during the call.
    Mic { id: String },
    Speaker { id: String },
    /// Our camera on or off; `id` switches to another camera.
    Camera {
        on: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    Signal { from: String, device: u32, call_id: u64, age_ms: u64, their_key: String, our_key: String, msg: Signal },
    /// Send a generated picture as our video (the self-test's camera).
    #[serde(rename = "video")]
    Picture { w: u32, h: u32, fps: u32 },
    Quit,
}

/// Where the helper says a call is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Incoming,
    Outgoing,
    Ringing,
    Connecting,
    Connected,
    Ended,
    Rejected,
    Concluded,
}

/// From the helper (a JSON line on its stdout). Ones the UI has no use for are `Other`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum HelperEvent {
    Ready {},
    Signal { to: String, to_device: Option<u32>, call_id: u64, msg: Signal },
    State { peer: String, call_id: u64, state: Step, media: Option<Media>, reason: Option<String> },
    RemoteAudio { on: bool },
    /// The other side's camera on or off.
    RemoteVideo { on: bool },
    /// Our camera on or off (with why, when it couldn't start).
    Camera { on: bool, error: Option<String> },
    Route { relayed: bool },
    /// The devices there are and the ones in use (at start, and after a switch).
    Devices(Devices),
    Error { what: String },
    /// The helper process is gone (its stdout closed).
    Gone {},
    #[serde(other)]
    Other,
}

/// The helper process: commands in, events out.
pub struct Helper {
    stdin: Box<dyn Write + Send>,
    child: Option<std::process::Child>,
}

impl Helper {
    /// The helper's program: `SR_CALL_BIN`, else `sr-call` beside this program (in the app
    /// bundle), else (debug builds) the one built in the checkout.
    pub fn program() -> Option<std::path::PathBuf> {
        if let Some(p) = std::env::var_os("SR_CALL_BIN") {
            return Some(p.into());
        }
        let beside = std::env::current_exe().ok()?.with_file_name("sr-call");
        if beside.exists() {
            return Some(beside);
        }
        #[cfg(debug_assertions)]
        {
            let built = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../helper/sr-call/target/release/sr-call");
            if built.exists() {
                return Some(built);
            }
        }
        None
    }

    /// Start the helper for this device, with `choice`'s devices; its events arrive on
    /// `events`, each followed by `wake`. With `video`, its frames are drawn there (over a
    /// socket in the temporary folder, gone once the helper connects).
    pub fn start(device: u32, audio: bool, choice: &Choice, video: Option<Video>, events: Sender<HelperEvent>, wake: impl Fn() + Send + 'static) -> std::io::Result<Helper> {
        let program = Self::program().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "sr-call"))?;
        let mut command = std::process::Command::new(program);
        command.arg(device.to_string()).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        if !audio {
            command.arg("--no-audio");
        }
        for (flag, id) in [("--mic", &choice.mic), ("--speaker", &choice.speaker), ("--camera", &choice.camera)] {
            if let Some(id) = id {
                command.arg(flag).arg(id);
            }
        }
        let frames = match video {
            Some(video) => {
                static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!("sr-call-{}-{n}.sock", std::process::id()));
                let _ = std::fs::remove_file(&path);
                let listener = std::os::unix::net::UnixListener::bind(&path)?;
                command.arg("--frames").arg(&path);
                Some((video, listener, path))
            }
            None => None,
        };
        let mut child = command.spawn()?;
        if let Some((video, listener, path)) = frames {
            std::thread::spawn(move || video.read(listener, path));
        }
        let (stdin, stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(event) = serde_json::from_str::<HelperEvent>(&line)
                    && event != HelperEvent::Other
                {
                    if events.send(event).is_err() {
                        return;
                    }
                    wake();
                }
            }
            let _ = events.send(HelperEvent::Gone {});
            wake();
        });
        Ok(Helper { stdin: Box::new(stdin), child: Some(child) })
    }

    fn send(&mut self, command: &Command) {
        if let Ok(mut line) = serde_json::to_string(command) {
            line.push('\n');
            let _ = self.stdin.write_all(line.as_bytes()).and_then(|()| self.stdin.flush());
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        // It hangs up and leaves on "quit" (or on its stdin closing); killed if it lingers.
        self.send(&Command::Quit);
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || {
                for _ in 0..20 {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

/// Where the call is, as the person sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Getting ready: the helper starting, relay servers on their way.
    Starting,
    /// Ringing: theirs for a call we placed, ours for one coming in.
    Ringing,
    /// Answered, the media not through yet.
    Connecting,
    Connected { since: std::time::Instant },
    /// Over; shown for a moment with why.
    Ended { at: std::time::Instant },
}

/// The call on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// The other person's ACI.
    pub peer: String,
    pub call_id: u64,
    pub incoming: bool,
    pub media: Media,
    pub phase: Phase,
    pub muted: bool,
    /// Our camera is on (asked for: the helper says when it isn't after all).
    pub camera: bool,
    /// Theirs is.
    pub remote_video: bool,
    /// Whether the media goes through Signal's relays (known once connected).
    pub relayed: Option<bool>,
    /// Why it ended, as RingRTC names it (`RemoteHangup`, `Timeout`, …).
    pub reason: Option<String>,
    /// Never let the other side learn this machine's address (not a contact, or the setting).
    pub hide_ip: bool,
    /// When it began (placed, or the offer sent), in Unix milliseconds: the call log's time.
    pub started_ms: u64,
    /// It connected at some point.
    pub answered: bool,
    /// We turned it away while it rang.
    pub declined: bool,
    /// The helper asked to go on (it reported `incoming` or `outgoing`); done once relays are in.
    wants_proceed: bool,
    proceeded: bool,
}

impl Call {
    /// A call as it would be at `phase`, for snapshot scenes.
    pub fn demo(peer: &str, incoming: bool, phase: Phase) -> Call {
        let answered = matches!(phase, Phase::Connected { .. });
        Call { peer: peer.to_string(), call_id: 1, incoming, media: Media::Audio, phase, muted: false, camera: false, remote_video: false, relayed: Some(false), reason: None, hide_ip: false, started_ms: crate::model::now_millis(), answered, declined: false, wants_proceed: true, proceeded: true }
    }
}

/// What the app should do after feeding [`Calls`] something.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Send signaling to `to` (an ACI) over Signal.
    Send { to: String, to_device: Option<u32>, call_id: u64, signal: Signal },
    /// Ask Signal for relay servers (answered with [`Calls::relays`]).
    Prepare,
    /// The call's phase changed: ring or stop ringing, redraw.
    Changed,
    /// Something to tell the person.
    Notice(String),
    /// The call is over: put it in the chat and the call logs of our other devices.
    Log(Record),
}

/// A finished call, as Signal's call log keeps it (`CallEvent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub peer: String,
    pub call_id: u64,
    /// Unix milliseconds.
    pub started_ms: u64,
    pub incoming: bool,
    pub media: Media,
    /// It connected; otherwise missed (theirs) or unanswered (ours).
    pub accepted: bool,
}

impl Record {
    /// What the call log gets for `call`, ended for `reason`; nothing for one another of our
    /// devices took (that device logs it) or one never placed.
    fn of(call: &Call, reason: &str) -> Option<Record> {
        let elsewhere = call.incoming && matches!(reason, "RemoteHangupAccepted" | "RemoteHangupDeclined");
        let never_placed = !call.incoming && reason == "NoRelay";
        (!elsewhere && !never_placed).then(|| Record { peer: call.peer.clone(), call_id: call.call_id, started_ms: call.started_ms, incoming: call.incoming, media: call.media, accepted: call.answered })
    }
}

/// How old an offer may be and still ring (an older one is a missed call, already in the chat).
const OFFER_MAX_AGE_MS: u64 = 120_000;
/// How long an ended call stays on screen.
pub const ENDED_FOR: std::time::Duration = std::time::Duration::from_secs(3);

/// The app's calls: at most one on screen, and the helper while there is one.
#[derive(Default)]
pub struct Calls {
    pub call: Option<Call>,
    /// Its video (empty without).
    pub video: Video,
    /// The helper's devices during the call (for switching them).
    pub devices: Option<Devices>,
    helper: Option<Helper>,
    events: Option<Receiver<HelperEvent>>,
    relays: Option<Vec<IceServer>>,
}

impl Calls {
    /// Call `peer` (an ACI). `start` starts the helper (so tests can hand in their own).
    pub fn place(&mut self, peer: &str, media: Media, hide_ip: bool, start: impl FnOnce(Sender<HelperEvent>) -> std::io::Result<Helper>) -> Vec<Do> {
        if self.call.as_ref().is_some_and(|c| !matches!(c.phase, Phase::Ended { .. })) {
            return Vec::new();
        }
        if let Err(e) = self.ensure_helper(start) {
            return vec![Do::Notice(trf!("无法开始通话：{e}", "Can't start the call: {e}"))];
        }
        let call_id = rand::random::<u64>() >> 1;
        let started_ms = crate::model::now_millis();
        // A video call's camera is the app's to turn on (`set_camera`), as it rings.
        self.call = Some(Call { peer: peer.to_string(), call_id, incoming: false, media, phase: Phase::Starting, muted: false, camera: false, remote_video: false, relayed: None, reason: None, hide_ip, started_ms, answered: false, declined: false, wants_proceed: false, proceeded: false });
        self.relays = None;
        self.tell(Command::Call { peer: peer.to_string(), call_id, video: media == Media::Video });
        vec![Do::Prepare, Do::Changed]
    }

    fn ensure_helper(&mut self, start: impl FnOnce(Sender<HelperEvent>) -> std::io::Result<Helper>) -> std::io::Result<()> {
        if self.helper.is_none() {
            let (tx, rx) = channel();
            self.helper = Some(start(tx)?);
            self.events = Some(rx);
        }
        Ok(())
    }

    fn tell(&mut self, command: Command) {
        if let Some(helper) = &mut self.helper {
            helper.send(&command);
        }
    }

    /// Signaling Signal delivered from `from`'s device, `age_ms` old, with the two accounts'
    /// identity keys. `hide_ip` is for a call this starts. An offer when idle starts a call.
    #[allow(clippy::too_many_arguments)]
    pub fn received(&mut self, from: &str, device: u32, call_id: u64, signal: Signal, age_ms: u64, their_key: &str, our_key: &str, hide_ip: bool, start: impl FnOnce(Sender<HelperEvent>) -> std::io::Result<Helper>) -> Vec<Do> {
        let mut out = Vec::new();
        let idle = self.call.as_ref().is_none_or(|c| matches!(c.phase, Phase::Ended { .. }));
        if let Signal::Offer { media, .. } = &signal
            && idle
        {
            // An old offer (the queue catching up) is a missed call, not a ring.
            if age_ms > OFFER_MAX_AGE_MS {
                return out;
            }
            if let Err(e) = self.ensure_helper(start) {
                return vec![Do::Notice(trf!("有来电，但无法接听：{e}", "A call came in, but it can't be taken: {e}"))];
            }
            let started_ms = crate::model::now_millis().saturating_sub(age_ms);
            self.call = Some(Call { peer: from.to_string(), call_id, incoming: true, media: *media, phase: Phase::Starting, muted: false, camera: false, remote_video: false, relayed: None, reason: None, hide_ip, started_ms, answered: false, declined: false, wants_proceed: false, proceeded: false });
            self.relays = None;
            out.extend([Do::Prepare, Do::Changed]);
        }
        // Everything goes to RingRTC, which knows what belongs to which call (and answers an
        // offer during a call with "busy"). With no helper there is no call to tell.
        self.tell(Command::Signal { from: from.to_string(), device, call_id, age_ms, their_key: their_key.to_string(), our_key: our_key.to_string(), msg: signal });
        out
    }

    /// Signal's relay servers arrived (none when it couldn't give any).
    pub fn relays(&mut self, servers: Vec<IceServer>) -> Vec<Do> {
        self.relays = Some(servers);
        self.proceed()
    }

    /// Go on with the call once the helper asked and the relays are in.
    fn proceed(&mut self) -> Vec<Do> {
        let (Some(call), Some(relays)) = (&mut self.call, &self.relays) else { return Vec::new() };
        if !call.wants_proceed || call.proceeded {
            return Vec::new();
        }
        // Without relays an address-hiding call can't be made: better none than one that shows it.
        if call.hide_ip && relays.is_empty() {
            let call_id = call.call_id;
            self.tell(Command::Hangup);
            return self.over(call_id, "NoRelay");
        }
        call.proceeded = true;
        let command = Command::Proceed { call_id: call.call_id, hide_ip: call.hide_ip, ice: relays.clone() };
        self.tell(command);
        Vec::new()
    }

    /// Answer the call that is ringing, with our camera on (`video`) or off.
    pub fn accept(&mut self, video: bool) -> Vec<Do> {
        let Some(call) = &mut self.call else { return Vec::new() };
        if !(call.incoming && call.phase == Phase::Ringing) {
            return Vec::new();
        }
        call.phase = Phase::Connecting;
        // Answered here: it has the call screen, and the log says so even if it fails to connect.
        call.answered = true;
        call.camera = video;
        let call_id = call.call_id;
        if video {
            self.tell(Command::Camera { on: true, id: None });
        }
        self.tell(Command::Accept { call_id });
        vec![Do::Changed]
    }

    /// Our camera on or off during the call.
    pub fn set_camera(&mut self, on: bool) -> Vec<Do> {
        let Some(call) = self.call.as_mut().filter(|c| !matches!(c.phase, Phase::Ended { .. })) else { return Vec::new() };
        call.camera = on;
        if !on {
            self.video.ours.clear();
        }
        self.tell(Command::Camera { on, id: None });
        vec![Do::Changed]
    }

    /// Use another camera (for this call, when ours is on).
    pub fn switch_camera(&mut self, id: &str) {
        let on = self.call.as_ref().is_some_and(|c| c.camera);
        self.tell(Command::Camera { on, id: Some(id.to_string()) });
    }

    /// Hang up, or decline a call that is ringing.
    pub fn hangup(&mut self) -> Vec<Do> {
        let Some(call) = self.call.as_mut().filter(|c| !matches!(c.phase, Phase::Ended { .. })) else { return Vec::new() };
        if call.incoming && matches!(call.phase, Phase::Starting | Phase::Ringing) {
            call.declined = true;
        }
        self.tell(Command::Hangup);
        Vec::new()
    }

    /// Use another microphone (`mic`) or speakers during the call.
    pub fn switch_device(&mut self, mic: bool, id: &str) {
        let id = id.to_string();
        self.tell(if mic { Command::Mic { id } } else { Command::Speaker { id } });
    }

    pub fn toggle_mute(&mut self) -> Vec<Do> {
        let Some(call) = &mut self.call else { return Vec::new() };
        call.muted = !call.muted;
        let on = call.muted;
        self.tell(Command::Mute { on });
        vec![Do::Changed]
    }

    fn over(&mut self, call_id: u64, reason: &str) -> Vec<Do> {
        match &mut self.call {
            Some(call) if call.call_id == call_id && !matches!(call.phase, Phase::Ended { .. }) => {
                call.phase = Phase::Ended { at: std::time::Instant::now() };
                call.reason = Some(reason.to_string());
                call.camera = false;
                call.remote_video = false;
                self.video.clear();
                let mut out = vec![Do::Changed];
                out.extend(Record::of(call, reason).map(Do::Log));
                out
            }
            _ => Vec::new(),
        }
    }

    /// Take in what the helper said since the last time, and clear an ended call that has
    /// been shown long enough (the helper goes with it). Call from the app's poll.
    pub fn poll(&mut self) -> Vec<Do> {
        let events: Vec<HelperEvent> = self.events.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        let mut out = Vec::new();
        for event in events {
            out.extend(self.heard(event));
        }
        if self.call.as_ref().is_some_and(|c| matches!(c.phase, Phase::Ended { at } if at.elapsed() >= ENDED_FOR)) {
            self.call = None;
            self.helper = None;
            self.events = None;
            self.relays = None;
            self.devices = None;
            self.video.clear();
            out.push(Do::Changed);
        }
        out
    }

    fn heard(&mut self, event: HelperEvent) -> Vec<Do> {
        match event {
            HelperEvent::Signal { to, to_device, call_id, msg } => vec![Do::Send { to, to_device, call_id, signal: msg }],
            HelperEvent::State { call_id, state, reason, .. } => {
                // Another call's (an offer turned away while this one is on) isn't this one's.
                let Some(call) = self.call.as_mut().filter(|c| c.call_id == call_id) else { return Vec::new() };
                match state {
                    Step::Incoming | Step::Outgoing => {
                        call.wants_proceed = true;
                        self.proceed()
                    }
                    Step::Ringing => {
                        call.phase = Phase::Ringing;
                        vec![Do::Changed]
                    }
                    Step::Connecting => {
                        call.phase = Phase::Connecting;
                        vec![Do::Changed]
                    }
                    Step::Connected => {
                        if !matches!(call.phase, Phase::Connected { .. }) {
                            call.phase = Phase::Connected { since: std::time::Instant::now() };
                        }
                        call.answered = true;
                        vec![Do::Changed]
                    }
                    Step::Ended | Step::Rejected => self.over(call_id, reason.as_deref().unwrap_or("")),
                    Step::Concluded => Vec::new(),
                }
            }
            HelperEvent::Route { relayed } => {
                if let Some(call) = &mut self.call {
                    call.relayed = Some(relayed);
                }
                Vec::new()
            }
            HelperEvent::Devices(devices) => {
                self.devices = Some(devices);
                vec![Do::Changed]
            }
            HelperEvent::RemoteVideo { on } => {
                let Some(call) = &mut self.call else { return Vec::new() };
                call.remote_video = on;
                if !on {
                    self.video.theirs.clear();
                }
                vec![Do::Changed]
            }
            HelperEvent::Camera { on, error } => {
                let Some(call) = &mut self.call else { return Vec::new() };
                call.camera = on;
                if !on {
                    self.video.ours.clear();
                }
                let mut out = vec![Do::Changed];
                if let Some(e) = error {
                    crate::prefs::diag(&format!("call: camera didn't start: {e}"));
                    out.push(Do::Notice(trf!("摄像头无法使用：{e}", "The camera can't be used: {e}")));
                }
                out
            }
            HelperEvent::Error { what } => {
                crate::prefs::diag(&format!("call: helper: {what}"));
                Vec::new()
            }
            HelperEvent::Gone {} => match self.call.as_ref().map(|c| c.call_id) {
                Some(call_id) => self.over(call_id, "HelperGone"),
                None => Vec::new(),
            },
            HelperEvent::Ready {} | HelperEvent::RemoteAudio { .. } | HelperEvent::Other => Vec::new(),
        }
    }

    /// Whether poll has anything to wait for (a helper running, an ended call on screen).
    pub fn active(&self) -> bool {
        self.call.is_some() || self.helper.is_some()
    }
}

/// Two helpers, each behind a [`Calls`], call each other on this machine, with this function
/// standing where Signal would (carrying each side's signaling to the other): placed, rung,
/// answered, connected, video both ways to the screen (a generated picture, not the camera),
/// hung up. No microphone (`--no-audio`). Says how long it took.
/// `sr-app --call-selftest` runs it, so a bundle is known to carry a helper that works.
pub fn selftest() -> Result<String, String> {
    let program = Helper::program().ok_or("no sr-call beside this program")?;
    let real = |video: Video| move |tx: Sender<HelperEvent>| Helper::start(1, false, &Choice::default(), Some(video), tx, || {});
    let (mut a, mut b) = (Calls::default(), Calls::default());
    let key = |name: &str| hex::encode(name);
    let started = std::time::Instant::now();
    let late = |what: &str, a: &Calls, b: &Calls| format!("timed out waiting for {what} (caller {:?}, callee {:?})", a.call.as_ref().map(|c| c.phase), b.call.as_ref().map(|c| c.phase));
    if a.place("B", Media::Video, false, real(a.video.clone())) != [Do::Prepare, Do::Changed] {
        return Err("the helper didn't start".into());
    }
    a.relays(Vec::new());
    let mut answered = false;
    let connected = |c: &Calls| c.call.as_ref().is_some_and(|c| matches!(c.phase, Phase::Connected { .. }));
    while !(connected(&a) && connected(&b)) {
        if started.elapsed() > std::time::Duration::from_secs(30) {
            return Err(late("the call to connect", &a, &b));
        }
        for step in a.poll() {
            if let Do::Send { call_id, signal, .. } = step {
                for more in b.received("A", 1, call_id, signal, 0, &key("A"), &key("B"), false, real(b.video.clone())) {
                    if more == Do::Prepare {
                        b.relays(Vec::new());
                    }
                }
            }
        }
        for step in b.poll() {
            if let Do::Send { call_id, signal, .. } = step {
                a.received("B", 1, call_id, signal, 0, &key("B"), &key("A"), false, real(a.video.clone()));
            }
        }
        let ringing = |c: &Calls| c.call.as_ref().is_some_and(|c| c.phase == Phase::Ringing);
        if !answered && ringing(&a) && ringing(&b) {
            b.accept(false);
            answered = true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let took = started.elapsed();
    // Video: A's picture reaches B's screen, and A's own preview.
    a.tell(Command::Picture { w: 320, h: 240, fps: 15 });
    while b.video.theirs.latest().is_none() || a.video.ours.latest().is_none() {
        if started.elapsed() > std::time::Duration::from_secs(30) {
            return Err(format!("no video (theirs at the callee: {}, the caller's preview: {})", b.video.theirs.latest().is_some(), a.video.ours.latest().is_some()));
        }
        for c in [&mut a, &mut b] {
            c.poll();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // The caller hangs up; the callee hears of it through the signaling.
    a.hangup();
    let ended = |c: &Calls| c.call.as_ref().is_none_or(|c| matches!(c.phase, Phase::Ended { .. }));
    while !(ended(&a) && ended(&b)) {
        if started.elapsed() > std::time::Duration::from_secs(40) {
            return Err(late("the hangup", &a, &b));
        }
        for step in a.poll() {
            if let Do::Send { call_id, signal, .. } = step {
                b.received("A", 1, call_id, signal, 0, &key("A"), &key("B"), false, real(b.video.clone()));
            }
        }
        b.poll();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    match b.call.as_ref().and_then(|c| c.reason.as_deref()) {
        Some("RemoteHangup") | None => Ok(format!("call-selftest: two helpers connected in {} ms, video went through, and hung up ({})", took.as_millis(), program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
        Some(other) => Err(format!("the callee's call ended with {other}")),
    }
}

/// Why a call ended, for the person (RingRTC's names for it).
pub fn ended_text(call: &Call) -> String {
    match call.reason.as_deref().unwrap_or("") {
        "RemoteBusy" | "RemoteHangupBusy" => tr!("对方正忙", "Busy").into(),
        "RemoteHangupDeclined" => tr!("已在其他设备上拒接", "Declined on another device").into(),
        "RemoteHangupAccepted" => tr!("已在其他设备上接听", "Answered on another device").into(),
        "Timeout" if call.incoming => tr!("未接来电", "Missed call").into(),
        "Timeout" => tr!("无人接听", "No answer").into(),
        "ConnectionFailure" | "SignalingFailure" | "InternalFailure" => tr!("通话连接失败", "The call couldn't connect").into(),
        "NoRelay" => tr!("拿不到中继服务器，通话未开始", "No relay servers; the call wasn't started").into(),
        "HelperGone" => tr!("通话意外中断", "The call stopped unexpectedly").into(),
        "RemoteHangupNeedPermission" => tr!("对方需要先接受你的消息请求", "They need to accept your message request first").into(),
        _ => tr!("通话已结束", "Call ended").into(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A helper that only records what it is told.
    #[derive(Clone, Default)]
    struct Told(Arc<Mutex<Vec<u8>>>);
    impl Write for Told {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl Told {
        /// The commands since the last look, by name.
        fn names(&self) -> Vec<String> {
            let text = String::from_utf8(std::mem::take(&mut *self.0.lock().unwrap())).unwrap();
            text.lines().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["cmd"].as_str().unwrap().to_string()).collect()
        }
    }

    /// Calls with a recording helper, and the sender its "events" come from.
    fn calls() -> (Calls, Told, impl FnMut(&mut Calls) -> Sender<HelperEvent>) {
        let told = Told::default();
        (Calls::default(), told, |c: &mut Calls| {
            let (tx, rx) = channel();
            c.events = Some(rx);
            tx
        })
    }

    fn fake(told: &Told) -> impl FnOnce(Sender<HelperEvent>) -> std::io::Result<Helper> + use<> {
        let told = told.clone();
        move |_| Ok(Helper { stdin: Box::new(told), child: None })
    }

    fn state(call_id: u64, state: Step) -> HelperEvent {
        HelperEvent::State { peer: "them".into(), call_id, state, media: None, reason: (state == Step::Ended).then(|| "RemoteHangup".into()) }
    }

    fn relay() -> IceServer {
        IceServer { username: "u".into(), password: "p".into(), hostname: "turn.example".into(), urls: vec!["turn:turn.example".into()] }
    }

    #[test]
    fn signaling_maps_to_signals_call_message_and_back() {
        let all = [
            Signal::Offer { media: Media::Video, opaque: "0a0b".into() },
            Signal::Answer { opaque: "0c".into() },
            Signal::Ice { candidates: vec!["01".into(), "02".into()] },
            Signal::Hangup { kind: 1, device: 3 },
            Signal::Busy,
        ];
        for signal in all {
            let cm = to_proto(77, &signal, Some(2));
            assert_eq!(cm.destination_device_id, Some(2));
            assert_eq!(from_proto(&cm), vec![(77, signal)]);
        }
        // Audio is the offer type's default.
        let cm = to_proto(1, &Signal::Offer { media: Media::Audio, opaque: "ff".into() }, None);
        assert_eq!(cm.offer.as_ref().unwrap().r#type, Some(0));
        assert_eq!(cm.offer.as_ref().unwrap().opaque.as_deref(), Some(&[0xff][..]));
    }

    #[test]
    fn speaks_the_helpers_json() {
        let line = serde_json::to_value(Command::Signal { from: "a".into(), device: 2, call_id: 9, age_ms: 5, their_key: "aa".into(), our_key: "bb".into(), msg: Signal::Ice { candidates: vec!["01".into()] } }).unwrap();
        assert_eq!(line, serde_json::json!({"cmd": "signal", "from": "a", "device": 2, "call_id": 9, "age_ms": 5, "their_key": "aa", "our_key": "bb", "msg": {"type": "ice", "candidates": ["01"]}}));
        assert_eq!(serde_json::to_value(Command::Hangup).unwrap(), serde_json::json!({"cmd": "hangup"}));
        let proceed = serde_json::to_value(Command::Proceed { call_id: 1, hide_ip: true, ice: vec![relay()] }).unwrap();
        assert_eq!(proceed["ice"][0]["urls"][0], "turn:turn.example");

        let heard: HelperEvent = serde_json::from_str(r#"{"ev":"state","peer":"p","call_id":4,"state":"ended","reason":"Timeout"}"#).unwrap();
        assert_eq!(heard, HelperEvent::State { peer: "p".into(), call_id: 4, state: Step::Ended, media: None, reason: Some("Timeout".into()) });
        let heard: HelperEvent = serde_json::from_str(r#"{"ev":"signal","to":"p","to_device":null,"call_id":4,"msg":{"type":"hangup","kind":0,"device":0}}"#).unwrap();
        assert_eq!(heard, HelperEvent::Signal { to: "p".into(), to_device: None, call_id: 4, msg: Signal::Hangup { kind: 0, device: 0 } });
        assert_eq!(serde_json::from_str::<HelperEvent>(r#"{"ev":"levels","captured":1,"received":2}"#).unwrap(), HelperEvent::Other);
    }

    #[test]
    fn a_call_we_place_goes_through_its_steps() {
        let (mut c, told, mut wire) = calls();
        assert_eq!(c.place("them", Media::Audio, false, fake(&told)), vec![Do::Prepare, Do::Changed]);
        let tx = wire(&mut c);
        let id = c.call.as_ref().unwrap().call_id;
        assert_eq!(told.names(), ["call"]);
        // The helper asks to go on; nothing until the relays are in.
        tx.send(state(id, Step::Outgoing)).unwrap();
        assert!(c.poll().is_empty() && told.names().is_empty());
        assert!(c.relays(vec![relay()]).is_empty());
        assert_eq!(told.names(), ["proceed"]);
        // Its signaling is ours to send.
        tx.send(HelperEvent::Signal { to: "them".into(), to_device: None, call_id: id, msg: Signal::Offer { media: Media::Audio, opaque: "00".into() } }).unwrap();
        assert!(matches!(c.poll()[..], [Do::Send { .. }]));
        tx.send(state(id, Step::Ringing)).unwrap();
        tx.send(state(id, Step::Connected)).unwrap();
        c.poll();
        assert!(matches!(c.call.as_ref().unwrap().phase, Phase::Connected { .. }));
        // Their answer and candidates go to the helper.
        c.received("them", 1, id, Signal::Answer { opaque: "01".into() }, 0, "aa", "bb", false, fake(&told));
        assert_eq!(told.names(), ["signal"]);
        assert_eq!(c.toggle_mute(), vec![Do::Changed]);
        assert_eq!(told.names(), ["mute"]);
        c.hangup();
        tx.send(state(id, Step::Ended)).unwrap();
        c.poll();
        assert!(matches!(c.call.as_ref().unwrap().phase, Phase::Ended { .. }));
        assert_eq!(told.names(), ["hangup"]);
    }

    #[test]
    fn a_call_coming_in_rings_and_is_answered() {
        let (mut c, told, mut wire) = calls();
        let offer = Signal::Offer { media: Media::Audio, opaque: "00".into() };
        assert_eq!(c.received("them", 2, 5, offer, 1_000, "aa", "bb", true, fake(&told)), vec![Do::Prepare, Do::Changed]);
        let tx = wire(&mut c);
        assert_eq!(told.names(), ["signal"]);
        let call = c.call.clone().unwrap();
        assert!(call.incoming && call.hide_ip && call.phase == Phase::Starting);
        // Not answerable before it rings.
        assert!(c.accept(false).is_empty());
        c.relays(vec![relay()]);
        tx.send(state(5, Step::Incoming)).unwrap();
        c.poll();
        assert_eq!(told.names(), ["proceed"]);
        tx.send(state(5, Step::Ringing)).unwrap();
        assert_eq!(c.poll(), vec![Do::Changed]);
        assert_eq!(c.accept(false), vec![Do::Changed]);
        assert_eq!(told.names(), ["accept"]);
    }

    #[test]
    fn an_old_offer_does_not_ring() {
        let (mut c, told, _) = calls();
        let offer = Signal::Offer { media: Media::Audio, opaque: "00".into() };
        assert!(c.received("them", 1, 5, offer, OFFER_MAX_AGE_MS + 1, "aa", "bb", false, fake(&told)).is_empty());
        assert!(c.call.is_none() && !c.active() && told.names().is_empty());
    }

    #[test]
    fn a_second_call_does_not_take_over_the_first() {
        let (mut c, told, mut wire) = calls();
        c.place("them", Media::Audio, false, fake(&told));
        let tx = wire(&mut c);
        let id = c.call.as_ref().unwrap().call_id;
        // Someone else calls meanwhile: RingRTC gets the offer (and answers busy); the call
        // on screen stays the first, and that other call's end isn't this one's.
        let offer = Signal::Offer { media: Media::Audio, opaque: "00".into() };
        assert!(c.received("other", 1, 999, offer, 0, "cc", "bb", false, fake(&told)).is_empty());
        tx.send(HelperEvent::State { peer: "other".into(), call_id: 999, state: Step::Rejected, media: None, reason: Some("ReceivedOfferWhileActive".into()) }).unwrap();
        c.poll();
        let call = c.call.as_ref().unwrap();
        assert_eq!((call.peer.as_str(), call.call_id, call.phase), ("them", id, Phase::Starting));
        assert!(c.place("third", Media::Audio, false, fake(&told)).is_empty(), "no second call while one is on");
    }

    #[test]
    fn hiding_the_address_needs_relays() {
        let (mut c, told, mut wire) = calls();
        c.place("them", Media::Audio, true, fake(&told));
        let tx = wire(&mut c);
        let id = c.call.as_ref().unwrap().call_id;
        tx.send(state(id, Step::Outgoing)).unwrap();
        c.poll();
        told.names();
        // Signal gave no relay servers: the call ends instead of going direct.
        assert_eq!(c.relays(Vec::new()), vec![Do::Changed]);
        assert_eq!(told.names(), ["hangup"]);
        assert_eq!(c.call.as_ref().unwrap().reason.as_deref(), Some("NoRelay"));
    }

    #[test]
    fn the_helper_dying_ends_the_call() {
        let (mut c, told, mut wire) = calls();
        c.place("them", Media::Audio, false, fake(&told));
        let tx = wire(&mut c);
        tx.send(HelperEvent::Gone {}).unwrap();
        // Placed, so it goes in the log as unanswered.
        assert!(matches!(&c.poll()[..], [Do::Changed, Do::Log(Record { accepted: false, .. })]));
        assert_eq!(c.call.as_ref().unwrap().reason.as_deref(), Some("HelperGone"));
    }

    #[test]
    fn a_finished_call_goes_in_the_log() {
        // Ours, answered.
        let (mut c, told, mut wire) = calls();
        c.place("them", Media::Audio, false, fake(&told));
        let tx = wire(&mut c);
        let id = c.call.as_ref().unwrap().call_id;
        tx.send(state(id, Step::Connected)).unwrap();
        tx.send(state(id, Step::Ended)).unwrap();
        let steps = c.poll();
        let Some(Do::Log(r)) = steps.last() else { panic!("{steps:?}") };
        assert!(!r.incoming && r.accepted && r.peer == "them" && r.call_id == id);
        assert!(r.started_ms > 0 && r.started_ms <= crate::model::now_millis());

        // Theirs, turned away while it rang: not accepted.
        let (mut c, told, mut wire) = calls();
        c.received("them", 1, 5, Signal::Offer { media: Media::Audio, opaque: "00".into() }, 3_000, "aa", "bb", false, fake(&told));
        let tx = wire(&mut c);
        tx.send(state(5, Step::Ringing)).unwrap();
        c.poll();
        c.hangup();
        assert!(c.call.as_ref().unwrap().declined);
        tx.send(HelperEvent::State { peer: "them".into(), call_id: 5, state: Step::Ended, media: None, reason: Some("LocalHangup".into()) }).unwrap();
        let steps = c.poll();
        let Some(Do::Log(r)) = steps.last() else { panic!("{steps:?}") };
        assert!(r.incoming && !r.accepted);
        // Its time is when the offer was sent.
        assert!(crate::model::now_millis() - r.started_ms >= 3_000);
    }

    #[test]
    fn a_call_another_of_our_devices_took_is_its_to_log() {
        let (mut c, told, mut wire) = calls();
        c.received("them", 1, 5, Signal::Offer { media: Media::Audio, opaque: "00".into() }, 0, "aa", "bb", false, fake(&told));
        let tx = wire(&mut c);
        tx.send(HelperEvent::State { peer: "them".into(), call_id: 5, state: Step::Ended, media: None, reason: Some("RemoteHangupAccepted".into()) }).unwrap();
        assert_eq!(c.poll(), vec![Do::Changed]);
        // One never placed (no relays to hide behind) isn't a call either.
        let (mut c, told, mut wire) = calls();
        c.place("them", Media::Audio, true, fake(&told));
        let tx = wire(&mut c);
        tx.send(state(c.call.as_ref().unwrap().call_id, Step::Outgoing)).unwrap();
        c.poll();
        assert_eq!(c.relays(Vec::new()), vec![Do::Changed]);
    }

    #[test]
    fn devices_are_heard_and_switched() {
        let line = r#"{"ev":"devices","inputs":[{"id":"mic-1","name":"Desk mic"}],"outputs":[{"id":"","name":""},{"id":"spk-1","name":"Speakers"}],"input":"mic-1","output":"spk-1","default_input":"mic-1","default_output":"spk-1"}"#;
        let heard: HelperEvent = serde_json::from_str(line).unwrap();
        let HelperEvent::Devices(d) = &heard else { panic!("{heard:?}") };
        assert_eq!(Devices::named(&d.outputs).map(|d| d.id.as_str()).collect::<Vec<_>>(), ["spk-1"]);
        let (mut c, told, mut wire) = calls();
        c.place("them", Media::Audio, false, fake(&told));
        let tx = wire(&mut c);
        told.names();
        tx.send(heard.clone()).unwrap();
        assert_eq!(c.poll(), vec![Do::Changed]);
        assert_eq!(c.devices.as_ref().unwrap().input.as_deref(), Some("mic-1"));
        c.switch_device(false, "spk-1");
        assert_eq!(told.names(), ["speaker"]);
        assert_eq!(serde_json::to_value(Command::Mic { id: "m".into() }).unwrap(), serde_json::json!({"cmd": "mic", "id": "m"}));
    }

    #[test]
    fn video_goes_on_and_off() {
        // The helper's words for the camera.
        assert_eq!(serde_json::to_value(Command::Camera { on: true, id: None }).unwrap(), serde_json::json!({"cmd": "camera", "on": true}));
        assert_eq!(serde_json::to_value(Command::Camera { on: false, id: Some("cam".into()) }).unwrap(), serde_json::json!({"cmd": "camera", "on": false, "id": "cam"}));
        let heard: HelperEvent = serde_json::from_str(r#"{"ev":"camera","on":false,"error":"no camera"}"#).unwrap();
        assert_eq!(heard, HelperEvent::Camera { on: false, error: Some("no camera".into()) });
        let devices: HelperEvent = serde_json::from_str(r#"{"ev":"devices","inputs":[],"outputs":[],"cameras":[{"id":"c1","name":"FaceTime"}],"input":null,"output":null,"camera":"c1","default_input":null,"default_output":null,"default_camera":"c1"}"#).unwrap();
        assert!(matches!(devices, HelperEvent::Devices(d) if d.cameras.len() == 1 && d.camera.as_deref() == Some("c1")));

        // Placed as video: the call says so; the camera is the app's to turn on.
        let (mut c, told, mut wire) = calls();
        c.place("them", Media::Video, false, fake(&told));
        let tx = wire(&mut c);
        let id = c.call.as_ref().unwrap().call_id;
        let call: Vec<String> = told.0.lock().unwrap().split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(|l| String::from_utf8_lossy(l).into_owned()).collect();
        assert!(call[0].contains(r#""video":true"#), "{call:?}");
        told.names();
        assert_eq!(c.set_camera(true), vec![Do::Changed]);
        assert_eq!(told.names(), ["camera"]);
        assert!(c.call.as_ref().unwrap().camera);
        // Theirs on, then off.
        tx.send(HelperEvent::RemoteVideo { on: true }).unwrap();
        assert_eq!(c.poll(), vec![Do::Changed]);
        assert!(c.call.as_ref().unwrap().remote_video);
        tx.send(HelperEvent::RemoteVideo { on: false }).unwrap();
        c.poll();
        assert!(!c.call.as_ref().unwrap().remote_video);
        // A camera that couldn't start is off, and the person is told why.
        tx.send(HelperEvent::Camera { on: false, error: Some("busy".into()) }).unwrap();
        let steps = c.poll();
        assert!(!c.call.as_ref().unwrap().camera);
        assert!(matches!(&steps[..], [Do::Changed, Do::Notice(_)]), "{steps:?}");
        // Over: nothing of the video is left on.
        c.set_camera(true);
        tx.send(HelperEvent::RemoteVideo { on: true }).unwrap();
        tx.send(state(id, Step::Ended)).unwrap();
        c.poll();
        let call = c.call.as_ref().unwrap();
        assert!(!call.camera && !call.remote_video);
    }

    #[test]
    fn a_video_call_is_answered_with_or_without_the_camera() {
        for video in [true, false] {
            let (mut c, told, mut wire) = calls();
            c.received("them", 2, 5, Signal::Offer { media: Media::Video, opaque: "00".into() }, 0, "aa", "bb", false, fake(&told));
            let tx = wire(&mut c);
            tx.send(state(5, Step::Ringing)).unwrap();
            c.poll();
            told.names();
            assert_eq!(c.accept(video), vec![Do::Changed]);
            // The camera starts before the answer goes, so the first frames are there for it.
            assert_eq!(told.names(), if video { vec!["camera", "accept"] } else { vec!["accept"] });
            assert_eq!(c.call.as_ref().unwrap().camera, video);
        }
    }

    /// Two real helpers call each other (`selftest`). Needs the helper built
    /// (helper/sr-call, `cargo build --release`); skipped when it isn't.
    #[test]
    fn two_helpers_call_each_other() {
        if Helper::program().is_none() {
            eprintln!("skipped: helper/sr-call isn't built");
            return;
        }
        selftest().expect("the call");
    }
}
