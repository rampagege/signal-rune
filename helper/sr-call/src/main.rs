//! sr's calls: one RingRTC endpoint in a process of its own, run by sr only while a call is on.
//!
//! sr carries the signaling (as Signal `CallMessage`s) and draws the call; this process does
//! the media. It is a separate program because RingRTC's WebRTC and sr's libsignal each bring
//! a BoringSSL, and so that a call costs sr nothing when there is none.
//!
//! JSON lines: commands on stdin, events on stdout (logs on stderr; SR_CALL_LOG=info for more).
//!
//!     sr-call <our device id> [--no-audio] [--levels] [--mic <id>] [--speaker <id>] [--camera <id>] [--frames <socket>]
//!     sr-call --devices          (prints the microphones, speakers and cameras, one "devices" line, and exits)
//!     sr-call --camera-access    (prints {"ev":"camera_access","access":"granted|denied|restricted|undetermined"})
//!     sr-call --camera-request   (asks macOS for the camera, waits, prints the same line)
//!
//! `--frames`: sr's Unix socket for video frames (theirs, and our camera's for its preview);
//! see `frames.rs`.
//!
//! In:  {"cmd":"call","peer":"<aci>","call_id":1,"video":false}
//!      {"cmd":"proceed","call_id":1,"hide_ip":false,"ice":[{"username":"","password":"","hostname":"","urls":["turn:…"]}]}
//!      {"cmd":"accept","call_id":1}
//!      {"cmd":"hangup"}                       (ends the call; declines one that is ringing)
//!      {"cmd":"mute","on":true}
//!      {"cmd":"mic","id":"…"} | {"cmd":"speaker","id":"…"}          (switch devices during a call)
//!      {"cmd":"signal","from":"<aci>","device":1,"call_id":1,"age_ms":0,"their_key":"<hex>","our_key":"<hex>","msg":{…}}
//!      {"cmd":"camera","on":true[,"id":"…"]}  (our camera on or off: sent, and told to the other side; `id` another camera)
//!      {"cmd":"video","w":640,"h":360,"fps":30} | {"cmd":"snapshot","path":"…"}     (a generated picture; a received frame saved)
//!      {"cmd":"quit"}
//! Out: {"ev":"ready","device":1}
//!      {"ev":"devices","inputs":[{"id":"…","name":"…"}],"outputs":[…],"cameras":[…],"input":"<id in use>","output":"…","camera":"…","default_input":"…","default_output":"…","default_camera":"…"}
//!      {"ev":"camera","on":true} | {"ev":"camera","on":false,"error":"…"}   (it couldn't start)
//!      {"ev":"signal","to":"<aci>","to_device":null,"call_id":1,"msg":{…}}
//!      {"ev":"state","peer":"<aci>","call_id":1,"state":"incoming|outgoing|ringing|connecting|connected|ended|rejected|concluded","media":"audio","reason":"RemoteHangup"}
//!      {"ev":"remote_audio","on":true} | {"ev":"remote_video","on":true} | {"ev":"route","relayed":false}
//!      {"ev":"levels","captured":0,"received":0} | {"ev":"video","frames":30,"w":640,"h":360} | {"ev":"snapshot",…} | {"ev":"error","what":"…"}
//!
//! `msg` is Signal's `CallMessage`, opaque bytes in hex:
//!      {"type":"offer","media":"audio|video","opaque":"…"} | {"type":"answer","opaque":"…"}
//!      {"type":"ice","candidates":["…"]} | {"type":"hangup","kind":0,"device":0} | {"type":"busy"}

use std::{
    collections::{HashMap, HashSet},
    io::BufRead,
    path::PathBuf,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use ringrtc::{
    common::{
        CallConfig, CallId, CallMediaType, DeviceId, Result,
        actor::{Actor, Stopper},
    },
    core::{call_manager::CallManager, group_call, signaling},
    lite::{
        http,
        sfu::{DemuxId, UserId},
    },
    native::{CallState, CallStateHandler, GroupUpdate, GroupUpdateHandler, NativeCallContext, NativePlatform, PeerId, SignalingSender},
    webrtc::{
        media::{AudioTrack, VideoFrame, VideoPixelFormat, VideoSink, VideoSource, VideoTrack},
        peer_connection::AudioLevel,
        peer_connection_factory::{self as pcf, AudioDeviceList, IceServer, PeerConnectionFactory},
        peer_connection_observer::NetworkRoute,
    },
};
use serde_json::{Value, json};

#[cfg(target_os = "macos")]
mod camera;
mod frames;

/// An event, one line on stdout.
fn emit(event: Value) {
    println!("{event}");
}

struct StderrLog;
impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::max_level()
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{}] {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}
static LOG: StderrLog = StderrLog;

