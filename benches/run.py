"""Run from the repository root with Python 3.10+ and release toolchains.

python3 benches/run.py                 # 3,000 files, 93.75 MiB
python3 benches/run.py --large         # 3,000 files, 6 GB
python3 benches/run.py --smoke         # short CI run, same correctness checks
cargo test -p qk-core --test native -- --ignored  # native / Rust / native rollback after build
python3 benches/terminal.py            # one and five mock sessions
python3 benches/panels.py --startups   # AppKit, 50 launches per implementation

Run the replay first to build the binaries used by the other probes. The full
run needs Rust, .NET 10+ and, on macOS, Swift. Use --skip-build after building.
Each engine processes the same temporary files. Operation times exclude process
startup and result formatting. "fresh" resets the statistics in a warmed process.
"idle" traverses without a change, "all" traverses after one append and "one"
already knows the changed path. "save" measures each engine's own checkpoint.
Each daily total lists Claude first and Codex second.

The standalone qk-replay command accepts a folder with claude/ and codex/
subdirectories. It scans the last 30 local days and prints only daily totals.
The native qk-macos and qk-windows previews use sample accounts and support
--zh and --empty. Open a preview from its tray item and use Quit to exit.
Pass --data-root DIR to read one cached snapshot from the QuotaKite or QuotaBar
folder inside DIR. This does not discover logins, query providers or write files.
Use an isolated copy for comparisons. The reference apps do not share the Rust
writer lock, so never run multiple writers on the same profile.
"""
import argparse
from collections import defaultdict
import ctypes
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile

MAC = sys.platform == "darwin"
OUT = Path("target/p0")
RELEASE = Path("target/release")
SWIFT = OUT / "swift-replay"
DOTNET = Path("benches/dotnet/bin/Release/net10.0/Replay.dll")
SOURCES = ("claude", "codex")
DAY = "2026-12-25"


def build():
    OUT.mkdir(parents=True, exist_ok=True)
    subprocess.run(["cargo", "build", "--release", "--workspace", "--locked"], check=True)
    subprocess.run(["dotnet", "build", "benches/dotnet", "-c", "Release"], stdout=sys.stderr, check=True)
    if MAC:
        shutil.copytree("shared/ProviderIcons", OUT / "ProviderIcons", dirs_exist_ok=True)
        shutil.copy("macos/Resources/AppIcon.icns", OUT)
        sources = [p for p in Path("macos/Sources").rglob("*.swift") if p.name != "main.swift"]
        subprocess.run(["swiftc", "-DQUOTAKITE_APP", "-O", "-whole-module-optimization",
                        "-swift-version", "5", *sources, *Path("benches/swift").glob("*.swift"),
                        "-o", SWIFT], check=True)


def metrics(pid):
    # Darwin rusage_info_v4, including the leading 16-byte UUID.
    data = (ctypes.c_uint64 * 64)()
    if ctypes.CDLL(None).proc_pid_rusage(pid, 4, ctypes.byref(data)):
        raise RuntimeError(f"Cannot sample process {pid}")
    return {"footprint_mib": data[9] / 2**20, "peak_mib": data[30] / 2**20,
            "interrupt_wakeups": data[5], "idle_wakeups": data[4]}


def record(source, seq):
    timestamp = DAY + "T10:00:00.123Z"
    if source == "claude":
        usage = dict(input_tokens=1, output_tokens=5, cache_creation_input_tokens=10,
                     cache_read_input_tokens=500)
        row = dict(type="assistant", timestamp=timestamp, message=dict(id=f"m{seq}", usage=usage))
    else:
        usage = dict(input_tokens=100, cached_input_tokens=80, output_tokens=7)
        info = dict(last_token_usage=usage, total_token_usage=dict(total_tokens=seq * 107))
        row = dict(timestamp=timestamp, type="event_msg", payload=dict(type="token_count", info=info))
    return json.dumps(row, separators=(",", ":")).encode() + b"\n"


