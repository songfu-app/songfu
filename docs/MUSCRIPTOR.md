# MuScriptor

MuScriptor is a model that turns a recording into notes: pitch, start, end and instrument, for many instruments
at once. It was released in 2026 by [Kyutai](https://kyutai.org/) and [Mirelo](https://www.mirelo.ai/). quickRS can
use it to write the notes of a song (Settings > Library > Models > Writing the notes), through a MuScriptor server
you run yourself. It is not the default: its licence allows non-commercial use only.

- Model card: <https://huggingface.co/MuScriptor/muscriptor-large> (gated: you accept its terms on Hugging Face)
- Code: <https://github.com/muscriptor/muscriptor>
- Audio samples: <https://muscriptor.github.io>
- Paper: *MuScriptor: An Open Model for Multi-Instrument Music Transcription*, Rouard, Krause, Roebel,
  Simon-Gabriel, Défossez (2026)

## Licence and terms

- The code is MIT. The weights are **CC BY-NC 4.0**: personal and research use, not commercial use. That is why
  quickRS never uses it by default, and asks you to agree to its terms before the first time.
- The model card adds conditions: you must have the rights to the music you transcribe, and the output comes with no
  warranty.
- The licence does not allow running it as a service for others. quickRS only talks to a server you run.

## How it works

- A decoder-only Transformer, in the style of Google's MT3. It hears 5 seconds of audio at a time (16 kHz mono, as
  a mel spectrogram) and writes the notes in it as tokens, one after another.
- Instruments come from a fixed list of 34 groups (the model card counts 36 subgroups in its `MT3_FULL_PLUS`
  taxonomy), such as `acoustic_piano`, `clean_electric_guitar`, `electric_bass`, `tenor_sax` and `drums`.
- Three sizes, all with the same training and the same input:

| Size | Parameters | Use |
|---|---|---|
| small | about 100M | fastest |
| medium | about 300M | a good trade-off |
| large | about 1.3B | best results (the one tested here) |

## How well it does

On the authors' own test set of 372 multi-instrument tracks, the large model against YourMT3+, the best open model
before it (F1 scores from mir_eval, higher is better; from the model card):

| Score | MuScriptor large | YourMT3+ | What it measures |
|---|---|---|---|
| Onset F1 | **60.4** | 32.5 | the right pitch, starting at the right time |
| Frame F1 | **72.4** | 45.5 | the right pitch sounding at each moment, whatever the instrument |
| Offset F1 | **48.6** | 17.8 | the right start and the right end |
| Drums F1 | **49.6** | 41.4 | drum hits |
| Multi F1 | **47.8** | 21.9 | pitch, timing and instrument all right |

Its onset and multi-instrument scores are about double YourMT3+'s. Some web summaries quote slightly different
figures (73.3, 49.0, 50.2, 48.2) and sizes (103M, 307M, 1.4B); the table above is the model card's.

**On our songs.** In Phase 0, on test songs with Rocksmith charts (each stem scored against its chart, note right
when the pitch matches and it starts within 50 ms), MuScriptor was the best model on 12 of 12 bass songs and 8 of 9
guitar songs. It found about 64% of the bass notes and 53% of the guitar notes; Basic Pitch found about a third.
On the Spark (NVIDIA GB10), the bass stem of a 4½-minute song took 110 seconds (Basic Pitch: 6.5).

### Training (reported, not on the model card)

Write-ups of the release say MuScriptor was trained on synthesised audio and then on about 11,000 hours of real
recordings (around 170,000 tracks), and was then tuned with reinforcement learning on about 300 hand-checked tracks
to raise its note scores directly, the first transcription model trained that way. Earlier models such as MT3 and
YourMT3+ learned mostly from synthesised audio, which is why they do worse on real mixes. The model card's training
section is empty, so these figures are from those write-ups and the paper, not checked here.

## Telling it which instruments are playing

MuScriptor can be told which instrument groups are in a recording. The model card says the right set scores better
and keeps each part on one instrument from one 5-second chunk to the next. A MuScriptor server takes them as the
`instruments` form field of `POST /transcribe/midi` (one group name per field), and lists the names at
`GET /instruments`.

quickRS will ask for them per song, never app-wide, since each song has its own stems and its own instruments
(OpenSpec `add-transcription`, group 5): a list under Write the notes, ticked from the song's stems to start, kept
in the song's feedpak, and sent to each stem only for the instruments that belong to it.

## What it doesn't do

- **No loudness.** Every note comes out at the same velocity.
- **No bends or vibrato.** Pitches are whole semitones; a guitar bend becomes one note.
- **No doubled notes.** Two notes of the same pitch on the same instrument at once (two rhythm guitars playing the
  same part) become one.
- **Drums are hits only,** with no note lengths.
- **Not a score.** Expect mistakes on dense mixes, unusual sounds and heavily processed audio, and with rare
  instruments and styles (its training leans to pop and Western classical; piano, guitar, bass and drums are the
  most common).
- For one instrument alone, a model made for it (Basic Pitch, or Onsets and Frames for piano) can catch more
  detail.

## Using it with quickRS

1. Run a MuScriptor server on a computer with a good GPU (`muscriptor` from its code repository; it listens on port
   8222 by default).
2. In quickRS, Settings > Library > Models > Writing the notes, pick MuScriptor and agree to its terms.
3. Type the server's address in the box under MuScriptor and Save (kept as `muscriptor_url` in config.json).
4. Write the notes of a song. The engine sends each stem to the server, one at a time; the server takes one job at
   a time and answers "busy" while it works, and the engine waits.

The engine checks that you agreed before sending anything, and records "MuScriptor" with the parts it writes.
