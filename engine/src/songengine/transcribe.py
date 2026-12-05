"""Writing the notes (new in this fork): a song's bass, guitar and piano stems turned into parts quickRS plays.

    transcribe(job, pack, options, steps)

Each stem is transcribed window by window (`WINDOW` seconds, `OVERLAP` more on each side), and each window's notes
are published on the job as they come (`Job.add_notes`), so the app can show them arriving: plan item 13's piano
roll. Then the notes are snapped to sixteenths of the song's beat grid and placed on strings and frets the way a
hand would play them (`place_line`), and written as parts beside the song's own:

    Bass (transcribed)                    bass stem, one note at a time, on a four-string bass
    Lead (transcribed)                    guitar stem, up to six notes at once, on a guitar
    Piano RH / LH (transcribed)           piano stem, split into two hands where the music is

A stem that is near silence (the song has no such instrument: a separator always returns every stem) gets no part.
Parts written before by this step are replaced; the song's own parts are never touched.
"""

from __future__ import annotations

import bisect
import contextlib
import io
import json
import tempfile
from itertools import product
from pathlib import Path
from typing import Any, Callable

import numpy as np

from . import models, pack
from .jobs import Cancelled, Job, JobError

WINDOW = 10.0
OVERLAP = 1.0
GUITAR_OPEN = [40, 45, 50, 55, 59, 64]
BASS_OPEN = [28, 33, 38, 43]

# What each stem is listened to for: (lowest Hz, highest Hz, onset threshold, frame threshold, loudest-note floor).
# Chosen in Phase 0 on hand-made Rocksmith charts (spikes/engine/notes_to_parts.py).
LISTEN = {
    "bass": (30.0, 400.0, 0.5, 0.3, 0.25),
    "guitar": (75.0, 1400.0, 0.5, 0.3, 0.25),
    "piano": (30.0, 3000.0, 0.5, 0.3, 0.3),
}
STEMS = ("bass", "guitar", "piano")

Note = tuple[float, float, int, float]  # start, end, MIDI pitch, loudness 0..1


# -- the models ----------------------------------------------------------------------------------------------------

_BASIC_PITCH = None


def basic_pitch_notes(audio: np.ndarray, sr: int, stem: str) -> list[Note]:
    """Basic Pitch (Apache-2.0, run with ONNX Runtime) on mono audio."""
    global _BASIC_PITCH
    import warnings

    import soundfile as sf

    # (its resampler imports pkg_resources, which warns on every start: nothing for the person to do)
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        from basic_pitch import ICASSP_2022_MODEL_PATH
        from basic_pitch.inference import Model, predict

    if _BASIC_PITCH is None:
        _BASIC_PITCH = Model(ICASSP_2022_MODEL_PATH)
    lo, hi, onset, frame, floor = LISTEN.get(stem, LISTEN["guitar"])
    with tempfile.TemporaryDirectory(prefix="songengine-notes-") as tmp:
        wav = Path(tmp) / "window.wav"
        sf.write(str(wav), audio, sr)
        # (it prints a line for every file it reads: kept out of the worker's log)
        with contextlib.redirect_stdout(io.StringIO()):
            _, _, raw = predict(
                str(wav),
                _BASIC_PITCH,
                onset_threshold=onset,
                frame_threshold=frame,
                minimum_note_length=90.0,
                minimum_frequency=lo,
                maximum_frequency=hi,
            )
    return [(float(n[0]), float(n[1]), int(n[2]), float(n[3])) for n in raw if float(n[3]) >= floor]


