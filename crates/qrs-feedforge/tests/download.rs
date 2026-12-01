//! The download pipeline against a stand-in server on this computer: a real pack arrives, is checked and is found
//! by quickRS's own library scan; everything else is refused and leaves nothing behind.
//!
//! The pack is the feedpak spec's `examples/minimal.feedpak` (MIT, github.com/got-feedBack/feedpak-spec), zipped
//! here.

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use common::{Reply, bytes, redirect, serve};
use qrs_feedforge::download::{DownloadError, Family, Limits, Plan, check, fetch, file_stem, plan};
use qrs_feedforge::{KeyStore, MemoryStore};

const TEST: Limits = Limits {
    max_bytes: 5_000_000,
    allow_loopback_http: true,
};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/minimal.feedpak")
}

/// The minimal pack as a zip, with extra entries (name, bytes) and optionally no manifest.
fn pack(extra: &[(&str, &[u8])], with_manifest: bool) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for name in ["manifest.yaml", "arrangements/lead.json", "stems/full.ogg"] {
        if name == "manifest.yaml" && !with_manifest {
            continue;
        }
        zip.start_file(name, opts).unwrap();
        zip.write_all(&std::fs::read(fixture_dir().join(name)).unwrap())
            .unwrap();
    }
    for (name, data) in extra {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qrs-ff-dl-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn left_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn get(url: String, dir: &Path, limits: Limits) -> Result<PathBuf, DownloadError> {
    let p = plan(&url, limits)?;
    fetch(
        &p,
        dir,
        "Artist - Title (ff-test0001)",
        limits,
        &|_, _| {},
        &AtomicBool::new(false),
    )
}

#[test]
fn a_song_arrives_is_checked_and_the_library_scan_finds_it() {
    let s = serve(|_, _| bytes(pack(&[], true)));
    let dir = temp("ok").join("FeedForge");
    let seen_progress = std::cell::Cell::new(0u64);
    let p = plan(&format!("{}/files/min.feedpak", s.base), TEST).unwrap();
    assert_eq!(p.family, Family::Direct);
    let stem = file_stem("Example Artist", "Minimal: Song?", "clx1234567890");
    let done = fetch(
        &p,
        &dir,
        &stem,
        TEST,
        &|got, _| seen_progress.set(got),
        &AtomicBool::new(false),
    )
    .unwrap();

    assert_eq!(
        done.file_name().unwrap().to_string_lossy(),
        "Example Artist - Minimal Song (ff-clx12345).feedpak"
    );
    assert_eq!(
        left_in(&dir),
        vec![done.file_name().unwrap().to_string_lossy().into_owned()]
    );
    assert_eq!(seen_progress.get(), std::fs::metadata(&done).unwrap().len());

    // quickRS's own scan, on the folder above (the library folder): the song is there and reads
    let found = qrs_library::scan::find_song_files(&[dir.parent().unwrap().to_path_buf()]);
    assert_eq!(found, vec![done.clone()]);
    let entries = qrs_library::scan::read_entries(&done, &qrs_formats::Keys::default());
    assert_eq!(entries.len(), 1);
    assert!(entries[0].playable(), "the downloaded pack should be playable");

    // the file host was asked without any key, under our own name
    let req = &s.seen()[0];
    assert!(!req.headers.contains_key("authorization"));
    assert!(!req.headers.contains_key("cookie"));
    assert!(req.headers["user-agent"].starts_with("quickRS-feedforge/"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_stored_key_is_in_no_file_of_ours_after_a_download() {
    let key = "ffp_this_key_must_not_reach_disk_0123456789";
    let store = MemoryStore::default();
    store.set(key).unwrap();
    let s = serve(|_, _| bytes(pack(&[], true)));
    let data = temp("nokey");
    let done = get(
        format!("{}/x.feedpak", s.base),
        &data.join("library/FeedForge"),
        TEST,
    )
    .unwrap();
    let mut cat = qrs_feedforge::Catalog::default();
    cat.put(vec![qrs_feedforge::Song {
        id: "a".into(),
        title: "T".into(),
        ..Default::default()
    }]);
    cat.save(&data.join("feedforge.json")).unwrap();
    assert_eq!(store.get().as_deref(), Some(key));

    fn files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()) {
            if e.path().is_dir() {
                files(&e.path(), out)
            } else {
                out.push(e.path())
            }
        }
    }
    let mut all = vec![];
    files(&data, &mut all);
    assert!(all.contains(&done) && all.len() == 2, "{all:?}");
    for f in all {
        let bytes = std::fs::read(&f).unwrap();
        assert!(
            !bytes.windows(key.len()).any(|w| w == key.as_bytes()),
            "the key is in {f:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_web_page_in_place_of_the_song_is_refused_and_nothing_is_left() {
    let s = serve(|_, _| Reply {
        kind: "text/html",
        ..bytes(b"<!DOCTYPE html><html><body>Quota exceeded</body></html>".to_vec())
    });
    let dir = temp("page");
    assert_eq!(
        get(format!("{}/a.feedpak", s.base), &dir, TEST),
        Err(DownloadError::WebPage)
    );
    assert!(left_in(&dir).is_empty());
}

#[test]
fn a_file_over_the_limit_is_stopped_and_nothing_is_left() {
    let s = serve(|_, _| bytes(pack(&[("stems/big.bin", &vec![7u8; 400_000])], true)));
    let dir = temp("big");
    let small = Limits {
        max_bytes: 1_000,
        ..TEST
    };
    assert_eq!(
        get(format!("{}/a.feedpak", s.base), &dir, small),
        Err(DownloadError::TooLarge(1_000))
    );
    assert!(left_in(&dir).is_empty());
}

#[test]
fn a_redirect_to_another_host_or_to_plain_http_is_refused() {
    // 127.0.0.1 and localhost are different hosts as far as a direct link goes
    let other = serve(|_, _| bytes(pack(&[], true)));
    let elsewhere = other.base.replace("127.0.0.1", "localhost");
    let s = serve(move |_, _| redirect(format!("{elsewhere}/a.feedpak")));
    let dir = temp("redir");
    assert!(
        matches!(get(format!("{}/a.feedpak", s.base), &dir, TEST), Err(DownloadError::WentElsewhere(h)) if h.starts_with("localhost"))
    );
    assert!(other.seen().is_empty(), "the other host must not be asked");

    let s = serve(|_, _| redirect("http://files.example.org/a.feedpak"));
    assert!(matches!(
        get(format!("{}/a.feedpak", s.base), &dir, TEST),
        Err(DownloadError::Insecure(_))
    ));
    assert!(left_in(&dir).is_empty());
}

#[test]
fn a_redirect_on_the_same_host_is_followed() {
    let s = serve(|req, _| {
        if req.target.starts_with("/a") {
            redirect("/real/b.feedpak")
        } else {
            bytes(pack(&[], true))
        }
    });
    let dir = temp("same");
    let done = get(format!("{}/a.feedpak", s.base), &dir, TEST).unwrap();
    assert_eq!(check(&done), Ok(qrs_feedforge::download::Kind::Feedpak));
    assert_eq!(
        s.seen().iter().map(|r| r.target.clone()).collect::<Vec<_>>(),
        ["/a.feedpak", "/real/b.feedpak"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_connection_cut_part_way_leaves_no_file() {
    let s = serve(|_, _| {
        let whole = pack(&[], true);
        Reply {
            claim_len: Some(whole.len()),
            ..bytes(whole[..whole.len() / 2].to_vec())
        }
    });
    let dir = temp("cut");
    assert!(matches!(
        get(format!("{}/a.feedpak", s.base), &dir, TEST),
        Err(DownloadError::Broken(_))
    ));
    assert!(left_in(&dir).is_empty());
}

#[test]
fn a_package_pointing_outside_itself_or_with_no_manifest_is_refused() {
    let s = serve(|req, _| {
        if req.target.contains("escape") {
            bytes(pack(&[("../../outside.txt", b"x")], true))
        } else if req.target.contains("nomanifest") {
            bytes(pack(&[], false))
        } else {
            bytes(b"just some bytes that are not a package".to_vec())
        }
    });
    let dir = temp("bad");
    assert!(
        matches!(get(format!("{}/escape.feedpak", s.base), &dir, TEST), Err(DownloadError::UnsafePath(p)) if p.contains(".."))
    );
    assert!(matches!(
        get(format!("{}/nomanifest.feedpak", s.base), &dir, TEST),
        Err(DownloadError::NotASong(_))
    ));
    assert!(matches!(
        get(format!("{}/junk.feedpak", s.base), &dir, TEST),
        Err(DownloadError::NotASong(_))
    ));
    assert!(left_in(&dir).is_empty());
    assert!(!dir.parent().unwrap().join("outside.txt").exists());
}

#[test]
fn a_cancelled_download_stops_and_leaves_nothing() {
    let s = serve(|_, _| bytes(pack(&[], true)));
    let dir = temp("cancel");
    let p: Plan = plan(&format!("{}/a.feedpak", s.base), TEST).unwrap();
    let r = fetch(&p, &dir, "x", TEST, &|_, _| {}, &AtomicBool::new(true));
    assert_eq!(r, Err(DownloadError::Cancelled));
    assert!(left_in(&dir).is_empty());
}

#[test]
fn a_host_error_is_reported_as_one() {
    let s = serve(|_, _| Reply {
        status: 404,
        ..bytes(b"gone".to_vec())
    });
    assert_eq!(
        get(format!("{}/a.feedpak", s.base), &temp("404"), TEST),
        Err(DownloadError::HostSaid(404))
    );
}
