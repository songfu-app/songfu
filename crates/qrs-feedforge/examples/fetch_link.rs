//! Try one file-host link through the download pipeline, with no FeedForge account involved:
//!
//!     cargo run -p qrs-feedforge --example fetch_link -- <link> <folder>
//!
//! Prints which host family the link is, then fetches, checks and names the file as the app would. For finding out
//! whether a host's links work before blaming the app.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use qrs_feedforge::download::{Limits, check, fetch, plan};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(link), Some(dir)) = (args.next(), args.next()) else {
        eprintln!("usage: fetch_link <link> <folder>");
        std::process::exit(2);
    };
    let limits = Limits::default();
    let p = match plan(&link, limits) {
        Ok(p) => p,
        Err(e) => {
            println!("not fetched: {e}");
            std::process::exit(1);
        }
    };
    println!("host family: {:?}", p.family);
    let last = std::cell::Cell::new(0u64);
    let progress = |got: u64, total: Option<u64>| {
        if got - last.get() >= 5_000_000 {
            last.set(got);
            println!(
                "  {got} bytes of {}",
                total.map(|t| t.to_string()).unwrap_or("?".into())
            );
        }
    };
    match fetch(
        &p,
        &PathBuf::from(dir),
        "fetched",
        limits,
        &progress,
        &AtomicBool::new(false),
    ) {
        Ok(path) => println!(
            "fetched: {} ({} bytes, {:?})",
            path.display(),
            std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
            check(&path)
        ),
        Err(e) => {
            println!("not fetched: {e}");
            std::process::exit(1);
        }
    }
}
