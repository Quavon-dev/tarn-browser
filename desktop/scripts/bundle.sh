#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds target/desktop/Tarn.app: the Rune shell with Chromium's framework and the helper apps
# macOS needs for Chromium's processes. The helpers are hard links to the shell's own binary,
# which hands a helper launch straight to Chromium. Needs CEF_PATH (scripts/fetch-cef.sh).
# TARN_BUNDLE_ID and TARN_BUILD_VERSION name the app. Only a release build (`release` with
# TARN_RELEASE_BUILD set) may take the installed Tarn's id, after which macOS and WebKit file its data.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
profile="${1:-debug}"
id="${TARN_BUNDLE_ID:-de.quavon.tarn.desktop.dev}"
version="${TARN_BUILD_VERSION:-0.0.1}"
if [[ "$profile" == release && -n "${TARN_RELEASE_BUILD:-}" ]]; then
  [[ "$id" == de.quavon.tarn && -n "${TARN_BUILD_VERSION:-}" ]] || { echo "a release build needs TARN_BUNDLE_ID=de.quavon.tarn and a TARN_BUILD_VERSION" >&2; exit 1; }
elif [[ ! "$id" =~ ^[a-z.]+\.dev$ ]]; then
  echo "TARN_BUNDLE_ID: only a release build may have an id that does not end in .dev" >&2
  exit 1
fi
[[ "$version" =~ ^[0-9]+(\.[0-9]+){2,3}$ ]] || { echo "TARN_BUILD_VERSION must read like 1.2.3" >&2; exit 1; }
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
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
$4
</dict></plist>
P
}
plist "$app/Contents/Info.plist" "$id" Tarn "<key>CFBundleIconFile</key><string>Tarn</string>
<key>CFBundleIconName</key><string>AppIcon</string>
<key>NSCameraUsageDescription</key><string>A website you allow can use the camera, for example for a video call.</string>
<key>NSMicrophoneUsageDescription</key><string>A website you allow can use the microphone, for example for a call. Tarn itself listens only while you hold the voice button.</string>
<key>NSSpeechRecognitionUsageDescription</key><string>Tarn turns what you say into a question on this Mac while you hold the voice button.</string>
<key>NSCalendarsFullAccessUsageDescription</key><string>If you turn on the calendar in the sidebar, Tarn shows today's events from your calendars there. They stay on this Mac.</string>
<key>NSLocationWhenInUseUsageDescription</key><string>A website you allow can see where you are, for example for a map.</string>
<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>Web site URL</string><key>CFBundleTypeRole</key><string>Viewer</string>
<key>CFBundleURLSchemes</key><array><string>http</string><string>https</string></array></dict></array>
<key>CFBundleDocumentTypes</key><array><dict><key>CFBundleTypeName</key><string>Tarn Space</string><key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string><key>LSItemContentTypes</key><array><string>de.quavon.tarn.space</string></array></dict></array>
<key>UTImportedTypeDeclarations</key><array><dict><key>UTTypeIdentifier</key><string>de.quavon.tarn.space</string>
<key>UTTypeDescription</key><string>Tarn Space</string><key>UTTypeConformsTo</key><array><string>public.json</string></array>
<key>UTTypeTagSpecification</key><dict><key>public.filename-extension</key><array><string>tarnspace</string></array></dict></dict></array>"
# The assistant runs the user's CLI through this helper, beside the app (`docs/threat-model.md` S17).
(cd "$root" && if [[ "$profile" == release ]]; then cargo build --release -p cli-bridge; else cargo build -p cli-bridge; fi)
cp "$root/target/$profile/tarn-cli-bridge" "$app/Contents/MacOS/tarn-cli-bridge"
cp -R "$CEF_PATH/Chromium Embedded Framework.framework" "$app/Contents/Frameworks/"
cp "$CEF_PATH/CREDITS.html" "$app/Contents/Resources/Chromium-CREDITS.html"
cp "$CEF_PATH/LICENSE.txt" "$app/Contents/Resources/CEF-LICENSE.txt"
cp "$root/packaging/third-party-licenses-desktop.txt" "$app/Contents/Resources/Third-Party-Licenses.txt"
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE.txt"
cp "$root/packaging/Tarn.icns" "$app/Contents/Resources/Tarn.icns"
# macOS 26 draws the icon in layers from Assets.car, older systems show Tarn.icns.
icon="$(mktemp -d)"
trap 'rm -rf "$icon"' EXIT
xcrun actool "$root/packaging/AppIcon.icon" --compile "$icon" --platform macosx --minimum-deployment-target 14.0 --app-icon AppIcon --output-partial-info-plist "$icon/Info.plist" >/dev/null
cp "$icon/Assets.car" "$app/Contents/Resources/Assets.car"
for flavor in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
  name="Tarn Helper$flavor"
  helper="$app/Contents/Frameworks/$name.app"
  mkdir -p "$helper/Contents/MacOS"
  ln "$exe" "$helper/Contents/MacOS/$name" 2>/dev/null || cp "$exe" "$helper/Contents/MacOS/$name"
  suffix="$(tr -d ' ()' <<<"$flavor" | tr '[:upper:]' '[:lower:]')"
  plist "$helper/Contents/Info.plist" "$id.helper${suffix:+.$suffix}" "$name" "<key>LSUIElement</key><true/>"
done
echo "$app"
