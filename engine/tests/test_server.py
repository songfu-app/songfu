import json
import time
import urllib.error
import urllib.request

import pytest

from songengine.server import Engine, serve_in_thread


def call(base, method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(base + path, data=data, method=method, headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=10) as r:
            return r.status, json.loads(r.read())
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read())


@pytest.fixture
def server(steps):
    httpd, base = serve_in_thread(0, Engine(steps))
    yield base
    httpd.shutdown()


def finish(base, job_id, timeout=20.0):
    end = time.time() + timeout
    while time.time() < end:
        _, body = call(base, "GET", f"/v1/jobs/{job_id}")
        if body["job"]["state"] not in ("queued", "running"):
            return body["job"]
        time.sleep(0.02)
    raise AssertionError("the job never finished")


def test_health_and_models(server):
    status, body = call(server, "GET", "/v1/health")
    assert status == 200 and body["ok"] and body["busy"] is False and "demucs" in body["models"]
    assert body["name"] == "songengine"
    assert set(body["installed"]) == {"root", "parts", "torch", "ffmpeg"} and set(body["installed"]["torch"]) == {"build", "version", "gpu"}
    status, body = call(server, "GET", "/v1/models")
    assert status == 200
    defaults = [m for m in body["models"] if m["default"]]
    assert {m["step"] for m in defaults} == {"stems", "beats", "chords", "notes"}
    assert all(m["commercial"] for m in defaults), "every default must allow commercial use"
    assert all("licence" in m and "installed" in m for m in body["models"])


def test_an_import_job_runs_with_progress_and_is_then_forgotten(server, tmp_path):
    src = tmp_path / "Artist - Song.mp3"
    src.write_bytes(b"x")
    status, body = call(server, "POST", "/v1/jobs", {"kind": "import", "source": str(src), "out_dir": str(tmp_path / "songs")})
    assert status == 202 and body["job"]["state"] in ("queued", "running")
    job = finish(server, body["job"]["id"])
    assert job["state"] == "done" and job["progress"] == 1.0
    assert job["result"]["pack"].endswith("Artist - Song.feedpak")
    assert job["result"]["stems"] == ["bass", "drums"]
    _, listed = call(server, "GET", "/v1/jobs")
    assert [j["id"] for j in listed["jobs"]] == [job["id"]]
    status, gone = call(server, "DELETE", f"/v1/jobs/{job['id']}")
    assert status == 200 and gone["forgotten"] is True
    assert call(server, "GET", f"/v1/jobs/{job['id']}")[0] == 404


def test_a_job_that_fails_says_why(server, tmp_path):
    src = tmp_path / "notes.txt"
    src.write_text("hello")
    _, body = call(server, "POST", "/v1/jobs", {"kind": "import", "source": str(src), "out_dir": str(tmp_path / "songs")})
    job = finish(server, body["job"]["id"])
    assert job["state"] == "failed" and "couldn't be read as audio" in job["message"]
    assert job["result"] is None


def test_a_running_job_can_be_cancelled(slow_steps, tmp_path):
    httpd, base = serve_in_thread(0, Engine(slow_steps))
    try:
        src = tmp_path / "A - Slow.mp3"
        src.write_bytes(b"x")
        _, body = call(base, "POST", "/v1/jobs", {"kind": "import", "source": str(src), "out_dir": str(tmp_path / "songs")})
        job_id = body["job"]["id"]
        while call(base, "GET", f"/v1/jobs/{job_id}")[1]["job"]["progress"] < 0.1:
            time.sleep(0.01)
        # a second job waits its turn behind the first
        _, second = call(base, "POST", "/v1/jobs", {"kind": "import", "source": str(src), "out_dir": str(tmp_path / "other")})
        assert second["job"]["state"] == "queued"
        status, _ = call(base, "POST", f"/v1/jobs/{job_id}/cancel")
        assert status == 200
        assert finish(base, job_id)["state"] == "cancelled"
        assert not (tmp_path / "songs").exists() or not list((tmp_path / "songs").iterdir())
        call(base, "POST", f"/v1/jobs/{second['job']['id']}/cancel")
        assert finish(base, second["job"]["id"])["state"] == "cancelled"
    finally:
        httpd.shutdown()


