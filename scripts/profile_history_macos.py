"""Sample a cold search or history appends in a prebuilt GitRill test process on macOS.

Pass the gitrill_app unit-test executable and a disposable full checkout.
Only report aggregate counters, never the fixture's paths or test output.
"""
import argparse
import json
import os
from pathlib import Path
import selectors
import signal
import subprocess as sp
import tempfile
import time

if __package__:
    from . import soak_macos as soak
else:
    import soak_macos as soak


def observe(process, sample, timeout=300, *, pages=None):
    """Exclude the reference log and snapshot, then require all assertions to pass."""
    deadline = time.monotonic() + timeout
    rows = []
    end = b"field miss page=1 " if pages is None else f"field all page={pages} ".encode()

    def record():
        row = sample(process.pid)
        row["t"] = time.monotonic()
        rows.append(row)

    with selectors.DefaultSelector() as events:
        events.register(process.stdout, selectors.EVENT_READ)
        pending = b""
        while time.monotonic() < deadline:
            if not events.select(0.01 if rows else 1):
                if rows:
                    record()
                continue
            # Never block the timeout waiting for a newline from a hung test.
            chunk = os.read(process.stdout.fileno(), 8192)
            if not chunk:
                break
            *lines, pending = (pending + chunk).split(b"\n")
            for line in lines:
                if line.startswith(b"field snapshot "):
                    record()
                elif line.startswith(end) and rows:
                    record()
                    # Drain later checks without sampling. Failed reference
                    # checks invalidate even a successfully measured phase.
                    process.communicate(timeout=max(0, deadline - time.monotonic()))
                    if process.returncode:
                        raise RuntimeError("History reference checks failed")
                    stats = soak.resource_stats(rows)
                    # Generating the independent full log can dominate the
                    # lifetime peak. Report the high-water mark at both ends.
                    stats["peak_at_snapshot_bytes"] = rows[0]["peak"]
                    return stats
    raise RuntimeError("Incomplete history sample: missing snapshot or requested result")


def run(binary, checkout, root, *, pages=None):
    sampler = soak.build_sampler(root)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "GITRILL_"))}
    env.update(HOME=str(root), XDG_CONFIG_HOME=str(root), GITRILL_CONFIG_DIR=str(root / "prefs"),
               GIT_CONFIG_GLOBAL=str(root / "gitconfig"), GIT_CONFIG_NOSYSTEM="1",
               GIT_TERMINAL_PROMPT="0", GIT_OPTIONAL_LOCKS="0",
               GITRILL_BENCH_CASE="search", GITRILL_BENCH_REPO=str(checkout.resolve(strict=True)))
    if pages is not None:
        if not 2 <= pages <= 250:
            raise ValueError("History page must be between 2 and 250")
        env.update(GITRILL_BENCH_CASE="all", GITRILL_BENCH_PAGES=str(pages))
    args = [binary.resolve(strict=True), "app::pages::tests::field::real_history_pages",
            "--exact", "--ignored", "--nocapture"]
    with sp.Popen(args, env=env, stdout=sp.PIPE, stderr=sp.DEVNULL, bufsize=0,
                  start_new_session=True) as process:
        try:
            return observe(process, sampler, pages=pages)
        finally:
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("checkout", type=Path)
    parser.add_argument("--pages", type=int,
                        help="sample main history up to this page (2–250) instead of first search")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        print(json.dumps(run(args.binary, args.checkout, Path(tmp).resolve(), pages=args.pages), indent=2))
