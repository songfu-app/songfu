"""Online search and download, with yt-dlp stood in for: nothing here touches a network."""

from pathlib import Path

import pytest

from songengine import online
from songengine.jobs import JobError, JobStore


def wait(job, timeout=20.0):
    import time

    end = time.time() + timeout
    while job.state in ("queued", "running") and time.time() < end:
        time.sleep(0.01)
    return job


ENTRIES = [
    {"id": "abc123DEF45", "title": "  Example Artist -   A Song (Official Audio) ", "channel": "Example Artist", "duration": 201.0, "url": "https://www.youtube.com/watch?v=abc123DEF45"},
    {"id": "zzz", "title": "A Cover", "uploader": "Someone", "duration": None, "webpage_url": "https://youtu.be/zzz"},
    # (left out: no title, an address on another site, and one that isn't https)
    {"id": "n1", "title": "", "url": "https://www.youtube.com/watch?v=n1"},
    {"id": "n2", "title": "Elsewhere", "url": "https://example.com/watch?v=n2"},
    {"id": "n3", "title": "Plain http", "url": "http://www.youtube.com/watch?v=n3"},
    "not an entry",
]


def test_a_search_gives_title_channel_length_and_address():
    asked = []

    def extract(what, opts):
        asked.append((what, opts))
        return {"entries": ENTRIES}

    hits = online.search("  example   artist a song ", "youtube", 5, extract)
    assert asked[0][0] == "ytsearch5:example artist a song"
    assert asked[0][1]["skip_download"] is True and asked[0][1]["extract_flat"] is True, "a search fetches no audio"
    assert hits == [
        {"site": "youtube", "id": "abc123DEF45", "title": "Example Artist - A Song (Official Audio)", "channel": "Example Artist", "duration": 201.0, "url": "https://www.youtube.com/watch?v=abc123DEF45"},
        {"site": "youtube", "id": "zzz", "title": "A Cover", "channel": "Someone", "duration": None, "url": "https://youtu.be/zzz"},
    ]
    # the other site has its own search word, and the number asked for is capped
    online.search("x", "soundcloud", 500, extract)
    assert asked[1][0] == "scsearch20:x"


def test_a_search_says_what_is_wrong():
    with pytest.raises(JobError, match="Type something"):
        online.search("   ", "youtube", 5, lambda *_: {})
    with pytest.raises(JobError, match="YouTube and SoundCloud"):
        online.search("x", "vimeo", 5, lambda *_: {})

    def broken(what, opts):
        raise RuntimeError("\x1b[0;31mERROR:\x1b[0m Unable to download webpage: timed out")

    with pytest.raises(JobError, match=r"YouTube didn't answer the search \(Unable to download webpage: timed out\)"):
        online.search("x", "youtube", 5, broken)
    # nothing found is not an error
    assert online.search("x", "youtube", 5, lambda *_: {"entries": []}) == []
    assert online.search("x", "youtube", 5, lambda *_: None) == []


@pytest.mark.parametrize(
    "url, site",
    [
        ("https://www.youtube.com/watch?v=abc", "youtube"),
        ("https://music.youtube.com/watch?v=abc", "youtube"),
        ("https://youtu.be/abc", "youtube"),
        ("https://soundcloud.com/someone/a-song", "soundcloud"),
        ("https://m.soundcloud.com/someone/a-song", "soundcloud"),
        # not https, look-alikes, other sites, files and nonsense
        ("http://www.youtube.com/watch?v=abc", None),
        ("https://youtube.com.example.net/watch?v=abc", None),
        ("https://notyoutube.com/watch?v=abc", None),
        ("https://example.com/https://youtube.com/", None),
        ("file:///etc/passwd", None),
        ("ytsearch5:anything", None),
        ("", None),
        ("https://", None),
    ],
)
def test_only_the_two_sites_addresses_are_fetched(url, site):
    assert online.site_of(url) == site


def fetcher(name="Example Artist - A Song [abc123DEF45].m4a", info=None, write=True, steps=()):
    def fetch(url, opts):
        to = Path(opts["outtmpl"]).parent
        for done in steps:
            opts["progress_hooks"][0]({"status": "downloading", "downloaded_bytes": done, "total_bytes": 100})
        if write:
            (to / name).write_bytes(b"audio")
        return {"filepath": str(to / name), "title": "Example Artist - A Song", "channel": "Example Artist", "duration": 201.0, "webpage_url": url, **(info or {})}

    return fetch


def test_a_download_puts_the_audio_in_the_folder_and_says_what_it_is(tmp_path):
    url = "https://www.youtube.com/watch?v=abc123DEF45"
    job = wait(JobStore().submit("download", lambda j: online.download(j, url, tmp_path / "in", fetcher(steps=(10, 50, 100), info={"track": "A Song", "artist": "Example Artist"}))))
    assert job.state == "done", job.message
    r = job.result
    assert Path(r["file"]).read_bytes() == b"audio" and Path(r["file"]).parent == tmp_path / "in"
    assert (r["site"], r["url"], r["title"], r["channel"], r["duration"]) == ("youtube", url, "Example Artist - A Song", "Example Artist", 201.0)
    assert (r["track"], r["artist"]) == ("A Song", "Example Artist")


