"""YourMT3+ (Apache-2.0) as a notes model: `notes(audio, sr, stem)`, like Basic Pitch.

YourMT3+ is not published as a package. Its code and checkpoint are in its authors' Hugging Face Space
(`mimbres/YourMT3`), whose files are Apache-2.0 (the Space's licence, and the header of every model file). The
engine fetches the code (`model_helper.py`, `amt/src`) and the one checkpoint it uses, "YPTF.MoE+Multi (noPS)" (the
one the Space's demo uses, about 560 MB), at a pinned revision, into its own folder the first time the model is used:

    ~/.songengine/models/yourmt3-<revision>/      (or $SONGENGINE_HOME/models/...)

Nothing is sent: it is a download, like Demucs's weights. The Python packages the code needs are the `yourmt3`
extra (`uv sync --extra yourmt3`).

YourMT3+ names an instrument for every note (a General MIDI program). On a stem it often names the wrong one: on
the bass stems of three of Nate's songs it called most bass notes strings or guitar, so keeping only its bass notes
scored 0.01 to 0.23 against the charts (F-measure), and keeping all of them 0.10 to 0.35 (2026-12-03). So every
note it hears in a stem is kept, except drums and singing (a voice's bleed); the part's own range does the rest.
"""

from __future__ import annotations

import contextlib
import io
import sys
import threading
import types
from pathlib import Path
from typing import Any

import numpy as np

from .jobs import JobError

SPACE = "mimbres/YourMT3"
REVISION = "5e66c1ea173a8186e0d20432b841d3180cc015b5"  # the Space on 2025-01-31
CHECKPOINT = "mc13_256_g4_all_v7_mt3f_sqr_rms_moe_wf4_n8k2_silu_rope_rp_b36_nops"
CHECKPOINT_FILE = f"amt/logs/2024/{CHECKPOINT}/checkpoints/last.ckpt"
# The Space's own settings for that checkpoint (its app.py, "YPTF.MoE+Multi (noPS)").
ARGS = [
    f"{CHECKPOINT}@last.ckpt", "-p", "2024", "-tk", "mc13_full_plus_256", "-dec", "multi-t5", "-nl", "26",
    "-enc", "perceiver-tf", "-sqr", "1", "-ff", "moe", "-wf", "4", "-nmoe", "8", "-kmoe", "2", "-act", "silu",
    "-epe", "rope", "-rp", "1", "-ac", "spec", "-hop", "300", "-atc", "1", "-pr", "16",
]
# The Python packages its code imports, by the name they import as.
NEEDS = ("torch", "torchaudio", "transformers", "pytorch_lightning", "einops", "mido", "mir_eval", "sklearn", "huggingface_hub")

# What it names singing (its "Singing Voice" and "Singing Voice (chorus)"): left out, with drums.
VOICE = (100, 101)

_MODEL: Any = None
_LOCK = threading.Lock()


def installed() -> bool:
    import importlib.util

    return all(importlib.util.find_spec(m) is not None for m in NEEDS)


def folder() -> Path:
    from .worker import default_home

    return default_home() / "models" / f"yourmt3-{REVISION[:12]}"


def fetch(where: Path | None = None) -> Path:
    """The Space's code and the checkpoint, at the pinned revision, in `where` (fetched once; a fetch cut short is
    picked up where it stopped)."""
    where = where or folder()
    done = where / ".complete"
    if done.exists():
        return where
    try:
        from huggingface_hub import snapshot_download

        snapshot_download(
            repo_id=SPACE,
            repo_type="space",
            revision=REVISION,
            local_dir=str(where),
            allow_patterns=["model_helper.py", "amt/src/**", CHECKPOINT_FILE],
        )
    except Exception as e:  # (no network, or Hugging Face refused: the job says so)
        raise JobError(f"YourMT3+ couldn't be fetched from Hugging Face ({type(e).__name__}: {str(e)[:200]})") from e
    if not (where / CHECKPOINT_FILE).is_file():
        raise JobError("YourMT3+ was fetched without its checkpoint: try again")
    done.write_text(f"{SPACE} {REVISION}\n")
    return where


def kept(notes: list[Any]) -> list[tuple[float, float, int, float]]:
    """YourMT3+'s notes (with `is_drum`, `program`, `onset`, `offset`, `pitch`, `velocity`) -> the engine's notes,
    drums and singing left out. Its velocity is 1 when it was trained to leave loudness out."""
    out = []
    for n in notes:
        if n.is_drum or n.program in VOICE or n.offset <= n.onset:
            continue
        loud = n.velocity / 127.0 if n.velocity > 1 else 1.0
        out.append((float(n.onset), float(n.offset), int(n.pitch), float(loud)))
    return sorted(out)


def _load(device: str) -> Any:
    global _MODEL
    with _LOCK:
        if _MODEL is not None:
            return _MODEL
        root = fetch()
        for p in (str(root / "amt" / "src"), str(root)):
            if p not in sys.path:
                sys.path.insert(0, p)
        try:
            import wandb  # noqa: F401
        except ImportError:  # its model makes a logging table it never fills when not training: a stand-in will do
            sys.modules["wandb"] = types.SimpleNamespace(Table=lambda *a, **k: None)  # type: ignore[assignment]
        import torch

        # (it looks for its checkpoint under "amt/logs" from the folder it runs in, and prints as it loads: told the
        # fetched folder instead, without moving this process, and its printing kept out of the engine's log)
        with contextlib.redirect_stdout(io.StringIO()):
            from config.config import shared_cfg

            shared_cfg["WANDB"]["save_dir"] = str(root / "amt" / "logs")
            shared_cfg["WANDB"].pop("cache_dir", None)
            from model_helper import load_model_checkpoint

            model = load_model_checkpoint(args=list(ARGS), device="cpu")
        _MODEL = model.to(torch.device(device))
        return _MODEL


def pick_device() -> str:
    import torch

    return "cuda" if torch.cuda.is_available() else "cpu"  # (its decoder is not tested on Apple's GPU)


def notes(audio: np.ndarray, sr: int, stem: str) -> list[tuple[float, float, int, float]]:
    """YourMT3+ on mono audio: its notes, drums and singing left out (`stem` is not used: see above)."""
    import torch
    import torchaudio

    model = _load(pick_device())
    from utils.audio import slice_padded_array
    from utils.event2note import merge_zipped_note_events_and_ties_to_notes
    from utils.note2event import mix_notes

    msr = int(model.audio_cfg["sample_rate"])
    frames = int(model.audio_cfg["input_frames"])
    y = torch.from_numpy(np.ascontiguousarray(audio, dtype=np.float32))
    if sr != msr:
        y = torchaudio.functional.resample(y, sr, msr)
    segs = slice_padded_array(y.numpy()[None, :], frames, frames)
    segs = torch.from_numpy(segs.astype("float32")).to(model.device).unsqueeze(1)
    with torch.inference_mode(), contextlib.redirect_stdout(io.StringIO()):
        pred, _ = model.inference_file(bsz=8, audio_segments=segs)
        starts = [frames * i / msr for i in range(segs.shape[0])]
        per_channel = []
        for ch in range(model.task_manager.num_decoding_channels):
            zipped, _, _ = model.task_manager.detokenize_list_batches([p[:, ch, :] for p in pred], starts, return_events=True)
            found, _ = merge_zipped_note_events_and_ties_to_notes(zipped)
            per_channel.append(found)
    return kept(mix_notes(per_channel))
