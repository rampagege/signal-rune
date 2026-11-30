#!/usr/bin/env python3
"""Two sr-call processes on this machine call each other, without Signal.

This script stands where sr and Signal would: it tells each side to proceed, and carries each
side's signaling to the other. A calls B with video, B answers, both send a generated picture,
each saves a frame it received, A hangs up. Prints what happened and when, and each process's
memory during the call. A check that the helper works after a change to it or to RingRTC.

    cargo build --release && python3 -I run.py [--audio]

--audio also opens the default microphone and speakers on both ends (they will hear each
other: expect an echo; macOS asks the terminal for microphone access the first time).
"""
import json
import os
import queue
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.join(HERE, "target", "release", "sr-call")
AUDIO = "--audio" in sys.argv
CALL_ID = 20261130
start = time.time()
events = queue.Queue()
seen = {"A": [], "B": []}


def spawn(name):
    log = open(os.path.join(out, f"{name}.log"), "w")
    p = subprocess.Popen([BIN, "1"] + (["--levels"] if AUDIO else ["--no-audio"]), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, text=True, bufsize=1)

    def pump():
        for line in p.stdout:
            try:
                events.put((name, json.loads(line)))
            except ValueError:
                pass

    threading.Thread(target=pump, daemon=True).start()
    return p


def send(p, **command):
    p.stdin.write(json.dumps(command) + "\n")
    p.stdin.flush()


def note(text):
    print(f"{time.time() - start:6.2f}s  {text}", flush=True)


def footprint_mb(pid):
    out = subprocess.run(["/usr/bin/footprint", "-p", str(pid)], capture_output=True, text=True).stdout
    for line in out.splitlines():
        if "Footprint:" in line:
            return line.split("Footprint:")[1].split("(")[0].strip()
    return "?"


def pump_until(done, timeout, what):
    """Relay signaling and record events until done() or the time is up."""
    deadline = time.time() + timeout
    while not done():
        try:
            name, ev = events.get(timeout=max(0.01, deadline - time.time()))
        except queue.Empty:
            note(f"TIMED OUT waiting for {what}")
            return False
        seen[name].append(ev)
        kind = ev.get("ev")
        if kind == "signal":
            # As sr would: to the peer, with the two "identity keys" (here, the names).
            other = procs[ev["to"]]
            send(other, cmd="signal", **{"from": name}, device=1, call_id=ev["call_id"], age_ms=0, their_key=name.encode().hex(), our_key=ev["to"].encode().hex(), msg=ev["msg"])
            size = len(json.dumps(ev["msg"]))
            note(f"{name} -> {ev['to']}  signaling: {ev['msg']['type']} ({size} bytes as JSON)")
        elif kind == "state":
            note(f"{name}  state {ev['state']} {ev.get('media') or ev.get('reason') or ''}")
            if ev["state"] in ("incoming", "outgoing"):
                # sr would fetch Signal's relay servers here; on one machine none are needed.
                send(procs[name], cmd="proceed", call_id=ev["call_id"], hide_ip=False, ice=[])
        elif kind in ("route", "remote_video", "snapshot", "error", "low_bandwidth"):
            note(f"{name}  {json.dumps({k: v for k, v in ev.items() if k != 'ev'})}  [{kind}]")
        if time.time() > deadline:
            note(f"TIMED OUT waiting for {what}")
            return False
    return True


def state_is(name, state):
    return lambda: any(e.get("ev") == "state" and e["state"] == state for e in seen[name])


def frames(name):
    return max([e["frames"] for e in seen[name] if e.get("ev") == "video"], default=0)


out = tempfile.mkdtemp(prefix="sr-call-")
procs = {"A": spawn("A"), "B": spawn("B")}
ok = pump_until(lambda: all(any(e.get("ev") == "ready" for e in seen[n]) for n in "AB"), 10, "both to start")
note("A calls B (video)")
send(procs["A"], cmd="call", peer="B", call_id=CALL_ID, video=True)
ok = ok and pump_until(lambda: state_is("A", "ringing")() and state_is("B", "ringing")(), 20, "B to ring")
note("B answers")
send(procs["B"], cmd="accept", call_id=CALL_ID)
ok = ok and pump_until(lambda: state_is("A", "connected")() and state_is("B", "connected")(), 20, "the call to connect")
connected = time.time()
for name in "AB":
    send(procs[name], cmd="video", w=640, h=360, fps=30)
ok = ok and pump_until(lambda: frames("A") >= 90 and frames("B") >= 90, 20, "three seconds of video each way")
for name in "AB":
    send(procs[name], cmd="snapshot", path=os.path.join(out, f"received-by-{name}.png"))
pump_until(lambda: all(any(e.get("ev") == "snapshot" for e in seen[n]) for n in "AB"), 5, "a saved frame each")
if AUDIO:
    # The microphone opens once macOS has the person's leave (a prompt, the first time).
    heard = lambda: all(any(e.get("ev") == "levels" and e["captured"] > 0 for e in seen[n]) for n in "AB")
    note("waiting for the microphones (allow the prompt if macOS asks)")
    if pump_until(heard, 60, "sound from both microphones"):
        note("both microphones are capturing; eight seconds of call audio")
        end = time.time() + 8
        pump_until(lambda: time.time() > end, 9, "the eight seconds")
memory = {name: footprint_mb(procs[name].pid) for name in "AB"}
elapsed = time.time() - connected
note("A hangs up")
send(procs["A"], cmd="hangup")
pump_until(lambda: any(e.get("ev") == "state" and e["state"] == "ended" for e in seen["B"]), 10, "B to see the hangup")
for p in procs.values():
    send(p, cmd="quit")
for p in procs.values():
    try:
        p.wait(timeout=5)
    except subprocess.TimeoutExpired:
        p.kill()

print()
for name in "AB":
    got = frames(name)
    size = next((f"{e['w']}x{e['h']}" for e in reversed(seen[name]) if e.get("ev") == "video"), "?")
    snap = next((e for e in seen[name] if e.get("ev") == "snapshot"), None)
    levels = [e for e in seen[name] if e.get("ev") == "levels"]
    loudest = (max([e["captured"] for e in levels], default=0), max([e["received"] for e in levels], default=0))
    print(f"{name}: received {got} frames ({size}) in {elapsed:.1f}s; frame saved: {bool(snap and snap['ok'])}; memory in the call: {memory[name]}")
    print(f"   audio: {len(levels)} level reports; loudest captured {loudest[0]}, loudest received {loudest[1]} (of 32767)")
print(f"frames and logs in {out}")
print("RESULT:", "ok" if ok and frames("A") >= 90 and frames("B") >= 90 else "FAILED")
