"""Time native panel construction through display(), excluding WindowServer presentation."""
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from run import MAC, RELEASE, SWIFT, generate, metrics, summary


def trial(cmd, empty, load, iterations, home):
    start = time.perf_counter_ns()
    with subprocess.Popen([*cmd, "--probe"] + (["--empty"] if empty else []), text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          env=dict(os.environ, CFFIXED_USER_HOME=str(home), TZ="UTC")) as child:
        def request(text):
            child.stdin.write(text + "\n")
            child.stdin.flush()
            return child.stdout.readline().strip()

        try:
            if child.stdout.readline().strip() != "ready":
                raise RuntimeError(f"No response from {cmd}")
            launch = (time.perf_counter_ns() - start) / 1e6
            idle = metrics(child.pid)["footprint_mib"]
            if load and request("load " + str(load)) != "loading":
                raise RuntimeError("Could not start background scans")
            if load:
                time.sleep(0.05)
            first = int(request("open")) / 1e6
            if iterations == 0:
                return {"ready_ms": launch, "first_ms": first, "tray_mib": idle}
            times = [int(request("open")) / 1e6 for _ in range(iterations)]
            request("hold")
            return {"ready_ms": launch, "tray_mib": idle, "first_ms": first,
                    "repeat_ms": summary(times), "held_mib": metrics(child.pid)["footprint_mib"]}
        finally:
            child.stdin.close()
            if child.wait(timeout=10):
                raise RuntimeError(f"Panel failed: {cmd}")


if __name__ == "__main__":
    if not MAC:
        sys.exit("AppKit requires macOS")
    commands = {"rust": [RELEASE / "qk-macos"], "rust_control": [RELEASE / "qk-macos", "--controls"], "swift_control": [SWIFT], "swift_current": [SWIFT, "--current"]}
    smoke = "--smoke" in sys.argv
    with tempfile.TemporaryDirectory() as temp:
        home = Path(temp)
        generate(home, 24 if smoke else 3000, 4, 8192)
        results = {}
        for case in ["empty", "accounts", "scanning"]:
            results[case] = {}
            for name, cmd in commands.items():
                results[case][name] = trial(cmd, case == "empty", home if case == "scanning" else None,
                                            2 if smoke else 100, home)
        if "--startups" in sys.argv:
            # Alternate process order and time offscreen first display on every launch.
            samples = {"rust": [], "swift_current": []}
            for i in range(50):
                for name in list(samples)[::1 if i % 2 else -1]:
                    samples[name].append(trial(commands[name], False, None, 0, home))
            results["startups"] = {
                name: {key: summary([item[key] for item in runs]) for key in runs[0]}
                for name, runs in samples.items()
            }
        print(json.dumps(results, indent=2))