def muscriptor_notes(url: str) -> Callable[..., list[Note]]:
    """A MuScriptor server at `url`, for the whole stem at once. Its POST /transcribe streams events while it works:
    how many of its pieces are done, each note as it is heard, then the finished MIDI. `progress(done, notes)` is
    called as they come (0..1, the notes so far), and `on_job(id)` with the server's own job id, which a cancel
    sends to /transcribe/{id}/cancel."""

    def run(
        audio: np.ndarray,
        sr: int,
        stem: str,
        progress: Callable[[float, list[Note]], None] | None = None,
        on_job: Callable[[str], None] | None = None,
    ) -> list[Note]:
        import time
        import urllib.request
        import uuid

        import soundfile as sf

        buf = io.BytesIO()
        sf.write(buf, audio, sr, format="FLAC")
        boundary = uuid.uuid4().hex
        body = (
            f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{stem}.flac\"\r\n"
            "Content-Type: audio/flac\r\n\r\n"
        ).encode() + buf.getvalue() + (
            f"\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"detect_tempo\"\r\n\r\nfalse\r\n--{boundary}--\r\n"
        ).encode()
        for _ in range(120):  # the server takes one job at a time and answers 503 while busy
            req = urllib.request.Request(
                url.rstrip("/") + "/transcribe",
                data=body,
                method="POST",
                headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
            )
            try:
                # (the timeout is for each read: the server sends something every few seconds while it works)
                r = urllib.request.urlopen(req, timeout=600)
            except urllib.error.HTTPError as e:
                if e.code != 503:
                    raise JobError(f"The MuScriptor server refused the {stem} ({e.code})") from e
                time.sleep(30)
                continue
            except OSError as e:
                raise JobError(f"The MuScriptor server at {url} didn't answer ({e})") from e
            with r:
                jid = r.headers.get("x-job-id")
                if jid and on_job:
                    on_job(jid)
                try:
                    return muscriptor_stream(r, stem, progress)
                except OSError as e:
                    raise JobError(f"The MuScriptor server stopped answering while it wrote the {stem} ({e})") from e
        raise JobError("The MuScriptor server stayed busy for an hour")

    run.url = url  # type: ignore[attr-defined]
    return run


def muscriptor_stream(lines: Any, stem: str, progress: Callable[[float, list[Note]], None] | None = None) -> list[Note]:
    """Read a MuScriptor /transcribe event stream ("data: {...}" lines) to its finished MIDI's notes, telling
    `progress` how far it is (at most twice a second) and which notes it has heard so far."""
    import base64
    import time

    starts: dict[Any, tuple[float, int]] = {}
    heard: list[Note] = []
    done = 0.0
    told = 0.0
    for raw in lines:
        line = (raw.decode("utf-8", "replace") if isinstance(raw, bytes) else raw).strip()
        if not line.startswith("data:"):
            continue
        try:
            e = json.loads(line[5:])
        except ValueError:
            continue
        kind = e.get("type")
        if kind == "progress":
            total = e.get("total") or 0
            if total:
                done = max(done, min(1.0, float(e.get("completed") or 0) / float(total)))
        elif kind == "start":
            starts[e.get("index")] = (float(e.get("start_time") or 0.0), int(e.get("pitch") or 0))
        elif kind == "end":
            began = starts.pop(e.get("start_event_index"), None)
            if began is not None:
                heard.append((began[0], float(e.get("end_time") or began[0]), began[1], 0.8))
        elif kind == "transcription_complete":
            data = str(e.get("data") or "")
            return midi_notes(base64.b64decode(data + "=" * (-len(data) % 4)))
        elif kind in ("error", "failed", "cancelled"):
            why = e.get("message") or e.get("detail") or e.get("error") or kind
            raise JobError(f"The MuScriptor server couldn't write the {stem}'s notes ({why})")
        else:
            continue
        now = time.monotonic()
        if progress and (kind == "progress" or now - told >= 0.5):
            told = now
            progress(done, list(heard))
    raise JobError(f"The MuScriptor server stopped before it finished the {stem}")


def midi_notes(data: bytes) -> list[Note]:
    """The notes of a Standard MIDI File, every track, drums left out."""
    import io

    import pretty_midi

    pm = pretty_midi.PrettyMIDI(io.BytesIO(data))
    out: list[Note] = []
    for inst in pm.instruments:
        if inst.is_drum:
            continue
        out += [(float(n.start), float(n.end), int(n.pitch), n.velocity / 127.0) for n in inst.notes]
    return sorted(out)


# -- window by window ------------------------------------------------------------------------------------------------


def windows(seconds: float, window: float = WINDOW, overlap: float = OVERLAP) -> list[tuple[float, float, float, float]]:
    """(listen from, listen to, keep from, keep to) for each window: each listens `overlap` past its edges and keeps
    the notes that start in its own span, so a note is kept once, from the window it started in."""
    out = []
    t = 0.0
    while t < seconds:
        end = min(t + window, seconds)
        out.append((max(0.0, t - overlap), min(seconds, end + overlap), t, end if end < seconds else float("inf")))
        t = end
    return out


