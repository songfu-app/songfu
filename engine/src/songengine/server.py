"""The engine's HTTP interface: jobs with progress, on this machine's loopback address.

    GET    /v1/health            is it up, which version, are the models installed, is it busy
    GET    /v1/models            what does each step, with its licence
    POST   /v1/jobs              start a job: {"kind": "import", "source": path, "out_dir": path, "options": {...}}
                                              {"kind": "transcribe", "pack": path, "options": {"notes_model": ...}}
                                              {"kind": "beats", "pack": path}   {"kind": "beats_undo", "pack": path}
                                              {"kind": "chords", "pack": path}
                                              {"kind": "tags", "pack": path, "source": path of an audio file}
                                              {"kind": "download", "url": a search result's address, "out_dir": path}
    POST   /v1/search            {"query": words, "site": "youtube" or "soundcloud", "limit": 10} -> results
    GET    /v1/jobs              every job this run knows
    GET    /v1/jobs/{id}         one job: state, step, progress, message, result
    POST   /v1/jobs/{id}/cancel  stop it; what it had made is deleted
    DELETE /v1/jobs/{id}         forget a finished job

As a worker (`serve --lan`), another machine the person owns can use it too, after pairing once:

    POST   /v1/pair              {"code": the code this machine shows, "name": who is asking} -> a token
    POST   /v1/uploads           a song's audio as the request body (X-File-Name names it) -> an upload id
    POST   /v1/jobs              {"kind": "import", "upload": id, "options": {...}}
    GET    /v1/jobs/{id}/result  the finished song, one zipped feedpak; the worker then deletes audio and song
    DELETE /v1/jobs/{id}         forget the job and delete whatever of it is still here

Every request from another machine carries `Authorization: Bearer <token>`. A job from another machine sends its
audio; it cannot name files on this one. Standard library only. Without `--lan`, requests from another machine
never arrive: the engine listens on the loopback address alone.
"""

from __future__ import annotations

import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any, Callable

from . import __version__, build, models, online, pipeline, tools
from .jobs import Job, JobError, JobStore
from .worker import Worker

MAX_BODY = 1 << 20

