#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Collects Tarn, the CEF runtime it loads from its own folder and the licence texts into DIR (Git
# Bash on Windows, with the Windows SDK and MSVC tools installed). tarn.exe is CEF's bootstrap
# launcher, which starts the Chromium sandbox and loads Tarn from tarn.dll, the release build
# of the crate packaging/windows/app.conf names (desktop/dll, or crates/app-dll for the GPUI app);
# it gets Tarn's icon, name and version, manifest and the 8 MiB main-thread stack the development tarn.exe links with.
# Unsigned: sign tarn.exe and tarn.dll with the same certificate, or the launcher refuses the DLL.
set -euo pipefail
cef="${CEF_PATH:?CEF_PATH must name the unpacked windows64 CEF build}"
dest="${1:?usage: package-windows.sh DIR}"
dll_crate="$(tr -d '\r' < packaging/windows/app.conf | sed -n 's/^dll_crate=//p')"
case "$dll_crate" in
  desktop/dll) dll=desktop/target/release/tarn_desktop_dll.dll licenses=third-party-licenses-desktop-windows.txt ;;
  crates/app-dll) dll=target/release/app_dll.dll licenses=third-party-licenses-windows.txt ;;
  *) echo "package-windows.sh: packaging/windows/app.conf names no known dll_crate: '$dll_crate'" >&2; exit 1 ;;
esac
tool() {
  command -v "$1" || { find "/c/Program Files (x86)/Windows Kits/10/bin" "/c/Program Files/Microsoft Visual Studio" "/c/Program Files (x86)/Microsoft Visual Studio" -ipath "*/x64/$1" 2>/dev/null | grep -iv "/Hostx86/" || true; } | sort -V | tail -1
}
mt="$(tool mt.exe)"
editbin="$(tool editbin.exe)"
[ -n "$mt" ] && [ -n "$editbin" ] || { echo "package-windows.sh: mt.exe and editbin.exe not found" >&2; exit 1; }
# tarn.dll links the Visual C++ runtime dynamically, which a clean Windows does not have.
crt="$( { find "/c/Program Files/Microsoft Visual Studio" "/c/Program Files (x86)/Microsoft Visual Studio" -ipath "*/VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT/vcruntime140.dll" 2>/dev/null | grep -iv "/onecore/" || true; } | sort -V | tail -1)"
[ -n "$crt" ] || { echo "package-windows.sh: vcruntime140.dll not found in the Visual Studio redistributables" >&2; exit 1; }
rm -rf "$dest"
mkdir -p "$dest"
version="${TARN_BUILD_VERSION:-$(tr -d '\r' < Cargo.toml | sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p')}"
[ -n "$version" ] || { echo "package-windows.sh: no version in TARN_BUILD_VERSION or Cargo.toml" >&2; exit 1; }
cp "$cef/bootstrap.exe" "$dest/tarn.exe"
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w scripts/set-exe-icon.ps1)" -Exe "$(cygpath -w "$dest/tarn.exe")" -Icon "$(cygpath -w packaging/windows/tarn.ico)" -Version "$version"
cp "$dll" "$dest/tarn.dll"
cp target/release/tarn-cli-bridge.exe "$dest/"
cp "$crt" "$dest/"
dumpbin="$(tool dumpbin.exe)"
if [ -n "$dumpbin" ]; then
  # A runtime DLL tarn.dll needs but the folder lacks would only fail on a clean machine.
  missing="$(MSYS2_ARG_CONV_EXCL='*' "$dumpbin" -nologo /dependents "$(cygpath -w "$dest/tarn.dll")" | tr -d '\r' | grep -ioE '^ +(vcruntime|msvcp|concrt)[^ ]*\.dll' | tr -d ' ' | while read -r dll; do [ -e "$dest/$dll" ] || [ -e "$dest/${dll,,}" ] || echo "$dll"; done)"
  [ -z "$missing" ] || { echo "package-windows.sh: tarn.dll needs runtime DLLs not shipped: $missing" >&2; exit 1; }
fi
"$mt" -nologo "-inputresource:$(cygpath -w "$dest/tarn.exe");#1" -manifest packaging/windows/tarn.manifest "-outputresource:$(cygpath -w "$dest/tarn.exe");#1"
"$editbin" -nologo -stack:0x800000 "$dest/tarn.exe"
cp "$cef"/*.dll "$cef"/*.pak "$cef"/*.dat "$cef"/*.bin "$dest/"
find "$cef" -maxdepth 1 -name '*.json' ! -name archive.json -exec cp {} "$dest/" \;
cp -R "$cef/locales" "$dest/"
cp LICENSE "$dest/LICENSE.txt"
cp "packaging/$licenses" "$dest/Third-Party-Licenses.txt"
cp "$cef/LICENSE.txt" "$dest/CEF-LICENSE.txt"
cp "$cef/CREDITS.html" "$dest/Chromium-CREDITS.html"
