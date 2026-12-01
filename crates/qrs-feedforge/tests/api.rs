//! The client and the sync against a stand-in server on this computer. Nothing here touches feedforge.org.
//! The fixtures are FeedForge's real answers of 2026-12-01 with every name, identifier, time and link replaced.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use qrs_feedforge::client::SongsQuery;
use qrs_feedforge::{Catalog, Client, Clock, Error, Pace, Progress, Sort, sync};

const KEY: &str = "ffp_test_key_not_real";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

#[derive(Debug, Clone)]
struct Req {
    method: String,
    /// Path and query.
    target: String,
    headers: HashMap<String, String>,
}

impl Req {
    fn query(&self, key: &str) -> Option<String> {
        let q = self.target.split_once('?')?.1;
        q.split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.to_string())
    }
}

struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: String,
    kind: &'static str,
}

fn json(status: u16, body: impl Into<String>) -> Reply {
    Reply {
        status,
        headers: vec![],
        body: body.into(),
        kind: "application/json",
    }
}

struct Server {
    base: String,
    log: Arc<Mutex<Vec<Req>>>,
}

impl Server {
    fn seen(&self) -> Vec<Req> {
        self.log.lock().unwrap().clone()
    }
    fn client(&self) -> Client {
        Client::with_base(&self.base, KEY).unwrap()
    }
}

/// A server answering every request with `handler` (given the request and how many came before it).
fn serve(handler: impl Fn(&Req, usize) -> Reply + Send + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = log.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                continue;
            }
            let mut parts = line.split_whitespace();
            let (method, target) = (
                parts.next().unwrap_or("").to_string(),
                parts.next().unwrap_or("").to_string(),
            );
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                }
            }
            let req = Req {
                method,
                target,
                headers,
            };
            let n = seen.lock().unwrap().len();
            let r = handler(&req, n);
            seen.lock().unwrap().push(req);
            let mut head = format!(
                "HTTP/1.1 {} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                r.status,
                r.kind,
                r.body.len()
            );
            for (k, v) in &r.headers {
                head += &format!("{k}: {v}\r\n");
            }
            let _ = stream.write_all(format!("{head}\r\n{}", r.body).as_bytes());
        }
    });
    Server { base, log }
}

/// A clock that only writes down what it was asked to wait.
struct FakeClock {
    slept: RefCell<Vec<Duration>>,
    day: RefCell<String>,
}

impl FakeClock {
    fn new() -> FakeClock {
        FakeClock {
            slept: RefCell::new(vec![]),
            day: RefCell::new("2026-12-01".into()),
        }
    }
}

impl Clock for FakeClock {
    fn sleep(&self, d: Duration) {
        self.slept.borrow_mut().push(d);
    }
    fn today(&self) -> String {
        self.day.borrow().clone()
    }
    fn now(&self) -> String {
        format!("{}T12:00:00.000Z", self.day.borrow())
    }
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qrs-ff-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("feedforge.json")
}

