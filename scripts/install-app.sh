#!/usr/bin/env bash
# Build sr and install it as ~/Applications/sr.app, then launch it.
# A bundle is what macOS needs for notifications, the Dock icon and launch at login.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release -p sr-app

APP="$HOME/Applications/sr.app"
WORK="$(mktemp -d)"
# The neutral signing identity, made once (see make-signing-identity.sh).
[ -n "${SR_SIGN_IDENTITY:-}" ] || ./scripts/make-signing-identity.sh >/dev/null
source scripts/bundle.sh
SR_CALL_HELPER="$(build_call_helper)"
export SR_CALL_HELPER
SR_AI_HELPER="$(build_ai_helper)"
export SR_AI_HELPER
make_bundle target/release/sr-app "$WORK"
STAGE="$WORK/sr.app"

# The Keychain knows each build only by its code hash and would ask for the login password
# again: the installed build hands its secrets to the new one instead (see secrets.rs). A build
# that can't (from before 0.1.11: it would start as the app) is left alone, and the Keychain
# asks once. It is told by the flag it passes on, "--adopt-secrets", which is in it as text;
# "--hand-over-secrets", which it answers to, may not be (an optimized build compares it as
# numbers). Both came in the same version.
OLD="$APP/Contents/MacOS/sr"
if [ -x "$OLD" ] && LC_ALL=C grep -aq -e '--adopt-secrets' "$OLD"; then
  "$OLD" --hand-over-secrets "$STAGE/Contents/MacOS/sr" || echo "the Keychain will ask once"
else
  echo "the installed build can't hand its secrets over: the Keychain will ask once"
fi

# One client per store: stop any running copy (installed or dev build) first.
pkill -x sr 2>/dev/null || true
pkill -f target/release/sr-app 2>/dev/null || true
sleep 1
mkdir -p "$HOME/Applications"
rm -rf "$APP"
forget_bundle "$STAGE"
mv "$STAGE" "$APP"
"$LSREGISTER" -f "$APP" >/dev/null 2>&1 || true
echo "installed $APP"
open "$APP"
