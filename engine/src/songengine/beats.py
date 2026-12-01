"""Beats and bar lines: Beat This (MIT) on the whole mix, the bar lines steadied, written as a feedpak timeline.

`steady_bars` and `timeline` need no model: they work on the tracker's output. Phase 0 measured them on 91 charted
songs: bar lines right on 34, up from 28 with the tracker's own.
"""

from __future__ import annotations

import bisect
from collections import Counter
from pathlib import Path

METERS = (2, 3, 4, 6)
MODEL = "final0"


def _count(marks: list[bool], m: int, miss: float, ignore: float, jump: float) -> tuple[float, list[int]]:
    """Cheapest count of the beats in bars of m: (cost, position in the bar of every beat)."""
    n = len(marks)
    inf = float("inf")
    cost = [miss if (s == 0 and not marks[0]) else ignore if (s != 0 and marks[0]) else 0.0 for s in range(m)]
    back: list[list[int]] = []
    for i in range(1, n):
        best_prev = min(range(m), key=lambda s: cost[s])
        new, came = [inf] * m, [0] * m
        for s in range(m):
            step = cost[(s - 1) % m]  # counting on
            hop = cost[best_prev] + jump  # the count breaks here
            new[s], came[s] = (step, (s - 1) % m) if step <= hop else (hop, best_prev)
            new[s] += miss if (s == 0 and not marks[i]) else ignore if (s != 0 and marks[i]) else 0.0
        cost = new
        back.append(came)
    s = min(range(m), key=lambda k: cost[k])
    total, path = cost[s], [s]
    for came in reversed(back):
        s = came[s]
        path.append(s)
    path.reverse()
    return total, path


def steady_bars(
    beats: list[float],
    downbeats: list[float],
    *,
    miss: float = 1.0,
    ignore: float = 1.0,
    jump: float = 3.0,
    prefer_four: float = 0.8,
    meters: tuple[int, ...] = METERS,
) -> tuple[list[float], int]:
    """(bar-line times, beats in a bar). Every returned time is one of `beats`.

    For each candidate number of beats in a bar, the song is counted "1 2 3 4 1 2 3 4 ..." in the cheapest way:
    counting on is free, a bar line the tracker didn't mark costs `miss`, a mark the count ignores costs
    `ignore`, and breaking the count costs `jump`. Four in a bar gets a small head start, since a tracker that
    marks beats 1 and 3 looks like two in a bar.
    """
    if len(beats) < 8 or not downbeats:
        return list(downbeats), 0
    marks = [False] * len(beats)
    for d in downbeats:
        k = bisect.bisect_left(beats, d - 0.02)
        if k < len(beats) and abs(beats[k] - d) <= 0.05:
            marks[k] = True
    best: tuple[float, int, list[int]] | None = None
    for m in meters:
        total, path = _count(marks, m, miss, ignore, jump)
        total *= prefer_four if m == 4 else 1.0
        if best is None or total < best[0]:
            best = (total, m, path)
    _, m, path = best
    return [beats[i] for i, s in enumerate(path) if s == 0], m


def timeline(beats: list[float], downbeats: list[float]) -> dict:
    """A feedpak `song_timeline.json`: every beat, bars numbered at the downbeats, one time signature (the
    commonest count of beats in a bar) and a tempo wherever it moves by more than 3 percent."""
    down = sorted(downbeats)
    out_beats, bar, di = [], 0, 0
    per_bar: list[int] = []
    count = 0
    for t in beats:
        is_down = False
        while di < len(down) and down[di] <= t + 0.035:
            is_down = abs(down[di] - t) <= 0.035
            di += 1
        if is_down:
            if bar:
                per_bar.append(count)
            bar += 1
            count = 0
        count += 1
        out_beats.append({"time": round(t, 3), "measure": bar if is_down else -1})
    numerator = Counter(per_bar).most_common(1)[0][0] if per_bar else 4
    tempos, last = [], None
    idx = [i for i, b in enumerate(out_beats) if b["measure"] > 0] or [0]
    for a, b in zip(idx, idx[1:] + [len(beats) - 1]):
        if b - a < 2:
            continue
        bpm = 60.0 * (b - a) / (beats[b] - beats[a])
        if last is None or abs(bpm - last) / last > 0.03:
            tempos.append({"time": round(beats[a], 3), "bpm": round(bpm, 1)})
            last = bpm
    return {
        "version": 1,
        "tempos": tempos or [{"time": 0.0, "bpm": 120.0}],
        "time_signatures": [{"time": round(beats[0], 3) if beats else 0.0, "ts": [numerator, 4]}],
        "beats": out_beats,
        "sections": [],
    }


def pick_device(want: str | None = None) -> str:
    import torch

    if want:
        return want
    return "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"


def detect(audio_file: Path, device: str | None = None) -> tuple[list[float], list[float]]:
    """(beat times, bar-line times as the tracker marks them) for an audio file. Needs the `models` extra."""
    from beat_this.inference import File2Beats

    f2b = File2Beats(checkpoint_path=MODEL, device=pick_device(device), dbn=False)
    beats, downbeats = f2b(str(audio_file))
    return [float(x) for x in beats], [float(x) for x in downbeats]
