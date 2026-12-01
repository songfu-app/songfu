//! The FeedForge page (new in this fork; no Python source): feedforge.org's catalog as a source in the library, next
//! to your own songs. It's listed in the sidebar once FeedForge is on and a key is stored (Settings › Library).
//!
//! The rows come from the catalog copy on this computer (`crate::feedforge::catalog`): typing searches it, Tab
//! sorts it, and neither asks FeedForge anything. Enter (or the row's key) downloads the selected song into the
//! FeedForge folder of your songs folder; a song already there says so and Enter plays it. Two listings of one song
//! by different charters are two rows, each with its charter's name.

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui;
use egui::{Align2, Key, Rect, Sense, Ui, Vec2, pos2, vec2};
use qrs_feedforge::{Song, Sort};
use qrs_ui::icons::Icon;
use qrs_ui::paint::{self, Fill};
use qrs_ui::theme::{fmt_time, t};
use qrs_ui::units::{pixels, px};
use qrs_ui::widgets::{ButtonStyle, button, button_width, interact};

use super::{
    LibView, ROW_H, Req, View, caps, centerx, centery, draw_fade, fmt_int, inflate, ipx, last_part, line,
    line_w, trunc_px, txt,
};
use crate::captures::tone3000::size_words;
use crate::feedforge::{self as ff, Link, SongPhase, SyncNote};
use crate::state::AppState;

/// The sorts Tab goes through, with their names.
pub const SORTS: [(&str, Sort); 5] = [
    ("Newest", Sort::Newest),
    ("Title", Sort::Title),
    ("Title Z-A", Sort::TitleDescending),
    ("Artist", Sort::Artist),
    ("Year", Sort::Year),
];

/// A row of the page: a listing, and the library row of its downloaded file when there is one.
#[derive(Clone, Debug)]
pub struct Row {
    pub song: Song,
    pub have: Option<usize>,
}

/// What a row says at its right end, and whether that's good (green), bad (red) or neither.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Not downloaded: its size, when FeedForge gives one.
    New(String),
    InLibrary,
    /// On its way: the words, and how far (None: no size known yet).
    Coming(String, Option<f32>),
    /// Downloaded, the library not read yet.
    Arrived,
    Failed,
}

/// Where a row's song is: in the library, on its way, or neither.
pub fn state_of(row: &Row) -> State {
    if row.have.is_some() || (ff::staged() && row.song.id == ff::STAGED_HAVE) {
        return State::InLibrary;
    }
    let size = || State::New(row.song.file_size_bytes.map(size_words).unwrap_or_default());
    let Some(job) = ff::job_of(&row.song.id) else {
        return size();
    };
    match job.phase() {
        SongPhase::Queued => State::Coming("waiting its turn".into(), None),
        SongPhase::Asking => State::Coming("finding the file".into(), None),
        SongPhase::Downloading => {
            let (got, total) = job.bytes();
            match total {
                Some(t) if t > 0 => {
                    let f = (got as f32 / t as f32).clamp(0.0, 1.0);
                    State::Coming(format!("{}%", (f * 100.0).round() as u32), Some(f))
                }
                _ => State::Coming(size_words(got), None),
            }
        }
        SongPhase::Done(_) => State::Arrived,
        SongPhase::Failed { .. } => State::Failed,
        SongPhase::Cancelled => size(),
    }
}

