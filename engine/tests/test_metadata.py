"""Tags, file names, the trust order and the cover. The fixtures are one second of silence each with made-up tags
(`fixtures/make_fixtures.sh` makes them again)."""

import shutil
import struct
from pathlib import Path

import pytest
import yaml

from songengine import metadata, pack, pipeline
from songengine.jobs import JobStore

FIX = Path(__file__).parent / "fixtures"
needs_ffmpeg = pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="FFmpeg makes the cover")


def wait(job, timeout=20.0):
    import time

    end = time.time() + timeout
    while job.state in ("queued", "running") and time.time() < end:
        time.sleep(0.01)
    return job


def jpeg_size(data: bytes) -> tuple[int, int]:
    """(width, height) of a JPEG, from its frame header."""
    i = 2
    while i < len(data):
        assert data[i] == 0xFF, "a JPEG marker"
        marker = data[i + 1]
        length = struct.unpack(">H", data[i + 2 : i + 4])[0]
        if 0xC0 <= marker <= 0xCF and marker not in (0xC4, 0xC8, 0xCC):
            h, w = struct.unpack(">HH", data[i + 5 : i + 9])
            return w, h
        i += 2 + length
    raise AssertionError("no frame header")


# -- the reader ---------------------------------------------------------------------------------------------------


def test_every_field_of_a_tagged_mp3_is_read():
    found = metadata.read_tags(FIX / "tagged.mp3")
    assert found.values == {
        "title": "Tagged Title",
        "artist": "Tagged Artist",
        "album": "Tagged Album",
        "album_artist": "Various Artists",
        "year": 2019,
        "track": 3,
        "disc": 1,
        "genres": ["Funk", "Soul"],
        "isrc": "USABC1900042",
    }
    assert found.picture == (FIX / "front.jpg").read_bytes()


@pytest.mark.parametrize(
    "name, expected",
    [
        ("tagged.m4a", {"title": "Tagged Title", "artist": "Tagged Artist", "album": "Tagged Album", "year": 2019, "track": 3, "genres": ["Funk"]}),
        # (a full date in the tag: the year is taken from it)
        ("tagged.flac", {"title": "Tagged Title", "artist": "Tagged Artist", "album": "Tagged Album", "year": 2019, "track": 3, "genres": ["Funk"], "isrc": "USABC1900042"}),
        ("tagged.ogg", {"title": "Tagged Title", "artist": "Tagged Artist", "album": "Tagged Album", "year": 2019, "track": 3}),
        ("tagged.opus", {"title": "Tagged Title", "artist": "Tagged Artist", "album": "Tagged Album", "year": 2019}),
        ("tagged.wav", {"title": "Tagged Title", "artist": "Tagged Artist", "album": "Tagged Album"}),
        ("tagged.aiff", {"title": "Tagged Title", "artist": "Tagged Artist", "album": "Tagged Album"}),
        # (an old ID3v1 tag pads its fields with spaces: trimmed)
        ("id3v1.mp3", {"title": "Old Title", "artist": "Old Artist", "album": "Old Album", "year": 1987}),
    ],
)
def test_each_kind_of_file_gives_its_tags(name, expected):
    found = metadata.read_tags(FIX / name)
    assert found.values == expected
    assert found.picture is None


def test_a_file_with_no_tags_or_a_broken_one_gives_nothing_and_never_raises(tmp_path):
    for name in ("untagged.mp3", "broken.flac", "not-audio.mp3"):
        assert metadata.read_tags(FIX / name).values == {}, name
    # not a kind of file tinytag knows, a file that isn't there, and a folder
    other = tmp_path / "notes.txt"
    other.write_text("hello")
    assert metadata.read_tags(other).values == {}
    assert metadata.read_tags(tmp_path / "gone.mp3").values == {}
    assert metadata.read_tags(tmp_path).values == {}


@needs_ffmpeg
def test_a_tag_block_cut_off_part_way_keeps_its_text_and_loses_its_picture():
    found = metadata.read_tags(FIX / "truncated.mp3")
    # the text frames came before the cut; the picture's bytes are whatever followed
    assert found.values["title"] == "Tagged Title"
    assert metadata.cover_jpeg(found.picture) is None


