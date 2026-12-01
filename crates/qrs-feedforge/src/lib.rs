//! A FeedForge account as a library source (new in this fork).
//!
//! FeedForge (feedforge.org) is a community catalog of feedpak songs. It hosts no files: each listing points at
//! a file on an outside host. This crate talks to its v1 plugin API with a personal access key (`ffp_...`) that
//! the player creates on the site under Profile > Connected apps. It never sees a password.
//!
//! - `client`: the four requests (account check, catalog page, removals, download link) and what can go wrong.
//! - `catalog`: the catalog kept as one local file, searched and sorted in memory, so browsing costs no request.
//! - `sync`: the first paced walk of the catalog, then only what changed, inside FeedForge's limits.
//!
//! Written from what the API itself answers (recorded, with every name and link replaced, in `tests/fixtures`).
//! No code from feedBack or its plugins is used: those are AGPL and this is MIT.
//!
//! The access key is handed to `Client` by the caller and goes only to FeedForge's own host. Storing it (the
//! system keychain) and fetching song files from outside hosts are not this crate's job.

pub mod catalog;
pub mod client;
pub mod sync;

pub use catalog::{Catalog, Sort};
pub use client::{Account, Client, Error, Song};
pub use sync::{Clock, Outcome, Pace, Progress, SystemClock, sync};
