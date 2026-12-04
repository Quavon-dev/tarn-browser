#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Prints analyze=false, as a GitHub step output, when a pull request's merge commit (HEAD) changes
# no Rust code and nothing that builds it. main and the weekly run analyse all Rust code, so such a
# pull request has no new Rust for CodeQL. Prints nothing, so the analysis runs, on any error.
set -uo pipefail
files="$(git diff -z --no-renames --name-only HEAD^1 HEAD | tr '\0' '\n')" || exit 0
grep -qE '\.rs$|(^|/)Cargo\.(toml|lock)$|(^|/)rust-toolchain|(^|/)\.cargo/' <<<"$files"
[[ $? == 1 ]] && echo analyze=false
exit 0