def generate(root, files, blocks, size):
    # Each block holds a request, its duplicate and a large unrelated JSON line.
    for source in SOURCES:
        (root / f"{source}.sample").write_bytes(record(source, 1).rstrip())
        data = bytearray()
        for seq in range(blocks):
            pair = record(source, seq) * 2
            filler = b'{"type":"user","text":""}\n'
            data += pair + filler[:-3] + b"x" * (size - len(pair) - len(filler)) + filler[-3:]
        assert len(data) == blocks * size
        for i in range(files // 2):
            path = root / source / str(i // 100) / f"{i}.jsonl"
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(data)
            os.utime(path, (1798200000, 1798200000))


def summary(values):
    return {"n": len(values), "median": statistics.median(values),
            "p95": sorted(values)[math.ceil(len(values) * 0.95) - 1] if len(values) >= 20 else None}


def replay(root, files, blocks, rounds, iterations):
    commands = {"rust": [RELEASE / "qk-replay", root, "--bench"],
                "dotnet": ["dotnet", DOTNET, root]}
    if MAC:
        commands["swift"] = [SWIFT, root]
    engines = {}
    timings = {name: defaultdict(list) for name in commands}
    count = files // 2 * blocks
    expected = {DAY: [{"new": 16 * count, "cached": 500 * count},
                      {"new": 27 * count, "cached": 80 * count}]}
    turn = 0

    def execute(command, label=None):
        nonlocal turn
        names = list(engines)
        offset = turn % len(names)
        turn += 1
        for name in names[offset:] + names[:offset]:
            p = engines[name]
            p.stdin.write(command + "\n")
            p.stdin.flush()
            line = p.stdout.readline()
            if not line:
                raise RuntimeError(f"{name} exited during {command}")
            ns, n, data = line.split(maxsplit=2)
            if int(n) != files or json.loads(data) != expected:
                raise AssertionError((name, command, n, data, expected))
            if label:
                timings[name][label].append(int(ns) / 1e6)

    try:
        for name, cmd in commands.items():
            engines[name] = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                             text=True, env=dict(os.environ, TZ="UTC"))
        execute("fresh")  # warm caches and the managed runtime
        execute("parse")
        for _ in range(rounds):
            execute("parse", "parse_20k")
            execute("fresh", "fresh")
        target = root / "claude/0/0.jsonl"
        with target.open("ab", buffering=0) as f:
            for i in range(iterations):
                execute("all", "idle")
                for command in (("one", "all") if i % 2 else ("all", "one")):
                    f.write(record("claude", blocks + i * 2 + (command == "all")))
                    os.utime(target, (1798200000, 1798200000))
                    expected[DAY][0]["new"] += 16
                    expected[DAY][0]["cached"] += 500
                    execute(command, command)
                execute("save", "save")
            # Verify incomplete lines, invalid input and continuation after reload.
            last = record("claude", blocks + 2 * iterations + 1)
            f.write(b'{"usage":{\n' + last[:-9])
            os.utime(target, (1798200000, 1798200000))
            execute("one")
            execute("save")
            execute("load")
            f.write(last[-9:] + last)
            os.utime(target, (1798200000, 1798200000))
            expected[DAY][0]["new"] += 16
            expected[DAY][0]["cached"] += 500
            execute("one")
            execute("all")
        return {"files": files, "totals": expected, "milliseconds": {
            name: {key: summary(v) for key, v in times.items()} for name, times in timings.items()},
            "memory": {name: metrics(p.pid) for name, p in engines.items()} if MAC else {}}
    finally:
        for p in engines.values():
            p.stdin.close()
            if p.wait(timeout=10):
                raise RuntimeError(f"Replay exited with status {p.returncode}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skip-build", action="store_true")
    size = parser.add_mutually_exclusive_group()
    size.add_argument("--large", action="store_true")
    size.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    files, blocks, size = (24 if args.smoke else 3000), (250 if args.large else 4), (8000 if args.large else 8192)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        generate(root, files, blocks, size)
        result = replay(root, files, blocks, 1 if args.smoke else 5 if args.large else 9,
                        2 if args.smoke else 60)
        result["bytes"] = files * blocks * size
        print(json.dumps(result, indent=2))
