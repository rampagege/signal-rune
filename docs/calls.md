# Calls

One-to-one voice and video calls. Group calls are not built.

## Shape

```
sr (crates/sr-app)                      sr-call (helper/sr-call)
  call.rs   Calls: the call on screen     RingRTC + WebRTC: the media
  backend   signaling over Signal   <->   JSON lines over stdio
  ui        the call screen, the card
```

The media runs in a helper process, `sr-call`, which links Signal's RingRTC with Signal's
prebuilt WebRTC. It is a separate program, with a workspace and lock file of its own, because:

- WebRTC brings a BoringSSL whose symbols are the ones sr's libsignal (boring-sys) defines,
  and RingRTC pins another libsignal than sr; they can't share a program.
- sr starts it when a call starts and stops it after: no call, no cost.
- If WebRTC crashes, the call ends (`HelperGone`) and sr goes on.

sr carries the signaling. RingRTC makes offers, answers, ICE candidates, hangups and busy;
the helper hands them to sr, which sends them as Signal `CallMessage`s through presage
(`Cmd::CallSend`, in order, on one queue). What Signal delivers goes the other way
(`Event::CallSignal`), with the two accounts' identity keys, which RingRTC binds the call's
media keys to. The helper's protocol is at the top of `helper/sr-call/src/main.rs`.

## Video

- The camera is the helper's (`helper/sr-call/src/camera.rs`, AVFoundation): 640×480 at up
  to 30 fps, as Signal Desktop asks of its camera, handed to RingRTC as NV12. WebRTC's own
  capturers aren't in RingRTC's build. It runs only while our video is on, and goes off the
  moment the call ends.
- Frames come back to sr over a Unix socket sr makes in the temporary folder and passes as
  `--frames` (gone once the helper connects): theirs as BGRA, our camera's as NV12 for the
  preview. Only the newest frame of each waits to be written, so a slow screen gets fewer
  frames and the call never waits on it (`helper/sr-call/src/frames.rs`).
- sr draws them with Rune's `NativeSurface` (`call::Video`): theirs fills the call screen,
  ours (mirrored) sits in its corner; before theirs comes, ours fills it behind who and the
  call's state, as Signal's does while a video call rings.
- The camera needs macOS's consent: sr asks through the helper (`sr-call --camera-request`)
  before a video call is placed or answered with video. Refused, a dialog says where to allow
  it; a call coming in is then answered without video.
- A video call coming in offers Signal's three answers: decline, answer without video, answer
  with video. During a call the camera turns on and off (the other side is told, and shows
  their avatar while it's off); Settings → Calls and the call's device menu pick the camera.

## A call

1. Placed (`State::start_call`) or an offer arrives (`Event::CallSignal`): `Calls` starts the
   helper and asks for Signal's relay servers (`Cmd::CallPrepare` → `Event::CallRelays`).
2. The helper reports `incoming` or `outgoing`; once the relays are in, sr tells it to
   `proceed`, with the relays and whether to hide this machine's address.
3. `ringing` (theirs for a call placed, ours for one coming in: sr plays a tone and, for one
   coming in, shows a notification), then `accept`, then `connected`.
4. `ended`, with RingRTC's reason; the call screen says why for three seconds, then the helper goes.

An offer older than two minutes (the queue catching up after sr was closed) doesn't ring: it
is the missed-call line the chat already shows. An offer during a call goes to RingRTC, which
answers busy; the call on screen stays.

## Privacy

- Relayed when it must be: with "Always relay calls" on (Settings → Calls), and with
  anyone whose chat isn't accepted yet, the call only uses Signal's relays, so the other side
  never sees this machine's address. If Signal gives no relays then, the call isn't made.
- Someone blocked doesn't ring.
- The log (`diag.log`) has the call's steps and the kinds of signaling, never who.

## Checking it

- `cargo test -p sr-app call::`: the logic, and (when the helper is built) two real helpers
  calling each other.
- `sr-app --call-selftest`: the same with the helper beside the program; the release script
  runs it on the bundle before publishing.
  Both run video through to the screen (`call::Video`) with a generated picture: the camera
  isn't opened.
- `helper/sr-call/run.py [--audio]`: two helpers with video (a generated picture) and,
  with `--audio`, the real microphone and speakers.
- A real call needs two accounts: nothing here places one.

## On screen

- A call coming in: a card at the top of the window (decline, answer), over whatever is open.
- Placed or answered: the call screen in the chat's place (`ui/calling.rs`), dark in either
  theme as Signal's is; "最小化通话" makes it a pill over the chat, so the chat can be used.
- The microphone first (`State::with_mic`): macOS is asked when it hasn't been; refused, a
  dialog says where to allow it and no call is made (it would connect with no sound).
- Settings → Calls: whether calls ring here (off, an offer is only its line in the chat),
  the ringtones, the microphone and speakers (`sr-call --devices` lists them; the ids are
  macOS's, so a choice survives a restart; an unplugged one falls back to the system's), and
  "Always relay calls". The devices also switch during a call (`mic` / `speaker`).

## The call log

When a call ends, `Calls` says so (`Do::Log`): sr sends our other devices a `CallEvent` (as
Signal's apps do, so the phone's log has it) and keeps it in the chat, where it takes the
place of the offer's line (same call id). Its words are Signal Desktop's ("拨出语音通话",
"未接语音通话", "未接语音来电", "语音来电"), with "回拨" or "重拨" (or "回到通话" during the
call). A call another of our devices took is that device's to log; one never placed (no
relays to hide behind) isn't logged. Signal's call log has no duration, so neither do the lines.

## Not done yet

- Group calls, call links, screen sharing.
- Video hasn't been tried on a real call yet: the camera and the frames to sr are checked
  apart (the self-test sends a generated picture).
