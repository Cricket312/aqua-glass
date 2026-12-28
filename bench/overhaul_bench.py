#!/usr/bin/env python3
"""Before/after benchmark for the 0.14 performance overhaul.

Runs a release binary through everyday scenarios with a fresh data folder each,
and records for the whole process:
  private_mb  RssAnon  (anonymous resident memory; closest Linux equivalent of the
                        Windows *private working set*)
  uss_mb      Private_Clean + Private_Dirty from /proc/<pid>/smaps_rollup
              (all memory only this process uses, incl. private file pages)
  rss_mb      VmRSS    (working set incl. shared libraries and the Mesa driver)
  cpu_pct     CPU time used during the sample window / wall time (100 % = one core)
  threads     thread count

usage: bench/overhaul_bench.py <binary> <music-dir> <big-library-dir> <out.json>
env:   ARTLIB=<dir of tagged files with embedded covers> adds two artwork-heavy scenarios;
       ONLY=name,name runs a subset; SETTLE / SAMPLE seconds
needs: DISPLAY with a window manager (openbox, for minimize), an audio device,
       target/release/examples/make_config (same settings format for both builds).
"""
import glob, json, os, shutil, statistics, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MAKE = os.path.join(ROOT, "target/release/examples/make_config")
BIN, music, biglib, out_path = sys.argv[1:5]
files = sorted(glob.glob(os.path.join(music, "*.wav")))
big = sorted(glob.glob(os.path.join(biglib, "*.wav")))
SETTLE = float(os.environ.get("SETTLE", "12"))
SAMPLE = float(os.environ.get("SAMPLE", "8"))


def mem(pid):
    d = {}
    for line in open(f"/proc/{pid}/status"):
        k, *v = line.split()
        if k in ("RssAnon:", "VmRSS:", "Threads:"):
            d[k[:-1]] = int(v[0])
    uss = 0
    for line in open(f"/proc/{pid}/smaps_rollup"):
        k, *v = line.split()
        if k in ("Private_Clean:", "Private_Dirty:"):
            uss += int(v[0])
    d["USS"] = uss
    return d


def ticks(pid):
    s = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
    return int(s[11]) + int(s[12])


def window(pid, timeout=10):
    t = time.time() + timeout
    while time.time() < t:
        r = subprocess.run(["xdotool", "search", "--pid", str(pid)], capture_output=True, text=True).stdout.split()
        if r:
            return r[-1]
        time.sleep(0.3)
    return None


def run(name, *a, **k):
    if ONLY and name not in ONLY.split(","):
        return None
    return run_(name, *a, **k)


def run_(name, page="home", args=None, toggles=(), extra=(), action=None, preset="Balanced"):
    home = f"/tmp/claude-0/bench-home/{name}"
    shutil.rmtree(home, ignore_errors=True)
    os.makedirs(home)
    cfg = subprocess.check_output([MAKE, preset, *toggles, "window=1240x780", *extra]).decode()
    open(os.path.join(home, "settings.toml"), "w").write(cfg)
    env = dict(os.environ, AQUA_GLASS_HOME=home)
    p = subprocess.Popen([BIN, "--page", page] + (files if args is None else args), env=env,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(SETTLE)
    if action:
        action(p.pid)
    samples = []
    t0, c0 = time.time(), ticks(p.pid)
    while time.time() - t0 < SAMPLE:
        samples.append(mem(p.pid))
        time.sleep(0.25)
    cpu = (ticks(p.pid) - c0) / 100.0 / (time.time() - t0) * 100
    p.terminate()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
    m = lambda k: round(statistics.mean(s[k] for s in samples) / 1024, 1)
    r = {"name": name, "page": page, "private_mb": m("RssAnon"), "uss_mb": m("USS"), "rss_mb": m("VmRSS"),
         "private_mb_max": round(max(s["RssAnon"] for s in samples) / 1024, 1),
         "cpu_pct": round(cpu, 2), "threads": max(s["Threads"] for s in samples)}
    print(json.dumps(r), flush=True)
    return r


def minimize(pid):
    w = window(pid)
    if w:
        subprocess.run(["xdotool", "windowminimize", w])
    time.sleep(10)  # let background mode kick in


def scroll_library(pid):
    w = window(pid)
    if not w:
        return
    subprocess.run(["xdotool", "windowactivate", "--sync", w], capture_output=True)
    subprocess.run(["xdotool", "mousemove", "--window", w, "700", "450"])
    for _ in range(60):  # ~ scroll through a few hundred rows
        subprocess.run(["xdotool", "click", "5"])
        time.sleep(0.03)
    time.sleep(2)


def scroll_then_minimize(pid):
    scroll_library(pid)
    minimize(pid)
    time.sleep(35)  # past the background-release delay


artlib = os.environ.get("ARTLIB", "")
ONLY = os.environ.get("ONLY")
results = [
    run("idle-home", args=[]),
    run("playing-home"),
    run("playing-nowplaying", page="now-playing"),
    run("playing-queue-2000", page="queue", args=big[:2000]),
    run("playing-library-2000-scrolled", page="library", extra=[f"folder={biglib}"], action=scroll_library),
    run("playing-settings", page="settings"),
    run("playing-eq-on", page="home", toggles=["+eq", "+bass_boost"], extra=["eq=3,2,1,0,-1,0,1,2,3,4"]),
    run("playing-minimized", action=minimize),
    run("idle-minimized", args=[], action=minimize),
]
if artlib:  # library with embedded cover art (artwork-heavy browsing)
    results += [
        run("art-home-scrolled", page="home", args=[], extra=[f"folder={artlib}"], action=scroll_library),
        run("art-home-then-minimized", page="home", args=[], extra=[f"folder={artlib}"], action=scroll_then_minimize),
    ]
json.dump({"binary": BIN, "generated": time.strftime("%Y-%m-%d %H:%M"), "settle_s": SETTLE, "sample_s": SAMPLE,
           "results": [r for r in results if r]}, open(out_path, "w"), indent=1)
