#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds tarn_<version>_<arch>.deb from the repository at /work inside a Debian or Ubuntu image;
# dpkg-shlibdeps fills Depends from the binary, so it names the distribution's WebKitGTK 6.0.
set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl build-essential pkg-config dpkg-dev \
  libgtk-4-dev libwebkitgtk-6.0-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev >/dev/null
sh /work/linux/packaging/rustup.sh
export PATH="$HOME/.cargo/bin:$PATH"
export TARN_APPS="${TARN_APPS:-$(/work/scripts/shipped-apps.sh)}"
cd /work/linux
sh packaging/build.sh
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(dpkg --print-architecture)
root=$(mktemp -d)/tarn
TARN_BIN=${CARGO_TARGET_DIR:-target}/release/tarn sh packaging/install.sh "$root"
work=$(mktemp -d)
mkdir -p "$work/debian" "$root/DEBIAN"
printf 'Source: tarn\n\nPackage: tarn\nArchitecture: any\n' > "$work/debian/control"
depends=$(cd "$work" && dpkg-shlibdeps -O "$root/usr/bin/tarn" | sed -n 's/^shlibs:Depends=//p')
recommends=
if [ "${TARN_APPS:-}" = next ]; then
  # Opened at run time, so dpkg-shlibdeps does not see them.
  depends="$depends, libfontconfig1, libvulkan1, libwayland-client0, libx11-6, libxcb1, libxkbcommon0, libxkbcommon-x11-0"
  recommends='Recommends: mesa-vulkan-drivers'
fi
sed '/^$/d' > "$root/DEBIAN/control" <<CONTROL
Package: tarn
Version: $version
Architecture: $arch
Maintainer: Tarn <accounts@quavon.de>
Depends: $depends
$recommends
Section: web
Priority: optional
Homepage: https://github.com/Quavon-dev/tarn-browser
Description: Private web browser on the system WebKitGTK 6.0
 Tarn with Shield levels, profiles and a private space, on the distribution's WebKitGTK 6.0.
CONTROL
out=${OUT:-/work/linux/dist}
mkdir -p "$out"
. /etc/os-release
dpkg-deb --root-owner-group --build "$root" "$out/tarn_${version}_${ID}${VERSION_ID}_${arch}.deb"
