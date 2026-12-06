# songengine

The engine beside quickRS. It turns an audio file into a feedpak song with stems, a beat grid and a preview
clip, and finds the beats of a song that has none. Every task is a job with a state, a named step and a
fraction done, so the app can show progress and cancel.

Everything stays on the machine it runs on. Nothing is sent anywhere.

## Run it

```
uv sync --extra models        # the service and the models (Demucs, Beat This, PyTorch)
uv run songengine serve       # http://127.0.0.1:47616, this machine only
```

On arm64 Linux (an NVIDIA GB10 machine) PyTorch comes from PyTorch's own CUDA 13 index, as `pyproject.toml` sets:
PyPI's build for that platform has no CUDA in it. Every other machine takes PyPI's build. To see whether the
graphics card is used:

```
uv run --extra models python -c "import torch; print(torch.__version__, torch.cuda.is_available())"
```

On a GB10 that printed `2.14.1+cu130 True`.

Measured on one 3 minute 21 second MP3, whole import with six stems and beats: 46 seconds on an Apple M5,
15 seconds on a GB10.

Without `--extra models` the service starts and answers, and a job that needs a model says how to install it.
Run from the source tree like this, the engine uses the FFmpeg on the PATH: it reads the audio. An installed
engine has its own (below).

One job without the service:

```
uv run songengine import "Artist - Title.mp3" ~/Songs
uv run songengine beats ~/Songs/"Artist - Title.feedpak"
uv run songengine beats-undo ~/Songs/"Artist - Title.feedpak"
uv run songengine transcribe ~/Songs/"Artist - Title.feedpak"                 # Basic Pitch
uv run songengine transcribe ~/Songs/"Artist - Title.feedpak" --model yourmt3
uv run songengine transcribe ~/Songs/"Artist - Title.feedpak" --model muscriptor --agree \
    --muscriptor-url http://127.0.0.1:8222
```

## The interface

| Request | What it does |
|---|---|
| `GET /v1/health` | Version, which models are installed, whether a job is running |
| `GET /v1/models` | What does each step, with its licence and whether it allows commercial use |
| `POST /v1/jobs` | Start a job (below). Answers 202 with the job |
| `GET /v1/jobs` and `GET /v1/jobs/{id}` | State, step, progress from 0 to 1, message, result |
| `POST /v1/jobs/{id}/cancel` | Stop it. What it had made is deleted |
| `DELETE /v1/jobs/{id}` | Forget a finished job |

Jobs:

- `{"kind": "import", "source": "/full/path/song.mp3", "out_dir": "/full/path/songs", "options": {"stems": true, "beats": true}}`.
  A song of that name already there is never overwritten: the job fails saying so, or with
  `"if_exists": "copy"` in the options makes "Title (2)" beside it.
- `{"kind": "beats", "pack": "/full/path/Song.feedpak"}` for a folder pack or a zipped one. A timeline the
  pack came with is kept inside it.
- `{"kind": "beats_undo", "pack": "..."}` puts the pack's own beats back.
- `{"kind": "tags", "pack": "...", "source": "/full/path/song.mp3"}` reads an audio file's tags and cover into a
  song that exists (below).
- `{"kind": "transcribe", "pack": "...", "options": {"notes_model": "yourmt3"}}` writes the notes of a song with
  stems and beats as parts; each window's notes are on the job as they come (`notes`, `notes_done`).

Jobs run one at a time, in order: the models want the whole GPU. Requests from another machine are refused.

## Finding a song online

```
uv sync --extra models --extra online     # adds yt-dlp
```

- `POST /v1/search` with `{"query": "words", "site": "youtube" or "soundcloud", "limit": 10}` answers at once
  with each result's title, channel, length and address. It fetches no audio, and it does not wait behind a job.
