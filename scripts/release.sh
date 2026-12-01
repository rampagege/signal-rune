#!/usr/bin/env bash
# Publish a release the app's updater accepts:
#   1. bump [workspace.package] version in Cargo.toml, write docs/releases/<version>.md, commit;
#   2. scripts/release.sh
# Builds with local paths stripped from the binary, checks its memory (scripts/mem-check.sh),
# bundles and signs it ("sr release"),
# zips it, signs the zip with the update key (~/.config/sr-release/update.key, never in the
# repo), tags, pushes and uploads both files to GitHub releases.
set -euo pipefail
cd "$(dirname "$0")/.."
REPO="rampagege/signal-rune"
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
TAG="v$VERSION"
NOTES="docs/releases/$VERSION.md"
gh_() { env -u GITHUB_TOKEN gh "$@"; }

[ -f "$HOME/.config/sr-release/update.key" ] || { echo "no update key (sr-app --release-keygen makes one)"; exit 1; }
[ -f "$NOTES" ] || { echo "write $NOTES first"; exit 1; }
git diff --quiet && git diff --cached --quiet || { echo "commit your changes first"; exit 1; }
if gh_ release view "$TAG" --repo "$REPO" >/dev/null 2>&1; then echo "$TAG is already released"; exit 1; fi
./scripts/make-signing-identity.sh >/dev/null

# Release build in its own target dir; no home or checkout paths in the binary.
export CARGO_TARGET_DIR="$PWD/target/dist"
# C and C++ dependencies (BoringSSL, SQLCipher) keep __FILE__ paths unless mapped too.
MAP="-ffile-prefix-map=$PWD=. -ffile-prefix-map=$HOME=~"
export CFLAGS="$MAP" CXXFLAGS="$MAP"
RUSTFLAGS="--remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=." cargo build --release -p sr-app
BIN="$CARGO_TARGET_DIR/release/sr-app"
# (Counted, not `grep -q`: an early exit would fail `strings` and, under pipefail, the check.)
LEAKS=$(strings "$BIN" | grep -c -e "$HOME" -e "/Users/" || true)
if [ "$LEAKS" != "0" ]; then echo "the binary still names a local path ($LEAKS); not publishing"; exit 1; fi
# Memory within budget (pictures and bytes follow the screen), or nothing is published.
./scripts/mem-check.sh "$BIN"
# The call helper, built the same way (its own workspace and target dir), and as clean of paths.
source scripts/bundle.sh
SR_CALL_HELPER="$(RUSTFLAGS="--remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=." build_call_helper "$CARGO_TARGET_DIR/call")"
export SR_CALL_HELPER
LEAKS=$(strings "$SR_CALL_HELPER" | grep -c -e "$HOME" || true)
if [ "$LEAKS" != "0" ]; then echo "the call helper still names a local path ($LEAKS); not publishing"; exit 1; fi
# The on-device AI helper (Swift), as clean of paths.
SR_AI_HELPER="$(build_ai_helper "$CARGO_TARGET_DIR/ai")"
export SR_AI_HELPER
LEAKS=$(strings "$SR_AI_HELPER" | grep -c -e "$HOME" -e "/Users/" || true)
if [ "$LEAKS" != "0" ]; then echo "the AI helper still names a local path ($LEAKS); not publishing"; exit 1; fi

OUT="$CARGO_TARGET_DIR/out-$VERSION"
rm -rf "$OUT"; mkdir -p "$OUT"
make_bundle "$BIN" "$OUT" "sr release"
codesign --verify --deep --strict "$OUT/sr.app"
# The bundle's own helper works: two of them call each other, driven by the bundle's sr.
# The next build (the updater, install-app.sh) tells whether this one can hand the Keychain
# secrets over by this text in it (see secrets.rs).
LC_ALL=C grep -aq -e '--adopt-secrets' "$OUT/sr.app/Contents/MacOS/sr" || { echo "the build doesn't carry --adopt-secrets as text: the Keychain handover would stop"; exit 1; }
"$OUT/sr.app/Contents/MacOS/sr" --call-selftest
ZIP="$OUT/sr-$VERSION.zip"
(cd "$OUT" && ditto -c -k --keepParent sr.app "$(basename "$ZIP")")
"$BIN" --release-sign "$ZIP" >/dev/null
# Zipped: the bundle here isn't an app to show (its icon, in notifications too).
forget_bundle "$OUT/sr.app"

git tag -a "$TAG" -m "sr $VERSION"
git push origin HEAD "$TAG"
gh_ release create "$TAG" "$ZIP" "$ZIP.sig" --repo "$REPO" --title "sr $VERSION" --notes-file "$NOTES"
echo "released $TAG"
