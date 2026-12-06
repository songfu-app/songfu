#!/usr/bin/env python3
"""How much the engine's default parts download and take on disk, per PyTorch build, from engine/uv.lock.

    uv run --no-project --python 3.12 tools/engine/sizes.py

Prints the "sizes" block for tools/engine/pins.json, in megabytes. The download is the wheels the lock file names for
a platform (their sizes are in the lock), plus Python, uv, FFmpeg and the model files (the constants below, measured).
Disk is the wheels unpacked (a wheel is a zip) plus the rest. Measured on 2026-12-05: on an Apple M5 the packages took
837 MB from about 220 MB of wheels (3.8 times); on an NVIDIA GB10 the CUDA packages took 5.8 GB, about 2.3 times their
wheels (NVIDIA's libraries compress less). Round figures for a person to read, not an exact bill.
"""

from __future__ import annotations

import json
import subprocess
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ENGINE = HERE.parent.parent / "engine"
PARTS = ("models", "chords", "notes")
# Megabytes fetched besides the wheels: Python 24, uv 15, FFmpeg 5, the stem and beat models 134.
OTHER_DOWNLOAD = 24 + 15 + 5 + 134
OTHER_DISK = 72 + 27 + 9 + 134
# build -> (the extra, the platform to count, wheel tags that fit it, how much larger the wheels are unpacked)
BUILDS = {
    "apple": ("", "sys_platform == 'darwin' and platform_machine == 'arm64'", ("macosx", "arm64", "universal2"), 3.8),
    "cpu": ("cpu", "sys_platform == 'linux' and platform_machine == 'x86_64'", ("manylinux", "x86_64"), 3.8),
    "cuda": ("cuda", "sys_platform == 'linux' and platform_machine == 'x86_64'", ("manylinux", "x86_64"), 2.3),
}


def fits(name: str, tags: tuple[str, ...]) -> bool:
    if name.endswith("none-any.whl"):
        return True
    return tags[0] in name and any(t in name for t in tags[1:]) and any(py in name for py in ("cp312", "abi3", "py3"))


def main() -> None:
    lock = tomllib.loads((ENGINE / "uv.lock").read_text())
    wheels: dict[tuple[str, str], list[dict]] = {(p["name"], p["version"]): p.get("wheels", []) for p in lock["package"]}
    out = {}
    for build, (extra, marker, tags, unpacked) in BUILDS.items():
        cmd = ["uv", "export", "--project", str(ENGINE), "--frozen", "--no-dev", "--no-hashes", "--no-emit-project"]
        for part in (*PARTS, extra):
            if part:
                cmd += ["--extra", part]
        total = 0
        system = "darwin" if "darwin" in marker else "linux"
        machine = "arm64" if "arm64" in marker else "x86_64"
        for line in subprocess.run(cmd, capture_output=True, text=True, check=True).stdout.splitlines():
            if "==" not in line or line.startswith("#"):
                continue
            spec, _, cond = line.partition(";")
            if cond.strip() and not holds(cond, system, machine):
                continue
            name, version = spec.strip().split("==")
            fit = [w for w in wheels.get((name, version), []) if fits(w["url"].rsplit("/", 1)[-1], tags)]
            if fit:
                total += min(w.get("size", 0) for w in fit)
        wheels_mb = total / 1e6
        out[build] = {"download_mb": round((wheels_mb + OTHER_DOWNLOAD) / 50) * 50, "disk_mb": round((wheels_mb * unpacked + OTHER_DISK) / 100) * 100}
    print(json.dumps(out, indent=2))


def holds(cond: str, system: str, machine: str) -> bool:
    """A lock file marker, for one platform. Python's own marker reader isn't in the standard library, so the
    marker is turned into a Python expression: it only ever compares these few names."""
    names = {"sys_platform": system, "platform_machine": machine, "platform_system": {"darwin": "Darwin", "linux": "Linux"}[system], "python_full_version": "3.12.16", "python_version": "3.12", "implementation_name": "cpython", "platform_python_implementation": "CPython", "os_name": "posix"}
    try:
        return bool(eval(cond, {"__builtins__": {}}, names))  # noqa: S307 (our own lock file's markers)
    except Exception:  # noqa: BLE001 (a marker this can't read: count the package)
        return True


if __name__ == "__main__":
    main()
