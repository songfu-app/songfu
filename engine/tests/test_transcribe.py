"""Writing the notes: a song's stems into parts, window by window, with notes published as they come."""

from __future__ import annotations

import json
from pathlib import Path

import numpy as np
import pytest
import yaml

from songengine import audio, pipeline, transcribe
from songengine.jobs import Job, JobError

SECONDS = 24.0


def song(tmp_path: Path, stems=("bass", "guitar", "piano", "drums"), beats=True, parts=()) -> Path:
    """A folder pack with silent placeholder stems (the stand-in decode gives each its sound), a beat grid at 120,
    and parts of its own."""
    p = tmp_path / "Song.feedpak"
    (p / "stems").mkdir(parents=True)
    for s in (*stems, "full"):
        (p / "stems" / f"{s}.ogg").write_bytes(b"stand-in")
    man = {
        "title": "Song",
        "artist": "Band",
        "duration": SECONDS,
        "stems": [{"id": s, "file": f"stems/{s}.ogg"} for s in (*stems, "full")],
        "arrangements": [{"id": a, "name": a.title(), "file": f"arrangements/{a}.json"} for a in parts],
    }
    if beats:
        timeline = {"beats": [{"time": round(0.5 * i, 3), "measure": i // 4 + 1 if i % 4 == 0 else -1} for i in range(48)]}
        (p / "song_timeline.json").write_text(json.dumps(timeline))
        man["song_timeline"] = "song_timeline.json"
    (p / "manifest.yaml").write_text(yaml.safe_dump(man))
    return p


def steps_for(quiet=()) -> pipeline.Steps:
    """Each stem a tone (the full mix their sum); `quiet` stems near silence. The notes model: a note on each beat."""

    def decode(path):
        t = np.arange(int(SECONDS * audio.SR)) / audio.SR
        name = Path(path).stem
        level = 0.0005 if name in quiet else 0.2
        w = (level * np.sin(2 * np.pi * 110 * t)).astype(np.float32)
        return np.stack([w, w])

    def notes(y, sr, stem):
        # a note on each half second of the window, at the stem's pitch (a chord of three on the piano)
        n = int(len(y) / sr / 0.5)
        pitch = {"bass": [40], "guitar": [57], "piano": [48, 64, 67]}[stem]
        return [(k * 0.5, k * 0.5 + 0.4, p, 0.8) for k in range(n) for p in pitch]

    return pipeline.Steps(decode=decode, notes=notes)


def test_windows_cover_the_song_once_each():
    w = transcribe.windows(25.0)
    assert [(a, b) for _, _, a, b in w] == [(0.0, 10.0), (10.0, 20.0), (20.0, float("inf"))]
    assert w[1][:2] == (9.0, 21.0)  # each listens a second past its edges


def test_a_songs_stems_become_parts_with_notes_published_as_they_come(tmp_path):
    p = song(tmp_path, parts=("lead",))
    (p / "arrangements").mkdir()
    (p / "arrangements" / "lead.json").write_text("{}")
    job = Job("j", "transcribe", {})
    seen = []
    orig = job.add_notes

    def add(stem, notes, done):
        orig(stem, notes, done)
        seen.append((stem, round(done, 2), len(job.notes[stem])))

    job.add_notes = add
    r = transcribe.transcribe(job, p, {}, steps_for())
    # three windows a stem, published in turn, growing
    assert [s[:2] for s in seen if s[0] == "bass"] == [("bass", 0.33), ("bass", 0.67), ("bass", 1.0)]
    bass = [s[2] for s in seen if s[0] == "bass"]
    assert bass == sorted(bass) and bass[-1] == 48  # a note each half second, each kept once
    assert job.public()["notes_done"] == {"bass": 1.0, "guitar": 1.0, "piano": 1.0}
    # the parts, beside the song's own
    man = yaml.safe_load((p / "manifest.yaml").read_text())
    ids = [a["id"] for a in man["arrangements"]]
    assert ids == ["lead", "bass_t", "lead_t", "pianorh_t", "pianolh_t"]
    assert all(a["transcribed"]["engine"] == "basic_pitch" for a in man["arrangements"][1:])
    assert r["parts"]["bass_t"] == 48 and r["model"] == "basic_pitch"
    # the bass on its strings: E2 (40) is the E string's 12th fret or the A string's 7th: placed, pitch kept
    bass_chart = json.loads((p / "arrangements" / "bass_t.json").read_text())
    for n in bass_chart["notes"]:
        assert transcribe.BASS_OPEN[n["s"]] + n["f"] == 40
    # the piano split: C3 in the left hand, E4 and G4 in the right
    rh = json.loads((p / "arrangements" / "pianorh_t.json").read_text())["notes"]
    lh = json.loads((p / "arrangements" / "pianolh_t.json").read_text())["notes"]
    assert {transcribe.GUITAR_OPEN[n["s"]] + n["f"] for n in rh} == {64, 67}
    assert {transcribe.BASS_OPEN[n["s"]] + n["f"] for n in lh} == {48}
    # again: the transcribed parts replaced, the song's own kept, nothing doubled
    transcribe.transcribe(Job("k", "transcribe", {}), p, {}, steps_for(quiet=("guitar",)))
    man = yaml.safe_load((p / "manifest.yaml").read_text())
    assert [a["id"] for a in man["arrangements"]] == ["lead", "bass_t", "pianorh_t", "pianolh_t"]
    assert not (p / "arrangements" / "lead_t.json").exists()
    assert (p / "arrangements" / "lead.json").exists()


def test_a_stem_the_song_lacks_gets_no_part(tmp_path):
    p = song(tmp_path)
    r = transcribe.transcribe(Job("j", "transcribe", {}), p, {}, steps_for(quiet=("piano",)))
    assert r["absent"] == ["piano"]
    assert "pianorh_t" not in r["parts"]


def test_what_stops_it_is_said(tmp_path):
    with pytest.raises(JobError, match="find its beats first"):
        transcribe.transcribe(Job("j", "transcribe", {}), song(tmp_path / "a", beats=False), {}, steps_for())
    with pytest.raises(JobError, match="no bass, guitar or piano stem"):
        transcribe.transcribe(Job("j", "transcribe", {}), song(tmp_path / "b", stems=("drums",)), {}, steps_for())
    # MuScriptor: only after its terms were agreed to, and with a server's address
    with pytest.raises(JobError, match="non-commercial"):
        transcribe.transcribe(Job("j", "transcribe", {}), song(tmp_path / "c"), {"notes_model": "muscriptor"}, steps_for())
    with pytest.raises(JobError, match="address"):
        transcribe.transcribe(
            Job("j", "transcribe", {}),
            song(tmp_path / "d"),
            {"notes_model": "muscriptor", "noncommercial_ok": ["muscriptor"]},
            steps_for(),
        )


def test_basic_pitch_hears_notes_of_known_pitch():
    """The real model, on synthesised notes: a bass line of four pitches, each found at its time."""
    pytest.importorskip("basic_pitch")
    sr = 44100
    line = [(0.5, 40), (1.5, 43), (2.5, 45), (3.5, 47)]  # E2 G2 A2 B2
    y = np.zeros(int(5.0 * sr), dtype=np.float32)
    for start, p in line:
        f = 440 * 2 ** ((p - 69) / 12)
        t = np.arange(int(0.8 * sr)) / sr
        tone_ = sum(np.sin(2 * np.pi * f * k * t) / k for k in (1, 2, 3)) * np.exp(-2.5 * t)
        i = int(start * sr)
        y[i : i + len(t)] += 0.3 * tone_.astype(np.float32)
    found = transcribe.basic_pitch_notes(y, sr, "bass")
    for start, p in line:
        assert any(abs(n[0] - start) < 0.05 and n[2] == p for n in found), f"{p} at {start}: {found}"


def test_yourmt3_is_a_choice_without_agreement_and_runs_window_by_window(tmp_path):
    p = song(tmp_path)
    job = Job("j", "transcribe", {})
    done = []
    orig = job.add_notes
    job.add_notes = lambda stem, notes, d: (orig(stem, notes, d), done.append((stem, round(d, 2))))
    r = transcribe.transcribe(job, p, {"notes_model": "yourmt3"}, steps_for())
    assert r["model"] == "yourmt3" and r["notes"]["bass"] == 48
    assert [d for s, d in done if s == "bass"] == [0.33, 0.67, 1.0]  # its notes published a window at a time
    man = yaml.safe_load((p / "manifest.yaml").read_text())
    rec = man["arrangements"][0]["transcribed"]
    assert (rec["engine"], rec["licence"], rec["commercial_use"]) == ("yourmt3", "Apache-2.0", True)


def test_yourmt3_keeps_every_note_but_drums_and_singing():
    from types import SimpleNamespace as N

    from songengine import yourmt3

    # on a stem it often names the instrument wrongly (a bass as strings), so the name doesn't decide what is kept
    found = [
        N(is_drum=False, program=33, onset=0.5, offset=0.9, pitch=40, velocity=1),  # a fingered bass
        N(is_drum=False, program=48, onset=1.0, offset=1.4, pitch=43, velocity=1),  # the bass, called strings
        N(is_drum=True, program=128, onset=0.5, offset=0.6, pitch=36, velocity=1),  # a kick
        N(is_drum=False, program=100, onset=2.0, offset=2.5, pitch=64, velocity=1),  # a voice's bleed
        N(is_drum=False, program=0, onset=3.0, offset=3.5, pitch=60, velocity=100),  # a piano, with loudness
        N(is_drum=False, program=33, onset=4.0, offset=4.0, pitch=41, velocity=1),  # no length
    ]
    assert yourmt3.kept(found) == [(0.5, 0.9, 40, 1.0), (1.0, 1.4, 43, 1.0), (3.0, 3.5, 60, 100 / 127)]


def test_yourmt3_not_installed_says_how(tmp_path, monkeypatch):
    from songengine import yourmt3

    monkeypatch.setattr(yourmt3, "installed", lambda: False)
    steps = steps_for()
    steps.notes = None
    with pytest.raises(JobError, match="uv sync --extra yourmt3"):
        transcribe.transcribe(Job("j", "transcribe", {}), song(tmp_path), {"notes_model": "yourmt3"}, steps)


def test_the_command_line_refuses_muscriptor_without_agreement(tmp_path, capsys):
    from songengine import cli

    p = song(tmp_path)
    assert cli.main(["transcribe", str(p), "--model", "muscriptor", "--muscriptor-url", "http://127.0.0.1:9"]) == 1
    assert "non-commercial" in capsys.readouterr().out
