#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Prints which apps this build ships, current or next: the line of packaging/apps.conf for
# a nightly (TARN_BUILD_VERSION is set) or for a release.
set -euo pipefail
build=release
[[ -z "${TARN_BUILD_VERSION:-}" ]] || build=nightly
apps="$(tr -d '\r' < "$(dirname "$0")/../packaging/apps.conf" | sed -n "s/^$build=//p")"
[[ "$apps" == current || "$apps" == next ]] || { echo "packaging/apps.conf: $build must be current or next, not '$apps'" >&2; exit 1; }
echo "$apps"
