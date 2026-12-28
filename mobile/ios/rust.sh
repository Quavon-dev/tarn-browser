#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds the shared core for the platform Xcode builds and links it into the products.
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
case "$PLATFORM_NAME" in
iphonesimulator) target=aarch64-apple-ios-sim ;;
iphoneos) target=aarch64-apple-ios ;;
*) echo "error: no core for $PLATFORM_NAME" >&2; exit 1 ;;
esac
release=--release profile=release
[ "$CONFIGURATION" = Debug ] && release= profile=debug
# Xcode's SDKROOT would also reach the build scripts, which run on the Mac.
env -u SDKROOT cargo rustc --locked -p tarn-mobile-ios --lib --crate-type staticlib --target "$target" $release
ln -sf "${CARGO_TARGET_DIR:-$PWD/target}/$target/$profile/libtarn_mobile_ios.a" "$BUILT_PRODUCTS_DIR/"
