"""Chords: lv-chordia (MIT) on the whole mix, written as a feedpak harmony track (`harmony.json`).

`to_event`, `events` and `harmony` need no model: they work on the recogniser's output, a list of
`{start_time, end_time, chord}` with chords in Harte's notation ("A:min7", "C:maj/3", "N" for no chord).
The track is a draft: Phase 0 measured it against charted songs, and it is reference data the app draws and never
scores against.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

FILE = "harmony.json"
# who wrote a harmony track: this engine from the audio, or the app from a chord chart (which is never replaced)
FROM_AUDIO = "audio"
FROM_CHART = "chord_chart"
ENGINE = "lv-chordia"
MODEL = "ismir2019-ensemble/full"
VOCAB = "full"

_NOTES = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"]
_PC = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}
_DEGREE = {"1": 0, "2": 2, "3": 4, "4": 5, "5": 7, "6": 9, "7": 11, "9": 14, "11": 17, "13": 21}
# Harte's quality words -> the feedpak chord-quality vocabulary the app draws. A word not here passes through with
# "min" read as "m": the vocabulary is open, and an unknown word is drawn as written.
_QUALITY = {
    "": "maj",
    "maj": "maj",
    "min": "m",
    "hdim7": "m7b5",
    "hdim": "m7b5",
    "minmaj7": "mmaj7",
    "maj6": "6",
    "min6": "m6",
    "sus4(b7)": "7sus4",
    "sus4(b7,9)": "9sus4",
    "1": "maj",  # (a root alone)
    "5": "5",
}


def _pitch_class(name: str) -> int:
    return (_PC[name[0]] + name.count("#") - name.count("b")) % 12


def _root(name: str) -> str | None:
    """A root as the app spells it: the recogniser's own name when it is a plain one ("Bb", "F#"), else the
    commonest name of that pitch ("Cb" -> "B"). None when it isn't a note name."""
    if not name or name[0] not in _PC or name[1:].strip("#b"):
        return None
    return name if len(name) <= 2 and name not in ("Cb", "Fb", "E#", "B#") else _NOTES[_pitch_class(name)]


def quality(word: str) -> str:
    if word in _QUALITY:
        return _QUALITY[word]
    out = word.replace("(", "").replace(")", "").replace(",", "")
    if out.startswith("minmaj"):
        out = "mmaj" + out[6:]
    elif out.startswith("min"):
        out = "m" + out[3:]
    return out or "maj"


def to_event(t: float, label: str) -> dict[str, Any]:
    """'A:min7/b3' at t -> {"t", "root": "A", "quality": "m7", "bass": "C"}. 'N', 'X' and anything that isn't a
    chord -> {"t", "root": None} (no chord)."""
    none = {"t": round(float(t), 3), "root": None}
    head, _, bass = str(label).strip().partition("/")
    name, _, word = head.partition(":")
    root = _root(name)
    if root is None:
        return none
    ev: dict[str, Any] = {"t": none["t"], "root": root, "quality": quality(word)}
    degree = bass.strip()
    if degree and degree.lstrip("b#") in _DEGREE:
        pc = (_pitch_class(name) + _DEGREE[degree.lstrip("b#")] - degree.count("b") + degree.count("#")) % 12
        if pc != _pitch_class(name):
            ev["bass"] = _NOTES[pc]
    return ev


def _same(a: dict[str, Any], b: dict[str, Any]) -> bool:
    return all(a.get(k) == b.get(k) for k in ("root", "quality", "bass"))


def events(raw: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """The recogniser's list as harmony events in time order: a chord said twice in a row is one event from the
    first time, and the track starts at the song's start (with no chord, when the first chord comes later)."""
    out: list[dict[str, Any]] = []
    for c in sorted(raw, key=lambda c: float(c["start_time"])):
        ev = to_event(c["start_time"], c["chord"])
        if out and _same(out[-1], ev):
            continue
        out.append(ev)
    if out and out[0]["t"] > 0.0:
        if out[0]["root"] is None:
            out[0]["t"] = 0.0
        else:
            out.insert(0, {"t": 0.0, "root": None})
    return out


def harmony(raw: list[dict[str, Any]]) -> dict[str, Any]:
    """A feedpak `harmony.json` from the recogniser's list, marked as found from the audio."""
    return {"version": 1, "source": FROM_AUDIO, "events": events(raw)}


def installed() -> bool:
    import importlib.util

    return importlib.util.find_spec("lv_chordia") is not None


def version() -> str:
    from importlib import metadata

    try:
        return metadata.version("lv-chordia")
    except metadata.PackageNotFoundError:
        return ""


def detect(audio_file: Path) -> list[dict[str, Any]]:
    """[{start_time, end_time, chord}] for an audio file. Needs the `chords` extra."""
    import contextlib
    import sys
    import warnings

    # (lv-chordia prints a line for each of its models: kept off the output a job's result is printed on)
    with warnings.catch_warnings(), contextlib.redirect_stdout(sys.stderr):
        warnings.simplefilter("ignore")
        import lv_chordia

        # (an absolute path: lv-chordia reads a relative one against its own folder)
        return list(lv_chordia.chord_recognition(str(Path(audio_file).resolve()), VOCAB))
