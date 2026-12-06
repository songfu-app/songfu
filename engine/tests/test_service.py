"""`songengine service`: the file each system gets, and the commands that load it. Nothing here touches launchd,
systemd or the Task Scheduler: a stand-in records what would be run."""

from __future__ import annotations

import plistlib
from pathlib import Path
from types import SimpleNamespace

import pytest

from songengine import service


class Runs:
    def __init__(self, fail: tuple[str, ...] = ()):
        self.cmds: list[list[str]] = []
        self.fail = fail

    def __call__(self, cmd, **_):
        self.cmds.append(list(cmd))
        bad = any(word in cmd for word in self.fail)
        return SimpleNamespace(returncode=1 if bad else 0, stdout="", stderr="refused" if bad else "")


def test_a_mac_gets_a_launch_agent_that_runs_the_launcher(tmp_path: Path):
    root, home, run = tmp_path / "songfu-engine", tmp_path / "home", Runs()
    told = service.install(root, run=run, home=home, system="darwin", uid=501)
    path = home / "Library/LaunchAgents/app.songfu.engine.plist"
    got = plistlib.loads(path.read_bytes())
    assert got["Label"] == "app.songfu.engine"
    assert got["ProgramArguments"] == [str(root / "songengine"), "serve", "--lan"]
    assert got["RunAtLoad"] is True and got["KeepAlive"] is True
    assert got["StandardOutPath"] == got["StandardErrorPath"] == str(root / "state/worker.log")
    assert (root / "state").is_dir()
    # (one from before is unloaded first, then this one is loaded)
    assert run.cmds == [["launchctl", "bootout", "gui/501/app.songfu.engine"], ["launchctl", "bootstrap", "gui/501", str(path)]]
    assert "log in" in told
    assert service.remove(run=Runs(), home=home, system="darwin", uid=501) == "The worker no longer starts by itself."
    assert not path.exists()
    assert service.remove(run=Runs(), home=home, system="darwin", uid=501) == "No service was set up."


def test_a_folder_with_odd_characters_stays_one_word(tmp_path: Path):
    root = tmp_path / "Tom & Jerry's <engine>"
    got = plistlib.loads(service.plist(root, 5000).encode())
    assert got["ProgramArguments"] == [str(root / "songengine"), "serve", "--lan", "--port", "5000"]
    assert f'ExecStart="{root / "songengine"}" "serve" "--lan" "--port" "5000"' in service.unit(root, 5000)


def test_linux_gets_a_user_unit_and_is_told_about_lingering(tmp_path: Path, monkeypatch):
    monkeypatch.delenv("XDG_CONFIG_HOME", raising=False)
    root, home = tmp_path / "songfu-engine", tmp_path / "home"
    run = Runs(fail=("enable-linger",))
    told = service.install(root, run=run, home=home, system="linux")
    path = home / ".config/systemd/user/songfu-engine.service"
    text = path.read_text()
    assert f'ExecStart="{root / "songengine"}" "serve" "--lan"\n' in text
    assert "Restart=on-failure" in text and "WantedBy=default.target" in text
    assert f"StandardOutput=append:{root / 'state/worker.log'}" in text
    assert run.cmds[:2] == [["systemctl", "--user", "daemon-reload"], ["systemctl", "--user", "enable", "--now", "songfu-engine.service"]]
    # (lingering couldn't be turned on without an administrator: said, with the command)
    assert "sudo loginctl enable-linger" in told
    assert "sudo" not in service.install(root, run=Runs(), home=home, system="linux")
    run = Runs()
    assert service.remove(run=run, home=home, system="linux") == "The worker no longer starts by itself."
    assert not path.exists() and ["systemctl", "--user", "disable", "--now", "songfu-engine.service"] in run.cmds


def test_a_machine_without_systemd_is_told_how_to_start_it(tmp_path: Path):
    with pytest.raises(service.ServiceError) as e:
        service.install(tmp_path / "e", run=Runs(fail=("daemon-reload",)), home=tmp_path, system="linux")
    assert "serve --lan" in str(e.value) and "refused" in str(e.value)
    with pytest.raises(service.ServiceError):
        service.install(tmp_path / "e", run=Runs(), home=tmp_path, system="sunos5")


def test_windows_gets_a_scheduled_task(tmp_path: Path):
    root, run = tmp_path / "songfu-engine", Runs()
    told = service.install(root, port=5000, run=run, home=tmp_path, system="win32")
    create = run.cmds[0]
    assert create[:4] == ["schtasks", "/Create", "/TN", "SongFu engine"]
    command = create[create.index("/TR") + 1]
    assert f'"{root / "songengine.cmd"}" serve --lan --port 5000' in command and "worker.log" in command
    assert create[create.index("/SC") + 1] == "ONLOGON" and "/F" in create
    # (no administrator: the task runs as the person, with their own rights)
    assert create[create.index("/RL") + 1] == "LIMITED"
    assert run.cmds[1] == ["schtasks", "/Run", "/TN", "SongFu engine"]
    assert "Scheduled Task" in told
    with pytest.raises(service.ServiceError):
        service.install(root, run=Runs(fail=("/Create",)), home=tmp_path, system="win32")
    run = Runs()
    service.remove(run=run, home=tmp_path, system="win32")
    assert ["schtasks", "/Delete", "/TN", "SongFu engine", "/F"] in run.cmds


def test_an_engine_in_the_source_tree_has_no_service(monkeypatch, capsys):
    monkeypatch.delenv(service.tools.ROOT_VAR, raising=False)
    assert service.run(SimpleNamespace(what="install", port=service.PORT)) == 1
    assert "installed engine" in capsys.readouterr().err


def test_the_log_shows_what_the_worker_said(tmp_path: Path, monkeypatch, capsys):
    root = tmp_path / "songfu-engine"
    (root / "state").mkdir(parents=True)
    (root / "songengine").write_text("#!/bin/sh\n")
    monkeypatch.setenv(service.tools.ROOT_VAR, str(root))
    assert service.run(SimpleNamespace(what="log", port=service.PORT)) == 0
    assert "Nothing yet" in capsys.readouterr().out
    (root / "state/worker.log").write_text("\n".join(f"line {i}" for i in range(40)) + "\nPairing code: 123456\n")
    assert service.run(SimpleNamespace(what="log", port=service.PORT)) == 0
    out = capsys.readouterr().out
    assert "Pairing code: 123456" in out and "line 10\n" not in out