/// "lead · rhythm · bass" as "Lead, Rhythm, Bass".
fn parts_words(parts: &[String]) -> String {
    parts
        .iter()
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The line under a row's title: the artist, the album and year, who charted it.
fn sub_line(s: &Song) -> String {
    let mut bits: Vec<String> = Vec::new();
    if !s.artist.is_empty() {
        bits.push(s.artist.clone());
    }
    match (s.album.is_empty(), s.year) {
        (false, Some(y)) => bits.push(format!("{} ({y})", s.album)),
        (false, None) => bits.push(s.album.clone()),
        (true, Some(y)) => bits.push(y.to_string()),
        (true, None) => {}
    }
    let by = if s.chart_author.is_empty() {
        &s.uploader
    } else {
        &s.chart_author
    };
    if !by.is_empty() {
        bits.push(format!("charted by {by}"));
    }
    bits.join("  \u{b7}  ")
}

impl LibView {
    /// The page's rows: the catalog copy searched and sorted, each with its library row when it's downloaded.
    pub(super) fn refresh_feedforge(&mut self, st: &AppState) {
        let key = (ff::version(), st.version, self.query.clone(), self.ff_sort);
        if self.ff_key.as_ref() == Some(&key) {
            return;
        }
        self.ff_key = Some(key);
        self.items.clear();
        // the downloaded files, by their names: "Artist - Title (ff-1a2b3c4d)"
        let mut have: HashMap<String, usize> = HashMap::new();
        for g in (0..st.groups.len()).filter(|&g| st.listed(g)) {
            let path = std::path::Path::new(&st.song(g).path);
            if let Some(stem) = path.file_stem().map(|s| s.to_string_lossy())
                && stem.contains("(ff-")
            {
                have.entry(stem.into_owned()).or_insert(g);
            }
        }
        let cat = ff::catalog();
        let sort = SORTS[self.ff_sort.min(SORTS.len() - 1)].1;
        self.ff_items = cat
            .search(&self.query, sort)
            .into_iter()
            .map(|s| Row {
                have: have.get(&ff::stem_of(s)).copied(),
                song: s.clone(),
            })
            .collect();
        self.sel = self.sel.min(self.ff_items.len().saturating_sub(1));
    }

    /// The count beside the page's title: how many songs, where the sync is, and the key's end when it's near.
    pub(super) fn ff_count(&self, st: &AppState) -> String {
        let total = ff::catalog().songs.len();
        let shown = self.ff_items.len();
        let mut s = if shown != total {
            format!("{} of {}", fmt_int(shown as i64), fmt_int(total as i64))
        } else if total == 1 {
            "1 song".to_string()
        } else {
            format!("{} songs", fmt_int(total as i64))
        };
        let more = match ff::sync_state() {
            SyncNote::Running(_) => {
                st.ctx
                    .request_repaint_after(std::time::Duration::from_millis(300));
                Some("reading the catalog\u{2026}".to_string())
            }
            SyncNote::Paused(d) => Some(format!(
                "paused {} s: FeedForge asked to slow down",
                d.as_secs().max(1)
            )),
            SyncNote::Failed(_) => Some("couldn't sync: showing the copy on this computer".into()),
            _ => None,
        };
        let key = match ff::link() {
            Link::On { account, .. } => ff::key_warning(&account, ff::today()),
            Link::Rejected => Some("the access key ended: add a new one in Settings".into()),
            Link::Unchecked(_) => Some("FeedForge couldn't be reached".into()),
            _ => None,
        };
        // (a key that ended says more than the sync it stopped)
        let more = if matches!(ff::link(), Link::Rejected) {
            None
        } else {
            more
        };
        for extra in [more, key].into_iter().flatten() {
            s += &format!("  \u{b7}  {extra}");
        }
        s
    }

    pub(super) fn ff_visible_rows(&self, area: Rect) -> usize {
        let n = (ipx(self.list_rect(area).height()) / ipx(px(ROW_H))).floor();
        (n as i64).max(1) as usize
    }

    fn ff_ensure_visible(&mut self, area: Rect) {
        let n = self.ff_visible_rows(area);
        if self.sel < self.top {
            self.top = self.sel;
        } else if self.sel >= self.top + n {
            self.top = self.sel + 1 - n;
        }
        self.top = self.top.min(self.ff_items.len().saturating_sub(n));
    }

    /// The folder downloads go to: FeedForge inside the first songs folder you added (or the first one searched);
    /// with no songs folder yet, one is made in quickRS's data folder and added to the library.
    fn ff_dir(st: &mut AppState) -> Result<PathBuf, String> {
        if let Some(d) = st
            .config
            .added_dirs()
            .into_iter()
            .chain(st.dirs.iter().cloned())
            .find(|d| d.is_dir())
        {
            return Ok(d.join(ff::FOLDER));
        }
        let songs = st.data.root.join("songs");
        std::fs::create_dir_all(&songs).map_err(|e| format!("couldn't make {}: {e}", songs.display()))?;
        st.add_folder(&songs)?;
        Ok(songs.join(ff::FOLDER))
    }

    /// Enter on the selected row: play it when it's in the library, cancel it when it's on its way, else download it.
    pub(super) fn ff_get(&mut self, st: &mut AppState) {
        let Some(row) = self.ff_items.get(self.sel).cloned() else {
            return;
        };
        if let Some(g) = row.have {
            if let Some(part) = last_part(st, st.song(g)).map(|a| a.key.clone()) {
                self.reqs.push(Req::Open { g, part });
            }
            return;
        }
        match state_of(&row) {
            State::Coming(..) => {
                if let Some(j) = ff::job_of(&row.song.id) {
                    j.cancel();
                }
            }
            State::Arrived => st.say("Downloaded: reading it into the library\u{2026}"),
            _ => {
                if ff::staged() {
                    return;
                }
                if !ff::link().connected() {
                    st.say("Downloads need a key FeedForge accepts: see Settings \u{203a} Library");
                    return;
                }
                let dir = match Self::ff_dir(st) {
                    Ok(d) => d,
                    Err(e) => {
                        st.say_error(format!("Not downloaded: {e}"));
                        return;
                    }
                };
                if let Some(job) = ff::download(&row.song, &dir) {
                    crate::downloads::start_song(job);
                }
            }
        }
    }

    /// The page's keys: the arrows, Page Up / Down, Ctrl+Home / End, Enter downloads (or plays), Tab sorts, Esc (or
    /// Backspace) clears the search, then goes back to All songs.
    pub(super) fn handle_feedforge_key(
        &mut self,
        st: &mut AppState,
        area: Rect,
        key: Key,
        m: egui::Modifiers,
    ) -> bool {
        let n = self.ff_items.len();
        let ctrl = m.command;
        match key {
            Key::Backspace if !self.query.is_empty() => {
                if ctrl {
                    self.query.clear()
                } else {
                    self.query.pop();
                }
                self.sel = 0;
                self.top = 0;
            }
            Key::Escape if !self.query.is_empty() => self.query.clear(),
            Key::Escape | Key::Backspace => self.go(st, View::All),
            Key::ArrowDown => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
            Key::ArrowUp => self.sel = self.sel.saturating_sub(1),
            Key::PageDown => self.sel = (self.sel + self.ff_visible_rows(area)).min(n.saturating_sub(1)),
            Key::PageUp => self.sel = self.sel.saturating_sub(self.ff_visible_rows(area)),
            Key::Home if ctrl => self.sel = 0,
            Key::End if ctrl => self.sel = n.saturating_sub(1),
            Key::Enter => self.ff_get(st),
            Key::Tab => self.act(st, area, "ff_sort"),
            Key::F5 => self.act(st, area, "ff_sync"),
            _ => return false,
        }
        self.refresh_feedforge(st);
        self.sel = self.sel.min(self.ff_items.len().saturating_sub(1));
        self.ff_ensure_visible(area);
        true
    }

    /// x of each column: cover, song (its title over artist, album and charter), tuning, parts, and the right edge
    /// (the length, then where the song is).
    fn ff_columns(r: Rect) -> [f32; 5] {
        let s = super::scale();
        let x = r.min.x + px(12.0);
        let inner = r.width() - px(24.0);
        let (tune_w, parts_w, end_w) = (
            trunc_px((150.0 * s).min(ipx(inner) * 0.14)),
            trunc_px((190.0 * s).min(ipx(inner) * 0.18)),
            trunc_px((230.0 * s).min(ipx(inner) * 0.24)),
        );
        let end = x + inner;
        let parts = end - end_w - parts_w;
        let tune = parts - tune_w;
        [x, x + px(56.0), tune, parts, end]
    }

    /// The catalog on a screen, as the song list: a header of columns, then a row each; the selected one raised,
    /// with Download (or Play, or Cancel) at its end.
    pub(super) fn draw_feedforge(&mut self, ui: &Ui, st: &mut AppState, _area: Rect, well: Rect) {
        let p = ui.painter().clone();
        let th = t();
        paint::display(&p, well, Some(24.0), 6.0);
        let r = Rect::from_min_size(
            pos2(well.min.x + px(12.0), well.min.y + px(10.0) + px(34.0)),
            vec2(well.width() - px(24.0), well.height() - px(10.0) - px(34.0)),
        );
        self.list = Some(r);
        let [c_art, c_name, c_tune, c_parts, c_end] = Self::ff_columns(r);
        let hy = well.min.y + px(10.0) + px(17.0);
        caps(&p, "SONG", pos2(c_name, hy), 11.0, Align2::LEFT_CENTER, None);
        caps(&p, "TUNING", pos2(c_tune, hy), 11.0, Align2::LEFT_CENTER, None);
        caps(&p, "PARTS", pos2(c_parts, hy), 11.0, Align2::LEFT_CENTER, None);
        caps(&p, "LENGTH", pos2(c_end, hy), 11.0, Align2::RIGHT_CENTER, None);
        let rh = px(ROW_H);
        let clip = inflate(r, px(8.0), 0.0).intersect(inflate(well, -px(6.0), -px(6.0)));
        let lp = p.with_clip_rect(clip);
        let mut clicked: Option<(usize, bool)> = None;
        let mut get = false;
        let mut busy = false;
        let time = st.ctx.input(|i| i.time);
        let mut y = r.min.y;
        let mut i = self.top;
        while i < self.ff_items.len() && ipx(y) < ipx(r.max.y) {
            let item = self.ff_items[i].clone();
            let s = &item.song;
            let state = state_of(&item);
            let row = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), rh));
            let next_chosen = i + 1 == self.sel;
            let chosen = i == self.sel;
            let resp = interact(ui, row.intersect(r), ("ff-row", i), Sense::click());
            if resp.clicked() {
                clicked = Some((i, false));
            }
            if resp.double_clicked() {
                clicked = Some((i, true));
            }
            let hot = resp.hovered();
            if chosen {
                paint::raised(&lp, inflate(row, 0.0, -px(4.0)), Some(12.0), 3.0, Fill::Base, 0.0);
            } else if hot {
                paint::rrect(&lp, inflate(row, 0.0, -px(4.0)), px(12.0), th.screen_hi);
            }
            if !chosen && !next_chosen {
                let ly = row.max.y - pixels(1.0);
                line(
                    &lp,
                    pos2(row.min.x + px(12.0), ly),
                    pos2(row.max.x - px(12.0), ly),
                    line_w(),
                    th.line,
                );
            }
            let cy = centery(row);
            // the cover: the downloaded song's own; a listing not downloaded has a plain tile (FeedForge's covers
            // aren't fetched: each would be a request of its own)
            let art_r = Rect::from_min_size(pos2(c_art, cy - px(20.0)), Vec2::splat(px(40.0)));
            let drawn = item.have.is_some_and(|g| {
                let e = st.song(g);
                crate::covers::draw(&lp, &st.covers, e, ipx(art_r.width()), art_r, 9.0, false)
            });
            if !drawn {
                paint::rrect(&lp, art_r, px(9.0), th.screen_hi);
                qrs_ui::icons::icon(&lp, Icon::Music, art_r.center(), 16.0, th.caption);
            }
            let tw = c_tune - px(16.0) - c_name;
            txt(
                &lp,
                &s.title,
                pos2(c_name, cy - px(9.0)),
                14.0,
                th.text,
                800,
                Align2::LEFT_CENTER,
                Some(tw),
            );
            txt(
                &lp,
                &sub_line(s),
                pos2(c_name, cy + px(10.0)),
                12.0,
                th.caption,
                500,
                Align2::LEFT_CENTER,
                Some(tw),
            );
            txt(
                &lp,
                &s.tuning,
                pos2(c_tune, cy),
                13.0,
                th.text_2,
                500,
                Align2::LEFT_CENTER,
                Some(c_parts - c_tune - px(14.0)),
            );
            // the right end: the selected row's key, else where the song is; the length left of it
            let (words, colour) = match &state {
                State::New(size) => (size.clone(), th.caption),
                State::InLibrary => ("in your library".to_string(), th.hit),
                State::Coming(w, _) => (w.clone(), th.accent_ink),
                State::Arrived => ("downloaded".to_string(), th.hit),
                State::Failed => ("didn't download".to_string(), th.miss),
            };
            let mut right = c_end;
            if chosen {
                let (label, key, icon, primary) = match &state {
                    State::InLibrary => ("Play", "Enter", Some(Icon::Play), true),
                    State::Coming(..) => ("Cancel", "Enter", None, false),
                    State::Arrived => ("Downloaded", "", None, false),
                    State::Failed => ("Try again", "Enter", None, true),
                    State::New(_) => ("Download", "Enter", None, true),
                };
                let can = ff::link().connected() || matches!(state, State::InLibrary | State::Coming(..));
                let bw = button_width(&st.ctx, label, key, 13.0, icon.is_some());
                let br =
                    Rect::from_min_size(pos2(row.max.x - px(8.0) - bw, cy - px(18.0)), vec2(bw, px(36.0)));
                if button(
                    ui,
                    br,
                    ("ff-get", i),
                    label,
                    key,
                    ButtonStyle {
                        primary: primary && can,
                        icon,
                        size: 13.0,
                        r: Some(12.0),
                        enabled: can && state != State::Arrived,
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    get = true;
                }
                right = br.min.x - px(14.0);
            }
            if let State::Coming(_, f) = &state {
                busy = true;
                let wr = txt(
                    &lp,
                    &words,
                    pos2(right, cy - px(5.0)),
                    12.0,
                    colour,
                    700,
                    Align2::RIGHT_CENTER,
                    None,
                );
                let br = Rect::from_min_max(
                    pos2(wr.max.x - px(90.0), cy + px(7.0)),
                    pos2(wr.max.x, cy + px(11.0)),
                );
                crate::downloads::bar(&lp, br, *f, time);
                right = br.min.x - px(14.0);
            } else if !chosen || state == State::Failed {
                if !words.is_empty() {
                    let wr = txt(
                        &lp,
                        &words,
                        pos2(right, cy + px(10.0)),
                        12.0,
                        colour,
                        if colour == th.caption { 500 } else { 700 },
                        Align2::RIGHT_CENTER,
                        None,
                    );
                    let _ = wr;
                }
                if let Some(d) = s.duration_sec {
                    txt(
                        &lp,
                        &fmt_time(d),
                        pos2(right, cy - if words.is_empty() { 0.0 } else { px(9.0) }),
                        13.0,
                        th.text,
                        700,
                        Align2::RIGHT_CENTER,
                        None,
                    );
                }
                right -= px(120.0);
            }
            txt(
                &lp,
                &parts_words(&s.parts),
                pos2(c_parts, cy),
                13.0,
                th.text_2,
                500,
                Align2::LEFT_CENTER,
                Some((right - c_parts - px(8.0)).max(px(40.0))),
            );
            if hot {
                st.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            y += rh;
            i += 1;
        }
        let fade = Rect::from_min_size(
            pos2(well.min.x + px(6.0), well.max.y - px(46.0)),
            vec2(well.width() - px(12.0), px(40.0)),
        );
        draw_fade(&p, fade, th.screen);
        if self.ff_items.is_empty() {
            let msg = if !self.query.is_empty() {
                "No FeedForge songs match your search."
            } else if ff::syncing() {
                "Reading the catalog from FeedForge\u{2026} songs are listed as they come."
            } else {
                "The catalog copy is empty: press Sync now."
            };
            txt(
                &p,
                msg,
                pos2(centerx(well), r.min.y + px(40.0)),
                16.0,
                th.caption,
                600,
                Align2::CENTER_TOP,
                Some(r.width() - px(40.0)),
            );
        }
        if busy {
            st.ctx
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some((i, double)) = clicked {
            self.sel = i;
            if double {
                get = true;
            }
        }
        if get {
            self.ff_get(st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_says_who_charted_it_and_what_it_has() {
        let s = Song {
            title: "Copper Summer".into(),
            artist: "The Paper Kites Club".into(),
            album: "Tidewater".into(),
            year: Some(2019),
            chart_author: "lowendlou".into(),
            parts: vec!["lead".into(), "bass".into()],
            file_size_bytes: Some(11_800_000),
            ..Default::default()
        };
        assert_eq!(
            sub_line(&s),
            "The Paper Kites Club  \u{b7}  Tidewater (2019)  \u{b7}  charted by lowendlou"
        );
        assert_eq!(parts_words(&s.parts), "Lead, Bass");
        let row = Row {
            song: s.clone(),
            have: None,
        };
        assert_eq!(state_of(&row), State::New(size_words(11_800_000)));
        assert_eq!(state_of(&Row { have: Some(3), ..row }), State::InLibrary);
        // no album, no charter: what there is
        let bare = Song {
            title: "X".into(),
            year: Some(2001),
            uploader: "someone".into(),
            ..Default::default()
        };
        assert_eq!(sub_line(&bare), "2001  \u{b7}  charted by someone");
    }
}
