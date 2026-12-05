"""Stand-ins for FFmpeg and the models, so every path of a job runs in a second with nothing installed."""

from __future__ import annotations

import time

import numpy as np
import pytest

from songengine import audio, pipeline


def tone(seconds: float = 4.0) -> np.ndarray:
    t = np.arange(int(seconds * audio.SR)) / audio.SR
    wave = (0.2 * np.sin(2 * np.pi * 220 * t)).astype(np.float32)
    return np.stack([wave, wave])


@pytest.fixture
def steps() -> pipeline.Steps:
    def decode(path):
        if path.suffix == ".txt":
            from songengine.jobs import JobError

            raise JobError(f"{path.name} couldn't be read as audio (stand-in)")
        return tone()

    def separate(mix, model, device, progress):
        for f in (0.25, 0.5, 0.75, 1.0):
            progress(f)
        half = (mix * 0.5).astype(np.float32)
        return {"bass": half, "drums": half}, {"engine": "stand-in", "model": model, "version": "0"}

    def detect(audio_file, device):
        beats = [round(0.5 * i, 3) for i in range(1, 33)]
        return beats, beats[::4]

    def detect_chords(audio_file):
        labels = ["N", "C:maj", "C:maj", "A:min7", "G:hdim7", "C:maj/3"]
        return [{"start_time": float(i), "end_time": float(i + 1), "chord": c} for i, c in enumerate(labels)]

    return pipeline.Steps(decode=decode, separate=separate, detect_beats=detect, detect_chords=detect_chords)


@pytest.fixture
def slow_steps(steps) -> pipeline.Steps:
    """The same, with a separation that takes a while and reports as it goes (for cancelling part-way)."""
    inner = steps.separate

    def separate(mix, model, device, progress):
        for i in range(40):
            time.sleep(0.05)
            progress(i / 40)
        return inner(mix, model, device, progress)

    steps.separate = separate
    return steps
