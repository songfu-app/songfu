#!/bin/sh
# Installs the SongFu song engine on a Mac or a Linux machine that doesn't run SongFu, into one folder, so it can make
# songs for the computer you play on (a worker). Nothing outside that folder is changed, and deleting the folder
# removes it. Needs only what the system comes with: sh, curl and tar.
#
#   curl -fsSL https://songfu.app/engine/install.sh | sh
#   curl -fsSL https://songfu.app/engine/install.sh | sh -s -- --dir /srv/songfu-engine --cpu --service
#
#   --dir DIR        where it goes (default: ~/songfu-engine)
#   --release TAG    a release's engine, such as v0.1.5 (default: the latest)
#   --cpu, --cuda    the PyTorch build, in place of the one picked by looking for an NVIDIA card
#   --service        start the worker whenever this machine starts
#   --manifest SRC   another manifest: an address, or a file with its .txt form beside it (for testing)
#
# It reads the release's manifest, fetches uv and the engine's code, checks both against their published checksums,
# and hands over to the engine's own `setup`, which installs the rest and says how to start it.
set -eu

dir="$HOME/songfu-engine"
release=latest
manifest=""
service=0
pass=""
while [ $# -gt 0 ]; do
    case "$1" in
        --dir) dir="$2"; shift ;;
        --release) release="$2"; shift ;;
        --manifest) manifest="$2"; shift ;;
        --cpu | --cuda) pass="$pass $1" ;;
        --service) service=1 ;;
        -h | --help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "install.sh: unknown option $1 (see --help)" >&2; exit 2 ;;
    esac
    shift
done
[ -n "$manifest" ] || manifest="https://songfu.app/api/engine/$release"

say() { printf '%s\n' "$*"; }
stop() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }

case "$(uname -s)" in
    Darwin) os=macos ;;
    Linux) os=linux ;;
    *) stop "this script is for macOS and Linux. On Windows, use install.ps1." ;;
esac
case "$(uname -m)" in
    arm64 | aarch64) cpu=arm64 ;;
    x86_64 | amd64) cpu=x64 ;;
    *) stop "the song engine has no build for this processor ($(uname -m))." ;;
esac
key="$os-$cpu"

command -v curl >/dev/null 2>&1 || stop "curl is needed and isn't installed."
command -v tar >/dev/null 2>&1 || stop "tar is needed and isn't installed."
if command -v sha256sum >/dev/null 2>&1; then
    sum() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
    sum() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
    stop "sha256sum or shasum is needed to check the downloads, and neither is installed."
fi

mkdir -p "$dir/downloads"
dir="$(cd "$dir" && pwd)"
down="$dir/downloads"

# get SRC DEST: an address or a file
get() {
    case "$1" in
        *://*) curl -fsSL --retry 3 -o "$2" "$1" || stop "couldn't fetch $1. Check the connection and run this again." ;;
        *) cp "$1" "$2" || stop "couldn't read $1." ;;
    esac
}

get "$manifest" "$down/manifest.json"
case "$manifest" in
    *.json) get "${manifest%.json}.txt" "$down/manifest.txt" ;;
    *) get "$manifest.txt" "$down/manifest.txt" ;;
esac
version="$(sed -n 's/^version //p' "$down/manifest.txt")"
build="$(sed -n 's/^build //p' "$down/manifest.txt")"
python="$(sed -n 's/^python //p' "$down/manifest.txt")"
[ -n "$version" ] || stop "the manifest at $manifest isn't readable."

# fetch_checked WHAT PLATFORM DEST: fetch the file the manifest names, and refuse it unless its checksum matches
fetch_checked() {
    line="$(grep "^$1 $2 " "$down/manifest.txt" || true)"
    [ -n "$line" ] || stop "the song engine has no build for this machine ($key)."
    want="$(printf '%s' "$line" | cut -d' ' -f3)"
    url="$(printf '%s' "$line" | cut -d' ' -f5-)"
    if [ -f "$3" ] && [ "$(sum "$3")" = "$want" ]; then
        return 0
    fi
    get "$url" "$3.part"
    if [ "$(sum "$3.part")" != "$want" ]; then
        rm -f "$3.part"
        stop "$1 was damaged on the way (its checksum doesn't match the published one). Run this again."
    fi
    mv "$3.part" "$3"
}

say "Installing the SongFu song engine $version in $dir"
say "  Fetching uv"
fetch_checked uv "$key" "$down/uv.tar.gz"
rm -rf "$down/uv-unpacked"
mkdir -p "$down/uv-unpacked"
tar -xzf "$down/uv.tar.gz" -C "$down/uv-unpacked"
found="$(find "$down/uv-unpacked" -type f -name uv | head -n 1)"
[ -n "$found" ] || stop "the uv that was fetched has no uv program in it."
mv "$found" "$dir/uv"
chmod +x "$dir/uv"
rm -rf "$down/uv-unpacked" "$down/uv.tar.gz"

say "  Fetching the engine"
fetch_checked pack - "$down/songengine.tar.gz"
engine="$dir/engine-$version"
[ "$build" = "-" ] || engine="$engine-$build"
rm -rf "$engine.new"
mkdir -p "$engine.new"
tar -xzf "$down/songengine.tar.gz" -C "$engine.new" --strip-components 1
rm -rf "$engine"
mv "$engine.new" "$engine"
rm -f "$down/songengine.tar.gz"

# (everything uv writes stays in the folder, and a uv of your own is neither used nor changed)
export UV_CACHE_DIR="$dir/cache" UV_PYTHON_INSTALL_DIR="$dir/python" UV_PYTHON_PREFERENCE=only-managed UV_NO_PROGRESS=1
unset VIRTUAL_ENV UV_PROJECT_ENVIRONMENT PYTHONPATH PYTHONHOME || true
# shellcheck disable=SC2086
"$dir/uv" run --no-project --python "${python:-3.12}" "$engine/src/songengine/setup.py" --root "$dir" --manifest "$down/manifest.json" $pass

if [ "$service" = 1 ]; then
    "$dir/songengine" service install
fi
