#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/codeql-scope.sh"
status=0
repo="$(mktemp -d)"
trap 'rm -rf "$repo"' EXIT
git -C "$repo" init -q
commit() { git -C "$repo" add -A && git -C "$repo" -c commit.gpgsign=false -c user.name=t -c user.email=t@t commit -qm "$1"; }
mkdir -p "$repo/crates/x" && echo 'fn x() {}' > "$repo/crates/x/a.rs" && echo a > "$repo/README.md" && commit base
base="$(git -C "$repo" rev-parse HEAD)"
expect() {
  local want="$1" path="$2" got
  git -C "$repo" reset -q --hard "$base"
  if [[ "$path" == "moved:"* ]]; then
    mkdir -p "$repo/docs" && git -C "$repo" mv crates/x/a.rs "docs/${path#moved:}"
  else
    mkdir -p "$repo/$(dirname "$path")" && echo change >> "$repo/$path"
  fi
  commit "$path"
  got="$(cd "$repo" && "$script")"
  [[ "$got" == "$want" ]] || { echo "codeql-scope: $path -> '$got', expected '$want'" >&2; status=1; }
}
for path in README.md docs/release.md .github/workflows/ci.yml .github/workflows/codeql.yml scripts/x.sh mobile/android/app/src/Main.kt; do
  expect analyze=false "$path"
done
for path in crates/x/a.rs crates/x/build.rs Cargo.lock fuzz/Cargo.lock mobile/android/rust/Cargo.toml rust-toolchain.toml \
  linux/rust-toolchain.toml .cargo/config.toml nsh-shared/.cargo/config.toml $'cr\xc3\xa9.rs' 'quote".rs' moved:a.md; do
  expect "" "$path"
done
git -C "$repo" checkout -q --orphan lone
[[ -z "$(cd "$repo" && "$script" 2>/dev/null)" ]] || { echo "codeql-scope: a commit without a parent must run the analysis" >&2; status=1; }
exit "$status"
