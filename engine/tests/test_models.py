"""Which model does each step: the defaults' licences, the choice a job carries, and what the song records."""

from pathlib import Path

import pytest
import yaml

from songengine import models, pipeline
from songengine.jobs import JobError, JobStore

NONCOMMERCIAL = {
    "step": "stems",
    "id": "research_only",
    "name": "A research model",
    "licence": "CC BY-NC 4.0",
    "commercial": False,
    "default": False,
    "needs": "demucs",
    "about": "Stands in for a model whose licence forbids commercial use.",
    "terms": "For your own practice only: not for anything you sell or are paid for.",
}


def wait(job, timeout=20.0):
    import time

    end = time.time() + timeout
    while job.state in ("queued", "running") and time.time() < end:
        time.sleep(0.01)
    return job


def run(tmp_path, steps, options, name="Example Artist - A Song.mp3"):
    src = tmp_path / name
    src.write_bytes(b"stand-in")
    return wait(JobStore().submit("import", lambda j: pipeline.import_song(j, src, tmp_path / "songs", options, steps)))


def test_every_step_has_one_default_and_it_allows_commercial_use():
    steps = {m["step"] for m in models.MODELS}
    assert steps == {"stems", "beats", "chords", "notes"}
    for step in steps:
        defaults = [m for m in models.for_step(step) if m["default"]]
        assert len(defaults) == 1, step
        assert defaults[0]["commercial"] is True, f"the default for {step} must allow commercial use"
        assert models.choose(step) == defaults[0] == models.choose(step, "")
    # every model says its licence, and one that forbids commercial use says what that means
    for m in models.MODELS:
        assert m["licence"] and m["name"] and m["about"]
        assert m["commercial"] or m.get("terms"), m["id"]
    ids = [(m["step"], m["id"]) for m in models.MODELS]
    assert len(ids) == len(set(ids))


def test_a_job_can_name_a_model_and_an_unknown_one_is_refused():
    assert models.choose("stems", "htdemucs")["id"] == "htdemucs"
    with pytest.raises(JobError, match="no stems model called 'made_up'"):
        models.choose("stems", "made_up")
    # a beats model is not a stems model
    with pytest.raises(JobError):
        models.choose("stems", "final0")


def test_a_non_commercial_model_is_used_only_when_the_person_agreed(monkeypatch):
    monkeypatch.setattr(models, "MODELS", [*models.MODELS, NONCOMMERCIAL])
    with pytest.raises(JobError, match="non-commercial use only"):
        models.choose("stems", "research_only")
    # agreeing to another model is not agreeing to this one, and "true" is not a list of models
    for not_agreed in (["something_else"], True, "research_only", None):
        with pytest.raises(JobError):
            models.choose("stems", "research_only", not_agreed)
    assert models.choose("stems", "research_only", ["research_only"]) == NONCOMMERCIAL
    # it is never what a job with no choice gets
    assert models.choose("stems")["commercial"] is True


def test_the_song_records_which_models_made_it_and_their_licences(tmp_path, steps):
    job = run(tmp_path, steps, {"stem_model": "htdemucs"})
    assert job.state == "done", job.message
    man = yaml.safe_load((Path(job.result["pack"]) / "manifest.yaml").read_text())
    assert man["stem_separation"] == {"engine": "stand-in", "model": "htdemucs", "version": "0", "licence": "MIT", "commercial_use": True}
    assert man["beat_detection"] == {"engine": "beat_this", "model": "final0", "licence": "MIT", "commercial_use": True}
    assert job.result["stem_model"] == "htdemucs"


def test_with_no_choice_an_import_uses_only_commercially_usable_models(tmp_path, steps):
    job = run(tmp_path, steps, {})
    assert job.state == "done", job.message
    man = yaml.safe_load((Path(job.result["pack"]) / "manifest.yaml").read_text())
    assert man["stem_separation"]["model"] == "htdemucs_6s"
    assert man["stem_separation"]["commercial_use"] is True and man["beat_detection"]["commercial_use"] is True


def test_a_model_not_agreed_to_fails_the_job_before_any_work(tmp_path, steps, monkeypatch):
    monkeypatch.setattr(models, "MODELS", [*models.MODELS, NONCOMMERCIAL])
    called = []
    decode = steps.decode
    steps.decode = lambda path: called.append(path) or decode(path)
    job = run(tmp_path, steps, {"stem_model": "research_only"})
    assert job.state == "failed" and "non-commercial" in job.message
    assert called == [] and not (tmp_path / "songs").exists(), "nothing was read or written"
    # agreed to: used, and the song says under which licence
    job = run(tmp_path, steps, {"stem_model": "research_only", "noncommercial_ok": ["research_only"]})
    assert job.state == "done", job.message
    man = yaml.safe_load((Path(job.result["pack"]) / "manifest.yaml").read_text())
    assert (man["stem_separation"]["model"], man["stem_separation"]["licence"], man["stem_separation"]["commercial_use"]) == ("research_only", "CC BY-NC 4.0", False)


def test_a_model_left_out_of_a_job_is_not_checked(tmp_path, steps):
    # no stems wanted: a stems model the engine doesn't have is not this job's business
    job = run(tmp_path, steps, {"stems": False, "stem_model": "made_up"})
    assert job.state == "done", job.message
