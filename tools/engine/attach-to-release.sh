#!/bin/sh
# Attaches the song engine to a release: the engine pack, its manifest in both forms and the two install scripts
# (songfu.app serves the manifest and the scripts from here), with their lines added to the release's SHA256SUMS.txt. Run by both release workflows (in their release-assets group, so one at a time):
# the first one to run attaches it, and the other finds it there and does nothing, so a release never carries two
# packs with different checksums.
#
#   GH_TOKEN=... GH_REPO=owner/repo tools/engine/attach-to-release.sh TAG
set -eu
tag="${1:?usage: attach-to-release.sh TAG}"
repo="${GH_REPO:?GH_REPO is not set}"
here="$(cd "$(dirname "$0")/../.." && pwd)"

if gh release view "$tag" --json assets --jq '.assets[].name' | grep -q '^engine-manifest\.json$'; then
    echo "the release $tag has its engine already"
    exit 0
fi

out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
pack="$("$here/tools/engine/make-pack.sh" "$out" | tail -n 1)"
base="https://github.com/$repo/releases/download/$tag"
python3 "$here/tools/engine/manifest.py" "$pack" "$base" > "$out/engine-manifest.json"
python3 "$here/tools/engine/manifest.py" "$pack" "$base" --text > "$out/engine-manifest.txt"

# the pack is one `uv sync --frozen` accepts: its lock file is there and names what pyproject.toml does
tar -tzf "$pack" | grep -q '/uv\.lock$' || { echo "the pack has no uv.lock" >&2; exit 1; }
tar -tzf "$pack" | grep -q '/src/songengine/BUILD$' || { echo "the pack has no BUILD" >&2; exit 1; }

if command -v sha256sum >/dev/null 2>&1; then sum="sha256sum"; else sum="shasum -a 256"; fi
gh release download "$tag" --pattern SHA256SUMS.txt --output "$out/old-sums.txt" 2>/dev/null || : > "$out/old-sums.txt"
cp "$here/tools/engine/install.sh" "$here/tools/engine/install.ps1" "$out/"
names="$(basename "$pack") engine-manifest.json engine-manifest.txt install.sh install.ps1"
{
    # (lines for these names from an earlier try are replaced)
    grep -v -e " \*\{0,1\}$(basename "$pack")\$" -e ' \*\{0,1\}engine-manifest\.json$' -e ' \*\{0,1\}engine-manifest\.txt$' \
        -e ' \*\{0,1\}install\.sh$' -e ' \*\{0,1\}install\.ps1$' "$out/old-sums.txt" || true
    # shellcheck disable=SC2086
    (cd "$out" && $sum $names)
} > "$out/SHA256SUMS.txt"
cat "$out/SHA256SUMS.txt"
gh release upload "$tag" "$pack" "$out/engine-manifest.json" "$out/engine-manifest.txt" "$out/install.sh" "$out/install.ps1" \
    "$out/SHA256SUMS.txt" --clobber
