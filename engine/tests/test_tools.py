"""Where the engine looks for FFmpeg, and which folders an installed engine keeps its things in."""

from __future__ import annotations

import os
from pathlib import Path

import pytest

from songengine import audio, metadata, tools
from songengine.jobs import JobError


def program(path: Path) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("#!/bin/sh\nexit 0\n")
    path.chmod(0o755)
    return path


@pytest.fixture
def bare(monkeypatch, tmp_path):
    """No root, no named FFmpeg, and a PATH with nothing on it."""
    monkeypatch.delenv(tools.ROOT_VAR, raising=False)
    monkeypatch.delenv(tools.FFMPEG_VAR, raising=False)
    empty = tmp_path / "empty-path"
    empty.mkdir()
    monkeypatch.setenv("PATH", str(empty))
    return empty


def installed_root(tmp_path: Path) -> Path:
    root = tmp_path / "root"
    program(root / "bin" / tools.exe("ffmpeg"))
    (root / tools.INSTALLED).write_text("{}")
    return root


def test_no_ffmpeg_anywhere_is_none_and_a_job_says_so(bare, tmp_path):
    assert tools.ffmpeg() is None
    with pytest.raises(JobError, match="FFmpeg isn't installed"):
        audio.decode(tmp_path / "song.mp3")
    assert metadata.cover_jpeg(b"\xff\xd8 a picture") is None


def test_the_path_is_used_when_the_engine_has_none_of_its_own(bare):
    on_path = program(bare / tools.exe("ffmpeg"))
    assert tools.ffmpeg() == str(on_path)


def test_the_engines_own_ffmpeg_comes_before_the_path(bare, tmp_path, monkeypatch):
    program(bare / tools.exe("ffmpeg"))
    root = installed_root(tmp_path)
    monkeypatch.setenv(tools.ROOT_VAR, str(root))
    assert tools.ffmpeg() == str(root / "bin" / tools.exe("ffmpeg"))


def test_a_named_ffmpeg_comes_before_both(bare, tmp_path, monkeypatch):
    program(bare / tools.exe("ffmpeg"))
    monkeypatch.setenv(tools.ROOT_VAR, str(installed_root(tmp_path)))
    named = program(tmp_path / "other" / "my-ffmpeg")
    monkeypatch.setenv(tools.FFMPEG_VAR, str(named))
    assert tools.ffmpeg() == str(named)


def test_a_named_ffmpeg_that_is_not_there_is_none(bare, tmp_path, monkeypatch):
    program(bare / tools.exe("ffmpeg"))
    monkeypatch.setenv(tools.FFMPEG_VAR, str(tmp_path / "gone" / "ffmpeg"))
    assert tools.ffmpeg() is None


def test_decode_runs_the_ffmpeg_it_found(bare, tmp_path, monkeypatch):
    root = installed_root(tmp_path)
    monkeypatch.setenv(tools.ROOT_VAR, str(root))
    ran = []

    def run(cmd, **_):
        ran.append(cmd[0])
        raise OSError("stand-in")

    monkeypatch.setattr(audio.subprocess, "run", run)
    with pytest.raises(OSError):
        audio.decode(tmp_path / "song.mp3")
    assert ran == [str(root / "bin" / tools.exe("ffmpeg"))]


def test_an_installed_engine_finds_its_root_from_where_its_code_is(tmp_path, monkeypatch):
    monkeypatch.delenv(tools.ROOT_VAR, raising=False)
    root = installed_root(tmp_path)
    here = root / "engine-0.1.0" / "src" / "songengine"
    here.mkdir(parents=True)
    assert tools.root(here) == root
    # (the source tree has no installed.json two folders above its code)
    assert tools.root(tmp_path / "clone" / "engine" / "src" / "songengine") is None


def test_adopting_the_root_keeps_what_the_person_set(tmp_path, monkeypatch):
    root = installed_root(tmp_path)
    monkeypatch.setenv(tools.ROOT_VAR, str(root))
    for name in tools.folders(root):
        monkeypatch.delenv(name, raising=False)
    monkeypatch.setenv("HF_HOME", "/somewhere/else")
    assert tools.adopt_root() == root
    assert os.environ["HF_HOME"] == "/somewhere/else"
    assert os.environ["TORCH_HOME"] == str(root / "models" / "torch")
    assert os.environ["SONGENGINE_HOME"] == str(root / "state")


def test_no_root_changes_nothing(bare, monkeypatch):
    monkeypatch.delenv("TORCH_HOME", raising=False)
    assert tools.adopt_root() is None
    assert "TORCH_HOME" not in os.environ


def test_an_installed_engine_says_what_setup_wrote(tmp_path, monkeypatch):
    root = installed_root(tmp_path)
    (root / tools.INSTALLED).write_text('{"parts": ["models", "notes"], "torch": {"choice": "cuda", "version": "2.14.1+cu130", "gpu": "cuda"}}')
    monkeypatch.setenv(tools.ROOT_VAR, str(root))
    monkeypatch.delenv(tools.FFMPEG_VAR, raising=False)
    assert tools.installed() == {"root": str(root), "parts": ["models", "notes"], "torch": {"build": "cuda", "version": "2.14.1+cu130", "gpu": "cuda"}, "ffmpeg": True}


def test_an_engine_in_the_source_tree_says_what_it_can_import(bare):
    got = tools.installed()
    assert got["root"] is None and got["ffmpeg"] is False
    assert isinstance(got["parts"], list) and set(got["torch"]) == {"build", "version", "gpu"}
