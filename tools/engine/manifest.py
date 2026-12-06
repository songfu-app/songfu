#!/usr/bin/env python3
"""Writes engine-manifest.json for a release: what `songengine setup`, the app and the install scripts fetch.

    tools/engine/manifest.py PACK BASE_URL > engine-manifest.json
    tools/engine/manifest.py PACK BASE_URL --text > engine-manifest.txt

PACK is the file make-pack.sh made; BASE_URL is where the release's files are served from (the pack's address is
BASE_URL/<its name>). --text writes the same as lines a shell script can read without a JSON reader (install.sh):
"<what> <platform or -> <sha256> <size> <address>", after "version" and "build" lines. uv and FFmpeg are not built per release: their addresses and checksums are pinned in
tools/engine/pins.json and copied in. Standard library only.
"""

from __future__ import annotations

import hashlib
import io
import json
import sys
import tarfile
from pathlib import Path

HERE = Path(__file__).resolve().parent


def manifest(pack: Path, base_url: str, pins: dict) -> dict:
    data = pack.read_bytes()
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        top = tar.getnames()[0].split("/")[0]
        init = tar.extractfile(f"{top}/src/songengine/__init__.py").read().decode()
        build = tar.extractfile(f"{top}/src/songengine/BUILD").read().decode().strip()
    version = next(line.split("=", 1)[1].strip().strip('"') for line in init.splitlines() if line.startswith("__version__"))
    platforms = {}
    for key, uv in pins["uv"]["platforms"].items():
        entry = {"uv": {"version": pins["uv"]["version"], **uv}}
        ffmpeg = pins["ffmpeg"]["platforms"].get(key)
        if ffmpeg is None:  # (no FFmpeg of ours for it: the engine can't be installed there)
            continue
        entry["ffmpeg"] = {k: pins["ffmpeg"][k] for k in ("version", "licence", "source_url")} | ffmpeg
        platforms[key] = entry
    return {
        "manifest": 1,
        "version": version,
        "build": build,
        "python": pins["python"],
        "pack": {"name": pack.name, "url": f"{base_url.rstrip('/')}/{pack.name}", "size": len(data), "sha256": hashlib.sha256(data).hexdigest()},
        "platforms": platforms,
        "sizes": pins["sizes"],
    }


def as_text(doc: dict) -> str:
    lines = [f"version {doc['version']}", f"build {doc['build'].split()[0] if doc['build'] else '-'}", f"python {doc['python']}"]
    lines.append("pack - {sha256} {size} {url}".format(**doc["pack"]))
    for key, entry in sorted(doc["platforms"].items()):
        for what in ("uv", "ffmpeg"):
            lines.append(f"{what} {key} {entry[what]['sha256']} {entry[what]['size']} {entry[what]['url']}")
    return "\n".join(lines) + "\n"


def main(argv: list[str]) -> int:
    text = "--text" in argv
    argv = [a for a in argv if a != "--text"]
    pins_file = HERE / "pins.json"
    if "--pins" in argv:  # (another pins file: a test, or a build of FFmpeg not yet released)
        i = argv.index("--pins")
        pins_file = Path(argv[i + 1])
        del argv[i : i + 2]
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    pins = json.loads(pins_file.read_text())
    doc = manifest(Path(argv[1]), argv[2], pins)
    sys.stdout.write(as_text(doc) if text else json.dumps(doc, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
