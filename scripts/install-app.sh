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
make_bundle target/release/sr-app "$WORK"
STAGE="$WORK/sr.app"

# One client per store: stop any running copy (installed or dev build) first.
pkill -x sr 2>/dev/null || true
pkill -f target/release/sr-app 2>/dev/null || true
sleep 1
mkdir -p "$HOME/Applications"
rm -rf "$APP"
mv "$STAGE" "$APP"
echo "installed $APP"
open "$APP"
