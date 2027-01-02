"""Exercise the actual preview and v0.7.0 installers with disposable profiles.

Pass the path to the v0.7.0 installer. Windows replaces the current user's
installation and must only run on a clean, hosted Windows CI machine.
"""
import argparse
from datetime import date
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
MAC = sys.platform == "darwin"
ASSET = "QuotaKite.dmg" if MAC else "QuotaKite-Setup.exe"
BASELINE = ("31beecde33879a2ef163043dd970798cd69ea78e8708431296980e5a3fdb965e" if MAC else
            "08955318fa517fe052d0495872ddbdd3fea38954a787471e64de4468949bff07")
PREVIEW = ROOT / ("macos" if MAC else "windows") / "dist/rust" / ASSET
VERSION = (ROOT / "RUST_PREVIEW").read_text().strip()


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(*args, expected=0, **kwargs):
    result = subprocess.run(args, timeout=120, **kwargs)
    require(result.returncode == expected, f"{args[0]} exited with {result.returncode}")
    return result.stdout


def seed(base, name, legacy_json=False):
    profile = base / name
    profile.mkdir(parents=True)
    day = date.today().isoformat()
    (profile / "accounts/claude/work").mkdir(parents=True)
    (profile / "accounts/claude/work/marker").write_bytes(b"sample account")
    if MAC:
        settings = dict(names={"claude:work": "工作"}, hidden=[], menuBar={}, cursor=[], seen={},
                        countsTokens=True, terminalAccounts=["claude:work"])
        cache = {"claude:work": dict(windows=[], at=810000000, plan="SamplePlan")}
        if legacy_json:
            tokens = dict(days={day: {"claude": dict(new=117, cached=23)}}, files={})
            (profile / "tokens.json").write_text(json.dumps(tokens))
        else:
            (profile / "tokens.tsv").write_text(
                f"{name.lower()}-tokens 1\nday\t{day}\tclaude\t117\t23\nend\n")
    else:
        settings = dict(Names={"Claude:work": "工作"}, Hidden=[], Tray={}, Cursor=[], Seen={},
                        CountsTokens=True, TerminalAccounts=["Claude:work"])
        cache = {"Claude:work": dict(Windows=[], At="2026-12-25T12:00:00Z", Plan="SamplePlan")}
        tokens = dict(Days={day: {"Claude": dict(New=117, Cached=23)}}, Files={})
        (profile / "tokens.json").write_text(json.dumps(tokens))
    for file, value in [("settings", settings), ("cache", cache)]:
        (profile / f"{file}.json").write_text(json.dumps(value), encoding="utf-8")
    return profile


def snapshot(profiles):
    return {f: digest(f) for p in profiles for f in p.rglob("*") if f.is_file()}


def exercise(exe, profiles):
    for profile in profiles:
        for option, marker in [("--once", b"SamplePlan"), ("--tokens", b"30d=140 (117 new)")]:
            output = run(exe, option, "--data-root", profile.parent, stdout=subprocess.PIPE)
            require(marker in output, f"{profile.name} failed to load {option}")
        if profile.name == "QuotaBar":
            require(not (profile.parent / "QuotaKite").exists(), "unexpected profile migration")


def rolled_back(exe, work):
    images = work / "rollback"
    images.mkdir()
    run(exe, "--png", images, "--demo")
    require(len(list(images.glob("*.png"))) == (20 if MAC else 22), "rollback export failed")


