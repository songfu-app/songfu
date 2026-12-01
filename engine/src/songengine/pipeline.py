"""What a job does: import a song from an audio file, find the beats of a song that exists, put its own beats back.

The models are behind `Steps`, so the tests (and a machine without the models) can run every path with stand-ins.
"""

from __future__ import annotations

import json
import shutil
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable

import numpy as np

from . import audio, beats, pack
from .jobs import Cancelled, Job, JobError

ORIGINAL_TIMELINE = "song_timeline.original.json"


@dataclass
class Steps:
    """The parts of a job that need FFmpeg or a model. Replace any of them in tests."""

    decode: Callable[[Path], np.ndarray] = audio.decode
    separate: Callable[..., tuple[dict[str, np.ndarray], dict[str, str]]] | None = None
    detect_beats: Callable[..., tuple[list[float], list[float]]] | None = None

    def separator(self):
        if self.separate is not None:
            return self.separate
        from .separate import separate

        return separate

    def beat_detector(self):
        if self.detect_beats is not None:
            return self.detect_beats
        return beats.detect


def models_installed() -> dict[str, bool]:
    import importlib.util

    return {name: importlib.util.find_spec(mod) is not None for name, mod in (("demucs", "demucs"), ("beat_this", "beat_this"))}


def _need(model: str, installed: dict[str, bool]) -> None:
    if not installed.get(model, False):
        raise JobError(
            f"This engine was installed without its models ({model} is missing). "
            "Install them with: uv sync --extra models"
        )


def import_song(job: Job, source: Path, out_dir: Path, options: dict[str, Any], steps: Steps) -> dict[str, Any]:
    """An audio file -> a feedpak folder in `out_dir` with stems, a beat grid, a preview clip and one play-along
    part. Built under a hidden name and renamed at the end; a cancel or a failure leaves nothing behind."""
    source, out_dir = Path(source), Path(out_dir)
    if not source.is_file():
        raise JobError(f"{source.name} isn't there any more")
    want_stems = bool(options.get("stems", True))
    want_beats = bool(options.get("beats", True))
    title, artist = pack.names_from_file(source.stem)
    title = str(options.get("title") or title)
    artist = str(options.get("artist") or artist)
    dest = out_dir / f"{pack.safe_name(artist, title)}.feedpak"
    if dest.exists():
        if options.get("if_exists") != "copy":
            # (said in these words: the app offers Add as a copy when it reads "already")
            raise JobError(f"{dest.stem} is in your songs folder already")
        # a second copy beside the one that is there, which is never touched: "Title (2)"
        n = 2
        while (out_dir / f"{pack.safe_name(artist, f'{title} ({n})')}.feedpak").exists():
            n += 1
        title = f"{title} ({n})"
        dest = out_dir / f"{pack.safe_name(artist, title)}.feedpak"
    times: dict[str, float] = {}

    job.at("Reading the audio", 0.02)
    t = time.perf_counter()
    mix = steps.decode(source)
    times["decode_s"] = time.perf_counter() - t
    duration = mix.shape[1] / audio.SR

    stems: dict[str, np.ndarray] = {}
    separation: dict[str, str] | None = None
    if want_stems:
        if steps.separate is None:
            _need("demucs", models_installed())
        job.at("Separating the instruments", 0.05)
        t = time.perf_counter()
        stems, separation = steps.separator()(
            mix,
            str(options.get("stem_model") or "htdemucs_6s"),
            options.get("device"),
            lambda f: job.at(progress=0.05 + 0.65 * f),
        )
        times["separate_s"] = time.perf_counter() - t

    out_dir.mkdir(parents=True, exist_ok=True)
    part = out_dir / f".{dest.name}.part"
    shutil.rmtree(part, ignore_errors=True)
    try:
        (part / "stems").mkdir(parents=True)
        job.at("Writing the audio files", 0.72)
        t = time.perf_counter()
        files = [(part / "stems" / "full.ogg", mix), *((part / "stems" / f"{n}.ogg", a) for n, a in stems.items())]
        files.append((part / "preview.ogg", audio.preview_clip(mix)))
        audio.write_all(files)
        times["encode_s"] = time.perf_counter() - t

        timeline = None
        beat_info: dict[str, Any] | None = None
        if want_beats:
            if steps.detect_beats is None:
                _need("beat_this", models_installed())
            job.at("Finding the beats", 0.85)
            t = time.perf_counter()
            found, down = steps.beat_detector()(part / "stems" / "full.ogg", options.get("device"))
            down, per_bar = beats.steady_bars(found, down)
            timeline = beats.timeline(found, down)
            times["beats_s"] = time.perf_counter() - t
            beat_info = {"engine": "beat_this", "model": beats.MODEL, "beats": len(found), "bars": len(down), "beats_per_bar": per_bar}

        job.at("Finishing the song", 0.96)
        stem_list = [{"id": "full", "file": "stems/full.ogg", "default": not stems}]
        stem_list += [{"id": n, "file": f"stems/{n}.ogg", "name": n.capitalize(), "default": True} for n in stems]
        man = pack.manifest(title, artist, duration, stem_list)
        man["preview"] = "preview.ogg"
        if separation:
            man["stem_separation"] = separation
        if beat_info:
            man["beat_detection"] = {k: beat_info[k] for k in ("engine", "model")}
        pack.write_text_files(part, man, timeline)
        job.at(progress=0.99)  # (the last place a cancel is noticed: after this the song exists)
        part.rename(dest)
    except BaseException:
        shutil.rmtree(part, ignore_errors=True)
        raise
    job.at(message=f"Added {dest.stem}")
    return {
        "pack": str(dest),
        "title": title,
        "artist": artist or "Unknown Artist",
        "duration": round(duration, 3),
        "stems": list(stems),
        "beats": beat_info,
        "timings": {k: round(v, 2) for k, v in times.items()},
    }


