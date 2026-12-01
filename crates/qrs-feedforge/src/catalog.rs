//! The FeedForge catalog as one local file, held in memory.
//!
//! Browsing, search and sorting all read this copy, so they are instant and cost FeedForge nothing. The file also
//! remembers where a sync stands, so a walk that was cut off carries on from where it stopped.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::client::Song;

/// Where the sync stands.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncState {
    /// Where an unfinished first walk continues.
    pub walk_cursor: Option<String>,
    /// The whole catalog has been walked once.
    pub walk_done: bool,
    /// The newest `updatedAt` seen: later syncs ask only for songs changed after it.
    pub watermark: String,
    /// Removals are asked for after this time.
    pub removed_after: String,
    /// The first catalog page's ETag, to ask "anything new?" cheaply.
    pub etag: Option<String>,
    /// Requests made on `day` (a UTC date), against the daily budget.
    pub day: String,
    pub requests_today: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub songs: BTreeMap<String, Song>,
    pub sync: SyncState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Newest,
    Title,
    TitleDescending,
    Artist,
    Year,
}

impl Catalog {
    /// The copy on disk. A missing or damaged file is an empty catalog: the next sync fills it again.
    pub fn load(path: &Path) -> Catalog {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Written beside the file and renamed over it, so a crash never leaves half a catalog.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.part");
        std::fs::write(&tmp, serde_json::to_vec(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, path)
    }

    /// Add or replace listings, and move the watermark to the newest change seen.
    pub fn put(&mut self, songs: Vec<Song>) {
        for s in songs {
            if s.updated_at > self.sync.watermark {
                self.sync.watermark = s.updated_at.clone();
            }
            self.songs.insert(s.id.clone(), s);
        }
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.songs.remove(id).is_some()
    }

    /// Listings holding every word of `query` (in the title, artist, album or charter's name, any case), sorted.
    pub fn search(&self, query: &str, sort: Sort) -> Vec<&Song> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut out: Vec<&Song> = self
            .songs
            .values()
            .filter(|s| {
                if words.is_empty() {
                    return true;
                }
                let hay =
                    format!("{}\n{}\n{}\n{}", s.title, s.artist, s.album, s.chart_author).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .collect();
        let key = |s: &Song| (s.title.to_lowercase(), s.artist.to_lowercase());
        match sort {
            Sort::Newest => {
                out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| key(a).cmp(&key(b))))
            }
            Sort::Title => out.sort_by_cached_key(|s| key(s)),
            Sort::TitleDescending => {
                out.sort_by_cached_key(|s| key(s));
                out.reverse();
            }
            Sort::Artist => out.sort_by_cached_key(|s| (s.artist.to_lowercase(), s.title.to_lowercase())),
            Sort::Year => out.sort_by(|a, b| b.year.cmp(&a.year).then_with(|| key(a).cmp(&key(b)))),
        }
        out
    }

    /// Every artist with how many listings they have, by name.
    pub fn artists(&self) -> Vec<(String, usize)> {
        let mut by: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for s in self.songs.values() {
            let e = by
                .entry(s.artist.to_lowercase())
                .or_insert_with(|| (s.artist.clone(), 0));
            e.1 += 1;
        }
        by.into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(i: usize) -> Song {
        Song {
            id: format!("id{i}"),
            title: format!("Song Number {i}"),
            artist: format!("Artist {}", i % 250),
            album: format!("Album {}", i % 900),
            year: Some(1960 + (i % 60) as i64),
            updated_at: format!("2026-01-{:02}T00:00:{:02}.000Z", 1 + i % 28, i % 60),
            ..Song::default()
        }
    }

    fn big(n: usize) -> Catalog {
        let mut c = Catalog::default();
        c.put((0..n).map(song).collect());
        c
    }

    #[test]
    fn search_takes_every_word_in_any_field_and_any_case() {
        let c = big(5000);
        let hits = c.search("NUMBER 4999", Sort::Title);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "id4999");
        // words may come from different fields: this artist's songs on this album
        let both = c.search("ARTIST 249 album 249", Sort::Title);
        assert!(both.iter().any(|s| s.id == "id249"));
        assert!(
            both.iter()
                .all(|s| format!("{} {} {}", s.title, s.artist, s.album).contains("249"))
        );
        assert_eq!(c.search("", Sort::Newest).len(), 5000);
        assert!(c.search("no such song anywhere", Sort::Title).is_empty());
    }

    #[test]
    fn sorts() {
        let c = big(300);
        let t = c.search("", Sort::Title);
        assert!(
            t.windows(2)
                .all(|w| w[0].title.to_lowercase() <= w[1].title.to_lowercase())
        );
        let d = c.search("", Sort::TitleDescending);
        assert_eq!(d.first().map(|s| &s.id), t.last().map(|s| &s.id));
        let y = c.search("", Sort::Year);
        assert!(y.windows(2).all(|w| w[0].year >= w[1].year));
        let n = c.search("", Sort::Newest);
        assert!(n.windows(2).all(|w| w[0].updated_at >= w[1].updated_at));
    }

    #[test]
    fn artists_are_counted_once_whatever_the_case() {
        let mut c = big(500);
        c.put(vec![Song {
            id: "x".into(),
            artist: "ARTIST 3".into(),
            ..Song::default()
        }]);
        let a = c.artists();
        assert_eq!(a.len(), 250);
        assert_eq!(
            a.iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("artist 3"))
                .map(|(_, k)| *k),
            Some(3)
        );
    }

    #[test]
    fn a_search_of_five_thousand_is_quick() {
        let c = big(5000);
        let t = std::time::Instant::now();
        let hits = c.search("number 42", Sort::Artist);
        let took = t.elapsed();
        assert!(!hits.is_empty());
        // 10 ms in a release build; a debug build gets room
        let limit = if cfg!(debug_assertions) { 250 } else { 10 };
        assert!(took.as_millis() < limit, "{took:?}");
    }

    #[test]
    fn saved_and_loaded_whole_and_a_damaged_file_is_an_empty_catalog() {
        let dir = std::env::temp_dir().join(format!("qrs-ff-cat-{}", std::process::id()));
        let path = dir.join("feedforge.json");
        let mut c = big(40);
        c.sync.walk_cursor = Some("abc".into());
        c.save(&path).unwrap();
        assert_eq!(Catalog::load(&path), c);
        assert!(!path.with_extension("json.part").exists());
        std::fs::write(&path, b"{ not json").unwrap();
        assert_eq!(Catalog::load(&path), Catalog::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_watermark_follows_the_newest_change() {
        let mut c = Catalog::default();
        c.put(vec![song(1), song(2)]);
        let w = c.sync.watermark.clone();
        c.put(vec![Song {
            id: "old".into(),
            updated_at: "2020-01-01T00:00:00.000Z".into(),
            ..Song::default()
        }]);
        assert_eq!(c.sync.watermark, w);
    }
}
