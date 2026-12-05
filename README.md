SongFu
------

[**Website**](https://songfu.app) · [**Get the beta**](https://songfu.app/#beta) · [Get your songs in](docs/GETTING-SONGS.md) · [Report a bug](https://github.com/songfu-app/songfu/issues)

SongFu is a practice app for learning songs from your own recordings. It pulls
a song apart into stems (vocals, guitar, bass, drums and the rest), finds the
beats and a first draft of the chords, writes out your part as notation or
tab, then listens to you
play and scores every bar. Loop a passage, slow it down without changing the
pitch, mute your own instrument and play along.

It runs on your computer. Songs, stems and transcriptions stay there; nothing
is uploaded unless you pair your own second computer (a gaming PC, say) to do
the heavy lifting. SongFu is free and open source under the MIT licence.

SongFu is built on [quickRS](https://github.com/arpan2711/quickRS-player), the
practice player by arpan2711: the tab, the note highway, takes, the
pedalboard and amp room, and the audio engine are quickRS's work. See
[Built on quickRS](#built-on-quickrs).

**Status: beta, no release yet.** Sign up at [songfu.app](https://songfu.app)
to hear when the first Mac build is ready (then Windows and Linux), or
[build it from source](#building-from-source).

![The player](screenshots/player.png)


### What SongFu adds

* **Any recording becomes a lesson.** Add an MP3, FLAC or WAV, or find a song
  online, and the song engine makes stems, beats and downbeats, a draft of
  the chords to check by ear, and a first transcription of your part ([song engine](docs/GETTING-SONGS.md),
  [transcription](docs/MUSCRIPTOR.md)).
* **A worker on another computer.** Pair a machine with a strong GPU on your
  network with a one-time code, and songs are made there about 4 times faster.
* **Notation as well as tab**: a grand staff for keys, lyrics under the staff,
  a chord track.
* **iReal Pro charts** read in and played by a built-in band, paired with your
  own backing tracks.
* **Instruments beyond guitar and bass**: MIDI keyboards (and MIDI pedals and
  pads as shortcuts), a keyboard view, instrument setups and built-in synth
  sounds.
* **A watch folder**, so new audio in a folder you choose turns into songs on
  its own, and tags and cover art read from your files.
* **FeedForge** as an optional song source ([FEEDFORGE](docs/FEEDFORGE.md)).

### Takes: feedback on your playing, straight away

Loop a stretch, press `Ctrl+R`, play it once, and a second later SongFu shows
how it went: each note and chord right, wrong (and what you played instead),
missed or extra, your timing (rushing or dragging, and by how many
milliseconds), bar by bar, the problems in plain words, and your own tab drawn
over the song's. `B` plays the take back over the song.

It's signal processing checked against the chart, done on your computer: no
AI model, no upload, and the same take always gets the same answer. See
[Takes](docs/PLAYING.md#takes).

![A take's result, labelled](screenshots/take-labelled.png)

### Documentation

* [Installing](docs/INSTALL.md), including the Windows SmartScreen and macOS
  Gatekeeper warnings, and where your data is kept.
* [Getting your songs in](docs/GETTING-SONGS.md): audio files, the song
  engine and a worker, song folders, feedpaks, psarcs and the converter.
* [Audio setup](docs/AUDIO-SETUP.md): the guided setup, interfaces, MIDI
  keyboards, ASIO and WASAPI, calibrating your input, the pedalboard and the
  amp room.
* [Playing](docs/PLAYING.md): tab, notation, highway, loops, slow-down, note by
  note, ear mode, takes, recording, scoring, pitch and stems.
* [Transcription](docs/MUSCRIPTOR.md): the model that writes out your part,
  its licence and limits.
* [FeedForge in the library](docs/FEEDFORGE.md) (experimental, off unless you
  turn it on).
* [Updating](docs/UPDATING.md) and [troubleshooting](docs/TROUBLESHOOTING.md),
  including how to report a bug.

### Hidden gems

Easy to miss, and some of the best parts. `F1` in a song lists every key.

* **Ctrl+drag over the tab** (or Ctrl+click a bar) to select a passage. A
  small bar appears under it: **Play** it on the synth guitar or from the
  song itself (the shell key switches), **Loop** it, **Slow** it down, or
  **Save lick** to keep it on the Saved licks page.
* **Take review** (`Ctrl+R`): loop a few bars, play them once, and a second
  later you see what was right, wrong (and what you played instead), missed
  or rushed, bar by bar, with your own tab drawn over the song's. `B` plays
  your take back over the song. All on your computer, no AI.
* **The RS Highway** (`V`, or the green *RS Highway* key on the tab's
  toolbar): the 3D Rocksmith-style note highway with a camera that follows
  the frets. `I` turns it upside down.
* **Note by note** (`W`): the song stops at each note and waits until you
  play it.
* **Ear mode** (`H`): the notes are hidden until you've played them, for
  learning by ear.
* **Synth or real guitar** (`G`): hear exactly what the tab says, played by
  the synth in place of the recording's guitar.
* **The amp room** (`A` on Home, or the AMP ROOM meter at the foot of the
  sidebar): play through a rig with no song, save sounds, switch them with
  `1`-`4`. In a song, `Shift+T` loads those sounds on the Pedalboard tile.
* **Every song's own tone**: the Pedalboard tile builds the song's
  Rocksmith tone as amps and pedals for you to play through and tweak.
* **The lamps above the play key are buttons**: click *loop*, *ear*, *take*,
  *synth / real* or *rec* instead of remembering the keys.
* **The guitar pick at the top of the sidebar** switches the look:
  Midnight, Graphite, Daylight.
* **Drop a folder on the window** to add it to your library.
* **Sounds late?** `,` and `.` nudge the sync, `Ctrl+,` and `Ctrl+.` your
  guitar's timing.

### Features

The numbers on each picture are explained under it.

#### Tab

The whole part as pages of tab with rhythm notation, the current bar lit and
the next notes ringed. Lead, Rhythm and Bass are a key apart. For sight reading,
`S` puts standard notation over the tab, or shows it alone.

![The player, labelled](screenshots/player-labelled.png)

![Sight reading: standard notation over the tab](screenshots/sight-reading.png)

#### Loops and slowing down

`[` and `]` set a loop on the beat, `L` loops the section, and the speed goes
from 25% to 150% without changing the pitch. The *Controls* key opens all of
it.

![The practice controls, labelled](screenshots/controls-labelled.png)

![A loop, labelled](screenshots/loop-labelled.png)

#### Highway

A Rocksmith-style 3D note highway, in place of the tab (`V`), with the techniques on the notes (bends with their
amount, slides, hammer-ons and pull-offs, mutes, harmonics, accents). `F` makes it fill the window, with your score at
the top right.

![The highway, labelled](screenshots/highway-labelled.png)

![The highway full screen, with the score](screenshots/highway-full.png)

#### Review and continuous mode

After a run, *Review* (`E`) lists the parts to practise, worst first. Click
one to loop it, and `O` plays the loop over and over, scoring every pass. See
[Reviewing a run](docs/PLAYING.md#reviewing-a-run).

![Continuous mode on a review part](screenshots/continuous.png)

#### Note by note

The song waits at each note until you play it.

![Note by note, labelled](screenshots/note-by-note-labelled.png)

#### Takes and recording

`Ctrl+R` records the loop and checks it against the chart, bar by bar (the
picture at the top). `R` records what you hear, song and guitar, to a WAV
file named after the song; it appears in your recordings folder when you
stop.

#### Pitch and stems

The song up or down in semitones, and, for a feedpak split into stems, each
stem's level. This picture is from a small example pack with guitar, drums,
vocals and click stems.

<img src="screenshots/stems-labelled.png" width="430" alt="The PITCH & STEMS group, labelled">

#### Pedalboard

Pedals, amp, cab and effects for a dry guitar input, each drawn after the
kind of unit it models.

![The pedalboard, labelled](screenshots/pedalboard-labelled.png)

#### Amp room

Your rig on a stage, with no song: scenes, saved sounds, and every song's own
tone to try.

#### Library

![The library, labelled](screenshots/library-labelled.png)

#### Setting up

A first-time setup on the first start (the look, your guitar, low latency,
the note widget, keys and folders), and the song folders and keys in
Settings > Library.

![The first-time setup](screenshots/setup.png)

![Settings > Library, labelled](screenshots/settings-library-labelled.png)

#### Tuner

A tile on the song's own tuning (a bass part gets a bass tuner), in five faces: rack lamps, a needle meter, a
strobe, a pedal, or digital. Click a string to tune just that one; the sliders key sets any string to any note.

![The tuner's five faces and its string editor](screenshots/tuner-faces.png)

#### Also

Scoring with your best three runs per part, a tuner on the song's tuning (five
faces, any string set by hand),
lyrics, a difficulty slider with level-up after a clean loop, three themes
(Midnight, Graphite, Daylight), guitar tones (As is, Clean, Crunch, Lead,
Bass, Acoustic, Pedalboard, and your own), and a converter from psarc to
feedpak.


### Quick start

1. Download and unzip SongFu. ([INSTALL](docs/INSTALL.md))
2. Plug in your guitar. A Real Tone Cable is picked by itself.
   ([AUDIO-SETUP](docs/AUDIO-SETUP.md))
3. Start `songfu.exe`. It finds Rocksmith's `dlc` folder in your Steam
   libraries, and the first-time setup opens: pick a look, set up your guitar
   (a couple of minutes), and add keys and folders. Every page can be
   skipped. ([INSTALL](docs/INSTALL.md#the-first-start))
4. If songs say *needs keys*, paste Rocksmith's two keys into the setup's
   *Keys and folders* page, or Settings (`F2`) > *Library*, and press
   *Save keys*. Feedpaks need no keys.
   ([GETTING-SONGS](docs/GETTING-SONGS.md))
5. Pick a song, press `Space`, and play. ([PLAYING](docs/PLAYING.md))


### Keyboard shortcuts

Every button shows its key on it, and `F1` (or `?`) in the player shows them
all on one sheet. On a Mac, Ctrl in these keys is Cmd. The full list:

In the player:

| Key | What it does |
| --- | --- |
| `Space` | Play / pause |
| `=` / `Ctrl+=` | Faster / slower (25% to 150%, pitch kept) |
| `Shift+↑` / `Shift+↓` | Pitch up / down a semitone (-12 to +12; also *TRANSPOSE* in the header) |
| `←` `→` | Seek: 1 s, growing to 20 s while held (`Shift`: always 1 s) |
| `-` | Back 5 s |
| `Home` | Back to the start |
| `PgUp` / `PgDn` | Previous / next section |
| `[` `]` | Loop start / end (snaps to the beat) |
| `L` | Loop the current section |
| `\` or `Ctrl+[` | Clear the loop |
| `↑` `↓` | Zoom the tab |
| `Alt+←` `Alt+→` | Bars narrower / wider |
| `Alt+↑` `Alt+↓` | Strings further apart / closer (`Alt+0` resets both) |
| `C` | Compact rows |
| `F` | Full-screen tab (`F` or `Esc` leaves) |
| `V` | RS Highway / tab |
| `I` | On the highway: invert the strings |
| `A` / `Shift+A` | Next / previous part |
| `1`-`6` | Part 1 to 6 |
| `Ctrl+↑` / `Ctrl+↓` | Harder / easier |
| `Y` | Lyrics tile on / off |
| `N` | Rhythm notation on / off |
| `S` | Tab, notation and tab, notation only |
| `H` | Ear mode |
| `W` | Note by note |
| `Enter` | Note by note, while it waits: skip the note |
| `Ctrl+R` | Record a take of the loop and check it (`Ctrl+R` again stops) |
| `B` | Listen back to the last take |
| `R` | Record what you hear; again: pause / resume |
| `Shift+R` | Stop the recording and save it |
| `G` | Synth / real guitar |
| `E` | Review the run: the parts to practise |
| `O` | Continuous loop: every pass scored |
| `9` `0` / `7` `8` | Song volume / guitar volume |
| `,` `.` | Audio / notes sync, 10 ms steps |
| `Ctrl+,` `Ctrl+.` | Guitar timing |
| `M` | Hear your guitar on / off |
| `T` | Next guitar tone |
| `Shift+T` | Your saved sounds, on the Pedalboard tile |
| `Ctrl+drag`, `Ctrl+click` | Select bars; then `P` play, `S` slower, `Esc` clear |
| `Ctrl+S` | Save the selection or loop as a lick |
| `F1` or `?` | Every key on one sheet |
| `Esc` / `Backspace` | Back to the library (`Esc` first closes the end-of-song card) |

The stem mixer has no keys; it is in *Controls* > *PITCH & STEMS*.

In the amp room:

| Key | What it does |
| --- | --- |
| `1`-`4` | Scenes |
| `←` `→` | Previous / next saved sound |
| `G` / `L` | The Rig / Sounds tab |
| `Ctrl+F` | Search the sounds |
| `` ` `` | A/B against the saved sound |
| `Tab`, `Space`, `E` | Next block, switch it on / off, open its editor |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save as |
| `R` / `Shift+R` | Record what you hear (again: pause / resume) / stop and save |
| `Esc` | Back |

In the library:

| Key | What it does |
| --- | --- |
| typing | Search |
| `Enter` / `Shift+Enter` | Play / pick the part |
| `Ctrl+D` | Favourite |
| `Ctrl+P` | Add to a playlist |
| `Del` | Remove from this playlist |
| `Tab` | Sort |
| `F5` | Read the song folders again |

Anywhere: `F2` settings, `F11` full screen. On Home, `A` opens the amp room.

You can also drop a `.psarc` or `.feedpak` file, or a folder, on the window.


### Building from source

On macOS you need Rust (rustup) and Xcode or its Command Line Tools.
`bash tools/mac/bundle.sh` builds the universal `SongFu.app` and its zip and
`.dmg` into `dist/mac/`; step by step in [docs/BUILDING-macOS.md](docs/BUILDING-macOS.md).

On Windows you need Rust (stable, MSVC toolchain) with the Visual Studio Build
Tools ("Desktop development with C++"), and LLVM for ASIO support and the
time-stretcher: set `LIBCLANG_PATH` to LLVM's `bin` folder. The build
downloads the ASIO SDK. `powershell -File tools\windows\package.ps1` builds
the release zip into `dist\windows\`; how releases are made is in
[docs/RELEASING.md](docs/RELEASING.md). On Linux, `bash tools/linux/bundle.sh` builds an
AppImage.

```
cargo build --release -p qrs-app -p qrs-cli -p qrs-convert
cargo test --workspace
```

The programs are in `target/release`: `songfu` (the player), `quickrs-cli`
(song info, tabs, conversion, devices, take checks) and `quickrs-convert` (the
converter window). The song engine is a Python project in `engine/`:

```
cd engine && uv run pytest
```

Every push runs both test suites on Linux, macOS and Windows
([CI](.github/workflows/ci.yml)).


### Working on the docs

The guides in `docs/` are also built into a website, with
[MkDocs](https://www.mkdocs.org), from the same files. To see your
changes as you write (it opens at `http://127.0.0.1:8000`):

```
uv run --with-requirements tools/docs/requirements.txt mkdocs serve
```

And to check them the way CI does, where a dead link, a dead `#section` or a
missing picture fails the build:

```
uv run --with-requirements tools/docs/requirements.txt mkdocs build --strict
```

Write the guides for GitHub, as they are now: link to another guide as
`[text](PLAYING.md#loops)` and show a picture as
`![text](../screenshots/name.png)`. The build takes care of the rest
(`tools/docs/hooks.py`). A new guide also needs a line under `nav:` in
`mkdocs.yml`.


### Built on quickRS

SongFu began as a fork of [quickRS](https://github.com/arpan2711/quickRS-player)
by arpan2711 (MIT licence), and most of what makes it a good practice player
is his: the tab and the 3D highway, takes and scoring, the pedalboard and amp
room, the audio engine and the Rocksmith and feedpak readers. Features that fit
quickRS go back to it as pull requests. quickRS's own releases and notes are on
[its releases page](https://github.com/arpan2711/quickRS-player/releases). If
quickRS helps your practice, you can support its author at
[ko-fi.com/arpanmitra](https://ko-fi.com/arpanmitra).


### Legal

SongFu is not made by or affiliated with Ubisoft. Rocksmith is a trademark of
Ubisoft Entertainment. SongFu includes no songs and no decryption keys. It
plays songs you own and custom songs (CDLC); please don't share what you
extract. SongFu is MIT licensed (see [LICENSE](LICENSE), which keeps quickRS's
copyright notice); the Manrope font is SIL OFL and ww2ogg's codebooks are BSD.
SongFu is made by Jazkarta, Inc.
Some screenshots use "Funkorama" by Kevin MacLeod (incompetech.com), licensed
under Creative Commons: By Attribution 4.0.


### Reporting a bug

In SongFu: Settings (`F2`) > *Updates* > *Report a bug* opens an email to
hello@songfu.app with your SongFu version and system filled in. Or open an
issue on [GitHub Issues](https://github.com/songfu-app/songfu/issues). See
[TROUBLESHOOTING](docs/TROUBLESHOOTING.md#reporting-a-bug).
