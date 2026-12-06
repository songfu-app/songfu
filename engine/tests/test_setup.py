"""`songengine setup` against a manifest on disk, with stand-ins for uv and the Python it installs."""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import sys
import tarfile
from pathlib import Path

import pytest

from songengine import setup, tools

pytestmark = pytest.mark.skipif(sys.platform == "win32", reason="the stand-ins are shell scripts")

# A stand-in for uv: writes down how it was called, makes the .venv a sync would, and runs a file with the real
# Python for `uv run`.
FAKE_UV = r"""#!/bin/sh
echo "$@" >> "$UV_LOG"
[ -n "$UV_FAIL" ] && [ "$1" = "$UV_FAIL" ] && { echo "error: stand-in failure"; exit 1; }
case "$1" in
    sync)
        shift
        while [ $# -gt 0 ]; do [ "$1" = "--project" ] && proj="$2"; shift; done
        mkdir -p "$proj/.venv/bin"
        cat > "$proj/.venv/bin/python" <<'PY'
#!/bin/sh
if [ "$1" = "-m" ]; then echo '{"fraction": 1.0, "message": "The model files are in place"}'; exit ${PREFETCH_EXIT:-0}; fi
echo '{"version": "2.8.0", "gpu": null}'
PY
        printf '#!/bin/sh\necho stand-in songengine "$@"\n' > "$proj/.venv/bin/songengine"
        chmod +x "$proj/.venv/bin/python" "$proj/.venv/bin/songengine"
        echo "Installed 3 packages"
        ;;
    run)
        shift
        while [ "$1" = "--no-project" ] || [ "$1" = "--python" ]; do [ "$1" = "--python" ] && shift; shift; done
        exec "$FAKE_PY" "$@"
        ;;
esac
"""


def tar_of(files: dict[str, bytes], path: Path) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(path, "w:gz") as tar:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mode = 0o755 if name.endswith(("ffmpeg", "uv")) else 0o644
            tar.addfile(info, io.BytesIO(data))
    return path


def item(path: Path, **more) -> dict:
    data = path.read_bytes()
    return {"url": path.as_uri(), "size": len(data), "sha256": hashlib.sha256(data).hexdigest(), **more}


def engine_files(version: str, build: str) -> dict[str, bytes]:
    here = Path(setup.__file__).parent
    return {
        "songengine-x/pyproject.toml": b"[project]\nname = 'songengine'\n",
        "songengine-x/src/songengine/__init__.py": f'__version__ = "{version}"\n'.encode(),
        "songengine-x/src/songengine/BUILD": f"{build}\n".encode(),
        "songengine-x/src/songengine/setup.py": (here / "setup.py").read_bytes(),
        "songengine-x/src/songengine/tools.py": (here / "tools.py").read_bytes(),
    }


