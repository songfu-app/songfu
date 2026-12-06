Installing SongFu
------------------
SongFu has no installer on Windows. On macOS it is an app you drag to
Applications. The Mac app is signed and notarised by Apple. The Windows build
isn't code-signed yet, so Windows warns you the first time. This page says
what to click.

* [Windows](#windows)
* [macOS](#macos)
* [The first start](#the-first-start)
* [Where your data lives](#where-your-data-lives)
* [Uninstalling](#uninstalling)


### Windows

You need Windows 10 or 11, 64-bit.

1. Open the [latest release](https://songfu.app/download).
2. Under *Assets*, click `SongFu-<version>-windows-x64.zip`. Not *Source code*.
3. In your Downloads folder, right-click the zip, choose *Extract All...*, then
   *Extract*.
4. Open the `SongFu-<version>` folder that appears. This is the SongFu folder.
   You can move it anywhere you can write to, such as your Documents folder.
   Avoid `C:\Program Files`: SongFu can't update itself there.
5. Double-click `songfu.exe`.

The first time, Windows SmartScreen may say "Windows protected your PC". This
is because the program isn't signed (signing costs money every year). Click
*More info*, then *Run anyway*. Windows remembers the choice for that file.

For a Desktop shortcut, right-click `songfu.exe` and choose *Send to* >
*Desktop (create shortcut)*.

What's in the folder:

| File | What it is |
| --- | --- |
| `songfu.exe` | the player |
| `quickrs-convert.exe` | converts .psarc songs to feedpaks (optional) |
| `quickrs-cli.exe` | command-line tools: song info, tabs, conversion, devices, take checks |
| `README.txt` | short instructions, offline |
| `LICENSE.txt` | the licence of SongFu's own code (MIT) |
| `licences\GPL-3.0.txt` | the licence the Windows build is distributed under |

#### The Windows build's licence

SongFu's own code is MIT. The Windows build includes the Steinberg ASIO® SDK
(for ASIO drivers, see [AUDIO-SETUP](AUDIO-SETUP.md#asio-and-wasapi)) under
GPLv3, so the Windows build as a whole is distributed under GPLv3. Its source
is this repository at the release's tag; `README.txt` in the zip has the
link. The Mac and Linux builds have no ASIO code and stay MIT.

ASIO is a registered trademark of Steinberg Media Technologies GmbH.
Settings > *About* says so in the Windows build:

![Settings > About in the Windows build](../screenshots/settings-about-windows.png)

Next: [the first start](#the-first-start).


### macOS

The Mac version is a beta. It runs on macOS 11 (Big Sur) or later, on Apple
silicon and Intel Macs (one universal app), built from the same source as the
Windows version. So far it's been tested on one Mac (a MacBook Air with Apple
silicon, macOS 15, a Focusrite Scarlett Solo), so please report what goes wrong.
On a Mac, the app's key hints show ⌘, and the keys written Ctrl in these docs are Cmd (a take is
`Cmd+R`).

1. Open the [latest release](https://songfu.app/download)
   and download `SongFu-<version>-macos-universal.dmg`. (The
   `SongFu-<version>-macos-universal.zip` holds the same app.)
2. Open the .dmg and drag SongFu to Applications.
3. Open SongFu from Applications.

The app is signed with SongFu's Developer ID and notarised by Apple, so it
opens like any other app you download. macOS asks once whether you want to
open an app from the internet: click *Open*.

The first time SongFu opens your guitar input, macOS asks whether SongFu may
use the microphone. Say yes. Every audio input counts as a microphone to macOS,
including a Real Tone Cable or an interface. If you said no, turn it on in
*System Settings* > *Privacy & Security* > *Microphone*.

On a Mac there is no ASIO; SongFu uses Core Audio, which has low latency on
its own.

The command-line tools are inside the app:
`/Applications/SongFu.app/Contents/MacOS/quickrs-cli`, and the converter
window is `quickrs-convert` in the same folder.


### The first start

The first time you start SongFu, the first-time setup opens over the app.
It's a few short pages; *Next* goes on, *Back* goes back, *Skip* leaves a page
as it is, and you can close it any time. Each page says where in Settings to
change it later.

1. **Look.** Pick a theme: Midnight (dark blue, the default), Graphite (dark
   grey) or Daylight (light). The pick at the top left, beside "SongFu" in
   the sidebar, switches themes later.
2. **Your instrument.** Pick what you play: guitar, bass, a piano or
   keyboard, or a horn. Then the guided setup for it. A guitar's: the input
   and its channel, where you hear it, a level check, what's plugged in,
   calibration and the open strings; have it plugged in and tuned. A
   keyboard's: the keyboard, its range, the sound you hear, the output and a
   few spare keys as shortcuts. About two minutes. See
   [AUDIO-SETUP](AUDIO-SETUP.md#the-guided-setup).
3. **Low latency** (Windows only). Turns on *Low-latency output*, so what you
   play comes back sooner. While it's on and SongFu is playing, other
   programs can't use that sound device. See
   [AUDIO-SETUP](AUDIO-SETUP.md#asio-and-wasapi).
4. **Note widget.** A small window that stays on top of everything: the note
   you're playing, the key you seem to be in, and its scale on the whole neck.
5. **Keys and folders.** Your song folders (SongFu has already looked for
   Rocksmith's `dlc` folder in your Steam libraries, so with Steam this is
   often done), Rocksmith's keys (only for `.psarc` files), and where
   recordings go. See [GETTING-SONGS](GETTING-SONGS.md).
6. **Done.** A summary of what's set.

![The first-time setup](../screenshots/setup.png)

To go through it again: *Run the first-time setup again* at the top of
Settings (`F2`), or *Set up SongFu* on Home. It opens with what you already
set.

Coming from 0.1.0, it may not open by itself: SongFu sees your song folders
or keys and leaves you be. Open it from Settings as above if you'd like the
guitar setup and calibration (worth it: scoring changed a lot since 0.1.0).

Next: [get your songs in](GETTING-SONGS.md).


### The song engine

SongFu plays every song without it. To have *Add a song* separate the
instruments and find the beats, chords and notes of a recording, install the
song engine: Settings (`F2`) > *Library* > *SONG ENGINE* > *Install the song
engine*. It downloads about 400 MB on a Mac, needs nothing installed first,
and goes in one folder that *Remove the song engine* deletes again.
[Getting songs](GETTING-SONGS.md#the-song-engine-stems-beats-and-chords) has
the rest.

![Settings > Library > Song engine, before installing](../screenshots/engine-install.png)

The engine comes with [FFmpeg](https://ffmpeg.org), a separate program under
the LGPL (version 2.1 or later) that we build to read audio only. Its licence
and the address of its exact source are in the engine's folder, in `bin`, and
on the release it is downloaded from.

### Where your data lives

Settings, scores, favourites, playlists, saved licks and saved sounds are
kept apart from the program, so replacing the program (by hand or with the
updater) keeps them.

| | Folder |
| --- | --- |
| Windows | `%APPDATA%\quickRS\data` (paste it into File Explorer's address bar) |
| macOS | `~/Library/Application Support/quickRS` (quickRS's name, so settings carry over from it) |
| Portable | the program's own folder, or a `quickRS Data` folder next to it (on a Mac, next to SongFu.app), if it has a `config.json` or `userdata.json` |

In it: `config.json` (settings and song folders), `userdata.json` (scores,
favourites, playlists, saved licks, the amp room's saved sounds, each song's
pitch and stem mix), `keys.json` if you saved keys in Settings, `takes` (your
recorded takes) and `.quickrs-cache` (the library index, covers and
`quickrs.log`; safe to delete).

Recordings (`R`) go elsewhere: a `quickRS Recordings` folder in your Music
folder, named after the song. Settings > *Library* > *RECORDINGS*
changes where recordings and takes go. See
[PLAYING](PLAYING.md#recording).


### Uninstalling

Delete the SongFu folder (Windows) or drag SongFu from Applications to the
Bin (macOS). To remove your settings and scores too, delete the data folder
above. SongFu never changes Rocksmith or your song files.

The song engine, if you installed it, is the `engine` folder inside the data
folder. *Remove the song engine* in Settings deletes it, and so does deleting
the folder: nothing of it is anywhere else.
