"""Observe 20 disposable repositories in a native GitRill window on macOS.

Run from the workspace root with other GitRill instances closed. Leave this
window alone until the probe exits. Only aggregate counters go to stdout.
"""
import argparse
import ctypes
import json
import os
import signal
import subprocess as sp
import tempfile
import time
from bisect import bisect_right
from pathlib import Path


REPOS = 20
ROUNDS = 10
COUNTERS = ("cpu_ms", "child_ms", "interrupt", "idle_wakes",
            "disk_read", "disk_write", "logical", "energy_raw")


def resource_stats(rows):
    first, last = rows[0], rows[-1]
    elapsed = last["t"] - first["t"]
    if elapsed <= 0:
        raise ValueError("Phase has no elapsed time")
    stats = {k: round(last[k] - first[k], 3) for k in COUNTERS}
    stats.update(seconds=round(elapsed, 3), samples=len(rows),
                 max_interval=round(max(b["t"] - a["t"] for a, b in zip(rows, rows[1:])), 3),
                 cpu_percent_one_core=round(stats["cpu_ms"] / (elapsed * 10), 4),
                 lifetime_peak_bytes=last["peak"])
    for key in ("threads", "rss", "footprint", "fd_count"):
        values = [row[key] for row in rows]
        stats[key] = dict(first=values[0], last=values[-1], min=min(values), max=max(values))
    # Older recordings did not enumerate children. Never fill a gap with zero
    # or add independent process maxima taken at different times.
    if any("child_count" in row for row in rows):
        for key in ("child_count", "child_sampled", "child_footprint", "combined_footprint"):
            values = [row[key] for row in rows if row.get(key) is not None]
            stats[key] = dict(first=first.get(key), last=last.get(key),
                              min=min(values, default=None), max=max(values, default=None),
                              missing=len(rows) - len(values))
    return stats


def git_stats(trace, boundaries, waves):
    """Use byte offsets so a wall-clock adjustment cannot reclassify a call."""
    phases = ("startup", "idle", "burst", "recovery")
    counted = ("log", "status", "version", "rev-parse", "symbolic-ref")
    stats = {p: dict(top=0, top_ms=0, status_errors=0, peak_top=0, peak_with_nested=0,
                     **dict.fromkeys(counted, 0)) for p in phases}
    active = {}
    coverage = {phase: set() for phase in phases}
    rounds = [set() for _ in waves]
    top = offset = 0
    for line in trace:
        event = json.loads(line)
        sid = event["sid"]
        kind = event["event"]
        if kind == "start":
            phase = phases[bisect_right(boundaries, offset)]
            row = stats[phase]
            active[sid] = dict(phase=phase, wave=bisect_right(waves, offset) - 1)
            if "/" not in sid:
                row["top"] += 1
                top += 1
            row["peak_top"] = max(row["peak_top"], top)
            row["peak_with_nested"] = max(row["peak_with_nested"], len(active))
        elif sid in active:
            call = active[sid]
            if kind == "cmd_name":
                call["name"] = event["name"]
            elif kind == "def_repo":
                call["repo"] = event.get("worktree")
            elif kind in ("exit", "atexit"):
                del active[sid]
                if "/" not in sid:
                    top -= 1
                    phase = call["phase"]
                    # Git's own elapsed time, cumulative across parallel calls.
                    stats[phase]["top_ms"] += event.get("t_abs", 0) * 1000
                    if call.get("name") in counted:
                        stats[phase][call["name"]] += 1
                    if call.get("name") == "status" and event.get("code", 0):
                        stats[phase]["status_errors"] += 1
                    elif call.get("name") == "status" and call.get("repo"):
                        coverage[phase].add(call["repo"])
                        if phase == "burst":
                            rounds[call["wave"]].add(call["repo"])
        offset += len(line)
    if offset < boundaries[-1]:
        raise ValueError("Incomplete Trace2 stream")
    for phase in phases:
        stats[phase]["top_ms"] = round(stats[phase]["top_ms"], 3)
        stats[phase]["status_repos"] = len(coverage[phase])
    stats["burst"]["status_repos_per_round"] = list(map(len, rounds))
    stats["unclosed"] = len(active)
    return stats


def summarize(rows, trace):
    phases = [r["phase"] for r in rows]
    burst = phases.index("burst")
    recovery = phases.index("recovery")
    boundaries = [rows[i]["trace"] for i in (0, burst, recovery)]
    waves = [r["trace"] for r in rows if r["phase"] == "burst"]
    git = git_stats(trace, boundaries, waves)
    covered = (git["burst"]["status_repos_per_round"] == [REPOS] * ROUNDS and
               git["burst"]["status_errors"] == 0 and git["unclosed"] == 0)
    return dict(all_rounds_observed=covered, startup={key: rows[0][key] for key in COUNTERS},
                idle=resource_stats(rows[:burst + 1]),
                burst=resource_stats(rows[burst:recovery + 1]),
                recovery=resource_stats(rows[recovery:]),
                git=git)


def check_instances(expected):
    result = sp.run(["pgrep", "-xi", "gitrill"], stdout=sp.PIPE, text=True, timeout=10)
    if result.returncode not in (0, 1) or set(map(int, result.stdout.split())) != expected:
        raise RuntimeError("Unexpected GitRill instance. Stopping the probe.")