#[derive(Clone)]
struct Endpoint {
    device: DeviceId,
    actor: Actor<State>,
}

struct State {
    device: DeviceId,
    /// Kept for the life of the endpoint (its tracks and devices).
    pcf: PeerConnectionFactory,
    /// The devices in use (their ids), as switched during the call.
    choice: Choice,
    call_manager: CallManager<NativePlatform>,
    audio_track: AudioTrack,
    video_track: VideoTrack,
    video_source: VideoSource,
    sink: Sink,
    /// Report audio levels twice a second (`--levels`, for the tests).
    levels: bool,
    actor: Actor<Self>,
    /// The generated picture being sent: its size, the frame interval and how many went out.
    sending: Option<(u32, u32, Duration, u64)>,
    /// Our camera, while it's on; `camera_id` is the one asked for (`None`: the system's).
    #[cfg(target_os = "macos")]
    camera: Option<camera::Camera>,
    camera_id: Option<String>,
    /// Whether we send video (the camera or the generated picture): told to the other side
    /// once the call is connected, and again whenever it changes.
    video_on: bool,
}

/// Counts the frames received, and saves one when asked.
#[derive(Clone)]
struct Sink {
    frames: Arc<AtomicU64>,
}

/// Where the next received frame is saved (the sink is cloned by WebRTC, so this is shared).
static SNAPSHOT: LazyLock<Mutex<Option<PathBuf>>> = LazyLock::new(Mutex::default);

impl VideoSink for Sink {
    fn on_video_frame(&self, _demux_id: DemuxId, frame: VideoFrame) {
        // Upright, as the other side's camera was held.
        let frame = frame.apply_rotation();
        let (w, h) = (frame.width(), frame.height());
        let n = self.frames.fetch_add(1, Ordering::Relaxed) + 1;
        if n % 30 == 0 {
            emit(json!({"ev": "video", "frames": n, "w": w, "h": h}));
        }
        // To sr, to draw: BGRA (RingRTC gives RGBA).
        if frames::wanted() && w > 0 && h > 0 {
            let mut px = vec![0u8; (w * h * 4) as usize];
            if frame.to_rgba(&mut px) {
                for p in px.as_chunks_mut::<4>().0 {
                    p.swap(0, 2);
                }
                frames::put(frames::Frame { kind: frames::THEIRS, format: frames::BGRA, w, h, data: px });
            }
        }
        let Some(path) = SNAPSHOT.lock().unwrap().take() else { return };
        // What a UI would draw: the frame as RGBA.
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let ok = frame.to_rgba(&mut rgba) && save_png(&path, w, h, &rgba).is_ok();
        emit(json!({"ev": "snapshot", "ok": ok, "path": path, "w": w, "h": h}));
    }

    fn box_clone(&self) -> Box<dyn VideoSink> {
        Box::new(self.clone())
    }
}

fn save_png(path: &PathBuf, w: u32, h: u32, rgba: &[u8]) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(())
}

