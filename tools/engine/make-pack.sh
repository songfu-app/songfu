#!/bin/sh
# Makes the engine pack a release carries: the `engine` folder as songengine-<version>.tar.gz, with its lock file and
# a BUILD file naming the commit, and without tests, caches or a .venv. `songengine setup` installs from it.
#
#   tools/engine/make-pack.sh OUT_DIR        prints the pack's path
set -eu
out="${1:?usage: make-pack.sh OUT_DIR}"
here="$(cd "$(dirname "$0")/../.." && pwd)"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
version="$(sed -n 's/^__version__ = "\(.*\)"/\1/p' "$here/engine/src/songengine/__init__.py")"
[ -n "$version" ] || { echo "no __version__ in engine/src/songengine/__init__.py" >&2; exit 1; }
stamp="$(git -C "$here" log -1 --format='%h %cs')"
if [ -n "$(git -C "$here" status --porcelain -- engine)" ]; then
    stamp="$stamp with changes"
fi
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
top="$stage/songengine-$version"
mkdir -p "$top"
cp "$here/engine/pyproject.toml" "$here/engine/uv.lock" "$here/engine/README.md" "$top/"
cp "$here/LICENSE" "$top/LICENSE"
(cd "$here/engine" && find src -type f ! -path '*/__pycache__/*' ! -name '*.pyc' ! -name BUILD ! -path '*.egg-info/*' | while read -r f; do
    mkdir -p "$top/$(dirname "$f")"
    cp "$f" "$top/$f"
done)
echo "$stamp" > "$top/src/songengine/BUILD"
pack="$out/songengine-$version.tar.gz"
# (names sorted and no owner, so the same commit makes the same listing)
(cd "$stage" && find "songengine-$version" -type f | LC_ALL=C sort | COPYFILE_DISABLE=1 tar -czf "$pack" -T -)
echo "$pack"
