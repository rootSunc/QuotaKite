"""Exercise the actual foreground launcher against disposable clients on macOS."""
import json
import os
from pathlib import Path
import pty
import select
import shlex
import signal
import subprocess
import sys
import tempfile
import time

ID = "9cbd0991-95df-4ace-a544-44981be5070e"


def client(kind, args):
    folder = os.environ.get("QUOTAKITE_SESSION")
    if not folder:
        variable = "CODEX_HOME" if kind == "codex" else "CLAUDE_CONFIG_DIR"
        print(json.dumps(["original", args, os.environ.get(variable)]), flush=True)
        return 17
    folder = Path(folder)
    assert folder.stat().st_mode & 0o777 == 0o700
    (Path.home() / ("session-" + folder.name)).write_text(str(folder))
    if kind == "codex":
        assert args[0] == "--remote" and args[1].startswith("ws://127.0.0.1:")
        assert args[2:4] == ["--remote-auth-token-env", "QUOTAKITE_SERVER_TOKEN"]
        assert os.environ["QUOTAKITE_SERVER_TOKEN"] not in args
        assert not (folder / "key").exists()
        if os.environ.get("CODEX_HOME"):
            assert args[4:6] == ["resume", ID] and len(args) == 7
            print("forked", flush=True)
            return 19
        assert args[4:6] == ["-C", os.getcwd()]
        print("observing", flush=True)
        return int(input())
    assert args[:2] == ["--settings", str(folder / "hooks.json")]
    hooks = json.loads((folder / "hooks.json").read_text())["hooks"]
    if os.environ.get("CLAUDE_CONFIG_DIR"):
        assert args[2] == "--resume" and args[3].endswith(ID + ".jsonl")
        assert args[4] == "--fork-session" and len(args) == 6 and "Continue unfinished" in args[5]
        print("continued " + Path(os.environ["CLAUDE_CONFIG_DIR"]).name, flush=True)
        return 23
    assert args[2:] == ["example task"]
    path = Path.home() / ".claude/projects/demo" / (ID + ".jsonl")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.touch()
    print("interactive", flush=True)
    while True:
        action = input()
        if action == "exit":
            return 21
        if action == "interrupt":
            signal.signal(signal.SIGINT, signal.SIG_DFL)
            os.kill(os.getpid(), signal.SIGINT)
        event = {"session_id": ID, "transcript_path": str(path),
                 "hook_event_name": action, "cwd": os.getcwd()}
        if action == "StopFailure":
            event.update(error="rate_limit", error_details="usage limit reached")
        cmd = shlex.split(hooks[action][0]["hooks"][0]["command"])
        subprocess.run(cmd, input=json.dumps(event), text=True, check=True, timeout=5)
        print("processed " + action, flush=True)


def replace(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, mode="w", delete=False) as tmp:
        tmp.write(text)
    Path(tmp.name).replace(path)


def save(path, data):
    replace(path, json.dumps(data))


def wait(check, interval=0.01):
    end = time.monotonic() + 8
    while time.monotonic() < end:
        if result := check():
            return result
        time.sleep(interval)
    raise AssertionError("Session update timed out")


