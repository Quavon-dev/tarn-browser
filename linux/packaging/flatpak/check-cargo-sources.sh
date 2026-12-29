#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Fails when cargo-sources.json no longer matches the lockfiles of both Linux apps and of Rune's shader tool;
# regenerate it with update-cargo-sources.sh.
set -e
cd "$(dirname "$0")/../../.."
python3 -I - linux/packaging/flatpak/cargo-sources.json linux/Cargo.lock desktop/Cargo.lock vendor/rune/tools/shader-precompile/Cargo.lock <<'EOF'
import json, sys, tomllib
locks = [tomllib.load(open(path, "rb")) for path in sys.argv[2:]]
wanted = {(p["name"], p["version"], p["checksum"]) for lock in locks for p in lock["package"] if p.get("source", "").startswith("registry+")}
vendored = set()
for source in json.load(open(sys.argv[1])):
    if isinstance(source, dict) and source.get("type") == "archive":
        name, file = source["url"].split("/crates/", 1)[1].split("/", 1)
        vendored.add((name, file.removeprefix(name + "-").removesuffix(".crate"), source["sha256"]))
missing = sorted(wanted - vendored)
extra = sorted(vendored - wanted)
for name, version, _ in missing:
    print(f"missing from cargo-sources.json: {name} {version}", file=sys.stderr)
for name, version, _ in extra:
    print(f"in no lockfile: {name} {version}", file=sys.stderr)
if missing or extra:
    sys.exit("cargo-sources.json is out of date: run linux/packaging/flatpak/update-cargo-sources.sh")
print(f"cargo-sources.json matches the lockfiles ({len(wanted)} crates)")
EOF
