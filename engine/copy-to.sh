#!/bin/sh
# Copies this engine folder to a worker on another computer, with a BUILD file naming the commit it was copied
# from. The worker prints that when it starts ("songengine 0.1.0 (6f944d2 2026-12-01)"), so you can see whether
# it runs the code you have here. The worker's own .venv is left as it is.
#
#   engine/copy-to.sh you@192.168.1.20:songengine/
set -e
dest="$1"
if [ -z "$dest" ]; then
    echo "usage: $0 you@host:folder/   (the folder on the worker the engine goes in)" >&2
    exit 2
fi
here="$(cd "$(dirname "$0")" && pwd)"
stamp="$(git -C "$here" log -1 --format='%h %cs')"
if [ -n "$(git -C "$here" status --porcelain -- .)" ]; then
    stamp="$stamp with changes"
fi
echo "$stamp" > "$here/src/songengine/BUILD"
rsync -a --exclude .venv --exclude __pycache__ --exclude .pytest_cache --exclude '*.egg-info' "$here/" "$dest"
echo "copied the engine ($stamp) to $dest"
