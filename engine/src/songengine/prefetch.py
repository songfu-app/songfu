"""Fetch the model files for the installed parts ahead of the first song: `python -m songengine.prefetch models chords`.

`songengine setup` runs it after the packages are installed, so the first song doesn't wait on a download nobody
sees, and the engine works with no connection afterwards. Prints one JSON object per line: {"fraction", "message"},
and {"error"} with a non-zero exit when a file can't be fetched.

What each part needs fetched:

    models    Demucs's weights and Beat This's checkpoint, through PyTorch's hub (TORCH_HOME)
    chords    nothing: lv-chordia's models are inside its package
    notes     nothing: Basic Pitch's model is inside its package
    yourmt3   its code and checkpoint from its Hugging Face Space (yourmt3.fetch)
    online    nothing
"""

from __future__ import annotations

import json
import sys

from . import tools


def say(fraction: float | None, message: str) -> None:
    print(json.dumps({"fraction": fraction, "message": message}), flush=True)


def models() -> None:
    from beat_this.inference import load_model
    from demucs.pretrained import get_model

    from . import beats, separate

    say(0.1, f"Fetching the stem model ({separate.MODEL})")
    get_model(separate.MODEL)
    say(0.6, f"Fetching the beat model ({beats.MODEL})")
    load_model(beats.MODEL, "cpu")


def yourmt3() -> None:
    from . import yourmt3 as y

    say(0.7, "Fetching YourMT3+ (about 560 MB)")
    y.fetch()


STEPS = {"models": models, "yourmt3": yourmt3}


def main(argv: list[str] | None = None) -> int:
    tools.adopt_root()
    parts = [p for p in (argv if argv is not None else sys.argv[1:]) if p in STEPS]
    try:
        for part in parts:
            STEPS[part]()
    except Exception as e:  # noqa: BLE001 (whatever a model library raises: the person is told, and setup stops)
        print(json.dumps({"error": f"{type(e).__name__}: {e}"[:400]}), flush=True)
        return 1
    say(1.0, "The model files are in place")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
