#!/usr/bin/env bash
# Benchmarks Tarn on this Mac and prints the median of RUNS runs of each measure: cold launch to
# window and to a committed page (a new one and a restored tab), new window, new tab and tab switch
# to the next frame drawn, idle CPU and idle wakeups of Tarn and its web processes with 1 and
# 20 tabs (just loaded, and settled a minute later), memory footprint with 1, 10 and 20 tabs and
# after closing back to one, and Energy Impact with 11 tabs hidden, in view, scrolling, playing a
# video and switching tabs. Each launch starts a new throwaway profile holding the filter lists a
# first one fetched, and loads pages served from 127.0.0.1 on distinct hosts. It drives the window
# with System Events, so the terminal needs Accessibility access, and it opens windows: run it on a
# desktop session with other browsers quit, not in CI. WebKit keeps each profile's website data
# store under ~/Library/WebKit.
# Usage: scripts/bench.sh [runs]     env: TARN_BIN=<binary> FEATURES=chromium ONLY="launch ui idle power"
set -euo pipefail
runs="${1:-5}"
only="${ONLY:-launch ui idle power}"
[[ "$runs" =~ ^[1-9][0-9]*$ ]] || { echo "runs must be a positive number" >&2; exit 2; }
root="$(cd "$(dirname "$0")/.." && pwd)"
if [[ -z "${TARN_BIN:-}" ]]; then
  cargo build --manifest-path "$root/Cargo.toml" --release --locked -p app --bin tarn ${FEATURES:+--features "$FEATURES"}
  TARN_BIN="${CARGO_TARGET_DIR:-$root/target}/release/tarn"
fi
work="$(mktemp -d)"
server=""
pid=""
stop() {
  [[ -n "$pid" ]] || return 0
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  pid=""
}
trap 'set +e; stop; kill $server 2>/dev/null; wait $server 2>/dev/null; rm -rf "$work"' EXIT
mkdir "$work/site"
port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
filler="$(for i in $(seq 400); do printf '<p>Paragraph %s of a long page, with enough words to wrap across the window several times over.</p>' "$i"; done)"
for n in $(seq 20); do
  printf '<!doctype html><title>Page %s</title><style>body{font:16px system-ui;max-width:40em;margin:auto}</style><h1>Page %s</h1>%s' "$n" "$n" "$filler" >"$work/site/p$n.html"
done
video=""
if command -v ffmpeg >/dev/null; then
  video=1
  ffmpeg -loglevel error -f lavfi -i testsrc2=size=1280x720:rate=30 -t 120 -pix_fmt yuv420p -c:v libx264 "$work/site/v.mp4"
fi
printf '<!doctype html><title>Video</title><video src="v.mp4" autoplay muted loop playsinline style="width:100%%"></video>' >"$work/site/video.html"
(cd "$work/site" && exec python3 -m http.server "$port" --bind 127.0.0.1 >/dev/null 2>&1) &
server=$!
sleep 1
page() { echo "http://t$1.localhost:$port/p$1.html"; }
pages() { for n in $(seq "$1"); do page "$n"; done; }

now_ms() { perl -MTime::HiRes=time -e 'printf "%d\n", time * 1000'; }
median() { sort -n | awk '{ v[NR] = $1 } END { if (NR) print NR % 2 ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2 }'; }
results="$work/results"
: >"$results"
record() { echo "$1|$2" >>"$results"; }

# Starts Tarn on data folder $1 with the remaining arguments; sets pid, log and started.
start() {
  local data="$1"
  shift
  log="$work/log.$RANDOM"
  helpers_before="$(pgrep -f 'com.apple.WebKit' | sort || true)"
  started="$(now_ms)"
  TARN_DATA_DIR="$data" TARN_STARTUP_TRACE=1 TARN_FRAME_TRACE=1 "$TARN_BIN" "$@" 2>"$log" &
  pid=$!
}
wait_for() {
  for _ in $(seq 600); do
    grep -q "$1" "$log" && return 0
    sleep 0.05
  done
  echo "no '$1' within 30 s; see $log" >&2
  exit 1
}
step_ms() { awk -v step="$1" -v started="$started" '$1 == "tarn-startup" { s = $4; for (i = 5; i <= NF; i++) s = s " " $i; if (s == step) { print $2 - started; exit } }' "$log"; }
descendants() { local c; for c in $(pgrep -P "$1" || true); do echo "$c"; descendants "$c"; done; }
group() { echo "$pid"; descendants "$pid"; comm -13 <(printf '%s\n' "$helpers_before") <(pgrep -f 'com.apple.WebKit' | sort || true); }
pid_flags() { local p; for p in $(group); do printf -- '-pid %s ' "$p"; done; }

