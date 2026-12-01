"""Song packages (feedpak): the manifest, the part with nothing charted, names from a file's name, and reading
and changing a pack whether it is a folder or one zipped file."""

from __future__ import annotations

import json
import os
import re
import shutil
import tempfile
import zipfile
from pathlib import Path

import yaml

from .jobs import JobError

PLAYALONG_ID = "playalong"
PLAYALONG_CHART = {
    "name": "Play along",
    "tuning": [0, 0, 0, 0, 0, 0],
    "capo": 0,
    "notes": [],
    "chords": [],
    "anchors": [],
    "handshapes": [],
    "templates": [],
}
_RESERVED = {"CON", "PRN", "AUX", "NUL", *(f"COM{i}" for i in range(1, 10)), *(f"LPT{i}" for i in range(1, 10))}


def names_from_file(stem: str) -> tuple[str, str]:
    """(title, artist) from a file's name without its ending: "Artist - Title", a leading track number dropped
    ("03 - Title", "03. Title"), underscores as spaces, and a video site's id in square brackets at the end left
    out. No " - ": the whole name is the title and the artist is empty. The same rules as the app's own."""
    # (the id first: it may hold an underscore of its own)
    s = re.sub(r"\s*\[[A-Za-z0-9_-]{11}\]\s*$", "", stem).replace("_", " ")
    s = " ".join(s.split())
    m = re.match(r"^\d{1,3}\s*(?:- |\. )\s*(.+)$", s)
    if m:
        s = m.group(1)
    if " - " in s:
        artist, title = s.split(" - ", 1)
        if artist.strip() and title.strip():
            return title.strip(), artist.strip()
    return s.strip(), ""


def safe_name(artist: str, title: str) -> str:
    """'Artist - Title' made safe for Windows, macOS and Linux file names, and unable to leave its folder."""
    name = f"{artist.strip() or 'Unknown Artist'} - {title.strip() or 'Untitled'}"
    name = re.sub(r"[/\\|]", "-", name)
    name = re.sub(r"\s*:\s*", " - ", name).replace('"', "'")
    name = "".join(c for c in name if c not in "<>?*" and ord(c) >= 0x20 and ord(c) != 0x7F)
    name = " ".join(name.split()).strip(" .")
    if not name or name.upper() in _RESERVED:
        name = f"song {name}".strip()
    return name[:150]


def manifest(title: str, artist: str, duration: float, stems: list[dict]) -> dict:
    return {
        "feedpak_version": "1.19.0",
        "title": title or "Untitled",
        # (required by the format, and empty when nobody knows: never a made-up name)
        "artist": artist or "",
        "duration": round(float(duration), 3),
        "arrangements": [
            {
                "id": PLAYALONG_ID,
                "name": "Play along",
                "file": f"arrangements/{PLAYALONG_ID}.json",
                "tuning": [0] * 6,
                "capo": 0,
            }
        ],
        "stems": stems,
    }


def write_text_files(pack: Path, man: dict, timeline: dict | None) -> None:
    (pack / "arrangements").mkdir(parents=True, exist_ok=True)
    (pack / "arrangements" / f"{PLAYALONG_ID}.json").write_text(json.dumps(PLAYALONG_CHART, indent=2) + "\n")
    if timeline is not None:
        (pack / "song_timeline.json").write_text(json.dumps(timeline, indent=1) + "\n")
        man["song_timeline"] = "song_timeline.json"
    (pack / "manifest.yaml").write_text(yaml.safe_dump(man, sort_keys=False, allow_unicode=True))


class Pack:
    """A song package on disk, a folder or one zipped file: read a member, and replace or add members whole.

    A zipped pack is rewritten beside itself and swapped in, so a reader never sees half a file.
    """

    def __init__(self, path: Path) -> None:
        self.path = Path(path)
        if self.path.is_dir():
            self.zipped = False
        elif self.path.is_file() and zipfile.is_zipfile(self.path):
            self.zipped = True
        else:
            raise JobError(f"{self.path.name} isn't a song package this engine can read")
        try:
            self.manifest = yaml.safe_load(self.read("manifest.yaml").decode("utf-8")) or {}
        except KeyError:
            raise JobError(f"{self.path.name} has no manifest.yaml, so it isn't a feedpak")
        if not isinstance(self.manifest, dict):
            raise JobError(f"{self.path.name}: its manifest isn't a list of keys")

    @staticmethod
    def _safe(name: str) -> str:
        parts = Path(name).parts
        if not name or Path(name).is_absolute() or ".." in parts:
            raise JobError(f"a file name inside the package points outside it ({name})")
        return str(Path(*parts).as_posix())

    def has(self, name: str) -> bool:
        name = self._safe(name)
        if not self.zipped:
            return (self.path / name).is_file()
        with zipfile.ZipFile(self.path) as z:
            return name in z.namelist()

    def read(self, name: str) -> bytes:
        name = self._safe(name)
        if not self.zipped:
            f = self.path / name
            if not f.is_file():
                raise KeyError(name)
            return f.read_bytes()
        with zipfile.ZipFile(self.path) as z:
            return z.read(name)

    def extract(self, name: str, to: Path) -> Path:
        """One member as a file of its own (the audio, for a model that wants a path)."""
        out = Path(to) / Path(name).name
        out.write_bytes(self.read(name))
        return out

    def full_audio(self) -> str:
        """The stem that is the whole song: `full`, else the first one."""
        stems = [s for s in self.manifest.get("stems") or [] if isinstance(s, dict) and s.get("file")]
        if not stems:
            raise JobError(f"{self.path.name} has no audio in it")
        full = next((s for s in stems if s.get("id") == "full"), stems[0])
        return str(full["file"])

    def update(self, files: dict[str, bytes], remove: tuple[str, ...] = ()) -> None:
        """Write these members (and the manifest as it is now), and take `remove` out."""
        files = {self._safe(k): v for k, v in files.items()}
        files["manifest.yaml"] = yaml.safe_dump(self.manifest, sort_keys=False, allow_unicode=True).encode("utf-8")
        gone = {self._safe(r) for r in remove}
        if not self.zipped:
            for name, data in files.items():
                f = self.path / name
                f.parent.mkdir(parents=True, exist_ok=True)
                tmp = f.with_name(f".{f.name}.part")
                tmp.write_bytes(data)
                os.replace(tmp, f)
            for name in gone:
                (self.path / name).unlink(missing_ok=True)
            return
        fd, tmp = tempfile.mkstemp(prefix=f".{self.path.name}.", suffix=".part", dir=self.path.parent)
        os.close(fd)
        try:
            with zipfile.ZipFile(self.path) as old, zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED) as new:
                for info in old.infolist():
                    if info.filename in files or info.filename in gone:
                        continue
                    # audio is compressed already: copied as stored, the rest deflated
                    kind = zipfile.ZIP_STORED if info.filename.lower().endswith((".ogg", ".mp3", ".flac", ".opus")) else zipfile.ZIP_DEFLATED
                    new.writestr(info, old.read(info.filename), compress_type=kind)
                for name, data in files.items():
                    new.writestr(name, data)
            shutil.copymode(self.path, tmp)
            os.replace(tmp, self.path)
        finally:
            Path(tmp).unlink(missing_ok=True)
