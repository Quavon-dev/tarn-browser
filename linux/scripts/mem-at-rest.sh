#!/bin/sh
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# usage: mem-at-rest.sh [runs] [binary in the container]
# Starts Tarn under Xvfb on an empty data directory, once for a blank window and once with ten local
# tabs, and prints the median over the runs of: the PSS sum of Tarn and its descendants 30 s after the
# last page was opened, their number, and their CPU seconds over the next 60 s of rest.
# Needs the image and the tarn-linux-p2-target volume that cargo.sh fills; build with `cargo.sh build`.
set -e
root=$(cd "$(dirname "$0")/../.." && pwd)
image=${TARN_LINUX_IMAGE:-tarn-linux-fedora}
exec docker run --rm -i -v tarn-linux-p2-target:/target:ro -v "$root":/work -w /work/linux \
  -e RUNS="${1:-3}" -e BIN="${2:-/target/debug/tarn}" "$image" python3 - <<'PY'
import os, shutil, signal, statistics, subprocess, tempfile, time

RUNS, BIN = int(os.environ["RUNS"]), os.environ["BIN"]
DISPLAY, BUS = ":97", "unix:path=/tmp/bus-mem"
PAGES = ["article.html", "find.html", "nav.html", "filters.html", "cookie.html", "pn.html", "find.html", "nav.html", "article.html", "filters.html"]
base = {"PATH": os.environ["PATH"], "DISPLAY": DISPLAY, "DBUS_SESSION_BUS_ADDRESS": BUS}


def quiet(*cmd, **kw):
    return subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env={**os.environ, **base}, **kw)


def key(*args):
    subprocess.run(["xdotool", *args], env={**os.environ, **base}, check=True)


def descendants(root_pid):
    parents = {}
    for name in os.listdir("/proc"):
        if name.isdigit():
            try:
                parents[int(name)] = int(open(f"/proc/{name}/stat").read().rsplit(")", 1)[1].split()[1])
            except OSError:
                pass
    found, grew = {root_pid}, True
    while grew:
        grew = False
        for pid, parent in parents.items():
            if parent in found and pid not in found:
                found.add(pid)
                grew = True
    return found


def sample(root_pid):
    pss, own, cpu = 0, 0, {}
    for pid in descendants(root_pid):
        try:
            stat = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
            cpu[pid] = (int(stat[11]) + int(stat[12])) / os.sysconf("SC_CLK_TCK")
            rollup = open(f"/proc/{pid}/smaps_rollup").read()
            kb = int(next(l for l in rollup.splitlines() if l.startswith("Pss:")).split()[1])
            pss += kb
            own += kb if pid == root_pid else 0
        except (OSError, StopIteration):
            cpu.pop(pid, None)
    return pss / 1024, own / 1024, cpu


def served():
    return len({l.split()[0] for l in open("/tmp/http.log") if ".html" in l and " GET " in l})


def wait(done, seconds):
    end = time.time() + seconds
    while not done() and time.time() < end:
        time.sleep(0.5)
    return done()


def run(tabs):
    data = tempfile.mkdtemp()
    open("/tmp/http.log", "w").close()
    app = subprocess.Popen(
        [BIN],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        env={**os.environ, **base, "TARN_DATA_DIR": data, "HOME": data, "GDK_BACKEND": "x11", "LIBGL_ALWAYS_SOFTWARE": "1", "WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS": "1"},
    )
    try:
        time.sleep(8)
        key("mousemove", "700", "500")
        for n in range(tabs):
            for attempt in range(3):
                key("key", "ctrl+l" if n == 0 or attempt else "ctrl+t")
                time.sleep(2)
                key("type", "--delay", "20", f"http://h{n}.test:8765/{PAGES[n]}")
                key("key", "Return")
                if wait(lambda: served() > n, 10):
                    break
            else:
                raise SystemExit(f"page {n} was never requested")
            time.sleep(3)
        time.sleep(30)
        pss, own, before = sample(app.pid)
        time.sleep(60)
        after = sample(app.pid)[2]
        cpu = sum(after[pid] - before[pid] for pid in before if pid in after)
        return pss, own, len(before), cpu
    finally:
        app.send_signal(signal.SIGTERM)
        try:
            app.wait(10)
        except subprocess.TimeoutExpired:
            app.kill()
        subprocess.run(["pkill", "-f", "WebKit"], check=False)
        shutil.rmtree(data, ignore_errors=True)


with open("/etc/hosts", "a") as hosts:
    hosts.writelines(f"127.0.0.1 h{n}.test\n" for n in range(len(PAGES)))
xvfb = quiet("Xvfb", DISPLAY, "-screen", "0", "1440x900x24")
quiet("dbus-daemon", "--session", f"--address={BUS}", "--nofork")
quiet("openbox")
server = subprocess.Popen(["python3", "/work/linux/scripts/server.py", "8765"], cwd="/work/linux/tests/pages", stdout=subprocess.DEVNULL, stderr=open("/tmp/http.log", "a"))
time.sleep(3)
print(f"{'scenario':<12}{'PSS MB':>9}{'Tarn MB':>9}{'processes':>11}{'CPU s / 60 s':>14}")
for label, tabs in [("blank", 0), ("ten tabs", 10)]:
    results = [run(tabs) for _ in range(RUNS)]
    pss, own, procs, cpu = (statistics.median(r[i] for r in results) for i in range(4))
    print(f"{label:<12}{pss:>9.0f}{own:>9.0f}{procs:>11.0f}{cpu:>14.2f}", flush=True)
xvfb.kill()
server.kill()
PY
