#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds target/desktop/Tarn.app: the Rune shell with Chromium's framework and the helper apps
# macOS needs for Chromium's processes. The helpers are hard links to the shell's own binary,
# which hands a helper launch straight to Chromium. Needs CEF_PATH (scripts/fetch-cef.sh).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
profile="${1:-debug}"
: "${CEF_PATH:?set CEF_PATH to the unpacked CEF (scripts/fetch-cef.sh)}"
cd "$root/desktop"
if [[ "$profile" == release ]]; then cargo build --release; else cargo build; fi
exe="$root/desktop/target/$profile/tarn-desktop"
app="$root/target/desktop/Tarn.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources"
ln "$exe" "$app/Contents/MacOS/Tarn" 2>/dev/null || cp "$exe" "$app/Contents/MacOS/Tarn"
plist() {
  cat > "$1" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$2</string>
<key>CFBundleExecutable</key><string>$3</string>
<key>CFBundleName</key><string>$3</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>0.0.1</string>
<key>CFBundleShortVersionString</key><string>0.0.1</string>
<key>NSHighResolutionCapable</key><true/>
$4
</dict></plist>
P
}
plist "$app/Contents/Info.plist" de.quavon.tarn.desktop Tarn "<key>NSCameraUsageDescription</key><string>A website you allow can use the camera, for example for a video call.</string>
<key>NSMicrophoneUsageDescription</key><string>A website you allow can use the microphone, for example for a call.</string>"
cp -R "$CEF_PATH/Chromium Embedded Framework.framework" "$app/Contents/Frameworks/"
for flavor in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
  name="Tarn Helper$flavor"
  helper="$app/Contents/Frameworks/$name.app"
  mkdir -p "$helper/Contents/MacOS"
  ln "$exe" "$helper/Contents/MacOS/$name" 2>/dev/null || cp "$exe" "$helper/Contents/MacOS/$name"
  suffix="$(tr -d ' ()' <<<"$flavor" | tr '[:upper:]' '[:lower:]')"
  plist "$helper/Contents/Info.plist" "de.quavon.tarn.desktop.helper${suffix:+.$suffix}" "$name" "<key>LSUIElement</key><true/>"
done
echo "$app"
