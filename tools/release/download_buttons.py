#!/usr/bin/env python3
"""Put a download button for each app file at the top of a release's notes.

    download_buttons.py TAG            # GH_REPO and GH_TOKEN as gh wants them
    download_buttons.py TAG --print    # show the new notes, change nothing

The buttons sit between two markers, so each release workflow can run this after it uploads its file: the block
is rebuilt from the files the release has now, and the rest of the notes is left as it was. The images are
.github/release-assets/*.svg on main (made by make_buttons.py); each one links to the
file in this release, not the latest one, so old notes keep pointing at their own files.
"""

import json
import os
import re
import subprocess
import sys

START, END = "<!-- download-buttons:start -->", "<!-- download-buttons:end -->"

# (file name pattern, image, alt text), in the order shown
BUTTONS = [
    (r"^SongFu-.+-macos-universal\.dmg$", "download-macos.svg", "Download for macOS: Apple silicon and Intel"),
    (r"^SongFu-.+-windows-x64\.zip$", "download-windows.svg", "Download for Windows: Windows 10 and 11, 64-bit (beta)"),
]
WIDTH, HEIGHT = 266, 56


def block(repo, tag, assets):
    links = []
    for pattern, image, alt in BUTTONS:
        name = next((a for a in assets if re.match(pattern, a)), None)
        if not name:
            continue
        src = f"https://raw.githubusercontent.com/{repo}/main/.github/release-assets/{image}"
        href = f"https://github.com/{repo}/releases/download/{tag}/{name}"
        links.append(f'<a href="{href}"><img src="{src}" alt="{alt}" width="{WIDTH}" height="{HEIGHT}"></a>')
    if not links:
        return ""
    return f"{START}\n<p>\n" + "\n".join(links) + "\n</p>\n" + END


def with_block(body, new):
    """The notes with the button block replaced, or put first when there is none yet."""
    body = body.replace("\r\n", "\n")
    old = re.compile(re.escape(START) + r".*?" + re.escape(END) + r"\n*", re.S)
    rest = old.sub("", body, count=1).lstrip("\n")
    if not new:
        return rest
    return f"{new}\n\n{rest}" if rest else new + "\n"


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 1:
        sys.exit(__doc__)
    tag = args[0]
    repo = os.environ.get("GH_REPO") or "songfu-app/songfu"
    out = subprocess.run(
        ["gh", "release", "view", tag, "--repo", repo, "--json", "body,assets"],
        check=True, capture_output=True, text=True,
    ).stdout
    rel = json.loads(out)
    assets = [a["name"] for a in rel.get("assets", [])]
    notes = with_block(rel.get("body") or "", block(repo, tag, assets))
    if "--print" in sys.argv:
        print(notes)
        return
    if notes.strip() == (rel.get("body") or "").replace("\r\n", "\n").strip():
        print("the buttons are already there")
        return
    subprocess.run(["gh", "release", "edit", tag, "--repo", repo, "--notes-file", "-"], input=notes, text=True, check=True)
    print(f"buttons for {tag}: {', '.join(a for a in assets if any(re.match(p, a) for p, _, _ in BUTTONS))}")


if __name__ == "__main__":
    main()
