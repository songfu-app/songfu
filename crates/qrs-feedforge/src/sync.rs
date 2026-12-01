//! Keeping the local catalog fresh, inside FeedForge's limits.
//!
//! The first sync walks the whole catalog page by page, at a steady pace, saving after every page: a walk that is
//! cut off (the app closed, the connection lost, the day's budget used up) carries on from the page it reached.
//! Later syncs ask only for songs changed since the last one, and for songs removed.
//!
//! FeedForge's limits, from its own response headers on 2026-12-01: 120 catalog requests a minute and 10,000 a
//! day per user. The pace here (one request every 1.5 s, 1,500 a day) stays far under both. When FeedForge still
//! says to slow down, the wait it names is kept, once, and then the sync stops until the caller tries again.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::catalog::Catalog;
use crate::client::{Client, Error, SongsQuery};

/// Time, so tests can run a day's sync in a millisecond.
pub trait Clock {
    fn sleep(&self, d: Duration);
    /// Today's UTC date, "2026-12-01".
    fn today(&self) -> String;
    /// Now, as FeedForge writes times: "2026-12-01T00:55:00.000Z".
    fn now(&self) -> String;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }
    fn today(&self) -> String {
        self.now()[..10].to_string()
    }
    fn now(&self) -> String {
        iso(SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0))
    }
}

/// Seconds since 1970 as an ISO time in UTC.
pub fn iso(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // civil date from a day count (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// Between two requests.
    pub gap: Duration,
    /// Catalog requests a day, at most.
    pub daily_budget: u32,
    /// Set from outside to stop early (the account was disconnected, FeedForge was turned off): the sync ends at
    /// its next request as it does when the day's budget runs out, and the next one carries on from there.
    pub stop: Option<&'static AtomicBool>,
}

impl Default for Pace {
    fn default() -> Pace {
        Pace {
            gap: Duration::from_millis(1500),
            daily_budget: 1500,
            stop: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    /// A page arrived: this many songs are in the local copy now.
    Songs(usize),
    /// FeedForge asked to slow down: waiting this long.
    Paused(Duration),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub added_or_changed: usize,
    pub removed: usize,
    pub requests: u32,
    /// False when the day's budget ran out first: the next sync carries on.
    pub finished: bool,
}

/// Bring `catalog` up to date, saving it to `path` after every page (and before returning an error, so nothing
/// fetched is lost).
pub fn sync(
    client: &Client,
    catalog: &mut Catalog,
    path: &Path,
    clock: &dyn Clock,
    pace: Pace,
    progress: &mut dyn FnMut(Progress),
) -> Result<Outcome, Error> {
    let mut out = Outcome::default();
    let result = run(client, catalog, path, clock, pace, progress, &mut out);
    let _ = catalog.save(path);
    result.map(|finished| Outcome { finished, ..out })
}

fn run(
    client: &Client,
    catalog: &mut Catalog,
    path: &Path,
    clock: &dyn Clock,
    pace: Pace,
    progress: &mut dyn FnMut(Progress),
    out: &mut Outcome,
) -> Result<bool, Error> {
    // one request against the day's budget; false when the budget is used up
    let spend = |catalog: &mut Catalog, out: &mut Outcome| {
        let today = clock.today();
        if catalog.sync.day != today {
            catalog.sync.day = today;
            catalog.sync.requests_today = 0;
        }
        if catalog.sync.requests_today >= pace.daily_budget
            || pace.stop.is_some_and(|s| s.load(Ordering::Relaxed))
        {
            return false;
        }
        catalog.sync.requests_today += 1;
        out.requests += 1;
        true
    };

    if !catalog.sync.walk_done {
        // the first walk, or the rest of it
        if catalog.sync.walk_cursor.is_none() && catalog.songs.is_empty() {
            catalog.sync.removed_after = clock.now();
        }
        loop {
            if !spend(catalog, out) {
                return Ok(false);
            }
            let cursor = catalog.sync.walk_cursor.clone();
            let q = SongsQuery {
                cursor: cursor.as_deref(),
                ..SongsQuery::default()
            };
            let page = patiently(|| client.songs(&q), clock, progress)?
                .ok_or_else(|| Error::Malformed("an unchanged answer to a walk".into()))?;
            if cursor.is_none() {
                catalog.sync.etag = page.etag.clone();
            }
            out.added_or_changed += page.songs.len();
            catalog.put(page.songs);
            catalog.sync.walk_cursor = page.next.clone();
            catalog.sync.walk_done = page.next.is_none();
            let _ = catalog.save(path);
            progress(Progress::Songs(catalog.songs.len()));
            if page.next.is_none() {
                return Ok(true);
            }
            clock.sleep(pace.gap);
        }
    }

    // what changed since the last sync
    let started = clock.now();
    let since = catalog.sync.watermark.clone();
    let mut cursor: Option<String> = None;
    loop {
        if !spend(catalog, out) {
            return Ok(false);
        }
        let first = cursor.is_none();
        let etag = if first { catalog.sync.etag.clone() } else { None };
        let q = SongsQuery {
            cursor: cursor.as_deref(),
            updated_after: (!since.is_empty()).then_some(since.as_str()),
            etag: etag.as_deref(),
        };
        let Some(page) = patiently(|| client.songs(&q), clock, progress)? else {
            break;
        };
        if first && page.etag.is_some() {
            catalog.sync.etag = page.etag.clone();
        }
        out.added_or_changed += page.songs.len();
        catalog.put(page.songs);
        let _ = catalog.save(path);
        progress(Progress::Songs(catalog.songs.len()));
        match page.next {
            Some(c) => cursor = Some(c),
            None => break,
        }
        clock.sleep(pace.gap);
    }

    // what was removed
    let since = if catalog.sync.removed_after.is_empty() {
        started.clone()
    } else {
        catalog.sync.removed_after.clone()
    };
    let mut cursor: Option<String> = None;
    loop {
        clock.sleep(pace.gap);
        if !spend(catalog, out) {
            return Ok(false);
        }
        let page = patiently(|| client.deletions(&since, cursor.as_deref()), clock, progress)?;
        for (id, _) in &page.removed {
            out.removed += usize::from(catalog.remove(id));
        }
        match page.next {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    catalog.sync.removed_after = started;
    Ok(true)
}

/// One request; told to slow down, wait as long as FeedForge says (a minute when it doesn't say) and ask once
/// more.
fn patiently<T>(
    ask: impl Fn() -> Result<T, Error>,
    clock: &dyn Clock,
    progress: &mut dyn FnMut(Progress),
) -> Result<T, Error> {
    match ask() {
        Err(Error::RateLimited { wait }) => {
            let wait = wait.unwrap_or(Duration::from_secs(60));
            progress(Progress::Paused(wait));
            clock.sleep(wait);
            ask()
        }
        r => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_as_feedforge_writes_them() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_796_086_500), "2026-12-01T00:55:00.000Z");
        assert_eq!(iso(951_782_400), "2000-02-29T00:00:00.000Z");
    }
}