class World:
    """A root with a stand-in uv and an unpacked engine, and a manifest beside it."""

    def __init__(self, tmp: Path, monkeypatch, key: str = "macos-arm64"):
        self.tmp, self.key = tmp, key
        # (an update runs the new engine's own setup as a program, which names the machine it is really on)
        self.host = setup.platform_key()
        self.root = tmp / "root"
        self.engine = self.root / "engine-0.1.0-aaa"
        for name, data in engine_files("0.1.0", "aaa 2026-12-01").items():
            f = self.engine / Path(name).relative_to("songengine-x")
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(data)
        uv = self.root / "uv"
        uv.write_text(FAKE_UV)
        uv.chmod(0o755)
        self.log = tmp / "uv.log"
        monkeypatch.setenv("UV_LOG", str(self.log))
        monkeypatch.setenv("FAKE_PY", sys.executable)
        monkeypatch.delenv("UV_FAIL", raising=False)
        monkeypatch.delenv(tools.ROOT_VAR, raising=False)
        monkeypatch.setattr(setup, "platform_key", lambda *a: key)
        monkeypatch.setattr(setup, "has_nvidia", lambda: False)
        self.ffmpeg = tar_of({"ffmpeg": b"#!/bin/sh\necho ffmpeg\n", "LICENSE.md": b"LGPL", "BUILD.txt": b"9.1"}, tmp / "files" / "ffmpeg-9.1.tar.gz")
        self.manifest = self.write_manifest("0.1.0", "aaa 2026-12-01")

    def write_manifest(self, version: str, build: str, **more) -> Path:
        pack = tar_of(engine_files(version, build), self.tmp / "files" / f"songengine-{version}.tar.gz")
        doc = {
            "version": version,
            "build": build,
            "pack": item(pack, name=pack.name),
            "platforms": {
                key: {"ffmpeg": item(self.ffmpeg, version="9.1", licence="LGPL-2.1-or-later", source_url="https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz")}
                for key in {self.key, self.host}
            },
            **more,
        }
        path = self.tmp / "files" / f"manifest-{version}.json"
        path.write_text(json.dumps(doc))
        return path

    def run(self, *args: str, manifest: Path | None | bool = True) -> tuple[int, list[dict]]:
        ap = argparse.ArgumentParser()
        setup.arguments(ap)
        argv = ["--root", str(self.root), "--json", *args]
        if manifest is True:
            argv += ["--manifest", str(self.manifest)]
        elif manifest:
            argv += ["--manifest", str(manifest)]
        out = io.StringIO()
        real = setup.Say
        setup.Say = lambda as_json=False, out_=out: real(as_json, out_)  # type: ignore[misc,assignment]
        try:
            code = setup.run(ap.parse_args(argv), self.engine / "src" / "songengine")
        finally:
            setup.Say = real  # type: ignore[misc]
        return code, [json.loads(line) for line in out.getvalue().splitlines()]

    def calls(self) -> list[str]:
        return self.log.read_text().splitlines() if self.log.exists() else []

    def installed(self) -> dict:
        return json.loads((self.root / tools.INSTALLED).read_text())


@pytest.fixture
def world(tmp_path, monkeypatch) -> World:
    return World(tmp_path, monkeypatch)


# -- a first install -----------------------------------------------------------------------------------------------


def test_a_first_install_puts_everything_in_the_root(world):
    code, lines = world.run()
    assert code == 0, lines
    assert (world.root / "bin" / "ffmpeg").read_text().startswith("#!/bin/sh")
    assert (world.root / "bin" / "LICENSE.md").is_file()
    what = world.installed()
    assert what["version"] == "0.1.0" and what["build"] == "aaa 2026-12-01" and what["engine"] == "engine-0.1.0-aaa"
    assert what["parts"] == ["models", "chords", "notes"]
    assert what["ffmpeg"]["version"] == "9.1" and what["ffmpeg"]["source_url"].endswith("ffmpeg-9.1.tar.xz")
    assert what["torch"] == {"choice": "", "version": "2.8.0", "gpu": None}
    (sync,) = world.calls()
    assert sync.startswith(f"sync --project {world.engine} --python 3.12 --no-dev --frozen")
    assert sync.endswith("--extra models --extra chords --extra notes")
    launcher = (world.root / "songengine").read_text()
    assert str(world.engine / ".venv" / "bin" / "songengine") in launcher and f'{tools.ROOT_VAR}="{world.root}"' in launcher
    assert not (world.root / "downloads" / "ffmpeg-9.1.tar.gz").exists()


def test_every_line_is_a_step_and_the_last_says_what_was_installed(world):
    code, lines = world.run()
    assert all(set(line) >= {"step", "fraction", "message"} for line in lines)
    assert [line["step"] for line in lines][-1] == "done" and lines[-1]["fraction"] == 1.0
    assert lines[-1]["result"]["parts"] == ["models", "chords", "notes"]
    steps = {line["step"] for line in lines}
    assert {"ffmpeg", "packages", "models", "done"} <= steps
    assert any("MB" in line["message"] for line in lines if line["step"] == "ffmpeg")