def macos(stable, work):
    dest = work / "Applications"
    dest.mkdir()
    app = dest / "QuotaKite.app"
    exe = app / "Contents/MacOS/QuotaKite"
    install = ROOT / "macos/scripts/install.sh"
    home = work / "home/Library/Application Support"
    profiles = [seed(home, "QuotaBar"), seed(work / "current", "QuotaKite"),
                seed(work / "legacy", "QuotaBar", legacy_json=True)]
    original = snapshot(profiles)

    def unpack(dmg, folder):
        mount = work / "volume"
        run("hdiutil", "attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint", mount, dmg)
        source = work / folder / app.name
        try:
            run("ditto", mount / app.name, source)
        finally:
            run("hdiutil", "detach", "-quiet", mount)
        run("codesign", "--verify", "--deep", "--strict", source)
        return source

    old, new = unpack(stable, "stable"), unpack(PREVIEW, "preview")
    for step, source in [("clean", new), ("stable", old), ("upgrade", new),
                         ("reinstall", new), ("rollback", old)]:
        if step == "stable":
            shutil.rmtree(app)
        run(install, dest, source)
        require(digest(exe) == digest(source / exe.relative_to(app)), "wrong installed program")
        if source == new:
            exercise(exe, profiles)
        if step == "upgrade":
            bad = work / "damaged.app"
            run("ditto", new, bad)
            (bad / "Contents/Resources/opencode-switch.mjs").write_bytes(b"damaged")
            run(install, dest, bad, expected=1)
            require(digest(exe) == digest(new / exe.relative_to(app)), "damaged upgrade replaced app")
            run("codesign", "--verify", "--deep", "--strict", app)
        if step == "rollback":
            rolled_back(exe, work)
        require(snapshot(profiles) == original, f"profile changed during {step}")
        print(f"Verified macOS {step}", flush=True)
    shutil.rmtree(app)
    app.symlink_to(old, target_is_directory=True)
    run(install, dest, new, expected=1)
    require(app.is_symlink(), "replaced a symlink")
    app.unlink()
    require(not list(dest.iterdir()) and snapshot(profiles) == original, "uninstall failed")


def windows(stable, work):
    import _winapi
    import winreg

    require(os.getenv("GITHUB_ACTIONS") == "true" and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted",
            "Windows installation tests require a disposable hosted runner")
    local = Path(os.environ["LOCALAPPDATA"])
    folder = local / "Programs/QuotaKite"
    exe = folder / "QuotaKite.exe"
    link = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/QuotaKite.lnk"
    key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\QuotaKite"
    for path in [folder, local / "QuotaBar", local / "QuotaKite", link]:
        require(not os.path.lexists(path), "runner is not clean")
    profiles = [seed(local, "QuotaBar"), seed(work / "current", "QuotaKite")]
    original = snapshot(profiles)
    for step, setup in [("stable", stable), ("upgrade", PREVIEW),
                        ("reinstall", PREVIEW), ("rollback", stable)]:
        if step == "upgrade":
            before = snapshot([folder])
            lock = _winapi.CreateFile(str(exe), 0x80000000, 1, 0, 3, 0, 0)
            try:
                run(setup, "/S", expected=2)
            finally:
                _winapi.CloseHandle(lock)
            require(snapshot([folder]) == before, "locked upgrade damaged the installation")
        run(setup, "/S")
        require(link.is_file() and exe.is_file(), "missing Start menu shortcut or executable")
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key, 0,
                            winreg.KEY_READ | winreg.KEY_WOW64_32KEY) as reg:
            require(Path(winreg.QueryValueEx(reg, "InstallLocation")[0]) == folder, "install location")
            version = VERSION if setup == PREVIEW else "0.7.0"
            require(winreg.QueryValueEx(reg, "DisplayVersion")[0] == version, "uninstall version")
        if setup == PREVIEW:
            require(not (folder / "coreclr.dll").exists(), "stale .NET runtime")
            exercise(exe, profiles)
        if step == "stable":
            stable_digest = digest(exe)
        if step == "rollback":
            require(digest(exe) == stable_digest, "rollback did not restore v0.7.0")
            rolled_back(exe, work)
        require(snapshot(profiles) == original, f"profile changed during {step}")
        print(f"Verified Windows {step}", flush=True)
    run(PREVIEW, "/S")
    run(folder / "uninstall.exe", "/S")
    for _ in range(60):
        if not folder.exists():
            break
        time.sleep(0.5)
    require(not folder.exists() and not link.exists(), "uninstall failed")
    require(snapshot(profiles) == original, "uninstall modified history")
    # Keep the next clean-install smoke test independent of the legacy name.
    shutil.move(profiles[0], work / "preserved")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stable", type=Path)
    stable = parser.parse_args().stable.resolve()
    require(sys.platform in ("darwin", "win32"), "run on the target OS")
    require(digest(stable) == BASELINE, "wrong v0.7.0 installer")
    checksum = PREVIEW.with_name(ASSET + ".sha256").read_text().strip()
    require(checksum == f"{digest(PREVIEW)}  {ASSET}", "preview checksum mismatch")
    with tempfile.TemporaryDirectory(prefix="QuotaKite installation ") as folder:
        (macos if MAC else windows)(stable, Path(folder))
    print("Verified uninstall and profile preservation")
