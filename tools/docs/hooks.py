"""MkDocs hooks for the SongFu docs site (docs.songfu.app).

The guides in docs/ are written to read well on GitHub: they show pictures from
the repo's screenshots/ folder (`../screenshots/name.png`) and link to the
README (`../README.md`). MkDocs only serves what is inside docs/, so at build
time these hooks:

1. add each screenshot a guide refers to into the site as `screenshots/name.png`,
   and warn about one that is not in the repo (a strict build fails on it);
2. point the guides' picture links at those copies;
3. turn links to the README into links to it on GitHub;
4. give each page a lower-case address (GETTING-SONGS.md -> /getting-songs/);
5. raise the headings of a guide whose title is underlined with dashes. On GitHub that
   title is a second-level heading with `###` sections under it, which reads well there;
   on the site the theme would add a first-level title of its own above it, so every
   page had two. The title becomes the page's one first-level heading and `###` and
   deeper move up a level. Heading text, and so every anchor, stays the same.

The source files are never changed.
"""

from __future__ import annotations

import logging
import os
import re

from mkdocs.structure.files import File

# Under "mkdocs." so a strict build counts its warnings.
log = logging.getLogger("mkdocs.hooks.songfu")

README_URL = "https://github.com/songfu-app/songfu/blob/main/README.md"

# `](../screenshots/name.png)` or `](../screenshots/name.png "title")`
SHOT = re.compile(r"\]\(\s*\.\./screenshots/([^)\s#?]+)")
README = re.compile(r"\]\(\s*\.\./README\.md(#[^)\s]*)?")


def screenshot_names(markdown: str) -> list[str]:
    """The screenshot files a page refers to, in order, each once."""
    seen: dict[str, None] = {}
    for name in SHOT.findall(markdown):
        seen.setdefault(name, None)
    return list(seen)


SETEXT_TITLE = re.compile(r"\A(?P<title>[^\n#][^\n]*)\n-{3,}[ \t]*(?=\n|\Z)")
FENCE = re.compile(r"^(```|~~~)")
DEEP_HEADING = re.compile(r"^#(#{2,5} )")


def raise_headings(markdown: str) -> str:
    """For a guide that opens with a dash-underlined title: that title as `# Title`, and `###` and deeper
    one level up (not inside code fences). Any other page is returned as it is."""
    m = SETEXT_TITLE.match(markdown)
    if not m:
        return markdown
    out = [f"# {m.group('title').strip()}"]
    in_fence = False
    for line in markdown[m.end():].split("\n"):
        if FENCE.match(line):
            in_fence = not in_fence
        elif not in_fence:
            line = DEEP_HEADING.sub(r"\1", line)
        out.append(line)
    return "\n".join(out)


def rewrite_markdown(markdown: str) -> str:
    """A page's markdown made to work on the site: headings, picture links and README links."""
    markdown = raise_headings(markdown)
    markdown = SHOT.sub(lambda m: f"](screenshots/{m.group(1)}", markdown)
    return README.sub(lambda m: f"]({README_URL}{m.group(1) or ''}", markdown)


def missing_screenshots(pages: dict[str, str], shots_dir: str) -> list[tuple[str, str]]:
    """(page, file) for each screenshot a page refers to that is not in `shots_dir`."""
    return [
        (page, name)
        for page, markdown in pages.items()
        for name in screenshot_names(markdown)
        if not os.path.isfile(os.path.join(shots_dir, name))
    ]


def lower_case_dest(dest_uri: str) -> str:
    """A page's address in lower case: `GETTING-SONGS/index.html` -> `getting-songs/index.html`."""
    return dest_uri.lower()


def on_files(files, config):
    repo_root = os.path.dirname(os.path.abspath(config.config_file_path))
    shots_dir = os.path.join(repo_root, "screenshots")

    pages = {f.src_uri: f.content_string for f in files.documentation_pages()}
    for page, name in missing_screenshots(pages, shots_dir):
        log.warning("Doc file '%s' shows '../screenshots/%s', but screenshots/%s is not in the repo.", page, name, name)

    wanted = sorted({name for markdown in pages.values() for name in screenshot_names(markdown)})
    for name in wanted:
        src = os.path.join(shots_dir, name)
        if os.path.isfile(src):
            files.append(File.generated(config, f"screenshots/{name}", abs_src_path=src))

    for f in files.documentation_pages():
        lowered = lower_case_dest(f.dest_uri)
        if lowered != f.dest_uri:
            f.dest_uri = lowered
            # These are worked out from dest_uri once and kept: drop them so they follow it.
            for cached in ("abs_dest_path", "url"):
                f.__dict__.pop(cached, None)
    return files


def on_page_markdown(markdown, page, config, files):
    return rewrite_markdown(markdown)