def test_a_person_is_told_how_to_start_it(world, capsys):
    ap = argparse.ArgumentParser()
    setup.arguments(ap)
    code = setup.run(ap.parse_args(["--root", str(world.root), "--manifest", str(world.manifest)]), world.engine / "src" / "songengine")
    said = capsys.readouterr().out
    assert code == 0
    assert "is installed in" in said and f'"{world.root / "songengine"}" serve --lan' in said
    assert "{" not in said


def test_uv_keeps_everything_inside_the_root(world):
    env = setup.uv_env(world.root)
    assert env["UV_CACHE_DIR"] == str(world.root / "cache") and env["UV_PYTHON_INSTALL_DIR"] == str(world.root / "python")
    # (UV_NO_CONFIG would also drop the engine's own [tool.uv] tables, and the lock can't be made without them)
    assert "UV_NO_CONFIG" not in env and env["UV_PYTHON_PREFERENCE"] == "only-managed"
    assert env["TORCH_HOME"].startswith(str(world.root)) and env["SONGENGINE_HOME"] == str(world.root / "state")
    assert "VIRTUAL_ENV" not in env


# -- what goes wrong -----------------------------------------------------------------------------------------------


def test_a_file_that_does_not_match_its_checksum_is_thrown_away_and_nothing_runs(world):
    doc = json.loads(world.manifest.read_text())
    doc["platforms"][world.key]["ffmpeg"]["sha256"] = "0" * 64
    world.manifest.write_text(json.dumps(doc))
    code, lines = world.run()
    assert code == 1 and lines[-1]["step"] == "failed" and "checksum" in lines[-1]["error"]
    assert not (world.root / "bin").exists() and not list((world.root / "downloads").glob("*"))
    assert world.calls() == [] and not (world.root / tools.INSTALLED).exists()


def test_a_download_that_stops_says_so(world):
    doc = json.loads(world.manifest.read_text())
    doc["platforms"][world.key]["ffmpeg"]["url"] = (world.tmp / "gone.tar.gz").as_uri()
    world.manifest.write_text(json.dumps(doc))
    code, lines = world.run()
    assert code == 1 and "download of FFmpeg stopped" in lines[-1]["error"]
    assert world.calls() == []


def test_a_manifest_that_cannot_be_fetched_says_so(world):
    code, lines = world.run(manifest=world.tmp / "no-manifest.json")
    assert code == 1 and "couldn't be fetched" in lines[-1]["error"]


def test_a_machine_the_manifest_has_nothing_for(world, monkeypatch):
    monkeypatch.setattr(setup, "platform_key", lambda *a: "macos-x64")
    code, lines = world.run()
    assert code == 1 and "no build for this machine (macos-x64)" in lines[-1]["error"]
    assert world.calls() == []


def test_too_little_disk_stops_a_first_install_before_anything_is_fetched(world, monkeypatch):
    world.manifest = world.write_manifest("0.1.0", "aaa 2026-12-01", sizes={"apple": {"disk_mb": 3000}})
    monkeypatch.setattr(setup, "free_mb", lambda _p: 1200)
    code, lines = world.run()
    assert code == 1 and "needs about 3.0 GB" in lines[-1]["error"] and "1.2 GB free" in lines[-1]["error"]
    assert not (world.root / "bin").exists() and world.calls() == []


def test_packages_that_will_not_install_leave_nothing_marked_installed(world, monkeypatch):
    monkeypatch.setenv("UV_FAIL", "sync")
    code, lines = world.run()
    assert code == 1 and "packages couldn't be installed" in lines[-1]["error"] and "stand-in failure" in lines[-1]["error"]
    assert not (world.root / tools.INSTALLED).exists()


def test_model_files_that_will_not_fetch_stop_it(world, monkeypatch):
    monkeypatch.setenv("PREFETCH_EXIT", "1")
    code, lines = world.run()
    assert code == 1 and "model files couldn't be fetched" in lines[-1]["error"]