impl Endpoint {
    /// `audio`: open a microphone and speakers (`choice`'s when they're there, else the
    /// system's; a call without any still connects).
    fn start(device: DeviceId, audio: bool, levels: bool, choice: Choice, camera_id: Option<String>, stopper: &Stopper) -> Result<Self> {
        let actor = Actor::start("endpoint".to_string(), stopper.clone(), move |actor| {
            let endpoint = Endpoint { device, actor: actor.clone() };
            // Real sockets (not the simulated network of RingRTC's own example).
            let mut pcf = PeerConnectionFactory::new(&pcf::AudioConfig::default(), false, "", None)?;
            // Devices before the call, as RingRTC's example does. None found (no microphone,
            // say) is said and the call goes on without.
            if audio {
                match use_devices(&mut pcf, &choice, camera_id.as_deref()) {
                    Ok(list) => emit(list),
                    Err(e) => emit(json!({"ev": "error", "what": format!("audio devices: {e}")})),
                }
            }
            let platform = NativePlatform::new(pcf.clone(), Box::new(endpoint.clone()), true, Box::new(endpoint.clone()), Box::new(endpoint.clone()));
            let call_manager = CallManager::new(platform, http::DelegatingClient::new(endpoint))?;
            let audio_track = pcf.create_outgoing_audio_track()?;
            let video_source = pcf.create_outgoing_video_source()?;
            let video_track = pcf.create_outgoing_video_track(&video_source)?;
            audio_track.set_enabled(audio);
            video_track.set_enabled(false);
            Ok(State {
                device,
                pcf,
                choice,
                call_manager,
                audio_track,
                video_track,
                video_source,
                sink: Sink { frames: Arc::default() },
                levels,
                actor,
                sending: None,
                #[cfg(target_os = "macos")]
                camera: None,
                camera_id,
                video_on: false,
            })
        })?;
        Ok(Endpoint { device, actor })
    }
}

/// The microphone and speakers asked for (their RingRTC ids); `None` is the system's.
#[derive(Clone, Default)]
struct Choice {
    mic: Option<String>,
    speaker: Option<String>,
}