def trial(binary, case, barrier=None, shared_home=None):
    with tempfile.TemporaryDirectory(prefix="qk test ") as temp:
        root = Path(temp).resolve()
        home = shared_home or root
        kind = "codex" if case.startswith("fork") else "claude"
        exe = root / kind
        runner = shlex.join([sys.executable, str(Path(__file__).resolve()), "--client", kind])
        build = "debug" if "--debug" in sys.argv else "release"
        server = shlex.quote(str(Path("target", build, "examples/loopback").resolve()))
        if case == "fork-unavailable":
            server = "/usr/bin/false"
        exe.write_text(f'#!/bin/sh\nif [ "$1" = app-server ]; then exec {server} "$@"; fi\nexec {runner} "$@"\n')
        if case == "failed-launch":
            exe.write_text("#!/nonexistent/interpreter\n")
        exe.chmod(0o700)
        support = home / "Library/Application Support/QuotaKite"
        sessions = support / "terminal-sessions"
        profile = support / "settings.json"
        ids = ["first", "second", "third"]
        keys = [kind + ":" + k + ("_org" if kind == "claude" else "") for k in ids]
        settings = dict(names={}, hidden=[], menuBar={}, cursor=[], seen={}, terminalAccounts=keys,
                        terminalAutoSwitch=case in ("auto", "priority"))
        extra = support / "accounts" / kind
        for i, user in enumerate(ids):
            if kind == "claude":
                account = extra / user if i else home
                save(account / ".claude.json", dict(
                    oauthAccount=dict(accountUuid=user, organizationUuid="org"),
                    cachedUsageUtilization=dict(accountUuid=user, fetchedAtMs=int(time.time()*1000),
                                                utilization=dict(five_hour=dict(utilization=[100, 54, 27][i])))))
            else:
                account = extra / user if i else home / ".codex"
                save(account / "auth.json", {"tokens": {"account_id": user}})
        if case in ("missing", "selected", "redirect", "override"):
            settings["terminalDefaults"] = {kind: "claude:gone" if case == "missing" else keys[1]}
            settings["terminalAccounts"] = []
        if case == "priority":
            settings["terminalRules"] = {"claude": dict(enabled=True, custom=True, order=keys)}
        if case == "fork-unavailable":
            settings["terminalDefaults"] = {kind: keys[1]}
        save(profile, settings)
        if barrier is not None:
            barrier.wait(timeout=12)
        env = dict(PATH=f"{root}:/bin:/usr/bin", HOME=str(home), CFFIXED_USER_HOME=str(home),
                   TMPDIR=str(root), TEST_CASE=case)
        args = [binary, "--terminal", kind, "example task"]
        if case == "redirect":
            result = subprocess.run(args, cwd=root, env=env, input="", capture_output=True, text=True, timeout=8)
            assert result.returncode == 17 and json.loads(result.stdout) == ["original", ["example task"], None]
            return
        if case == "override":
            env["ANTHROPIC_API_KEY"] = "mock-explicit"
        master, slave = pty.openpty()
        proc = subprocess.Popen(args, cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave,
                                start_new_session=True)
        os.close(slave)
        output = bytearray()

        def expect(text):
            def received():
                if select.select([master], [], [], 0.02)[0]:
                    part = os.read(master, 8192)
                    assert part, bytes(output)
                    output.extend(part)
                return text.encode() in output
            wait(received)

        def send(s):
            os.write(master, (s + "\n").encode())

        def session(busy):
            for file in sessions.glob("*.json"):
                try:
                    record = json.loads(file.read_text())
                except FileNotFoundError:
                    continue
                assert set(record) == {"token", "provider", "source", "pid", "project", "busy"}
                if shared_home and record["pid"] != proc.pid:
                    continue
                assert record["pid"] == proc.pid and record["source"] == keys[0]
                if record["busy"] == busy:
                    return file

        try:
            if case == "failed-launch":
                assert proc.wait(timeout=5) == 126
            elif case == "missing":
                expect("Selected account unavailable")
                assert proc.wait(timeout=5) == 1
            elif case in ("selected", "override", "fork-unavailable"):
                expect("original")
                assert proc.wait(timeout=5) == 17
                assert (f"accounts/{kind}/second".encode() in output) == (case != "override")
            elif case == "interrupt":
                expect("interactive")
                send("interrupt")
                assert proc.wait(timeout=5) == 130
            elif kind == "codex":
                expect("observing")
                file = wait(lambda: session(False))
                replace(file.with_suffix(".request"), keys[1])
                if case == "fork":
                    expect("forked")
                    assert proc.wait(timeout=5) == 19
                else:
                    if case == "fork-cancel":
                        target = Path(wait(lambda: (root / "preparing").exists() and
                                           (root / "preparing").read_text()))
                        assert target.is_dir()
                        file.with_suffix(".request").unlink()
                        (root / "proceed").touch()
                        wait(lambda: not target.exists())
                        assert file.exists()
                    else:
                        expect("Could not switch")
                    send("22")
                    assert proc.wait(timeout=5) == 22
            elif case == "timing":
                from run import metrics

                expect("interactive")
                send("UserPromptSubmit")
                wait(lambda: session(True))
                send("Stop")
                wait(lambda: session(False))
                time.sleep(0.5)
                barrier.wait(timeout=12)
                before = metrics(proc.pid)
                time.sleep(10)
                after = metrics(proc.pid)
                barrier.wait(timeout=12)
                elapsed = []
                for i in range(50):
                    # Vary arrival time across the native 300 ms polling period.
                    time.sleep((i * 37 % 300) / 1000)
                    while select.select([master], [], [], 0)[0]:
                        assert os.read(master, 8192)
                    busy = i % 2 == 0
                    start = time.perf_counter_ns()
                    send("UserPromptSubmit" if busy else "Stop")
                    try:
                        wait(lambda: session(busy), interval=0.001)
                    except AssertionError as error:
                        raise AssertionError(binary.name, i, proc.poll(), list(sessions.glob("*"))) from error
                    elapsed.append((time.perf_counter_ns() - start) / 1e6)
                send("exit")
                assert proc.wait(timeout=5) == 21
                assert not session(False) and not session(True)
                return dict(before=before, after=after, elapsed_ms=elapsed)
            else:
                expect("interactive")
                send("UserPromptSubmit")
                file = wait(lambda: session(True))
                request = file.with_suffix(".request")
                if case in ("after", "cancel", "revoke", "new", "logout"):
                    replace(request, keys[1])
                    if case == "cancel":
                        request.unlink()
                    if case == "revoke":
                        save(profile, dict(settings, terminalAccounts=[keys[0], keys[2]]))
                    if case == "logout":
                        (extra / "second/.claude.json").unlink()
                    if case == "new":
                        send("UserPromptSubmit")
                        wait(lambda: not file.exists() and not request.exists())
                if case in ("auto", "priority"):
                    send("StopFailure")
                else:
                    send("Stop")
                if case == "manual":
                    wait(lambda: session(False))
                    replace(request, keys[1])
                if case in ("cancel", "revoke", "new", "logout"):
                    wait(lambda: session(False) and not request.exists())
                    send("exit")
                    assert proc.wait(timeout=5) == 21
                else:
                    expect("continued " + ("third" if case == "auto" else "second"))
                    assert proc.wait(timeout=5) == 23
            assert not list(sessions.glob("*.json")) and not list(sessions.glob("*.request"))
            assert not list(root.glob("QuotaKite-*"))
            assert not any(Path(f.read_text()).exists() for f in root.glob("session-*"))
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
            os.close(master)


