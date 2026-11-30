#!/usr/bin/env bash
# Snapshot a demo scene of sr headless, for checking a change by eye. Builds first, so the
# picture is of the code as it is now.
#
#   scripts/snap.sh <scene> <out.png> [options]
#     --size WxH        window size in points (1100x720)
#     --scale N         pixels per point (1)
#     --lang zh|en      interface language (zh)
#     --mode light|dark light or dark (dark)
#     --look ID         theme (ui/theme.rs PRESETS)
#     --x VALUE         SR_X, the scene's variant
#     --click X,Y[@T]   click at window point X,Y, T seconds in (2): repeat for more clicks
#     --crop X,Y,W,H    keep only this part (window points; x first)
#
# A headless run reads defaults and writes none of the person's files (backend::store_path).
set -euo pipefail
cd "$(dirname "$0")/.."
[ $# -ge 2 ] || { sed -n '2,15p' "$0"; exit 2; }
SCENE="$1"; OUT="$2"; shift 2
SIZE=1100x720; SCALE=1; LANG_=zh; MODE=dark; LOOK=""; X=""; CROP=""; CLICKS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --size) SIZE="$2"; shift 2 ;;
    --scale) SCALE="$2"; shift 2 ;;
    --lang) LANG_="$2"; shift 2 ;;
    --mode) MODE="$2"; shift 2 ;;
    --look) LOOK="$2"; shift 2 ;;
    --x) X="$2"; shift 2 ;;
    --click) CLICKS+=("$2"); shift 2 ;;
    --crop) CROP="$2"; shift 2 ;;
    *) echo "snap: unknown option $1" >&2; exit 2 ;;
  esac
done

cargo build -q -p sr-app 2>&1 | grep -E '^error' -A8 && exit 1

ARGS=(--settle --snap "$OUT" --scene "$SCENE" --size "$SIZE" --scale "$SCALE")
if [ ${#CLICKS[@]} -gt 0 ]; then
  SCRIPT="$(mktemp -t sr-snap).json"
  trap 'rm -f "$SCRIPT"' EXIT
  python3 -I - "$SCRIPT" "${CLICKS[@]}" <<'PY'
import json, sys
events = []
for c in sys.argv[2:]:
    at, _, t = c.partition("@")
    x, y = (float(v) for v in at.split(","))
    events.append({"t": float(t or 2.0), "x": x, "y": y})
json.dump(events, open(sys.argv[1], "w"))
PY
  ARGS=(--script "$SCRIPT" "${ARGS[@]}")
fi

LOG="$(env SR_LANG="$LANG_" SR_MODE="$MODE" ${LOOK:+SR_LOOK="$LOOK"} ${X:+SR_X="$X"} target/debug/sr-app "${ARGS[@]}" 2>&1 || true)"
if grep -qi panic <<<"$LOG"; then
  grep -i -A3 panic <<<"$LOG" >&2
  exit 1
fi

if [ -n "$CROP" ]; then
  IFS=, read -r CX CY CW CH <<<"$CROP"
  # sips takes height before width, and the offset as y then x.
  sips -c "$((CH * SCALE))" "$((CW * SCALE))" --cropOffset "$((CY * SCALE))" "$((CX * SCALE))" "$OUT" --out "$OUT" >/dev/null
fi
echo "$OUT"
