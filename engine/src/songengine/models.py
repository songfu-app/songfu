"""Which model does each step, under which licence, and the rule for choosing one.

A step's default is always a model whose licence allows commercial use. Any other model is used only when the
job names it, and one licensed for non-commercial use only when the job also says the person agreed to that
(`noncommercial_ok`). The rule is kept here, in the engine, so no app or script can skip it by accident. What was
used is written into the song.
"""

from __future__ import annotations

from typing import Any

from .jobs import JobError

# `commercial`: the licence allows commercial use (only those may be a default). `terms`: for a model that
# doesn't, what its licence means for the person, in a sentence the app shows before the model is first used.
MODELS: list[dict[str, Any]] = [
    {
        "step": "stems",
        "id": "htdemucs_6s",
        "name": "Demucs, six stems",
        "licence": "MIT",
        "commercial": True,
        "default": True,
        "needs": "demucs",
        "about": "Vocals, drums, bass, guitar, piano and the rest. About 7 seconds a song on a GB10, 90 on an Apple GPU.",
    },
    {
        "step": "stems",
        "id": "htdemucs",
        "name": "Demucs, four stems",
        "licence": "MIT",
        "commercial": True,
        "default": False,
        "needs": "demucs",
        "about": "Vocals, drums, bass and the rest. For songs where six stems split a guitar or piano badly.",
    },
    {
        "step": "beats",
        "id": "final0",
        "name": "Beat This",
        "licence": "MIT",
        "commercial": True,
        "default": True,
        "needs": "beat_this",
        "about": "Beats and bar lines from the whole mix, then the bar lines steadied.",
    },
    {
        "step": "chords",
        "id": "lv_chordia",
        "name": "lv-chordia",
        "licence": "MIT",
        "commercial": True,
        "default": True,
        "needs": "lv_chordia",
        "about": "Chords from the whole mix, drawn over the tab and the staff. A draft to check by ear: a chord "
        "chart you lay on the song takes their place.",
    },
    {
        "step": "notes",
        "id": "basic_pitch",
        "name": "Basic Pitch",
        "licence": "Apache-2.0",
        "commercial": True,
        "default": True,
        "needs": "basic_pitch",
        "about": "Notes from the bass, guitar and piano stems. About 13 seconds a song on a processor. Against hand-made "
        "charts it found about a third of the notes right.",
    },
    {
        # Code and checkpoint from its authors' Hugging Face Space (mimbres/YourMT3), whose licence is Apache-2.0,
        # as is the header of each of its model files and its checkpoint repository (mimbres/YourMT3, model). The
        # GitHub repository of that name holds only a README and a GPL-3.0 licence file from 2022, and no code.
        "step": "notes",
        "id": "yourmt3",
        "name": "YourMT3+",
        "licence": "Apache-2.0",
        "commercial": True,
        "default": False,
        "needs": "yourmt3",
        "about": "Notes from the bass, guitar and piano stems by a model trained on many instruments. Fetched the "
        "first time (about 560 MB). Against hand-made charts it found fewer notes right than Basic Pitch on bass and guitar.",
    },
    {
        "step": "notes",
        "id": "muscriptor",
        "name": "MuScriptor",
        "licence": "non-commercial",
        "commercial": False,
        "default": False,
        "needs": "muscriptor_server",
        "terms": "MuScriptor's licence allows personal, non-commercial use only. Its notes are for your own practice.",
        "about": "Notes from a MuScriptor server you run (its address is asked for). Against hand-made charts it found "
        "about twice as many notes right as Basic Pitch.",
    },
]


def for_step(step: str) -> list[dict[str, Any]]:
    return [m for m in MODELS if m["step"] == step]


def default(step: str) -> dict[str, Any]:
    return next(m for m in for_step(step) if m["default"])


def choose(step: str, wanted: Any = None, noncommercial_ok: Any = None) -> dict[str, Any]:
    """The model a job uses for `step`: the one it names, else the default.

    `noncommercial_ok` is the list of model ids the person agreed to use under a non-commercial licence."""
    if wanted in (None, ""):
        return default(step)
    found = next((m for m in for_step(step) if m["id"] == wanted), None)
    if found is None:
        have = ", ".join(m["id"] for m in for_step(step))
        raise JobError(f"There is no {step} model called {str(wanted)[:60]!r} in this engine. It has: {have}")
    agreed = noncommercial_ok if isinstance(noncommercial_ok, (list, tuple, set)) else []
    if not found["commercial"] and found["id"] not in agreed:
        raise JobError(
            f"{found['name']} is licensed for non-commercial use only ({found['licence']}). "
            "Choose it on the Models card in quickRS, which asks you to agree to that first."
        )
    return found


def used(model: dict[str, Any]) -> dict[str, Any]:
    """What a song records about a model that made part of it, beside the engine's own name and version."""
    return {"model": model["id"], "licence": model["licence"], "commercial_use": bool(model["commercial"])}
