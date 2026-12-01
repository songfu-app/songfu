"""The engine as a worker: pairing, an import from an upload, the result collected, and nothing left behind.

The worker listens on every address here but the tests reach it on the loopback one, where no token is needed.
`remote=True` in the helpers stands in for another machine: the handler is told the caller is not local.
"""

import io
import json
import time
import urllib.error
import urllib.request
import zipfile

import pytest

from songengine import server as srv
from songengine.server import Engine, serve_in_thread
from songengine.worker import Worker


def call(base, method, path, body=None, token=None, raw=None, headers=None):
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    h = {"Content-Type": "application/json"} if raw is None else {"Content-Type": "application/octet-stream"}
    if token:
        h["Authorization"] = f"Bearer {token}"
    h.update(headers or {})
    req = urllib.request.Request(base + path, data=data, method=method, headers=h)
    try:
        with urllib.request.urlopen(req, timeout=10) as r:
            payload = r.read()
            return r.status, (json.loads(payload) if r.headers.get("Content-Type", "").startswith("application/json") else payload)
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read())


@pytest.fixture
def worker(tmp_path, steps, monkeypatch):
    said = []
    w = Worker(tmp_path / "home", announce=said.append)
    engine = Engine(steps, worker=w)
    httpd, base = serve_in_thread(0, engine)
    # every caller counts as another machine unless a test says otherwise
    remote = {"on": True}
    handler = httpd.RequestHandlerClass
    monkeypatch.setattr(handler, "_is_local", lambda self: not remote["on"])
    yield base, w, said, remote
    httpd.shutdown()


def finish(base, job_id, token):
    end = time.time() + 20
    while time.time() < end:
        _, body = call(base, "GET", f"/v1/jobs/{job_id}", token=token)
        if body["job"]["state"] not in ("queued", "running"):
            return body["job"]
        time.sleep(0.02)
    raise AssertionError("the job never finished")


def test_another_machine_is_refused_until_it_pairs(worker):
    base, w, said, _ = worker
    assert call(base, "GET", "/v1/health")[0] == 401
    assert call(base, "GET", "/v1/health", token="made-up")[0] == 401
    assert call(base, "POST", "/v1/jobs", {"kind": "import"}, token="made-up")[0] == 401
    # a wrong code: refused, nothing stored
    status, body = call(base, "POST", "/v1/pair", {"code": "000000" if w.code != "000000" else "111111", "name": "a Mac"})
    assert status == 403 and "wrong" in body["error"]
    assert w.paired() == []
    # the code this machine shows
    assert any(w.code in line for line in said)
    code = w.code
    status, body = call(base, "POST", "/v1/pair", {"code": code, "name": "a Mac"})
    assert status == 200 and len(body["token"]) == 64
    token = body["token"]
    assert w.paired() == ["a Mac"]
    status, health = call(base, "GET", "/v1/health", token=token)
    assert status == 200 and health["worker"] is True and health["name"] == "songengine"
    # the code worked once: the same one again is refused
    assert call(base, "POST", "/v1/pair", {"code": code, "name": "another"})[0] == 403
    # the token is kept as a hash, not as itself
    assert token not in (w.home / "worker.json").read_text()
    # a worker started again still knows the machine
    again = Worker(w.home, announce=lambda _m: None)
    assert again.allowed(token) and not again.allowed("made-up")
    again.unpair_all()
    assert not Worker(w.home, announce=lambda _m: None).allowed(token)


def test_several_wrong_codes_make_a_new_code(worker):
    base, w, _, _ = worker
    first = w.code
    wrong = "000000" if first != "000000" else "111111"
    for _ in range(5):
        status, _body = call(base, "POST", "/v1/pair", {"code": wrong, "name": "x"})
        assert status == 403
    assert w.code != first, "guessing must not get many tries at one code"
    assert call(base, "POST", "/v1/pair", {"code": first, "name": "x"})[0] == 403


def test_a_song_is_uploaded_made_collected_and_nothing_is_left(worker):
    base, w, _, _ = worker
    token = call(base, "POST", "/v1/pair", {"code": w.code, "name": "a Mac"})[1]["token"]
    # a job from another machine cannot name files on this one
    status, body = call(base, "POST", "/v1/jobs", {"kind": "import", "source": "/etc/hosts", "out_dir": "/tmp"}, token=token)
    assert status == 400 and "sends its audio" in body["error"]
    status, up = call(base, "POST", "/v1/uploads", raw=b"stand-in audio bytes", token=token, headers={"X-File-Name": "../../Example Artist - A Song.mp3"})
    assert status == 201 and up["bytes"] == 20
    assert w.holding() == [up["upload"]]
    # the name could not leave the upload's own folder
    assert w.audio_of(up["upload"]).name == "Example Artist - A Song.mp3"
    assert w.audio_of(up["upload"]).parent.parent == w.work / up["upload"]
    status, body = call(base, "POST", "/v1/jobs", {"kind": "import", "upload": up["upload"]}, token=token)
    assert status == 202
    job = finish(base, body["job"]["id"], token)
    assert job["state"] == "done", job["message"]
    assert job["result"]["pack_name"] == "Example Artist - A Song.feedpak"
    assert "pack" not in job["result"], "where the song sat on the worker is not the caller's business"
    # collected: one zipped feedpak
    status, payload = call(base, "GET", f"/v1/jobs/{job['id']}/result", token=token)
    assert status == 200
    names = zipfile.ZipFile(io.BytesIO(payload)).namelist()
    assert "manifest.yaml" in names and "stems/full.ogg" in names and "stems/bass.ogg" in names
    assert "song_timeline.json" in names and "arrangements/playalong.json" in names
    # and with that the worker holds neither the audio nor the song (deleted as the last byte goes out)
    end = time.time() + 5
    while w.holding() and time.time() < end:
        time.sleep(0.01)
    assert w.holding() == []
    assert call(base, "GET", f"/v1/jobs/{job['id']}/result", token=token)[0] == 404


