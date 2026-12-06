"""What a song is called, read from the audio file itself: its tags (title, artist, album, year, track, genres,
ISRC and the embedded cover) with tinytag, and the file's name for whatever the tags leave out. No model and no
network.

Every value carries where it came from, kept in the manifest under `metadata_sources`. A new value replaces a
stored one only when its source ranks at least as high: `user` (the person typed it), then `tag`, then `lookup`,
then `filename`. So a tag can correct a guess from the file's name, and nothing automatic can undo an edit.

Whatever the file holds, reading it never fails a job: an unsupported file, a damaged tag or a picture that will
not decode gives fewer values, not an error.
"""

from __future__ import annotations

import logging
import re
import subprocess
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from . import tools

log = logging.getLogger("songengine.metadata")

# The manifest keys this module fills (feedpak 1.19.0, section 5.1), in the order they are written.
FIELDS = ("title", "artist", "album", "album_artist", "year", "track", "disc", "genres", "isrc")
# Sources, least trusted first.
ORDER = ("filename", "lookup", "tag", "user")
SOURCES_KEY = "metadata_sources"

TEXT_CAP = 300
GENRE_CAP = 100
MAX_GENRES = 20
# The largest embedded picture looked at, and the cover written from it.
MAX_PICTURE = 20 * 1024 * 1024
COVER_SIZE = 600
COVER_FILE = "cover.jpg"

# Words a video site adds to a title, bare or in brackets ("Official Video", "(Remastered 2011)", "[HD]").
_NOISE = (
    r"official\s+music\s+video|official\s+lyric\s+video|official\s+video|official\s+audio|lyric\s+video"
    r"|remaster(?:ed)?(?:\s+\d{4})?|\d{4}\s+remaster(?:ed)?|hd|4k"
)
_NOISE_BRACKETED = re.compile(rf"\s*[\(\[]\s*(?:{_NOISE})\s*[\)\]]", re.I)
# The same words with no brackets, each only after other words ("A Song Official Audio", "A Song 2020 Remaster"),
# and "HD" or "4K" only as the last word.
_NOISE_BARE = re.compile(
    r"\s+(?:official\s+music\s+video|official\s+lyric\s+video|official\s+video|official\s+audio|lyric\s+video"
    r"|\d{4}\s+remaster(?:ed)?|remaster(?:ed)?(?:\s+\d{4})?)\b"
    r"|\s+(?:hd|4k)$",
    re.I,
)
_VIDEO_ID = re.compile(r"\s*\[[A-Za-z0-9_-]{11}\]\s*$")
_TRACK_PREFIX = re.compile(r"^(\d{1,3})\s*(?:- |\. )\s*(.+)$")
_ISRC = re.compile(r"^[A-Z]{2}[A-Z0-9]{3}[0-9]{7}$")


@dataclass
class Found:
    """What one source says: values by manifest key (only the ones it has), and an embedded picture as found."""

    values: dict[str, Any] = field(default_factory=dict)
    picture: bytes | None = None


# -- cleaning ----------------------------------------------------------------------------------------------------


def clean_text(value: Any, cap: int = TEXT_CAP) -> str:
    """One line of text: control characters out, runs of space made one, trimmed, and cut at `cap` characters."""
    if value is None:
        return ""
    s = "".join(c if (ord(c) >= 0x20 and ord(c) != 0x7F) else " " for c in str(value))
    return " ".join(s.split())[:cap].strip()


def clean_year(value: Any) -> int | None:
    """The year from "2019", "2019-05-17" or "17.05.2019": the first four digits that make a year from 1000 to
    2999."""
    m = re.search(r"(?<!\d)([12]\d{3})(?!\d)", str(value or ""))
    return int(m.group(1)) if m else None


def clean_number(value: Any) -> int | None:
    """A track or disc number, 1 or more: "3", "03" or "3/12"."""
    m = re.match(r"\s*(\d{1,4})", str(value or ""))
    n = int(m.group(1)) if m else 0
    return n if n >= 1 else None


def clean_genres(values: list[Any]) -> list[str]:
    """Genres as a list: each value split on ";" and "/", cleaned, without repeats, at most 20 of them."""
    out: list[str] = []
    for value in values:
        for part in re.split(r"[;/]", str(value or "")):
            g = clean_text(part, GENRE_CAP)
            if g and g.lower() not in (x.lower() for x in out):
                out.append(g)
    return out[:MAX_GENRES]