class Engine:
    """The job store and what its jobs run with."""

    def __init__(self, steps: pipeline.Steps | None = None, worker: Worker | None = None, log: Callable[[str], None] | None = None) -> None:
        # (`log`: a line when a job arrives and when it ends; `serve` prints them)
        self.jobs = JobStore(log)
        self.steps = steps or pipeline.Steps()
        # a worker for other machines, when this engine is one: its pairing, and the files of its jobs
        self.worker = worker
        self.uploads: dict[str, str] = {}  # job id -> upload id

    def start_upload_job(self, body: dict[str, Any], owner: str | None = None) -> Job:
        """An import of audio that was uploaded: made in the upload's own folder, collected with `/result`.
        `owner`: the paired machine asking, which must be the one that sent the upload."""
        if self.worker is None:
            raise JobError("this engine takes no uploads: it isn't running as a worker")
        if body.get("kind") != "import":
            raise JobError("a job from an upload is an import")
        uid = str(body.get("upload") or "")
        if self.worker.owner_of(uid) != owner:
            # (another machine's upload is, to this one, not there at all)
            raise JobError("that upload isn't here (it was used, cancelled, or the worker restarted)")
        source = self.worker.audio_of(uid)
        options = body.get("options") if isinstance(body.get("options"), dict) else {}
        worker = self.worker

        def run(job: Job):
            try:
                result = pipeline.import_song(job, source, worker.out_dir(uid), options, self.steps)
            except BaseException:
                worker.clean(uid)  # cancelled or failed: nothing of it is kept
                raise
            # (the song's place on this machine is nobody else's business: its name is enough)
            result["pack_name"] = Path(result.pop("pack")).name
            (source.parent / source.name).unlink(missing_ok=True)  # the audio has done its work
            return result

        job = self.jobs.submit("import", run, {"upload": uid}, owner=owner, subject=source.name)
        self.uploads[job.id] = uid
        return job

    def collect(self, job_id: str) -> tuple[Path, str]:
        uid = self.uploads.get(job_id)
        if self.worker is None or uid is None:
            raise JobError("that job has nothing to collect")
        return self.worker.zip_result(uid)

    def clean(self, job_id: str) -> None:
        uid = self.uploads.pop(job_id, None)
        if self.worker is not None and uid is not None:
            self.worker.clean(uid)

    def models(self) -> list[dict[str, Any]]:
        have = pipeline.models_installed()
        return [{**m, "installed": bool(have.get(m["needs"], False))} for m in models.MODELS]

    def start(self, body: dict[str, Any]) -> Job:
        kind = body.get("kind")
        options = body.get("options") if isinstance(body.get("options"), dict) else {}

        def path(key: str) -> Path:
            v = body.get(key)
            if not isinstance(v, str) or not v.strip():
                raise JobError(f"a {kind} job needs '{key}'")
            p = Path(v).expanduser()
            if not p.is_absolute():
                raise JobError(f"'{key}' must be a full path")
            return p

        if kind == "import":
            source, out_dir = path("source"), path("out_dir")
            if not source.is_file():
                raise JobError(f"{source.name} isn't a file on this machine")
            return self.jobs.submit(kind, lambda j: pipeline.import_song(j, source, out_dir, options, self.steps), {"source": source.name}, subject=source.name)
        if kind == "beats":
            p = path("pack")
            return self.jobs.submit(kind, lambda j: pipeline.find_beats(j, p, options, self.steps), {"pack": p.name}, subject=p.name)
        if kind == "chords":
            p = path("pack")
            return self.jobs.submit(kind, lambda j: pipeline.find_chords(j, p, options, self.steps), {"pack": p.name}, subject=p.name)
        if kind == "beats_undo":
            p = path("pack")
            return self.jobs.submit(kind, lambda j: pipeline.restore_beats(j, p), {"pack": p.name}, subject=p.name)
        if kind == "download":
            # one search result's audio, into a folder the app names (it then adds the file as a song)
            url, out_dir = body.get("url"), path("out_dir")
            if not isinstance(url, str) or online.site_of(url) is None:
                raise JobError("a download needs the address of a YouTube or SoundCloud page")
            return self.jobs.submit(kind, lambda j: online.download(j, url, out_dir, self.steps.fetch), {"site": online.site_of(url)}, subject=url)
        if kind == "transcribe":
            from . import transcribe

            p = path("pack")
            return self.jobs.submit(kind, lambda j: transcribe.transcribe(j, p, options, self.steps), {"pack": p.name}, subject=p.name)
        if kind == "tags":
            p, source = path("pack"), path("source")
            return self.jobs.submit(kind, lambda j: pipeline.read_tags_into(j, p, source), {"pack": p.name}, subject=p.name)
        raise JobError(f"no such kind of job: {kind!r}")


