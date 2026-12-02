#!/usr/bin/env bash
# Shared by install-app.sh and release.sh: make_bundle <sr-app binary> <out dir> [identity]
# writes <out dir>/sr.app (icon, Info.plist with the workspace version, signature), with the
# call helper beside sr when SR_CALL_HELPER names one (build_call_helper builds it).
# The identity defaults to "sr release" (scripts/make-signing-identity.sh makes it once);
# SR_SIGN_IDENTITY overrides it.
# Builds the call helper (helper/sr-call: RingRTC, a workspace of its own) and prints where it
# is. Its target dir is $1 (default: its own); RUSTFLAGS and CFLAGS apply as for sr.
build_call_helper() {
  local target="${1:-$PWD/helper/sr-call/target}"
  (cd helper/sr-call && CARGO_TARGET_DIR="$target" cargo build --release >&2)
  echo "$target/release/sr-call"
}

# Builds the on-device AI helper (helper/sr-ai: Swift, for Apple's on-device language model and
# speech transcriber, macOS 26+) into $1 (default: its own build dir) and prints where it is.
build_ai_helper() {
  local out="${1:-$PWD/helper/sr-ai/build}"
  mkdir -p "$out"
  (cd helper/sr-ai && swiftc -O -target arm64-apple-macos26.0 -file-prefix-map "$PWD=." main.swift -o "$out/sr-ai" >&2)
  echo "$out/sr-ai"
}

make_bundle() {
  local bin="$1" out="$2" identity="${3:-${SR_SIGN_IDENTITY:-sr release}}"
  local stage="$out/sr.app" work
  work="$(mktemp -d)"
  rm -rf "$stage"
  mkdir -p "$stage/Contents/MacOS" "$stage/Contents/Resources"
  cp "$bin" "$stage/Contents/MacOS/sr"
  # Calls: the helper beside sr, where sr looks for it.
  if [ -n "${SR_CALL_HELPER:-}" ]; then cp "$SR_CALL_HELPER" "$stage/Contents/MacOS/sr-call"; fi
  # Voice to text and summaries on this Mac: the AI helper beside sr.
  if [ -n "${SR_AI_HELPER:-}" ]; then cp "$SR_AI_HELPER" "$stage/Contents/MacOS/sr-ai"; fi

  # Icon: rendered by the app itself, headless.
  "$bin" --snap "$work/icon.png" --scene icon --size 512x512 --scale 2 >/dev/null 2>&1
  local iconset="$work/AppIcon.iconset" s
  mkdir "$iconset"
  for s in 16 32 128 256 512; do
    sips -z $s $s "$work/icon.png" --out "$iconset/icon_${s}x${s}.png" >/dev/null
    sips -z $((s*2)) $((s*2)) "$work/icon.png" --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
  done
  iconutil -c icns "$iconset" -o "$stage/Contents/Resources/AppIcon.icns"

  local version
  version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
  cat > "$stage/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>dev.signal-rune.sr</string>
  <key>CFBundleName</key><string>sr</string>
  <key>CFBundleDisplayName</key><string>sr</string>
  <key>CFBundleExecutable</key><string>sr</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.social-networking</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>sr 使用麦克风录制语音消息和进行通话。(sr uses the microphone for voice messages and calls.)</string>
  <key>NSCameraUsageDescription</key><string>sr 在视频通话中使用摄像头。(sr uses the camera for video calls.)</string>
</dict></plist>
PLIST
  rm -rf "$work"

  # A stable identity keeps the Keychain's "Always Allow" and the notification permission
  # across updates; without one, sign ad hoc (macOS asks again after each update).
  # The helper first (nested code is signed before what holds it), then the bundle.
  local helper="$stage/Contents/MacOS/sr-call" ai="$stage/Contents/MacOS/sr-ai"
  if security find-certificate -c "$identity" >/dev/null 2>&1 && { [ ! -f "$helper" ] || codesign --force --sign "$identity" --identifier dev.signal-rune.sr.call "$helper" >/dev/null 2>&1; } && { [ ! -f "$ai" ] || codesign --force --sign "$identity" --identifier dev.signal-rune.sr.ai "$ai" >/dev/null 2>&1; } && codesign --force --deep --sign "$identity" "$stage" >/dev/null 2>&1; then
    echo "signed with: $identity"
  else
    codesign --force --deep --sign - "$stage" >/dev/null 2>&1
    echo "signed ad hoc"
  fi
}

# macOS registers every sr.app it sees (all with one bundle id) and may show any of their icons,
# in notifications too: a copy that isn't the installed app is unregistered once done with.
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
forget_bundle() {
  "$LSREGISTER" -u "$1" >/dev/null 2>&1 || true
}