def clean_isrc(value: Any) -> str:
    """An ISRC in the 12-character form the manifest takes ("US-ABC-19-00042" -> "USABC1900042"), or ""."""
    s = re.sub(r"[\s-]", "", str(value or "")).upper()
    return s if _ISRC.match(s) else ""


# -- the file's tags ---------------------------------------------------------------------------------------------


def read_tags(path: Path) -> Found:
    """The file's own tags. Never raises: a file tinytag cannot read gives nothing, and one line in the log."""
    path = Path(path)
    try:
        from tinytag import TinyTag

        if not TinyTag.is_supported(str(path)):
            return Found()
        tag = TinyTag.get(str(path), image=True)
    except Exception as e:  # (tinytag's own errors, and whatever a damaged file makes it raise)
        log.info("%s: its tags couldn't be read (%s: %s)", path.name, type(e).__name__, str(e)[:120])
        return Found()
    try:
        other = tag.other or {}
        v: dict[str, Any] = {}
        for key, raw in (("title", tag.title), ("artist", tag.artist), ("album", tag.album)):
            text = clean_text(raw)
            if text:
                v[key] = text
        album_artist = clean_text(tag.albumartist)
        # (only when it says something the artist doesn't)
        if album_artist and album_artist.lower() != v.get("artist", "").lower():
            v["album_artist"] = album_artist
        year = clean_year(tag.year)
        if year:
            v["year"] = year
        for key, raw in (("track", tag.track), ("disc", tag.disc)):
            n = clean_number(raw)
            if n:
                v[key] = n
        genres = clean_genres([tag.genre, *(other.get("genre") or [])])
        if genres:
            v["genres"] = genres
        isrc = next((c for c in (clean_isrc(i) for i in other.get("isrc") or []) if c), "")
        if isrc:
            v["isrc"] = isrc
        images = tag.images
        image = images.front_cover or images.any
        picture = bytes(image.data) if image is not None and image.data else None
        if picture is not None and len(picture) > MAX_PICTURE:
            log.info("%s: its picture is %d bytes, too large to use", path.name, len(picture))
            picture = None
        return Found(v, picture)
    except Exception as e:
        log.info("%s: its tags couldn't be used (%s: %s)", path.name, type(e).__name__, str(e)[:120])
        return Found()


# -- the file's name ---------------------------------------------------------------------------------------------


def from_filename(stem: str) -> Found:
    """Title, artist and track number from a file's name without its ending.

    A video site's 11-character id in square brackets at the end is dropped, underscores become spaces, and the
    words such sites add ("Official Video", "(Remastered 2011)", "[HD]") are taken out. A leading "03 - " or
    "03. " is the track number. With " - " in what is left, the part before the first one is the artist; without,
    it is all the title."""
    # (the id first: it may hold an underscore of its own)
    s = _VIDEO_ID.sub("", stem).replace("_", " ")
    s = _NOISE_BRACKETED.sub("", s)
    # (twice: taking one phrase out can leave another as the last word)
    s = _NOISE_BARE.sub("", _NOISE_BARE.sub("", s))
    s = " ".join(s.split()).strip(" -.,")
    v: dict[str, Any] = {}
    m = _TRACK_PREFIX.match(s)
    if m:
        v["track"] = int(m.group(1)) or None
        s = m.group(2).strip()
        if v["track"] is None:
            del v["track"]
    artist, title = "", s
    if " - " in s:
        a, t = s.split(" - ", 1)
        if a.strip() and t.strip():
            artist, title = a.strip(" -.,"), t.strip(" -.,")
    title, artist = clean_text(title), clean_text(artist)
    if title:
        v["title"] = title
    if artist:
        v["artist"] = artist
    return Found(v)


# -- putting sources together ------------------------------------------------------------------------------------


def rank(source: str | None) -> int:
    """How far a source is trusted. A value with no recorded source is someone's own work (a pack from elsewhere,
    or one edited by hand), so it ranks with `user`: nothing automatic replaces it."""
    return ORDER.index(source) if source in ORDER else ORDER.index("user")


