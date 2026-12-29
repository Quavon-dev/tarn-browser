#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
source="$(cd "$(dirname "$0")" && pwd)/shipped-apps.sh"
root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
mkdir "$root/scripts" "$root/packaging"
cp "$source" "$root/scripts/"
status=0
expect() {
  local got
  got="$(TARN_BUILD_VERSION="$2" "$root/scripts/shipped-apps.sh" 2>/dev/null || echo refused)"
  [[ "$got" == "$1" ]] || { echo "shipped-apps: version '$2' -> '$got', expected '$1'" >&2; status=1; }
}
printf 'release=current\nnightly=next\n' > "$root/packaging/apps.conf"
expect current ""
expect next 0.3.0.5
[[ "$(env -u TARN_BUILD_VERSION "$root/scripts/shipped-apps.sh")" == current ]] || { echo "shipped-apps: an unset version must be a release" >&2; status=1; }
printf 'release=current\r\nnightly=next\r\n' > "$root/packaging/apps.conf"
expect current ""
expect next 0.3.0.5
printf 'release=old\n' > "$root/packaging/apps.conf"
expect refused ""
expect refused 0.3.0.5
exit "$status"
