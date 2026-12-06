# Changelog

What changed in each SongFu release. SongFu is built on
[quickRS](https://github.com/arpan2711/quickRS-player); the 0.1.0 entry lists
everything SongFu adds to it.

## Unreleased

### Added

- The anonymous usage counts include how each song engine job ends: its kind
  (import, notes, chords, beats), whether it worked, a kind of error from a
  fixed list (such as out of memory or engine not answering), rounded
  seconds, and whether it ran on the worker. Never the song or the error's
  own words. The switch in Settings > About turns it off with the rest.

### Changed

- The app's log is now `songfu.log` (it was `quickrs.log`), in the same
  folder. An existing `quickrs.log` is renamed the first time SongFu starts.
- The cache folder is now `.songfu-cache` (it was `.quickrs-cache`), in the
  same data folder. SongFu renames the old one the first time it starts, so the
  library index, covers and logs are kept. An older SongFu started afterwards
  rebuilds its library index.

## 0.1.4

### Added

- A grand piano for piano parts: Settings > Sound > INSTRUMENT SOUNDS > Grand
  piano > *Get it* fetches the Salamander Grand Piano (310 MB, 1.2 GB
  unpacked; CC BY 3.0, Alexander Holm, FreePats SF2 edition). A soft key is
  quieter and rounder, a hard one louder and brighter. Piano parts with no
  picked sound use it once it is here.
- SongFu can play the keys you press on a MIDI keyboard: Settings > Sound >
  KEYS YOU PLAY has the switch and the volume, and the keyboard setup's
  "Which sound do you hear?" now does what it says. The sustain pedal works.
  The keys sound on the grand piano when it is here, else on the sound set's
  piano.
- Chords from the recording. A song you add gets a draft of its chords, drawn
  over the tab and the staff, and *Chords* at the foot of the library finds
  them for a song you already have. They are a draft to check by ear: a
  chord chart you lay on the song takes their place
  ([how](docs/GETTING-SONGS.md#chords-from-the-recording)).
- MuScriptor shows its progress: the engine card says how far it has got
  on each stem, and the notes appear in the piano roll as they are heard.
  Cancel reaches MuScriptor too, and a busy MuScriptor is asked again.
- *Test connection* beside MuScriptor's address on the Models card turns
  green once its server answers.
- The song engine's own log is kept in `songengine.log`, beside
  `quickrs.log`.
- SongFu looks for a newer version each time it starts, and again when you
  come back to Home if the last look was an hour ago or more, so a new
  release is offered on Home without a visit to Settings > About.

## 0.1.3

### Added

- A Windows build (64-bit, Windows 10 and 11): `SongFu-<version>-windows-x64.zip`
  on the release page, which the app's updater also installs. It is not
  code-signed yet, so Windows SmartScreen asks once: *More info*, then
  *Run anyway*.
- The Windows build includes the Steinberg ASIO® SDK under GPLv3, so that
  build is distributed under GPLv3 (SongFu's own code stays MIT, and the Mac
  build is unchanged). Settings > About says so, and an ASIO driver in
  Settings > Sound and the guided setup carries the ASIO Compatible logo.
  ASIO is a registered trademark of Steinberg Media Technologies GmbH.
- The song engine's log names each step of a job as it begins (reading the
  audio, separating the instruments, finding the beats) and, when the job
  ends, how long each step took.

## 0.1.2

### Fixed

- The keyboard on screen stays the same size through the piano setup
  ("Press any key" and the range step).
- The "What's new" card on the home page lists this version's changes and
  everything SongFu adds to quickRS, in a list that scrolls.
- Add to on an empty playlist takes you to All songs to pick a song, instead
  of doing nothing.
- A new playlist opens as soon as you make it.

## 0.1.1

### Added

- Chord charts: a scroll bar on the long chart list, to get through a playlist
  of hundreds quickly.
- A chord chart can be laid on any song you added from audio, also one kept as
  a single `.feedpak` file. It can be taken off again the same way.

## 0.1.0

The first SongFu release, for Mac (beta). Everything below is new since
quickRS.

### Songs from your own recordings

- **Add a song from an audio file.** Drop MP3, FLAC or WAV files on the window,
  several at once. The song engine makes stems, beats and downbeats, and reads
  the title, artist, album and cover from the file's own tags.
- **Find a song online.** Search YouTube or SoundCloud from the library and add
  the one you pick.
- **The song engine** runs on your computer as its own service. Its jobs show
  on a card, and it starts by itself when you need it.
- **Write out the notes.** Transcribe a part from its stem; the piano roll fills
  in as the notes arrive. Models: MuScriptor (by its address on the Models
  card) and YourMT3+.
- **Models card.** A choice of model for each step, with its licence.
  Non-commercial models are off unless you turn them on.
- **A worker on another computer.** Pair a machine with a strong GPU once, with
  a code, and songs are made there. Several computers can share a worker, each
  sees only its own jobs, and one can be unpaired.
- **A watch folder.** New song files in a folder you choose are copied in once
  they have finished arriving.
- **Play-along parts.** A part with nothing charted is for playing along: no
  level and no score.

### Chord charts (iReal Pro)

- Read iReal Pro chord charts from links, with every symbol and the form
  spelled out.
- Browse iReal Pro's Essential Playlists and add charts from them.
- A lead sheet view, with looped bars shaded; click a bar to jump there.
- A built-in band plays piano, bass and drums from the chords.
- Lay a chord chart on a recording, and pick the real track or the synth for
  each of piano, bass and drums.
- The chords show as a chord track over the tab and the staff.

### Notation, keys and other instruments

- A lyric line under the notes of the tab and the staff.
- A piano's two hands as one grand staff, and as one choice in the part switch.
- The Keyboard tile: the keys to play now, each hand in its colour, and your
  MIDI keys lit green when right.
- MIDI input: every connected keyboard is read, and Settings shows it working.
- MIDI shortcuts: a key, a pad or a button runs a player action.
- Instrument setups for piano, horns and guitar, with a staff play-along. Horns
  include trombone, read at concert pitch in bass clef, and a pitch tracker
  for horns.
- Built-in synth sounds, so a part can be played on a piano, a sax or a bass.
- Sound settings cover every instrument, with no guitar words for the others.

### Library and app

- FeedForge as an optional song source (experimental, off unless you turn it
  on).
- Anonymous usage counts (app opened, song opened by kind of part), with a
  switch in Settings > About to turn them off. Your songs never leave your
  computer.
- The setup's list of sound devices fits its card: a long list scrolls instead
  of running off the window.
- Text boxes show a real cursor when clicked.
- SongFu's own name and icon everywhere: the window, the setup, messages,
  recordings and the MIDI port. Updates come from songfu.app.
- The Mac build is signed with a Developer ID and notarised by Apple.
