#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs the display tests (WebKitGTK under Xvfb) with HOME and the XDG directories in a fresh
# temporary directory, so the ephemeral-store test can scan everything the engine wrote.
# TARN_TEST_PACKAGE limits them to one package; TARN_TEST_JOBS of them run at a time (default 1).
set -e
if [ "${1:-}" = --one ]; then
  t=$2 && shift 2
  bin=${t#*@} t=${t%%@*}
  h=$(mktemp -d) s=$(mktemp -d)
  Xvfb -displayfd 3 -screen 0 1024x768x24 3>"$s/display" >/dev/null 2>&1 &
  servers=$!
  XDG_RUNTIME_DIR=$s dbus-daemon --session --nofork --address="unix:path=$s/bus" >/dev/null 2>&1 &
  servers="$servers $!"
  trap 'kill $servers 2>/dev/null || true' EXIT
  timeout 30 sh -c 'until [ -s "$0/display" ] && [ -S "$0/bus" ]; do sleep 0.05; done' "$s" || { echo "$t: no display or bus" >&2; exit 1; }
  timeout -k 10 180 env -i PATH=/usr/bin:/bin DISPLAY=:$(cat "$s/display") HOME=$h XDG_DATA_HOME=$h/data XDG_CACHE_HOME=$h/cache XDG_CONFIG_HOME=$h/config \
    XDG_RUNTIME_DIR=$h/run DBUS_SESSION_BUS_ADDRESS=unix:path=$s/bus GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 \
    WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 "$bin" --ignored --exact "$t" --test-threads=1 --nocapture "$@" >"$h/log" 2>&1 && status=0 || status=$?
  cat "$h/log"
  # libtest runs the tests off the main thread; WebKitGTK disposes its default context in an exit
  # handler on the main thread and crashes there (SIGTRAP or SIGABRT) once the tests have finished.
  # GTK runs on one thread per process, so each display test gets its own process.
  case $status in
    0) ;;
    124|137) echo "$t timed out or was killed" >&2; exit "$status" ;;
    133|134) grep -Eq '^test result: ok\. 1 passed; 0 failed' "$h/log" || { echo "$t failed (status $status)" >&2; exit "$status"; }
      echo "$t passed; WebKitGTK crashed at process exit (status $status)" >&2 ;;
    *) echo "$t failed (status $status)" >&2; exit "$status" ;;
  esac
  exit 0
fi
self=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
cd "$(dirname "$0")/.."
bins=$(cargo test ${TARN_TEST_PACKAGE:+-p "$TARN_TEST_PACKAGE"} --locked --no-run --message-format=json | python3 -c "import json,sys
for l in sys.stdin:
    m = json.loads(l)
    if m.get(\"executable\") and m.get(\"profile\", {}).get(\"test\"): print(m[\"executable\"])")
[ -n "$bins" ] || { echo "no test binary was built" >&2; exit 1; }
tests=$(for bin in $bins; do "$bin" --ignored --list --format=terse 2>/dev/null | sed -n "s#: test\$#@$bin#p"; done)
[ -n "$tests" ] || { echo "no display tests" >&2; exit 1; }
echo "$tests" | xargs -P "${TARN_TEST_JOBS:-1}" -I {} "$self" --one {} "$@"
