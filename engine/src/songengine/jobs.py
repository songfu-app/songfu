"""Jobs: every task the engine does is one, with a state, a named step, a fraction done and a message.

Jobs run one at a time, in the order they were asked for: the models want the whole GPU. A job's function gets
the job and calls `job.at(...)` as it goes, which is also where a cancel is noticed.
"""

from __future__ import annotations

import threading
import time
import traceback
import uuid
from dataclasses import dataclass, field
from typing import Any, Callable

STATES = ("queued", "running", "done", "failed", "cancelled")


class Cancelled(Exception):
    """The job was cancelled: raised from `Job.at` inside the job's own thread."""


class JobError(Exception):
    """A failure a person can act on. Its text is the job's message, with no traceback."""


@dataclass
class Job:
    id: str
    kind: str
    params: dict[str, Any]
    state: str = "queued"
    step: str = "Waiting its turn"
    progress: float = 0.0
    message: str = ""
    result: dict[str, Any] | None = None
    created: float = field(default_factory=time.time)
    finished: float | None = None
    # who asked for it, when that was another machine (a worker's paired one); None for this machine itself
    owner: str | None = None
    _cancel: threading.Event = field(default_factory=threading.Event, repr=False)
    _lock: threading.Lock = field(default_factory=threading.Lock, repr=False)

    def at(self, step: str | None = None, progress: float | None = None, message: str | None = None) -> None:
        """Say where the job is. Raises `Cancelled` if it was cancelled meanwhile."""
        if self._cancel.is_set():
            raise Cancelled()
        with self._lock:
            if step is not None:
                self.step = step
            if progress is not None:
                self.progress = max(0.0, min(1.0, float(progress)))
            if message is not None:
                self.message = message

    @property
    def cancelled(self) -> bool:
        return self._cancel.is_set()

    def public(self) -> dict[str, Any]:
        with self._lock:
            return {
                "id": self.id,
                "kind": self.kind,
                "state": self.state,
                "step": self.step,
                "progress": round(self.progress, 4),
                "message": self.message,
                "result": self.result,
                "created": self.created,
                "finished": self.finished,
            }


class JobStore:
    def __init__(self) -> None:
        self._jobs: dict[str, Job] = {}
        self._lock = threading.Lock()
        self._turn = threading.Semaphore(1)

    def submit(
        self,
        kind: str,
        fn: Callable[[Job], dict[str, Any] | None],
        params: dict[str, Any] | None = None,
        owner: str | None = None,
    ) -> Job:
        job = Job(id=uuid.uuid4().hex[:12], kind=kind, params=params or {}, owner=owner)
        with self._lock:
            self._jobs[job.id] = job
        threading.Thread(target=self._run, args=(job, fn), daemon=True, name=f"job-{job.id}").start()
        return job

    def _run(self, job: Job, fn: Callable[[Job], dict[str, Any] | None]) -> None:
        with self._turn:
            if job.cancelled:
                self._end(job, "cancelled", "Cancelled before it started")
                return
            with job._lock:
                job.state, job.step = "running", "Starting"
            try:
                result = fn(job)
            except Cancelled:
                self._end(job, "cancelled", "Cancelled: nothing was kept")
            except JobError as e:
                self._end(job, "failed", str(e))
            except Exception as e:  # a bug or a library's own error: its one line, the rest to the log
                traceback.print_exc()
                self._end(job, "failed", f"{type(e).__name__}: {e}")
            else:
                with job._lock:
                    job.result, job.progress = result or {}, 1.0
                self._end(job, "done", job.message or "Done")

    @staticmethod
    def _end(job: Job, state: str, message: str) -> None:
        with job._lock:
            job.state, job.message, job.finished = state, message, time.time()
            if state == "done":
                job.step = "Done"

    def get(self, job_id: str) -> Job | None:
        with self._lock:
            return self._jobs.get(job_id)

    def all(self) -> list[Job]:
        with self._lock:
            return sorted(self._jobs.values(), key=lambda j: j.created)

    def cancel(self, job_id: str) -> Job | None:
        job = self.get(job_id)
        if job and job.state in ("queued", "running"):
            job._cancel.set()
        return job

    def forget(self, job_id: str) -> bool:
        """Drop a finished job from the list. A job still going is cancelled first and kept until it ends."""
        job = self.get(job_id)
        if job is None:
            return False
        if job.state in ("queued", "running"):
            job._cancel.set()
            return False
        with self._lock:
            self._jobs.pop(job_id, None)
        return True

    def busy(self) -> bool:
        return any(j.state in ("queued", "running") for j in self.all())
