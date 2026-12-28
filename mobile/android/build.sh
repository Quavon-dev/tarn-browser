#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
set -eu

cd "$(dirname "$0")"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
NDK="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/28.2.13676358}"
OUT=build/tarn/jni/arm64-v8a

BIN="$(echo "$NDK"/toolchains/llvm/prebuilt/*/bin)"
[ -x "$BIN/llvm-ar" ] || { echo "no Android NDK at $NDK" >&2; exit 1; }
export CC_aarch64_linux_android="$BIN/aarch64-linux-android28-clang"
export AR_aarch64_linux_android="$BIN/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"

(cd rust && cargo build --release --locked --target aarch64-linux-android)
rm -rf build/tarn
mkdir -p "$OUT"
"$BIN/llvm-strip" --strip-unneeded -o "$OUT/libtarn.so" "${CARGO_TARGET_DIR:-../target}/aarch64-linux-android/release/libtarn.so"

./gradle.sh --quiet clean ${GRADLE_TASK:-assembleDebug}
ls -l host/build/outputs/apk/*/*.apk