# -- run again, parts, PyTorch -------------------------------------------------------------------------------------


def test_running_again_fetches_nothing_and_needs_no_manifest(world):
    assert world.run()[0] == 0
    world.ffmpeg.unlink()
    before = (world.root / "bin" / "ffmpeg").stat().st_mtime_ns
    code, lines = world.run(manifest=None)
    assert code == 0 and lines[-1]["step"] == "done"
    assert (world.root / "bin" / "ffmpeg").stat().st_mtime_ns == before
    assert not any(line["message"].startswith("Fetching FFmpeg") for line in lines)
    # (and with the manifest, the same FFmpeg is recognised by its checksum)
    code, lines = world.run()
    assert code == 0 and any(line["message"] == "FFmpeg is in place" for line in lines)


def test_a_part_is_added_and_taken_away(world):
    assert world.run()[0] == 0
    code, lines = world.run("--add", "online", manifest=None)
    assert code == 0 and world.installed()["parts"] == ["models", "chords", "notes", "online"]
    assert world.calls()[-1].endswith("--extra models --extra chords --extra notes --extra online")
    code, _ = world.run("--remove", "online", manifest=None)
    assert code == 0 and world.installed()["parts"] == ["models", "chords", "notes"]
    assert "--extra online" not in world.calls()[-1]


def test_a_part_that_does_not_exist(world):
    code, lines = world.run("--add", "karaoke")
    assert code == 1 and "no part called karaoke" in lines[-1]["error"]


def test_the_default_leaves_out_the_online_part_and_yourmt3(world):
    world.run()
    assert not {"online", "yourmt3"} & set(world.installed()["parts"])


@pytest.mark.parametrize(
    ("key", "nvidia", "force", "extra", "says"),
    [
        ("macos-arm64", False, None, "", "graphics chip"),
        ("macos-arm64", False, "cuda", "", "graphics chip"),
        ("windows-x64", True, None, "cuda", "an NVIDIA card was found"),
        ("windows-x64", False, None, "cpu", "takes longer"),
        ("linux-x64", False, None, "cpu", "takes longer"),
        ("linux-x64", True, "cpu", "cpu", "as asked"),
        ("linux-x64", False, "cuda", "cuda", "as asked"),
        ("linux-arm64", True, "cpu", "", "one build for arm64 Linux"),
        ("linux-arm64", False, None, "", "takes longer"),
    ],
)
def test_the_pytorch_build_follows_the_machine(key, nvidia, force, extra, says):
    got, told = setup.torch_choice(key, force, lambda: nvidia)
    assert got == extra and says in told


def test_the_chosen_build_is_installed_reported_and_kept(tmp_path, monkeypatch):
    world = World(tmp_path, monkeypatch, key="linux-x64")
    monkeypatch.setattr(setup, "has_nvidia", lambda: True)
    code, lines = world.run()
    assert code == 0 and world.calls()[-1].endswith("--extra notes --extra cuda")
    assert world.installed()["torch"]["choice"] == "cuda"
    assert any("NVIDIA card" in line["message"] for line in lines)
    # (the stand-in PyTorch can't use a card: the person is told what to do)
    assert any("driver may be too old" in line["message"] for line in lines)
    # asked for the processor: kept on the next run, even with a card found
    assert world.run("--cpu", manifest=None)[0] == 0 and world.installed()["torch"]["choice"] == "cpu"
    assert world.run(manifest=None)[0] == 0 and world.calls()[-1].endswith("--extra cpu")


def test_both_builds_cannot_be_asked_for(world):
    code, lines = world.run("--cuda", "--cpu")
    assert code == 1 and "can't both" in lines[-1]["error"]


