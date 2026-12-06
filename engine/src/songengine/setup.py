"""`songengine setup`: install the engine's parts into its own folder, on any machine.

The app's "Install the song engine" button, install.sh and install.ps1 all end here. Each of them first puts a
pinned uv and this code into one folder (the root, tools.py has its layout), then runs this file:

    <root>/uv run --no-project --python 3.12 <root>/engine-<version>/src/songengine/setup.py --root <root>

It fetches the FFmpeg that comes with the engine, picks the PyTorch build for the machine, installs the Python
packages with uv from the lock file, fetches the model files, and writes installed.json. Run again, it changes only
what is missing. Standard library only: it runs before any package is installed.

    songengine setup                     check an installed engine and repair what is missing
    songengine setup --add online        add one part (online, yourmt3); --remove takes one away
    songengine setup --update-online     newer yt-dlp, when a site has changed
    songengine setup --update            the engine of the latest release (--release names another)

With --json every line of output is one step: {"step": "packages", "fraction": 0.4, "message": "..."}. The last
line has "step": "done" with what was installed, or "step": "failed" with "error".
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Callable

try:
    from . import tools
except ImportError:  # (run as a file, before the package is installed)
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import tools  # type: ignore[no-redef]

MANIFEST = "https://songfu.app/api/engine/latest"
MANIFEST_OF = "https://songfu.app/api/engine/{tag}"
PYTHON = "3.12"

# The parts, by the names of the extras in pyproject.toml. A song with stems, beats, chords and notes needs the
# first three; the others are asked for.
DEFAULT_PARTS = ("models", "chords", "notes")
OPTIONAL_PARTS = ("yourmt3", "online")
PARTS = DEFAULT_PARTS + OPTIONAL_PARTS
ONLINE_PACKAGES = ("yt-dlp", "yt-dlp-ejs")


class SetupError(Exception):
    """Why setup stopped, in words for the person."""


# -- saying what is happening --------------------------------------------------------------------------------------


class Say:
    """One line per step: JSON for the app, plain words for a person."""

    def __init__(self, as_json: bool = False, out: Any = None):
        self.as_json = as_json
        self.out = out or sys.stdout
        self._last = ("", "")

    def step(self, step: str, fraction: float | None = None, message: str = "", **more: Any) -> None:
        if self.as_json:
            line = {"step": step, "fraction": None if fraction is None else round(fraction, 3), "message": message, **more}
            print(json.dumps(line), file=self.out, flush=True)
            return
        if step in ("done", "failed"):
            print(more.get("error") or message, file=self.out, flush=True)
            return
        # (a person gets each message once, and a percentage only when it has moved a tenth)
        shown = (step, message if fraction is None else f"{message} {int(fraction * 10) * 10}%")
        if shown != self._last:
            self._last = shown
            print(f"  {shown[1]}" if message else f"  {step}", file=self.out, flush=True)


# -- the machine ---------------------------------------------------------------------------------------------------


def platform_key(system: str | None = None, machine: str | None = None) -> str:
    """This machine as the manifest names it: macos-arm64, macos-x64, windows-x64, linux-x64 or linux-arm64."""
    system = (system or sys.platform).lower()
    machine = (machine or platform.machine()).lower()
    cpu = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "x64", "amd64": "x64"}.get(machine)
    name = "macos" if system == "darwin" else "windows" if system.startswith("win") else "linux" if system.startswith("linux") else None
    if not cpu or not name:
        raise SetupError(f"The song engine has no build for this machine ({system}, {machine}).")
    return f"{name}-{cpu}"


def has_nvidia() -> bool:
    """Is there an NVIDIA card with a working driver? `nvidia-smi` comes with the driver on Windows and Linux."""
    exe = shutil.which("nvidia-smi")
    if not exe:
        return False
    try:
        run = subprocess.run([exe, "-L"], capture_output=True, text=True, timeout=20)
    except (OSError, subprocess.SubprocessError):
        return False
    return run.returncode == 0 and "GPU" in run.stdout


def torch_choice(key: str, force: str | None = None, nvidia: Callable[[], bool] | None = None) -> tuple[str, str]:
    """(the extra that picks the PyTorch build, or "", and what to tell the person).

    A Mac has one build. arm64 Linux has one build, with CUDA. Windows and x64 Linux have two: `cuda` where an
    NVIDIA card answers, else `cpu`, which is much smaller. `force` ("cuda" or "cpu") overrides where there is a
    choice."""
    nvidia = nvidia or has_nvidia
    if key.startswith("macos"):
        return "", "PyTorch for a Mac (it uses the Mac's graphics chip)"
    if key == "linux-arm64":
        return "", "PyTorch with CUDA, the one build for arm64 Linux" + ("" if nvidia() else " (no NVIDIA card was found: songs will be made on the processor, which takes longer)")
    if force in ("cuda", "cpu"):
        pick, why = force, "as asked"
    elif nvidia():
        pick, why = "cuda", "an NVIDIA card was found"
    else:
        pick, why = "cpu", "no NVIDIA card was found: songs will be made on the processor, which takes longer"
    return pick, ("PyTorch with CUDA for an NVIDIA card" if pick == "cuda" else "PyTorch for the processor alone") + f" ({why})"


# -- files from the manifest ---------------------------------------------------------------------------------------


def read_manifest(source: str) -> dict[str, Any]:
    """The manifest from an address or a file."""
    try:
        if "://" in source:
            with urllib.request.urlopen(urllib.request.Request(source, headers={"User-Agent": "songengine-setup"}), timeout=30) as r:
                text = r.read().decode()
        else:
            text = Path(source).read_text()
        got = json.loads(text)
    except (OSError, urllib.error.URLError) as e:
        raise SetupError(f"The list of what to install couldn't be fetched from {source} ({_why(e)}). Check the connection and try again.") from e
    except ValueError as e:
        raise SetupError(f"The list of what to install at {source} isn't readable ({e}).") from e
    if not isinstance(got, dict) or "platforms" not in got:
        raise SetupError(f"The list of what to install at {source} isn't a manifest.")
    return got


def _why(e: BaseException) -> str:
    reason = getattr(e, "reason", None) or e
    return str(reason)[:200] or type(e).__name__


def sha256_of(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for piece in iter(lambda: f.read(1 << 20), b""):
            h.update(piece)
    return h.hexdigest()


def fetch(item: dict[str, Any], dest: Path, say: Say, step: str, what: str) -> Path:
    """Fetch one file the manifest names to `dest`, and check it. A file already there with the right checksum is
    kept. One that doesn't match is deleted and never used."""
    want = str(item.get("sha256", "")).lower()
    if len(want) != 64:
        raise SetupError(f"The manifest gives no checksum for {what}, so it won't be fetched.")
    if dest.is_file() and sha256_of(dest) == want:
        return dest
    dest.parent.mkdir(parents=True, exist_ok=True)
    part = dest.with_name(dest.name + ".part")
    total = int(item.get("size") or 0)
    url = str(item["url"])
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "songengine-setup"}), timeout=60) as r, part.open("wb") as f:
            total = total or int(r.headers.get("Content-Length") or 0)
            done = 0
            for piece in iter(lambda: r.read(1 << 18), b""):
                f.write(piece)
                done += len(piece)
                mb = f"{done / 1e6:.0f} MB" + (f" of {total / 1e6:.0f} MB" if total else "")
                say.step(step, done / total if total else None, f"Fetching {what}: {mb}")
    except (OSError, urllib.error.URLError) as e:
        part.unlink(missing_ok=True)
        raise SetupError(f"The download of {what} stopped ({_why(e)}). Check the connection and try again: what was already fetched is kept.") from e
    if sha256_of(part) != want:
        part.unlink(missing_ok=True)
        raise SetupError(f"{what} was damaged on the way (its checksum doesn't match the published one), so it was thrown away. Try again.")
    part.replace(dest)
    return dest


