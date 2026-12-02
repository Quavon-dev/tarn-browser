#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Measures what Tarn costs at rest on this Mac: builds the release binary (or uses TARN_BIN), then
# per scenario launches it RUNS times against a throwaway data folder, waits SETTLE seconds and
# prints the median of the memory footprint of Tarn plus every web process it started (WebKit
# helpers, or the Chromium helpers that are its children), and of the CPU seconds they use in the
# next 60 s of idling. The scenarios are a blank tab and TABS local pages on distinct hosts.
# Helpers are told from other apps' by being new since the launch, so quit other browsers first.
# It opens windows, so it runs on a desktop session, not in CI.
# Usage: scripts/mem-at-rest.sh [runs] [tabs]     env: SETTLE=30 TARN_BIN=<binary> FEATURES=chromium
set -euo pipefail
runs="${1:-3}"
tabs="${2:-8}"
settle="${SETTLE:-30}"
[[ "$runs" =~ ^[1-9][0-9]*$ && "$tabs" =~ ^[1-9][0-9]*$ && "$settle" =~ ^[0-9]+$ ]] || { echo "runs, tabs and SETTLE must be numbers" >&2; exit 2; }
root="$(cd "$(dirname "$0")/.." && pwd)"
if [[ -z "${TARN_BIN:-}" ]]; then
  cargo build --manifest-path "$root/Cargo.toml" --release --locked -p app --bin tarn ${FEATURES:+--features "$FEATURES"}
  TARN_BIN="${CARGO_TARGET_DIR:-$root/target}/release/tarn"
fi
site="$(mktemp -d)"
server=""
trap 'kill $server 2>/dev/null; wait $server 2>/dev/null; rm -rf "$site"' EXIT
port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
for n in $(seq "$tabs"); do
  printf '<!doctype html><title>page %s</title><h1>Page %s</h1>%s' "$n" "$n" "$(head -c 20000 /dev/zero | tr '\0' 'x')" >"$site/p$n.html"
done
(cd "$site" && exec python3 -m http.server "$port" --bind 127.0.0.1 >/dev/null 2>&1) &
server=$!
sleep 1

mb() { awk '{ for (i = 1; i < NF; i++) if ($i == "Footprint:") { v = $(i + 1); u = $(i + 2); if (u ~ /^K/) v /= 1024; else if (u ~ /^G/) v *= 1024; print v; exit } }'; }
cpu_seconds() {
  ps -o time= -p "$1" 2>/dev/null | awk '{ n = split($1, p, ":"); if (n == 3) print p[1] * 3600 + p[2] * 60 + p[3]; else print p[1] * 60 + p[2] }'
}
cpu_of_group() {
  local p c
  for p in $group; do
    c="$(cpu_seconds "$p")"
    [[ -n "$c" ]] && echo "$p $c"
  done
}
median() { sort -n | awk '{ v[NR] = $1 } END { print NR % 2 ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2 }'; }

measure() {
  local name="$1"
  shift
  local data before pid group total=0 count=0 first second p m
  data="$(mktemp -d)"
  before="$(pgrep -f 'com.apple.WebKit' | sort || true)"
  TARN_DATA_DIR="$data" "$TARN_BIN" "$@" >/dev/null 2>&1 &
  pid=$!
  sleep "$settle"
  kill -0 "$pid" 2>/dev/null || { echo "tarn exited during the settle time" >&2; exit 1; }
  group="$pid $(pgrep -P "$pid" || true) $(comm -13 <(printf '%s\n' "$before") <(pgrep -f 'com.apple.WebKit' | sort || true))"
  for p in $group; do
    m="$(footprint "$p" 2>/dev/null | mb || true)"
    [[ -n "$m" ]] && total="$(awk -v a="$total" -v b="$m" 'BEGIN { print a + b }')"
    [[ "$p" != "$pid" ]] && count=$((count + 1))
  done
  first="$(cpu_of_group)"
  sleep 60
  second="$(cpu_of_group)"
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  rm -rf "$data"
  printf '%s %s %s %s\n' "$name" "$total" "$count" "$(awk 'NR == FNR { a[$1] = $2; next } $1 in a { sum += $2 - a[$1] } END { print sum + 0 }' <(echo "$first") <(echo "$second"))"
}

urls=()
for n in $(seq "$tabs"); do urls+=("http://t$n.localhost:$port/p$n.html"); done
out="$(mktemp)"
for run in $(seq "$runs"); do
  measure "blank tab" >>"$out"
  measure "$tabs local tabs" "${urls[@]}" >>"$out"
done
printf '%-16s %12s %9s %12s\n' scenario "MB (total)" helpers "idle CPU s/60s"
for scenario in "blank tab" "$tabs local tabs"; do
  rows="$(grep -F "$scenario " "$out" | sed "s/^$scenario //")"
  printf '%-16s %12.0f %9.0f %12.2f\n' "$scenario" \
    "$(awk '{ print $1 }' <<<"$rows" | median)" "$(awk '{ print $2 }' <<<"$rows" | median)" "$(awk '{ print $3 }' <<<"$rows" | median)"
done
rm -f "$out"
