//! Phase 0 of calls: one RingRTC endpoint in a process of its own.
//!
//! Commands come in as JSON lines on stdin and events go out as JSON lines on stdout, which is
//! how sr would drive it: sr carries the signaling (as Signal `CallMessage`s; here `run.py`
//! passes it between two of these), this process does the media.
//!
//! In:  {"cmd":"call","peer":"B","call_id":1,"video":true}
//!      {"cmd":"accept","call_id":1} | {"cmd":"hangup"} | {"cmd":"quit"}
//!      {"cmd":"signal","from":"A","device":1,"call_id":1,"msg":{…}}     (what the peer's "signal" event said)
//!      {"cmd":"video","w":640,"h":360,"fps":30}                          (send a generated picture)
//!      {"cmd":"snapshot","path":"/tmp/frame.png"}                        (save the next frame received)
//!      {"cmd":"audio"}                                                   (open the default microphone and speakers now;
//!                                                                         or start with --audio to have them from the start)
//! Out: {"ev":"ready"} | {"ev":"signal","to":"B","call_id":1,"msg":{…}} | {"ev":"state",…}
//!      {"ev":"video","frames":30,"w":640,"h":360} | {"ev":"snapshot",…} | {"ev":"route",…} | {"ev":"levels",…}

use std::{
    collections::{HashMap, HashSet},
    io::BufRead,
    path::PathBuf,
    sync::{
        Arc, Mutex,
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
        peer_connection_factory::{self as pcf, IceServer, PeerConnectionFactory},
        peer_connection_observer::NetworkRoute,
    },
};
use serde_json::{Value, json};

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
    id: PeerId,
    device: DeviceId,
    actor: Actor<State>,
}

struct State {
    id: PeerId,
    device: DeviceId,
    pcf: PeerConnectionFactory,
    call_manager: CallManager<NativePlatform>,
    context: NativeCallContext,
    audio_track: AudioTrack,
    video_track: VideoTrack,
    video_source: VideoSource,
    actor: Actor<Self>,
    /// The generated picture being sent: its size, the frame interval and how many went out.
    sending: Option<(u32, u32, Duration, u64)>,
}

/// Counts the frames received, and saves one when asked.
#[derive(Clone)]
struct Sink {
    frames: Arc<AtomicU64>,
    snapshot: Arc<Mutex<Option<PathBuf>>>,
}

impl VideoSink for Sink {
    fn on_video_frame(&self, _demux_id: DemuxId, frame: VideoFrame) {
        let (w, h) = (frame.width(), frame.height());
        let n = self.frames.fetch_add(1, Ordering::Relaxed) + 1;
        if n % 30 == 0 {
            emit(json!({"ev": "video", "frames": n, "w": w, "h": h}));
        }
        let Some(path) = self.snapshot.lock().unwrap().take() else { return };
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
    /// `audio`: open the default microphone and speakers from the start.
    fn start(id: &str, device: DeviceId, audio: bool, stopper: &Stopper) -> Result<Self> {
        let id = PeerId::from(id);
        let actor = Actor::start(format!("endpoint-{id}"), stopper.clone(), {
            let id = id.clone();
            move |actor| {
                let endpoint = Endpoint { id: id.clone(), device, actor: actor.clone() };
                // Real sockets (not the simulated network of RingRTC's own example).
                let mut pcf = PeerConnectionFactory::new(&pcf::AudioConfig::default(), false, "", None)?;
                if audio {
                    ringrtc::bin::utils::audio::set_default_audio_devices(&mut pcf)?;
                }
                let platform = NativePlatform::new(pcf.clone(), Box::new(endpoint.clone()), true, Box::new(endpoint.clone()), Box::new(endpoint.clone()));
                let call_manager = CallManager::new(platform, http::DelegatingClient::new(endpoint))?;
                let audio_track = pcf.create_outgoing_audio_track()?;
                let video_source = pcf.create_outgoing_video_source()?;
                let video_track = pcf.create_outgoing_video_track(&video_source)?;
                // Muted unless asked: phase 0 doesn't open the microphone on its own.
                audio_track.set_enabled(audio);
                let sink = Sink { frames: Arc::default(), snapshot: SNAPSHOT.clone() };
                // No relay servers: both ends are on this machine. (sr would pass Signal's TURN servers.)
                let context = NativeCallContext::new(false, vec![IceServer::none()], audio_track.clone(), video_track.clone(), Box::new(sink));
                Ok(State { id, device, pcf, call_manager, context, audio_track, video_track, video_source, actor, sending: None })
            }
        })?;
        Ok(Endpoint { id, device, actor })
    }
}

/// Where the next received frame is saved, shared with the sink (which WebRTC clones).
static SNAPSHOT: std::sync::LazyLock<Arc<Mutex<Option<PathBuf>>>> = std::sync::LazyLock::new(Arc::default);

impl State {
    fn command(&mut self, c: &Value) -> Result<()> {
        let call_id = || CallId::new(c["call_id"].as_u64().unwrap_or(0));
        match c["cmd"].as_str().unwrap_or("") {
            "call" => {
                let media = if c["video"].as_bool() == Some(true) { CallMediaType::Video } else { CallMediaType::Audio };
                self.call_manager.create_outgoing_call(PeerId::from(c["peer"].as_str().unwrap_or("")), call_id(), media, self.device);
            }
            "accept" => self.call_manager.accept_call(call_id()),
            "hangup" => self.call_manager.hangup(),
            "signal" => self.received(c)?,
            "video" => {
                let (w, h) = (c["w"].as_u64().unwrap_or(640) as u32, c["h"].as_u64().unwrap_or(360) as u32);
                let every = Duration::from_millis(1000 / c["fps"].as_u64().unwrap_or(30).max(1));
                self.video_track.set_enabled(true);
                if let Ok(mut connection) = self.call_manager.active_connection() {
                    connection.update_sender_status(signaling::SenderStatus { video_enabled: Some(true), ..Default::default() })?;
                }
                let start = self.sending.is_none();
                self.sending = Some((w, h, every, 0));
                if start {
                    self.send_frame();
                }
            }
            "snapshot" => *SNAPSHOT.lock().unwrap() = c["path"].as_str().map(PathBuf::from),
            "audio" => {
                // The default microphone and speakers, through RingRTC's own audio device module.
                ringrtc::bin::utils::audio::set_default_audio_devices(&mut self.pcf)?;
                self.audio_track.set_enabled(true);
                if let Ok(mut connection) = self.call_manager.active_connection() {
                    connection.update_sender_status(signaling::SenderStatus { audio_enabled: Some(true), ..Default::default() })?;
                }
            }
            other => emit(json!({"ev": "error", "what": format!("unknown command {other:?}")})),
        }
        Ok(())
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
        self.sending = Some((w, h, every, n + 1));
        self.actor.send_delayed(every, |state| state.send_frame());
    }