def present(stem: np.ndarray, mix: np.ndarray | None, sr: int, within_db: float = 20.0, share: float = 0.05) -> bool:
    """Is the instrument in the song at all? True when its stem comes within `within_db` of the whole song's level
    for at least `share` of the song, half a second at a time. (Phase 0: a stem of an instrument the song lacks sat 38
    dB or more under the song.)"""

    def levels(y: np.ndarray) -> np.ndarray:
        n = int(sr * 0.5)
        k = len(y) // n
        return np.sqrt((y[: k * n].reshape(k, n) ** 2).mean(axis=1) + 1e-12)

    if mix is None:
        return bool(np.sqrt((stem**2).mean()) > 1e-3)
    a, b = levels(mix), levels(stem)
    k = min(len(a), len(b))
    return bool(k) and float(np.mean(20 * np.log10(a[:k] / b[:k]) < within_db)) >= share


# -- notes into parts ------------------------------------------------------------------------------------------------


def grid_from_beats(beats: list[float], per_beat: int = 4) -> list[float]:
    g: list[float] = []
    for a, b in zip(beats, beats[1:]):
        g += [a + (b - a) * k / per_beat for k in range(per_beat)]
    return g + [beats[-1]] if beats else g


def snap(notes: list[Note], grid: list[float]) -> dict[int, dict[int, tuple[int, float]]]:
    """Notes onto the grid: {slot: {pitch: (slots long, loudness)}}; the louder of two in a slot is kept."""
    out: dict[int, dict[int, tuple[int, float]]] = {}
    if len(grid) < 2:
        return out
    for start, end, pitch, amp in notes:
        if start < grid[0] - 0.1 or start > grid[-1]:
            continue
        i = min(max(bisect.bisect_left(grid, start), 1), len(grid) - 1)
        i = i if abs(grid[i] - start) < abs(start - grid[i - 1]) else i - 1
        j = bisect.bisect_left(grid, end)
        j = j if j < len(grid) and abs(grid[j] - end) < abs(end - grid[j - 1]) else j - 1
        cur = out.setdefault(i, {})
        if pitch not in cur or cur[pitch][1] < amp:
            cur[pitch] = (max(1, j - i), amp)
    return out


def top_line(slots: dict) -> dict:
    """The loudest note of each slot (the highest when two are as loud): a line one note at a time."""
    return {i: dict([max(v.items(), key=lambda kv: (kv[1][1], kv[0]))]) for i, v in slots.items()}


