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
//! - `keystore`: where the access key is kept (the system's credential store, never a file of ours).
//! - `download`: a listing's file fetched from the outside host its link names, checked, and put in the library.
//!
//! The access key goes only to FeedForge's own host. The code that fetches from outside hosts takes a link and
//! nothing else, so it has no key to send.

pub mod catalog;
pub mod client;
pub mod download;
pub mod keystore;
pub mod sync;

pub use catalog::{Catalog, Sort};
pub use client::{Account, Client, Error, Song};
pub use keystore::{KeyStore, MemoryStore};
pub use sync::{Clock, Outcome, Pace, Progress, SystemClock, sync};
