"""Compare native exports and exercise window actions using synthetic accounts."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops, ImageStat


ROOT = Path(__file__).resolve().parents[1]
MAC = sys.platform == "darwin"
RUST = ROOT / "target/release" / ("qk-macos" if MAC else "qk-windows.exe")
ORIGINAL = (ROOT / "macos/.build/release/QuotaKite" if MAC else
            ROOT / "windows/src/QuotaKite/bin/Release/net10.0-windows/QuotaKite.exe")


def run(exe, args, home):
    env = dict(os.environ, TZ="UTC", CFFIXED_USER_HOME=str(home))
    if not MAC:
        env.update(LOCALAPPDATA=str(home), APPDATA=str(home), USERPROFILE=str(home))
    subprocess.run([exe, *args], env=env, check=True, timeout=60)


def compare(output):
    results = []
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        for args in [[], ["--zh"], ["--empty"], ["--empty", "--zh"]]:
            run(RUST, ["--ui-test", *args], home)
        for language in ("en", "zh"):
            reference = output / f"ref-{language}"
            current = output / f"rust-{language}"
            for exe, folder in [(ORIGINAL, reference), (RUST, current)]:
                folder.mkdir(parents=True, exist_ok=True)
                run(exe, ["--png", folder, "--demo", f"--{language}"], home)
            names = {path.name for path in reference.glob("*.png")}
            if len(names) != (20 if MAC else 22) or names != {p.name for p in current.glob("*.png")}:
                raise RuntimeError(f"Different export sets for {language}")
            for name in sorted(names):
                with Image.open(reference / name) as a, Image.open(current / name) as b:
                    if a.size != b.size:
                        raise RuntimeError(f"{name} reference {a.size} vs Rust {b.size}")
                    diff = ImageChops.difference(a.convert("RGB"), b.convert("RGB"))
                    mean = sum(ImageStat.Stat(diff).mean) / 3
                    # Clocks and font rasterization can vary. Fail on large drift,
                    # and preserve individual values for closer visual review.
                    if mean > (3 if MAC else 12):
                        raise RuntimeError(f"{name} mean RGB error {mean:.3f}")
                    results.append(dict(language=language, file=name, size=a.size,
                                        mean_rgb_error=round(mean, 5)))
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    options = parser.parse_args()
    if options.output:
        compare(options.output.resolve())
    else:
        with tempfile.TemporaryDirectory() as folder:
            compare(Path(folder))
