"""The engine's HTTP interface: jobs with progress, on this machine's loopback address.

    GET    /v1/health            is it up, which version, are the models installed, is it busy
    GET    /v1/models            what does each step, with its licence
    POST   /v1/jobs              start a job: {"kind": "import", "source": path, "out_dir": path, "options": {...}}
                                              {"kind": "beats", "pack": path}   {"kind": "beats_undo", "pack": path}
    GET    /v1/jobs              every job this run knows
    GET    /v1/jobs/{id}         one job: state, step, progress, message, result
    POST   /v1/jobs/{id}/cancel  stop it; what it had made is deleted
    DELETE /v1/jobs/{id}         forget a finished job

Standard library only. Requests from another machine are refused: a worker for other machines is a separate mode.
"""

from __future__ import annotations

import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

from . import __version__, pipeline
from .jobs import Job, JobError, JobStore

MAX_BODY = 1 << 20

# What does each step. `commercial` is whether the licence allows commercial use: only those may be defaults.
MODELS: list[dict[str, Any]] = [
    {
        "step": "stems",
        "id": "htdemucs_6s",
        "name": "Demucs, six stems",
        "licence": "MIT",
        "commercial": True,
        "default": True,
        "needs": "demucs",
        "about": "Vocals, drums, bass, guitar, piano and the rest. About 7 seconds a song on a GB10, 90 on an Apple GPU.",
    },
    {
        "step": "stems",
        "id": "htdemucs",
        "name": "Demucs, four stems",
        "licence": "MIT",
        "commercial": True,
        "default": False,
        "needs": "demucs",
        "about": "Vocals, drums, bass and the rest. For songs where six stems split a guitar or piano badly.",
    },
    {
        "step": "beats",
        "id": "final0",
        "name": "Beat This",
        "licence": "MIT",
        "commercial": True,
        "default": True,
        "needs": "beat_this",
        "about": "Beats and bar lines from the whole mix, then the bar lines steadied.",
    },
]


class Engine:
    """The job store and what its jobs run with."""

    def __init__(self, steps: pipeline.Steps | None = None) -> None:
        self.jobs = JobStore()
        self.steps = steps or pipeline.Steps()

    def models(self) -> list[dict[str, Any]]:
        have = pipeline.models_installed()
        return [{**m, "installed": bool(have.get(m["needs"], False))} for m in MODELS]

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
            return self.jobs.submit(kind, lambda j: pipeline.import_song(j, source, out_dir, options, self.steps), {"source": source.name})
        if kind == "beats":
            p = path("pack")
            return self.jobs.submit(kind, lambda j: pipeline.find_beats(j, p, options, self.steps), {"pack": p.name})
        if kind == "beats_undo":
            p = path("pack")
            return self.jobs.submit(kind, lambda j: pipeline.restore_beats(j, p), {"pack": p.name})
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

        def _local(self) -> bool:
            host = self.client_address[0]
            ok = host in ("127.0.0.1", "::1", "::ffff:127.0.0.1")
            if not ok:
                self._send(403, {"ok": False, "error": "this engine only answers the machine it runs on"})
            return ok

        def _job(self, job_id: str) -> Job | None:
            job = engine.jobs.get(job_id)
            if job is None:
                self._send(404, {"ok": False, "error": "no such job"})
            return job

        def do_GET(self) -> None:
            if not self._local():
                return
            parts = [p for p in self.path.split("?")[0].split("/") if p]
            if parts == ["v1", "health"]:
                self._send(200, {"ok": True, "name": "songengine", "version": __version__, "models": pipeline.models_installed(), "busy": engine.jobs.busy()})
            elif parts == ["v1", "models"]:
                self._send(200, {"ok": True, "models": engine.models()})
            elif parts == ["v1", "jobs"]:
                self._send(200, {"ok": True, "jobs": [j.public() for j in engine.jobs.all()]})
            elif len(parts) == 3 and parts[:2] == ["v1", "jobs"]:
                if job := self._job(parts[2]):
                    self._send(200, {"ok": True, "job": job.public()})
            else:
                self._send(404, {"ok": False, "error": "not found"})

        def do_POST(self) -> None:
            if not self._local():
                return
            parts = [p for p in self.path.split("?")[0].split("/") if p]
            if parts == ["v1", "jobs"]:
                try:
                    n = int(self.headers.get("Content-Length") or 0)
                    if not 0 < n <= MAX_BODY:
                        raise ValueError("a job is a small JSON body")
                    body = json.loads(self.rfile.read(n))
                    if not isinstance(body, dict):
                        raise ValueError("a job is a JSON object")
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
                    self._send(200, {"ok": True, "forgotten": gone})
            else:
                self._send(404, {"ok": False, "error": "not found"})

    return Handler


PORT = 47616


def serve(port: int = PORT, engine: Engine | None = None) -> ThreadingHTTPServer:
    """A server on the loopback address (port 0: any free port). The caller runs `serve_forever`."""
    engine = engine or Engine()
    httpd = ThreadingHTTPServer(("127.0.0.1", port), make_handler(engine))
    httpd.daemon_threads = True
    httpd.engine = engine  # type: ignore[attr-defined]
    return httpd


def serve_in_thread(port: int = 0, engine: Engine | None = None) -> tuple[ThreadingHTTPServer, str]:
    httpd = serve(port, engine)
    threading.Thread(target=httpd.serve_forever, daemon=True, name="songengine-http").start()
    return httpd, f"http://127.0.0.1:{httpd.server_address[1]}"
