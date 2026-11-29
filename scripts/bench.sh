#!/usr/bin/env bash
# Like-for-like UI benchmark: Rune (crates/sr-bench-rune) vs GPUI (bench/gpui-spike, Copiale's spike).
# Opens real windows; keep them visible and don't touch input while it runs.
# Usage: scripts/bench.sh [reps]   -> bench/results/<timestamp>.txt
set -u
cd "$(dirname "$0")/.."
REPS=${1:-3}
OUT=bench/results/$(date +%Y%m%d-%H%M%S).txt
mkdir -p bench/results
RUNE=./target/release/sr-bench-rune
GPUI=./bench/gpui-spike/target/release/spike-gpui

cargo build --release -p sr-bench-rune >/dev/null 2>&1 || { echo "rune build failed"; exit 1; }
(cd bench/gpui-spike && cargo build --release >/dev/null 2>&1) || { echo "gpui build failed"; exit 1; }

log() { echo "$*" | tee -a "$OUT"; }
run() { # name timeout env... -- cmd...
  local name=$1 secs=$2; shift 2
  local envs=(); while [ "$1" != "--" ]; do envs+=("$1"); shift; done; shift
  env "${envs[@]}" perl -e "alarm $secs; exec @ARGV" "$@" 2>&1 | grep -E '^(bench|metrics):' | sed "s/^/[$name] /" | tee -a "$OUT"
}

log "# signal-rune UI bench $(date '+%F %T')"
log "# $(sysctl -n machdep.cpu.brand_string), $(sw_vers -productName) $(sw_vers -productVersion)"
system_profiler SPDisplaysDataType 2>/dev/null | grep -E "UI Looks like" | sed 's/^ */# display: /' | tee -a "$OUT"

log "## binary size (stripped)"
for b in "$RUNE" "$GPUI"; do
  t=$(mktemp); strip -o "$t" "$b"; log "$(basename "$b"): $(( $(stat -f %z "$t") / 1048576 )) MiB"; rm -f "$t"
done

log "## startup (main -> first frame) and idle RSS at 10 s"
for i in $(seq "$REPS"); do
  run rune 12 X=1 -- "$RUNE" --metrics
  run gpui-plain 12 SPIKE_PLAIN_TEXT=1 SPIKE_NO_IMAGES=1 -- "$GPUI" --metrics
  run gpui-markdown 12 SPIKE_NO_IMAGES=1 -- "$GPUI" --metrics
done

log "## scroll bench: newest -> oldest, 200 px per frame, paging 200 msgs / 30 ms"
for i in $(seq "$REPS"); do
  run rune 120 X=1 -- "$RUNE" --bench-scroll 200
  run gpui-plain 300 SPIKE_PLAIN_TEXT=1 SPIKE_NO_IMAGES=1 -- "$GPUI" --bench-scroll 200
  run gpui-markdown 300 SPIKE_NO_IMAGES=1 -- "$GPUI" --bench-scroll 200
done
log "# done -> $OUT"
