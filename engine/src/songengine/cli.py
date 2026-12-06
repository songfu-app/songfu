"""`songengine serve` runs the job service; the other commands run one job here and print its progress."""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

from . import __version__, pipeline, tools, version_line
from .jobs import JobStore


def _run(kind: str, fn) -> int:
    store = JobStore()
    job = store.submit(kind, fn)
    last = None
    while job.state in ("queued", "running"):
        now = (job.step, round(job.progress, 2))
        if now != last:
            print(f"  {int(job.progress * 100):3d}%  {job.step}", file=sys.stderr, flush=True)
            last = now
        time.sleep(0.2)
    pub = job.public()
    print(json.dumps(pub["result"] if job.state == "done" else {"state": job.state, "error": job.message}))
    return 0 if job.state == "done" else 1


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="songengine", description=__doc__)
    ap.add_argument("--version", action="version", version=version_line())
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("serve", help="run the job service on this machine")
    s.add_argument("--port", type=int, default=47616)
    s.add_argument("--lan", action="store_true", help="be a worker: answer other machines you pair with a code")
    s.add_argument("--unpair", nargs="?", const="*", metavar="NAME", help="forget a machine paired with this worker by its name (every one, with no name), then exit")
    s.add_argument("--paired", action="store_true", help="list the machines paired with this worker, then exit")
    i = sub.add_parser("import", help="make a song from an audio file")
    i.add_argument("source", type=Path)
    i.add_argument("out_dir", type=Path)
    i.add_argument("--no-stems", action="store_true")
    i.add_argument("--no-beats", action="store_true")
    i.add_argument("--no-chords", action="store_true")
    i.add_argument("--chords", action="store_true", help="fail if the chords can't be found (without it, a song is made without them when the chord model is missing)")
    i.add_argument("--device")
    c = sub.add_parser("chords", help="find the chords of a song that exists")
    c.add_argument("pack", type=Path)
    b = sub.add_parser("beats", help="find the beats of a song that exists")
    b.add_argument("pack", type=Path)
    b.add_argument("--device")
    u = sub.add_parser("beats-undo", help="put a song's own beats back")
    u.add_argument("pack", type=Path)
    t = sub.add_parser("tags", help="read an audio file's tags and cover into a song that exists")
    t.add_argument("pack", type=Path)
    t.add_argument("source", type=Path, help="the audio file whose tags to read")
    n = sub.add_parser("transcribe", help="write the notes of a song that has stems and beats")
    n.add_argument("pack", type=Path)
    n.add_argument("--model", help="the notes model: basic_pitch (the default), yourmt3 or muscriptor")
    n.add_argument("--agree", action="store_true", help="agree to the chosen model's non-commercial terms (MuScriptor)")
    n.add_argument("--muscriptor-url", help="the address of a MuScriptor server, for --model muscriptor")
    from . import setup

    setup.arguments(sub.add_parser("setup", help="install, repair or update this engine's parts in its own folder"))
    from . import service

    service.arguments(sub.add_parser("service", help="start this engine as a worker whenever this machine starts"))
    a = ap.parse_args(argv)

    if a.cmd == "setup":
        return setup.run(a)
    if a.cmd == "service":
        return service.run(a)
    # (an installed engine keeps its model files and a worker's pairing in its own folder)
    tools.adopt_root()
    steps = pipeline.Steps()
    if a.cmd == "serve":
        from .server import serve

        from .server import Engine
        from .worker import Worker

        if a.paired or a.unpair:
            # (the list only: a worker that is running keeps its work folder and takes the change up by itself)
            w = Worker(announce=lambda _m: None, keep_work=True)
            if a.paired:
                names = w.paired()
                print("\n".join(names) if names else "No machine is paired with this worker.")
            elif a.unpair == "*":
                w.unpair_all()
                print("Every paired machine is forgotten.")
            else:
                n = w.unpair(a.unpair)
                print(f"{a.unpair} is forgotten." if n else f"No paired machine is called {a.unpair}. Paired: {', '.join(w.paired()) or 'none'}")
                return 0 if n else 1
            return 0
        say = lambda line: print(line, flush=True)  # noqa: E731 (each job, as it arrives and as it ends)
        engine = Engine(worker=Worker(port=a.port), log=say) if a.lan else Engine(log=say)
        try:
            httpd = serve(a.port, engine, lan=a.lan)
        except OSError as e:
            print(f"songengine: port {a.port} on this machine is taken by another program ({e}). Try --port with another number, and set engine_url in quickRS's config.json to match.", file=sys.stderr)
            return 2
        if a.lan:
            print(f"{version_line()} is running as a worker on port {httpd.server_address[1]}. Leave this window open.", flush=True)
        else:
            print(f"{version_line()} on http://127.0.0.1:{httpd.server_address[1]} (this machine only)", flush=True)
        try:
            httpd.serve_forever()
        except KeyboardInterrupt:
            pass
        return 0
    if a.cmd == "import":
        opts = {"stems": not a.no_stems, "beats": not a.no_beats, "device": a.device}
        if a.no_chords or a.chords:
            opts["chords"] = not a.no_chords
        return _run("import", lambda j: pipeline.import_song(j, a.source.resolve(), a.out_dir.resolve(), opts, steps))
    if a.cmd == "beats":
        return _run("beats", lambda j: pipeline.find_beats(j, a.pack.resolve(), {"device": a.device}, steps))
    if a.cmd == "chords":
        return _run("chords", lambda j: pipeline.find_chords(j, a.pack.resolve(), {}, steps))
    if a.cmd == "transcribe":
        from . import transcribe

        opts = {"notes_model": a.model, "muscriptor_url": a.muscriptor_url, "noncommercial_ok": [a.model] if a.agree else []}
        return _run("transcribe", lambda j: transcribe.transcribe(j, a.pack.resolve(), opts, steps))
    if a.cmd == "tags":
        return _run("tags", lambda j: pipeline.read_tags_into(j, a.pack.resolve(), a.source.resolve()))
    return _run("beats_undo", lambda j: pipeline.restore_beats(j, a.pack.resolve()))


if __name__ == "__main__":
    raise SystemExit(main())
