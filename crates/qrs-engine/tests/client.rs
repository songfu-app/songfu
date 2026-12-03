//! The client against a stand-in engine on this computer: it answers as `engine/` does (the shapes are copied
//! from its own tests' output), and records what it was asked.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use qrs_engine::{Client, Error, ImportOptions, State};

type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// Serve `answer(request line, body) -> (status, json)` on a free port. Returns the base address and the log.
fn serve(answer: impl Fn(&str, &str) -> (u16, String) + Send + 'static) -> (String, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            // the head, then as much body as it says
            let (head_end, len) = loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break (buf.len(), 0);
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    break (i + 4, len);
                }
            };
            while buf.len() < head_end + len {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            let line = String::from_utf8_lossy(&buf)
                .lines()
                .next()
                .unwrap_or("")
                .to_string();
            let body = String::from_utf8_lossy(&buf[head_end.min(buf.len())..]).into_owned();
            log.lock().unwrap().push((line.clone(), body.clone()));
            let (status, json) = answer(&line, &body);
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                json.len()
            );
        }
    });
    (base, seen)
}

fn job(state: &str, step: &str, progress: f32, message: &str, result: &str) -> String {
    format!(
        r#"{{"ok": true, "job": {{"id": "a1b2c3d4e5f6", "kind": "import", "state": "{state}", "step": "{step}", "progress": {progress}, "message": "{message}", "result": {result}, "created": 1.0, "finished": null}}}}"#
    )
}