def test_an_address_from_anywhere_else_is_refused_before_anything_is_asked(tmp_path):
    called = []
    job = wait(JobStore().submit("download", lambda j: online.download(j, "https://example.com/a.mp3", tmp_path / "in", lambda *a: called.append(a))))
    assert job.state == "failed" and "isn't a YouTube or SoundCloud page" in job.message
    assert called == [] and not (tmp_path / "in").exists()


def test_a_failed_or_cancelled_download_leaves_nothing_behind(tmp_path):
    url = "https://soundcloud.com/someone/a-song"
    to = tmp_path / "in"
    to.mkdir()
    (to / "kept.txt").write_text("someone else's")

    def breaks(u, opts):
        (Path(opts["outtmpl"]).parent / "half.m4a.part").write_bytes(b"ha")
        raise RuntimeError("ERROR: [soundcloud] 404: This track was not found")

    job = wait(JobStore().submit("download", lambda j: online.download(j, url, to, breaks)))
    assert job.state == "failed"
    assert job.message == "SoundCloud didn't give the audio ([soundcloud] 404: This track was not found)"
    assert [p.name for p in to.iterdir()] == ["kept.txt"]

    # cancelled part-way: the progress report is where it is noticed
    store = JobStore()

    def slow(u, opts):
        import time

        (Path(opts["outtmpl"]).parent / "half.m4a.part").write_bytes(b"ha")
        for i in range(200):
            time.sleep(0.02)
            opts["progress_hooks"][0]({"status": "downloading", "downloaded_bytes": i, "total_bytes": 200})
        return {}

    job = store.submit("download", lambda j: online.download(j, url, to, slow))
    import time

    time.sleep(0.2)
    store.cancel(job.id)
    assert wait(job).state == "cancelled"
    assert [p.name for p in to.iterdir()] == ["kept.txt"]


def test_what_is_not_a_song_is_not_kept(tmp_path):
    url = "https://www.youtube.com/watch?v=abc"
    # the site gave nothing (a filter refused it): said with the reason
    job = wait(JobStore().submit("download", lambda j: online.download(j, url, tmp_path / "in", fetcher(write=False, info={"duration": 3 * 3600.0}))))
    assert job.state == "failed" and "180 minutes long" in job.message
    job = wait(JobStore().submit("download", lambda j: online.download(j, url, tmp_path / "in", fetcher(write=False, info={"is_live": True}))))
    assert job.state == "failed" and "live stream" in job.message
    # a file reported outside the folder is not taken
    (tmp_path / "elsewhere.m4a").write_bytes(b"x")
    job = wait(JobStore().submit("download", lambda j: online.download(j, url, tmp_path / "in", lambda u, o: {"filepath": str(tmp_path / "elsewhere.m4a")})))
    assert job.state == "failed" and "nothing was downloaded" in job.message
    assert list((tmp_path / "in").iterdir()) == []


def test_the_options_keep_a_download_to_one_songs_audio(tmp_path):
    seen = {}

    def fetch(url, opts):
        seen.update(opts)
        return fetcher()(url, opts)

    wait(JobStore().submit("download", lambda j: online.download(j, "https://youtu.be/abc", tmp_path / "in", fetch)))
    assert seen["format"] == "bestaudio/best" and seen["noplaylist"] is True
    assert seen["max_filesize"] == online.MAX_BYTES
    assert seen["match_filter"]({"duration": 100.0}) is None
    assert "at most 60" in seen["match_filter"]({"duration": 2 * 3600.0})


def test_a_downloads_names_come_from_the_sites_catalogue_or_the_pages_title():
    # a music catalogue's entry: its own track and artist
    assert online.names({"track": "A Song", "artist": "Example Artist", "title": "whatever (Official Video)", "channel": "ExampleVEVO"}) == {"title": "A Song", "artist": "Example Artist"}
    # a plain video: its title by the file-name rules, and the channel is not taken for the artist
    assert online.names({"title": "Example Artist - A Song (Official Audio)", "channel": "Some Uploader"}) == {"title": "A Song", "artist": "Example Artist"}
    assert online.names({"title": "A Song", "channel": "Some Uploader"}) == {"title": "A Song"}
    # the other marks pages put between artist and title
    for mark in ("\u2013", "\u2014", "~", "|"):
        assert online.names({"title": f"Example Artist {mark} A Song"}) == {"title": "A Song", "artist": "Example Artist"}, mark
    # a colon divides them only when the channel bears the name out
    assert online.names({"title": "Kevin MacLeod: Funkorama", "channel": "Kevin MacLeod Archive"}) == {"title": "Funkorama", "artist": "Kevin MacLeod"}
    assert online.names({"title": "Symphony No. 5: Allegro", "channel": "Some Orchestra"}) == {"title": "Symphony No. 5: Allegro"}
    assert online.names({}) == {}


