#!/bin/bash
# Builds the Rust core (tarn-ios-core) for the SDK Xcode is building for.
set -euo pipefail
cd "$(dirname "$0")/../.."
export PATH="$HOME/.cargo/bin:$PATH"
target="${TARN_RUST_TARGET:-aarch64-apple-ios-sim}"
profile_flag=""
[ "${TARN_RUST_PROFILE:-debug}" = "release" ] && profile_flag="--release"
# Xcode's environment points at its own SDK and deployment target; cargo picks its own.
env -u SDKROOT -u IPHONEOS_DEPLOYMENT_TARGET cargo build -p tarn-ios-core --target "$target" $profile_flag