def include_children(row):
    if row["child_count"] < 0:
        row["child_count"] = None  # enumeration failed or the PID list was full
    if row["child_count"] != row["child_sampled"]:
        row["child_footprint"] = row["combined_footprint"] = None
    else:
        row["combined_footprint"] = row["footprint"] + row["child_footprint"]
    return row


def build_sampler(root):
    library = root / "sample.dylib"
    sp.run(["clang", "-Wall", "-Wextra", "-Werror", "-dynamiclib",
            Path(__file__).with_suffix(".c"), "-o", library], check=True)
    read = ctypes.CDLL(str(library)).sample_process
    read.argtypes = (ctypes.c_int, ctypes.c_char_p, ctypes.c_size_t)
    read.restype = ctypes.c_int
    buf = ctypes.create_string_buffer(1024)

    def sample(pid):
        if read(pid, buf, len(buf)):
            raise RuntimeError("Cannot read GitRill resource counters")
        return include_children(json.loads(buf.value))

    return sample


def observe(app, repos, trace, sampler, idle, burst_ms=1000):
    rows = []
    start = time.monotonic()

    def sample(phase):
        if app.poll() is not None:
            raise RuntimeError("GitRill exited during sampling")
        row = sampler(app.pid)
        row.update(t=time.monotonic() - start, phase=phase, trace=trace.stat().st_size)
        rows.append(row)

    def measure(phase, duration, interval_ms):
        begin = time.monotonic()
        for offset in range(0, duration * 1000, interval_ms):
            time.sleep(max(0, begin + offset / 1000 - time.monotonic()))
            sample(phase)
        time.sleep(max(0, begin + duration - time.monotonic()))

    measure("idle", idle, 15000)
    for i in range(ROUNDS):
        sample("burst")
        for j in range(2000):
            (repos[j % REPOS] / "note.txt").write_text(f"{i} {j}")
        measure("load", 4, burst_ms)
    measure("recovery", 60, 5000)
    sample("recovery")
    return rows


def run(root, idle, burst_ms=1000):
    check_instances(set())
    sampler = build_sampler(root)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "GITRILL_"))}
    env.setdefault("RUSTUP_HOME", str(Path.home() / ".rustup"))
    env.setdefault("CARGO_HOME", str(Path.home() / ".cargo"))
    env.update(HOME=str(root), XDG_CONFIG_HOME=str(root), GITRILL_CONFIG_DIR=str(root / "prefs"),
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=str(root / "gitconfig"),
               GIT_TERMINAL_PROMPT="0")
    repos = [root / f"repo-{i:02d}" for i in range(REPOS)]
    for repo in repos:
        repo.mkdir()
        (repo / "note.txt").write_text("seed")
        for args in (["init", "-q"], ["add", "note.txt"],
                     ["-c", "user.name=Sample", "-c", "user.email=sample@example.org",
                      "commit", "-qm", "seed"]):
            sp.run(["git", "-C", repo, *args], env=env, check=True, timeout=15)

    check_instances(set())
    trace = root / "events.jsonl"
    env["GIT_TRACE2_EVENT"] = str(trace)
    prefs = root / "prefs" / "preferences.json"
    binary = Path(env.get("CARGO_TARGET_DIR", "target")) / "debug" / "gitrill"
    with (root / "app.log").open("wb") as log:
        app = sp.Popen(["cargo", "run", "--locked", "-p", "gitrill-app", "--", repos[0]],
                       env=env, stdout=log, stderr=log, start_new_session=True)
        try:
            for i, repo in enumerate(repos):
                if i:
                    check_instances({app.pid})
                    sp.run([binary, repo], env=env, stdout=log, stderr=log, check=True, timeout=15)
                deadline = time.monotonic() + 120
                while True:
                    if prefs.exists() and str(repo) in json.loads(prefs.read_text()).get("recent_repos", []):
                        break
                    if app.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError(f"Could not open sample repository {i + 1}")
                    time.sleep(0.15)
            check_instances({app.pid})
            time.sleep(4)
            rows = observe(app, repos, trace, sampler, idle, burst_ms)
        finally:
            if app.poll() is None:
                os.killpg(app.pid, signal.SIGTERM)
                app.wait(timeout=15)
    with trace.open("rb") as stream:
        return summarize(rows, stream)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--idle-seconds", type=int, default=1800,
                        help="idle time before the ten write rounds (default: 1800)")
    parser.add_argument("--burst-sample-ms", type=int, default=1000,
                        help="sample interval after each write round (10 to 1000 ms)")
    parser.add_argument("--analyze", nargs=2, type=Path, metavar=("SAMPLES", "TRACE2"),
                        help="reanalyze externally recorded observe() rows and Git events "
                             "in JSON Lines format without launching a window")
    args = parser.parse_args()
    if args.analyze:
        samples, trace = args.analyze
        rows = [json.loads(line) for line in samples.read_text().splitlines() if line.startswith("{")]
        with trace.open("rb") as stream:
            report = summarize(rows, stream)
    else:
        if args.idle_seconds <= 0:
            parser.error("idle interval must be positive")
        if not 10 <= args.burst_sample_ms <= 1000:
            parser.error("burst sample interval must be 10 to 1000 ms")
        with tempfile.TemporaryDirectory() as tmp:
            report = run(Path(tmp).resolve(), args.idle_seconds, args.burst_sample_ms)
    print(json.dumps(report, indent=2))
    if not report["all_rounds_observed"]:
        raise SystemExit("Incomplete refresh coverage. Check the aggregate Git counters.")


if __name__ == "__main__":
    main()