def test_the_front_cover_wins_over_another_picture():
    assert metadata.read_tags(FIX / "two-pictures.mp3").picture == (FIX / "front.jpg").read_bytes()


# -- cleaning -----------------------------------------------------------------------------------------------------


def test_values_are_cleaned_and_capped():
    assert metadata.clean_text("  A\tSong\x00 with\x07 bells \n") == "A Song with bells"
    assert len(metadata.clean_text("x" * 1000)) == 300
    assert metadata.clean_text(None) == ""
    assert [metadata.clean_year(y) for y in ("2019", "2019-05-17", "17.05.2019", "0000", "19", None, "3050")] == [2019, 2019, 2019, None, None, None, None]
    assert [metadata.clean_number(n) for n in ("3", "03", "3/12", "0", "", None, "x")] == [3, 3, 3, None, None, None, None]
    assert metadata.clean_genres(["Funk; Soul", "funk", "Rock/Pop", None, ""]) == ["Funk", "Soul", "Rock", "Pop"]
    assert len(metadata.clean_genres([";".join(f"g{i}" for i in range(50))])) == 20
    assert len(metadata.clean_genres(["x" * 500])[0]) == 100
    assert metadata.clean_isrc("us-abc-19-00042") == "USABC1900042"
    assert metadata.clean_isrc("USABC1900042") == "USABC1900042"
    assert metadata.clean_isrc("not an isrc") == "" and metadata.clean_isrc(None) == ""


# -- the file's name ----------------------------------------------------------------------------------------------


@pytest.mark.parametrize(
    "stem, title, artist, track",
    [
        # four real names, as a downloader wrote them (the third id has an underscore in it)
        ("Mark_Ronson_-_Uptown_Funk_Official_Video_ft._Bruno_Mars [OPf0YbXqDm0]", "Uptown Funk ft. Bruno Mars", "Mark Ronson", None),
        ("Superstition [ftdZ363R9kQ]", "Superstition", "", None),
        ("John_Coltrane_-_Giant_Steps_2020_Remaster_Official_Audio [KwIC6B_dvW4]", "Giant Steps", "John Coltrane", None),
        ("Led_Zeppelin_-_Black_Dog_Official_Audio [2KPEHohJMuw]", "Black Dog", "Led Zeppelin", None),
        # plain names
        ("Example Artist - A Song", "A Song", "Example Artist", None),
        ("A Song", "A Song", "", None),
        ("Example_Artist_-_A_Song", "A Song", "Example Artist", None),
        # a title with " - " in it: the first one divides artist from title
        ("Example Artist - Part One - The Beginning", "Part One - The Beginning", "Example Artist", None),
        # a leading track number
        ("03 - A Song", "A Song", "", 3),
        ("03. A Song", "A Song", "", 3),
        ("12 - Example Artist - A Song", "A Song", "Example Artist", 12),
        ("007. Example Artist - A Song", "A Song", "Example Artist", 7),
        # a band whose name starts with a number keeps it
        ("3 Doors Down - Kryptonite", "Kryptonite", "3 Doors Down", None),
        ("1999", "1999", "", None),
        # what video sites add, bare and in brackets
        ("Example Artist - A Song (Official Video)", "A Song", "Example Artist", None),
        ("Example Artist - A Song [Official Audio]", "A Song", "Example Artist", None),
        ("Example Artist - A Song (Official Music Video) [HD]", "A Song", "Example Artist", None),
        ("Example Artist - A Song (Remastered 2011)", "A Song", "Example Artist", None),
        ("Example Artist - A Song (2011 Remaster)", "A Song", "Example Artist", None),
        ("Example Artist - A Song (Lyric Video) [4K]", "A Song", "Example Artist", None),
        ("Example Artist - A Song Official Audio", "A Song", "Example Artist", None),
        ("Example Artist - A Song Remastered", "A Song", "Example Artist", None),
        ("Example Artist - A Song HD", "A Song", "Example Artist", None),
        # the same words where they are the song's own are kept
        ("Example Artist - HD Dreams", "HD Dreams", "Example Artist", None),
        ("Remaster", "Remaster", "", None),
        # brackets that say something about the song stay
        ("Example Artist - A Song (Live at the Hall)", "A Song (Live at the Hall)", "Example Artist", None),
        ("Example Artist - A Song (feat. Someone)", "A Song (feat. Someone)", "Example Artist", None),
        # words inside other words are left alone
        ("Example Artist - Shadows", "Shadows", "Example Artist", None),
        ("  Example Artist  -  A   Song  ", "A Song", "Example Artist", None),
    ],
)
def test_names_come_from_the_file_name(stem, title, artist, track):
    v = metadata.from_filename(stem).values
    assert (v.get("title"), v.get("artist", ""), v.get("track")) == (title, artist, track)


