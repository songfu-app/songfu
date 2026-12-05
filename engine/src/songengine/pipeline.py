"""What a job does: import a song from an audio file, find the beats or the chords of a song that exists, put its
own beats back.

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

from . import audio, beats, chords, metadata, models, pack
from .jobs import Cancelled, Job, JobError

ORIGINAL_TIMELINE = "song_timeline.original.json"


@dataclass
class Steps:
    """The parts of a job that need FFmpeg or a model. Replace any of them in tests."""

    decode: Callable[[Path], np.ndarray] = audio.decode
    separate: Callable[..., tuple[dict[str, np.ndarray], dict[str, str]]] | None = None
    detect_beats: Callable[..., tuple[list[float], list[float]]] | None = None
    # yt-dlp, for the online search and download (None: the real one)
    search: Callable[[str, dict], dict] | None = None
    fetch: Callable[[str, dict], dict] | None = None
    # a notes model: (mono audio, sample rate, stem) -> notes (None: the model the job chose)
    notes: Callable[..., list] | None = None
    # a chord recogniser: audio file -> [{start_time, end_time, chord}] (None: lv-chordia)
    detect_chords: Callable[[Path], list] | None = None

    def separator(self):
        if self.separate is not None:
            return self.separate
        from .separate import separate

        return separate

    def beat_detector(self):
        if self.detect_beats is not None:
            return self.detect_beats
        return beats.detect

    def chord_detector(self):
        if self.detect_chords is not None:
            return self.detect_chords
        return chords.detect


def models_installed() -> dict[str, bool]:
    import importlib.util

    return {
        name: importlib.util.find_spec(mod) is not None
        for name, mod in (("demucs", "demucs"), ("beat_this", "beat_this"), ("basic_pitch", "basic_pitch"))
    } | {"yourmt3": _yourmt3_installed(), "muscriptor_server": True, "lv_chordia": chords.installed()}


def _yourmt3_installed() -> bool:
    from . import yourmt3

    return yourmt3.installed()


def _need(model: str, installed: dict[str, bool]) -> None:
    if not installed.get(model, False):
        raise JobError(
            f"This engine was installed without its models ({model} is missing). "
            "Install them with: uv sync --extra models"
        )


CHORDS_EXTRA = "uv sync --extra models --extra notes --extra chords"


def _chords_wanted(options: dict[str, Any], steps: Steps) -> tuple[bool, str | None]:
    """(find the chords?, why not). A job that doesn't say gets them when the chord model is installed; one that
    asks for them by name without it fails, with the command that installs it."""
    asked = options.get("chords")
    if asked is False:
        return False, "not asked for"
    if steps.detect_chords is not None or chords.installed():
        return True, None
    if asked is True:
        raise JobError(f"This engine was installed without its chord model (lv-chordia). Install it with: {CHORDS_EXTRA}")
    return False, f"the chord model isn't installed ({CHORDS_EXTRA})"


def _chord_info(model: dict[str, Any]) -> dict[str, Any]:
    used = models.used(model)
    return {"engine": chords.ENGINE, "model": chords.MODEL, "version": chords.version(), "licence": used["licence"], "commercial_use": used["commercial_use"]}


def import_song(job: Job, source: Path, out_dir: Path, options: dict[str, Any], steps: Steps) -> dict[str, Any]:
    """An audio file -> a feedpak folder in `out_dir` with stems, a beat grid, a preview clip and one play-along
    part. Built under a hidden name and renamed at the end; a cancel or a failure leaves nothing behind."""
    source, out_dir = Path(source), Path(out_dir)
    if not source.is_file():
        raise JobError(f"{source.name} isn't there any more")
    want_stems = bool(options.get("stems", True))
    want_beats = bool(options.get("beats", True))
    # the models, chosen before any work: one the engine doesn't have, or one not agreed to, fails the job at once
    agreed = options.get("noncommercial_ok")
    stem_model = models.choose("stems", options.get("stem_model"), agreed) if want_stems else None
    beat_model = models.choose("beats", options.get("beat_model"), agreed) if want_beats else None
    want_chords, no_chords = _chords_wanted(options, steps)
    chord_model = models.choose("chords", options.get("chord_model"), agreed) if want_chords else None
    # what the song is called: the file's own tags, its name for what they leave out, and anything the caller gave
    given = {k: options[k] for k in ("title", "artist", "album") if options.get(k)}
    looked_up = options.get("lookup") if isinstance(options.get("lookup"), dict) else None
    values, sources, picture = metadata.describe(source, given, lookup=looked_up)
    title, artist = str(values.get("title") or "Untitled"), str(values.get("artist") or "")
    # (tag text reaches a path only through safe_name)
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
        values["title"] = title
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
            stem_model["id"],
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
            beat_info = {"engine": "beat_this", **models.used(beat_model), "beats": len(found), "bars": len(down), "beats_per_bar": per_bar}

        harmony = None
        if want_chords:
            job.at("Finding the chords", 0.91)
            t = time.perf_counter()
            try:
                harmony = chords.harmony(steps.chord_detector()(part / "stems" / "full.ogg"))
            except Cancelled:
                raise
            except Exception as e:  # the song is still made: chords are a draft beside it, never a reason to lose it
                if options.get("chords") is True:
                    raise JobError(f"The chords couldn't be found: {str(e)[:200]}")
                harmony, no_chords = None, f"the chord model failed: {str(e)[:200]}"
            times["chords_s"] = time.perf_counter() - t
            if harmony is not None and not any(e["root"] for e in harmony["events"]):
                harmony, no_chords = None, "no chords were heard in this song"

        job.at("Finishing the song", 0.96)
        stem_list = [{"id": "full", "file": "stems/full.ogg", "default": not stems}]
        stem_list += [{"id": n, "file": f"stems/{n}.ogg", "name": n.capitalize(), "default": True} for n in stems]
        man = pack.manifest(title, artist, duration, stem_list)
        metadata.apply(man, values, sources)
        cover = metadata.cover_jpeg(picture)
        if cover:
            (part / metadata.COVER_FILE).write_bytes(cover)
            man["cover"] = metadata.COVER_FILE
        # where a downloaded song came from (only an address on one of the sites the engine fetches from)
        came_from = options.get("source_url")
        if isinstance(came_from, str):
            from . import online

            if online.site_of(came_from):
                man["downloaded_from"] = came_from[:500]
        man["preview"] = "preview.ogg"
        if separation:
            man["stem_separation"] = {**separation, **models.used(stem_model)}
        if beat_info:
            man["beat_detection"] = {k: beat_info[k] for k in ("engine", "model", "licence", "commercial_use")}
        if harmony is not None:
            (part / chords.FILE).write_text(json.dumps(harmony, indent=1) + "\n")
            man["harmony"] = chords.FILE
            man["harmony_detection"] = _chord_info(chord_model)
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
        "artist": artist,
        "album": values.get("album", ""),
        "cover": bool(cover),
        "metadata_sources": {k: sources[k] for k in metadata.FIELDS if k in sources},
        "duration": round(duration, 3),
        "stems": list(stems),
        "stem_model": stem_model["id"] if stem_model else None,
        "beats": beat_info,
        "chords": {"events": len(harmony["events"])} if harmony is not None else None,
        "chords_left_out": None if harmony is not None else no_chords,
        "timings": {k: round(v, 2) for k, v in times.items()},
    }


def find_beats(job: Job, pack_path: Path, options: dict[str, Any], steps: Steps) -> dict[str, Any]:
    """Find the beats of a song that exists and write them into its pack as its timeline. A timeline the pack
    came with is kept beside the new one, so `restore_beats` can put it back. Beats inside the parts' own charts
    are never touched: with no timeline of its own, a pack goes back to those."""
    p = pack.Pack(Path(pack_path))
    beat_model = models.choose("beats", options.get("beat_model"), options.get("noncommercial_ok"))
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
    p.manifest["beat_detection"] = {"engine": "beat_this", **models.used(beat_model), "replaced": replaced}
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


def find_chords(job: Job, pack_path: Path, options: dict[str, Any], steps: Steps) -> dict[str, Any]:
    """Find the chords of a song that exists, from its whole mix, and write them into its pack as its harmony
    track. Its stems, beats and parts are left as they are. A track written from a chord chart is never replaced:
    those chords are somebody's own, and these are a draft."""
    p = pack.Pack(Path(pack_path))
    had = p.manifest.get("harmony")
    if isinstance(had, str) and had and p.has(had):
        try:
            source = json.loads(p.read(had)).get("source")
        except (ValueError, AttributeError):
            source = None
        if source == chords.FROM_CHART:
            raise JobError("This song's chords come from its chord chart, so they were left as they are. Remove the chart to find them from the recording.")
        if source != chords.FROM_AUDIO and not options.get("replace"):
            raise JobError("This song came with its own chords, so they were left as they are")
    model = models.choose("chords", options.get("chord_model"), options.get("noncommercial_ok"))
    if steps.detect_chords is None and not chords.installed():
        raise JobError(f"This engine was installed without its chord model (lv-chordia). Install it with: {CHORDS_EXTRA}")
    job.at("Reading the song", 0.05)
    rel = p.full_audio()
    with tempfile.TemporaryDirectory(prefix="songengine-chords-") as tmp:
        audio_file = p.extract(rel, Path(tmp)) if p.zipped else p.path / rel
        job.at("Finding the chords", 0.2)
        t = time.perf_counter()
        harmony = chords.harmony(steps.chord_detector()(audio_file))
        took = time.perf_counter() - t
    found = [e for e in harmony["events"] if e["root"]]
    if not found:
        raise JobError("No chords were heard in this song, so it was left as it is")
    job.at("Writing the chords into the song", 0.9)
    p.manifest["harmony"] = chords.FILE
    p.manifest["harmony_detection"] = _chord_info(model)
    remove = (had,) if isinstance(had, str) and had and had != chords.FILE and p.has(had) else ()
    p.update({chords.FILE: (json.dumps(harmony, indent=1) + "\n").encode()}, remove)
    job.at(message=f"Found {len(found)} chord changes")
    return {"pack": str(p.path), "events": len(harmony["events"]), "chords": len(found), "seconds": round(took, 2)}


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


