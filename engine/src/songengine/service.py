"""Run the installed engine as a worker whenever this machine starts: `songengine service install`.

One small file per system, each owned by the person who ran it (nothing needs an administrator):

    macOS     ~/Library/LaunchAgents/app.songfu.engine.plist     (launchd, starts when you log in)
    Linux     ~/.config/systemd/user/songfu-engine.service       (systemd, starts with the machine once lingering is on)
    Windows   a Scheduled Task named "SongFu engine"             (starts when you log in)

Each runs the root's launcher (`<root>/songengine serve --lan`), so an update of the engine needs no change here.
What the worker says, its pairing code included, goes to `<root>/state/worker.log`. Standard library only.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Callable
from xml.sax.saxutils import escape

from . import tools

LABEL = "app.songfu.engine"
UNIT = "songfu-engine.service"
TASK = "SongFu engine"
PORT = 47616

Run = Callable[..., Any]


class ServiceError(Exception):
    """Why the service couldn't be set up, in words for the person."""


def launcher(root: Path, system: str = sys.platform) -> Path:
    return root / ("songengine.cmd" if system == "win32" else "songengine")


def log_file(root: Path) -> Path:
    return root / "state" / "worker.log"


def serve_words(port: int) -> list[str]:
    return ["serve", "--lan"] + (["--port", str(port)] if port != PORT else [])


def plist(root: Path, port: int = PORT) -> str:
    """The launchd agent: started at login, started again if it stops."""
    words = "".join(f"        <string>{escape(w)}</string>\n" for w in [str(launcher(root, 'darwin')), *serve_words(port)])
    log = escape(str(log_file(root)))
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
        '<plist version="1.0">\n<dict>\n'
        f"    <key>Label</key>\n    <string>{LABEL}</string>\n"
        f"    <key>ProgramArguments</key>\n    <array>\n{words}    </array>\n"
        "    <key>RunAtLoad</key>\n    <true/>\n"
        "    <key>KeepAlive</key>\n    <true/>\n"
        "    <key>ProcessType</key>\n    <string>Background</string>\n"
        f"    <key>StandardOutPath</key>\n    <string>{log}</string>\n"
        f"    <key>StandardErrorPath</key>\n    <string>{log}</string>\n"
        "</dict>\n</plist>\n"
    )


def unit(root: Path, port: int = PORT) -> str:
    """The systemd user unit: started with the machine (with lingering), started again if it fails."""
    quoted = " ".join(f'"{w}"' for w in [str(launcher(root, 'linux')), *serve_words(port)])
    log = log_file(root)
    return (
        "[Unit]\nDescription=SongFu song engine (worker)\nAfter=network-online.target\nWants=network-online.target\n\n"
        f"[Service]\nExecStart={quoted}\nRestart=on-failure\nRestartSec=5\n"
        f"StandardOutput=append:{log}\nStandardError=append:{log}\n\n"
        "[Install]\nWantedBy=default.target\n"
    )


def task_command(root: Path, port: int = PORT) -> str:
    """What the Scheduled Task runs: the launcher, with what it says added to the log."""
    return f'cmd /c ""{launcher(root, "win32")}" {" ".join(serve_words(port))} >> "{log_file(root)}" 2>&1"'


def plist_path(home: Path) -> Path:
    return home / "Library" / "LaunchAgents" / f"{LABEL}.plist"


def unit_path(home: Path) -> Path:
    return Path(os.environ.get("XDG_CONFIG_HOME") or home / ".config") / "systemd" / "user" / UNIT


def _need_root() -> Path:
    root = tools.root()
    if root is None or not launcher(root).is_file():
        raise ServiceError("A service needs an installed engine: this one runs from the source tree. Install it with the script from songfu.app, then run its songengine service install.")
    return root


def _ran(run: Run, cmd: list[str]) -> tuple[bool, str]:
    try:
        r = run(cmd, capture_output=True, text=True)
    except OSError as e:
        return False, str(e)
    return r.returncode == 0, ((r.stderr or "") + (r.stdout or "")).strip()