def unpack(archive: Path, into: Path, strip: int = 0) -> None:
    """Unpack a .tar.gz, dropping `strip` leading folders of each name. Nothing is written outside `into`."""
    into.mkdir(parents=True, exist_ok=True)
    base = into.resolve()
    with tarfile.open(archive) as tar:
        for member in tar.getmembers():
            parts = Path(member.name).parts[strip:]
            if not parts or not (member.isfile() or member.isdir()):
                continue
            target = (base / Path(*parts)).resolve()
            if base != target and base not in target.parents:
                raise SetupError(f"{archive.name} names a file outside its folder ({member.name}): it wasn't unpacked.")
            if member.isdir():
                target.mkdir(parents=True, exist_ok=True)
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            src = tar.extractfile(member)
            assert src is not None
            with src, target.open("wb") as out:
                shutil.copyfileobj(src, out)
            target.chmod(0o755 if member.mode & 0o111 else 0o644)


def install_ffmpeg(root: Path, entry: dict[str, Any] | None, have: dict[str, Any], say: Say) -> dict[str, Any]:
    """Put the engine's own FFmpeg in <root>/bin. Returns what installed.json says of it."""
    exe = root / "bin" / tools.exe("ffmpeg")
    if entry is None:
        if exe.is_file():
            return have
        raise SetupError("The manifest has no FFmpeg for this machine.")
    if exe.is_file() and have.get("sha256") == entry.get("sha256"):
        say.step("ffmpeg", 1.0, "FFmpeg is in place")
        return have
    archive = fetch(entry, root / "downloads" / Path(str(entry["url"])).name, say, "ffmpeg", "FFmpeg")
    unpack(archive, root / "bin")
    if not exe.is_file():
        raise SetupError("The FFmpeg that was fetched has no ffmpeg program in it.")
    archive.unlink(missing_ok=True)
    say.step("ffmpeg", 1.0, f"FFmpeg {entry.get('version', '')} is in place".replace("  ", " "))
    return {k: entry.get(k) for k in ("version", "sha256", "licence", "source_url")}