@pytest.mark.parametrize(
    ("system", "machine", "key"),
    [("darwin", "arm64", "macos-arm64"), ("darwin", "x86_64", "macos-x64"), ("win32", "AMD64", "windows-x64"), ("linux", "x86_64", "linux-x64"), ("linux", "aarch64", "linux-arm64")],
)
def test_machines_are_named_as_the_manifest_names_them(system, machine, key):
    assert setup.platform_key(system, machine) == key


def test_a_machine_with_no_build():
    with pytest.raises(setup.SetupError, match="no build for this machine"):
        setup.platform_key("sunos", "sparc")


# -- the online part -----------------------------------------------------------------------------------------------


def test_the_online_part_is_updated_past_the_lock_file(world):
    world.run("--add", "online")
    code, lines = world.run("--update-online", manifest=None)
    assert code == 0 and any(line["message"] == "The online part is up to date" for line in lines)
    lock, sync = world.calls()[-2:]
    assert lock == f"lock --project {world.engine} --upgrade-package yt-dlp --upgrade-package yt-dlp-ejs"
    assert "--frozen" not in sync and sync.endswith("--extra online")


def test_updating_an_online_part_that_is_not_installed(world):
    world.run()
    code, lines = world.run("--update-online", manifest=None)
    assert code == 1 and "online part isn't installed" in lines[-1]["error"]


# -- updating ------------------------------------------------------------------------------------------------------


def test_an_update_replaces_the_engine_and_keeps_parts_and_models(world):
    world.run("--add", "online")
    (world.root / "models").mkdir(exist_ok=True)
    (world.root / "models" / "weights.bin").write_text("kept")
    (world.root / "state").mkdir(exist_ok=True)
    (world.root / "state" / "paired.json").write_text("kept")
    newer = world.write_manifest("0.2.0", "bbb 2026-12-20")
    code, lines = world.run("--update", manifest=newer)
    assert code == 0, lines
    what = world.installed()
    assert what["version"] == "0.2.0" and what["engine"] == "engine-0.2.0-bbb"
    assert what["parts"] == ["models", "chords", "notes", "online"]
    assert [p.name for p in world.root.glob("engine-*")] == ["engine-0.2.0-bbb"]
    assert (world.root / "models" / "weights.bin").read_text() == "kept" and (world.root / "state" / "paired.json").read_text() == "kept"
    assert "engine-0.2.0-bbb" in (world.root / "songengine").read_text()


def test_an_update_to_the_same_release_does_nothing(world):
    world.run()
    calls = len(world.calls())
    code, lines = world.run("--update")
    assert code == 0 and any("already the engine of that release" in line["message"] for line in lines)
    assert len(world.calls()) == calls


def test_an_update_that_fails_leaves_the_old_engine(world, monkeypatch):
    world.run()
    newer = world.write_manifest("0.2.0", "bbb 2026-12-20")
    monkeypatch.setenv("UV_FAIL", "sync")
    code, lines = world.run("--update", manifest=newer)
    assert code == 1 and "The one you had is still installed" in lines[-1]["error"]
    assert world.installed()["version"] == "0.1.0"
    assert [p.name for p in world.root.glob("engine-*")] == ["engine-0.1.0-aaa"]
    assert (world.engine / ".venv" / "bin" / "songengine").is_file()


# -- unpacking -----------------------------------------------------------------------------------------------------


def test_an_archive_cannot_write_outside_its_folder(tmp_path):
    bad = tar_of({"../escaped.txt": b"x", "ok.txt": b"y"}, tmp_path / "bad.tar.gz")
    with pytest.raises(setup.SetupError, match="outside its folder"):
        setup.unpack(bad, tmp_path / "into")
    assert not (tmp_path / "escaped.txt").exists()


def test_the_source_tree_needs_no_setup(tmp_path, monkeypatch):
    monkeypatch.delenv(tools.ROOT_VAR, raising=False)
    with pytest.raises(setup.SetupError, match="source tree"):
        setup.find_root(None, tmp_path / "clone" / "engine" / "src" / "songengine")
