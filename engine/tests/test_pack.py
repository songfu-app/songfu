import zipfile

import pytest
import yaml

from songengine import pack
from songengine.jobs import JobError


def test_title_and_artist_come_from_the_files_name():
    n = pack.names_from_file
    assert n("Kevin MacLeod - Funkorama") == ("Funkorama", "Kevin MacLeod")
    assert n("Funkorama") == ("Funkorama", "")
    assert n("Some_Band_-_A_Song_Title [dQw4w9WgXcQ]") == ("A Song Title", "Some Band")
    assert n("03 - Blue in Green") == ("Blue in Green", "")
    assert n("03. Artist - Title") == ("Title", "Artist")
    assert n("Artist - Part One - Part Two") == ("Part One - Part Two", "Artist")
    assert n("Song [live]") == ("Song [live]", "")
    assert n("3 Doors Down - Kryptonite") == ("Kryptonite", "3 Doors Down")
    assert n("1999") == ("1999", "")


def test_a_pack_name_cannot_leave_its_folder():
    assert pack.safe_name("AC/DC", "Back: in Black?") == "AC-DC - Back - in Black"
    assert "/" not in pack.safe_name("../..", "../../etc/passwd")
    assert pack.safe_name("", "") == "Unknown Artist - Untitled"
    assert not pack.safe_name("..", "..").startswith(".")


def make_folder_pack(tmp_path, timeline=None):
    p = tmp_path / "Example Artist - Song.feedpak"
    (p / "stems").mkdir(parents=True)
    (p / "stems" / "full.ogg").write_bytes(b"OggS-not-really")
    man = pack.manifest("Song", "Example Artist", 12.0, [{"id": "full", "file": "stems/full.ogg", "default": True}])
    pack.write_text_files(p, man, timeline)
    return p


def test_a_folder_pack_and_a_zipped_pack_read_and_change_the_same_way(tmp_path):
    folder = make_folder_pack(tmp_path)
    zipped = tmp_path / "zipped.feedpak"
    with zipfile.ZipFile(zipped, "w") as z:
        for f in folder.rglob("*"):
            if f.is_file():
                z.write(f, f.relative_to(folder).as_posix())
    for path in (folder, zipped):
        p = pack.Pack(path)
        assert p.manifest["title"] == "Song"
        assert p.full_audio() == "stems/full.ogg"
        assert p.read("stems/full.ogg") == b"OggS-not-really"
        assert not p.has("song_timeline.json")
        p.manifest["song_timeline"] = "song_timeline.json"
        p.update({"song_timeline.json": b'{"version": 1}'})
        again = pack.Pack(path)
        assert again.read("song_timeline.json") == b'{"version": 1}'
        assert again.manifest["song_timeline"] == "song_timeline.json"
        assert again.read("stems/full.ogg") == b"OggS-not-really", "the audio is untouched"
        again.manifest.pop("song_timeline")
        again.update({}, remove=("song_timeline.json",))
        assert not pack.Pack(path).has("song_timeline.json")
    # nothing half-written is left beside either
    assert sorted(f.name for f in tmp_path.iterdir()) == ["Example Artist - Song.feedpak", "zipped.feedpak"]


def test_a_member_name_that_points_outside_the_pack_is_refused(tmp_path):
    p = pack.Pack(make_folder_pack(tmp_path))
    for bad in ("../outside.txt", "/etc/passwd", "a/../../b"):
        with pytest.raises(JobError):
            p.read(bad)
        with pytest.raises(JobError):
            p.update({bad: b"x"})
    assert not (tmp_path / "outside.txt").exists()


def test_what_is_not_a_pack_is_said_so(tmp_path):
    f = tmp_path / "notes.txt"
    f.write_text("hello")
    with pytest.raises(JobError, match="isn't a song package"):
        pack.Pack(f)
    empty = tmp_path / "empty.feedpak"
    empty.mkdir()
    with pytest.raises(JobError, match="no manifest"):
        pack.Pack(empty)


def test_the_manifest_has_one_play_along_part():
    man = pack.manifest("T", "", 3.0, [])
    assert [a["id"] for a in man["arrangements"]] == ["playalong"]
    # the format needs an artist: empty when nobody knows, never a made-up name
    assert man["artist"] == ""
    assert yaml.safe_load(yaml.safe_dump(man))["duration"] == 3.0
