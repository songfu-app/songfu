import re
import threading
import time

from songengine.jobs import Job, JobError, JobStore, ended_words, log_line, step_words


def wait(job, timeout=10.0):
    end = time.time() + timeout
    while job.state in ("queued", "running") and time.time() < end:
        time.sleep(0.01)
    return job


def test_a_log_line_says_when_what_which_song_and_who():
    at = time.mktime((2026, 12, 1, 10, 42, 7, 0, 0, -1))
    job = Job(id="a", kind="import", params={}, owner="nates-mac", subject="A Song.mp3")
    assert log_line(job, "received", at) == '10:42:07  Add a song "A Song.mp3" for nates-mac: received'
    # this machine's own job, with no name known: neither is made up
    assert log_line(Job(id="b", kind="beats", params={}), "received", at) == "10:42:07  Find the beats: received"
    # a kind added later is named as it is
    assert log_line(Job(id="c", kind="transcribe", params={}), "received", at) == "10:42:07  Write the notes: received"
    assert log_line(Job(id="d", kind="mystery", params={}), "received", at).startswith("10:42:07  mystery: ")


def test_how_a_job_ended_says_how_long_it_worked_and_waited():
    job = Job(id="a", kind="import", params={}, created=100.0)
    job.started = 100.2
    assert ended_words(job, "done", "Done", 114.4) == "done in 14.2 s"
    assert ended_words(job, "failed", "no audio in it", 103.3) == "didn't work after 3.1 s: no audio in it"
    assert ended_words(job, "cancelled", "", 102.2) == "cancelled after 2.0 s"
    job.started = 130.0  # it waited its turn half a minute first
    assert ended_words(job, "done", "Done", 140.0) == "done in 10.0 s (after waiting 30 s)"
    never = Job(id="b", kind="import", params={}, created=100.0)
    assert ended_words(never, "cancelled", "", 105.0) == "cancelled before it started"


def test_each_step_of_a_job_is_logged_as_it_begins_and_timed_when_the_job_ends():
    lines = []
    store = JobStore(lines.append)

    def song(job):
        job.at("Reading the audio", 0.02)
        job.at("Separating the instruments", 0.05)
        job.at(progress=0.4)  # (how far along a step is isn't a line)
        job.at("Separating the instruments", 0.7)  # (nor is the same step said again)
        job.at("Finding the beats", 0.85)
        job.at("Finding the chords", 0.9)
        job.at(message="Added A Song")
        return {}

    job = wait(store.submit("import", song, owner="nates-mac", subject="A Song.mp3"))
    for _ in range(100):
        if len(lines) == 6:
            break
        time.sleep(0.01)
    said = [line.split(": ", 1)[1] for line in lines]
    assert said[:5] == ["received", "Reading the audio", "Separating the instruments", "Finding the beats", "Finding the chords"]
    assert all(re.match(r'\d\d:\d\d:\d\d  Add a song "A Song.mp3" for nates-mac: ', line) for line in lines)
    assert re.fullmatch(
        r"done in \d+\.\d s: reading the audio \d+\.\d s, separating the instruments \d+\.\d s, "
        r"finding the beats \d+\.\d s, finding the chords \d+\.\d s",
        said[5],
    )
    assert [name for name, _ in job.steps] == ["Reading the audio", "Separating the instruments", "Finding the beats", "Finding the chords"]


def test_step_times_run_to_the_next_step_and_a_step_come_back_to_is_counted_once():
    job = Job(id="a", kind="transcribe", params={}, created=100.0)
    job.started = 100.0
    job.steps = [("Reading the stems", 100.0), ("Writing the bass's notes", 100.5), ("Writing the parts", 110.5), ("Writing the bass's notes", 111.0)]
    assert step_words(job, 113.0) == "reading the stems 0.5 s, writing the bass's notes 12.0 s, writing the parts 0.5 s"
    assert ended_words(job, "done", "Done", 113.0).startswith("done in 13.0 s: reading the stems 0.5 s, ")
    # a job with one step, or none, ends as it always did; so does one that didn't work
    one = Job(id="b", kind="tags", params={}, created=100.0, started=100.0, steps=[("Reading the file's tags", 100.0)])
    assert ended_words(one, "done", "Done", 101.0) == "done in 1.0 s"
    assert ended_words(job, "failed", "no audio in it", 113.0) == "didn't work after 13.0 s: no audio in it"


def test_a_log_that_breaks_doesnt_stop_the_job():
    def broken(line):
        raise OSError("the terminal is gone")

    job = wait(JobStore(broken).submit("import", lambda job: job.at("Reading the audio") or {}))
    assert job.state == "done"


def test_the_store_logs_each_job_as_it_arrives_and_as_it_ends():
    lines = []
    store = JobStore(lines.append)
    gate = threading.Event()

    def slow(job):
        gate.wait(5)
        return {}

    def breaks(job):
        raise JobError("no audio in it")

    first = store.submit("import", slow, owner="nates-mac", subject="A Song.mp3")
    second = store.submit("beats", breaks, subject="B.feedpak")
    assert re.fullmatch(r'\d\d:\d\d:\d\d  Add a song "A Song.mp3" for nates-mac: received', lines[0])
    assert lines[1].endswith('Find the beats "B.feedpak": received, waiting behind 1 other job')
    gate.set()
    wait(first), wait(second)
    for _ in range(100):
        if len(lines) == 4:
            break
        time.sleep(0.01)
    assert re.search(r'Add a song "A Song.mp3" for nates-mac: done in \d+\.\d s$', lines[2])
    assert re.search(r'Find the beats "B.feedpak": didn\'t work after \d+\.\d s: no audio in it$', lines[3])


def test_a_log_that_breaks_does_not_stop_the_job():
    def broken(line):
        raise OSError("the terminal is gone")

    job = wait(JobStore(broken).submit("import", lambda j: {"ok": True}))
    assert job.state == "done" and job.result == {"ok": True}