    /// Signaling from the peer (their "signal" event, as sr would get it in a Signal message).
    fn received(&mut self, c: &Value) -> Result<()> {
        let from = PeerId::from(c["from"].as_str().unwrap_or(""));
        let sender_device_id = c["device"].as_u64().unwrap_or(1) as DeviceId;
        let call_id = CallId::new(c["call_id"].as_u64().unwrap_or(0));
        let msg = &c["msg"];
        let opaque = |v: &Value| hex::decode(v.as_str().unwrap_or("")).unwrap_or_default();
        // In Signal these are the two accounts' identity keys; here, the names stand in.
        let (sender_identity_key, receiver_identity_key) = (from.as_bytes().to_vec(), self.id.as_bytes().to_vec());
        match msg["type"].as_str().unwrap_or("") {
            "offer" => {
                let media = if msg["media"] == "video" { CallMediaType::Video } else { CallMediaType::Audio };
                let offer = signaling::Offer::new(media, opaque(&msg["opaque"]))?;
                let received = signaling::ReceivedOffer { offer, age: Duration::ZERO, sender_device_id, receiver_device_id: self.device, sender_identity_key, receiver_identity_key };
                self.call_manager.received_offer(from, call_id, received);
            }
            "answer" => {
                let answer = signaling::Answer::new(opaque(&msg["opaque"]))?;
                self.call_manager.received_answer(from, call_id, signaling::ReceivedAnswer { answer, sender_device_id, sender_identity_key, receiver_identity_key });
            }
            "ice" => {
                let candidates = msg["candidates"].as_array().map(|list| list.iter().map(|c| signaling::IceCandidate { opaque: opaque(c) }).collect()).unwrap_or_default();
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

/// Signaling as JSON: the fields Signal's `CallMessage` has (opaque bytes in hex).
fn signaling_json(msg: &signaling::Message) -> Value {
    match msg {
        signaling::Message::Offer(offer) => json!({"type": "offer", "media": if offer.call_media_type == CallMediaType::Video { "video" } else { "audio" }, "opaque": hex::encode(&offer.opaque)}),
        signaling::Message::Answer(answer) => json!({"type": "answer", "opaque": hex::encode(&answer.opaque)}),
        signaling::Message::Ice(ice) => json!({"type": "ice", "candidates": ice.candidates.iter().map(|c| hex::encode(&c.opaque)).collect::<Vec<_>>()}),
        signaling::Message::Hangup(hangup) => {
            let (typ, device) = hangup.to_type_and_device_id();
            json!({"type": "hangup", "kind": typ as i32, "device": device})
        }
        signaling::Message::Busy => json!({"type": "busy"}),
    }
}

impl SignalingSender for Endpoint {
    fn send_signaling(&self, recipient_id: &str, call_id: CallId, receiver_device_id: Option<DeviceId>, msg: signaling::Message) -> Result<()> {
        emit(json!({"ev": "signal", "to": recipient_id, "from": self.id, "device": self.device, "to_device": receiver_device_id, "call_id": call_id.as_u64(), "msg": signaling_json(&msg)}));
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
        emit(json!({"ev": "state", "peer": remote_peer_id, "call_id": call_id.as_u64(), "state": call_state.to_string()}));
        // sr would fetch Signal's relay servers first (and, for an incoming call, ring).
        if let CallState::Incoming(_) | CallState::Outgoing(_) = call_state {
            self.actor.send(move |state| {
                let (context, config) = (state.context.clone(), CallConfig::default());
                state.call_manager.proceed(call_id, context, config, Some(Duration::from_millis(500)));
            });
        }
        Ok(())
    }

    fn handle_network_route(&self, _remote_peer_id: &str, network_route: NetworkRoute) -> Result<()> {
        emit(json!({"ev": "route", "route": format!("{network_route:?}")}));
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
    // SR_CALL_LOG=info (or debug) for more than warnings, on stderr.
    let level = match std::env::var("SR_CALL_LOG").as_deref() {
        Ok("debug") => log::LevelFilter::Debug,
        Ok("info") => log::LevelFilter::Info,
        _ => log::LevelFilter::Warn,
    };
    let _ = log::set_logger(&LOG);
    log::set_max_level(level);
    ringrtc::webrtc::logging::set_logger(level);

    let id = std::env::args().nth(1).unwrap_or_else(|| "A".into());
    let stopper = Stopper::new();
    let audio = std::env::args().any(|a| a == "--audio");
    let endpoint = Endpoint::start(&id, 1, audio, &stopper).expect("start the endpoint");
    emit(json!({"ev": "ready", "id": endpoint.id, "device": endpoint.device}));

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
    stopper.stop_all_and_join();
}
