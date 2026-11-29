#!/usr/bin/env bash
# Shared by install-app.sh and release.sh: make_bundle <sr-app binary> <out dir> [identity]
# writes <out dir>/sr.app (icon, Info.plist with the workspace version, signature).
# The identity defaults to "sr release" (scripts/make-signing-identity.sh makes it once);
# SR_SIGN_IDENTITY overrides it.
make_bundle() {
  local bin="$1" out="$2" identity="${3:-${SR_SIGN_IDENTITY:-sr release}}"
  local stage="$out/sr.app" work
  work="$(mktemp -d)"
  rm -rf "$stage"
  mkdir -p "$stage/Contents/MacOS" "$stage/Contents/Resources"
  cp "$bin" "$stage/Contents/MacOS/sr"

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
  <key>NSMicrophoneUsageDescription</key><string>sr 使用麦克风录制语音消息。</string>
</dict></plist>
PLIST
  rm -rf "$work"

  # A stable identity keeps the Keychain's "Always Allow" and the notification permission
  # across updates; without one, sign ad hoc (macOS asks again after each update).
  if security find-certificate -c "$identity" >/dev/null 2>&1 && codesign --force --deep --sign "$identity" "$stage" >/dev/null 2>&1; then
    echo "signed with: $identity"
  else
    codesign --force --deep --sign - "$stage" >/dev/null 2>&1
    echo "signed ad hoc"
  fi
}