# -- uv ------------------------------------------------------------------------------------------------------------


def find_uv(root: Path) -> str:
    own = root / tools.exe("uv")
    if own.is_file():
        return str(own)
    named = os.environ.get("SONGENGINE_UV") or shutil.which("uv")
    if named:
        return named
    raise SetupError(f"uv isn't in {root}: run the installer again (it fetches uv first).")


def uv_env(root: Path) -> dict[str, str]:
    """The environment for uv and what it runs: everything it writes goes inside the root. (Not UV_NO_CONFIG: it
    also turns off the `[tool.uv]` tables in the engine's own pyproject.toml, and the lock can't be made without
    them. A uv.toml of the person's own is read, which is what lets a company's package mirror work.)"""
    env = dict(os.environ)
    for name in ("VIRTUAL_ENV", "UV_PROJECT_ENVIRONMENT", "PYTHONPATH", "PYTHONHOME"):
        env.pop(name, None)
    env.update(tools.folders(root))
    env.update(
        {
            tools.ROOT_VAR: str(root),
            "UV_CACHE_DIR": str(root / "cache"),
            "UV_PYTHON_INSTALL_DIR": str(root / "python"),
            "UV_PYTHON_PREFERENCE": "only-managed",
            "UV_NO_PROGRESS": "1",
        }
    )
    return env