def make_handler(engine: Engine):
    class Handler(BaseHTTPRequestHandler):
        server_version = f"songengine/{__version__}"

        def log_message(self, fmt: str, *args: Any) -> None:  # (quiet: jobs say what they do)
            pass

        def _send(self, status: int, body: Any) -> None:
            data = json.dumps(body).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def _is_local(self) -> bool:
            return self.client_address[0] in ("127.0.0.1", "::1", "::ffff:127.0.0.1")

        def _token(self) -> str | None:
            auth = self.headers.get("Authorization") or ""
            return auth[7:].strip() if auth.lower().startswith("bearer ") else None

        def _local(self) -> bool:
            """May this request go on? This machine always; another one only a paired one, of a worker."""
            if self._is_local():
                return True
            if engine.worker is None:
                self._send(403, {"ok": False, "error": "this engine only answers the machine it runs on"})
                return False
            if not engine.worker.allowed(self._token()):
                self._send(401, {"ok": False, "error": "this machine isn't paired with the worker"})
                return False
            return True

        def _owner(self) -> str | None:
            """Which paired machine is asking (its key in the worker's list); None for this machine itself."""
            if self._is_local() or engine.worker is None:
                return None
            return engine.worker.who(self._token())

        def _job(self, job_id: str) -> Job | None:
            job = engine.jobs.get(job_id)
            # (a paired machine has only its own jobs: another's is, to it, no job at all)
            if job is not None and not self._is_local() and job.owner != self._owner():
                job = None
            if job is None:
                self._send(404, {"ok": False, "error": "no such job"})
            return job

        def do_GET(self) -> None:
            if not self._local():
                return
            parts = [p for p in self.path.split("?")[0].split("/") if p]
            if parts == ["v1", "health"]:
                self._send(
                    200,
                    {
                        "ok": True,
                        "name": "songengine",
                        "version": __version__,
                        "build": build(),
                        # (the chord model is said only when it is there: an engine without it is whole, and an
                        # app from before it would read "not installed" as a broken engine)
                        "models": {k: v for k, v in pipeline.models_installed().items() if k != "lv_chordia" or v},
                        "busy": engine.jobs.busy(),
                        "worker": engine.worker is not None,
                        "online": online.installed() or engine.steps.search is not None,
                        # (the parts, which PyTorch and whether a graphics card is used, whether FFmpeg is there)
                        "installed": tools.installed(),
                    },
                )
            elif len(parts) == 4 and parts[:2] == ["v1", "jobs"] and parts[3] == "result":
                job = self._job(parts[2])
                if job is None:
                    return
                if job.state != "done":
                    self._send(409, {"ok": False, "error": "that job isn't finished"})
                    return
                try:
                    file, name = engine.collect(job.id)
                except JobError as e:
                    self._send(404, {"ok": False, "error": str(e)})
                    return
                size = file.stat().st_size
                self.send_response(200)
                self.send_header("Content-Type", "application/zip")
                self.send_header("Content-Length", str(size))
                self.end_headers()
                sent = 0
                try:
                    with open(file, "rb") as f:
                        while chunk := f.read(1 << 20):
                            self.wfile.write(chunk)
                            sent += len(chunk)
                except OSError:
                    return  # (the connection broke: the song stays for another try)
                if sent == size:
                    engine.clean(job.id)  # collected whole: nothing of it is kept here
            elif parts == ["v1", "models"]:
                self._send(200, {"ok": True, "models": engine.models()})
            elif parts == ["v1", "jobs"]:
                mine = engine.jobs.all()
                if not self._is_local():
                    owner = self._owner()
                    mine = [j for j in mine if j.owner == owner]
                self._send(200, {"ok": True, "jobs": [j.public() for j in mine]})
            elif len(parts) == 3 and parts[:2] == ["v1", "jobs"]:
                if job := self._job(parts[2]):
                    self._send(200, {"ok": True, "job": job.public()})
            else:
                self._send(404, {"ok": False, "error": "not found"})

        def do_POST(self) -> None:
            if self.path.split("?")[0].rstrip("/") == "/v1/pair":
                # (the one request a machine that isn't paired yet may make)
                try:
                    if engine.worker is None:
                        raise JobError("this engine isn't running as a worker, so there is nothing to pair with")
                    n = int(self.headers.get("Content-Length") or 0)
                    if not 0 < n <= 4096:
                        raise ValueError("pairing is a small JSON body")
                    body = json.loads(self.rfile.read(n))
                    token = engine.worker.pair(str(body.get("code", "")), str(body.get("name", "")))
                except (ValueError, JobError, AttributeError) as e:
                    self._send(403, {"ok": False, "error": str(e)})
                    return
                self._send(200, {"ok": True, "token": token, "version": __version__})
                return
            if not self._local():
                return
            parts = [p for p in self.path.split("?")[0].split("/") if p]
            if parts == ["v1", "uploads"]:
                try:
                    if engine.worker is None:
                        raise JobError("this engine takes no uploads: it isn't running as a worker")
                    n = int(self.headers.get("Content-Length") or 0)
                    uid = engine.worker.new_upload(self.headers.get("X-File-Name") or "song", self.rfile, n, self._owner())
                except (ValueError, JobError) as e:
                    self._send(400, {"ok": False, "error": str(e)})
                    return
                self._send(201, {"ok": True, "upload": uid, "bytes": n})
            elif parts == ["v1", "search"]:
                # answered at once, not as a job: a search must not wait behind a song being made
                try:
                    if not self._is_local():
                        raise JobError("a search is made on the computer you play on, not through a worker")
                    n = int(self.headers.get("Content-Length") or 0)
                    if not 0 < n <= 4096:
                        raise ValueError("a search is a small JSON body")
                    body = json.loads(self.rfile.read(n))
                    if not isinstance(body, dict):
                        raise ValueError("a search is a JSON object")
                    hits = online.search(str(body.get("query") or ""), str(body.get("site") or "youtube"), int(body.get("limit") or 10), engine.steps.search)
                except (ValueError, JobError) as e:
                    self._send(400, {"ok": False, "error": str(e)})
                    return
                self._send(200, {"ok": True, "results": hits})
            elif parts == ["v1", "jobs"]:
                try:
                    n = int(self.headers.get("Content-Length") or 0)
                    if not 0 < n <= MAX_BODY:
                        raise ValueError("a job is a small JSON body")
                    body = json.loads(self.rfile.read(n))
                    if not isinstance(body, dict):
                        raise ValueError("a job is a JSON object")
                    if "upload" in body:
                        job = engine.start_upload_job(body, self._owner())
                    elif not self._is_local():
                        raise JobError("a job from another machine sends its audio: it can't name files on this one")
                    else:
                        job = engine.start(body)
                except (ValueError, JobError) as e:
                    self._send(400, {"ok": False, "error": str(e)})
                    return
                self._send(202, {"ok": True, "job": job.public()})
            elif len(parts) == 4 and parts[:2] == ["v1", "jobs"] and parts[3] == "cancel":
                if self._job(parts[2]):
                    job = engine.jobs.cancel(parts[2])
                    self._send(200, {"ok": True, "job": job.public()})
            else:
                self._send(404, {"ok": False, "error": "not found"})

        def do_DELETE(self) -> None:
            if not self._local():
                return
            parts = [p for p in self.path.split("?")[0].split("/") if p]
            if len(parts) == 3 and parts[:2] == ["v1", "jobs"]:
                if self._job(parts[2]):
                    gone = engine.jobs.forget(parts[2])
                    if gone:
                        engine.clean(parts[2])
                    self._send(200, {"ok": True, "forgotten": gone})
            else:
                self._send(404, {"ok": False, "error": "not found"})

    return Handler


PORT = 47616


def serve(port: int = PORT, engine: Engine | None = None, lan: bool = False) -> ThreadingHTTPServer:
    """A server on the loopback address (port 0: any free port), or on every address of this machine for a
    worker (`lan`, which needs an engine that has a `Worker`). The caller runs `serve_forever`."""
    engine = engine or Engine()
    if lan and engine.worker is None:
        raise ValueError("an engine that answers other machines needs a Worker")
    httpd = ThreadingHTTPServer(("0.0.0.0" if lan else "127.0.0.1", port), make_handler(engine))
    httpd.daemon_threads = True
    httpd.engine = engine  # type: ignore[attr-defined]
    return httpd


def serve_in_thread(port: int = 0, engine: Engine | None = None) -> tuple[ThreadingHTTPServer, str]:
    httpd = serve(port, engine)
    threading.Thread(target=httpd.serve_forever, daemon=True, name="songengine-http").start()
    return httpd, f"http://127.0.0.1:{httpd.server_address[1]}"