def find_beats(job: Job, pack_path: Path, options: dict[str, Any], steps: Steps) -> dict[str, Any]:
    """Find the beats of a song that exists and write them into its pack as its timeline. A timeline the pack
    came with is kept beside the new one, so `restore_beats` can put it back. Beats inside the parts' own charts
    are never touched: with no timeline of its own, a pack goes back to those."""
    p = pack.Pack(Path(pack_path))
    if steps.detect_beats is None:
        _need("beat_this", models_installed())
    job.at("Reading the song", 0.05)
    rel = p.full_audio()
    with tempfile.TemporaryDirectory(prefix="songengine-beats-") as tmp:
        audio_file = p.extract(rel, Path(tmp)) if p.zipped else p.path / rel
        job.at("Finding the beats", 0.2)
        t = time.perf_counter()
        found, down = steps.beat_detector()(audio_file, options.get("device"))
        took = time.perf_counter() - t
    if len(found) < 8:
        raise JobError("No steady beat was found in this song, so its bars were left as they are")
    down, per_bar = beats.steady_bars(found, down)
    timeline = beats.timeline(found, down)
    job.at("Writing the beats into the song", 0.9)
    files = {"song_timeline.json": (json.dumps(timeline, indent=1) + "\n").encode()}
    had = p.manifest.get("song_timeline")
    already = isinstance(p.manifest.get("beat_detection"), dict) and "replaced" in p.manifest["beat_detection"]
    if already:
        # found again: the pack's own timeline was set aside the first time and stays where it is
        replaced = p.manifest["beat_detection"]["replaced"]
    elif isinstance(had, str) and had and p.has(had):
        files[ORIGINAL_TIMELINE] = p.read(had)
        replaced = ORIGINAL_TIMELINE
    else:
        replaced = None
    p.manifest["song_timeline"] = "song_timeline.json"
    p.manifest["beat_detection"] = {"engine": "beat_this", "model": beats.MODEL, "replaced": replaced}
    job.at(progress=0.95)
    p.update(files)
    job.at(message=f"Found {len(found)} beats in {len(down)} bars")
    return {
        "pack": str(p.path),
        "beats": len(found),
        "bars": len(down),
        "beats_per_bar": per_bar,
        "had_its_own": replaced is not None,
        "seconds": round(took, 2),
    }


def restore_beats(job: Job, pack_path: Path) -> dict[str, Any]:
    """Undo `find_beats`: the pack's own timeline back, or none (so the parts' own beats are used again)."""
    p = pack.Pack(Path(pack_path))
    info = p.manifest.get("beat_detection")
    if not (isinstance(info, dict) and "replaced" in info):
        raise JobError("This song's beats are its own: there is nothing to put back")
    job.at("Putting the song's own beats back", 0.5)
    replaced = info["replaced"]
    files: dict[str, bytes] = {}
    remove: tuple[str, ...] = ()
    if replaced and p.has(replaced):
        files["song_timeline.json"] = p.read(replaced)
        remove = (replaced,)
    else:
        p.manifest.pop("song_timeline", None)
        remove = ("song_timeline.json",)
    p.manifest.pop("beat_detection", None)
    p.update(files, remove)
    job.at(message="The song's own beats are back")
    return {"pack": str(p.path), "restored": bool(replaced)}


__all__ = ["Steps", "import_song", "find_beats", "restore_beats", "models_installed", "Cancelled"]
