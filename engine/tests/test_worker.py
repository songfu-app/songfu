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


def test_a_paired_machine_sees_and_collects_only_its_own_jobs(worker):
    base, w, _, remote = worker
    mac = call(base, "POST", "/v1/pair", {"code": w.code, "name": "a Mac"})[1]["token"]
    other = call(base, "POST", "/v1/pair", {"code": w.code, "name": "another Mac"})[1]["token"]
    assert w.paired() == ["a Mac", "another Mac"]
    _, up = call(base, "POST", "/v1/uploads", raw=b"stand-in audio bytes", token=mac, headers={"X-File-Name": "Example Artist - A Song.mp3"})
    # the other machine cannot start a job on this one's upload: to it, there is no such upload
    status, body = call(base, "POST", "/v1/jobs", {"kind": "import", "upload": up["upload"]}, token=other)
    assert status == 400 and "isn't here" in body["error"]
    status, body = call(base, "POST", "/v1/jobs", {"kind": "import", "upload": up["upload"]}, token=mac)
    assert status == 202
    job = finish(base, body["job"]["id"], mac)
    assert job["state"] == "done", job["message"]
    # its own list has the job; the other's list is empty, and the job is not there for it by any route
    assert [j["id"] for j in call(base, "GET", "/v1/jobs", token=mac)[1]["jobs"]] == [job["id"]]
    assert call(base, "GET", "/v1/jobs", token=other)[1]["jobs"] == []
    for method, path in (("GET", f"/v1/jobs/{job['id']}"), ("GET", f"/v1/jobs/{job['id']}/result"), ("POST", f"/v1/jobs/{job['id']}/cancel"), ("DELETE", f"/v1/jobs/{job['id']}")):
        status, body = call(base, method, path, token=other)
        assert (status, body["error"]) == (404, "no such job"), (method, path)
    # the song is still there for the machine that sent it
    assert w.holding() == [up["upload"]]
    assert call(base, "GET", f"/v1/jobs/{job['id']}/result", token=mac)[0] == 200
    # the worker's own user, on the worker itself, sees every job
    remote["on"] = False
    assert [j["id"] for j in call(base, "GET", "/v1/jobs")[1]["jobs"]] == [job["id"]]


def test_one_machine_can_be_unpaired_and_a_running_worker_takes_it_up(worker):
    base, w, _, _ = worker
    mac = call(base, "POST", "/v1/pair", {"code": w.code, "name": "a Mac"})[1]["token"]
    other = call(base, "POST", "/v1/pair", {"code": w.code, "name": "another Mac"})[1]["token"]
    _, up = call(base, "POST", "/v1/uploads", raw=b"audio", token=mac, headers={"X-File-Name": "x.mp3"})
    # as `songengine serve --unpair "a Mac"` does it, beside the running worker: only the list is touched
    beside = Worker(w.home, announce=lambda _m: None, keep_work=True)
    assert beside.unpair("nobody") == 0 and beside.unpair("a Mac") == 1
    assert w.holding() == [up["upload"]], "the running worker's files are not the other run's to delete"
    # the running worker takes the change up without a restart: one is refused, the other carries on
    assert call(base, "GET", "/v1/health", token=mac)[0] == 401
    assert call(base, "GET", "/v1/health", token=other)[0] == 200
    assert w.paired() == ["another Mac"]


def test_the_list_and_the_unpairing_from_the_command_line(tmp_path, monkeypatch, capsys):
    from songengine import cli

    monkeypatch.setenv("SONGENGINE_HOME", str(tmp_path / "home"))
    w = Worker(announce=lambda _m: None)
    w.pair(w.code, "a Mac")
    w.pair(w.code, "another Mac")
    (w.work / "keep").mkdir()
    assert cli.main(["serve", "--paired"]) == 0
    assert capsys.readouterr().out.split("\n")[:2] == ["a Mac", "another Mac"]
    assert cli.main(["serve", "--unpair", "a Mac"]) == 0
    assert "a Mac is forgotten." in capsys.readouterr().out
    # a name that isn't paired: said, with who is
    assert cli.main(["serve", "--unpair", "a Mac"]) == 1
    assert "No paired machine is called a Mac. Paired: another Mac" in capsys.readouterr().out
    assert cli.main(["serve", "--unpair"]) == 0
    assert "Every paired machine is forgotten." in capsys.readouterr().out
    assert cli.main(["serve", "--paired"]) == 0
    assert "No machine is paired" in capsys.readouterr().out
    assert (w.work / "keep").is_dir(), "none of those touched a worker's work folder"
