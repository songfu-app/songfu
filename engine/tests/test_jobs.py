import re
import threading
import time

from songengine.jobs import Job, JobError, JobStore, ended_words, log_line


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
