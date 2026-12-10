#!/usr/bin/env python3
"""Memory / CPU cost of Discovery Radio, against the live ListenBrainz and
MusicBrainz services.

Each run: fresh data folder (empty caches, nothing learned), identical settings
(Balanced preset), the same local library (LIB_DIR: FLACs tagged as real songs)
and the same first song (LIB_DIR/00.flac) playing on the Queue page.

Modes, interleaved so drift affects all equally:
  off          Discovery Radio feature switched off.
  enabled_idle feature on, radio not started (must cost ~nothing: no worker
               thread, no requests).
  active       feature on, radio started from the first song (`--radio`). The
               first fill is timed from the app's log line
               "discovery radio: added N recommendations"; after the fill the
               process is left alone for SETTLE s and then sampled, so CPU is
               the idle cost of a radio that has filled its queue.

Sampled every 0.5 s for SAMPLE s: private working set ~ RssAnon, total ~ VmRSS,
private bytes ~ VmData (Linux equivalents of the Windows counters), CPU =
utime+stime over the window (% of one core, whole process — dominated by the
software-rendered UI here), radio_worker_cpu_pct = the same for the radio's own
threads only, threads.

usage: bench/discovery_bench.py <out.json> [runs]
env:   LIB_DIR (required), SETTLE (15), SAMPLE (15), FILL_TIMEOUT (60), BENCH_DIR
needs: DISPLAY, PulseAudio, network access to listenbrainz.org / musicbrainz.org,
       target/release/aqua-glass, target/release/examples/make_config
"""
import json, os, re, shutil, statistics, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target/release/aqua-glass")
MAKE = os.path.join(ROOT, "target/release/examples/make_config")
OUT = sys.argv[1]
RUNS = int(sys.argv[2]) if len(sys.argv) > 2 else 3
SETTLE = float(os.environ.get("SETTLE", "15"))
SAMPLE = float(os.environ.get("SAMPLE", "15"))
FILL_TIMEOUT = float(os.environ.get("FILL_TIMEOUT", "60"))
WORK = os.environ.get("BENCH_DIR", "/tmp/aqua-discovery-bench")
LIB = os.environ["LIB_DIR"]
FIRST = os.path.join(LIB, "00.flac")
TICK = os.sysconf("SC_CLK_TCK")
MODES = {"off": ["-similarity_radio"], "enabled_idle": ["+similarity_radio"], "active": ["+similarity_radio"]}


def status(pid):
    d = {}
    for line in open(f"/proc/{pid}/status"):
        k, *v = line.split()
        if k in ("RssAnon:", "VmRSS:", "VmData:"):
            d[k[:-1]] = int(v[0]) / 1024
        if k == "Threads:":
            d["Threads"] = int(v[0])
    return d


def cpu_s(pid):
    v = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
    return (int(v[11]) + int(v[12])) / TICK


def threads(pid):
    names = []
    for t in os.listdir(f"/proc/{pid}/task"):
        try:
            names.append(open(f"/proc/{pid}/task/{t}/comm").read().strip())
        except OSError:
            pass
    return names


def radio_cpu_s(pid):
    """utime+stime of the radio's own threads (the worker; fetch threads have exited)."""
    total = 0.0
    for t in os.listdir(f"/proc/{pid}/task"):
        try:
            if "discovery" in open(f"/proc/{pid}/task/{t}/comm").read():
                v = open(f"/proc/{pid}/task/{t}/stat").read().rsplit(")", 1)[1].split()
                total += (int(v[11]) + int(v[12])) / TICK
        except OSError:
            pass
    return total


def measure(pid):
    samples = []
    c0, r0, t0 = cpu_s(pid), radio_cpu_s(pid), time.time()
    while time.time() - t0 < SAMPLE:
        samples.append(status(pid))
        time.sleep(0.5)
    dt = time.time() - t0
    cpu = (cpu_s(pid) - c0) / dt * 100
    radio_cpu = (radio_cpu_s(pid) - r0) / dt * 100
    m = lambda k: round(statistics.mean(s[k] for s in samples), 2)
    return {"private_ws_mb": m("RssAnon"), "total_ws_mb": m("VmRSS"), "private_bytes_mb": m("VmData"), "threads": round(statistics.mean(s["Threads"] for s in samples)), "cpu_pct_one_core": round(cpu, 3), "radio_worker_cpu_pct": round(radio_cpu, 3)}


def run(mode, idx):
    home = os.path.join(WORK, f"home-{mode}-{idx}")
    shutil.rmtree(home, ignore_errors=True)
    os.makedirs(home)
    cfg = subprocess.check_output([MAKE, "Balanced", "window=1240x780", f"folder={LIB}", *MODES[mode]]).decode()
    open(os.path.join(home, "settings.toml"), "w").write(cfg)
    env = dict(os.environ, AQUA_GLASS_HOME=home)
    args = [BIN, "--debug-log", "--page", "queue"] + (["--radio"] if mode == "active" else []) + [FIRST]
    t0 = time.time()
    p = subprocess.Popen(args, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    log = os.path.join(home, "aqua-glass.log")
    fill_s, added, source = None, 0, ""
    if mode == "active":
        while time.time() - t0 < FILL_TIMEOUT and fill_s is None:
            time.sleep(0.25)
            text = open(log, errors="replace").read() if os.path.exists(log) else ""
            m = re.search(r"discovery radio: added (\d+) recommendations?(.*)", text)
            if m:
                fill_s, added, source = round(time.time() - t0, 2), int(m.group(1)), m.group(2).strip()
    else:
        time.sleep(8)
    time.sleep(SETTLE)
    r = {"mode": mode, "run": idx, **measure(p.pid), "radio_threads": [t for t in threads(p.pid) if "discovery" in t]}
    if mode == "active":
        r.update({"first_fill_s": fill_s, "recommendations_added": added, "fill_log": source})
    p.terminate()
    p.wait(timeout=10)
    print(json.dumps(r), flush=True)
    return r


results = []
for i in range(RUNS):
    for mode in MODES:
        results.append(run(mode, i))
summary = {}
for mode in MODES:
    rs = [r for r in results if r["mode"] == mode]
    summary[mode] = {k: {"mean": round(statistics.mean(r[k] for r in rs), 3), "min": min(r[k] for r in rs), "max": max(r[k] for r in rs)} for k in ["private_ws_mb", "total_ws_mb", "private_bytes_mb", "cpu_pct_one_core", "radio_worker_cpu_pct", "threads"]}
act = [r for r in results if r["mode"] == "active"]
summary["active"]["first_fill_s"] = [r["first_fill_s"] for r in act]
summary["active"]["all_filled"] = all(r["recommendations_added"] > 0 for r in act)
summary["delta_active_vs_off_private_ws_mb"] = round(summary["active"]["private_ws_mb"]["mean"] - summary["off"]["private_ws_mb"]["mean"], 2)
summary["delta_enabled_idle_vs_off_private_ws_mb"] = round(summary["enabled_idle"]["private_ws_mb"]["mean"] - summary["off"]["private_ws_mb"]["mean"], 2)
out = {"library": f"{len([f for f in os.listdir(LIB) if f.endswith('.flac')])} local FLACs", "first_song": "00.flac", "settle_s": SETTLE, "sample_s": SAMPLE, "runs": RUNS, "results": results, "summary": summary}
json.dump(out, open(OUT, "w"), indent=1)
print(json.dumps(summary, indent=1))
