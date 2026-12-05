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
    # what it is about, for the log: a file's or a song's name
    subject: str = ""
    started: float | None = None
    # notes written so far, by stem, while a transcription runs (the app shows them arriving: plan item 13), and how
    # far each stem has been written (0..1)
    notes: dict[str, list] = field(default_factory=dict)
    notes_done: dict[str, float] = field(default_factory=dict)
    # each step it has been at, with when that began (for the log: `step_words`)
    steps: list[tuple[str, float]] = field(default_factory=list, repr=False)
    # told of each new step as it begins (the store's, for the log)
    _on_step: Callable[[Job, str], None] | None = field(default=None, repr=False)
    _cancel: threading.Event = field(default_factory=threading.Event, repr=False)
    _lock: threading.Lock = field(default_factory=threading.Lock, repr=False)

    def at(self, step: str | None = None, progress: float | None = None, message: str | None = None) -> None:
        """Say where the job is. Raises `Cancelled` if it was cancelled meanwhile."""
        if self._cancel.is_set():
            raise Cancelled()
        began = False
        with self._lock:
            if step is not None:
                began = not self.steps or self.steps[-1][0] != step
                if began:
                    self.steps.append((step, time.time()))
                self.step = step
            if progress is not None:
                self.progress = max(0.0, min(1.0, float(progress)))
            if message is not None:
                self.message = message
        # (outside the lock: the log may be slow, and must not hold up whoever asks how the job is doing)
        if began and self._on_step is not None:
            self._on_step(self, step)

    def say(self, what: str) -> None:
        """A line for the log beside the steps: how far a long step has got, or what it is waiting on."""
        if self._on_step is not None:
            self._on_step(self, what)

    def add_notes(self, stem: str, notes: list, done: float) -> None:
        """Publish a stem's notes written so far (start, end, pitch, loudness each), and how far it is."""
        with self._lock:
            self.notes.setdefault(stem, []).extend([round(a, 3), round(b, 3), int(p), round(v, 2)] for a, b, p, v in notes)
            self.notes_done[stem] = max(0.0, min(1.0, float(done)))

    def set_notes(self, stem: str, notes: list, done: float) -> None:
        """Publish a stem's notes in place of those published before (a server that told what it heard on the way,
        then sent the finished notes), and how far it is."""
        with self._lock:
            self.notes[stem] = [[round(a, 3), round(b, 3), int(p), round(v, 2)] for a, b, p, v in notes]
            self.notes_done[stem] = max(0.0, min(1.0, float(done)))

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
                **({"notes": self.notes, "notes_done": self.notes_done} if self.notes_done else {}),
            }


# What each kind of job is called in the log.
KINDS = {
    "import": "Add a song",
    "beats": "Find the beats",
    "beats_undo": "Undo the beats",
    "tags": "Read the tags",
    "download": "Download",
    "transcribe": "Write the notes",
}


def log_line(job: Job, what: str, now: float | None = None) -> str:
    """One line of the log for a job: the time, what it is, its song, who asked, and what happened.
    `10:42:07  Add a song "A Song.mp3" for nates-mac: done in 14.2 s`"""
    clock = time.strftime("%H:%M:%S", time.localtime(time.time() if now is None else now))
    name = f' "{job.subject}"' if job.subject else ""
    who = f" for {job.owner}" if job.owner else ""
    return f"{clock}  {KINDS.get(job.kind, job.kind)}{name}{who}: {what}"


def step_words(job: Job, now: float) -> str:
    """How long each step of a job took, in the order they began: `reading the audio 0.4 s, finding the beats 3.1 s`.
    A step the job came back to is counted once, with all its time. Nothing for a job that named no step."""
    took: dict[str, float] = {}
    for (name, began), (_, until) in zip(job.steps, [*job.steps[1:], ("", now)]):
        took[name] = took.get(name, 0.0) + max(0.0, until - began)
    return ", ".join(f"{name[:1].lower()}{name[1:]} {t:.1f} s" for name, t in took.items())


def ended_words(job: Job, state: str, message: str, now: float) -> str:
    """How a job ended, for the log: how long it worked (and how long it waited its turn first, when it did), and how
    long each of its steps took when it had more than one."""
    worked = now - (job.started if job.started is not None else now)
    waited = (job.started if job.started is not None else now) - job.created
    took = f"{worked:.1f} s" + (f" (after waiting {waited:.0f} s)" if waited >= 1 else "")
    if state == "done":
        return f"done in {took}" + (f": {step_words(job, now)}" if len(job.steps) > 1 else "")
    if state == "cancelled":
        return f"cancelled after {took}" if job.started is not None else "cancelled before it started"
    return f"didn't work after {took}: {message}"


class JobStore:
    """`log`: where a line goes when a job arrives, at each step it begins, and when it ends (a worker prints
    them)."""

    def __init__(self, log: Callable[[str], None] | None = None) -> None:
        self._jobs: dict[str, Job] = {}
        self._lock = threading.Lock()
        self._turn = threading.Semaphore(1)
        self._log = log

    def _say(self, job: Job, what: str) -> None:
        if self._log is not None:
            try:
                self._log(log_line(job, what))
            except Exception:  # (a closed terminal must not stop a job)
                pass

    def submit(
        self,
        kind: str,
        fn: Callable[[Job], dict[str, Any] | None],
        params: dict[str, Any] | None = None,
        owner: str | None = None,
        subject: str = "",
    ) -> Job:
        job = Job(id=uuid.uuid4().hex[:12], kind=kind, params=params or {}, owner=owner, subject=subject)
        job._on_step = self._say
        with self._lock:
            ahead = sum(1 for j in self._jobs.values() if j.state in ("queued", "running"))
            self._jobs[job.id] = job
        self._say(job, "received" + (f", waiting behind {ahead} other job{'s' if ahead > 1 else ''}" if ahead else ""))
        threading.Thread(target=self._run, args=(job, fn), daemon=True, name=f"job-{job.id}").start()
        return job

    def _run(self, job: Job, fn: Callable[[Job], dict[str, Any] | None]) -> None:
        with self._turn:
            if job.cancelled:
                self._end(job, "cancelled", "Cancelled before it started")
                return
            with job._lock:
                job.state, job.step, job.started = "running", "Starting", time.time()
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

    def _end(self, job: Job, state: str, message: str) -> None:
        now = time.time()
        with job._lock:
            job.state, job.message, job.finished = state, message, now
            if state == "done":
                job.step = "Done"
        self._say(job, ended_words(job, state, message, now))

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
