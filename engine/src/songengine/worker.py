"""A worker: the engine answering another machine the person owns.

The other machine pairs once with a code this one shows, and gets a token. With the token it uploads a song's
audio, starts a job on it, follows it, downloads the finished song as one file, and the worker then deletes both
the audio and the song. Nothing a job touched is kept here.

Tokens are kept as hashes in `<home>/worker.json`. The audio and results live under `<home>/work/` only while a
job needs them, and that folder is emptied whenever the worker starts.
"""

from __future__ import annotations

import hashlib
import hmac
import json
import os
import secrets
import shutil
import threading
import time
import zipfile
from pathlib import Path

from .jobs import JobError

MAX_UPLOAD = 600 * 1024 * 1024
WRONG_CODES = 5


def default_home() -> Path:
    return Path(os.environ.get("SONGENGINE_HOME") or Path.home() / ".songengine")


class Worker:
    def __init__(self, home: Path | None = None, announce=print) -> None:
        self.home = Path(home or default_home())
        self.work = self.home / "work"
        self.announce = announce
        self._lock = threading.Lock()
        shutil.rmtree(self.work, ignore_errors=True)  # (whatever a crash left: nothing is kept between runs)
        self.work.mkdir(parents=True, exist_ok=True)
        try:
            os.chmod(self.home, 0o700)
        except OSError:
            pass
        self._tokens: dict[str, dict] = {}
        self._file = self.home / "worker.json"
        if self._file.is_file():
            try:
                self._tokens = json.loads(self._file.read_text()).get("tokens", {})
            except (ValueError, OSError):
                self._tokens = {}
        self._wrong = 0
        self.code = ""
        self.new_code()

    # -- pairing -----------------------------------------------------------------------------------------------

    def new_code(self) -> str:
        self.code = f"{secrets.randbelow(1_000_000):06d}"
        self._wrong = 0
        self.announce(f"Pairing code: {self.code}   (type it in quickRS, Settings > Library > Song engine)")
        return self.code

    @staticmethod
    def _hash(token: str) -> str:
        return hashlib.sha256(token.encode("utf-8")).hexdigest()

    def pair(self, code: str, name: str) -> str:
        """Trade the code shown here for a token. A code works once; after a few wrong ones it is replaced."""
        with self._lock:
            if not hmac.compare_digest(str(code).strip(), self.code):
                self._wrong += 1
                if self._wrong >= WRONG_CODES:
                    self.new_code()
                    raise JobError("That code is wrong, and after several tries the worker made a new one: read it again")
                raise JobError("That pairing code is wrong")
            token = secrets.token_hex(32)
            self._tokens[self._hash(token)] = {"name": str(name)[:80] or "quickRS", "paired": int(time.time())}
            self._save()
            self.new_code()
            self.announce(f"Paired with {self._tokens[self._hash(token)]['name']}")
            return token

    def _save(self) -> None:
        tmp = self._file.with_suffix(".part")
        tmp.write_text(json.dumps({"tokens": self._tokens}, indent=1))
        os.chmod(tmp, 0o600)
        os.replace(tmp, self._file)

    def allowed(self, token: str | None) -> bool:
        if not token:
            return False
        return any(hmac.compare_digest(self._hash(token), h) for h in self._tokens)

    def paired(self) -> list[str]:
        return [t["name"] for t in self._tokens.values()]

    def unpair_all(self) -> None:
        with self._lock:
            self._tokens = {}
            self._save()

    # -- a job's files -------------------------------------------------------------------------------------------

    def new_upload(self, name: str, stream, length: int) -> str:
        """Take a song's audio from a request body into a folder of its own. Returns its id."""
        if not 0 < length <= MAX_UPLOAD:
            raise JobError(f"an upload must say its size, and be under {MAX_UPLOAD // (1024 * 1024)} MB")
        # the name is only used as a file name inside this upload's own folder
        safe = "".join(c for c in Path(name or "song").name if c.isalnum() or c in " ._-()[]'&,").strip(" .") or "song"
        uid = secrets.token_hex(8)
        folder = self.work / uid / "in"
        folder.mkdir(parents=True)
        left = length
        with open(folder / safe[:150], "wb") as f:
            while left > 0:
                chunk = stream.read(min(1 << 20, left))
                if not chunk:
                    break
                f.write(chunk)
                left -= len(chunk)
        if left:
            self.clean(uid)
            raise JobError("the upload broke off part-way")
        return uid

    def audio_of(self, uid: str) -> Path:
        folder = self._folder(uid) / "in"
        files = sorted(folder.iterdir()) if folder.is_dir() else []
        if not files:
            raise JobError("that upload isn't here (it was used, cancelled, or the worker restarted)")
        return files[0]

    def out_dir(self, uid: str) -> Path:
        return self._folder(uid) / "out"

    def _folder(self, uid: str) -> Path:
        if not (uid and all(c in "0123456789abcdef" for c in uid) and len(uid) == 16):
            raise JobError("no such upload")
        return self.work / uid

    def zip_result(self, uid: str) -> tuple[Path, str]:
        """The finished song as one zipped feedpak file. Returns (the file, the song's file name)."""
        out = self.out_dir(uid)
        packs = [p for p in out.iterdir() if p.is_dir() and p.suffix == ".feedpak"] if out.is_dir() else []
        if not packs:
            raise JobError("that job made no song to collect")
        pack = packs[0]
        dest = self._folder(uid) / "result.zip"
        if not dest.is_file():
            tmp = dest.with_suffix(".part")
            with zipfile.ZipFile(tmp, "w") as z:
                for f in sorted(pack.rglob("*")):
                    if f.is_file():
                        stored = f.suffix.lower() in (".ogg", ".mp3", ".flac", ".opus", ".jpg", ".png")
                        z.write(f, f.relative_to(pack).as_posix(), zipfile.ZIP_STORED if stored else zipfile.ZIP_DEFLATED)
            os.replace(tmp, dest)
        return dest, pack.name

    def clean(self, uid: str) -> None:
        """Delete everything of one upload: its audio, and the song made from it."""
        try:
            shutil.rmtree(self._folder(uid), ignore_errors=True)
        except JobError:
            pass

    def holding(self) -> list[str]:
        """The uploads still here (for the tests, and `/v1/health`)."""
        return sorted(p.name for p in self.work.iterdir()) if self.work.is_dir() else []
