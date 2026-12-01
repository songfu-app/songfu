"""Finding a song online and fetching its audio, with yt-dlp (The Unlicense). Needs the `online` extra.

Two things only: a search of YouTube or SoundCloud by the words a person typed, and the download of one result's
audio into a folder, as the site serves it (FFmpeg reads it afterwards, like any other file). The address to fetch
must be one of those two sites': this is not a general downloader.

The person is responsible for having the right to use what they download; the app says so before the first one.
Sites change, and then yt-dlp fails until it is updated: such a failure is reported as the site's, with the reason.
"""

from __future__ import annotations

import importlib.util
import re
import shutil
import sysconfig
from pathlib import Path
from typing import Any, Callable
from urllib.parse import urlparse

from .jobs import Cancelled, Job, JobError

# The sites searched: what the person calls them, and yt-dlp's search word for each.
SITES = {"youtube": ("YouTube", "ytsearch"), "soundcloud": ("SoundCloud", "scsearch")}
# The hosts a download may come from.
HOSTS = ("youtube.com", "youtu.be", "soundcloud.com")
MAX_RESULTS = 20
# The largest file fetched (an hour of audio is under 100 MB; this stops a video or a day-long stream).
MAX_BYTES = 600 * 1024 * 1024
# The longest thing imported as a song.
MAX_SECONDS = 60 * 60


def installed() -> bool:
    return importlib.util.find_spec("yt_dlp") is not None


def _need() -> None:
    if not installed():
        raise JobError("This engine was installed without online search. Install it with: uv sync --extra online")


def _deno() -> str | None:
    """Where Deno is: on the PATH, or beside this Python (the `deno` package the online extra installs puts it
    there, and yt-dlp looks there too)."""
    found = shutil.which("deno")
    if found:
        return found
    for name in ("deno", "deno.exe"):
        beside = Path(sysconfig.get_path("scripts")) / name
        if beside.is_file():
            return str(beside)
    return None


def youtube_needs() -> str | None:
    """What this engine lacks for YouTube's audio, in words, or None. YouTube answers a download with a
    JavaScript challenge: yt-dlp solves it with the scripts in the `yt-dlp-ejs` package, run by Deno (the one
    runtime yt-dlp uses unasked, because it can be kept from the network and the disk). The online extra installs
    both; an engine installed before it did lacks them."""
    lacks = [n for n, there in (("its challenge scripts", importlib.util.find_spec("yt_dlp_ejs") is not None), ("Deno", _deno() is not None)) if not there]
    if lacks:
        return f"YouTube now needs more than this engine has ({' and '.join(lacks)}): install it with uv sync --extra online"
    return None


def _refused(reason: str) -> bool:
    """Is this yt-dlp's reason the one a missing challenge solver gives (a refusal of the audio itself)?"""
    r = reason.lower()
    return "403" in r or "challenge" in r or "requested format is not available" in r


def site_of(url: str) -> str | None:
    """Which of the two sites an address is on ("youtube", "soundcloud"), or None: only https, only their hosts."""
    try:
        u = urlparse(str(url))
    except ValueError:
        return None
    host = (u.hostname or "").lower()
    if u.scheme != "https" or not host:
        return None
    for h in HOSTS:
        if host == h or host.endswith("." + h):
            return "soundcloud" if "soundcloud" in h else "youtube"
    return None


def _why(e: Exception) -> str:
    """yt-dlp's reason, without its "ERROR:" and colour codes, in one line."""
    s = re.sub(r"\x1b\[[0-9;]*m", "", str(e))
    s = re.sub(r"^\s*ERROR:\s*", "", s).strip()
    return " ".join(s.split())[:220] or type(e).__name__


def _hit(entry: dict[str, Any], site: str) -> dict[str, Any] | None:
    url = entry.get("webpage_url") or entry.get("url")
    if not isinstance(url, str) or site_of(url) is None:
        return None
    title = " ".join(str(entry.get("title") or "").split())
    if not title:
        return None
    duration = entry.get("duration")
    return {
        "site": site,
        "id": str(entry.get("id") or ""),
        "title": title[:300],
        "channel": " ".join(str(entry.get("channel") or entry.get("uploader") or "").split())[:200],
        "duration": round(float(duration), 1) if isinstance(duration, (int, float)) and duration > 0 else None,
        "url": url,
    }


def search(query: str, site: str = "youtube", limit: int = 10, extract: Callable[[str, dict], dict] | None = None) -> list[dict[str, Any]]:
    """The first results for `query` on a site: title, channel, length and address of each. Nothing is fetched
    but the list. `extract` stands in for yt-dlp in tests: (what to look up, options) -> its answer."""
    query = " ".join(str(query).split())
    if not query:
        raise JobError("Type something to search for")
    if site not in SITES:
        raise JobError(f"Search covers {' and '.join(n for n, _ in SITES.values())}, not {str(site)[:40]!r}")
    limit = max(1, min(int(limit), MAX_RESULTS))
    name, word = SITES[site]
    opts = {"quiet": True, "no_warnings": True, "skip_download": True, "extract_flat": True, "noplaylist": True}
    try:
        info = (extract or _extract)(f"{word}{limit}:{query[:200]}", opts)
    except JobError:
        raise
    except Exception as e:
        raise JobError(f"{name} didn't answer the search ({_why(e)})")
    entries = (info or {}).get("entries") or []
    hits = [h for h in (_hit(e, site) for e in entries if isinstance(e, dict)) if h]
    return hits[:limit]


