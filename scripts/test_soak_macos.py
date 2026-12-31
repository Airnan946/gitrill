"""Run with python3 -B scripts/test_soak_macos.py. No window is launched."""
import io
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time
import unittest
from unittest.mock import MagicMock, patch

if __package__:
    from . import profile_history_macos as history
    from . import soak_macos as soak
else:
    import profile_history_macos as history
    import soak_macos as soak


class ProbeTests(unittest.TestCase):
    def test_phase_boundaries_overlap_and_no_trace_data_in_report(self):
        events = bytearray()
        rows = []

        def emit(sid, event, **fields):
            row = dict(event=event, sid=sid, **fields)
            events.extend((json.dumps(row) + "\n").encode())

        def sample(phase, t):
            row = dict.fromkeys(soak.COUNTERS, 0)
            row.update(phase=phase, trace=len(events), t=t, cpu_ms=25 * t,
                       threads=8, fd_count=8, rss=50, footprint=30, peak=60)
            rows.append(row)

        emit("a", "start", argv=["private-arguments"])
        emit("a", "cmd_name", name="log")
        emit("a", "exit")
        sample("idle", 0)
        sample("burst", 30)
        for sid in ("a1", "a1/child", "a2"):
            emit(sid, "start")
            emit(sid, "def_repo", worktree="/private-repo")
            emit(sid, "cmd_name", name="status")
        for sid in ("a1/child", "a1", "a2"):
            emit(sid, "exit", t_abs=0.04)
            emit(sid, "atexit", t_abs=0.05)
        sample("burst", 34)
        emit("failed", "start")
        emit("failed", "def_repo", worktree="/private-repo")
        emit("failed", "cmd_name", name="status")
        emit("failed", "exit", code=1)
        sample("recovery", 38)
        emit("unclosed", "start")
        sample("recovery", 43)

        report = soak.summarize(rows, io.BytesIO(events))
        self.assertNotIn("private", json.dumps(report))
        self.assertEqual(report["idle"]["cpu_percent_one_core"], 2.5)
        self.assertEqual(report["idle"]["fd_count"]["last"], 8)
        self.assertNotIn("combined_footprint", report["idle"])
        self.assertEqual(report["idle"]["max_interval"], 30)
        self.assertFalse(report["all_rounds_observed"])
        git = report["git"]
        self.assertEqual(git["startup"]["log"], 1)
        self.assertEqual(git["idle"]["top"], 0)
        self.assertEqual(git["burst"]["status"], 3)
        self.assertEqual(git["burst"]["top_ms"], 80)
        self.assertEqual(git["burst"]["status_errors"], 1)
        self.assertEqual(git["burst"]["peak_top"], 2)
        self.assertEqual(git["burst"]["peak_with_nested"], 3)
        self.assertEqual(git["burst"]["status_repos_per_round"], [1, 0])
        self.assertEqual(git["recovery"]["top"], 1)
        self.assertEqual(git["unclosed"], 1)

    def test_truncated_log_rejected_and_repeated_boundaries_do_not_lose_calls(self):
        def event(kind, **extra):
            return json.dumps(dict(sid="sid", event=kind, **extra)).encode() + b"\n"

        stream = event("start") + event("cmd_name", name="version") + event("exit")
        stats = soak.git_stats(io.BytesIO(stream), [0, 0, len(stream)], [0])
        self.assertEqual(stats["burst"]["version"], 1)
        with self.assertRaises(ValueError):
            soak.git_stats(io.BytesIO(stream), [0, 0, len(stream) + 1], [0])

    def test_each_round_requires_successful_status_for_every_repository(self):
        rows = []
        events = io.BytesIO()

        def sample(phase):
            row = dict.fromkeys(soak.COUNTERS, 0)
            row.update(phase=phase, trace=events.tell(), t=len(rows),
                       threads=1, fd_count=1, rss=50, footprint=30, peak=60)
            rows.append(row)

        sample("idle")
        for wave in range(soak.ROUNDS):
            sample("burst")
            for repo in range(soak.REPOS):
                for kind, fields in (("start", {}), ("cmd_name", {"name": "status"}),
                                     ("def_repo", {"worktree": f"repo-{repo:02d}"}),
                                     ("exit", {"code": 0})):
                    event = dict(sid=f"{wave}-{repo}", event=kind, **fields)
                    events.write(json.dumps(event).encode() + b"\n")
        sample("recovery")
        sample("recovery")
        complete = events.getvalue()
        report = soak.summarize(rows, io.BytesIO(complete))
        self.assertTrue(report["all_rounds_observed"])
        self.assertEqual(report["git"]["burst"]["status"], soak.REPOS * soak.ROUNDS)
        duplicate = complete.replace(b"repo-01", b"repo-00", 1)
        report = soak.summarize(rows, io.BytesIO(duplicate))
        self.assertFalse(report["all_rounds_observed"])
        self.assertEqual(report["git"]["burst"]["status_repos_per_round"][0], soak.REPOS - 1)

    def test_faster_sampling_only_changes_load_intervals(self):
        app = MagicMock()
        app.poll.return_value = None
        with patch.object(soak, "ROUNDS", 1), patch.object(soak, "REPOS", 1), \
                patch.object(soak.time, "sleep"):
            def phases(interval):
                samples = soak.observe(app, [MagicMock()], MagicMock(), lambda _: {}, 16, interval)
                return [r["phase"] for r in samples]

            regular = phases(1000)
            dense = phases(20)
            self.assertEqual(regular.count("load"), 4)
            self.assertEqual(dense.count("load"), 200)
            self.assertEqual([s for s in regular if s != "load"],
                             [s for s in dense if s != "load"])

    def test_existing_instance_aborts_before_launch(self):
        with patch.object(soak.sp, "run", return_value=sp.CompletedProcess([], 0, "123\n")) as run:
            with self.assertRaises(RuntimeError):
                soak.run(None, 1)
            self.assertEqual(run.call_count, 1)

    def test_history_requires_both_markers_and_successful_reference_checks(self):
        def measure(lines, code=0, pages=None):
            def sampler(_pid):
                return dict.fromkeys((*soak.COUNTERS, "threads", "fd_count", "rss",
                                      "footprint", "peak"), 1)

            script = f"print({lines!r}, flush=True); raise SystemExit({code})"
            with sp.Popen([sys.executable, "-c", script], stdout=sp.PIPE, bufsize=0) as probe:
                return history.observe(probe, sampler, timeout=10, pages=pages)

        start = "field snapshot rows=1000\n"
        end = "field miss page=1 cursor=1000\n"
        valid = "reference\n" + start + end + "field repeat page=1"
        self.assertGreaterEqual(measure(valid)["samples"], 2)
        for data, code in [(start, 0), (end, 0), (valid, 1)]:
            with self.assertRaises(RuntimeError):
                measure(data, code)

        page = "field all page=2 cursor=2000\n"
        stats = measure(start + page, pages=2)
        self.assertEqual(stats["peak_at_snapshot_bytes"], 1)
        for lines in [start + end, start + page.replace("page=2 ", "page=20 "), page]:
            with self.assertRaises(RuntimeError):
                measure(lines, pages=2)
        with self.assertRaises(RuntimeError):
            measure(start + page, code=1, pages=2)

    def test_children_use_concurrent_totals_and_exclude_incomplete_samples(self):
        def sample(t, parent, listed, read, children):
            row = dict.fromkeys(soak.COUNTERS, 0)
            row.update(t=t, threads=2, fd_count=3, rss=110, footprint=parent, peak=100,
                       child_count=listed, child_sampled=read, child_footprint=children)
            return soak.include_children(row)

        rows = [sample(0, 100, 0, 0, 0), sample(1, 50, 2, 2, 90),
                sample(2, 75, 2, 1, 150), sample(3, 80, -1, 0, 0)]
        stats = soak.resource_stats(rows)
        self.assertEqual(stats["combined_footprint"],
                         dict(first=100, last=None, min=100, max=140, missing=2))
        self.assertEqual(stats["child_footprint"]["max"], 90)
        self.assertEqual(stats["child_count"]["missing"], 1)
        self.assertEqual(rows[2]["child_sampled"], 1)
        self.assertIsNone(soak.resource_stats(rows[2:])["child_footprint"]["min"])

    @unittest.skipUnless(sys.platform == "darwin", "macOS process counters")
    def test_sampler_counts_live_direct_children_and_their_footprint(self):
        with tempfile.TemporaryDirectory() as tmp:
            sampler = soak.build_sampler(Path(tmp))
            before = sampler(os.getpid())
            self.assertEqual(before["child_count"], 0)
            self.assertEqual(before["combined_footprint"], before["footprint"])
            # Both processes block on stdin until their context exits.
            with sp.Popen(["/bin/cat"], stdin=sp.PIPE), sp.Popen(["/bin/cat"], stdin=sp.PIPE):
                row = sampler(os.getpid())
                self.assertEqual(row["child_count"], 2)
                self.assertEqual(row["child_sampled"], 2)
                self.assertGreater(row["child_footprint"], 0)
                self.assertEqual(row["combined_footprint"],
                                 row["footprint"] + row["child_footprint"])
            self.assertEqual(sampler(os.getpid())["child_footprint"], 0)

    @unittest.skipUnless(sys.platform == "darwin", "macOS process counters")
    def test_sampler_counts_open_descriptors_and_process_cpu(self):
        with tempfile.TemporaryDirectory() as tmp:
            sampler = soak.build_sampler(Path(tmp))

            def sample():
                return sampler(os.getpid())

            first = sample()
            start = time.process_time()
            with tempfile.TemporaryFile(dir=tmp):
                while time.process_time() - start < 0.02:
                    pass
                second = sample()
            elapsed_ms = 1000 * (time.process_time() - start)
            self.assertEqual(second["fd_count"], first["fd_count"] + 1)
            self.assertEqual(sample()["fd_count"], first["fd_count"])
            self.assertAlmostEqual(second["cpu_ms"] - first["cpu_ms"], elapsed_ms, delta=10)


if __name__ == "__main__":
    unittest.main()
