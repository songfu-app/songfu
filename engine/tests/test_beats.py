from songengine import beats


def grid(n=64, step=0.5):
    return [round(step * i, 3) for i in range(1, n + 1)]


def test_a_stretch_marked_twice_a_bar_does_not_halve_the_bars():
    b = grid()
    # the tracker marks beats 1 and 3 for the first four bars, then settles on beat 1
    marked = sorted(set(b[:16:2]) | set(b[16::4]))
    down, per_bar = beats.steady_bars(b, marked)
    assert per_bar == 4
    assert down == b[::4]


def test_marks_on_every_second_beat_throughout_are_two_in_a_bar():
    # nothing in the marks says four: the count follows what the tracker is sure of
    b = grid()
    down, per_bar = beats.steady_bars(b, b[::2])
    assert (per_bar, down) == (2, b[::2])


def test_a_stray_mark_does_not_shift_the_count():
    b = grid()
    marked = sorted(set(b[::4]) | {b[9]})
    down, per_bar = beats.steady_bars(b, marked)
    assert (per_bar, down) == (4, b[::4])


def test_three_in_a_bar_stays_three():
    b = grid(60)
    down, per_bar = beats.steady_bars(b, b[::3])
    assert (per_bar, down) == (3, b[::3])


def test_too_few_beats_are_left_alone():
    assert beats.steady_bars([0.5, 1.0], [0.5]) == ([0.5], 0)


def test_the_timeline_numbers_bars_and_names_the_tempo():
    b = grid(32)
    tl = beats.timeline(b, b[::4])
    assert tl["version"] == 1
    assert len(tl["beats"]) == 32
    assert [x["measure"] for x in tl["beats"][:5]] == [1, -1, -1, -1, 2]
    assert tl["time_signatures"][0]["ts"] == [4, 4]
    assert tl["tempos"][0]["bpm"] == 120.0
