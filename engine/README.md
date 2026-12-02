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
FFmpeg must be on the PATH: it reads the audio.

One job without the service:

```
uv run songengine import "Artist - Title.mp3" ~/Songs
uv run songengine beats ~/Songs/"Artist - Title.feedpak"
uv run songengine beats-undo ~/Songs/"Artist - Title.feedpak"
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

Jobs run one at a time, in order: the models want the whole GPU. Requests from another machine are refused.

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
- Tokens are kept as hashes in `~/.songengine/worker.json` (`SONGENGINE_HOME` moves it).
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

## Tests

```
uv run pytest
```

The tests replace FFmpeg and the models with stand-ins, so they run in about a second with nothing but the base
install.

## Licences

MIT, as quickRS. Defaults are only models whose licence allows commercial use: Demucs (MIT, with its MIT
`htdemucs` weights) and Beat This (MIT). `GET /v1/models` lists each one's licence.