def run_lines(cmd: list[str], env: dict[str, str], on_line: Callable[[str], None], cwd: Path | None = None) -> int:
    """Run a command, handing each line it prints (either stream) to `on_line`."""
    try:
        proc = subprocess.Popen(cmd, env=env, cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    except OSError as e:
        raise SetupError(f"{Path(cmd[0]).name} couldn't be started ({e}).") from e
    assert proc.stdout is not None
    for line in proc.stdout:
        line = line.strip()
        if line:
            on_line(line)
    return proc.wait()


def sync(uv: str, engine: Path, extras: list[str], env: dict[str, str], say: Say, frozen: bool = True) -> None:
    """Install the Python packages for these extras, exactly as the lock file names them."""
    cmd = [uv, "sync", "--project", str(engine), "--python", PYTHON, "--no-dev"]
    if frozen:
        cmd.append("--frozen")
    for extra in extras:
        cmd += ["--extra", extra]
    tail: list[str] = []

    def line(text: str) -> None:
        tail.append(text)
        del tail[:-8]
        say.step("packages", None, f"Installing the engine's packages: {text[:120]}")

    say.step("packages", None, "Installing the engine's packages")
    if run_lines(cmd, env, line) != 0:
        raise SetupError("The engine's packages couldn't be installed. uv said: " + " | ".join(tail[-4:]))
    say.step("packages", 1.0, "The engine's packages are installed")


def venv_python(engine: Path) -> Path:
    return engine / ".venv" / ("Scripts/python.exe" if sys.platform == "win32" else "bin/python")


def venv_program(engine: Path, name: str) -> Path:
    return engine / ".venv" / ("Scripts" if sys.platform == "win32" else "bin") / tools.exe(name)


def fetch_models(engine: Path, parts: list[str], env: dict[str, str], say: Say) -> None:
    """Fetch the model files for these parts now, so the first song doesn't wait on a download."""
    last = [""]

    def line(text: str) -> None:
        try:
            got = json.loads(text)
            say.step("models", got.get("fraction"), got.get("message", ""))
            last[0] = got.get("error") or last[0]
        except ValueError:
            last[0] = text

    code = run_lines([str(venv_python(engine)), "-m", "songengine.prefetch", *parts], env, line)
    if code != 0:
        raise SetupError(f"The model files couldn't be fetched ({last[0][:300] or 'no reason given'}). Check the connection and try again.")


def torch_facts(engine: Path, env: dict[str, str]) -> dict[str, Any]:
    """What PyTorch was installed and whether it can use a graphics card."""
    code = "import json, torch; print(json.dumps({'version': torch.__version__, 'gpu': 'cuda' if torch.cuda.is_available() else 'mps' if torch.backends.mps.is_available() else None}))"
    try:
        run = subprocess.run([str(venv_python(engine)), "-c", code], env=env, capture_output=True, text=True, timeout=300)
        return json.loads(run.stdout.strip().splitlines()[-1])
    except (OSError, subprocess.SubprocessError, ValueError, IndexError):
        return {"version": None, "gpu": None}


# -- what is installed ---------------------------------------------------------------------------------------------


def read_installed(root: Path) -> dict[str, Any]:
    try:
        got = json.loads((root / tools.INSTALLED).read_text())
        return got if isinstance(got, dict) else {}
    except (OSError, ValueError):
        return {}


def write_installed(root: Path, what: dict[str, Any]) -> None:
    tmp = root / (tools.INSTALLED + ".new")
    tmp.write_text(json.dumps(what, indent=2) + "\n")
    tmp.replace(root / tools.INSTALLED)


def engine_version(engine: Path) -> tuple[str, str]:
    """(version, build) of the engine code in a folder, read from its files."""
    version = ""
    for line in (engine / "src" / "songengine" / "__init__.py").read_text().splitlines():
        if line.startswith("__version__"):
            version = line.split("=", 1)[1].strip().strip("\"'")
    try:
        build = (engine / "src" / "songengine" / "BUILD").read_text().strip().splitlines()[0]
    except (OSError, IndexError):
        build = ""
    return version, build


def write_launcher(root: Path, engine: Path) -> Path:
    """<root>/songengine (and songengine.cmd on Windows): starts the installed engine, whichever version it is."""
    program = venv_program(engine, "songengine")
    if sys.platform == "win32":
        path = root / "songengine.cmd"
        path.write_text(f'@echo off\r\nset "{tools.ROOT_VAR}={root}"\r\n"{program}" %*\r\n')
        return path
    path = root / "songengine"
    path.write_text(f'#!/bin/sh\n{tools.ROOT_VAR}="{root}" exec "{program}" "$@"\n')
    path.chmod(0o755)
    return path


def chosen_parts(have: list[str] | None, add: list[str], remove: list[str], only: list[str] | None) -> list[str]:
    for name in [*add, *remove, *(only or [])]:
        if name not in PARTS:
            raise SetupError(f"There is no part called {name}. The parts are: {', '.join(PARTS)}.")
    parts = set(only) if only is not None else set(have) if have else set(DEFAULT_PARTS)
    parts |= set(add)
    parts -= set(remove)
    return [p for p in PARTS if p in parts]


def free_mb(path: Path) -> int:
    probe = path
    while not probe.exists() and probe.parent != probe:
        probe = probe.parent
    return shutil.disk_usage(probe).free // (1 << 20)


def check_space(root: Path, manifest: dict[str, Any] | None, build: str, fresh: bool) -> None:
    """Refuse a first install on a disk too small for it. `sizes` in the manifest says how much each PyTorch build
    needs, in megabytes on disk."""
    if not fresh or not manifest:
        return
    need = int(((manifest.get("sizes") or {}).get(build) or {}).get("disk_mb") or 0)
    free = free_mb(root)
    if need and free < need:
        raise SetupError(f"The song engine needs about {need / 1000:.1f} GB of disk and this one has {free / 1000:.1f} GB free. Free some space and try again.")


# -- the commands --------------------------------------------------------------------------------------------------


def install(root: Path, engine: Path, manifest: dict[str, Any] | None, a: argparse.Namespace, say: Say) -> dict[str, Any]:
    """Install or repair the engine in `engine` (a folder inside `root`), and make it the installed one."""
    key = platform_key()
    have = read_installed(root)
    parts = chosen_parts(have.get("parts"), a.add or [], a.remove or [], a.parts)
    force = "cuda" if a.cuda else "cpu" if a.cpu else (have.get("torch") or {}).get("choice") or None
    extra, told = torch_choice(key, force)
    build = extra or ("apple" if key.startswith("macos") else "cuda")
    check_space(root, manifest, build, fresh=not have)

    entry = ((manifest or {}).get("platforms") or {}).get(key)
    if manifest is not None and entry is None:
        raise SetupError(f"The song engine has no build for this machine ({key}).")
    ffmpeg = install_ffmpeg(root, (entry or {}).get("ffmpeg"), have.get("ffmpeg") or {}, say) if manifest is not None or not have else have.get("ffmpeg") or {}

    uv = find_uv(root)
    env = uv_env(root)
    say.step("packages", None, told)
    sync(uv, engine, parts + ([extra] if extra else []), env, say)
    if not a.no_models:
        fetch_models(engine, parts, env, say)
    torch = torch_facts(engine, env) if "models" in parts else {"version": None, "gpu": None}
    if extra == "cuda" and torch.get("gpu") != "cuda":
        say.step("packages", 1.0, "PyTorch for an NVIDIA card is installed but can't use the card: the NVIDIA driver may be too old. Update the driver, or run setup again with --cpu.")

    version, built = engine_version(engine)
    what = {
        "version": version,
        "build": built,
        "engine": engine.name,
        "platform": key,
        "parts": parts,
        "torch": {"choice": extra, "version": torch.get("version"), "gpu": torch.get("gpu")},
        "ffmpeg": ffmpeg,
        "when": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    write_installed(root, what)
    launcher = write_launcher(root, engine)
    for old in root.glob("engine-*"):
        if old.is_dir() and old.name != engine.name:
            shutil.rmtree(old, ignore_errors=True)
    what["launcher"] = str(launcher)
    return what


def update_online(root: Path, engine: Path, say: Say) -> dict[str, Any]:
    """A newer yt-dlp and its challenge scripts than the lock file names: sites change faster than releases."""
    have = read_installed(root)
    parts = have.get("parts") or []
    if "online" not in parts:
        raise SetupError("The online part isn't installed. Add it with: songengine setup --add online")
    uv = find_uv(root)
    env = uv_env(root)
    cmd = [uv, "lock", "--project", str(engine)]
    for name in ONLINE_PACKAGES:
        cmd += ["--upgrade-package", name]
    tail: list[str] = []
    say.step("online", None, "Looking for a newer online part")
    if run_lines(cmd, env, lambda t: (tail.append(t), say.step("online", None, t[:120]))[1]) != 0:
        raise SetupError("A newer online part couldn't be looked up. uv said: " + " | ".join(tail[-4:]))
    extra = (have.get("torch") or {}).get("choice") or ""
    sync(uv, engine, parts + ([extra] if extra else []), env, say, frozen=False)
    say.step("online", 1.0, "The online part is up to date")
    return have


def update(root: Path, a: argparse.Namespace, say: Say) -> dict[str, Any]:
    """Replace the installed engine with a release's. The old one stays until the new one is ready."""
    have = read_installed(root)
    if not have:
        raise SetupError(f"No engine is installed in {root}.")
    manifest = read_manifest(a.manifest or (MANIFEST_OF.format(tag=a.release) if a.release else MANIFEST))
    if (manifest.get("version"), manifest.get("build")) == (have.get("version"), have.get("build")):
        say.step("update", 1.0, f"This is already the engine of that release ({have.get('version')}, {have.get('build')}).")
        return have
    key = platform_key()
    entry = (manifest.get("platforms") or {}).get(key)
    if entry is None:
        raise SetupError(f"That release has no engine for this machine ({key}).")
    pack = manifest["pack"]
    archive = fetch(pack, root / "downloads" / str(pack.get("name") or "songengine.tar.gz"), say, "engine", "the engine")
    name = "engine-" + "-".join(str(x).split()[0] for x in (manifest.get("version"), manifest.get("build")) if x)
    engine = root / name
    if engine.exists():
        shutil.rmtree(engine)
    unpack(archive, engine, strip=1)
    archive.unlink(missing_ok=True)
    fetch_uv(root, entry.get("uv"), have.get("uv") or {}, say)
    kept = root / "downloads" / "manifest.json"
    kept.write_text(json.dumps(manifest))
    # (the new engine installs itself, with its own setup: it knows what its version needs)
    cmd = [find_uv(root), "run", "--no-project", "--python", PYTHON, str(engine / "src" / "songengine" / "setup.py"), "--root", str(root), "--manifest", str(kept)]
    if say.as_json:
        cmd.append("--json")
    done: dict[str, Any] = {}

    def line(text: str) -> None:
        if say.as_json:
            try:
                got = json.loads(text)
                if got.get("step") == "done":
                    done.update(got.get("result") or {})
                    return
            except ValueError:
                pass
        print(text, file=say.out, flush=True)

    if run_lines(cmd, uv_env(root), line) != 0:
        shutil.rmtree(engine, ignore_errors=True)
        raise SetupError("The new engine couldn't be installed. The one you had is still installed.")
    return done or read_installed(root)


def fetch_uv(root: Path, entry: dict[str, Any] | None, have: dict[str, Any], say: Say) -> None:
    """Replace the root's uv when the manifest names another version."""
    if not entry or entry.get("sha256") == have.get("sha256"):
        return
    name = Path(str(entry["url"])).name
    archive = fetch(entry, root / "downloads" / name, say, "uv", "uv")
    out = root / "downloads" / "uv-new"
    shutil.rmtree(out, ignore_errors=True)
    if name.endswith(".zip"):
        import zipfile

        with zipfile.ZipFile(archive) as z:
            z.extractall(out)
    else:
        unpack(archive, out, strip=1)
    found = next((p for p in out.rglob(tools.exe("uv")) if p.is_file()), None)
    if found is None:
        raise SetupError("The uv that was fetched has no uv program in it.")
    found.chmod(0o755)
    found.replace(root / tools.exe("uv"))
    shutil.rmtree(out, ignore_errors=True)
    archive.unlink(missing_ok=True)


def find_root(named: Path | None, here: Path) -> tuple[Path, Path]:
    """(the root, the engine folder this code is in)."""
    engine = here.parents[1]
    root = named or tools.root(here) or (engine.parent if engine.name.startswith("engine-") else None)
    if root is None:
        raise SetupError("This engine runs from the source tree, which needs no setup: uv sync installs it. To make an installed engine from it, name a folder with --root.")
    return root.resolve(), engine


def arguments(ap: argparse.ArgumentParser) -> None:
    ap.add_argument("--root", type=Path, help="the folder the engine is installed in (found by itself for an installed engine)")
    ap.add_argument("--manifest", help="the manifest's address or file (songfu.app's, unless named)")
    ap.add_argument("--release", help="a release's tag, such as v0.1.5, in place of the latest")
    ap.add_argument("--json", action="store_true", help="one JSON object per line, for a program to read")
    ap.add_argument("--add", action="append", metavar="PART", help=f"add a part: {', '.join(OPTIONAL_PARTS)}")
    ap.add_argument("--remove", action="append", metavar="PART", help="take a part away")
    ap.add_argument("--parts", type=lambda s: [p for p in s.split(",") if p], help="exactly these parts, with commas")
    ap.add_argument("--cuda", action="store_true", help="PyTorch for an NVIDIA card, whatever is found")
    ap.add_argument("--cpu", action="store_true", help="PyTorch for the processor alone, whatever is found")
    ap.add_argument("--no-models", action="store_true", help="leave the model files to be fetched by the first song")
    ap.add_argument("--update-online", action="store_true", help="a newer yt-dlp than this release came with")
    ap.add_argument("--update", action="store_true", help="the engine of the latest release, or of --release")


def run(a: argparse.Namespace, here: Path = tools.HERE) -> int:
    say = Say(a.json)
    try:
        if a.cuda and a.cpu:
            raise SetupError("--cuda and --cpu can't both be asked for.")
        root, engine = find_root(a.root, here)
        if a.update:
            what = update(root, a, say)
        elif a.update_online:
            what = update_online(root, engine, say)
        else:
            # (a first install needs the manifest, for FFmpeg; a check of an installed engine works without one)
            manifest = None
            if a.manifest or a.release or not read_installed(root):
                manifest = read_manifest(a.manifest or (MANIFEST_OF.format(tag=a.release) if a.release else MANIFEST))
            what = install(root, engine, manifest, a, say)
    except SetupError as e:
        say.step("failed", None, str(e), error=str(e))
        return 1
    except KeyboardInterrupt:
        say.step("failed", None, "Stopped. Run it again to carry on from here.", error="stopped")
        return 130
    torch = what.get("torch") or {}
    card = {"cuda": "an NVIDIA card", "mps": "the Mac's graphics chip"}.get(torch.get("gpu") or "", "the processor")
    summary = f"The song engine {what.get('version', '')} is installed in {root} (parts: {', '.join(what.get('parts') or [])}; songs are made on {card})."
    if not a.json:
        launcher = what.get("launcher") or str(root / ("songengine.cmd" if sys.platform == "win32" else "songengine"))
        summary += f'\nStart it as a worker with:  "{launcher}" serve --lan\nStart it for this machine only with:  "{launcher}" serve'
    say.step("done", 1.0, summary, result=what)
    return 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="songengine setup", description=__doc__.split("\n\n")[0])
    arguments(ap)
    return run(ap.parse_args(argv), Path(__file__).resolve().parent)


if __name__ == "__main__":
    raise SystemExit(main())
