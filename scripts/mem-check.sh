#!/usr/bin/env bash
# Measure the release build's memory in two headless scenes, and fail when it is over budget:
# a change that holds on to pictures or bytes again doesn't ship. (0.1.4 kept every picture of
# every chat opened, decoded whole: 1.8 GB on a small account.)
#   scripts/mem-check.sh [path to sr-app]     (scripts/release.sh runs it before publishing)
# The unit tests (crates/sr-app/src/mem_tests.rs) hold the rules; this holds the whole
# process to a number, whatever kept the memory.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="${1:-target/dist/release/sr-app}"
[ -x "$BIN" ] || { echo "mem-check: no binary at $BIN"; exit 1; }

# Budgets, with room over what they measured when written (set one in the environment to try another).
IDLE_MB="${IDLE_MB:-140}"       # the demo chat at rest (90)
SCROLL_MB="${SCROLL_MB:-400}"   # a chat of 300 photos, 2400 x 1800, scrolled through (240 to 285: decodes in flight vary)
HELD="${HELD:-40}"              # pictures, and attachments' bytes, in memory at once: a screen and the rows around it (24)

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
export TMPDIR="$WORK"   # the scene's throwaway cache goes here too
mkdir "$WORK/photos"
sips -z 1800 2400 crates/sr-app/assets/demo-photo.png --out "$WORK/big.png" >/dev/null
# 300 different files from one picture: a text chunk each (so none share a decode).
python3 -I - "$WORK/big.png" "$WORK/photos" <<'PY'
import os, struct, sys, zlib
png = open(sys.argv[1], "rb").read()
assert png[-8:-4] == b"IEND"
for i in range(300):
    data = b"Comment\x00" + str(i).encode()
    chunk = struct.pack(">I", len(data)) + b"tEXt" + data + struct.pack(">I", zlib.crc32(b"tEXt" + data) & 0xFFFFFFFF)
    open(os.path.join(sys.argv[2], f"p{i:03}.png"), "wb").write(png[:-12] + chunk + png[-12:])
PY
python3 -I - > "$WORK/scroll.json" <<'PY'
import json
wheel = [{"t": 1 + i * 0.05, "type": "wheel", "x": 630, "y": 360, "dy": 300} for i in range(120)]
rest = [{"t": t, "type": "move", "x": 10 + t, "y": 10} for t in (9, 11, 12)]
print(json.dumps(wheel + rest))
PY
echo '[{"t": 3, "type": "move", "x": 10, "y": 10}]' > "$WORK/idle.json"

# Runs a scene; its stderr (the memory trace and `time -l`'s figures) is left in $WORK/<name>.err.
run() {
    local name="$1"; shift
    if ! /usr/bin/time -l env SR_LANG=en SR_MEM=1 "$@" --settle --snap "$WORK/$name.png" --size 1100x720 --scale 2 >/dev/null 2>"$WORK/$name.err"; then
        tail -5 "$WORK/$name.err"; echo "mem-check: the $name scene did not run"; exit 1
    fi
}
peak_mb() { awk '/peak memory footprint/ { printf "%d", $1 / 1048576 }' "$WORK/$1.err"; }

run idle "$BIN" --script "$WORK/idle.json" --scene demo
run scroll env SR_PHOTOS="$WORK/photos" "$BIN" --script "$WORK/scroll.json" --scene photos
IDLE=$(peak_mb idle)
SCROLL=$(peak_mb scroll)
# The most pictures and attachments held at any step of the scroll.
read -r PICTURES BYTES < <(sed -n 's/^mem: .*pictures \([0-9]*\) .*bytes \([0-9]*\) .*/\1 \2/p' "$WORK/scroll.err" | awk '{ if ($1 > p) p = $1; if ($2 > b) b = $2 } END { print p + 0, b + 0 }')

echo "mem-check: idle $IDLE MB (budget $IDLE_MB); 300 photos scrolled $SCROLL MB (budget $SCROLL_MB); held at once: $PICTURES pictures, $BYTES attachments (limit $HELD)"
FAIL=0
[ -n "$IDLE" ] && [ -n "$SCROLL" ] || { echo "mem-check: no memory figures"; exit 1; }
[ "$IDLE" -le "$IDLE_MB" ] || { echo "mem-check: idle memory is over budget"; FAIL=1; }
[ "$SCROLL" -le "$SCROLL_MB" ] || { echo "mem-check: memory while scrolling is over budget"; FAIL=1; }
[ "$PICTURES" -le "$HELD" ] && [ "$BYTES" -le "$HELD" ] || { echo "mem-check: more is held than a screen and its surroundings"; FAIL=1; }
[ "$PICTURES" -ge 3 ] || { echo "mem-check: the photos never loaded, so nothing was measured"; FAIL=1; }
exit $FAIL