def test_an_import_of_a_download_uses_those_names_under_the_files_own_tags(tmp_path, steps):
    import shutil

    import yaml

    from songengine import pipeline

    fix = Path(__file__).parent / "fixtures"
    url = "https://www.youtube.com/watch?v=abc123DEF45"
    # an untagged file with a site's odd name: the looked-up names are used, and marked so
    src = tmp_path / "Some Upload： whatever [abc123DEF45].mp3"
    shutil.copy(fix / "untagged.mp3", src)
    opts = {"lookup": {"title": "A Song", "artist": "Example Artist"}, "source_url": url}
    job = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, src, tmp_path / "songs", opts, steps)))
    assert job.state == "done", job.message
    man = yaml.safe_load((Path(job.result["pack"]) / "manifest.yaml").read_text())
    assert (man["title"], man["artist"]) == ("A Song", "Example Artist")
    assert man["metadata_sources"] == {"title": "lookup", "artist": "lookup"}
    assert man["downloaded_from"] == url
    assert Path(job.result["pack"]).name == "Example Artist - A Song.feedpak"
    # a file with tags of its own keeps them over what the page said
    tagged = tmp_path / "x [abc123DEF45].mp3"
    shutil.copy(fix / "tagged.mp3", tagged)
    job = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, tagged, tmp_path / "songs", opts, steps)))
    man = yaml.safe_load((Path(job.result["pack"]) / "manifest.yaml").read_text())
    assert (man["title"], man["metadata_sources"]["title"]) == ("Tagged Title", "tag")
    # an address from anywhere else is not written down
    other = tmp_path / "Other - Thing.mp3"
    shutil.copy(fix / "untagged.mp3", other)
    job = wait(JobStore().submit("import", lambda j: pipeline.import_song(j, other, tmp_path / "songs", {"source_url": "https://example.com/x"}, steps)))
    assert "downloaded_from" not in yaml.safe_load((Path(job.result["pack"]) / "manifest.yaml").read_text())


def test_a_refused_youtube_download_says_what_this_computer_lacks(tmp_path):
    url = "https://www.youtube.com/watch?v=abcdefghijk"

    def refused(u, opts):
        raise RuntimeError("ERROR: unable to download video data: HTTP Error 403: Forbidden")

    def run(needs):
        return wait(JobStore().submit("download", lambda j: online.download(j, url, tmp_path / "in", refused, needs)))

    # something is missing here: that is what to tell the person, not the site's number
    lacks = "YouTube now needs more than this engine has (Deno): install it with uv sync --extra online"
    assert run(lambda: lacks).message == f"YouTube didn't give the audio ({lacks})"
    # nothing is missing: the site's own reason
    assert run(lambda: None).message == "YouTube didn't give the audio (unable to download video data: HTTP Error 403: Forbidden)"

    # another failure, or another site: what is missing for YouTube is not asked about
    def gone(u, opts):
        raise RuntimeError("ERROR: [youtube] abcdefghijk: Video unavailable")

    asked = []
    job = wait(JobStore().submit("download", lambda j: online.download(j, url, tmp_path / "in", gone, lambda: asked.append(1) or "x")))
    assert job.message == "YouTube didn't give the audio ([youtube] abcdefghijk: Video unavailable)" and asked == []
    sc = "https://soundcloud.com/someone/a-song"
    job = wait(JobStore().submit("download", lambda j: online.download(j, sc, tmp_path / "in", refused, lambda: asked.append(1) or "x")))
    assert "HTTP Error 403" in job.message and asked == []


def test_what_youtube_needs_is_the_scripts_and_deno(monkeypatch, tmp_path):
    monkeypatch.setattr(online.shutil, "which", lambda name: None)
    monkeypatch.setattr(online.sysconfig, "get_path", lambda name: str(tmp_path))
    monkeypatch.setattr(online.importlib.util, "find_spec", lambda name: None)
    assert online.youtube_needs() == "YouTube now needs more than this engine has (its challenge scripts and Deno): install it with uv sync --extra online"
    monkeypatch.setattr(online.importlib.util, "find_spec", lambda name: object())
    assert "(Deno)" in online.youtube_needs()
    # Deno beside this Python, where the online extra puts it, is found without a PATH
    (tmp_path / "deno").write_text("")
    assert online.youtube_needs() is None
    (tmp_path / "deno").unlink()
    monkeypatch.setattr(online.shutil, "which", lambda name: "/usr/bin/deno")
    assert online.youtube_needs() is None
