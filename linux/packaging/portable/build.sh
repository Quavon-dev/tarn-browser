#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds tarn-<version>-linux-<arch>.tar.gz from the repository at /work inside a Debian image: a
# folder that runs unpacked and keeps its data in Data beside the binary (the tarn-portable marker).
# It uses the system's WebKitGTK 6.0, as the packages do (docs/nsh-plan.md, "Portable download").
set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl build-essential pkg-config \
  libgtk-4-dev libwebkitgtk-6.0-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev >/dev/null
sh /work/linux/packaging/rustup.sh
export PATH="$HOME/.cargo/bin:$PATH"
cd /work/linux
cargo build --release --locked
cargo build --release --locked --manifest-path ../crates/cli-bridge/Cargo.toml --target-dir "${CARGO_TARGET_DIR:-target}"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name=tarn-$version-linux-$(uname -m)
release=${CARGO_TARGET_DIR:-target}/release
dir=$(mktemp -d)/$name
install -Dm755 "$release/tarn" "$dir/tarn"
install -Dm755 "$release/tarn-cli-bridge" "$dir/tarn-cli-bridge"
install -Dm644 /dev/null "$dir/tarn-portable"
install -Dm644 ../LICENSE "$dir/LICENSE"
install -Dm644 ../packaging/third-party-licenses-linux.txt "$dir/third-party-licenses-linux.txt"
out=${OUT:-/work/linux/dist}
mkdir -p "$out"
tar -C "$(dirname "$dir")" --owner=0 --group=0 --numeric-owner -czf "$out/$name.tar.gz" "$name"
