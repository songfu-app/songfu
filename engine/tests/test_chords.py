import pytest

from songengine import chords


@pytest.mark.parametrize(
    "label, root, quality, bass",
    [
        ("C:maj", "C", "maj", None),
        ("C", "C", "maj", None),
        ("A:min7", "A", "m7", None),
        ("A:min", "A", "m", None),
        ("G:hdim7", "G", "m7b5", None),
        ("D:minmaj7", "D", "mmaj7", None),
        ("F:maj6", "F", "6", None),
        ("F:min6", "F", "m6", None),
        ("Bb:7", "Bb", "7", None),
        ("F#:dim7", "F#", "dim7", None),
        ("C:maj/3", "C", "maj", "E"),
        ("A:min7/b3", "A", "m7", "C"),
        ("C:maj/5", "C", "maj", "G"),
        ("G:7/b7", "G", "7", "F"),
        ("C:maj/1", "C", "maj", None),
        ("E:sus4(b7)", "E", "7sus4", None),
        ("E:maj(9)", "E", "maj9", None),
        ("E:min9", "E", "m9", None),
        ("Cb:maj", "B", "maj", None),
        ("C:wibble", "C", "wibble", None),
    ],
)
def test_a_harte_label_becomes_a_chord_the_app_can_draw(label, root, quality, bass):
    ev = chords.to_event(1.23456, label)
    assert ev["t"] == 1.235
    assert (ev["root"], ev["quality"], ev.get("bass")) == (root, quality, bass)


@pytest.mark.parametrize("label", ["N", "X", "", "H:maj", "C#x:maj"])
def test_no_chord_and_nonsense_are_no_chord(label):
    assert chords.to_event(2.0, label) == {"t": 2.0, "root": None}


def raw(*items):
    return [{"start_time": t, "end_time": t + 1.0, "chord": c} for t, c in items]


def test_a_chord_said_twice_in_a_row_is_one_event():
    ev = chords.events(raw((0.0, "N"), (1.0, "C:maj"), (2.0, "C:maj"), (3.0, "A:min"), (4.0, "C:maj")))
    assert [(e["t"], e["root"]) for e in ev] == [(0.0, None), (1.0, "C"), (3.0, "A"), (4.0, "C")]


def test_the_track_starts_at_the_songs_start():
    late = chords.events(raw((0.8, "C:maj"), (2.0, "G:7")))
    assert [(e["t"], e["root"]) for e in late] == [(0.0, None), (0.8, "C"), (2.0, "G")]
    quiet = chords.events(raw((0.3, "N"), (2.0, "G:7")))
    assert [(e["t"], e["root"]) for e in quiet] == [(0.0, None), (2.0, "G")]
    assert chords.events([]) == []


def test_events_are_put_in_time_order():
    ev = chords.events(raw((2.0, "G:7"), (0.0, "C:maj")))
    assert [e["root"] for e in ev] == ["C", "G"]


def test_the_harmony_file_says_it_came_from_the_audio():
    doc = chords.harmony(raw((0.0, "C:maj")))
    assert doc["version"] == 1 and doc["source"] == "audio"
    assert doc["events"] == [{"t": 0.0, "root": "C", "quality": "maj"}]
