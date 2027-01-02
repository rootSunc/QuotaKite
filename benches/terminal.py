"""Compare mock sessions. Build with benches/run.py first."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from run import DOTNET, MAC, RELEASE, SWIFT, metrics, summary


def trial(cmd, sessions, seconds, turns):
    with tempfile.TemporaryDirectory() as temp, ThreadPoolExecutor(sessions) as pool:
        dirs = [Path(temp) / str(i) for i in range(sessions)]
        workers = []
        try:
            for d in dirs:
                d.mkdir()
                workers.append(subprocess.Popen([*cmd, d], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                                text=True))

            def receive():
                futures = [pool.submit(w.stdout.readline) for w in workers]
                return [f.result(timeout=5).strip() for f in futures]

            def wakeups():
                return sum(metrics(w.pid)["interrupt_wakeups"] for w in workers) if MAC else 0

            if receive() != ["ready"] * sessions:
                raise RuntimeError("Launcher did not start")
            time.sleep(0.1)
            start = wakeups()
            time.sleep(seconds)
            idle = wakeups() - start
            latencies = []
            for seq in range(turns):
                time.sleep(0.037 + (seq * 0.071) % 0.29)
                for d in dirs:
                    (d / "next").write_text(str(seq))
                start = time.perf_counter_ns()
                for d in dirs:
                    os.replace(d / "next", d / "turn")
                replies = receive()
                latencies.append((time.perf_counter_ns() - start) / 1e6)
                if not all(r.startswith(f"turn {seq} ") for r in replies):
                    raise AssertionError(replies)
                if seq == 0:
                    first = sum(int(r.split()[-1]) for r in replies)
            return {"sessions": sessions, "idle_seconds": seconds,
                    "idle_interrupt_wakeups": idle if MAC else None, "checks_through_first_ack": first,
                    "all_ack_ms": summary(latencies)}
        finally:
            for worker in workers:
                worker.stdin.close()
                try:
                    worker.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    worker.kill()
                    worker.wait()
                if worker.returncode:
                    raise RuntimeError("Launcher failed to exit cleanly")


if __name__ == "__main__":
    commands = {"rust": [RELEASE / "qk-terminal"], "dotnet_poll": ["dotnet", DOTNET, "--poll"]}
    if MAC:
        commands["swift_poll"] = [SWIFT, "--poll"]
    smoke = "--smoke" in sys.argv
    print(json.dumps({name: [trial(cmd, n, 0.35 if smoke else 10, 2 if smoke else 20)
                             for n in (1, 5)] for name, cmd in commands.items()}, indent=2))
