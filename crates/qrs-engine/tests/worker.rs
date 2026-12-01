//! The worker client: which addresses it takes, pairing, and what it accepts back as a song. The exchange itself
//! is checked against a real worker by hand (the last test here), since the worker is the Python engine.

use std::io::{Read, Write};
use std::net::TcpListener;

use qrs_engine::worker::{self, Worker};
use qrs_engine::{Error, ImportOptions, State};

/// Serve one canned answer (status, content type, body) to every request, on a free port.
fn serve(status: u16, kind: &'static str, body: Vec<u8>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            // the whole request first (its head, then as much body as it says): answering sooner breaks the send
            let (mut buf, mut chunk) = (Vec::new(), [0u8; 8192]);
            let mut want = None;
            loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if want.is_none()
                    && let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    want = Some(i + 4 + len);
                }
                if want.is_some_and(|w| buf.len() >= w) {
                    break;
                }
            }
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(&body);
        }
    });
    base
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        z.start_file(*name, opts).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn a_worker_is_on_your_own_network_or_behind_https() {
    for ok in [
        "127.0.0.1:47616",
        "localhost",
        "192.168.1.20",
        "10.0.0.5:9000",
        "172.20.1.1",
        "169.254.3.4",
        "100.101.102.103",
        "spark",
        "spark.local:47616",
        "[::1]:47616",
    ] {
        assert!(worker::own_network(ok), "{ok}");
    }
    for far in [
        "example.org",
        "8.8.8.8",
        "172.32.0.1",
        "100.128.0.1",
        "192.169.1.1",
        "evil.example:47616",
        "",
    ] {
        assert!(!worker::own_network(far), "{far}");
    }
    // an address typed in Settings is made whole
    assert_eq!(worker::address("spark").unwrap(), "http://spark:47616");
    assert_eq!(
        worker::address(" 192.168.1.20:9000/ ").unwrap(),
        "http://192.168.1.20:9000"
    );
    assert_eq!(
        worker::address("https://engine.example.org").unwrap(),
        "https://engine.example.org"
    );
    // plain http to somewhere else would send the token in the clear: refused
    for bad in ["http://example.org", "example.org", "ftp://spark", ""] {
        assert!(matches!(worker::address(bad), Err(Error::NotLocal(_))), "{bad}");
    }
}

#[test]
fn pairing_keeps_the_token_or_says_why_not() {
    let base = serve(
        200,
        "application/json",
        br#"{"ok": true, "token": "abc123", "version": "0.1.0"}"#.to_vec(),
    );
    assert_eq!(worker::pair(&base, " 123456 ", "a Mac").unwrap(), "abc123");
    let base = serve(
        403,
        "application/json",
        br#"{"ok": false, "error": "That pairing code is wrong"}"#.to_vec(),
    );
    assert_eq!(
        worker::pair(&base, "000000", "a Mac"),
        Err(Error::Refused {
            status: 403,
            message: "That pairing code is wrong".into()
        })
    );
    let free = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    assert!(matches!(
        worker::pair(&free, "123456", "a Mac"),
        Err(Error::Offline(_))
    ));
}