# -- the trust order ----------------------------------------------------------------------------------------------


@pytest.mark.parametrize("low, high", [(a, b) for i, a in enumerate(metadata.ORDER) for b in metadata.ORDER[i + 1 :]])
def test_a_more_trusted_source_replaces_a_less_trusted_one_and_not_the_other_way(low, high):
    values, sources = {}, {}
    metadata.merge(values, sources, {"title": "from low"}, low)
    metadata.merge(values, sources, {"title": "from high"}, high)
    assert (values["title"], sources["title"]) == ("from high", high)
    metadata.merge(values, sources, {"title": "low again"}, low)
    assert (values["title"], sources["title"]) == ("from high", high)


def test_the_same_source_again_replaces_and_an_empty_value_never_does():
    values, sources = {}, {}
    metadata.merge(values, sources, {"title": "first", "album": "Kept"}, "tag")
    metadata.merge(values, sources, {"title": "second", "album": "", "genres": []}, "tag")
    assert values == {"title": "second", "album": "Kept"}
    with pytest.raises(ValueError):
        metadata.merge(values, sources, {"title": "x"}, "a guess")


def test_a_value_with_no_recorded_source_is_kept():
    # a pack from somewhere else, or one edited by hand: its values are someone's own work
    values, sources = {"title": "Hand Written"}, {}
    metadata.merge(values, sources, {"title": "From A Tag", "album": "New"}, "tag")
    assert values == {"title": "Hand Written", "album": "New"}
    assert sources == {"album": "tag"}


def test_a_tag_beats_the_file_name_and_the_file_name_fills_what_tags_leave_out(tmp_path):
    # the tags say one thing, the file's name another: the tags win
    named = tmp_path / "07 - Someone Else - Another Name.mp3"
    shutil.copy(FIX / "tagged.mp3", named)
    values, sources, picture = metadata.describe(named)
    assert (values["title"], values["artist"], values["track"]) == ("Tagged Title", "Tagged Artist", 3)
    assert sources["title"] == sources["artist"] == sources["track"] == "tag"
    assert picture
    # no tags: everything from the name, and marked so
    plain = tmp_path / "07 - Example Artist - A Song.mp3"
    shutil.copy(FIX / "untagged.mp3", plain)
    values, sources, picture = metadata.describe(plain)
    assert values == {"title": "A Song", "artist": "Example Artist", "track": 7}
    assert set(sources.values()) == {"filename"} and picture is None
    # what the person gave beats both
    values, sources, _ = metadata.describe(named, {"title": "  My Own Title "})
    assert (values["title"], sources["title"], values["artist"], sources["artist"]) == ("My Own Title", "user", "Tagged Artist", "tag")


# -- the cover ----------------------------------------------------------------------------------------------------


@needs_ffmpeg
def test_a_cover_is_the_middle_square_at_600_by_600():
    for name in ("front.jpg", "wide.jpg"):
        cover = metadata.cover_jpeg((FIX / name).read_bytes())
        assert cover is not None and jpeg_size(cover) == (600, 600), name


def test_a_picture_that_is_too_large_or_not_a_picture_gives_no_cover(monkeypatch):
    assert metadata.cover_jpeg(None) is None and metadata.cover_jpeg(b"") is None
    assert metadata.cover_jpeg(b"this is not a picture at all" * 20) is None
    monkeypatch.setattr(metadata, "MAX_PICTURE", 100)
    assert metadata.cover_jpeg((FIX / "front.jpg").read_bytes()) is None
    # with no FFmpeg on the machine: no cover, and no error
    monkeypatch.setattr(metadata, "MAX_PICTURE", 20 * 1024 * 1024)
    monkeypatch.setattr(metadata.shutil, "which", lambda _name: None)
    assert metadata.cover_jpeg((FIX / "front.jpg").read_bytes()) is None