/// The devices, once the system has listed them (it may take a moment after start).
fn device_lists(pcf: &mut PeerConnectionFactory) -> Result<(AudioDeviceList, AudioDeviceList)> {
    let some = |l: &AudioDeviceList| !l.list.is_empty() || l.default.default_for_voip().is_some();
    let start = std::time::Instant::now();
    loop {
        let (outputs, inputs) = (pcf.get_audio_playout_devices(), pcf.get_audio_recording_devices());
        if let (Ok(o), Ok(i)) = (&outputs, &inputs)
            && some(o)
            && some(i)
        {
            return Ok((i.clone(), o.clone()));
        }
        if start.elapsed() > Duration::from_secs(5) {
            return Ok((inputs?, outputs?));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The "devices" event: what there is, what is in use (`camera`: the one asked for), and the
/// system's defaults.
fn devices(pcf: &mut PeerConnectionFactory, choice: &Choice, camera: Option<&str>) -> Result<Value> {
    let (inputs, outputs) = device_lists(pcf)?;
    let list = |l: &AudioDeviceList| l.list.iter().map(|d| json!({"id": d.unique_id, "name": d.name})).collect::<Vec<_>>();
    let default = |l: &AudioDeviceList| l.default.default_for_voip().map(|d| d.unique_id);
    let in_use = |l: &AudioDeviceList, want: &Option<String>| want.clone().filter(|id| l.list.iter().any(|d| &d.unique_id == id)).or_else(|| default(l));
    #[cfg(target_os = "macos")]
    let (cameras, default_camera) = (camera::list(), camera::default_id());
    #[cfg(not(target_os = "macos"))]
    let (cameras, default_camera): (Vec<(String, String)>, Option<String>) = (Vec::new(), None);
    let camera_in_use = camera.filter(|id| cameras.iter().any(|(c, _)| c == id)).map(str::to_string).or_else(|| default_camera.clone());
    let cameras: Vec<Value> = cameras.into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect();
    Ok(json!({
        "ev": "devices",
        "inputs": list(&inputs), "outputs": list(&outputs), "cameras": cameras,
        "input": in_use(&inputs, &choice.mic), "output": in_use(&outputs, &choice.speaker), "camera": camera_in_use,
        "default_input": default(&inputs), "default_output": default(&outputs), "default_camera": default_camera,
    }))
}

/// Open the chosen microphone and speakers, or the system's when those aren't there (unplugged
/// since they were picked). Says what's in use.
fn use_devices(pcf: &mut PeerConnectionFactory, choice: &Choice, camera: Option<&str>) -> Result<Value> {
    let listed = devices(pcf, choice, camera)?;
    let (input, output) = (listed["input"].as_str(), listed["output"].as_str());
    let (Some(input), Some(output)) = (input, output) else {
        return Err(anyhow::anyhow!("no microphone or no speakers"));
    };
    pcf.set_audio_playout_device_by_id(output, 0)?;
    pcf.set_audio_recording_device_by_id(input, 0)?;
    Ok(listed)
}

impl State {
    fn command(&mut self, c: &Value) -> Result<()> {
        let call_id = || CallId::new(c["call_id"].as_u64().unwrap_or(0));
        match c["cmd"].as_str().unwrap_or("") {
            "call" => {
                let media = if c["video"].as_bool() == Some(true) { CallMediaType::Video } else { CallMediaType::Audio };
                self.call_manager.create_outgoing_call(PeerId::from(c["peer"].as_str().unwrap_or("")), call_id(), media, self.device);
            }
            "proceed" => {
                // Signal's relay servers; with `hide_ip` only they are used, so the other side
                // never learns this machine's address.
                let text = |v: &Value| v.as_str().unwrap_or("").to_string();
                let mut ice: Vec<IceServer> = c["ice"]
                    .as_array()
                    .map(|list| list.iter().map(|s| IceServer::new(text(&s["username"]), text(&s["password"]), text(&s["hostname"]), s["urls"].as_array().map(|u| u.iter().map(text).collect()).unwrap_or_default())).collect())
                    .unwrap_or_default();
                if ice.is_empty() {
                    ice.push(IceServer::none());
                }
                let context = NativeCallContext::new(c["hide_ip"].as_bool() == Some(true), ice, self.audio_track.clone(), self.video_track.clone(), Box::new(self.sink.clone()));
                let levels = self.levels.then_some(Duration::from_millis(500));
                self.call_manager.proceed(call_id(), context, CallConfig::default(), levels);
            }
            "accept" => self.call_manager.accept_call(call_id()),
            "hangup" => self.call_manager.hangup(),
            "mute" => {
                let on = c["on"].as_bool() != Some(false);
                self.audio_track.set_enabled(!on);
                if let Ok(mut connection) = self.call_manager.active_connection() {
                    connection.update_sender_status(signaling::SenderStatus { audio_enabled: Some(!on), ..Default::default() })?;
                }
            }
            "mic" | "speaker" => {
                let id = c["id"].as_str().unwrap_or("").to_string();
                if c["cmd"] == "mic" {
                    self.pcf.set_audio_recording_device_by_id(&id, 0)?;
                    self.choice.mic = Some(id);
                } else {
                    self.pcf.set_audio_playout_device_by_id(&id, 0)?;
                    self.choice.speaker = Some(id);
                }
                emit(devices(&mut self.pcf, &self.choice, self.camera_id.as_deref())?);
            }
            "signal" => self.received(c)?,
            "camera" => {
                // Another camera: the next start uses it (now, when ours is on).
                if let Some(id) = c["id"].as_str()
                    && self.camera_id.as_deref() != Some(id)
                {
                    self.camera_id = Some(id.to_string());
                    #[cfg(target_os = "macos")]
                    {
                        self.camera = None;
                    }
                }
                self.set_camera(c["on"].as_bool() != Some(false));
                if c["id"].is_string() {
                    emit(devices(&mut self.pcf, &self.choice, self.camera_id.as_deref())?);
                }
            }
            "video" => {
                let (w, h) = (c["w"].as_u64().unwrap_or(640) as u32, c["h"].as_u64().unwrap_or(360) as u32);
                let every = Duration::from_millis(1000 / c["fps"].as_u64().unwrap_or(30).max(1));
                self.video_track.set_enabled(true);
                self.video_on = true;
                self.tell_video();
                let start = self.sending.is_none();
                self.sending = Some((w, h, every, 0));
                if start {
                    self.send_frame();
                }
            }
            "snapshot" => *SNAPSHOT.lock().unwrap() = c["path"].as_str().map(PathBuf::from),
            other => emit(json!({"ev": "error", "what": format!("unknown command {other:?}")})),
        }
        Ok(())
    }

    /// Our camera on or off: its frames go to the call (and to sr, for the preview), and the
    /// other side is told. A camera that can't start says why and stays off.
    fn set_camera(&mut self, on: bool) {
        #[cfg(target_os = "macos")]
        {
            if on && self.camera.is_none() {
                let source = self.video_source.clone();
                let on_frame: camera::OnFrame = Arc::new(move |w, h, nv12: &[u8]| {
                    source.push_frame(VideoFrame::copy_from_slice(w, h, VideoPixelFormat::Nv12, nv12));
                    if frames::wanted() {
                        frames::put(frames::Frame { kind: frames::OURS, format: frames::NV12, w, h, data: nv12.to_vec() });
                    }
                });
                match camera::Camera::start(self.camera_id.as_deref(), on_frame) {
                    Ok(cam) => self.camera = Some(cam),
                    Err(e) => {
                        emit(json!({"ev": "camera", "on": false, "error": e}));
                        return;
                    }
                }
            } else if !on {
                self.camera = None;
            }
        }
        #[cfg(not(target_os = "macos"))]
        if on {
            emit(json!({"ev": "camera", "on": false, "error": "no camera here"}));
            return;
        }
        self.video_on = on;
        self.video_track.set_enabled(on);
        self.tell_video();
        emit(json!({"ev": "camera", "on": on}));
    }

    /// Tell the other side whether we send video (once there is a connection to tell).
    fn tell_video(&mut self) {
        if let Ok(mut connection) = self.call_manager.active_connection() {
            let status = signaling::SenderStatus { video_enabled: Some(self.video_on), ..Default::default() };
            if let Err(e) = connection.update_sender_status(status) {
                emit(json!({"ev": "error", "what": format!("video status: {e}")}));
            }
        }
    }

    /// One frame of a picture that moves (a bar across a gradient), and the next one scheduled.
    fn send_frame(&mut self) {
        let Some((w, h, every, n)) = self.sending else { return };
        let bar = (n * 8 % w as u64) as u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let on_bar = x.abs_diff(bar) < 24;
                rgba[i] = if on_bar { 255 } else { (x * 255 / w) as u8 };
                rgba[i + 1] = if on_bar { 255 } else { (y * 255 / h) as u8 };
                rgba[i + 2] = if on_bar { 255 } else { 96 };
                rgba[i + 3] = 255;
            }
        }
        self.video_source.push_frame(VideoFrame::copy_from_slice(w, h, VideoPixelFormat::Rgba, &rgba));
        // Its preview, as a camera's would be.
        if frames::wanted() {
            for p in rgba.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            frames::put(frames::Frame { kind: frames::OURS, format: frames::BGRA, w, h, data: rgba });
        }
        self.sending = Some((w, h, every, n + 1));
        self.actor.send_delayed(every, |state| state.send_frame());
    }

    /// Signaling from the peer, as sr got it in a Signal message.
    fn received(&mut self, c: &Value) -> Result<()> {
        let from = PeerId::from(c["from"].as_str().unwrap_or(""));
        let sender_device_id = c["device"].as_u64().unwrap_or(1) as DeviceId;
        let call_id = CallId::new(c["call_id"].as_u64().unwrap_or(0));
        let msg = &c["msg"];
        let bytes = |v: &Value| hex::decode(v.as_str().unwrap_or("")).unwrap_or_default();
        // The two accounts' identity keys: the call's media keys are bound to them.
        let (sender_identity_key, receiver_identity_key) = (bytes(&c["their_key"]), bytes(&c["our_key"]));
        match msg["type"].as_str().unwrap_or("") {
            "offer" => {
                let media = if msg["media"] == "video" { CallMediaType::Video } else { CallMediaType::Audio };
                let offer = signaling::Offer::new(media, bytes(&msg["opaque"]))?;
                let age = Duration::from_millis(c["age_ms"].as_u64().unwrap_or(0));
                let received = signaling::ReceivedOffer { offer, age, sender_device_id, receiver_device_id: self.device, sender_identity_key, receiver_identity_key };
                self.call_manager.received_offer(from, call_id, received);
            }
            "answer" => {
                let answer = signaling::Answer::new(bytes(&msg["opaque"]))?;
                self.call_manager.received_answer(from, call_id, signaling::ReceivedAnswer { answer, sender_device_id, sender_identity_key, receiver_identity_key });
            }
            "ice" => {
                let candidates = msg["candidates"].as_array().map(|list| list.iter().map(|c| signaling::IceCandidate { opaque: bytes(c) }).collect()).unwrap_or_default();
                self.call_manager.received_ice(from, call_id, signaling::ReceivedIce { ice: signaling::Ice { candidates }, sender_device_id });
            }
            "hangup" => {
                let typ = signaling::HangupType::from_i32(msg["kind"].as_i64().unwrap_or(0) as i32).unwrap_or(signaling::HangupType::Normal);
                let hangup = signaling::Hangup::from_type_and_device_id(typ, msg["device"].as_u64().unwrap_or(0) as DeviceId);
                self.call_manager.received_hangup(from, call_id, signaling::ReceivedHangup { hangup, sender_device_id });
            }
            "busy" => self.call_manager.received_busy(from, call_id, signaling::ReceivedBusy { sender_device_id }),
            other => emit(json!({"ev": "error", "what": format!("unknown signaling {other:?}")})),
        }
        Ok(())
    }
}

/// Signaling as JSON: the fields of Signal's `CallMessage` (opaque bytes in hex).
fn signaling_json(msg: &signaling::Message) -> Value {
    match msg {
        signaling::Message::Offer(offer) => json!({"type": "offer", "media": if offer.call_media_type == CallMediaType::Video { "video" } else { "audio" }, "opaque": hex::encode(&offer.opaque)}),
        signaling::Message::Answer(answer) => json!({"type": "answer", "opaque": hex::encode(&answer.opaque)}),
        signaling::Message::Ice(ice) => json!({"type": "ice", "candidates": ice.candidates.iter().map(|c| hex::encode(&c.opaque)).collect::<Vec<_>>()}),
        signaling::Message::Hangup(hangup) => {
            let (typ, device) = hangup.to_type_and_device_id();
            json!({"type": "hangup", "kind": typ as i32, "device": device.unwrap_or(0)})
        }
        signaling::Message::Busy => json!({"type": "busy"}),
    }
}

impl SignalingSender for Endpoint {
    fn send_signaling(&self, recipient_id: &str, call_id: CallId, receiver_device_id: Option<DeviceId>, msg: signaling::Message) -> Result<()> {
        emit(json!({"ev": "signal", "to": recipient_id, "to_device": receiver_device_id, "call_id": call_id.as_u64(), "msg": signaling_json(&msg)}));
        // sr sends it on; RingRTC is told it went (it doesn't wait on Signal's send).
        self.actor.send(move |state| state.call_manager.message_sent(call_id));
        Ok(())
    }

    fn send_call_message(&self, _recipient_id: UserId, _msg: Vec<u8>, _urgency: group_call::SignalingMessageUrgency) -> Result<()> {
        Ok(())
    }

    fn send_call_message_to_group(&self, _group_id: group_call::GroupId, _msg: Vec<u8>, _urgency: group_call::SignalingMessageUrgency, _recipients_override: HashSet<UserId>) -> Result<()> {
        Ok(())
    }

    fn send_call_message_to_adhoc_group(&self, _message: Vec<u8>, _urgency: group_call::SignalingMessageUrgency, _expiration: u64, _recipients_to_endorsements: HashMap<UserId, Vec<u8>>) -> Result<()> {
        Ok(())
    }
}

impl CallStateHandler for Endpoint {
    fn handle_call_state(&self, remote_peer_id: &str, call_id: CallId, call_state: CallState) -> Result<()> {
        let media = |m: CallMediaType| if m == CallMediaType::Video { "video" } else { "audio" };
        let mut event = json!({"ev": "state", "peer": remote_peer_id, "call_id": call_id.as_u64()});
        let (state, extra) = match call_state {
            CallState::Incoming(m) => ("incoming", json!({"media": media(m)})),
            CallState::Outgoing(m) => ("outgoing", json!({"media": media(m)})),
            CallState::Ringing => ("ringing", json!({})),
            CallState::Connecting => ("connecting", json!({})),
            CallState::Connected => ("connected", json!({})),
            CallState::Ended(reason, _) => ("ended", json!({"reason": format!("{reason:?}")})),
            CallState::Rejected(reason) => ("rejected", json!({"reason": format!("{reason:?}")})),
            CallState::Concluded => ("concluded", json!({})),
        };
        event["state"] = json!(state);
        for (k, v) in extra.as_object().into_iter().flatten() {
            event[k] = v.clone();
        }
        emit(event);
        match state {
            // Connected: the other side learns whether our video is on.
            "connected" => self.actor.send(|state| state.tell_video()),
            // Over: the camera goes off at once (its light with it).
            "ended" | "rejected" => self.actor.send(|state| {
                #[cfg(target_os = "macos")]
                {
                    state.camera = None;
                }
                state.video_on = false;
            }),
            _ => {}
        }
        Ok(())
    }

    fn handle_network_route(&self, _remote_peer_id: &str, network_route: NetworkRoute) -> Result<()> {
        emit(json!({"ev": "route", "relayed": network_route.local_relayed || network_route.remote_relayed}));
        Ok(())
    }

    fn handle_audio_levels(&self, _remote_peer_id: &str, captured_level: AudioLevel, received_level: AudioLevel) -> Result<()> {
        emit(json!({"ev": "levels", "captured": captured_level, "received": received_level}));
        Ok(())
    }

    fn handle_low_bandwidth_for_video(&self, _remote_peer_id: &str, recovered: bool) -> Result<()> {
        emit(json!({"ev": "low_bandwidth", "recovered": recovered}));
        Ok(())
    }

    fn handle_remote_audio_state(&self, _remote_peer_id: &str, enabled: bool) -> Result<()> {
        emit(json!({"ev": "remote_audio", "on": enabled}));
        Ok(())
    }

    fn handle_remote_video_state(&self, _remote_peer_id: &str, enabled: bool) -> Result<()> {
        emit(json!({"ev": "remote_video", "on": enabled}));
        Ok(())
    }

    fn handle_remote_sharing_screen(&self, _remote_peer_id: &str, enabled: bool) -> Result<()> {
        emit(json!({"ev": "remote_screen", "on": enabled}));
        Ok(())
    }
}

impl GroupUpdateHandler for Endpoint {
    fn handle_group_update(&self, _update: GroupUpdate) -> Result<()> {
        Ok(())
    }
}

impl http::Delegate for Endpoint {
    fn send_request(&self, _request_id: u32, _request: http::Request) {}
}

fn main() {
    let level = match std::env::var("SR_CALL_LOG").as_deref() {
        Ok("debug") => log::LevelFilter::Debug,
        Ok("info") => log::LevelFilter::Info,
        _ => log::LevelFilter::Warn,
    };
    let _ = log::set_logger(&LOG);
    log::set_max_level(level);
    ringrtc::webrtc::logging::set_logger(level);

    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    #[cfg(target_os = "macos")]
    if flag("--camera-access") || flag("--camera-request") {
        let access = if flag("--camera-request") && camera::access() == "undetermined" {
            if camera::request() { "granted" } else { "denied" }
        } else {
            camera::access()
        };
        emit(json!({"ev": "camera_access", "access": access}));
        return;
    }
    if flag("--devices") {
        // Only the lists: nothing is opened.
        let listed = PeerConnectionFactory::new(&pcf::AudioConfig::default(), false, "", None).and_then(|mut pcf| devices(&mut pcf, &Choice::default(), None));
        match listed {
            Ok(event) => emit(event),
            Err(e) => emit(json!({"ev": "error", "what": format!("devices: {e}")})),
        }
        return;
    }
    let device = args.first().and_then(|a| a.parse::<DeviceId>().ok()).unwrap_or(1);
    let choice = Choice { mic: value("--mic"), speaker: value("--speaker") };
    if let Some(path) = value("--frames")
        && let Err(e) = frames::connect(&path)
    {
        emit(json!({"ev": "error", "what": format!("frames: {e}")}));
    }
    let stopper = Stopper::new();
    let endpoint = match Endpoint::start(device, !flag("--no-audio"), flag("--levels"), choice, value("--camera"), &stopper) {
        Ok(endpoint) => endpoint,
        Err(e) => {
            emit(json!({"ev": "error", "what": format!("start: {e}")}));
            std::process::exit(1);
        }
    };
    emit(json!({"ev": "ready", "device": endpoint.device}));

    // stdin closing (sr gone) ends the call and the process, as "quit" does.
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(command) = serde_json::from_str::<Value>(&line) else {
            emit(json!({"ev": "error", "what": "not JSON"}));
            continue;
        };
        if command["cmd"] == "quit" {
            break;
        }
        endpoint.actor.send(move |state| {
            if let Err(e) = state.command(&command) {
                emit(json!({"ev": "error", "what": e.to_string()}));
            }
        });
    }
    endpoint.actor.send(|state| state.call_manager.hangup());
    std::thread::sleep(Duration::from_millis(200));
    stopper.stop_all_and_join();
}