#[test]
fn only_a_song_package_is_taken_back() {
    let dir = std::env::temp_dir().join(format!("qrs-worker-collect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let left = |d: &std::path::Path| -> Vec<String> {
        std::fs::read_dir(d)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    // a real pack: kept, under the name the worker gave (its file name only)
    let good = zip_of(&[("manifest.yaml", b"title: T\n"), ("stems/full.ogg", b"OggS")]);
    let w = Worker::at(&serve(200, "application/zip", good.clone()), "t").unwrap();
    let seen = std::cell::Cell::new(0u64);
    let got = w
        .collect("job", "../../Artist - Song.feedpak", &dir, &|n, _| seen.set(n))
        .unwrap();
    assert_eq!(got, dir.join("Artist - Song.feedpak"));
    assert_eq!(std::fs::read(&got).unwrap(), good);
    assert_eq!(seen.get(), good.len() as u64);
    // the same song again: the one that is there is left alone
    let again = w.collect("job", "Artist - Song.feedpak", &dir, &|_, _| {});
    assert!(matches!(again, Err(Error::Refused { status: 409, message }) if message.contains("already")));
    // a zip that points outside itself, one with no manifest, and bytes that are no zip: refused, nothing left
    for (bad, name) in [
        (
            zip_of(&[("manifest.yaml", b"x"), ("../../outside.txt", b"x")]),
            "A.feedpak",
        ),
        (zip_of(&[("stems/full.ogg", b"OggS")]), "B.feedpak"),
        (b"<html>busy</html>".to_vec(), "C.feedpak"),
    ] {
        let w = Worker::at(&serve(200, "application/zip", bad), "t").unwrap();
        assert!(
            matches!(w.collect("job", name, &dir, &|_, _| {}), Err(Error::Malformed(_))),
            "{name}"
        );
    }
    assert_eq!(left(&dir), ["Artist - Song.feedpak"]);
    assert!(!dir.parent().unwrap().join("outside.txt").exists());
    // a name that isn't a pack's gets a plain one
    let w = Worker::at(&serve(200, "application/zip", good), "t").unwrap();
    let got = w.collect("job", ".hidden", &dir, &|_, _| {}).unwrap();
    assert_eq!(
        got.file_name().unwrap().to_string_lossy(),
        "Song from the worker.feedpak"
    );
    // the worker says no
    let w = Worker::at(
        &serve(
            404,
            "application/json",
            br#"{"ok": false, "error": "that job has nothing to collect"}"#.to_vec(),
        ),
        "t",
    )
    .unwrap();
    assert!(matches!(
        w.collect("job", "D.feedpak", &dir, &|_, _| {}),
        Err(Error::Refused { status: 404, .. })
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A check by hand against a real worker (`songengine serve --lan` on another machine, or this one by its network
/// address): `QRS_WORKER_URL=http://spark:47616 QRS_WORKER_CODE=123456 QRS_ENGINE_AUDIO=/full/song.mp3 cargo test
/// -p qrs-engine real_worker -- --ignored --nocapture`. (`QRS_WORKER_TOKEN` in place of the code once paired.)
#[test]
#[ignore]
fn real_worker_pairs_takes_a_song_and_gives_it_back() {
    let url = std::env::var("QRS_WORKER_URL").expect("set QRS_WORKER_URL");
    let audio = std::path::PathBuf::from(std::env::var("QRS_ENGINE_AUDIO").expect("set QRS_ENGINE_AUDIO"));
    // without a token another machine is refused
    let stranger = Worker::at(&url, "not-a-token").unwrap();
    println!("unpaired: {:?}", stranger.health().err());
    let token = match std::env::var("QRS_WORKER_TOKEN") {
        Ok(t) => t,
        Err(_) => {
            let code = std::env::var("QRS_WORKER_CODE").expect("set QRS_WORKER_CODE or QRS_WORKER_TOKEN");
            assert!(worker::pair(&url, "000000", "a wrong guess").is_err() || code == "000000");
            worker::pair(&url, &code, "quickRS test").expect("pairing")
        }
    };
    let w = Worker::at(&url, &token).unwrap();
    let h = w.health().expect("health with the token");
    println!("worker {} installed {:?}", h.version, h.installed);
    let t = std::time::Instant::now();
    let upload = w.upload(&audio, &|_, _| {}).expect("upload");
    println!("uploaded in {:.1} s", t.elapsed().as_secs_f64());
    let mut job = w.import(&upload, &ImportOptions::default()).expect("start");
    let mut last = String::new();
    while !job.state.finished() {
        if job.step != last {
            println!("  {:3.0}%  {}", job.progress * 100.0, job.step);
            last = job.step.clone();
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        job = w.job(&job.id).expect("follow");
    }
    assert_eq!(job.state, State::Done, "{}", job.message);
    println!(
        "made in {:.1} s since the upload began",
        t.elapsed().as_secs_f64()
    );
    let out = std::env::temp_dir().join(format!("qrs-worker-real-{}", std::process::id()));
    let name = job.result["pack_name"].as_str().unwrap().to_string();
    let got = w.collect(&job.id, &name, &out, &|_, _| {}).expect("collect");
    println!(
        "collected {} ({} bytes), {:.1} s in all",
        got.file_name().unwrap().to_string_lossy(),
        std::fs::metadata(&got).unwrap().len(),
        t.elapsed().as_secs_f64()
    );
    // collected once: the worker has deleted it
    assert!(w.collect(&job.id, "again.feedpak", &out, &|_, _| {}).is_err());
    let _ = w.forget(&job.id);
    println!("token for another run: QRS_WORKER_TOKEN={token}");
    let _ = std::fs::remove_dir_all(&out);
}
