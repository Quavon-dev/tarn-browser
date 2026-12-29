#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds the Linux app this build ships, linux/ or desktop/ (TARN_APPS, else scripts/shipped-apps.sh), as `tarn`
# into the release folder of CARGO_TARGET_DIR, beside its licence list and tarn-cli-bridge (not with --no-bridge).
set -eu
case ${CARGO_TARGET_DIR:-/} in /*) ;; *) export CARGO_TARGET_DIR="$PWD/$CARGO_TARGET_DIR" ;; esac
cd "$(dirname "$0")/../.."
target=${CARGO_TARGET_DIR:-linux/target}
apps=${TARN_APPS:-$(scripts/shipped-apps.sh)}
build() { cargo build --release --locked --target-dir "$target" --manifest-path "$@"; }
case $apps in
  next)
    licences=third-party-licenses-desktop-linux.txt
    cargo metadata --locked --format-version 1 --manifest-path vendor/rune/tools/shader-precompile/Cargo.toml >/dev/null
    sh vendor/rune/scripts/precompile-spv-shaders.sh
    TARN_RELEASE_BUILD=1 build desktop/Cargo.toml -p tarn-desktop
    cp "$target/release/tarn-desktop" "$target/release/tarn" ;;
  current)
    licences=third-party-licenses-linux.txt
    build linux/Cargo.toml ;;
  *) echo "TARN_APPS must be current or next, not '$apps'" >&2; exit 1 ;;
esac
[ "${1:-}" = --no-bridge ] || build crates/cli-bridge/Cargo.toml
cp "packaging/$licences" "$target/release/third-party-licenses-linux.txt"