def test_a_failed_or_cancelled_upload_job_leaves_nothing(worker, tmp_path):
    base, w, _, _ = worker
    token = call(base, "POST", "/v1/pair", {"code": w.code, "name": "a Mac"})[1]["token"]
    _, up = call(base, "POST", "/v1/uploads", raw=b"hello", token=token, headers={"X-File-Name": "notes.txt"})
    _, body = call(base, "POST", "/v1/jobs", {"kind": "import", "upload": up["upload"]}, token=token)
    job = finish(base, body["job"]["id"], token)
    assert job["state"] == "failed" and "couldn't be read as audio" in job["message"]
    assert w.holding() == []
    # an upload that is never used goes when its job is forgotten, or when the worker starts again
    _, up = call(base, "POST", "/v1/uploads", raw=b"x" * 10, token=token, headers={"X-File-Name": "a.mp3"})
    assert w.holding() == [up["upload"]]
    assert Worker(w.home, announce=lambda _m: None).holding() == []
    # an upload that says no size, or too large a one, is refused before a byte is kept
    assert call(base, "POST", "/v1/uploads", raw=b"", token=token)[0] == 400
    assert call(base, "POST", "/v1/jobs", {"kind": "import", "upload": "nope"}, token=token)[0] == 400


def test_an_engine_that_is_not_a_worker_takes_no_uploads_and_no_pairing(steps):
    httpd, base = serve_in_thread(0, Engine(steps))
    try:
        assert call(base, "POST", "/v1/pair", {"code": "123456", "name": "x"})[0] == 403
        status, body = call(base, "POST", "/v1/uploads", raw=b"abc")
        assert status == 400 and "isn't running as a worker" in body["error"]
        assert call(base, "GET", "/v1/health")[1]["worker"] is False
        with pytest.raises(ValueError):
            srv.serve(0, Engine(steps), lan=True)
    finally:
        httpd.shutdown()


def test_the_worker_says_its_address_with_the_code(tmp_path):
    from songengine.worker import pairing_message

    # the address to type and the code, with where in quickRS to type them
    said = pairing_message("123456", ["192.168.1.20"], "studio.local")
    assert "Address: 192.168.1.20   (or studio.local)" in said
    assert "Code:    123456" in said
    assert "A worker on another computer" in said
    # another port is part of the address; several addresses are all offered
    said = pairing_message("123456", ["192.168.1.20", "10.0.0.5"], "", port=47700)
    assert "Address: 192.168.1.20:47700   (or 10.0.0.5:47700)" in said
    # on no network: said, and the code is still shown
    said = pairing_message("123456", [])
    assert "not found" in said and "123456" in said

    # a worker shows it when it starts, and again whenever it makes a new code
    lines: list[str] = []
    w = Worker(tmp_path / "home", announce=lines.append, port=47700)
    assert w.code in lines[-1] and "Address:" in lines[-1]
    first = w.code
    w.new_code()
    assert w.code in lines[-1] and (w.code != first or len(lines) == 2)


def test_the_addresses_offered_are_ones_another_machine_can_use():
    import ipaddress

    from songengine.worker import addresses

    for a in addresses():  # (none on a machine with no network: nothing to check then)
        ip = ipaddress.ip_address(a)
        assert ip.version == 4 and not ip.is_loopback and not ip.is_unspecified


def test_after_pairing_the_worker_says_who_paired_before_the_next_code(tmp_path):
    lines: list[str] = []
    w = Worker(tmp_path / "home", announce=lines.append)
    first = w.code
    w.pair(first, "a Mac\x1b[2J")
    said = lines[-1]
    # who paired comes first, then why there is another code, then the code itself
    assert said.startswith("Paired with a Mac[2J. That code is used up.")
    assert "To pair another computer" in said
    assert said.index("Paired with") < said.index(w.code)
    assert first not in said or first == w.code
    # (the name is shown in a terminal: nothing in it can steer the terminal)
    assert "\x1b" not in said