fn songs_json(ids: std::ops::Range<usize>, next: Option<&str>) -> String {
    let items: Vec<String> = ids
        .map(|i| {
            format!(
                r#"{{"id":"s{i}","title":"Title {i}","artist":"Artist {}","updatedAt":"2026-01-01T00:{:02}:{:02}.000Z"}}"#,
                i % 3,
                i / 60,
                i % 60
            )
        })
        .collect();
    let page = match next {
        Some(c) => format!(r#"{{"limit":50,"nextCursor":"{c}","hasMore":true}}"#),
        None => r#"{"limit":50,"nextCursor":null,"hasMore":false}"#.to_string(),
    };
    format!(
        r#"{{"ok":true,"data":[{}],"pagination":{page}}}"#,
        items.join(",")
    )
}

/// Five pages of ten songs: cursors "p2".."p5".
fn five_pages(req: &Req) -> Reply {
    let page: usize = req.query("cursor").map(|c| c[1..].parse().unwrap()).unwrap_or(1);
    let next = (page < 5).then(|| format!("p{}", page + 1));
    let mut r = json(200, songs_json((page - 1) * 10..page * 10, next.as_deref()));
    if page == 1 {
        r.headers.push(("ETag", "W/\"first\"".into()));
    }
    r
}

#[test]
fn the_account_check_reads_the_account_and_sends_the_key_and_an_honest_name() {
    let s = serve(|_, _| json(200, fixture("me.json")));
    let me = s.client().me().unwrap();
    assert!(me.username.starts_with("example-username"), "{me:?}");
    assert_eq!(me.expires_at, "2026-01-01T00:00:00.000Z");
    assert!(me.scopes.contains(&"catalog:read".to_string()));
    let req = &s.seen()[0];
    assert_eq!((req.method.as_str(), req.target.as_str()), ("GET", "/api/v1/me"));
    assert_eq!(req.headers["authorization"], format!("Bearer {KEY}"));
    assert!(req.headers["user-agent"].starts_with("quickRS-feedforge/"));
}

#[test]
fn a_rejected_key_a_slow_down_and_the_firewall_are_told_apart() {
    let s = serve(|_, _| json(401, fixture("401.json")));
    assert_eq!(
        s.client().me(),
        Err(Error::KeyRejected(
            "A valid FeedForge app token is required.".into()
        ))
    );

    let s = serve(|_, _| Reply {
        headers: vec![("Retry-After", "7".into())],
        ..json(429, r#"{"ok":false,"error":"slow"}"#)
    });
    assert_eq!(
        s.client().me(),
        Err(Error::RateLimited {
            wait: Some(Duration::from_secs(7))
        })
    );

    let s = serve(|_, _| Reply {
        status: 403,
        headers: vec![],
        body: "<html>Just a moment...</html>".into(),
        kind: "text/html",
    });
    assert_eq!(s.client().me(), Err(Error::Blocked));

    // nothing listening: offline, not a panic
    let dead = Client::with_base("http://127.0.0.1:9", KEY).unwrap();
    assert!(matches!(dead.me(), Err(Error::Offline(_))));
}

#[test]
fn a_catalog_page_and_the_removals_feed_read_from_the_real_shapes() {
    let s = serve(|req, _| {
        if req.target.starts_with("/api/v1/deletions") {
            if req.query("deletedAfter").is_none() {
                return json(400, fixture("400-deletions.json"));
            }
            return json(200, fixture("deletions-page.json"));
        }
        Reply {
            headers: vec![("ETag", "W/\"abc\"".into())],
            ..json(200, fixture("songs-page.json"))
        }
    });
    let c = s.client();
    let page = c.songs(&SongsQuery::default()).unwrap().unwrap();
    assert_eq!(page.songs.len(), 2);
    assert_eq!(page.songs[0].file_size_bytes, Some(12_345_678));
    assert_eq!(page.songs[0].tuning, "Drop C Tuning");
    assert!(page.songs[0].parts.contains(&"lead".to_string()));
    assert_eq!(page.next.as_deref(), Some("CURSOR_EXAMPLE"));
    assert_eq!(page.etag.as_deref(), Some("W/\"abc\""));
    let gone = c.deletions("2026-01-01T00:00:00.000Z", None).unwrap();
    assert_eq!(gone.removed.len(), 2);
    assert_eq!(gone.next, None);
    let seen = s.seen();
    assert_eq!(seen[0].target, "/api/v1/songs?sort=newest&limit=50");
    assert_eq!(
        seen[1].query("deletedAfter").as_deref(),
        Some("2026-01-01T00%3A00%3A00.000Z")
    );
}

#[test]
fn an_unchanged_catalog_is_a_304_and_costs_nothing_to_read() {
    let s = serve(|req, _| match req.headers.get("if-none-match") {
        Some(e) if e == "W/\"abc\"" => json(304, ""),
        _ => json(200, fixture("songs-page.json")),
    });
    let q = SongsQuery {
        etag: Some("W/\"abc\""),
        ..SongsQuery::default()
    };
    assert_eq!(s.client().songs(&q).unwrap(), None);
}

#[test]
fn a_download_link_is_asked_by_post_and_a_gone_song_says_so() {
    let s = serve(|req, _| {
        if req.target.contains("/missing/") {
            json(404, r#"{"ok":false,"error":"Song not found."}"#)
        } else {
            json(200, fixture("download.json"))
        }
    });
    let c = s.client();
    assert_eq!(c.download_link("abc").unwrap(), "https://example.invalid/url");
    assert_eq!(c.download_link("missing"), Err(Error::Gone));
    let seen = s.seen();
    assert_eq!(
        (seen[0].method.as_str(), seen[0].target.as_str()),
        ("POST", "/api/v1/songs/abc/download")
    );

    // a link that isn't https is refused, not followed
    let s = serve(|_, _| json(200, r#"{"ok":true,"url":"http://example.invalid/x.feedpak"}"#));
    assert!(matches!(
        s.client().download_link("abc"),
        Err(Error::Malformed(_))
    ));
}

#[test]
fn a_walk_cut_off_after_two_pages_carries_on_and_asks_for_each_page_once() {
    let s = serve(|req, _| five_pages(req));
    let (c, path, clock) = (s.client(), temp("walk"), FakeClock::new());
    let mut cat = Catalog::load(&path);

    // the day's budget runs out after two requests
    let out = sync(
        &c,
        &mut cat,
        &path,
        &clock,
        Pace {
            daily_budget: 2,
            ..Pace::default()
        },
        &mut |_| {},
    )
    .unwrap();
    assert!(!out.finished);
    assert_eq!((out.requests, cat.songs.len()), (2, 20));

    // "the app is started again" the next day: the file on disk is all it has
    *clock.day.borrow_mut() = "2026-12-02".into();
    let mut cat = Catalog::load(&path);
    assert_eq!(cat.sync.walk_cursor.as_deref(), Some("p3"));
    let mut shown = vec![];
    let out = sync(&c, &mut cat, &path, &clock, Pace::default(), &mut |p| {
        shown.push(p)
    })
    .unwrap();
    assert!(out.finished && cat.sync.walk_done);
    assert_eq!(cat.songs.len(), 50);
    assert_eq!(shown.last(), Some(&Progress::Songs(50)));

    let pages: Vec<String> = s
        .seen()
        .iter()
        .map(|r| r.query("cursor").unwrap_or_else(|| "p1".into()))
        .collect();
    assert_eq!(pages, ["p1", "p2", "p3", "p4", "p5"]);
    assert_eq!(Catalog::load(&path).songs.len(), 50);
    assert_eq!(cat.sync.etag.as_deref(), Some("W/\"first\""));
}

#[test]
fn the_walk_keeps_its_pace() {
    let s = serve(|req, _| five_pages(req));
    let (path, clock) = (temp("pace"), FakeClock::new());
    let mut cat = Catalog::default();
    sync(&s.client(), &mut cat, &path, &clock, Pace::default(), &mut |_| {}).unwrap();
    // a gap after each of the first four pages, none after the last
    assert_eq!(*clock.slept.borrow(), vec![Duration::from_millis(1500); 4]);
}

#[test]
fn a_later_sync_asks_only_for_changes_and_removals() {
    let s = serve(|req, _| {
        if req.target.starts_with("/api/v1/deletions") {
            return json(
                200,
                r#"{"ok":true,"data":[{"songId":"s3","deletedAt":"2026-06-01T00:00:00.000Z"},{"songId":"never-had","deletedAt":"2026-06-01T00:00:00.000Z"}],"pagination":{"limit":50,"hasMore":false,"nextCursor":null}}"#,
            );
        }
        if req.query("updatedAfter").is_some() {
            return json(
                200,
                r#"{"ok":true,"data":[{"id":"s1","title":"Title 1, corrected","artist":"Artist 1","updatedAt":"2026-07-01T00:00:00.000Z"},{"id":"new","title":"Brand new","artist":"Someone","updatedAt":"2026-07-02T00:00:00.000Z"}],"pagination":{"limit":50,"hasMore":false,"nextCursor":null}}"#,
            );
        }
        five_pages(req)
    });
    let (c, path, clock) = (s.client(), temp("delta"), FakeClock::new());
    let mut cat = Catalog::default();
    sync(&c, &mut cat, &path, &clock, Pace::default(), &mut |_| {}).unwrap();
    let before = s.seen().len();
    let watermark = cat.sync.watermark.clone();

    let out = sync(&c, &mut cat, &path, &clock, Pace::default(), &mut |_| {}).unwrap();
    assert_eq!((out.added_or_changed, out.removed, out.finished), (2, 1, true));
    assert_eq!(cat.songs["s1"].title, "Title 1, corrected");
    assert!(cat.songs.contains_key("new") && !cat.songs.contains_key("s3"));
    assert_eq!(cat.songs.len(), 50);
    assert_eq!(cat.sync.watermark, "2026-07-02T00:00:00.000Z");

    let later = &s.seen()[before..];
    assert_eq!(later.len(), 2, "one request for changes and one for removals");
    assert_eq!(
        later[0].query("updatedAfter").map(|v| v.replace("%3A", ":")),
        Some(watermark)
    );
    assert_eq!(
        later[0].headers.get("if-none-match").map(String::as_str),
        Some("W/\"first\"")
    );
    assert_eq!(
        later[1].query("deletedAfter").as_deref(),
        Some("2026-12-01T12%3A00%3A00.000Z")
    );
    assert_eq!(cat.search("corrected", Sort::Title).len(), 1);
}

#[test]
fn told_to_slow_down_the_sync_waits_as_long_as_asked_and_says_so() {
    let s = serve(|req, n| {
        if n == 0 {
            return Reply {
                headers: vec![("Retry-After", "3".into())],
                ..json(429, r#"{"ok":false,"error":"slow"}"#)
            };
        }
        five_pages(req)
    });
    let (path, clock) = (temp("429"), FakeClock::new());
    let (mut cat, mut shown) = (Catalog::default(), vec![]);
    let out = sync(&s.client(), &mut cat, &path, &clock, Pace::default(), &mut |p| {
        shown.push(p)
    })
    .unwrap();
    assert!(out.finished);
    assert_eq!(cat.songs.len(), 50);
    assert_eq!(shown[0], Progress::Paused(Duration::from_secs(3)));
    assert_eq!(clock.slept.borrow()[0], Duration::from_secs(3));

    // told twice in a row, it stops and keeps what it has
    let s = serve(|_, _| Reply {
        headers: vec![("Retry-After", "2".into())],
        ..json(429, r#"{"ok":false,"error":"slow"}"#)
    });
    let mut cat = Catalog::default();
    let r = sync(
        &s.client(),
        &mut cat,
        &temp("429b"),
        &FakeClock::new(),
        Pace::default(),
        &mut |_| {},
    );
    assert_eq!(
        r,
        Err(Error::RateLimited {
            wait: Some(Duration::from_secs(2))
        })
    );
    assert_eq!(s.seen().len(), 2);
}

#[test]
fn an_error_part_way_keeps_the_pages_already_fetched() {
    let s = serve(|req, n| {
        if n == 2 {
            json(500, r#"{"ok":false,"error":"boom"}"#)
        } else {
            five_pages(req)
        }
    });
    let (path, clock) = (temp("err"), FakeClock::new());
    let mut cat = Catalog::default();
    let r = sync(&s.client(), &mut cat, &path, &clock, Pace::default(), &mut |_| {});
    assert_eq!(
        r,
        Err(Error::Server {
            status: 500,
            message: "boom".into()
        })
    );
    let saved = Catalog::load(&path);
    assert_eq!(
        (saved.songs.len(), saved.sync.walk_cursor.as_deref()),
        (20, Some("p3"))
    );
}
