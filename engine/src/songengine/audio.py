"""Audio in and out: decoding with FFmpeg, Ogg Vorbis written in this process, and the library's preview clip."""

from __future__ import annotations

import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
import soundfile as sf

from . import tools
from .jobs import JobError

SR = 44100
PREVIEW_S = 30.0


def decode(path: Path) -> np.ndarray:
    """Any format FFmpeg reads -> float32 stereo at 44.1 kHz, shape (2, n)."""
    ffmpeg = tools.ffmpeg()
    if ffmpeg is None:
        raise JobError("FFmpeg isn't installed on this machine, and the engine needs it to read audio")
    run = subprocess.run(
        [ffmpeg, "-nostdin", "-v", "error", "-i", str(path), "-f", "f32le", "-ac", "2", "-ar", str(SR), "-"],
        capture_output=True,
    )
    if run.returncode != 0 or len(run.stdout) < 8 * SR // 2:
        why = run.stderr.decode(errors="replace").strip().splitlines()[-1:] or ["no audio in it"]
        raise JobError(f"{path.name} couldn't be read as audio ({why[0][:160]})")
    return np.frombuffer(run.stdout, dtype=np.float32).reshape(-1, 2).T.copy()


def write_ogg(path: Path, audio: np.ndarray, quality: float = 0.5) -> None:
    """float32 (2, n) -> Ogg Vorbis at the quality the feedpak spec suggests.

    Written in ten-second pieces: one very large write can overflow the encoder's stack.
    """
    frames = np.ascontiguousarray(audio.T, dtype=np.float32)
    with sf.SoundFile(path, "w", SR, frames.shape[1], format="OGG", subtype="VORBIS", compression_level=1.0 - quality) as f:
        for i in range(0, len(frames), SR * 10):
            f.write(frames[i : i + SR * 10])


def write_all(files: list[tuple[Path, np.ndarray]]) -> None:
    """Every file side by side: the encoder releases the interpreter lock, so threads use separate cores.

    Phase 0 measured one song's seven files at 28.2 s one at a time and 1.8 s this way.
    """
    if not files:
        return
    with ThreadPoolExecutor(len(files)) as ex:
        list(ex.map(lambda f: write_ogg(*f), files))


def preview_clip(mix: np.ndarray) -> np.ndarray:
    """A 30-second clip for the library's listen-before-you-open: the loudest 30 seconds between 15% and 70% of
    the way through, looked for every 5 seconds, faded in over one second and out over two. A shorter song is
    used whole."""
    n = mix.shape[1]
    length = int(PREVIEW_S * SR)
    if n <= length:
        clip = mix.copy()
    else:
        lo, hi = int(0.15 * n), max(int(0.15 * n), min(int(0.70 * n), n - length))
        starts = list(range(lo, hi + 1, 5 * SR)) or [lo]
        energy = np.concatenate([[0.0], np.cumsum((mix.astype(np.float64) ** 2).sum(axis=0))])
        start = max(starts, key=lambda s: energy[s + length] - energy[s])
        clip = mix[:, start : start + length].copy()
    fade_in, fade_out = min(SR, clip.shape[1] // 4), min(2 * SR, clip.shape[1] // 4)
    if fade_in:
        clip[:, :fade_in] *= np.linspace(0.0, 1.0, fade_in, dtype=np.float32)
    if fade_out:
        clip[:, -fade_out:] *= np.linspace(1.0, 0.0, fade_out, dtype=np.float32)
    return clip
