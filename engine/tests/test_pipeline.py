import json
import zipfile

import pytest
import yaml

from songengine import pack, pipeline
from songengine.jobs import JobStore


def wait(job, timeout=20.0):
    import time

    end = time.time() + timeout
    while job.state in ("queued", "running") and time.time() < end:
        time.sleep(0.01)
    return job


def test_an_audio_file_becomes_a_song_with_stems_beats_and_a_preview(tmp_path, steps):
    src = tmp_path / "Example Artist - A Song [dQw4w9WgXcQ].mp3"
    src.write_bytes(b"stand-in")
    out = tmp_path / "songs"
    job = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, src, out, {}, steps)))
    assert job.state == "done", job.message
    dest = out / "Example Artist - A Song.feedpak"
    assert job.result["pack"] == str(dest)
    man = yaml.safe_load((dest / "manifest.yaml").read_text())
    assert (man["title"], man["artist"]) == ("A Song", "Example Artist")
    assert man["duration"] == 4.0
    assert [s["id"] for s in man["stems"]] == ["full", "bass", "drums"]
    assert man["stems"][0]["default"] is False and man["stems"][1]["default"] is True
    assert [a["id"] for a in man["arrangements"]] == ["playalong"]
    for f in ("stems/full.ogg", "stems/bass.ogg", "stems/drums.ogg", "preview.ogg", "arrangements/playalong.json", "song_timeline.json"):
        assert (dest / f).stat().st_size > 0, f
    tl = json.loads((dest / "song_timeline.json").read_text())
    assert len(tl["beats"]) == 32 and tl["time_signatures"][0]["ts"] == [4, 4]
    assert man["stem_separation"]["model"] == "htdemucs_6s"
    assert job.progress == 1.0 and job.step == "Done"
    assert [f.name for f in out.iterdir()] == [dest.name], "nothing half-made is left"


def test_stems_and_beats_can_each_be_left_out(tmp_path, steps):
    src = tmp_path / "Plain.wav"
    src.write_bytes(b"x")
    job = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, src, tmp_path / "s", {"stems": False, "beats": False}, steps)))
    assert job.state == "done", job.message
    dest = tmp_path / "s" / "Unknown Artist - Plain.feedpak"
    man = yaml.safe_load((dest / "manifest.yaml").read_text())
    assert [s["id"] for s in man["stems"]] == ["full"] and man["stems"][0]["default"] is True
    assert "song_timeline" not in man and not (dest / "song_timeline.json").exists()


def test_a_song_that_is_there_already_is_not_made_again(tmp_path, steps):
    src = tmp_path / "A - B.mp3"
    src.write_bytes(b"x")
    store = JobStore()
    first = wait(store.submit("import", lambda j: pipeline.import_song(j, src, tmp_path / "s", {}, steps)))
    again = wait(store.submit("import", lambda j: pipeline.import_song(j, src, tmp_path / "s", {}, steps)))
    assert first.state == "done" and again.state == "failed"
    assert "already" in again.message
    # asked for a copy: a second song beside the first, which is untouched
    before = (tmp_path / "s" / "A - B.feedpak" / "manifest.yaml").read_bytes()
    for n in (2, 3):
        copy = wait(store.submit("import", lambda j: pipeline.import_song(j, src, tmp_path / "s", {"if_exists": "copy"}, steps)))
        assert copy.state == "done", copy.message
        assert copy.result["pack"].endswith(f"A - B ({n}).feedpak") and copy.result["title"] == f"B ({n})"
    assert (tmp_path / "s" / "A - B.feedpak" / "manifest.yaml").read_bytes() == before


def test_a_file_that_is_not_audio_fails_and_leaves_nothing(tmp_path, steps):
    src = tmp_path / "notes.txt"
    src.write_text("hello")
    job = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, src, tmp_path / "s", {}, steps)))
    assert job.state == "failed" and "couldn't be read as audio" in job.message
    assert not (tmp_path / "s").exists() or not list((tmp_path / "s").iterdir())


def test_a_cancelled_import_leaves_nothing(tmp_path, slow_steps):
    import time

    src = tmp_path / "A - Slow.mp3"
    src.write_bytes(b"x")
    store = JobStore()
    job = store.submit("import", lambda j: pipeline.import_song(j, src, tmp_path / "s", {}, slow_steps))
    while job.progress < 0.1 and job.state != "failed":
        time.sleep(0.01)
    store.cancel(job.id)
    wait(job)
    assert job.state == "cancelled"
    assert not (tmp_path / "s").exists() or not list((tmp_path / "s").iterdir())


def folder_pack(tmp_path, with_timeline: bool):
    p = tmp_path / "A - Song.feedpak"
    (p / "stems").mkdir(parents=True)
    (p / "stems" / "full.ogg").write_bytes(b"OggS")
    man = pack.manifest("Song", "A", 20.0, [{"id": "full", "file": "stems/full.ogg", "default": True}])
    pack.write_text_files(p, man, {"version": 1, "beats": [{"time": 1.0, "measure": 1}], "own": True} if with_timeline else None)
    return p


@pytest.mark.parametrize("zipped", [False, True])
@pytest.mark.parametrize("with_timeline", [False, True])
def test_beats_are_found_for_a_song_and_its_own_can_be_put_back(tmp_path, steps, zipped, with_timeline):
    p = folder_pack(tmp_path, with_timeline)
    if zipped:
        z = tmp_path / "song.feedpak"
        with zipfile.ZipFile(z, "w") as zf:
            for f in p.rglob("*"):
                if f.is_file():
                    zf.write(f, f.relative_to(p).as_posix())
        p = z
    store = JobStore()
    job = wait(store.submit("beats", lambda j: pipeline.find_beats(j, p, {}, steps)))
    assert job.state == "done", job.message
    assert job.result["beats"] == 32 and job.result["bars"] == 8 and job.result["had_its_own"] is with_timeline
    after = pack.Pack(p)
    tl = json.loads(after.read("song_timeline.json"))
    assert len(tl["beats"]) == 32 and "own" not in tl
    assert after.manifest["song_timeline"] == "song_timeline.json"
    assert after.manifest["beat_detection"]["engine"] == "beat_this"
    assert after.has(pipeline.ORIGINAL_TIMELINE) is with_timeline

    # found a second time: the pack's own timeline is still the one kept
    wait(store.submit("beats", lambda j: pipeline.find_beats(j, p, {}, steps)))
    if with_timeline:
        assert json.loads(pack.Pack(p).read(pipeline.ORIGINAL_TIMELINE)).get("own") is True

    undo = wait(store.submit("beats_undo", lambda j: pipeline.restore_beats(j, p)))
    assert undo.state == "done", undo.message
    back = pack.Pack(p)
    assert "beat_detection" not in back.manifest
    assert not back.has(pipeline.ORIGINAL_TIMELINE)
    if with_timeline:
        assert json.loads(back.read("song_timeline.json")).get("own") is True
    else:
        assert "song_timeline" not in back.manifest and not back.has("song_timeline.json")
    # and there is nothing to undo twice
    twice = wait(store.submit("beats_undo", lambda j: pipeline.restore_beats(j, p)))
    assert twice.state == "failed" and "nothing to put back" in twice.message