def install(root: Path, port: int = PORT, run: Run = subprocess.run, home: Path | None = None, system: str = sys.platform, uid: int | None = None) -> str:
    """Write the service's file and start it. Returns what to tell the person."""
    home = home or Path.home()
    log_file(root).parent.mkdir(parents=True, exist_ok=True)
    if system == "darwin":
        path = plist_path(home)
        path.parent.mkdir(parents=True, exist_ok=True)
        domain = f"gui/{os.getuid() if uid is None else uid}"
        _ran(run, ["launchctl", "bootout", f"{domain}/{LABEL}"])  # (one from before, when there is one)
        path.write_text(plist(root, port))
        ok, why = _ran(run, ["launchctl", "bootstrap", domain, str(path)])
        if not ok:
            raise ServiceError(f"launchd didn't take the service ({why or 'no reason given'}). Its file is {path}.")
        return f"The worker starts whenever you log in to this Mac ({path}). For a Mac nobody logs in to, turn on automatic login in System Settings."
    if system.startswith("linux"):
        path = unit_path(home)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(unit(root, port))
        for cmd in (["systemctl", "--user", "daemon-reload"], ["systemctl", "--user", "enable", "--now", UNIT]):
            ok, why = _ran(run, cmd)
            if not ok:
                raise ServiceError(f"systemd didn't take the service ({why or 'no reason given'}). Its file is {path}. On a machine without systemd, start the worker from your own init with: {launcher(root, system)} serve --lan")
        lingers, _ = _ran(run, ["loginctl", "enable-linger"])
        tail = "" if lingers else " It starts when you log in; to start it with the machine, run: sudo loginctl enable-linger $USER"
        return f"The worker starts with this machine ({path}).{tail}"
    if system == "win32":
        ok, why = _ran(run, ["schtasks", "/Create", "/TN", TASK, "/TR", task_command(root, port), "/SC", "ONLOGON", "/RL", "LIMITED", "/F"])
        if not ok:
            raise ServiceError(f"Windows didn't take the task ({why or 'no reason given'}).")
        _ran(run, ["schtasks", "/Run", "/TN", TASK])
        return f'The worker starts whenever you log in to this PC (the Scheduled Task "{TASK}").'
    raise ServiceError(f"There is no service for this kind of machine ({system}). Start the worker with: {launcher(root, system)} serve --lan")


def remove(run: Run = subprocess.run, home: Path | None = None, system: str = sys.platform, uid: int | None = None) -> str:
    """Stop the service and delete its file. The engine, its pairing and its models stay."""
    home = home or Path.home()
    if system == "darwin":
        path = plist_path(home)
        _ran(run, ["launchctl", "bootout", f"gui/{os.getuid() if uid is None else uid}/{LABEL}"])
        had = path.is_file()
        path.unlink(missing_ok=True)
        return "The worker no longer starts by itself." if had else "No service was set up."
    if system.startswith("linux"):
        path = unit_path(home)
        had = path.is_file()
        _ran(run, ["systemctl", "--user", "disable", "--now", UNIT])
        path.unlink(missing_ok=True)
        _ran(run, ["systemctl", "--user", "daemon-reload"])
        return "The worker no longer starts by itself." if had else "No service was set up."
    if system == "win32":
        _ran(run, ["schtasks", "/End", "/TN", TASK])
        ok, _ = _ran(run, ["schtasks", "/Delete", "/TN", TASK, "/F"])
        return "The worker no longer starts by itself." if ok else "No service was set up."
    return "No service was set up."


def log_tail(root: Path, lines: int = 20) -> str:
    try:
        return "\n".join(log_file(root).read_text(errors="replace").splitlines()[-lines:])
    except OSError:
        return ""


def arguments(ap: argparse.ArgumentParser) -> None:
    ap.add_argument("what", choices=["install", "remove", "log"], help="install: start the worker whenever this machine starts; remove: stop doing that; log: what the worker last said (its pairing code is there)")
    ap.add_argument("--port", type=int, default=PORT)


def run(a: argparse.Namespace, wait: float = 8.0) -> int:
    try:
        if a.what == "remove":
            print(remove())
            return 0
        root = _need_root()
        if a.what == "log":
            print(log_tail(root) or f"Nothing yet in {log_file(root)}.")
            return 0
        before = len(log_tail(root, 10**6))
        print(install(root, a.port))
        # (the pairing code is what the person needs next: shown once the worker has said it)
        until = time.monotonic() + wait
        while time.monotonic() < until and len(log_tail(root, 10**6)) <= before:
            time.sleep(0.5)
        said = log_tail(root, 12)
        print(f"\nWhat it says is in {log_file(root)}:\n{said}" if said else f"\nWhat it says goes to {log_file(root)}. See it with: songengine service log")
    except ServiceError as e:
        print(str(e), file=sys.stderr)
        return 1
    return 0