def split_hands(slots: dict, grid: list[float], per_bar: int = 16) -> tuple[dict, dict]:
    """A piano's notes into right and left hand at a point that moves with the music: in each bar, the middle of
    the notes played there, kept between F3 and G4 (53..67)."""
    rh: dict = {}
    lh: dict = {}
    by_bar: dict[int, list[int]] = {}
    for i, v in slots.items():
        by_bar.setdefault(i // per_bar, []).extend(v.keys())
    for i, v in slots.items():
        ps = sorted(by_bar[i // per_bar])
        split = min(67, max(53, ps[len(ps) // 2])) if ps else 60
        for p, x in v.items():
            (rh if p >= split else lh).setdefault(i, {})[p] = x
    return rh, lh


MAX_FRET = 22
SPAN = 4
# Per instrument, chosen on the charts of 83 bass parts and 70 lead guitar parts in Phase 0 (eval_tab_placement.py):
# bass uses open strings sparingly and moves freely; guitar stays put, low on the neck.
BASS = {"low": 0.0, "open_cost": 1.5, "move": 0.5}
GUITAR = {"low": 0.1, "open_cost": 0.5, "move": 2.0}


def _fingerings(pitches: list[int], opens: list[int]) -> list[tuple[tuple[int, int, int], ...]]:
    per_note = [[(p, s, p - o) for s, o in enumerate(opens) if 0 <= p - o <= MAX_FRET] for p in pitches]
    per_note = [c for c in per_note if c]
    out = [combo for combo in product(*per_note) if len({s for _, s, _ in combo}) == len(combo)]
    if not out and per_note:  # too many notes for the strings: keep the top ones that fit
        return _fingerings(pitches[1:], opens) if len(pitches) > 1 else []
    return out[:200]


def _shape_cost(combo, low: float, open_cost: float) -> tuple[float, float]:
    frets = [f for _, _, f in combo if f > 0]
    opens_used = len(combo) - len(frets)
    if not frets:
        return open_cost * opens_used, -1.0
    lo, hi = min(frets), max(frets)
    return low * lo + 0.15 * max(0, hi - 12) + 3.0 * max(0, hi - lo - SPAN) + open_cost * opens_used, float(lo)


def place_line(events: list[tuple[float, int]], opens: list[int], *, low: float = 0.0, open_cost: float = 0.0,
               move: float = 1.0) -> list[tuple[float, int, int, int]]:
    """(time, pitch) pairs onto strings: (time, string, fret, pitch) for each note that fits. Every moment gets a few
    ways to finger it, and the sequence with the least hand movement and stretch is picked (dynamic programming)."""
    moments: list[tuple[float, list[int]]] = []
    for t, p in sorted(events):
        if moments and t - moments[-1][0] <= 0.01:
            if p not in moments[-1][1]:
                moments[-1][1].append(p)
        else:
            moments.append((t, [p]))
    steps = []
    for t, pitches in moments:
        options = _fingerings(sorted(pitches, reverse=True)[: len(opens)], opens)
        if options:
            steps.append((t, [(c, *_shape_cost(c, low, open_cost)) for c in options]))
    if not steps:
        return []
    prev_cost = [c for _, c, _ in steps[0][1]]
    prev_pos = [pos if pos >= 0 else 3.0 for _, _, pos in steps[0][1]]
    backs = []
    for k in range(1, len(steps)):
        gap = steps[k][0] - steps[k - 1][0]
        ease = 1.0 if gap < 0.5 else 0.5 if gap < 2.0 else 0.15  # a pause gives time to move
        cost, pos, back = [], [], []
        for _combo, shape, where in steps[k][1]:
            best, arg = float("inf"), 0
            for j, pc in enumerate(prev_cost):
                target = prev_pos[j] if where < 0 else where
                c = pc + move * ease * abs(target - prev_pos[j])
                if c < best:
                    best, arg = c, j
            cost.append(best + shape)
            pos.append(prev_pos[arg] if where < 0 else where)
            back.append(arg)
        prev_cost, prev_pos = cost, pos
        backs.append(back)
    j = min(range(len(prev_cost)), key=lambda i: prev_cost[i])
    picks = [j]
    for back in reversed(backs):
        j = back[j]
        picks.append(j)
    picks.reverse()
    out = []
    for (t, options), j in zip(steps, picks):
        out += [(t, s, f, p) for p, s, f in options[j][0]]
    return out


def chart(name: str, slots: dict, grid: list[float], opens: list[int], max_notes: int, settings: dict) -> dict:
    """A part's chart (the feedpak arrangement form): its notes placed on `opens`."""
    events = []
    length: dict[tuple[float, int], float] = {}
    for i in sorted(slots):
        picks = sorted(slots[i].items(), key=lambda kv: -kv[1][1])[:max_notes]
        for p, (slots_long, _) in picks:
            t = round(grid[i], 3)
            events.append((t, p))
            length[(t, p)] = grid[min(i + slots_long, len(grid) - 1)] - grid[i]
    notes = [
        {"t": t, "s": s, "f": f, "sus": round(max(length.get((t, p), 0.05), 0.05), 3)}
        for t, s, f, p in place_line(events, opens, **settings)
    ]
    return {
        "name": name,
        "tuning": [0] * len(opens),
        "capo": 0,
        "notes": notes,
        "chords": [],
        "anchors": [{"time": 0.0, "fret": 1, "width": 4}],
        "handshapes": [],
        "templates": [],
    }


def parts_from(notes: dict[str, list[Note]], grid: list[float]) -> list[tuple[str, str, str, dict]]:
    """(id, name, kind, chart) for each part the notes make: bass, lead guitar, the piano's two hands."""
    out = []
    if notes.get("bass"):
        sl = top_line(snap([n for n in notes["bass"] if 28 <= n[2] <= 62], grid))
        out.append(("bass_t", "Bass (transcribed)", "bass", chart("Bass (transcribed)", sl, grid, BASS_OPEN, 1, BASS)))
    if notes.get("guitar"):
        sl = snap([n for n in notes["guitar"] if 40 <= n[2] <= 83], grid)
        out.append(("lead_t", "Lead (transcribed)", "guitar", chart("Lead (transcribed)", sl, grid, GUITAR_OPEN, 6, GUITAR)))
    if notes.get("piano"):
        rh, lh = split_hands(snap([n for n in notes["piano"] if 28 <= n[2] <= 96], grid), grid)
        out.append(("pianorh_t", "Piano RH (transcribed)", "guitar", chart("Piano RH (transcribed)", rh, grid, GUITAR_OPEN, 4, GUITAR)))
        out.append(("pianolh_t", "Piano LH (transcribed)", "bass", chart("Piano LH (transcribed)", lh, grid, BASS_OPEN, 3, BASS)))
    return [p for p in out if p[3]["notes"]]


# -- the job ---------------------------------------------------------------------------------------------------------


def until_cancelled(job: Job, work: Callable[[], Any], every: float = 0.25, on_cancel: Callable[[], None] | None = None) -> Any:
    """`work()`'s answer, waited for on a thread of its own so that a cancel is noticed while it runs: the job then
    ends at once (`Cancelled`), `on_cancel` is told (to stop the work where it runs), and what `work` brings back
    later is dropped."""
    import threading

    done = threading.Event()
    out: dict[str, Any] = {}

    def go() -> None:
        try:
            out["value"] = work()
        except BaseException as e:  # (raised again on the job's own thread)
            out["error"] = e
        finally:
            done.set()

    def stop() -> None:
        if on_cancel:
            with contextlib.suppress(Exception):
                on_cancel()

    threading.Thread(target=go, name=f"wait-{job.id}", daemon=True).start()
    try:
        while not done.wait(every):
            job.at()  # (raises Cancelled)
    except Cancelled:
        stop()
        raise
    if "error" in out:
        if isinstance(out["error"], Cancelled):
            stop()
        raise out["error"]
    return out["value"]


class Tenths:
    """A log line each time a stem's notes are another tenth done: "the bass: 40%, 212 notes so far"."""

    def __init__(self, job: Job, stem: str) -> None:
        self.job, self.stem, self.last = job, stem, 0

    def __call__(self, done: float, notes: int) -> None:
        tenth = int(done * 10 + 1e-9)
        if 0 < tenth < 10 and tenth > self.last:
            self.last = tenth
            self.job.say(f"the {self.stem}: {tenth * 10}%, {notes} notes so far")


def whole_stem(job: Job, run: Callable[..., list[Note]], piece: np.ndarray, sr: int, stem: str, k: int, of: int) -> list[Note]:
    """A whole stem sent to a server (MuScriptor): one long wait, so the bar follows the server's own progress, the
    notes it hears show as they come, and a cancel ends the wait at once and stops the job on the server too."""
    step = f"Writing the {stem}'s notes"
    server_job: dict[str, str] = {}
    tell = Tenths(job, stem)

    def progress(done: float, heard: list[Note]) -> None:
        job.at(step, (k + done) / max(1, of) * 0.9 + 0.05)
        job.set_notes(stem, heard, min(done, 0.99))
        tell(done, len(heard))

    def started(jid: str) -> None:
        server_job["id"] = jid
        job.say(f"the {stem} went to MuScriptor ({len(piece) / sr:.0f} s of audio, its job {jid})")

    def cancel_there() -> None:
        url = getattr(run, "url", None)
        jid = server_job.get("id")
        if url and jid:
            import urllib.request

            req = urllib.request.Request(f"{url.rstrip('/')}/transcribe/{jid}/cancel", data=b"", method="POST")
            urllib.request.urlopen(req, timeout=10).close()

    def work() -> list[Note]:
        if getattr(run, "url", None):
            return run(piece, sr, stem, progress=progress, on_job=started)
        return run(piece, sr, stem)

    return until_cancelled(job, work, on_cancel=cancel_there)


def transcribe(job: Job, pack_path: Path, options: dict[str, Any], steps: Any) -> dict[str, Any]:
    p = pack.Pack(Path(pack_path))
    model = models.choose("notes", options.get("notes_model"), options.get("noncommercial_ok"))
    if model["id"] == "muscriptor":
        url = str(options.get("muscriptor_url") or "").strip()
        if not url:
            raise JobError("MuScriptor needs the address of a MuScriptor server: set it on the Models card")
        run = steps.notes or muscriptor_notes(url)
        whole = True
    elif model["id"] == "yourmt3":
        from . import yourmt3

        if steps.notes is None and not yourmt3.installed():
            raise JobError("This engine was installed without YourMT3+. Install it with: uv sync --extra yourmt3")
        # (window by window like Basic Pitch: it cuts what it hears into 2-second pieces itself)
        run = steps.notes or yourmt3.notes
        whole = False
    else:
        if steps.notes is None:
            import importlib.util

            if importlib.util.find_spec("basic_pitch") is None:
                raise JobError("This engine was installed without its notes model. Install it with: uv sync --extra notes")
        run = steps.notes or basic_pitch_notes
        whole = False
    # the beat grid the notes go on
    rel = p.manifest.get("song_timeline")
    if not isinstance(rel, str) or not p.has(rel):
        raise JobError("This song has no beats yet: find its beats first, then write its notes")
    timeline = json.loads(p.read(rel))
    beats = [float(b["time"]) for b in timeline.get("beats") or [] if isinstance(b, dict) and "time" in b]
    if len(beats) < 8:
        raise JobError("This song's beats are too few to write notes on")
    grid = grid_from_beats(beats)
    stems = {s.get("id"): s.get("file") for s in p.manifest.get("stems") or [] if isinstance(s, dict)}
    want = [s for s in STEMS if stems.get(s)]
    if not want:
        raise JobError("This song has no bass, guitar or piano stem to write notes from: make its stems first")
    job.at("Reading the stems", 0.02)
    sr = 44100
    mix = None
    with tempfile.TemporaryDirectory(prefix="songengine-transcribe-") as tmp:
        if stems.get("full"):
            f = p.extract(stems["full"], Path(tmp)) if p.zipped else p.path / stems["full"]
            mix = steps.decode(f).mean(axis=0)
        audio = {}
        for s in want:
            f = p.extract(stems[s], Path(tmp)) if p.zipped else p.path / stems[s]
            audio[s] = steps.decode(f).mean(axis=0)
    notes: dict[str, list[Note]] = {}
    absent = [s for s in want if not present(audio[s], mix, sr)]
    todo = [s for s in want if s not in absent]
    for k, s in enumerate(todo):
        y = audio[s]
        seconds = len(y) / sr
        spans = [(0.0, seconds, 0.0, float("inf"))] if whole else windows(seconds)
        got: list[Note] = []
        tell = Tenths(job, s)
        for w, (a, b, keep_a, keep_b) in enumerate(spans):
            job.at(f"Writing the {s}'s notes", (k + w / len(spans)) / max(1, len(todo)) * 0.9 + 0.05)
            piece = y[int(a * sr) : int(b * sr)]
            if whole:
                found = whole_stem(job, run, piece, sr, s, k, len(todo))
            else:
                found = run(piece, sr, s)
            mine = sorted((st + a, en + a, pitch, amp) for st, en, pitch, amp in found if keep_a <= st + a < keep_b)
            got += mine
            if whole:
                job.set_notes(s, mine, 1.0)  # (in place of the notes heard on the way)
            else:
                job.add_notes(s, mine, (w + 1) / len(spans))
                tell((w + 1) / len(spans), len(got))
        notes[s] = got
    job.at("Writing the parts", 0.96)
    made = parts_from(notes, grid)
    # the parts written before by this step go; the song's own stay
    old = [a for a in p.manifest.get("arrangements") or [] if isinstance(a, dict)]
    keep = [a for a in old if not a.get("transcribed")]
    gone = tuple(str(a.get("file")) for a in old if a.get("transcribed") and a.get("file"))
    files = {}
    rec = models.used(model)
    for pid, name, kind, ch in made:
        rel_file = f"arrangements/{pid}.json"
        files[rel_file] = json.dumps(ch).encode()
        keep.append({
            "id": pid,
            "name": name,
            "file": rel_file,
            "type": kind,
            "tuning": ch["tuning"],
            "capo": 0,
            "transcribed": {"engine": model["id"], **rec},
        })
    p.manifest["arrangements"] = keep
    p.update(files, remove=tuple(g for g in gone if g not in files))
    counts = {pid: len(ch["notes"]) for pid, _, _, ch in made}
    names = ", ".join(n for _, n, _, _ in made) or "no part"
    job.at(message=f"{model['name']} wrote {names}")
    found = {s: len(v) for s, v in notes.items()}
    return {"pack": str(p.path), "parts": counts, "notes": found, "absent": absent, "model": model["id"]}
