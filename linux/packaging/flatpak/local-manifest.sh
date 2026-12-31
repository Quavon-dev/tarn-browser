#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Writes de.quavon.tarn.local.yml: the Flathub manifest with this checkout as the source instead of the
# release tag, for CI and local builds. It holds the Rune shell, compiled without the release's optimisation, which takes most of the build.
set -e
here=$(cd "$(dirname "$0")" && pwd)
python3 -I - "$here/de.quavon.tarn.yml" "$here/de.quavon.tarn.local.yml" <<'EOF'
import sys
lines = open(sys.argv[1]).read().split("\n")
env = lines.index("        CARGO_NET_OFFLINE: 'true'") + 1
lines[env:env] = ["        TARN_APPS: next", "        CARGO_PROFILE_RELEASE_OPT_LEVEL: '0'", "        CARGO_PROFILE_RELEASE_LTO: 'off'", "        CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '16'"]
start = lines.index("      - type: git")
end = lines.index("      - cargo-sources.json", start)
local = [
    "      - type: dir",
    "        path: ../../..",
    "        skip: [.git, target, desktop/target, linux/target, linux/dist, mobile, linux/evidence, docs/media]",
]
open(sys.argv[2], "w").write("\n".join(lines[:start] + local + lines[end:]))
EOF