# -- in an import -------------------------------------------------------------------------------------------------


def imported(tmp_path, steps, fixture, name, options=None, out="songs"):
    src = tmp_path / "in" / name
    src.parent.mkdir(exist_ok=True)
    shutil.copy(FIX / fixture, src)
    job = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, src, tmp_path / out, options or {}, steps)))
    return job, src


@needs_ffmpeg
def test_an_import_takes_its_names_and_cover_from_the_tags(tmp_path, steps):
    job, _ = imported(tmp_path, steps, "tagged.mp3", "some download [dQw4w9WgXcQ].mp3")
    assert job.state == "done", job.message
    dest = tmp_path / "songs" / "Tagged Artist - Tagged Title.feedpak"
    assert job.result["pack"] == str(dest)
    man = yaml.safe_load((dest / "manifest.yaml").read_text())
    assert {k: man[k] for k in metadata.FIELDS} == {
        "title": "Tagged Title",
        "artist": "Tagged Artist",
        "album": "Tagged Album",
        "album_artist": "Various Artists",
        "year": 2019,
        "track": 3,
        "disc": 1,
        "genres": ["Funk", "Soul"],
        "isrc": "USABC1900042",
    }
    assert set(man["metadata_sources"].values()) == {"tag"}
    assert man["cover"] == "cover.jpg" and jpeg_size((dest / "cover.jpg").read_bytes()) == (600, 600)
    assert job.result["cover"] is True and job.result["album"] == "Tagged Album"


def test_an_untagged_file_is_named_from_its_file_name_with_no_made_up_artist(tmp_path, steps):
    job, _ = imported(tmp_path, steps, "untagged.mp3", "Superstition [ftdZ363R9kQ].mp3")
    assert job.state == "done", job.message
    # the folder keeps quickRS's own naming; the manifest says only what is known
    dest = tmp_path / "songs" / "Unknown Artist - Superstition.feedpak"
    man = yaml.safe_load((dest / "manifest.yaml").read_text())
    assert (man["title"], man["artist"]) == ("Superstition", "")
    assert man["metadata_sources"] == {"title": "filename"}
    assert "cover" not in man and not (dest / "cover.jpg").exists()
    assert "album" not in man and "year" not in man


def test_a_title_given_by_the_person_is_kept_over_the_tag(tmp_path, steps):
    job, _ = imported(tmp_path, steps, "tagged.mp3", "x.mp3", {"title": "My Own Title"})
    assert job.state == "done", job.message
    man = yaml.safe_load((tmp_path / "songs" / "Tagged Artist - My Own Title.feedpak" / "manifest.yaml").read_text())
    assert (man["title"], man["metadata_sources"]["title"], man["metadata_sources"]["artist"]) == ("My Own Title", "user", "tag")


@pytest.mark.parametrize(
    "title, artist",
    [
        ("../../outside", "x"),
        ("a/b\\c", "../.."),
        ("..", ".."),
        (".hidden", ""),
        ("CON", ""),
        ("with\x00control\x1fchars", "an\x7fartist"),
        ("/etc/passwd", "/"),
        ("x" * 600, "y" * 600),
    ],
)
def test_tag_text_cannot_take_the_song_out_of_its_folder(tmp_path, steps, title, artist):
    src = tmp_path / "in.mp3"
    shutil.copy(FIX / "untagged.mp3", src)
    out = tmp_path / "songs"
    job = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, src, out, {"title": title, "artist": artist}, steps)))
    assert job.state == "done", job.message
    made = Path(job.result["pack"])
    assert made.parent == out and made.is_dir()
    assert [p.name for p in out.iterdir()] == [made.name]
    assert not made.name.startswith(".") and len(made.name) <= 160
    assert all(ord(c) >= 0x20 and ord(c) != 0x7F for c in made.name)
    assert sorted(p.name for p in tmp_path.iterdir()) == ["in.mp3", "songs"], "nothing was written beside the songs folder"


