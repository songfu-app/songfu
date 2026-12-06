Getting your songs in
---------------------
SongFu plays two kinds of song file:

* **feedpak** (`.feedpak`): an open format, one plain file per song with its
  parts, audio, stems and lyrics. Not encrypted, so it needs no keys.
* **psarc** (`.psarc`): Rocksmith 2014's own format. Encrypted, so SongFu
  needs Rocksmith's two keys to read it. One psarc can hold one song or many
  (the game's `songs.psarc` holds its base songs).

No songs come with SongFu. It plays the ones you own and custom songs (CDLC).

The [first-time setup](INSTALL.md#the-first-start)'s *Keys and folders* page
does the first part of this page (song folders, keys, the recordings folder);
everything here is also in Settings (`F2`) > *Library*.

* [Song folders](#song-folders)
* [Feedpaks](#feedpaks)
* [Psarcs and the keys](#psarcs-and-the-keys)
* [The converter](#the-converter)
* [A song from an audio file](#a-song-from-an-audio-file)
* [The song engine: stems, beats and chords](#the-song-engine-stems-beats-and-chords)
* [Chords from the recording](#chords-from-the-recording)
* [Finding a song online](#finding-a-song-online)
* [iReal Pro chord charts](#ireal-pro-chord-charts)
* [Writing the notes](#writing-the-notes)
* [Models: which one does each step](#models-which-one-does-each-step)
* [A worker: the song engine on another computer](#a-worker-the-song-engine-on-another-computer)


### Song folders

Settings (`F2`) > *Library* > *SONG FOLDERS* lists every folder SongFu reads
songs from, and where each came from: *added by you*, or Rocksmith's `dlc`
folder (and a `feedpak` folder next to it) found by itself.

![Settings > Library, labelled](../screenshots/settings-library-labelled.png)

* *Add folder...* picks another folder. Dragging a folder onto the SongFu
  window does the same. Subfolders are read too.
* *Remove* stops reading a folder. A folder SongFu found by itself stays
  removed until you add it again.
* *Rescan folders* (or `F5` anywhere in the library) reads the folders again
  and picks up new files.
* *Search Rocksmith's dlc folder* (on by default): SongFu looks for
  Rocksmith's `dlc` folder in every Steam library on the computer. With Steam
  on Windows it is usually:

  ```
  C:\Program Files (x86)\Steam\steamapps\common\Rocksmith2014\dlc
  ```

  and on a Mac:

  ```
  ~/Library/Application Support/Steam/steamapps/common/Rocksmith2014/dlc
  ```

  [RS Re-ARMed](https://github.com/bbelgg/rs-rearmed) (Rocksmith 2014 on
  Apple silicon Macs) has its own `dlc` folder outside Steam, which SongFu
  does not find by itself. Add it with *Add folder...*:

  ```
  ~/Library/Application Support/RS Re-ARMed/game/dlc
  ```

  for the Mac edition, and for **RS Re-ARMed Learn & Play**:

  ```
  ~/Library/Application Support/RS Re-ARMed/learn-play/game/dlc
  ```

  The Mac edition's songs are Mac archives (`_m.psarc`), which also need the
  Mac SNG key (see [the keys](#psarcs-and-the-keys)). Learn & Play's are PC
  archives (`_p.psarc`). The Library folder is hidden in Finder: in the
  folder picker, press `Cmd+Shift+G` and paste the path.

  Turn it off when you have converted your songs to feedpaks and only want
  those: the `dlc` folder and `songs.psarc` are then left alone, while a
  `feedpak` folder next to `dlc` and the folders you added are still read.

#### A watch folder

Songs you download can add themselves. In Settings (`F2`) > *Library* >
*WATCH FOLDER*, press *Choose a folder...* and pick the folder your browser
downloads to.

![The Watch folder card, with two songs brought in](../screenshots/watch-folder.png)

* SongFu looks at that folder every 3 seconds. A `.psarc`, `.feedpak` or
  `.sloppak` file that arrives there is copied into a `Watched` folder inside
  your own songs folder, and the library lists it.
* A download is taken once it has stopped growing. A file with a browser's
  unfinished ending (`.crdownload`, `.part`, `.partial`, `.download`, `.tmp`) is left
  until it is done.
* Only files that arrive after you chose the folder are taken, each one once.
  Songs that were in the folder before are left alone: add those by dragging
  them onto the window.
* Nothing in the watched folder is moved, changed or deleted. Delete the
  download yourself when you no longer want it.
* The copies go into the first songs folder you added yourself, never into
  Rocksmith's own `dlc` folder. With no songs folder of your own, add one
  first.
* Subfolders are not looked into, and a file over 1 GB is passed over.
* *Stop watching* ends it. The songs brought in stay in your library.
* A psarc still needs [the keys](#psarcs-and-the-keys) to play.

Each song in the list is marked `feedpak`, `psarc`, or `feedpak + psarc` when
you have it in both formats; the first one named is the copy that plays. A
song you have in both formats is listed once, and *SONGS IN BOTH FORMATS* in
Settings > Library picks which copy plays (*The psarc* or *The feedpak*). Your
scores are shared by both copies.

![The library, labelled](../screenshots/library-labelled.png)


### Feedpaks

If you have feedpaks, put them in a folder and add that folder (see
[Song folders](#song-folders)). That's all. They play without keys.

You can make feedpaks from your own psarcs with [the converter](#the-converter).

A feedpak split into stems (separate guitar, bass, drums, vocals tracks) plays
them all together, and *Controls* > *PITCH & STEMS* sets each one's level. See
[PLAYING](PLAYING.md#pitch-and-stems).


### Psarcs and the keys

Rocksmith encrypts its psarc files. SongFu needs two keys to read them:

* the **PSARC key**, and
* the **SNG key for PC** (for psarcs from a Mac install, the **SNG key for
  Mac**, see [keys.json](#or-make-keysjson)).

Each key is 64 characters long, made of `0`-`9` and `A`-`F`. They are the same
in every copy of Rocksmith. They are not a licence key and have nothing to do
with your Steam account. SongFu can't include them. They are published in
open-source Rocksmith modding tools: see [where to find them](#where-to-find-them).

Without keys, psarc songs are listed but marked *needs keys*, with `?` for the
tuning and `0:00` for the length.

#### Where to find them

The Rocksmith Custom Song Toolkit has all three in one file,
[RijndaelEncryptor.cs, lines 39 to 61](https://github.com/rscustom/rocksmith-custom-song-toolkit/blob/master/RocksmithToolkitLib/DLCPackage/RijndaelEncryptor.cs#L39-L61).
Each key there is a block of four rows of `0xNN,` codes between a `{` and a
`}`, under its name:

| Name in that file | Box in SongFu | Who needs it |
|---|---|---|
| `PsarcKey` | *PSARC key* | everyone |
| `SngKeyPC` | *SNG key* | everyone |
| `SngKeyMac` | *Mac SNG key* | only for songs from RS's Mac edition (files ending `_m.psarc`) |

In the file they come in the order `PsarcKey`, `SngKeyMac`, `SngKeyPC`, so
go by the name, not the position. Custom songs made for a Mac end in
`_m.psarc` too. If you aren't sure which you have, paste all three.

For each key, select its four rows, from the first `0x` to the last code
before the `}`, and copy them. Leave out the `{` and the `}`. Paste them as
they are into the matching box in SongFu (next section): the `0x`, the commas
and the line breaks are taken out for you, and the box says so if what is
left isn't a key.

#### Paste them in Settings

1. Press `F2` (Settings) and open *Library*. Scroll down to *RS KEYS*.
2. Paste the PSARC key into *PSARC key*, and the SNG key into *SNG key*
   ([where to find them](#where-to-find-them)). Each
   box checks the key as you type. If you have a whole `keys.json` text,
   paste it into any box and they are all filled. Songs from RS's Mac edition
   (files ending `_m.psarc`) also need the Mac SNG key: paste it into
   *Mac SNG key*. If your other keys already work, paste only that one.
3. Press *Save keys*. SongFu writes `keys.json` to its
   [data folder](INSTALL.md#where-your-data-lives) and reads the songs that
   were waiting for keys straight away. There's no need to restart or press
   `F5`.

*Load keys file...* uses a `keys.json` you already have instead.

The top of the card says what SongFu found: *Keys found: psarc songs play*
(with *the Mac key too* when it has that one, and which file), *No keys yet* (and where it looked), *Only one of the two
keys*, or *Your keys file doesn't read* (and why).

![The keys in Settings > Library, labelled](../screenshots/settings-keys-labelled.png)

#### Or make keys.json

SongFu also reads a file called `keys.json`. It looks in the data folder
first, then in the SongFu folder (next to `songfu.exe`). The file looks like
this:

```
{
  "psarc_key": "the PSARC key, 64 characters",
  "sng_key": "the SNG key for PC, 64 characters"
}
```

(For Mac psarcs add a line `"sng_mac_key": "..."`. Remember the comma at the
end of the line before it. *Save keys* in Settings keeps a Mac key that is
already in the data folder's `keys.json`.)

On Windows, make the file in Notepad:

1. Open *Notepad* and copy the four lines above into it.
2. Replace the text between each pair of quotes on the right with its key.
   Leave the quotes.
3. *File* > *Save as*. In *File name*, type `"keys.json"` with the quotes.
4. Save it in the SongFu folder, next to `songfu.exe`.

If you type `keys.json` without quotes, Notepad saves `keys.json.txt`, and
Windows hides the `.txt`, so the file looks right but isn't. SongFu reads
`keys.json.txt` (and `keys.json.json`) too, so this no longer matters. To see
real file names anyway, in File Explorer choose *View* > *Show* > *File name
extensions*.

A key written as `0x1A, 0x2B, ...` works too.

SongFu checks its keys files every 2 seconds while it is open. If you make or
change `keys.json` while it runs, it reads the keys and the waiting songs
without a restart.


### The converter

The converter turns your psarcs into feedpaks. It is optional. It reads your
psarc files and never changes them, so Rocksmith keeps working. It needs the
keys, because it has to read the psarcs.

![quickRS Converter](../screenshots/converter.png)

1. Double-click `quickrs-convert.exe` in the SongFu folder (on a Mac,
   `quickrs-convert` inside `SongFu.app/Contents/MacOS`).
2. The top line should say *Keys found: ready to convert*. If not, it says
   what is wrong with your keys.
3. Box 1, *Your Rocksmith songs (.psarc)*, is your `dlc` folder. It's filled in
   if Rocksmith is in Steam's usual place; otherwise *Browse...* to it.
4. Box 2, *Where the feedpaks go*, defaults to a `feedpak` folder next to
   `dlc`. Leave it: SongFu finds that folder by itself. Anywhere else, add the
   folder in Settings > Library once.
5. Press *Convert*. Run it again after you buy songs; only new ones are
   converted.

Without the window, from a command prompt in the SongFu folder:

```
quickrs-cli.exe convert-folder "C:\...\Rocksmith2014\dlc" "C:\...\Rocksmith2014\feedpak"
```


### A song from an audio file

Any recording can be a song to play along with, with no tab made for it:

* In the library, *Add a song* (`Ctrl+O`) at the foot of the page picks an MP3,
  FLAC, WAV or Ogg file. Dropping the file on the SongFu window does the same.
  Several files picked or dropped together each become a song.

  ![The library's Add a song key](../screenshots/add-a-song-key.png)

* SongFu reads the file to check it is audio, then makes a feedpak for it in
  your first songs folder. The audio is copied in as it is; your own file is
  not moved or changed. With no songs folder yet, one is made in SongFu's
  data folder and added to the library.
* The title and artist come from the file's name: `Artist - Title.mp3`. A
  track number in front (`03 - `) and a video site's id in square brackets at
  the end are left out. With no ` - ` in the name, the whole name is the title.
* The song has one part, *Play along*, with nothing charted. It plays with
  loops, slowing down and recording, and has no level and no score: see
  [Play-along songs](PLAYING.md#play-along-songs).
* A file that isn't audio, or a song that is already in the folder, is said so
  and nothing is written.

Nothing leaves your computer and no model runs. The pack is an ordinary
feedpak folder, so a tab, stems or a beat grid can be added to it later.


### The song engine: stems, beats and chords

The song engine is a separate program that SongFu installs for you. It runs on
your own computer and does the things that need a model:

* **Stems.** A song you add gets its instruments on separate faders (vocals,
  drums, bass, guitar, piano and the rest), so you can turn your own
  instrument down and play over the band.
* **Beats.** A song gets its beats and bar lines found, so loops snap to bars
  and the staff can write note lengths.
* **Chords.** A song gets a draft of its chords, drawn over the tab and the
  staff ([below](#chords-from-the-recording)).

Your songs are not sent anywhere: a job names files on your disk, and the
engine answers only the computer it runs on.

**Installing it.** Settings (`F2`) > *Library* > *SONG ENGINE* says *Not
installed* on a new SongFu, and how much the install takes: about 400 MB to
download and 1.1 GB of disk on a Mac (more on a PC with an NVIDIA card, where
PyTorch for the card is about 2.9 GB to download). Press *Install the song
engine*. There is nothing to install first: no Python, no FFmpeg, no terminal.

![Settings > Library > Song engine, before installing](../screenshots/engine-install.png)

The card names each step and how far it is, and *Cancel* stops it. What was
already fetched is kept, so *Install* carries on from there. It takes a few
minutes, most of it downloading, and you can keep playing meanwhile. When it
is done the engine starts by itself.

![Installing the song engine](../screenshots/engine-installing.png)

If it can't finish, the card says why and what to do: no connection, a
download that arrived damaged (it is thrown away and never run), or a disk
with too little room (it says how much is needed and how much is free). An
Intel Mac gets no install button: PyTorch no longer builds for it.

**What the install puts where.** Everything goes in one folder, `engine`
inside [SongFu's data folder](INSTALL.md#where-your-data-lives): its own copy
of [uv](https://docs.astral.sh/uv/) and Python, the Python packages, the model
files, and FFmpeg. Nothing else on your computer is changed: not the PATH, and
not a uv, Python or FFmpeg of your own. FFmpeg comes as a separate program
under the LGPL (version 2.1 or later), built by us to read audio only; its
licence and the address of its source are beside it in the folder's `bin`.

**Starting and stopping.** The same card says whether the engine is running,
with *Start the engine* and *Stop the engine*.

![Settings > Library > Song engine, installed](../screenshots/engine-settings.png)

**Updating.** A new SongFu can come with a newer engine. The card then offers
*Update the song engine*. It downloads only what changed, and the engine you
have keeps working until the new one is ready. If the update fails, the old
engine is still there.

**Removing.** *Remove the song engine* asks once, stops the engine and deletes
its folder, model files included. Your songs and settings stay as they are.

**If you build SongFu from source**, it starts the `engine` folder of the
source tree with the uv on your PATH, as before, and offers no install. So
does a `"engine_dir"` you set in `config.json`. `engine/README.md` has the
rest, and how to run the engine by hand.

**Adding a song.** With the engine running, *Add a song* (`Ctrl+O`) hands the
file to it. A card at the bottom right says what it is doing and how far along
it is, with *Cancel*. A song of a few minutes takes under a minute on a recent
Mac and a few seconds on a strong graphics card. Without the engine, *Add a
song* still works and makes a plain play-along.

![A job on the song engine's card](../screenshots/engine-jobs.png)

The engine names the song from the file's own tags: title, artist, album, year
and the cover picture inside the file. The file's name is used only for what
the tags leave out, with a video site's leftovers ("Official Audio", an id in
square brackets) taken off.

A song is never written over. Adding a file whose song is in the folder
already says *ALREADY IN YOUR LIBRARY* and changes nothing. *Add as a copy*
makes a second song beside it, named with `(2)`.

![A song that is there already](../screenshots/engine-job-already.png)

**Find the beats.** Select any feedpak song and press *Find the beats* at the
foot of the library. Some songs from other sources come with no beats at all:
their bars are guesses and their staff is empty until the beats are found.
The song's own beats are kept: *Undo* on the card puts them back.

![Finished jobs, with Undo for the beats](../screenshots/engine-jobs-done.png)

Found beats are a draft. On loose, human-played music the bar lines are often
a beat out, so check them by ear.


### Finding a song online

*Find online* (`Ctrl+F`) at the foot of the library searches YouTube or
SoundCloud for the words you type, and adds the result you pick as a song.

![Find a song online](../screenshots/find-online.png)

1. Type a song, an artist or both, and press `Enter`. `Tab` goes between the
   two sites.
2. Each result shows its title, who put it up, and its length. Pick one with
   the arrow keys and `Enter`, or click it.
3. The first time, SongFu says who is responsible for the right to use a
   download, and fetches nothing until you accept.

   ![Before the first download](../screenshots/find-online-notice.png)

4. The engine's card shows the download, then the song being made, like any
   audio file: with its instruments separated and its beats found, on the
   worker when one is paired.

What you should know:

* **You are responsible for having the right to use what you download, and
  for keeping to the site's terms.** SongFu fetches the audio to your
  computer for your own practice and shares it with no one.
* The search and the download are made by the song engine on the computer you
  play on, with [yt-dlp](https://github.com/yt-dlp/yt-dlp), even when a
  [worker](#a-worker-the-song-engine-on-another-computer) makes the song. When no engine is
  running here, *Find online* starts this computer's own and says so: type your
  words while it starts, and Enter searches once it answers. A worker never
  fetches anything from the web itself: it only takes audio sent to it.
* **The online part is installed only when you ask for it.** The engine's
  install leaves yt-dlp out. The first time you open *Find online*, it says so
  beside the notice above, and *I understand: install the online part* adds
  it (a small download) and starts the engine again. *Remove the online part*
  on the engine's card in Settings takes it away again.

  ![The online part, offered](../screenshots/find-online-offer.png)
* YouTube answers a download with a puzzle in JavaScript. yt-dlp solves it
  with [Deno](https://deno.com), which the online part installs inside the
  engine's own folder: there is nothing to install yourself. If an engine
  lacks it, the card says how to add it.
* The words you type go to the site you search, and to nobody else.
* Only the audio is fetched, only from youtube.com, youtu.be and
  soundcloud.com, and nothing over an hour or 600 MB. The downloaded file is
  deleted once the song is made.
* The song is named from what its page says: a music catalogue's own track
  and artist when the site has them, else the page's title. It records the
  page it came from, as `downloaded_from` in its `manifest.yaml`.
* Sites change, and a search or a download then fails until yt-dlp is
  updated. The card says the site failed, with the reason, and nothing is
  added. On an installed engine the failed download's card then offers
  *Update the online part*: it fetches the newest yt-dlp (sites change faster
  than SongFu is released), starts the engine again and tries the download
  again, with no restart of SongFu.


### iReal Pro chord charts

A chord chart from [iReal Pro](https://www.irealpro.com) becomes a song of its
own: its chords as a lead sheet, on a clock, with loops and slowing down as
any song has. iReal Pro shares charts as links (`irealb://...` or
`irealbook://...`), one song each or a whole playlist in one link.

*Chord charts* (`Ctrl+I`) at the foot of the library opens a panel:

* Below the box are iReal Pro's own
  [Essential Playlists](https://www.irealpro.com/main-playlists/): Jazz 1460,
  Brazilian 220, Latin 50, Blues 50, Pop 400 and Country 50. Click one (or
  pick it with the arrow keys and press Enter) to list its songs. The first
  time, SongFu fetches that one page and keeps a copy in its data folder, so
  later lists open at once with no fetch. `Esc` or *Back* goes back to the
  playlists.
* Paste the links (from iReal Pro's *Share*, or copied from a page), or type
  the address of a page that has them and press Enter. For a page, SongFu
  fetches that one page, reads the iReal Pro links on it, and follows none of
  them. A saved page dropped on the window works too.
* The charts found are listed with their composer, style and key. Type words
  to narrow the list. `Space` (or a click) picks one, `Ctrl+A` picks all those
  shown, Enter adds them. A chart you have already is marked *in your
  library*.
* Each becomes a song in a `Chord charts` folder in your songs folder, named
  "Title - Composer (chords)". Its form is spelled out with its repeats,
  endings, D.C. and D.S. taken, and played three times (or the number the
  chart gives), after a bar's count-in.
* The tempo is the chart's, or its style's when it has none (iReal Pro's own
  sets give none): Medium Swing 140, Ballad 70, Up Tempo Swing 240, Bossa
  Nova 130, and so on. The speed control slows it as for any song.

A chart holds the chords only: no melody, no recording. SongFu plays a
backing for it, made from the chords when the song opens (under a second):

* **Piano, bass and drums**, each a stem of its own in *Controls* >
  *PITCH & STEMS*, so you can turn one down or off and play it yourself.
* The patterns follow the chart's style: a walking bass with the ride's swing
  for the swing styles; brushes and held chords for a ballad; the bossa bass
  and cross-stick for bossa nova and the Latin styles; three to the bar for a
  waltz; kick, snare and eighth notes for even-eighths styles (rock, pop,
  funk, country). It is a plain practice backing, not a performance.
* It is played with the [instrument sounds](PLAYING.md#instrument-sounds): get
  GeneralUser GS once in Settings > *Sound* > *INSTRUMENT SOUNDS*. Without a
  sound set the song plays silent, with its lead sheet.

SongFu keeps the chart as iReal Pro wrote it inside the song
(`chords.json`), and other feedpak players skip a part they don't know.

#### A chart on a recording

A chart can also go on a recording you have, a backing track found online
for instance, so you see its chords as it plays and can swap its musicians
for the chart's.

1. Find the recording's beats first (stems too, for the real or synth
   switches): any song added from audio or found online has them.
2. Select it in the library and press `Ctrl+Shift+I`. Paste the chart's link
   (or a page's address), pick the chart, and press Enter (*Lay it on the
   song*).
3. Open the song's *Chords* part. The lead sheet follows the recording's own
   bars: bar 1 of the chart on its first bar, chorus after chorus while the
   recording lasts.

At the top of the lead sheet:

* *Starts on bar* − / + moves the chart a bar at a time, for a recording with
  an intro or a pickup.
* *Key* − / + moves the chart a half step at a time, for a recording in
  another key than the chart.
* *Piano*, *Bass*, *Drums*: each plays *real* (the recording's stem) or
  *synth* (the chart's backing, on the recording's beats, with the instrument
  sounds). A click switches one; *Controls* > *PITCH & STEMS* turns any of
  them down or off, so you can play that part yourself.

* *Remove chart* takes the chart off the song again: its *Chords* part and the
  chords it wrote over the tab. The recording and its other parts stay.

The recording, its stems and its beats are left as they are: the chart is a
part added beside them (`chords.json`).

**The chords over the tab and the staff.** When a chart is laid on a
recording, its chords are also written as the song's chord track
(`harmony.json`, the feedpak's harmony track). Then the song's other parts,
the guitar or bass tab and the staff, show each chord above the bar where it
starts, not only the lead sheet. *Also show the chords on the tab and staff*,
under the list when you lay a chart, turns this off; it is on unless you
turn it off, and the choice is kept for the next chart.

* The chords are the ones you hear: bar 1 of the chart on the bar it starts
  on, moved with *Key* − / + when the recording is in another key, and spelled
  in that key. Repeats are played through. A bar of N.C. in the chart shows
  *N.C.*, and the bars after the chart's last chorus show one *N.C.*.
* *Starts on bar* and *Key* write the track again, so it moves with the chart.
  *Remove chart* removes it.
* A song that already has a chord track of its own (one the chart did not
  write) keeps it: the chart never writes over it, and says so.
* The chord track is shown only. It is never used to score what you play.

### Chords from the recording

A song you add from audio gets its chords found from the whole mix, by
lv-chordia (MIT). They are drawn over the tab and the staff, the same way a
chord chart's are, and are shown only: never used to score what you play.

![Found chords over the staff](../screenshots/chords-from-audio.png)

* **They are a draft.** Against 79 songs with hand-made charts the chord's
  root was right for about 80% of a typical song's length, and between 65%
  and 93% for the middle half of the songs. A clear recording with one chord
  to a bar does well; a dense mix, a riff with no chord under it or a song
  tuned between pitches does worse. Check them by ear.
* **A song you already have.** Select it and press *Chords* at the foot of
  the library. Its stems, beats and parts are left as they are. Running it
  again replaces the earlier draft.
* **A chord chart wins.** Laying a [chord chart](#a-chart-on-a-recording) on
  the song writes the chart's chords in place of the found ones. *Chords*
  never replaces a chart's chords or chords a song came with, and says so.
  Removing the chart leaves the song without a chord track: press *Chords*
  to find them again.
* **Time.** About 40 seconds for a four-minute song on an Apple laptop. The
  engine card says *Finding the chords* while it runs.
* **An engine set up before this.** Start the engine from Settings and it
  installs the chord model itself. Run by hand, add `--extra chords`
  (`uv sync --extra models --extra notes --extra chords`). Without it songs
  are still made, with no chord track.
* From the command line: `uv run --extra chords songengine chords SONG.feedpak`.
* The song records what found its chords in `manifest.yaml`
  (`harmony_detection`), and the file itself says `"source": "audio"`.

### Writing the notes

A song added from audio has stems and bars but no notes. *Write the notes*
(at the library's foot, for the song selected) has the song engine write
them from its stems, as parts you can play:

* **Bass (transcribed)** from the bass stem, one note at a time, on a
  four-string bass.
* **Lead (transcribed)** from the guitar stem, on a guitar.
* **Piano RH** and **Piano LH (transcribed)** from the piano stem, split
  into two hands where the music is: the grand staff and the keyboard tile
  show them as one piano.

The notes are put on sixteenths of the song's bars and on strings and frets
the way a hand would play them. A stem the song has no instrument for (a
separator always makes every stem) gets no part. The song's own parts are
never changed; writing again replaces only the transcribed ones. The song
needs its stems and its beats first.

Open the song while its notes are written to watch them arrive on the
[piano roll](PLAYING.md#the-piano-roll).

It takes seconds: a three-minute song is written in about 7 seconds on a Mac.
Transcriptions are rough on dense or live music: they are a start to correct
by ear, not a finished chart.

The model is chosen on the Models card (*WRITING THE NOTES*):

* **Basic Pitch** (Apache-2.0), the default. About 7 seconds a song.
* **YourMT3+** (Apache-2.0), a model trained on many instruments. The engine
  needs it installed (`uv sync --extra yourmt3` in the engine's folder) and
  fetches its code and checkpoint (about 560 MB) from its authors' Hugging
  Face page the first time it is used. On a stem it finds fewer notes right
  than Basic Pitch; it is there to compare.
* **MuScriptor**, which writes about twice as many notes right as Basic
  Pitch but is licensed for non-commercial use only (the card asks you to
  agree first). It runs as a server of its own, on this computer or another:
  type its address in the box under its row, like
  `http://192.168.1.20:8222`, and *Save* (or Enter). It is kept in
  config.json as `muscriptor_url`. A whole song takes it about two minutes
  on a GB10. More about it, its scores and its limits: [MUSCRIPTOR.md](MUSCRIPTOR.md).

Each part records the model that wrote it and its licence.

### Models: which one does each step

Settings (`F2`) > *Library* > *MODELS* lists what the engine has for each
step, with each model's licence. Click a model to use it for the songs you add
from then on.

![The Models card](../screenshots/engine-models.png)

* With no choice made, each step uses its default, and a default always has a
  licence that allows commercial use.
* A model whose licence forbids commercial use is marked *non-commercial
  only*. Picking one first shows what that means and asks; nothing uses it
  until you agree. The engine checks this again for every job, so no script
  or other app can use such a model by accident. MuScriptor is the one today.
* A song records which model made its stems, its beats and its chords, and
  under which licence, in its `manifest.yaml` (`stem_separation`,
  `beat_detection`, `harmony_detection`).
* The list comes from the engine that makes your songs: the paired worker's
  when it answers, else this computer's.
* The choice is kept in `config.json` (`engine_stem_model`,
  `engine_beat_model`, `engine_chord_model`,
  `engine_notes_model`).


### A worker: the song engine on another computer

The models are much faster on a graphics card. If you have a second computer
with one (a desktop with an NVIDIA card, an NVIDIA GB10 box), it can make the
songs for the computer you play on. SongFu calls that computer a *worker*.
You pair with it once. After that, *Add a song* sends the audio to the worker,
shows its progress, and brings the finished song back into your songs folder.

Measured with one 3 minute 21 second MP3 on the same home network: 46 seconds
on an Apple M5 laptop by itself, 11 to 14 seconds made on a GB10 worker,
sending and bringing back included.

#### What you need

* Both computers on the same network (or on one private network: see
  [a server](#a-server-somewhere-else)).
* A worker that is an Apple silicon Mac, a 64-bit Windows PC, or a Linux
  machine (x64 or arm64). An NVIDIA card is used when there is one.
* About 1.1 GB of disk on a Mac, 1 GB without a graphics card, 6.4 GB with
  PyTorch for an NVIDIA card.
* The worker's address on your network. The worker prints it when it starts:
  a number such as `192.168.1.20`, or its name ending in `.local`. A short
  name you use for SSH is not an address: it lives in your SSH settings only.

Nothing has to be installed first: no Python, no uv, no FFmpeg. The install
brings its own, in one folder, and changes nothing else on the machine.

#### On the worker, once

**A Mac or a Linux machine.** In a terminal on the worker:

```
curl -fsSL https://songfu.app/engine/install.sh | sh
```

**A Windows PC.** In PowerShell on the worker:

```
irm https://songfu.app/engine/install.ps1 | iex
```

Either one puts the engine in `songfu-engine` in your home folder, picks the
PyTorch for the machine (the Mac's graphics chip, an NVIDIA card, or the
processor alone) and fetches the model files. It ends by printing the two
commands that start it.

If you would rather read a script before running it, do it in two steps:

```
curl -fsSL -o install.sh https://songfu.app/engine/install.sh
less install.sh
sh install.sh
```

What the script takes (`sh install.sh --cpu`, or after `| sh -s --` in the
one-line form; in PowerShell `-Dir`, `-Release`, `-Cpu`, `-Cuda`, `-Service`):

| | |
|---|---|
| `--dir DIR` | where it goes, in place of `~/songfu-engine` |
| `--release v0.1.5` | that release's engine, in place of the latest |
| `--cpu`, `--cuda` | the PyTorch build, in place of the one picked by looking for an NVIDIA card |
| `--service` | start the worker whenever the machine starts (below) |

To check which PyTorch it got and whether the graphics card is used, look at
`installed.json` in the folder: `"gpu"` says `cuda`, `mps` (a Mac) or `cpu`.

**Updating a worker.** When the SongFu you play on is updated, update the
worker to match:

```
~/songfu-engine/songengine setup --update
```

Its pairing, its model files and its service are kept, and the engine it had
keeps working until the new one is ready.

**Removing it.** Run `~/songfu-engine/songengine service remove` if you set up
the service, then delete the `songfu-engine` folder. That is all of it.

**Developers.** `engine/copy-to.sh you@192.168.1.20:songengine/` still copies
the `engine` folder of a source tree to a machine, to run with `uv sync
--extra models` and `uv run --extra models songengine serve --lan` there.

#### Start the worker

On the worker:

```
~/songfu-engine/songengine serve --lan
```

(On Windows: `%USERPROFILE%\songfu-engine\songengine.cmd serve --lan`.)

It prints which code it runs, its address and a six-digit pairing code, and
waits:

```
songengine 0.1.0 (6f944d2 2026-12-01) is running as a worker on port 47616.
To pair, in SongFu: Settings > Library > Song engine > A worker on another computer
  Address: 192.168.1.20   (or studio.local)
  Code:    123456
```

The part in brackets is the commit the engine was built from, and its date.
If it is older than the SongFu you play on, the worker is out of date: run
`songengine setup --update` on it, then stop the worker (`Ctrl+C`) and start
it again.

Leave it running. Its window then shows each job as it arrives, each step as it
begins and the job as it ends, with the song, the computer that asked, and
how long the job and each of its steps took:

```
10:42:07  Add a song "A Song.mp3" for studio-mac: received
10:42:07  Add a song "A Song.mp3" for studio-mac: Reading the audio
10:42:07  Add a song "A Song.mp3" for studio-mac: Separating the instruments
10:42:17  Add a song "A Song.mp3" for studio-mac: Writing the audio files
10:42:18  Add a song "A Song.mp3" for studio-mac: Finding the beats
10:42:21  Add a song "A Song.mp3" for studio-mac: Finishing the song
10:42:21  Add a song "A Song.mp3" for studio-mac: done in 14.2 s: reading the audio 0.3 s, separating the instruments 9.8 s, writing the audio files 0.9 s, finding the beats 3.0 s, finishing the song 0.2 s
```

SongFu's Settings has no button that installs a worker: *Open the worker
guide* on the card brings you to this page.

#### Keep it running: the service

A worker you start by hand stops when you close its window. To have it start
by itself:

```
~/songfu-engine/songengine service install
```

(or `--service` on the install script). It prints where it put the service,
and then what the worker says, the pairing code included. Later,
`songengine service log` shows what the worker last said, and
`songengine service remove` stops it starting by itself. No administrator is
needed on any system:

* **macOS**: a launch agent in `~/Library/LaunchAgents`. It starts when you
  log in, so a Mac that nobody sits at needs automatic login turned on in
  System Settings.
* **Linux**: a systemd unit of your own user. It starts with the machine once
  lingering is on; the command says so when it couldn't turn it on, and gives
  the one line that does (`sudo loginctl enable-linger $USER`).
* **Windows**: a Scheduled Task named "SongFu engine". It starts when you log
  in.

#### A server somewhere else

A worker answers the network it is on and nothing else: it speaks plain HTTP
and pairs with a six-digit code, which is right for your home network and not
for the open internet. To use a server you rent, put it and the computer you
play on in one private network, such as [Tailscale](https://tailscale.com) or
WireGuard, and give SongFu the server's address in that network. Do not open
the worker's port (47616) to the internet: SongFu has no way yet to keep a
public worker private.

On a server with no graphics card, install with `--cpu`: the songs are made on
the processor, which works and is slow.

#### Pair, once

1. In SongFu, open Settings (`F2`) > *Library* and scroll to *SONG ENGINE*,
   *A WORKER ON ANOTHER COMPUTER*.

   ![The Song engine card, with no worker](../screenshots/engine-settings.png)

2. Type the address and the code the worker printed, and press *Pair*.

   ![A paired worker](../screenshots/engine-worker-paired.png)

The code works once. SongFu gets a token from the worker in exchange and
keeps it in your system's credential store (the Keychain on a Mac), never in
`config.json`. The worker keeps only a hash of it. On a Mac the system may ask
whether SongFu may use the saved token, again after an update.

#### Using it

*Add a song* works as before. The card says where the song is being made.

![A song being made on the worker](../screenshots/engine-job-worker.png)

When the worker is switched off or out of reach, the song is made on this
computer and the card says so. That needs the engine here too; with neither,
the song is added as a plain play-along.

![The worker away: the song is made here](../screenshots/engine-job-fallback.png)

*Find the beats* always uses the engine on the computer you play on: it works
on a song that is already in your folder.

#### What is sent where

| To | What | When |
|---|---|---|
| the worker | the pairing code, and this computer's name | when you pair |
| the worker | the token, on every request | each song |
| the worker | the audio file you added | each song |
| this computer | the finished song, as one feedpak file | each song |

* Nothing goes anywhere but the worker you paired.
* The worker deletes the audio and the song once the song is collected, or
  when the job is cancelled or fails. Its work folder is also emptied each
  time it starts.
* A song from the worker is checked before it joins your folder: it must be a
  feedpak, and hold no file path that points outside itself.
* The link is plain http, and SongFu takes it only for an address on your own
  network. Do not open the worker's port to the internet. To reach it from
  elsewhere, use an SSH tunnel (`ssh -L 47617:127.0.0.1:47616 you@worker`,
  then pair with `127.0.0.1:47617`) or a private network such as Tailscale.

#### Forgetting a worker

* *Forget this worker* in Settings deletes the token from the credential store
  and the address from `config.json`.
* On the worker, `uv run songengine serve --paired` lists the computers
  paired with it, `uv run songengine serve --unpair "NAME"` forgets one, and
  `--unpair` with no name forgets them all. This can be done while the worker
  is running. A computer forgotten there is told so the next time, and pairs
  again with a new code.

#### More than one computer

Several computers can pair with one worker. Each uses one code: when a code is
used, the worker shows the next. Their songs are made one at a time, in the
order they arrive. A paired computer sees and collects only its own songs.

A worker is meant for the computers of one household or one band, on a network
you trust. It has no accounts and no limits for each computer.

![A paired worker that isn't answering](../screenshots/engine-worker-away.png)

#### When something goes wrong

* **"Nothing answered at ..."**: the worker isn't running, the address is
  wrong, or a firewall on the worker blocks port 47616.
* **"Not answering: songs are made on this computer meanwhile"**: the worker
  was paired but is off now. Start it again; nothing needs pairing again.
* **"It no longer knows this computer: pair again"**: the worker was told to
  forget its computers. *Forget this worker*, then pair with its new code.
* **"Answering without its models"**: the worker was installed without
  `--extra models`. *Copy the install command* and run it there.
* **"... isn't on your own network"**: plain http is taken only for home
  network addresses. Use a tunnel, as above.