def merge(values: dict[str, Any], sources: dict[str, str], new: dict[str, Any], source: str) -> None:
    """Put `new` (from `source`) into `values`, each field only where nothing is stored or what is stored came
    from a source ranked no higher. `values` and `sources` are changed in place."""
    if source not in ORDER:
        raise ValueError(f"unknown source {source!r}")
    for key in FIELDS:
        value = new.get(key)
        if value in (None, "", []):
            continue
        stored = values.get(key)
        if stored in (None, "", []) or rank(source) >= rank(sources.get(key)):
            values[key] = value
            sources[key] = source


def describe(
    source_file: Path,
    user: dict[str, Any] | None = None,
    name: str | None = None,
    lookup: dict[str, Any] | None = None,
) -> tuple[dict[str, Any], dict[str, str], bytes | None]:
    """Everything known about a song from its audio file: (values, where each came from, the embedded picture).

    `name` is the file's name when the file on disk has another (an upload); `user` is what the person gave;
    `lookup` is what was found by looking the song up (the page it was downloaded from), which ranks under the
    file's own tags and over its name."""
    values: dict[str, Any] = {}
    sources: dict[str, str] = {}
    stem = Path(name).stem if name else Path(source_file).stem
    merge(values, sources, from_filename(stem).values, "filename")
    found = {k: (clean_text(v) if isinstance(v, str) else v) for k, v in (lookup or {}).items()}
    merge(values, sources, found, "lookup")
    tags = read_tags(source_file)
    merge(values, sources, tags.values, "tag")
    given = {k: (clean_text(v) if isinstance(v, str) else v) for k, v in (user or {}).items()}
    merge(values, sources, given, "user")
    return values, sources, tags.picture


def apply(manifest: dict[str, Any], values: dict[str, Any], sources: dict[str, str]) -> None:
    """Write the values and their sources into a manifest. A field with no value is left out, except the two the
    format requires: `title` (the placeholder "Untitled") and `artist` (empty, never a made-up name)."""
    for key in FIELDS:
        if values.get(key) not in (None, "", []):
            manifest[key] = values[key]
    manifest["title"] = manifest.get("title") or "Untitled"
    manifest["artist"] = manifest.get("artist") or ""
    kept = {k: sources[k] for k in FIELDS if k in sources and values.get(k) not in (None, "", [])}
    if kept:
        manifest[SOURCES_KEY] = kept


def stored(manifest: dict[str, Any]) -> tuple[dict[str, Any], dict[str, str]]:
    """The values and sources a manifest already has (for a second look at a song that exists)."""
    values = {k: manifest[k] for k in FIELDS if manifest.get(k) not in (None, "", [])}
    raw = manifest.get(SOURCES_KEY)
    sources = {k: str(v) for k, v in raw.items() if k in FIELDS and v in ORDER} if isinstance(raw, dict) else {}
    return values, sources


# -- the cover ---------------------------------------------------------------------------------------------------


def cover_jpeg(picture: bytes | None) -> bytes | None:
    """An embedded picture as the cover the library shows: its middle square, 600 by 600, JPEG. None when there
    is no picture, it is too large, FFmpeg is missing or it will not decode. Never raises."""
    ffmpeg = tools.ffmpeg() if picture and len(picture) <= MAX_PICTURE else None
    if ffmpeg is None:
        return None
    try:
        run = subprocess.run(
            [
                ffmpeg, "-v", "error", "-i", "pipe:0", "-frames:v", "1",
                "-vf", f"crop='min(iw,ih)':'min(iw,ih)',scale={COVER_SIZE}:{COVER_SIZE}",
                "-q:v", "3", "-f", "image2pipe", "-c:v", "mjpeg", "pipe:1",
            ],  # fmt: skip
            input=picture,
            capture_output=True,
            timeout=30,
        )
    except (OSError, subprocess.SubprocessError) as e:
        log.info("a cover couldn't be made (%s)", type(e).__name__)
        return None
    data = run.stdout
    # (a JPEG starts FF D8 and ends FF D9: anything else is not a picture FFmpeg finished)
    if run.returncode != 0 or len(data) < 100 or data[:2] != b"\xff\xd8" or data[-2:] != b"\xff\xd9":
        return None
    return data