def test_what_is_not_a_job_is_refused(server, tmp_path):
    assert call(server, "POST", "/v1/jobs", {"kind": "dance"})[0] == 400
    status, body = call(server, "POST", "/v1/jobs", {"kind": "import", "source": "relative.mp3", "out_dir": str(tmp_path)})
    assert status == 400 and "full path" in body["error"]
    status, body = call(server, "POST", "/v1/jobs", {"kind": "import", "source": str(tmp_path / "missing.mp3"), "out_dir": str(tmp_path)})
    assert status == 400 and "isn't a file" in body["error"]
    assert call(server, "POST", "/v1/jobs", {"kind": "beats"})[0] == 400
    assert call(server, "POST", "/v1/jobs", {"kind": "chords"})[0] == 400
    assert call(server, "GET", "/v1/jobs/nope")[0] == 404
    assert call(server, "GET", "/v1/nothing")[0] == 404


def test_a_search_is_answered_at_once_and_a_download_is_a_job(steps, tmp_path):
    from pathlib import Path

    steps.search = lambda what, opts: {"entries": [{"id": "abc", "title": "A Song", "channel": "Someone", "duration": 61, "url": "https://www.youtube.com/watch?v=abc"}]}

    def fetch(url, opts):
        f = Path(opts["outtmpl"]).parent / "A Song [abc].m4a"
        f.write_bytes(b"audio")
        return {"filepath": str(f), "title": "A Song", "webpage_url": url}

    steps.fetch = fetch
    httpd, base = serve_in_thread(0, Engine(steps))
    try:
        assert call(base, "GET", "/v1/health")[1]["online"] is True
        status, body = call(base, "POST", "/v1/search", {"query": "a song", "site": "youtube", "limit": 3})
        assert status == 200 and body["results"] == [
            {"site": "youtube", "id": "abc", "title": "A Song", "channel": "Someone", "duration": 61.0, "url": "https://www.youtube.com/watch?v=abc"}
        ]
        # what can't be searched is said, not guessed at
        assert call(base, "POST", "/v1/search", {"query": " "})[0] == 400
        assert call(base, "POST", "/v1/search", {"query": "x", "site": "elsewhere"})[0] == 400
        # the pick is fetched as a job, into the folder named
        status, body = call(base, "POST", "/v1/jobs", {"kind": "download", "url": body["results"][0]["url"], "out_dir": str(tmp_path / "in")})
        assert status == 202
        job = finish(base, body["job"]["id"])
        assert job["state"] == "done" and Path(job["result"]["file"]).read_bytes() == b"audio"
        # an address that is neither site's is refused before a job is made
        status, body = call(base, "POST", "/v1/jobs", {"kind": "download", "url": "https://example.com/x.mp3", "out_dir": str(tmp_path / "in")})
        assert status == 400 and "YouTube or SoundCloud" in body["error"]
    finally:
        httpd.shutdown()


def test_a_chords_job_writes_a_songs_harmony_track(server, tmp_path):
    import json as _json

    from songengine import pack

    p = tmp_path / "A - Song.feedpak"
    (p / "stems").mkdir(parents=True)
    (p / "stems" / "full.ogg").write_bytes(b"OggS")
    pack.write_text_files(p, pack.manifest("Song", "A", 20.0, [{"id": "full", "file": "stems/full.ogg", "default": True}]), None)
    status, body = call(server, "POST", "/v1/jobs", {"kind": "chords", "pack": str(p)})
    assert status == 202
    job = finish(server, body["job"]["id"])
    assert job["state"] == "done" and job["result"]["chords"] == 4
    assert _json.loads((p / "harmony.json").read_text())["source"] == "audio"