def compare(binary):
    from concurrent.futures import ThreadPoolExecutor
    from threading import Barrier

    results = {}
    for label, path in [("swift", Path("macos/.build/release/QuotaKite").resolve()), ("rust", binary)]:
        results[label] = {}
        for count in (1, 5):
            print(f"Sampling {label} with {count} sessions", file=sys.stderr)
            barrier = Barrier(count)
            with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(count) as pool:
                home = Path(tmp).resolve()
                tasks = [pool.submit(trial, path, "timing", barrier, home) for _ in range(count)]
                results[label][count] = [t.result() for t in tasks]
                folder = home / "Library/Application Support/QuotaKite/terminal-sessions"
                assert not list(folder.iterdir())
                assert not any(Path(f.read_text()).exists() for f in home.glob("session-*"))
    return results


if __name__ == "__main__":
    if sys.argv[1:2] == ["--client"]:
        sys.exit(client(sys.argv[2], sys.argv[3:]))
    build = "debug" if "--debug" in sys.argv else "release"
    binary = Path("target", build, "qk-terminal").resolve()
    if "--compare" in sys.argv:
        print(json.dumps(compare(binary), indent=2))
        sys.exit(0)
    if "--swift" in sys.argv:
        binary = Path("macos/.build/release/QuotaKite").resolve()
    for name in ("redirect", "override", "missing", "failed-launch", "selected", "interrupt",
                 "after", "manual", "cancel", "revoke", "logout", "new", "auto", "priority",
                 "fork", "fork-rejected", "fork-unavailable", "fork-cancel"):
        trial(binary, name)
        print(name, "passed", flush=True)
