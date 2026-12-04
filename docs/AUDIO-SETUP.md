Audio setup
-----------
SongFu listens to your guitar to score your notes, drive note by note and
ear mode, and record takes. It needs a guitar input and an output. Both are
picked automatically; Settings (`F2`) > *Sound* shows what was
picked and lets you choose something else.

* [The guided setup](#the-guided-setup)
* [Setting up a piano or keyboard](#setting-up-a-piano-or-keyboard)
* [Setting up a horn](#setting-up-a-horn)
* [Inputs](#inputs)
* [ASIO and WASAPI](#asio-and-wasapi)
* [Calibrating your input](#calibrating-your-input)
* [Hearing your guitar](#hearing-your-guitar)
* [The pedalboard](#the-pedalboard)
* [The amp room](#the-amp-room)
* [Timing](#timing)
* [MIDI keyboards](#midi-keyboards)


### The guided setup

*Set up your guitar*, in Settings > *Sound*, walks you
through everything on this page in a couple of minutes. It's also the *Your
guitar* page of the [first-time setup](INSTALL.md#the-first-start). Coming
from 0.1.0, run it once: calibration and the scoring are new since then.

Every step has *Back*, *Skip* and *Next* (or `Backspace`, `S` and `Enter`).
`Esc` leaves.

The first page asks **What do you play?** Guitar, bass and 5-string bass
take the steps below. A piano or keyboard takes
[its own steps](#setting-up-a-piano-or-keyboard), and so does a
[horn](#setting-up-a-horn). Each page then speaks of what you picked: a
piano is never asked to strum or tune. What you pick is kept: a guitar or a
horn for the input it plays into, a piano by itself, as config.json
`instrument_kind`.

1. **Pick your guitar's input.** Plug the guitar in first. *Automatic* picks
   the best input it finds; pick yours if it chose wrong. On an interface,
   pick the channel the guitar is on, or leave it on *Automatic* and play a
   few clear notes.
2. **Pick where you hear it**: speakers or headphones.
3. **Is it working?** Play and watch the meter. It says, in words, whether
   nothing is coming in, it's very quiet, it's a good level, a little hot, or
   clipping, and what to turn. If it clips, turn the gain knob on your
   interface down until its light stays off on your hardest strum.
4. **What's plugged in?** *Guitar straight in* (a guitar cable into an
   interface, or a Real Tone Cable: the pedalboard gives it its tone), *Amp
   modeller or processed* (heard as it comes in), or *Microphone*.
   *Automatic* guesses from the device's name.
5. **Calibrate.** See [below](#calibrating-your-input). About 10 seconds.
6. **Your input settings.** What calibration recommends: the trim and the
   pluck sensitivity, as sliders, with meters that move as you play. Leave
   them, or move them and press *Back to recommended* to undo.
7. **Check the notes.** Play the open strings one at a time; each lights up
   when SongFu hears it (in E standard; in another tuning the note you play
   still shows).
8. **All set.** A summary of what was set. If your hits show as late or
   early in a song later, *Practice settings* takes you to
   [Guitar timing](#timing).

Everything is saved for that input. Plug in another and set it up the same
way.


### Setting up a piano or keyboard

Pick *Piano or keyboard* on the first page. A digital piano or a MIDI
keyboard plugs in by USB (or a MIDI cable and interface) and is read over
MIDI: every key, exactly, with no microphone and no level to set. The
keyboard's own name is shown as the device, never as what you play. The
setup is in Settings > *Sound* > *Set up*, and on the *Your instrument* page
of the first-time setup.

1. **What do you play?** Pick *Piano or keyboard*. The keyboards connected are
   listed under it. One is found by itself; with several, pick yours or press
   a key on it. With none, it says so and finds yours within two seconds of
   plugging it in.
2. **Press any key.** A keyboard on screen lights each key you hold, and the
   page says which key it heard.
3. **Your lowest and highest keys.** Press the lowest key, then the highest.
   The range is kept (config.json `keys_range`, e.g. 49 keys, C2 to C6) and
   the song screen's keyboard fits to it. *Start over* (`R`) if you pressed
   the wrong key. *Skip*, and a full 88 keys is assumed.
4. **Which sound do you hear?** Your keyboard's own sound, or the app's
   piano. With the app's piano, SongFu plays each key you press through the
   output you pick next: see [The keys you play](#the-keys-you-play). Turn
   your keyboard's own sound down, or you hear both. The choice is kept
   (`keys_sound`).
5. **Pick where you hear the song**: speakers or headphones.
6. **Spare keys as shortcuts** (optional). Four actions (play and pause, loop
   this section, slower, faster) with *Learn* and *Clear*, as in
   [Shortcuts from MIDI keys](#shortcuts-from-midi-keys). *Skip* maps
   nothing.
7. **Can you play this?** Ode to Joy, right hand, five keys from middle C,
   on a treble staff with a click. Each key is judged from the note your
   keyboard sends: the pitch must be the exact key, and the timing is judged
   as a guitar's is, from when the note arrived against the beat you heard.
   A keyboard's notes arrive at once, so no delay is set. After the run the
   staff shows each note right, early, late, wrong (with the key you played
   beside it) or missed.
8. **All set.** A summary of the keyboard, its range, the sound, the output,
   the shortcuts and the tune.


### Setting up a horn

Pick *Alto sax*, *Tenor sax*, *Trumpet*, *Trombone* or *Something else, into a mic*
on the first page. The steps are:

1. **What do you play?** Your instrument, then the microphone you play into.
2. **Is it working?** Play a few loud notes. The meter says what to change:
   move the mic closer or further away, or turn its gain up or down.
3. **Play one long note.** Hold any comfortable note at one volume. The page
   shows the note it hears, named as your music writes it, with a tuner's
   gauge. It says *Steady* once the note stays within 30 cents for a second.
   A note that never gets steady means the mic hears noise, or the note moves.
4. **Your key** (alto sax, tenor sax and trumpet only). Pick how your music
   is written: concert pitch, B♭ or E♭. Each horn starts on its own key: E♭
   for an alto sax, B♭ for a tenor sax and a trumpet. Pick concert if you
   read concert parts. A trombone and *Something else* read concert pitch, so
   they skip this page. The choice is kept per instrument in config.json
   `horn_keys`, for example `{"alto_sax": "concert"}`.
5. **Pick where you hear it.** Speakers or headphones. *Hear yourself* is off
   at first: a mic near the speakers can howl. Turn it on with headphones if
   you like (M).
6. **Can you play this?** Ode to Joy with a click, on a staff in your key. A
   trumpet in B♭ reads C to G from middle C. An alto or tenor sax reads G to D
   from the G above middle C. A trombone reads C to G from the C below middle
   C, in bass clef. Every key gives the same notes with no sharps or flats.
   The app follows the pitch you play. Each note is marked right, early,
   late, wrong (with the note you played beside it) or missed. When enough
   notes were heard, your input delay is set, as a guitar's is.
7. **All set.** A summary of the mic, the level, the held note, your key, the
   output and the tune.

How notes are heard: the app reads your pitch 100 times a second over your
instrument's range, and a note starts when the pitch settles on a new note,
or when the same note comes back after a gap or a new attack. So slurred
notes and soft starts are heard too. A scoop into a note is not a note of
its own. A note an octave off still counts.

Things to try with a horn, and to tell us about:

* Hold a note on step 3. Does it name the note you meant? Does it say
  *Steady*?
* Play the tune tongued, then again slurred. Are the marks right?
* Play it softly. Are notes missed?
* On a trombone, slide between notes. Are the notes heard?
* Tongue the repeated notes clearly, as in the first two notes. Are both heard?


### Inputs

**Real Tone Cable.** Plug it in. SongFu picks it the way Rocksmith does. Its
signal is a dry guitar, so you hear it through SongFu's tones or the
pedalboard.

**An audio interface** (Focusrite, Behringer, and so on). Plug the guitar into
an instrument (Hi-Z or INST) input. SongFu finds which channel the guitar is
on from the first clear notes you play; *INPUT CHANNEL* in Settings > *Sound*
sets it by hand.

**An amp modeller or multi-effects over USB.** It works like an interface.
Set *This input is* to *Amp* so SongFu plays your sound as it is and doesn't
put its own amp on top. The pedalboard tile steps aside for these.

**A microphone**, for an acoustic guitar or an amp in the room. Set *This
input is* to *Mic*: it's heard as it is, and plucks count over the room's
noise. Calibrate it (below); the room's noise matters more than with a cable.

If you already set up Rocksmith with RS_ASIO, *Start on my Rocksmith setup*
picks the same devices.

Plugging in and out while SongFu is open is fine: the song keeps time, and a
new guitar input is offered to you.

On a Mac the first use of an input brings up macOS's microphone question. See
[INSTALL](INSTALL.md#macos).


### ASIO and WASAPI

ASIO® and WASAPI are two Windows ways of talking to a sound device. You
usually don't need to choose.

* **WASAPI** works with every device. In shared mode (the default) other
  programs can play sound at the same time. *Low-latency output* (the
  highlighted row) uses exclusive mode: less delay, but other programs go
  quiet while SongFu plays.
* **ASIO** is the interface maker's own driver, and usually the lowest
  latency. SongFu picks it when your interface has one. It is listed in
  Settings > *Sound* and in the guided setup as *ASIO® driver*, with the
  ASIO Compatible logo beside it.

![An ASIO driver in Settings > Sound > All devices](../screenshots/sound-asio.png)

*Buffer* sets the block size. Smaller is less delay; if you hear crackles,
make it bigger.

Since 0.5.6 SongFu tries each ASIO driver in a separate helper before using
it, so a driver that crashes can't take SongFu with it. A driver that
crashed is left out until SongFu restarts, and Settings > *Sound* > *All
devices* names it; the interface usually still works through WASAPI.

On macOS SongFu uses Core Audio, which needs none of this; ASIO and
*Low-latency output* don't apply there.

ASIO is a registered trademark of Steinberg Media Technologies GmbH. The
Windows build includes Steinberg's ASIO SDK under GPLv3; see
[INSTALL](INSTALL.md#the-windows-builds-licence).


### Calibrating your input

Each input keeps its own level settings. Calibrate once per input, and again
after you change the interface's gain or the guitar. It works the way
Rocksmith's does: SongFu listens to your loudest playing and sets the level
from it, so nothing clips and soft notes still count.

It's step 5 of the [guided setup](#the-guided-setup), or on its own:
Settings > *Sound* > *INPUT LEVEL* > *Check level*.

1. Set your interface's gain so its light never goes red on your hardest
   strum. If it clips, turn the gain down.
2. Turn your guitar's volume and tone knobs all the way up.
3. Press *Check level* (or `C`).
4. Take your hands off the strings. It listens to the quiet for 2 seconds.
5. A count of 3, 2, 1, then *Go*: strum as hard as you can on all strings,
   again and again, until the bar fills.

It then recommends:

* **Trim**: the level the pedalboard and tones are voiced for.
* **Pluck sensitivity**: how loud a pluck has to be to count. It's set under
  your soft playing and above your room's noise and hum, so plucks count and
  hum doesn't.

In the guided setup both are shown as sliders, with meters, so you can play and
adjust them; *Back to recommended* puts them back. In Settings > *Sound* the
level is under *ADVANCED* > *Input boost by hand*, and *Back to what Check level
found* undoes a change.

If the interface clipped, or the input is very quiet, it says so and asks you
to change the gain on the interface and calibrate again. It can add up to
24 dB, no more.

*This input is* tells SongFu what it's hearing: *Dry guitar* (the pedalboard
and tones apply), *Amp* (heard as it is) or *Mic* (heard as it is, plucks
counted over the room's noise). *Auto* guesses from the device's name.

![Input level, labelled](../screenshots/input-level-labelled.png)


### Hearing your guitar

`M` turns your guitar on and off in the output. `T` steps through the tones
(As is, Clean, Crunch, Lead, and your own); Settings > *Raw guitar tone* has
them all, plus Bass, Acoustic and the Pedalboard.

`9` `0` set the song's volume, `7` `8` your guitar's.


### The pedalboard

The pedalboard (its tile in the console, and a big view from the tile's expand
key) is a chain of pedals, amp, cab and effects: 54 models in 10 kinds, each
drawn after the kind of unit it models. A Rocksmith song brings its own rig,
with its amps and pedals matched to the models, and changes tone where the
chart does. There are presets, and you can save your own.

Double-click a block for its editor: the unit large with its values, tips and
the sweet spot, starting points, *Save as my default*, A/B and undo. Delays
can follow the song's tempo. Amps have a *Back panel* (sag, bias, power
tubes, rectifier, power master) and drives an *Inside* (clipping diodes).

`Shift+T` lists your sounds saved in the amp room, on the Pedalboard tile;
pick one to play the song through it. *Back* puts the song's tone back.

![The pedalboard, labelled](../screenshots/pedalboard-labelled.png)


### The amp room

The *AMP ROOM* button at the foot of the sidebar (or `A` on Home) opens a page
where you play through your rig with no song. The rig is your own board, the
same one the pedalboard calls *MINE* in a song.

* The *Rig* tab (`G`): the rig on a stage, the selected unit's knobs and its
  editor, a gear shelf, the input meter, a noise gate, a tuner, scenes on
  `1`-`4` and the master level.
* The *Sounds* tab (`L`): your saved sounds, starting rigs, and every song's
  own tone, searchable. Each one is heard as you select it; `Esc` puts yours
  back.
* *Save* (`Ctrl+S`) and *Save as* (`Ctrl+Shift+S`): a name, tags, a colour
  and a favourite slot.
* `R` records what you hear, as in a song (see
  [PLAYING](PLAYING.md#recording)).

Leaving the room puts your tone and monitoring back as they were.


### Timing

If the notes on screen don't line up with what you hear, use `,` and `.` to
move them (10 ms steps). If all your hits show as late or early, use `Ctrl+,`
and `Ctrl+.` to shift when your playing counts. Both are in Settings >
*Practice* too.


### MIDI keyboards

Plug in a MIDI keyboard or a pad controller and SongFu reads it, with no
setting to change. Settings (`F2`) > *Sound* > *MIDI KEYBOARDS* lists what is
connected, the last key or control any of them sent, and the keys held down
now, so you can see a keyboard working the moment it is plugged in.

![The MIDI keyboards card](../screenshots/midi-keyboards.png)

* Every connected MIDI device is read at once. A device plugged in while
  SongFu runs is found within two seconds; one pulled out leaves the list.
* SongFu reads note keys and controls (knobs, pedals, buttons). It sends
  nothing to a device and opens none for output.
* A keyboard connected by Bluetooth or through a USB MIDI interface shows up
  the same way, once your system lists it as a MIDI input.

#### The keys you play

SongFu can play the keys you press on a MIDI keyboard, for a keyboard with
no sound of its own or to hear yourself on the same piano as the song.
Settings (`F2`) > *Sound* > *KEYS YOU PLAY*:

![The Keys you play card, over the instrument sounds](../screenshots/keys-you-play.png)

* **Play my keys on the app's piano.** Off, you hear your keyboard's own
  sound, as before. On, each key you press is heard through SongFu's output
  within a few milliseconds, with the sustain pedal. The keys light on the
  song screen's keyboard either way. It is the same choice as the setup's
  *Which sound do you hear?* (`keys_sound` in `config.json`).
* **Keys volume.** How loud your keys are beside the song (`keys_volume`, 0
  to 1, 80% to start).
* The piano is the [grand piano](PLAYING.md#the-grand-piano) once you have
  fetched it, and the sound set's piano until then. It changes over without
  a restart. With neither on this computer the keys are silent, and the card
  says so.
* Only the keyboard picked in the setup is played (any keyboard when none
  was picked). A key or pedal mapped to a [shortcut](#shortcuts-from-midi-keys)
  runs its action and is not played.
* For the shortest delay use a wired output and a small buffer
  ([Inputs](#inputs)): Bluetooth adds a delay no setting removes.

#### Shortcuts from MIDI keys

A key, a pad or a button on a MIDI device can run one of the song player's
actions, so your hands stay on the instrument: play and pause, rewind, loop
this section, slower, faster and more. Settings > *Sound* > *MIDI SHORTCUTS*
lists them.

![The MIDI shortcuts card, with three actions mapped](../screenshots/midi-shortcuts.png)

* Press *Learn* beside an action, then press the key, pad or button on the
  keyboard. From then on it runs that action in a song.
* A key that runs an action is not played: it lights no key and counts as no
  note, on the way down or up. Pick keys you don't play, such as the lowest
  ones, or the pads.
* A key that already runs another action is not taken silently: SongFu says
  which action has it and asks before moving it.

  ![A key that already runs another action](../screenshots/midi-shortcuts-clash.png)

* A button or pedal (a MIDI control) runs its action once each time it is
  pressed. A knob runs it once as it passes its middle on the way up.
* Mappings are kept for the device they were made on, in `config.json`
  (`midi_shortcuts`). *Clear* removes one.
* The actions are the song player's. With no song open, or with Settings up,
  a mapped key does nothing.
