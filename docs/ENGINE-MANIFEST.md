## The engine manifest

Every SongFu release says which song engine goes with it, in one small file:
the manifest. SongFu's own install, `install.sh`, `install.ps1` and
`songengine setup --update` all read it, and so can an installer of your own.

| | |
|---|---|
| `https://songfu.app/api/engine/latest` | the latest release's |
| `https://songfu.app/api/engine/v0.1.5` | that release's |
| either, with `.txt` added | the same as lines, for a shell script |

SongFu asks for the manifest of its own version, so the engine it installs is
the one it was released with.

### What it says

```json
{
  "manifest": 1,
  "version": "0.1.0",
  "build": "7ba2015 2026-12-05",
  "python": "3.12",
  "pack": {
    "name": "songengine-0.1.0.tar.gz",
    "url": "https://github.com/songfu-app/songfu/releases/download/v0.1.5/songengine-0.1.0.tar.gz",
    "size": 258913,
    "sha256": "5dbd16fabf9979d2647ef635f67217526a46de3b2b743a7f086983e8d113af70"
  },
  "platforms": {
    "macos-arm64": {
      "uv": {
        "version": "0.13.13",
        "url": "https://github.com/astral-sh/uv/releases/download/0.13.13/uv-aarch64-apple-darwin.tar.gz",
        "size": 14775736,
        "sha256": "9e859ab62a9ad9a37ad8f33bb6982fd1529f1d6cd166355b77eb30fec703a5e5"
      },
      "ffmpeg": {
        "version": "9.1",
        "licence": "LGPL-2.1-or-later",
        "source_url": "https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz",
        "url": "https://github.com/songfu-app/songfu/releases/download/ffmpeg-9.1-songfu.1/ffmpeg-9.1-macos-arm64.tar.gz",
        "size": 4716963,
        "sha256": "516be7c03d0082316125cbe1804a4eaf0080ee66ff2aba1d8612055c15800798"
      }
    }
  },
  "sizes": {
    "apple": {
      "download_mb": 400,
      "disk_mb": 1100
    },
    "cpu": {
      "download_mb": 400,
      "disk_mb": 1000
    },
    "cuda": {
      "download_mb": 2850,
      "disk_mb": 6400
    }
  }
}
```

`platforms` is shown with one entry. There is one each for `macos-arm64`,
`windows-x64`, `linux-x64` and `linux-arm64`. A machine with no entry has no
engine: an Intel Mac has none, because PyTorch stopped building for it.

| field | |
|---|---|
| `manifest` | the format's number, `1`. An installer that meets another number stops. |
| `version`, `build` | the engine's version, and the commit and date it was built from. An installed engine whose two differ from these can be updated. |
| `python` | the Python the engine runs on. uv installs it. |
| `pack` | the engine's own code: `songengine-<version>.tar.gz`, one top folder holding `pyproject.toml`, `uv.lock` and `src`. Under 1 MB. |
| `platforms.<key>.uv` | [uv](https://docs.astral.sh/uv/) for that machine, from uv's own release. |
| `platforms.<key>.ffmpeg` | our FFmpeg build for that machine, with its `licence` and the `source_url` of the exact source. The archive holds `ffmpeg`, `LICENSE.md`, `COPYING.LGPLv2.1` and `BUILD.txt`. |
| `sizes.<build>` | about how much an install downloads and how much disk it takes, in megabytes, for each PyTorch build: `apple` (an Apple silicon Mac), `cuda` (an NVIDIA card), `cpu` (neither). |

Every file has `url`, `size` in bytes and `sha256`. **Check the checksum
before using a file**, and stop when it differs: SongFu and both scripts do.

The big downloads are not in the manifest, because they are not ours to
host: uv fetches the Python packages from PyPI and PyTorch's index against the
hashes in the pack's `uv.lock`, and the engine fetches the model files from
their publishers.

### The line form

```
version 0.1.0
build 7ba2015
python 3.12
pack - 5dbd16fabf9979d2647ef635f67217526a46de3b2b743a7f086983e8d113af70 258913 https://github.com/songfu-app/songfu/releases/download/v0.1.5/songengine-0.1.0.tar.gz
uv macos-arm64 9e859ab62a9ad9a37ad8f33bb6982fd1529f1d6cd166355b77eb30fec703a5e5 14775736 https://github.com/astral-sh/uv/releases/download/0.13.13/uv-aarch64-apple-darwin.tar.gz
ffmpeg macos-arm64 516be7c03d0082316125cbe1804a4eaf0080ee66ff2aba1d8612055c15800798 4716963 https://github.com/songfu-app/songfu/releases/download/ffmpeg-9.1-songfu.1/ffmpeg-9.1-macos-arm64.tar.gz
```

`version`, `build` and `python` first, then one line per file: what it is
(`pack`, `uv`, `ffmpeg`), the platform (`-` for the pack, which is the same
everywhere), the checksum, the size, the address.

### Installing from it

1. Fetch `uv` and `pack` for the machine, and check both.
2. Unpack uv to `<root>/uv`, and the pack, without its top folder, to
   `<root>/engine-<version>-<the first word of build>`.
3. Run the engine's setup with a Python uv installs, keeping what uv writes
   inside the root:

   ```
   UV_CACHE_DIR=<root>/cache UV_PYTHON_INSTALL_DIR=<root>/python UV_PYTHON_PREFERENCE=only-managed \
   <root>/uv run --no-project --python 3.12 <engine>/src/songengine/setup.py --root <root> --manifest <the manifest, as a file>
   ```

   Setup fetches FFmpeg, picks the PyTorch build, installs the packages,
   fetches the model files and writes `<root>/installed.json`. With `--json`
   it prints one object per line (`step`, `fraction`, `message`), ending with
   `done` or `failed`.

`engine/README.md` describes the folder that results, and the rest of
`songengine setup`.

### How a release gets one

`tools/engine/attach-to-release.sh`, run by both release workflows, makes the
pack (`tools/engine/make-pack.sh`) and the manifest
(`tools/engine/manifest.py`) and attaches them to the release, beside
`install.sh` and `install.ps1`, with their lines in `SHA256SUMS.txt`.
songfu.app answers with the release's own files. uv's and FFmpeg's addresses and checksums are not
made per release: they are pinned in `tools/engine/pins.json`. The FFmpeg
builds come from the `ffmpeg` workflow, and `tools/engine/pin-ffmpeg.py`
writes one into the pins. A platform with no FFmpeg pinned is left out of the
manifest.