def test_an_uploaded_file_gets_the_same_names_as_a_local_one(tmp_path, steps):
    """A worker reads the tags from the audio it was sent, so both ways of importing give one manifest."""
    from songengine.worker import Worker

    local, src = imported(tmp_path, steps, "tagged.flac", "Example Artist - Some Name.flac", out="local")
    assert local.state == "done", local.message
    w = Worker(tmp_path / "home", announce=lambda _m: None)
    with open(src, "rb") as f:
        uid = w.new_upload(src.name, f, src.stat().st_size)
    sent = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, w.audio_of(uid), w.out_dir(uid), {}, steps)))
    assert sent.state == "done", sent.message

    def man(job):
        m = yaml.safe_load((Path(job.result["pack"]) / "manifest.yaml").read_text())
        return {k: m.get(k) for k in (*metadata.FIELDS, "metadata_sources", "cover")}

    assert man(sent) == man(local)
    assert Path(sent.result["pack"]).name == Path(local.result["pack"]).name == "Tagged Artist - Tagged Title.feedpak"


def test_reading_tags_needs_no_network(tmp_path, steps, monkeypatch):
    import socket

    def refuse(*_a, **_k):
        raise AssertionError("the import tried to use the network")

    monkeypatch.setattr(socket, "socket", refuse)
    monkeypatch.setattr(socket, "create_connection", refuse)
    monkeypatch.setattr(socket, "getaddrinfo", refuse)
    job, _ = imported(tmp_path, steps, "tagged.flac", "x.flac")
    assert job.state == "done", job.message
    assert yaml.safe_load((Path(job.result["pack"]) / "manifest.yaml").read_text())["album"] == "Tagged Album"


# -- a second look at a song that exists ----------------------------------------------------------------------------


@needs_ffmpeg
def test_reading_the_tags_again_keeps_what_the_person_typed(tmp_path, steps):
    job, src = imported(tmp_path, steps, "untagged.mp3", "Example Artist - A Song.mp3")
    dest = Path(job.result["pack"])
    man = yaml.safe_load((dest / "manifest.yaml").read_text())
    assert man["metadata_sources"] == {"title": "filename", "artist": "filename"}
    # the person corrects the title (the app marks it as theirs)
    man["title"] = "My Own Title"
    man["metadata_sources"]["title"] = "user"
    (dest / "manifest.yaml").write_text(yaml.safe_dump(man, sort_keys=False))
    # later the file gets real tags and a cover, and is read again
    shutil.copy(FIX / "tagged.mp3", src)
    again = wait(JobStore().submit("tags", lambda j: pipeline.read_tags_into(j, dest, src)))
    assert again.state == "done", again.message
    man = yaml.safe_load((dest / "manifest.yaml").read_text())
    assert (man["title"], man["metadata_sources"]["title"]) == ("My Own Title", "user")
    # the artist was a guess from the file's name: the tag replaces it, and fills what was missing
    assert (man["artist"], man["metadata_sources"]["artist"]) == ("Tagged Artist", "tag")
    assert (man["album"], man["year"]) == ("Tagged Album", 2019)
    assert man["cover"] == "cover.jpg" and (dest / "cover.jpg").is_file()
    assert "title" not in again.result["changed"] and "artist" in again.result["changed"] and again.result["cover"] is True
    assert dest.is_dir(), "the song keeps its place"


def test_reading_tags_into_a_pack_from_elsewhere_changes_nothing_it_came_with(tmp_path, steps):
    job, src = imported(tmp_path, steps, "untagged.mp3", "Example Artist - A Song.mp3")
    dest = Path(job.result["pack"])
    man = yaml.safe_load((dest / "manifest.yaml").read_text())
    del man["metadata_sources"]  # (as a pack someone else made: no record of where its names came from)
    (dest / "manifest.yaml").write_text(yaml.safe_dump(man, sort_keys=False))
    shutil.copy(FIX / "tagged.flac", src.with_suffix(".flac"))
    again = wait(JobStore().submit("tags", lambda j: pipeline.read_tags_into(j, dest, src.with_suffix(".flac"))))
    assert again.state == "done", again.message
    man = yaml.safe_load((dest / "manifest.yaml").read_text())
    assert (man["title"], man["artist"]) == ("A Song", "Example Artist")
    assert man["album"] == "Tagged Album" and man["metadata_sources"] == {"album": "tag", "year": "tag", "track": "tag", "genres": "tag", "isrc": "tag"}