#[test]
fn an_import_is_started_followed_and_collected() {
    let polls = Arc::new(Mutex::new(0));
    let n = polls.clone();
    let (base, seen) = serve(move |line, _| {
        if line.starts_with("POST /v1/jobs ") {
            (202, job("queued", "Waiting its turn", 0.0, "", "null"))
        } else if line.starts_with("GET /v1/jobs/a1b2c3d4e5f6") {
            let mut k = n.lock().unwrap();
            *k += 1;
            if *k == 1 {
                (
                    200,
                    job("running", "Separating the instruments", 0.42, "", "null"),
                )
            } else {
                (
                    200,
                    job(
                        "done",
                        "Done",
                        1.0,
                        "Added Artist - Song",
                        r#"{"pack": "/songs/Artist - Song.feedpak", "stems": ["bass", "drums"]}"#,
                    ),
                )
            }
        } else if line.starts_with("DELETE /v1/jobs/a1b2c3d4e5f6") {
            (200, r#"{"ok": true, "forgotten": true}"#.into())
        } else {
            (404, r#"{"ok": false, "error": "not found"}"#.into())
        }
    });
    let c = Client::at(&base).unwrap();
    let j = c
        .import(
            "/music/Artist - Song.mp3",
            "/songs",
            &ImportOptions {
                stem_model: Some("htdemucs".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!((j.state, j.id.as_str()), (State::Queued, "a1b2c3d4e5f6"));
    assert!(!j.state.finished() && j.pack().is_none());

    let j = c.job(&j.id).unwrap();
    assert_eq!(
        (j.state, j.step.as_str()),
        (State::Running, "Separating the instruments")
    );
    assert!((j.progress - 0.42).abs() < 1e-6);
    let j = c.job(&j.id).unwrap();
    assert!(j.state == State::Done && j.state.finished());
    assert_eq!(j.pack(), Some("/songs/Artist - Song.feedpak"));
    assert_eq!(j.message, "Added Artist - Song");
    c.forget(&j.id).unwrap();

    // what the engine was sent: the paths and the options, nothing else
    let seen = seen.lock().unwrap();
    let sent: serde_json::Value = serde_json::from_str(&seen[0].1).unwrap();
    assert_eq!(sent["kind"], "import");
    assert_eq!(sent["source"], "/music/Artist - Song.mp3");
    assert_eq!(sent["out_dir"], "/songs");
    assert_eq!(
        sent["options"],
        serde_json::json!({"stems": true, "beats": true, "stem_model": "htdemucs"})
    );
}

#[test]
fn beats_are_found_and_put_back_and_a_job_is_cancelled() {
    let (base, seen) = serve(|line, _| {
        if line.contains("/cancel") {
            (200, job("running", "Finding the beats", 0.2, "", "null"))
        } else {
            (202, job("queued", "Waiting its turn", 0.0, "", "null"))
        }
    });
    let c = Client::at(&base).unwrap();
    c.find_beats("/songs/A.feedpak").unwrap();
    c.restore_beats("/songs/A.feedpak").unwrap();
    assert_eq!(c.cancel("a1b2c3d4e5f6").unwrap().state, State::Running);
    let seen = seen.lock().unwrap();
    let kinds: Vec<String> = seen[..2]
        .iter()
        .map(|(_, b)| {
            serde_json::from_str::<serde_json::Value>(b).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(kinds, ["beats", "beats_undo"]);
    assert!(seen[2].0.starts_with("POST /v1/jobs/a1b2c3d4e5f6/cancel"));
}

#[test]
fn health_and_models_say_what_is_installed_and_under_which_licence() {
    let (base, _) = serve(|line, _| {
        if line.starts_with("GET /v1/health") {
            (
                200,
                r#"{"ok": true, "name": "songengine", "version": "0.1.0", "models": {"demucs": true, "beat_this": false, "yourmt3": false}, "busy": true}"#.into(),
            )
        } else {
            (
                200,
                r#"{"ok": true, "models": [{"step": "stems", "id": "htdemucs_6s", "name": "Demucs, six stems", "licence": "MIT", "commercial": true, "default": true, "needs": "demucs", "about": "six", "installed": true}]}"#
                    .into(),
            )
        }
    });
    let c = Client::at(&base).unwrap();
    let h = c.health().unwrap();
    assert_eq!(h.version, "0.1.0");
    assert_eq!(
        (h.installed, h.missing, h.busy),
        // (YourMT3+ left out is not missing: it is installed when it is chosen)
        (vec!["demucs".to_string()], vec!["beat_this".to_string()], true)
    );
    assert_eq!(
        qrs_engine::model_names(&["beat_this".into(), "yourmt3".into()]),
        "Beat This, YourMT3+"
    );
    let m = c.models().unwrap();
    assert_eq!(m.len(), 1);
    assert!(m[0].commercial && m[0].default && m[0].installed && m[0].licence == "MIT");
}

#[test]
fn what_goes_wrong_is_told_apart() {
    // the engine says no, in its own words
    let (base, _) = serve(|_, _| {
        (
            400,
            r#"{"ok": false, "error": "a.mp3 isn't a file on this machine"}"#.into(),
        )
    });
    let c = Client::at(&base).unwrap();
    assert_eq!(
        c.import("/a.mp3", "/songs", &ImportOptions::default()),
        Err(Error::Refused {
            status: 400,
            message: "a.mp3 isn't a file on this machine".into()
        })
    );
    // another program's own JSON at that address isn't the engine
    let (base, _) = serve(|_, _| (200, r#"{"ok": true, "version": "9"}"#.into()));
    assert!(
        matches!(Client::at(&base).unwrap().health(), Err(Error::Malformed(m)) if m.contains("another program"))
    );
    // nor is a web page
    let (base, _) = serve(|_, _| (200, "<html>hello</html>".into()));
    assert!(matches!(
        Client::at(&base).unwrap().health(),
        Err(Error::Malformed(_))
    ));
    // nothing answers
    let free = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    let e = Client::at(&free).unwrap().health().unwrap_err();
    assert!(matches!(e, Error::Offline(_)), "{e:?}");
    assert!(e.to_string().starts_with("the song engine isn't answering"));
    // a job's paths mean nothing to another machine: only this computer's own engine is taken
    for far in [
        "https://example.org",
        "http://192.168.1.20:47616",
        "http://127.0.0.1.evil.example",
    ] {
        assert!(matches!(Client::at(far), Err(Error::NotLocal(_))), "{far}");
    }
    assert_eq!(Client::local().base(), "http://127.0.0.1:47616");
}

/// A check by hand against a real engine on its usual address (`uv run --extra models songengine serve` in
/// `engine/`): `QRS_ENGINE_AUDIO=/full/song.mp3 QRS_ENGINE_PACK=/full/Song.feedpak cargo test -p qrs-engine
/// real_engine -- --ignored --nocapture`. The audio is imported into a scratch folder that is then removed; the
/// pack named has its beats found and then put back.
#[test]
#[ignore]
fn real_engine_imports_a_song_and_finds_and_restores_beats() {
    fn follow(c: &Client, mut job: qrs_engine::Job) -> qrs_engine::Job {
        let mut last = String::new();
        while !job.state.finished() {
            if job.step != last {
                println!("  {:3.0}%  {}", job.progress * 100.0, job.step);
                last = job.step.clone();
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
            job = c.job(&job.id).unwrap();
        }
        println!("  {:?}: {}", job.state, job.message);
        let _ = c.forget(&job.id);
        job
    }
    let c = Client::local();
    let h = c.health().expect("start the engine first");
    println!(
        "engine {} installed {:?} missing {:?}",
        h.version, h.installed, h.missing
    );
    assert!(h.missing.is_empty(), "the engine needs its models for this check");
    if let Ok(audio) = std::env::var("QRS_ENGINE_AUDIO") {
        let out = std::env::temp_dir().join(format!("qrs-engine-real-{}", std::process::id()));
        let t = std::time::Instant::now();
        let job = follow(
            &c,
            c.import(&audio, &out.to_string_lossy(), &ImportOptions::default())
                .unwrap(),
        );
        assert_eq!(job.state, State::Done, "{}", job.message);
        let pack = std::path::PathBuf::from(job.pack().unwrap());
        println!(
            "import took {:.1} s: {}",
            t.elapsed().as_secs_f64(),
            pack.display()
        );
        assert!(pack.join("manifest.yaml").is_file() && pack.join("song_timeline.json").is_file());
        assert!(pack.join("stems/bass.ogg").is_file());
        // the same file again is refused, in words
        let again = follow(
            &c,
            c.import(&audio, &out.to_string_lossy(), &ImportOptions::default())
                .unwrap(),
        );
        assert!(again.state == State::Failed && again.message.contains("already"));
        let _ = std::fs::remove_dir_all(&out);
    }
    if let Ok(pack) = std::env::var("QRS_ENGINE_PACK") {
        let job = follow(&c, c.find_beats(&pack).unwrap());
        assert_eq!(job.state, State::Done, "{}", job.message);
        println!("beats: {}", job.result);
        let back = follow(&c, c.restore_beats(&pack).unwrap());
        assert_eq!(back.state, State::Done, "{}", back.message);
    }
}

#[test]
fn a_search_gives_results_and_a_pick_is_downloaded_as_a_job() {
    let (base, seen) = serve(|line, _body| {
        if line.starts_with("POST /v1/search") {
            (
                200,
                r#"{"ok": true, "results": [
                    {"site": "youtube", "id": "abc", "title": "A Song", "channel": "Someone", "duration": 201.0, "url": "https://www.youtube.com/watch?v=abc"},
                    {"site": "youtube", "title": "No Length", "duration": null, "url": "https://youtu.be/zzz"}]}"#
                    .into(),
            )
        } else if line.starts_with("POST /v1/jobs") {
            (
                202,
                r#"{"ok": true, "job": {"id": "d1", "kind": "download", "state": "queued", "step": "Waiting its turn", "progress": 0.0, "message": "", "result": null}}"#.into(),
            )
        } else {
            (
                400,
                r#"{"ok": false, "error": "YouTube didn't answer the search (timed out)"}"#.into(),
            )
        }
    });
    let c = Client::at(&base).unwrap();
    let hits = c.search("a song", "youtube", 5).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(
        (hits[0].title.as_str(), hits[0].channel.as_str(), hits[0].duration),
        ("A Song", "Someone", Some(201.0))
    );
    assert_eq!((hits[1].channel.as_str(), hits[1].duration), ("", None));
    let j = c.download(&hits[0].url, "/data/online").unwrap();
    assert_eq!(j.kind, "download");
    let seen = seen.lock().unwrap();
    let asked: serde_json::Value = serde_json::from_str(&seen[0].1).unwrap();
    assert_eq!(
        asked,
        serde_json::json!({"query": "a song", "site": "youtube", "limit": 5})
    );
    let job: serde_json::Value = serde_json::from_str(&seen[1].1).unwrap();
    assert_eq!(
        job,
        serde_json::json!({"kind": "download", "url": "https://www.youtube.com/watch?v=abc", "out_dir": "/data/online"})
    );
}

#[test]
fn an_import_of_a_download_carries_what_the_page_called_it() {
    let o = ImportOptions {
        lookup: Some(("A Song".into(), String::new())),
        source_url: Some("https://youtu.be/abc".into()),
        ..Default::default()
    };
    assert_eq!(
        o.to_json(),
        serde_json::json!({"stems": true, "beats": true, "lookup": {"title": "A Song"}, "source_url": "https://youtu.be/abc"})
    );
    // nothing found: nothing sent
    let o = ImportOptions {
        lookup: Some((String::new(), " ".into())),
        ..Default::default()
    };
    assert_eq!(o.to_json(), serde_json::json!({"stems": true, "beats": true}));
}
