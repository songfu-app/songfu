"""Which code the engine is, so a worker on another computer can be told apart from an old copy."""

import subprocess

import songengine
from songengine import build


def test_a_clone_names_its_commit():
    build.cache_clear()
    head = subprocess.run(["git", "-C", str(songengine.HERE), "log", "-1", "--format=%h %cs"], capture_output=True, text=True).stdout.strip()
    assert build().startswith(head)


def test_a_copy_names_the_commit_it_was_copied_from(tmp_path):
    # a copy (not a clone): what copy-to.sh wrote, and nothing at all when it wrote nothing
    (tmp_path / "bare").mkdir()
    assert build(tmp_path / "bare") == ""
    (tmp_path / "copied").mkdir()
    (tmp_path / "copied" / "BUILD").write_text("6f944d2 2026-12-01 with changes\n")
    assert build(tmp_path / "copied") == "6f944d2 2026-12-01 with changes"


def test_the_engine_names_itself_with_its_build(monkeypatch):
    monkeypatch.setattr(songengine, "build", lambda: "6f944d2 2026-12-01")
    assert songengine.version_line() == f"songengine {songengine.__version__} (6f944d2 2026-12-01)"
    monkeypatch.setattr(songengine, "build", lambda: "")
    assert songengine.version_line().endswith("(build unknown)")
