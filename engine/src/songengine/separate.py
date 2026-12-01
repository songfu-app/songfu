"""Stems with Demucs (MIT code; the htdemucs weights are MIT). Needs the `models` extra."""

from __future__ import annotations

import threading
import types
from typing import Callable

import numpy as np

MODEL = "htdemucs_6s"
_patch = threading.Lock()


def separate(
    mix: np.ndarray,
    model_name: str = MODEL,
    device: str | None = None,
    progress: Callable[[float], None] | None = None,
) -> tuple[dict[str, np.ndarray], dict[str, str]]:
    """float32 (2, n) at 44.1 kHz -> ({stem name: float32 (2, n)}, what did it).

    The song is separated in one pass, exactly as Phase 0 measured it. `progress` is called with 0..1 as Demucs
    works through its own pieces of the song, which is also where a cancel is noticed: it raises from inside the
    pass and stops it.
    """
    import demucs.apply as dapply
    import torch
    from demucs import __version__ as demucs_version
    from demucs.pretrained import get_model

    from .beats import pick_device

    device = pick_device(device)
    model = get_model(model_name)
    model.eval()
    wav = torch.from_numpy(mix)
    ref = wav.mean(0)
    norm = (wav - ref.mean()) / (ref.std() + 1e-8)

    # Demucs reports its pieces through tqdm and has no other hook in 4.0.1: its progress bar is stood in for by
    # one that calls `progress`. A bag of models makes one pass each; the fraction never goes backwards.
    seen = [0.0]

    def bar(pieces, **_):
        pieces = list(pieces)
        for i, piece in enumerate(pieces):
            yield piece
            seen[0] = max(seen[0], (i + 1) / max(1, len(pieces)))
            if progress:
                progress(seen[0])

    with _patch:
        real = dapply.tqdm
        dapply.tqdm = types.SimpleNamespace(tqdm=bar)
        try:
            with torch.no_grad():
                out = dapply.apply_model(model, norm[None], device=device, shifts=0, split=True, overlap=0.25, progress=True)[0]
        finally:
            dapply.tqdm = real
    out = out * (ref.std() + 1e-8) + ref.mean()
    stems = {name: out[i].cpu().numpy() for i, name in enumerate(model.sources)}
    return stems, {"engine": "demucs", "model": model_name, "version": demucs_version}
