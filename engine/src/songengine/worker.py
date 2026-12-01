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
import ipaddress
import secrets
import shutil
import socket
import threading
import time
import zipfile
from pathlib import Path

from .jobs import JobError

MAX_UPLOAD = 600 * 1024 * 1024
WRONG_CODES = 5


DEFAULT_PORT = 47616


def default_home() -> Path:
    return Path(os.environ.get("SONGENGINE_HOME") or Path.home() / ".songengine")


def addresses() -> list[str]:
    """This machine's addresses on its own network, the one it reaches other machines from first. Found without
    sending anything: a UDP socket is pointed at an address reserved for documentation and asked which of this
    machine's addresses it would use, and the machine's own name is looked up. Empty when it is on no network."""
    found: list[str] = []
    for family, probe in ((socket.AF_INET, "192.0.2.1"), (socket.AF_INET6, "2001:db8::1")):
        try:
            with socket.socket(family, socket.SOCK_DGRAM) as s:
                s.connect((probe, 9))  # (no packet leaves: UDP only notes where it would go)
                found.append(s.getsockname()[0])
        except OSError:
            pass
    try:
        found += [info[4][0] for info in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET)]
    except OSError:
        pass
    out: list[str] = []
    for a in found:
        try:
            ip = ipaddress.ip_address(a.split("%")[0])
        except ValueError:
            continue
        # only an address another machine on a home network can use, and only IPv4 (what people type)
        if ip.version == 4 and not ip.is_loopback and not ip.is_unspecified and str(ip) not in out:
            out.append(str(ip))
    return out


def local_name() -> str:
    """This machine's name as other machines on a home network may know it ("spark.local"), or ""."""
    name = socket.gethostname().split(".")[0].strip()
    return f"{name}.local" if name and name.lower() != "localhost" else ""


def pairing_message(code: str, found: list[str], name: str = "", port: int = DEFAULT_PORT, why: str = "") -> str:
    """What the worker shows for pairing: where to type it in quickRS, this machine's address and the code.
    `why` leads it when this is not the first code ("Paired with ...", "Several wrong codes ...")."""
    tail = "" if port == DEFAULT_PORT else f":{port}"
    if found:
        address = found[0] + tail
        others = [a + tail for a in found[1:]] + ([name + tail] if name else [])
        if others:
            address += f"   (or {', '.join(others)})"
    else:
        address = "not found: look up this machine's address in its network settings"
    head = "To pair, in quickRS: Settings > Library > Song engine > A worker on another computer"
    if why:
        head = f"{why}\nTo pair another computer, the same place in quickRS:"
    return f"{head}\n  Address: {address}\n  Code:    {code}"


class Worker:
    def __init__(self, home: Path | None = None, announce=print, port: int = DEFAULT_PORT, keep_work: bool = False) -> None:
        self.port = port
        self.home = Path(home or default_home())
        self.work = self.home / "work"
        self.announce = announce
        self._lock = threading.Lock()
        # (whatever a crash left: nothing is kept between runs. `keep_work`: this is only a look at the list of
        # paired machines, beside a worker that may be running, whose files are not this one's to delete)
        if not keep_work:
            shutil.rmtree(self.work, ignore_errors=True)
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
        # which paired machine sent each upload (by its key in the list)
        self._owners: dict[str, str | None] = {}
        self.code = ""
        if keep_work:
            return
        self.new_code()

    # -- pairing -----------------------------------------------------------------------------------------------

    def new_code(self, why: str = "") -> str:
        """Make the code to pair with and show it. `why`: what happened to the last one, when there was one."""
        self.code = f"{secrets.randbelow(1_000_000):06d}"
        self._wrong = 0
        self.announce(pairing_message(self.code, addresses(), local_name(), self.port, why))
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
                    self.new_code("Several wrong codes were tried, so the code was changed.")
                    raise JobError("That code is wrong, and after several tries the worker made a new one: read it again")
                raise JobError("That pairing code is wrong")
            token = secrets.token_hex(32)
            # (the other machine's name is shown in this terminal: printable characters only)
            shown = "".join(c for c in str(name) if c.isprintable())[:80].strip() or "quickRS"
            self._tokens[self._hash(token)] = {"name": shown, "paired": int(time.time())}
            self._save()
            # a code works once: said after who it paired, with the next one
            self.new_code(f"Paired with {shown}. That code is used up.")
            return token

    def _save(self) -> None:
        tmp = self._file.with_suffix(".part")
        tmp.write_text(json.dumps({"tokens": self._tokens}, indent=1))
        os.chmod(tmp, 0o600)
        os.replace(tmp, self._file)

    def _reload(self) -> None:
        """Take up a change made to the list by another run of the engine (`serve --unpair` while this one is
        up): the file is read again when it is newer than what this run last saw."""
        try:
            stamp = self._file.stat().st_mtime_ns
        except OSError:
            stamp = 0
        if stamp != getattr(self, "_stamp", None):
            self._stamp = stamp
            try:
                self._tokens = json.loads(self._file.read_text()).get("tokens", {}) if stamp else {}
            except (ValueError, OSError):
                pass

    def who(self, token: str | None) -> str | None:
        """Which paired machine a token is: its key in the list (a hash, never the token), or None."""
        if not token:
            return None
        with self._lock:
            self._reload()
            mine = self._hash(token)
            return next((h for h in self._tokens if hmac.compare_digest(mine, h)), None)

    def allowed(self, token: str | None) -> bool:
        return self.who(token) is not None

    def paired(self) -> list[str]:
        with self._lock:
            self._reload()
            return [t["name"] for t in self._tokens.values()]

    def unpair_all(self) -> None:
        with self._lock:
            self._tokens = {}
            self._save()

    def unpair(self, name: str) -> int:
        """Forget every paired machine of this name (as it is shown in the list). Returns how many."""
        with self._lock:
            self._reload()
            gone = [h for h, t in self._tokens.items() if t.get("name") == name]
            for h in gone:
                del self._tokens[h]
            if gone:
                self._save()
            return len(gone)

    # -- a job's files -------------------------------------------------------------------------------------------

    def new_upload(self, name: str, stream, length: int, owner: str | None = None) -> str:
        """Take a song's audio from a request body into a folder of its own. Returns its id. `owner`: the paired
        machine that sent it, which alone may start a job on it."""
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
        self._owners[uid] = owner
        return uid

    def owner_of(self, uid: str) -> str | None:
        return self._owners.get(uid)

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
