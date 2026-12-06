#!/usr/bin/env python3
"""Writes an FFmpeg build into the pins: its address, size and checksum for one platform.

    tools/engine/pin-ffmpeg.py PLATFORM FILE URL [--pins tools/engine/pins.json] [--version 9.1]

PLATFORM is macos-arm64, windows-x64, linux-x64 or linux-arm64; FILE is the built archive (ffmpeg-<version>-<platform>.tar.gz,
holding ffmpeg, LICENSE.md, COPYING.LGPLv2.1 and BUILD.txt); URL is where it is served from. Run once per platform
after the FFmpeg release is published, and commit pins.json. Standard library only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import tarfile
from pathlib import Path

PLATFORMS = ("macos-arm64", "windows-x64", "linux-x64", "linux-arm64")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("platform", choices=PLATFORMS)
    ap.add_argument("file", type=Path)
    ap.add_argument("url")
    ap.add_argument("--pins", type=Path, default=Path(__file__).with_name("pins.json"))
    ap.add_argument("--version", help="the FFmpeg version, when it changes")
    a = ap.parse_args()
    data = a.file.read_bytes()
    with tarfile.open(a.file) as t:
        names = {Path(n).name for n in t.getnames()}
    program = "ffmpeg.exe" if a.platform.startswith("windows") else "ffmpeg"
    lacks = [n for n in (program, "LICENSE.md", "BUILD.txt") if n not in names]
    if lacks:
        raise SystemExit(f"{a.file.name} lacks {', '.join(lacks)}: FFmpeg goes out with its licence and how it was built")
    pins = json.loads(a.pins.read_text())
    ffmpeg = pins.setdefault("ffmpeg", {})
    if a.version:
        ffmpeg["version"] = a.version
    ffmpeg.setdefault("platforms", {})[a.platform] = {"url": a.url, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
    a.pins.write_text(json.dumps(pins, indent=2) + "\n")
    print(f"{a.platform}: {a.url} ({len(data)} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
