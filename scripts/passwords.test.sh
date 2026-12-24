#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs the macOS password picker's Swift and page script against made-up pages, exports and logins.
# It never opens the Keychain or asks for Touch ID.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
xcrun swiftc -swift-version 5 -parse-as-library -warnings-as-errors -target "$(uname -m)-apple-macos14.0" \
  crates/engine/src/passwords.swift crates/engine/src/passwords/*.swift \
  crates/engine/tests/passwords/PasswordsTests.swift -o "$out/check"
"$out/check"
