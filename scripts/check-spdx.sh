#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Every first-party source file names its copyright holder and licence (CONTRIBUTING.md, "Licence headers").
set -euo pipefail
cd "$(dirname "$0")/.."
missing="$(git ls-files -z -- ':!:vendor/' | grep -zE '\.(rs|java|kt|swift|js|mjs|ts|css|sh|py|ps1|iss)$' |
  xargs -0 grep -L -e 'SPDX-License-Identifier: GPL-3.0-or-later' || true)"
[[ -z "$missing" ]] || { while read -r file; do echo "::error file=$file::missing the SPDX licence header"; done <<<"$missing"; exit 1; }
