#!/usr/bin/env bash
# Try the Keychain handover (crates/sr-app/src/secrets.rs) for real: two different debug builds
# of sr, each in a bundle signed as a release is, hand test secrets from one to the other.
# It uses the login keychain, but only test items (SR_SECRETS_TEST), which it removes; the
# app's own item and store aren't touched. A step that would have the Keychain ask fails here
# instead of waiting (it is stopped after a while).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -n "${SR_SIGN_IDENTITY:-}" ] || ./scripts/make-signing-identity.sh >/dev/null
source scripts/bundle.sh
unset SR_CALL_HELPER

WORK="$(mktemp -d)"
export SR_SECRETS_TEST="$WORK/data"
mkdir -p "$SR_SECRETS_TEST"
test_items() { security dump-keychain 2>/dev/null | sed -n 's/.*"svce"<blob>="\(dev\.signal-rune\.sr\.secrets-test[^"]*\)".*/\1/p'; }
cleanup() {
  test_items | while read -r item; do security delete-generic-password -s "$item" >/dev/null 2>&1 || true; done
  for app in "$WORK"/app1/sr.app "$WORK"/app2/sr.app "$WORK"/previous/sr.app; do forget_bundle "$app"; done
  rm -rf "$WORK"
}
trap cleanup EXIT

for n in 1 2; do
  SR_BUILD_TAG=$n cargo build -p sr-app 2>&1 | grep -E '^error' -A8 && exit 1
  mkdir -p "$WORK/bin$n" "$WORK/app$n"
  cp target/debug/sr-app "$WORK/bin$n/sr"
  # (The icon isn't drawn for these: the bundle is made all the same.)
  make_bundle "$WORK/bin$n/sr" "$WORK/app$n" >/dev/null 2>&1 || true
  codesign --verify --deep --strict "$WORK/app$n/sr.app"
done
cmp -s "$WORK/bin1/sr" "$WORK/bin2/sr" && { echo "handover-check: the two builds are the same"; exit 1; }
E1="$WORK/app1/sr.app/Contents/MacOS/sr"
E2="$WORK/app2/sr.app/Contents/MacOS/sr"

# Run a step, stopped if it waits (on a Keychain dialog, say); its output must hold $1.
step() {
  local want="$1" out; shift
  out="$(perl -e 'alarm 60; exec @ARGV' "$@" 2>&1 </dev/stdin)" || true
  case "$out" in
    *"$want"*) ;;
    *) echo "handover-check: FAILED: ${*##*/} said \"$out\", not \"$want\""; exit 1 ;;
  esac
}
# Version 1, with a passphrase, a 32-byte key, the passphrase "test-pass".
BLOB="0101$(printf '07%.0s' $(seq 32))$(printf 'test-pass' | xxd -p)"

echo "$BLOB" | step "not asked by a build signed as this one" "$E1" --adopt-secrets
[ ! -e "$SR_SECRETS_TEST/secrets-item" ] || { echo "handover-check: FAILED: secrets piped in were taken"; exit 1; }
echo "$BLOB" | step "seeded" "$E1" --secrets-seed
FIRST="$(cat "$SR_SECRETS_TEST/secrets-item")"
step "readable by build 1" "$E1" --secrets-check </dev/null

# Refused: a copy signed by someone else, the same certificate under another name, a program
# that doesn't know how (never started).
mkdir -p "$WORK/adhoc" "$WORK/other"
cp "$WORK/bin2/sr" "$WORK/adhoc/sr" && codesign -f -s - -i dev.signal-rune.sr "$WORK/adhoc/sr" 2>/dev/null
cp "$WORK/bin2/sr" "$WORK/other/sr" && codesign -f -s "${SR_SIGN_IDENTITY:-sr release}" -i dev.signal-rune.other "$WORK/other/sr" 2>/dev/null
step "isn't signed as this one" "$E1" --hand-over-secrets "$WORK/adhoc/sr" </dev/null
step "isn't signed as this one" "$E1" --hand-over-secrets "$WORK/other/sr" </dev/null
step "can't take them" "$E1" --hand-over-secrets /bin/ls </dev/null
[ "$(cat "$SR_SECRETS_TEST/secrets-item")" = "$FIRST" ] || { echo "handover-check: FAILED: a refused handover changed the item"; exit 1; }

# The handover, as an update does it: to the new build where it was unpacked, which is then
# moved into the old one's place and reads with nothing asked.
step "secrets handed over" "$E1" --hand-over-secrets "$E2" </dev/null
SECOND="$(cat "$SR_SECRETS_TEST/secrets-item")"
[ "$SECOND" != "$FIRST" ] || { echo "handover-check: FAILED: the file still names the old item"; exit 1; }
if security find-generic-password -s "$FIRST" >/dev/null 2>&1; then echo "handover-check: FAILED: the old item is still there"; exit 1; fi
mkdir -p "$WORK/previous" && mv "$WORK/app1/sr.app" "$WORK/previous/sr.app" && mv "$WORK/app2/sr.app" "$WORK/app1/sr.app"
step "readable by build 2" "$E1" --secrets-check </dev/null

cleanup
[ -z "$(test_items)" ] || { echo "handover-check: FAILED: test items left in the keychain"; exit 1; }
echo "handover-check: build 1 handed the secrets to build 2, which read them unasked; strangers were refused"