def names(found: dict[str, Any]) -> dict[str, str]:
    """What a download says the song is called, for the importer: the site's own track and artist when it has
    them (a music catalogue's entry), else what the page's title gives by the file-name rules. The channel is not
    taken for the artist: it is often someone else's."""
    from . import metadata

    if found.get("track") and found.get("artist"):
        return {"title": str(found["track"]), "artist": str(found["artist"])}
    title = " ".join(str(found.get("title") or "").split())
    # the dashes and marks pages use between artist and title, as the plain " - " the file-name rules know
    title = re.sub(r"\s+[\u2013\u2014~|]\s+", " - ", title)
    # "Artist: Title", only when the channel bears the name out (else "Symphony No. 5: Allegro" would lose its head)
    if " - " not in title and ": " in title:
        head, rest = title.split(": ", 1)
        channel = str(found.get("channel") or "").lower()
        if head.strip() and rest.strip() and head.strip().lower() in channel:
            title = f"{head.strip()} - {rest.strip()}"
    v = metadata.from_filename(title).values
    return {k: str(v[k]) for k in ("title", "artist") if v.get(k)}


def _extract(what: str, opts: dict) -> dict:
    _need()
    import yt_dlp

    with yt_dlp.YoutubeDL(opts) as ydl:
        return ydl.extract_info(what, download=False) or {}


def download(
    job: Job,
    url: str,
    to_dir: Path,
    fetch: Callable[[str, dict], dict] | None = None,
    needs: Callable[[], str | None] | None = None,
) -> dict[str, Any]:
    """Fetch one result's audio into `to_dir`. Returns where it is and what the site says it is. Nothing is left
    behind when it fails or is cancelled. `fetch` stands in for yt-dlp in tests: (address, options) -> its info,
    with the file written at `info["filepath"]`; `needs` stands in for `youtube_needs`."""
    site = site_of(url)
    if site is None:
        raise JobError("That address isn't a YouTube or SoundCloud page, and this engine fetches from nowhere else")
    name = SITES[site][0]
    to_dir = Path(to_dir)
    to_dir.mkdir(parents=True, exist_ok=True)
    before = {p.name for p in to_dir.iterdir()}
    job.at(f"Downloading from {name}", 0.02)

    def hook(d: dict) -> None:
        total = d.get("total_bytes") or d.get("total_bytes_estimate") or 0
        if d.get("status") == "downloading" and total:
            job.at(progress=0.02 + 0.96 * min(1.0, (d.get("downloaded_bytes") or 0) / total))  # (a cancel raises here)

    def too_long(info: dict, *_a, **_k) -> str | None:
        d = info.get("duration")
        if isinstance(d, (int, float)) and d > MAX_SECONDS:
            return f"it is {int(d // 60)} minutes long, and a song is at most {MAX_SECONDS // 60}"
        if info.get("is_live"):
            return "it is a live stream, not a recording"
        return None

    opts = {
        "quiet": True,
        "no_warnings": True,
        "noprogress": True,
        "noplaylist": True,
        "format": "bestaudio/best",
        # (the title cut to 150 bytes, then the site's id: the importer's name rules take the id off again)
        "outtmpl": str(to_dir / "%(title).150B [%(id)s].%(ext)s"),
        "max_filesize": MAX_BYTES,
        "match_filter": too_long,
        "progress_hooks": [hook],
        "overwrites": True,
        "continuedl": False,
        "writethumbnail": False,
    }

    def clean() -> None:
        for p in to_dir.iterdir():
            if p.name not in before:
                p.unlink(missing_ok=True)

    try:
        info = (fetch or _fetch)(url, opts)
    except Cancelled:
        clean()
        raise
    except JobError:
        clean()
        raise
    except Exception as e:
        clean()
        why = _why(e)
        # (a refusal with something missing here: say what to install, which the site's own words don't)
        lacks = (needs or youtube_needs)() if site == "youtube" and _refused(why) else None
        raise JobError(f"{name} didn't give the audio ({lacks or why})")
    file = Path(str((info or {}).get("filepath") or ""))
    if not file.is_file() or file.parent.resolve() != to_dir.resolve():
        clean()
        reason = too_long(info or {}) or "nothing was downloaded"
        raise JobError(f"{name} didn't give the audio ({reason})")
    track, artist = info.get("track"), info.get("artist")
    result: dict[str, Any] = {
        "file": str(file),
        "site": site,
        "url": str(info.get("webpage_url") or url),
        "title": " ".join(str(info.get("title") or "").split())[:300],
        "channel": " ".join(str(info.get("channel") or info.get("uploader") or "").split())[:200],
        # (a music catalogue's own names, when the site has them: better than a video's title)
        "track": " ".join(str(track).split())[:300] if isinstance(track, str) else "",
        "artist": " ".join(str(artist).split())[:300] if isinstance(artist, str) else "",
        "duration": float(info["duration"]) if isinstance(info.get("duration"), (int, float)) else None,
    }
    result["names"] = names(result)
    return result


def _fetch(url: str, opts: dict) -> dict:
    _need()
    import yt_dlp

    with yt_dlp.YoutubeDL(opts) as ydl:
        info = ydl.extract_info(url, download=True) or {}
        made = [d.get("filepath") for d in info.get("requested_downloads") or [] if d.get("filepath")]
        info["filepath"] = made[0] if made else ydl.prepare_filename(info)
        return info
