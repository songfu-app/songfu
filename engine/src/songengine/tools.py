"""Where an installed engine keeps its own things, and where FFmpeg is.

An engine installed by `songengine setup` lives in one folder, its root:

    <root>/uv                   the uv that installs it (uv.exe on Windows)
    <root>/python/              the Python uv installed
    <root>/cache/               uv's cache
    <root>/bin/ffmpeg           the FFmpeg that comes with the engine, with its licence beside it
    <root>/engine-<version>/    this code, with its .venv
    <root>/models/              model files
    <root>/state/               a worker's pairing, and models the engine fetches itself
    <root>/installed.json       what is installed

An engine run from the source tree has no root: it uses the FFmpeg on the PATH and the usual cache folders, as
before. Standard library only: setup.py uses this before any package is installed.
"""

from __future__ import annotations

import json
import os
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent

# The environment variable that names the root (setup sets it for what it runs; an installed engine finds its root
# by itself, below), and the one that names another FFmpeg to use.
ROOT_VAR = "SONGENGINE_ROOT"
FFMPEG_VAR = "SONGENGINE_FFMPEG"
INSTALLED = "installed.json"


def exe(name: str) -> str:
    """A program's file name on this system."""
    return name + ".exe" if sys.platform == "win32" else name


def root(here: Path = HERE) -> Path | None:
    """The installed engine's folder: SONGENGINE_ROOT, else the folder two above this code's `src` when it holds
    installed.json. None for an engine run from the source tree."""
    named = os.environ.get(ROOT_VAR, "").strip()
    if named:
        return Path(named)
    try:
        above = here.parents[2]
    except IndexError:
        return None
    return above if (above / INSTALLED).is_file() else None


def folders(root_dir: Path) -> dict[str, str]:
    """The environment that keeps model files and a worker's state inside the root."""
    models = str(root_dir / "models")
    return {
        "TORCH_HOME": str(root_dir / "models" / "torch"),
        "HF_HOME": str(root_dir / "models" / "huggingface"),
        "XDG_CACHE_HOME": models,
        "SONGENGINE_HOME": str(root_dir / "state"),
        # (PyTorch on CUDA compiles kernels into ~/.triton/cache unless told where)
        "TRITON_CACHE_DIR": str(root_dir / "models" / "triton"),
    }


def adopt_root() -> Path | None:
    """Point this process's model and state folders into the root, unless the person set them. Call before a model
    library is imported. Returns the root, or None when there is none (nothing is changed then)."""
    r = root()
    if r is not None:
        for name, value in folders(r).items():
            os.environ.setdefault(name, value)
    return r


def ffmpeg() -> str | None:
    """The FFmpeg to run: the one SONGENGINE_FFMPEG names, else the one that came with this engine, else the one
    on the PATH. None when there is none."""
    named = os.environ.get(FFMPEG_VAR, "").strip()
    if named:
        return named if Path(named).is_file() else shutil.which(named)
    r = root()
    if r is not None:
        own = r / "bin" / exe("ffmpeg")
        if own.is_file():
            return str(own)
    return shutil.which("ffmpeg")


# What each part needs importable: an engine run from the source tree has no installed.json to say.
_PART_NEEDS = {"models": ("torch", "demucs", "beat_this"), "chords": ("lv_chordia",), "notes": ("basic_pitch",), "yourmt3": ("pytorch_lightning", "transformers"), "online": ("yt_dlp",)}


def installed() -> dict:
    """What this engine has, for /v1/health: its parts, which PyTorch and whether a graphics card is used, whether
    it has an FFmpeg, and its root. An installed engine reads installed.json; one run from the source tree looks at
    what can be imported (it doesn't import PyTorch to ask about a card: `gpu` is then "unknown")."""
    r = root()
    got: dict = {}
    if r is not None:
        try:
            got = json.loads((r / INSTALLED).read_text())
        except (OSError, ValueError):
            got = {}
    if got.get("parts") is not None:
        torch = got.get("torch") or {}
        return {"root": str(r), "parts": list(got["parts"]), "torch": {"build": torch.get("choice") or "default", "version": torch.get("version"), "gpu": torch.get("gpu")}, "ffmpeg": ffmpeg() is not None}
    import importlib.metadata
    import importlib.util

    def has(module: str) -> bool:
        try:
            return importlib.util.find_spec(module) is not None
        except (ImportError, ValueError):
            return False

    try:
        version: str | None = importlib.metadata.version("torch")
    except importlib.metadata.PackageNotFoundError:
        version = None
    build = "default" if version is None else "cuda" if "+cu" in version else "cpu" if "+cpu" in version else "default"
    return {
        "root": None,
        "parts": [part for part, needs in _PART_NEEDS.items() if all(has(m) for m in needs)],
        "torch": {"build": build, "version": version, "gpu": "unknown" if version else None},
        "ffmpeg": ffmpeg() is not None,
    }
