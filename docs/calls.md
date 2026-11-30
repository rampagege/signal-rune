# Calls

One-to-one voice calls, experimental. Video and group calls are not built.

## Shape

```
sr (crates/sr-app)                      sr-call (helper/sr-call)
  call.rs   Calls: the call on screen     RingRTC + WebRTC: the media
  backend   signaling over Signal   <->   JSON lines over stdio
  ui        the bar, the button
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

## A call

1. Placed (`State::start_call`) or an offer arrives (`Event::CallSignal`): `Calls` starts the
   helper and asks for Signal's relay servers (`Cmd::CallPrepare` → `Event::CallRelays`).
2. The helper reports `incoming` or `outgoing`; once the relays are in, sr tells it to
   `proceed`, with the relays and whether to hide this machine's address.
3. `ringing` (theirs for a call placed, ours for one coming in: sr plays a tone and, for one
   coming in, shows a notification), then `accept`, then `connected`.
4. `ended`, with RingRTC's reason; the bar says why for three seconds, then the helper goes.

An offer older than two minutes (the queue catching up after sr was closed) doesn't ring: it
is the missed-call line the chat already shows. An offer during a call goes to RingRTC, which
answers busy; the call on screen stays.

## Privacy

- Relayed when it must be: with "Always relay calls" on (Settings → Privacy), and with
  anyone whose chat isn't accepted yet, the call only uses Signal's relays, so the other side
  never sees this machine's address. If Signal gives no relays then, the call isn't made.
- Someone blocked doesn't ring.
- The log (`diag.log`) has the call's steps and the kinds of signaling, never who.

## Checking it

- `cargo test -p sr-app call::`: the logic, and (when the helper is built) two real helpers
  calling each other.
- `sr-app --call-selftest`: the same with the helper beside the program; the release script
  runs it on the bundle before publishing.
- `helper/sr-call/run.py [--audio]`: two helpers with video (a generated picture) and,
  with `--audio`, the real microphone and speakers.
- A real call needs two accounts: nothing here places one.

## Not done yet

- The call log: an outgoing call leaves no line in the chat, and nothing is synced to the
  phone (`CallEvent`).
- Video (camera capture, drawing the frames), device choice, group calls.
- Checking microphone access before a call: without it the call connects and the other side
  hears nothing.
- The bar is a plain strip; its look is to be designed.