- `{"kind": "download", "url": a result's address, "out_dir": "/full/path"}` fetches that result's audio as the
  site serves it. Its result says where the file is, what the page calls it, and `names`: the title and artist to
  give the importer as `"lookup"` (ranked under the file's own tags, over its name).
- An import with `"source_url"` in its options records it in the song as `downloaded_from`.

Only https addresses on youtube.com, youtu.be and soundcloud.com are fetched: this is not a general downloader.
A download is refused over 600 MB or an hour, and a live stream is refused. A failed or cancelled download
leaves nothing behind. Searches and downloads are for the machine the engine runs on, not for a paired one.

Sites change, and yt-dlp then fails until it is updated (`uv lock --upgrade-package yt-dlp`). The failure is
reported as the site's, with yt-dlp's reason. Whoever downloads is responsible for having the right to use what
they download, and for the site's terms; the app says so before the first download.

## Which model does a step

`GET /v1/models` lists every model with its step, licence, whether that licence allows commercial use, and
whether it is installed. A job names a model in its options (`stem_model`, `beat_model`, `notes_model`); with none named, the
step's default is used, and a default always allows commercial use.

A model whose licence forbids commercial use runs only in a job that also lists its id in `noncommercial_ok`,
which the app sends once the person has read what the licence means and agreed. A job that names a model the
engine doesn't have, or one not agreed to, fails before any work with the reason. The song records what made it:

```yaml
stem_separation:
  engine: demucs
  model: htdemucs_6s
  version: 4.0.1
  licence: MIT
  commercial_use: true
```

The models for stems and beats are MIT.

Chords (a step of `import`, and a `chords` job on a song that exists): lv-chordia 1.1.0 (MIT) on the whole mix,
written as the song's `harmony.json` with `"source": "audio"` and noted in the manifest as `harmony_detection`.
Install it with `uv sync --extra chords` (the app's own start command includes it). Without it a song is still
made, and the job's result says in `chords_left_out` why it has no chords; `"chords": true` in a job's options makes
that a failure instead. `songengine chords SONG.feedpak` finds them for a song that exists. It never replaces a
track written from a chord chart (`"source": "chord_chart"`) or one a song came with. Measured on an Apple M5: 41
seconds for a song of 4 minutes 26 seconds.

Writing the notes (a `transcribe` job, on a song with stems and beats):

| Model | Licence | Install |
|---|---|---|
| Basic Pitch, the default | Apache-2.0 | `uv sync --extra notes` |
| YourMT3+ | Apache-2.0 | `uv sync --extra yourmt3`; its code and checkpoint are fetched from its Hugging Face Space (`mimbres/YourMT3`, a pinned revision) into `~/.songengine/models` the first time, about 560 MB |
| MuScriptor | non-commercial | a MuScriptor server, named by `muscriptor_url` in the job's options |

Measured on the Spark (NVIDIA GB10) on 2026-12-03, one bass stem of 4 minutes 30 seconds, through
`songengine transcribe`: Basic Pitch 858 notes in 7 seconds, YourMT3+ 338 notes in 21 seconds (31 the first time,
with its download), MuScriptor 679 notes in 110 seconds.

The rule is in `src/songengine/models.py`, with the list.

## What a song is called

An import reads the audio file's own tags and uses the file's name only for what the tags leave out. No model
and no network.

| Manifest key | From | Rule |
|---|---|---|
| `title`, `artist`, `album` | the tag | one line, control characters out, at most 300 characters |
| `album_artist` | the tag | only when it differs from the artist |
| `year` | the tag's year or date | the first four digits that make a year from 1000 to 2999 |
| `track`, `disc` | the tag ("3", "3/12") | a number, 1 or more |
| `genres` | every genre value | split on ";" and "/", no repeats, at most 20 of 100 characters each |
| `isrc` | the tag | 12 characters, hyphens removed, only when it has an ISRC's shape |
| `cover` | the front cover, else any picture | its middle square at 600 by 600, written as `cover.jpg` |

From the file's name: underscores become spaces; a video site's id in square brackets at the end is dropped; so
are the words such sites add ("Official Video", "(Remastered 2011)", "[HD]"); a leading "03 - " or "03. " is the
track number; with " - " in what is left, the part before the first one is the artist.

The manifest records where each value came from, in a key other readers ignore:

```yaml
metadata_sources:
  title: tag
  artist: filename
```

A new value replaces a stored one only when its source ranks at least as high: `user` (the person typed it),
then `tag`, `lookup`, `filename`. A value with no recorded source is kept as it is. So the `tags` job, or
`songengine tags PACK FILE`, can be run on any song without undoing an edit or changing a pack someone else made.

Reading never fails a job. A file tinytag cannot read, a damaged tag, a picture over 20 MB or one FFmpeg cannot
decode gives fewer values, with one line in the log. `artist` is empty when nobody knows it. The folder is still
named "Unknown Artist - Title", as quickRS names its own, and tag text reaches a path only through that name's
sanitiser.

A worker reads the tags from the audio it is sent, so a song comes out the same wherever it is made.

## Installed: one folder, nothing else

Nobody who only uses SongFu runs the commands above. SongFu's Settings (Library > Song engine > Install the song
engine) and the install scripts (`tools/engine/install.sh`, `tools/engine/install.ps1`, served from songfu.app) put
the engine in one folder, the root: SongFu's data folder's `engine` on the computer SongFu runs on, `~/songfu-engine`
on a worker.

```
<root>/uv                     the uv the release pins (never one of your own)
<root>/python/  cache/        the Python uv installs, and uv's cache
<root>/bin/ffmpeg             FFmpeg, with LICENSE.md, COPYING.LGPLv2.1 and BUILD.txt beside it
<root>/engine-<version>-<commit>/    this code, with its .venv
<root>/models/                model files (TORCH_HOME, HF_HOME, XDG_CACHE_HOME and TRITON_CACHE_DIR point here)
<root>/state/                 a worker's pairing and log, and YourMT3+'s files (SONGENGINE_HOME)
<root>/songengine             the launcher: starts the installed version (songengine.cmd on Windows)
<root>/installed.json         version, build, parts, which PyTorch and what it runs on, which FFmpeg, when
```

Nothing outside the root is written, and removing the engine is deleting the root. The scripts fetch uv and this
code (the release's `songengine-<version>.tar.gz`), check both against the release's manifest
(`docs/ENGINE-MANIFEST.md`), and run `src/songengine/setup.py` with a Python uv installs. Setup does the rest and
uses only the standard library, because it runs before any package is there:

```
~/songfu-engine/songengine setup                   # check and repair: fetches only what is missing
~/songfu-engine/songengine setup --add online      # a part: online (yt-dlp, its challenge scripts, Deno), yourmt3
~/songfu-engine/songengine setup --remove online
~/songfu-engine/songengine setup --update-online   # a newer yt-dlp than the release came with
~/songfu-engine/songengine setup --update          # the engine of the latest release (--release v0.1.5: of that one)
~/songfu-engine/songengine setup --cpu             # PyTorch for the processor alone (--cuda: for an NVIDIA card)
```

- **Parts.** `models`, `chords` and `notes` are installed by default, with their model files, so the first song
  waits on no download and the engine works offline afterwards. `online` and `yourmt3` are asked for.
- **PyTorch.** Setup picks the build: an Apple silicon Mac's own, CUDA 13 when `nvidia-smi` answers (and always on
  arm64 Linux), else the processor-only build, which is much smaller. `--cpu` and `--cuda` say otherwise where there are two builds
  (Windows and x64 Linux; a Mac and arm64 Linux have one, and ignore them), and the choice is kept by later runs. These are the `cpu` and `cuda` extras in `pyproject.toml`, which conflict so that
  the lock file holds both. An Intel Mac has no build: PyTorch stopped making one at 2.2.
- **FFmpeg** is our own build, LGPL and decoding only (`tools/ffmpeg/build.sh` has the configure line). The engine
  uses, in this order, the one `SONGENGINE_FFMPEG` names, the one in the root's `bin`, the one on the PATH.
- **An update** unpacks the new code beside the old, installs it, switches `installed.json` and only then deletes
  the old folder: one that fails leaves the old engine working. Model files, pairing and the service are kept.
- `--json` prints one object per line (`{"step", "fraction", "message"}`, then `done` with `result`, or `failed`
  with `error`): SongFu follows an install with it.
- `GET /v1/health` says what is installed (`installed`: the root, the parts, the PyTorch build and whether a
  graphics card is used, whether there is an FFmpeg).

To try an install from a source tree, with no release: `tools/engine/make-pack.sh OUT` makes the pack,
`tools/engine/manifest.py PACK file://OUT` its manifest, and `tools/engine/install.sh --dir DIR --manifest
OUT/engine-manifest.json` installs from them (the manifest's `.txt` form must be beside it).

### As a service

```
~/songfu-engine/songengine service install     # start the worker whenever this machine starts (--port N)
~/songfu-engine/songengine service log         # what it last said: the pairing code is there
~/songfu-engine/songengine service remove
```

A launch agent on macOS (`~/Library/LaunchAgents/app.songfu.engine.plist`), a systemd user unit on Linux
(`~/.config/systemd/user/songfu-engine.service`), a Scheduled Task named "SongFu engine" on Windows. Each runs the
launcher with `serve --lan` and writes to `<root>/state/worker.log`. None needs an administrator; on Linux the
service starts with the machine only once lingering is on, and the command says how when it couldn't turn it on.

## A worker for another machine

```
uv run --extra models songengine serve --lan     # answers other machines, after pairing
```

It prints which code it runs ("songengine 0.1.0 (6f944d2 2026-12-01)": the commit and its date, with "with
changes" when files differ from it), this machine's address on your network and a six-digit pairing code, the two
things to type in quickRS. `songengine --version` and `GET /v1/health` (`build`) say the same.

To put the engine on the worker, or bring it up to date, copy it from a clone with `engine/copy-to.sh
you@host:songengine/`. It writes the commit into the copy (a `BUILD` file) and leaves the worker's `.venv` alone;
start the worker again afterwards. A copy made another way says "build unknown". The app sends the code once and gets a token; every later request carries the
token. A paired machine uploads a song's audio (`POST /v1/uploads`), starts an import on it
(`{"kind": "import", "upload": id}`), follows the job, and collects the finished song as one zipped feedpak
(`GET /v1/jobs/{id}/result`). When the song is collected, or the job is cancelled or fails, the worker deletes the
audio and the song. Its work folder is also emptied every time it starts.

- A job from another machine cannot name files on the worker: it sends its audio.
- Tokens are kept as hashes in `~/.songengine/worker.json` (`SONGENGINE_HOME` moves it; an installed engine keeps
  them in its root's `state`).
- Several machines can pair, one code each: when a code is used the worker shows the next. A paired machine
  sees, cancels and collects only its own jobs; another machine's job is, to it, no job at all. Jobs from all of
  them run one at a time, in the order they came.
- `songengine serve --paired` lists the paired machines. `songengine serve --unpair NAME` forgets one, and
  `--unpair` with no name forgets them all. Both can be run beside a worker that is up: it takes the change up
  without a restart, and its work is not touched.
- The link is plain http: use it on your own network. Across networks, reach it through an SSH tunnel or a
  private network such as Tailscale.

Measured: the same 3 minute 21 second MP3 sent from a Mac to a GB10 on the same network came back as a finished
song in 10.8 seconds (0.5 to upload, 9 to make, the rest to download 22.5 MB).

Setting one up step by step, and pairing quickRS with it: `docs/GETTING-SONGS.md`, "A worker: the song engine on
another computer".

## Tests

```
uv run pytest
```

The tests replace FFmpeg and the models with stand-ins, so they run in about a second with nothing but the base
install.

## Licences

MIT, as quickRS. Defaults are only models whose licence allows commercial use: Demucs (MIT, with its MIT
`htdemucs` weights) and Beat This (MIT). `GET /v1/models` lists each one's licence.

Online search uses [yt-dlp](https://github.com/yt-dlp/yt-dlp) (The Unlicense), an optional extra, pinned in
`uv.lock`.

An installed engine comes with [FFmpeg](https://ffmpeg.org) as a separate program, under the LGPL, version 2.1 or
later: our own build with no GPL and no non-free parts (`tools/ffmpeg/build.sh` refuses to make one). Its licence
texts and `BUILD.txt`, which gives the configure line and the address of the exact source, are beside it in the
root's `bin` and on the release it is fetched from. The engine only runs it as a program; none of its code is
linked into SongFu or the engine. The installer's uv is Astral's own release (MIT or Apache-2.0).

Tags are read with [tinytag](https://github.com/tinytag/tinytag) (MIT, pure Python, no dependencies of its
own), pinned in `uv.lock`.
