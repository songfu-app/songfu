"""The engine beside quickRS: audio in, a feedpak song out, as jobs with progress.

Everything a job reads and writes stays on the machine the engine runs on. Nothing is sent anywhere.
"""

import functools
import subprocess
from pathlib import Path

__version__ = "0.1.0"

HERE = Path(__file__).resolve().parent


@functools.cache  # (what was there when the engine started, which is the code it runs)
def build(here: Path = HERE) -> str:
    """Which code this is, so a worker on another computer can be told apart from an old copy: the commit and its
    date, and "with changes" when files differ from it. Read from git when the engine runs in a clone, else from the
    BUILD file that engine/copy-to.sh writes into a copy. "" when neither says."""
    def git(*args):
        r = subprocess.run(["git", "-C", str(here), *args], capture_output=True, text=True, timeout=5)
        return r.stdout.strip() if r.returncode == 0 else None

    try:
        if git("ls-files", "--error-unmatch", "__init__.py") is not None:  # (in a clone, and this file is tracked)
            head = git("log", "-1", "--format=%h %cs")
            if head:
                changed = git("status", "--porcelain", "--", str(here.parent.parent))
                return head + (" with changes" if changed else "")
    except (OSError, subprocess.SubprocessError):
        pass
    try:
        return (here / "BUILD").read_text().strip().splitlines()[0]
    except (OSError, IndexError):
        return ""


def version_line() -> str:
    """"songengine 0.1.0 (6f944d2 2026-12-01)", as the engine names itself when it starts."""
    b = build()
    return f"songengine {__version__}" + (f" ({b})" if b else " (build unknown)")