# "<pid> <CPU ns> <interrupt wakeups> <footprint bytes>" for each pid, from proc_pid_rusage.
cat >"$work/usage.py" <<'EOF'
import ctypes, sys
lib = ctypes.CDLL("/usr/lib/libSystem.dylib")
class Timebase(ctypes.Structure): _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]
class Usage(ctypes.Structure): _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(n, ctypes.c_uint64) for n in "user system idle_wakeups wakeups pageins wired resident footprint".split()] + [("rest", ctypes.c_uint64 * 40)]
tb = Timebase()
lib.mach_timebase_info(ctypes.byref(tb))
for pid in sys.argv[1:]:
    u = Usage()
    if lib.proc_pid_rusage(int(pid), 2, ctypes.byref(u)) == 0:
        print(pid, (u.user + u.system) * tb.numer // tb.denom, u.wakeups, u.footprint)
EOF
usage() { python3 -I "$work/usage.py" $(group); }
footprint_mb() { usage | awk '{ b += $4 } END { printf "%.0f", b / 1048576 }'; }
# Records CPU % and wakeups per second of the processes alive over the next $2 seconds as "$1".
idle() {
  local a b
  a="$(usage)"
  sleep "$2"
  b="$(usage)"
  awk -v s="$2" -v name="$1" 'NR == FNR { c[$1] = $2; w[$1] = $3; next } $1 in c { cpu += $2 - c[$1]; wake += $3 - w[$1] }
    END { printf "idle CPU %% (%s)|%.2f\nidle wakeups/s (%s)|%.1f\n", name, cpu / s / 1e7, name, wake / s }' <(echo "$a") <(echo "$b") >>"$results"
}
# Energy Impact of the group over $1 seconds, summed.
energy() {
  # shellcheck disable=SC2046
  top -l 2 -s "$1" -stats pid,power $(pid_flags) | awk '$1 == "PID" { blocks++; next } blocks == 2 && $1 ~ /^[0-9]+$/ { e += $2 } END { printf "%.1f", e }'
}

# A new profile, with its own website data, holding the filter lists the template profile fetched
# and compiled, as a user's profile has them.
profile() { local d; d="$(mktemp -d "$work/data.XXXX")"; cp -R "$work/template/filters" "$d/"; echo "$d"; }
warm_up() {
  mkdir "$work/template"
  start "$work/template"
  wait_for ' first window render$'
  for _ in $(seq 120); do
    [[ -d "$work/template/filters/bundle" ]] && break
    sleep 1
  done
  sleep 20
  stop
  start "$work/template"
  for _ in $(seq 60); do
    grep -q ' filter lists attached$' "$log" && break
    sleep 0.5
  done
  grep -q ' filter lists attached$' "$log" || echo "no filter lists were attached; measuring without them" >&2
  sleep 2
  stop
}

front() { osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $pid) to true" >/dev/null; sleep 0.5; }
cmd_key() { osascript -e "tell application \"System Events\" to keystroke \"$1\" using command down" >/dev/null; }
key_code() { osascript -e "tell application \"System Events\" to key code $1" >/dev/null; }
frames() { awk -v s="$1" '$1 == "tarn-frame" && $2 == s { print $3 / 1000 }' "$log"; }

launch_runs() {
  local data
  data="$(profile)"
  start "$data"
  wait_for ' first window render$'
  record "cold launch → window (ms)" "$(step_ms 'first window render')"
  stop
  data="$(profile)"
  start "$data" "$(page 1)"
  wait_for ' first page commit$'
  record "cold launch → page committed (ms)" "$(step_ms 'first page commit')"
  sleep 2
  stop
  start "$data"
  wait_for ' first page commit$'
  record "cold launch → restored tab committed (ms)" "$(step_ms 'first page commit')"
  sleep 1
  stop
}

ui_runs() {
  local n ms
  start "$(profile)" $(pages 8)
  wait_for ' first page commit$'
  sleep 8
  front
  for _ in 1 2 3 4 5; do
    cmd_key t
    sleep 0.6
    key_code 53
    sleep 0.6
  done
  for _ in 1 2 3; do
    cmd_key n
    sleep 1.5
    osascript -e 'tell application "System Events" to keystroke "w" using {command down, shift down}' >/dev/null
    sleep 1
    front
  done
  # The first round opens each tab's view; the next two switch between loaded tabs, as people do.
  for _ in 1 2 3; do
    for n in 1 2 3 4 5 6 7 8; do
      cmd_key "$n"
      sleep 1.5
    done
  done
  for pair in "new-window:new window → frame drawn (ms)" "new-tab:new tab → frame drawn (ms)"; do
    ms="$(frames "${pair%%:*}" | median)"
    record "${pair#*:}" "${ms:-none}"
  done
  local switches
  switches="$(frames tab-shown | wc -l)"
  ms="$( ((switches > 16)) && frames tab-shown | head -n "$((switches - 16))" | median || true)"
  record "tab switch, first visit → frame drawn (ms)" "${ms:-none}"
  ms="$(frames tab-shown | tail -n 16 | median)"
  record "tab switch → frame drawn (ms)" "${ms:-none}"
  stop
}

idle_runs() {
  start "$(profile)" "$(page 1)"
  wait_for ' first page commit$'
  sleep 3
  idle "1 tab" 10
  sleep 45
  idle "1 tab, settled" 30
  record "memory MB (1 tab)" "$(footprint_mb)"
  stop
  start "$(profile)" $(pages 10)
  wait_for ' first page commit$'
  sleep 30
  record "memory MB (10 tabs)" "$(footprint_mb)"
  stop
  start "$(profile)" $(pages 20)
  wait_for ' first page commit$'
  sleep 5
  idle "20 tabs" 10
  sleep 40
  idle "20 tabs, settled" 30
  record "memory MB (20 tabs)" "$(footprint_mb)"
  front
  for _ in $(seq 19); do
    cmd_key w
    sleep 0.3
  done
  sleep 30
  record "memory MB (back to 1 tab after 20)" "$(footprint_mb)"
  stop
}

power_runs() {
  start "$(profile)" $(pages 10) "http://video.localhost:$port/video.html"
  wait_for ' first page commit$'
  sleep 20
  front
  # The sidebar lists the newest tab first: ⌘1 is the video, ⌘2 the last page opened.
  cmd_key 2
  sleep 5
  record "energy impact, 11 tabs (idle, window in view)" "$(energy 20)"
  osascript -e "tell application \"System Events\" to set visible of (first process whose unix id is $pid) to false" >/dev/null
  sleep 5
  record "energy impact, 11 tabs (idle, window hidden)" "$(energy 20)"
  osascript -e "tell application \"System Events\" to set visible of (first process whose unix id is $pid) to true" >/dev/null
  front
  (for _ in $(seq 160); do key_code 125; sleep 0.12; done) &
  record "energy impact, 11 tabs (scrolling)" "$(energy 20)"
  wait $!
  if [[ -n "$video" ]]; then
    cmd_key 1
    sleep 3
    record "energy impact, 11 tabs (playing a video)" "$(energy 20)"
  else
    echo "ffmpeg is not installed, so the video measure is skipped" >&2
  fi
  (for _ in $(seq 10); do for n in 1 2 3 4 5 6 7 8; do cmd_key "$n"; sleep 0.25; done; done) &
  record "energy impact, 11 tabs (switching tabs)" "$(energy 20)"
  wait $!
  stop
}

warm_up
for run in $(seq "$runs"); do
  for part in $only; do
    echo "run $run: $part" >&2
    "${part}_runs"
  done
done
printf '%-48s %10s  %s\n' measure median runs
awk -F'|' '{ if (!($1 in v)) order[++n] = $1; v[$1] = v[$1] " " $2 } END { for (i = 1; i <= n; i++) print order[i] "|" substr(v[order[i]], 2) }' "$results" |
  while IFS='|' read -r name values; do
    printf '%-48s %10s  %s\n' "$name" "$(tr ' ' '\n' <<<"$values" | grep -v none | median)" "$values"
  done