def read_tags_into(job: Job, pack_path: Path, source: Path) -> dict[str, Any]:
    """Look at an audio file's tags again for a song that exists: its title, artist, album and the rest, and its
    cover. A stored value is replaced only by one from a source ranked at least as high, so what a person typed
    (and anything a pack came with from elsewhere) is kept. The pack's folder or file keeps its name."""
    p = pack.Pack(Path(pack_path))
    source = Path(source)
    if not source.is_file():
        raise JobError(f"{source.name} isn't there any more")
    job.at("Reading the file's tags", 0.2)
    values, sources = metadata.stored(p.manifest)
    before = dict(values)
    found, found_sources, picture = metadata.describe(source)
    for origin in ("filename", "tag"):
        metadata.merge(values, sources, {k: v for k, v in found.items() if found_sources.get(k) == origin}, origin)
    changed = sorted(k for k in metadata.FIELDS if values.get(k) != before.get(k))
    files: dict[str, bytes] = {}
    job.at("Writing them into the song", 0.7)
    cover = None if p.manifest.get("cover") else metadata.cover_jpeg(picture)
    if cover:
        files[metadata.COVER_FILE] = cover
        p.manifest["cover"] = metadata.COVER_FILE
    if changed or cover:
        metadata.apply(p.manifest, values, sources)
        p.update(files)
    what = ", ".join(changed) if changed else "nothing new"
    job.at(message=f"Read the tags: {what}{', and a cover' if cover else ''}")
    return {"pack": str(p.path), "changed": changed, "cover": bool(cover)}


__all__ = ["Steps", "import_song", "find_beats", "find_chords", "restore_beats", "read_tags_into", "models_installed", "Cancelled"]
