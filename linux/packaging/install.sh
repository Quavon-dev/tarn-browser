#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Installs what build.sh built (the app, tarn-cli-bridge and the licence list), the desktop entry, its MIME type
# and the icons under $1 (a package root).
set -e
dest=$1
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
bin=${TARN_BIN:-$repo/linux/target/release/tarn}
install -Dm755 "$bin" "$dest/usr/bin/tarn"
install -Dm755 "$(dirname "$bin")/tarn-cli-bridge" "$dest/usr/bin/tarn-cli-bridge"
install -Dm644 "$here/de.quavon.tarn.desktop" "$dest/usr/share/applications/de.quavon.tarn.desktop"
install -Dm644 "$here/de.quavon.tarn.xml" "$dest/usr/share/mime/packages/de.quavon.tarn.xml"
install -Dm644 "$repo/crates/ui/brand/mark.svg" "$dest/usr/share/icons/hicolor/scalable/apps/de.quavon.tarn.svg"
install -Dm644 "$repo/crates/ui/brand/mark-original.svg" "$dest/usr/share/icons/hicolor/scalable/apps/de.quavon.tarn-original.svg"
install -Dm644 "$repo/LICENSE" "$dest/usr/share/licenses/tarn/LICENSE"
install -Dm644 "$(dirname "$bin")/third-party-licenses-linux.txt" "$dest/usr/share/licenses/tarn/third-party-licenses-linux.txt"
