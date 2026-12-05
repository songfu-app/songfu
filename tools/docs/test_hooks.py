"""Tests for the docs site's build hooks (tools/docs/hooks.py).

    uv run --with-requirements tools/docs/requirements.txt --with pytest pytest tools/docs
"""

import logging
import os
import shutil
import subprocess
import sys

import pytest

sys.path.insert(0, os.path.dirname(__file__))

import hooks  # noqa: E402

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def test_screenshot_links_point_into_the_site():
    md = "![The card](../screenshots/watch-folder.png)\n\nand ![again](../screenshots/library-labelled.png)"
    out = hooks.rewrite_markdown(md)
    assert "![The card](screenshots/watch-folder.png)" in out
    assert "![again](screenshots/library-labelled.png)" in out
    assert "../screenshots" not in out


def test_a_picture_with_a_title_keeps_it():
    out = hooks.rewrite_markdown('![x](../screenshots/a.png "The title")')
    assert out == '![x](screenshots/a.png "The title")'


def test_readme_links_go_to_github_and_keep_their_anchor():
    out = hooks.rewrite_markdown("[keys](../README.md#keyboard-shortcuts) and [the README](../README.md)")
    assert f"[keys]({hooks.README_URL}#keyboard-shortcuts)" in out
    assert f"[the README]({hooks.README_URL})" in out


def test_links_between_guides_are_left_alone():
    md = "[the keys](GETTING-SONGS.md#psarcs-and-the-keys), [install](INSTALL.md), ![in docs](pictures/x.png)"
    assert hooks.rewrite_markdown(md) == md


def test_a_dash_underlined_title_becomes_the_pages_one_top_heading():
    md = "Playing\n-------\n\nIntro.\n\n### Loops\n\n#### A loop\n\n```\n### not a heading\n```\n\n## Kept\n"
    out = hooks.rewrite_markdown(md)
    assert out.startswith("# Playing\n")
    assert "\n## Loops\n" in out and "\n### A loop\n" in out
    assert "\n### not a heading\n" in out, "code fences are left alone"
    assert "\n## Kept\n" in out, "a second-level heading has nowhere to go and stays"


def test_a_page_with_a_hash_title_keeps_its_headings():
    md = "# MuScriptor\n\n## What it is\n\n### Detail\n"
    assert hooks.rewrite_markdown(md) == md


def test_screenshot_names_are_listed_once_each_in_order():
    md = "![a](../screenshots/b.png) ![a](../screenshots/a.png) ![again](../screenshots/b.png)"
    assert hooks.screenshot_names(md) == ["b.png", "a.png"]


def test_a_screenshot_that_is_not_in_the_repo_is_reported(tmp_path):
    (tmp_path / "here.png").write_bytes(b"png")
    pages = {"GUIDE.md": "![ok](../screenshots/here.png) ![gone](../screenshots/made-up.png)"}
    assert hooks.missing_screenshots(pages, str(tmp_path)) == [("GUIDE.md", "made-up.png")]


def test_addresses_are_lower_case():
    assert hooks.lower_case_dest("GETTING-SONGS/index.html") == "getting-songs/index.html"
    assert hooks.lower_case_dest("BUILDING-macOS/index.html") == "building-macos/index.html"
    assert hooks.lower_case_dest("index.html") == "index.html"


# The rest build a small site with MkDocs itself, so they also cover what MkDocs does with the hooks' work.


def build(tmp_path, guide: str):
    """Build a one-guide site in `tmp_path` with the real hooks; returns (exit code, output, site dir)."""
    docs = tmp_path / "docs"
    docs.mkdir()
    (docs / "index.md").write_text("# Home\n\n[the guide](GUIDE.md#a-section)\n")
    (docs / "GUIDE.md").write_text(guide)
    shots = tmp_path / "screenshots"
    shots.mkdir()
    (shots / "used.png").write_bytes(b"\x89PNG\r\n\x1a\n")
    (shots / "unused.png").write_bytes(b"\x89PNG\r\n\x1a\n")
    (tmp_path / "README.md").write_text("# Readme\n")
    hooks_dir = tmp_path / "tools" / "docs"
    hooks_dir.mkdir(parents=True)
    shutil.copy(os.path.join(REPO, "tools", "docs", "hooks.py"), hooks_dir / "hooks.py")
    (tmp_path / "mkdocs.yml").write_text(
        "site_name: t\n"
        "hooks: [tools/docs/hooks.py]\n"
        "validation: {omitted_files: warn, absolute_links: warn, unrecognized_links: warn, anchors: warn}\n"
        "nav: [{Home: index.md}, {Guide: GUIDE.md}]\n"
    )
    run = subprocess.run(
        # Not --quiet: it hides warnings, and a strict build only fails on warnings it gets to see.
        [sys.executable, "-m", "mkdocs", "build", "--strict"],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        env={**os.environ, "NO_MKDOCS_2_WARNING": "1"},
    )
    return run.returncode, run.stdout + run.stderr, tmp_path / "site"


GOOD = "# Guide\n\n## A section\n\n![shot](../screenshots/used.png)\n\n[readme](../README.md)\n"


def test_a_good_site_builds_with_its_pictures_and_lower_case_addresses(tmp_path):
    code, out, site = build(tmp_path, GOOD)
    assert code == 0, out
    assert (site / "screenshots" / "used.png").is_file()
    assert not (site / "screenshots" / "unused.png").exists(), "a screenshot no guide shows is not published"
    page = (site / "guide" / "index.html").read_text()
    assert 'src="../screenshots/used.png"' in page
    assert f'href="{hooks.README_URL}"' in page
    assert not (site / "GUIDE").exists() or os.path.samefile(site / "GUIDE", site / "guide")
    assert 'href="guide/#a-section"' in (site / "index.html").read_text()


def test_a_missing_picture_fails_the_strict_build_and_names_the_guide(tmp_path):
    code, out, _ = build(tmp_path, GOOD.replace("used.png", "made-up.png"))
    assert code != 0
    assert "GUIDE.md" in out and "made-up.png" in out


def test_a_dead_anchor_fails_the_strict_build(tmp_path):
    code, out, _ = build(tmp_path, GOOD.replace("## A section", "## Another name"))
    assert code != 0
    assert "index.md" in out and "#a-section" in out


def test_the_hook_warns_under_the_mkdocs_logger():
    # A strict build counts warnings from loggers under "mkdocs": the hook's must be one of them.
    assert hooks.log.name.startswith("mkdocs.")
    assert isinstance(hooks.log, logging.Logger)


if __name__ == "__main__":
    raise SystemExit(pytest.main([__file__]))
