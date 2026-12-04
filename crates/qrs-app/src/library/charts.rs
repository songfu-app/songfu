//! Add iReal Pro chord charts (new in this fork, plan item 16): a panel over the library. Paste iReal Pro links, or
//! a page's address, or drop a saved page on the window; pick from the charts found and add them as chord-chart
//! songs (`qrs_formats::ireal`).
//!
//! A page address is fetched once, with an honest client name, and only the links on that page are read: none is
//! followed. Nothing else is fetched. The charts are written into the songs folder's `Chord charts` folder.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use egui::{Align2, Event, Key, Rect, Sense, Ui, Vec2, pos2, vec2};
use qrs_formats::ireal::{self, Chart, ChordPart, Playlist};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::{pixels, px};
use qrs_ui::widgets::{ButtonStyle, button, button_width, interact};

use super::{LibView, centery, ipx, scale, trunc_px, txt};
use crate::state::AppState;

/// Rows on show at once.
const ROWS: usize = 8;
/// The most a page may be (a playlist page with every set on it is about 1 MB).
const MAX_PAGE: u64 = 8 << 20;
/// The folder in the songs folder the charts go in.
pub const INTO: &str = "Chord charts";
/// How many times the form is played when a chart doesn't say.
pub const CHORUSES: u32 = 3;
/// iReal Pro's own page of playlists, offered to browse when the panel opens.
pub const ESSENTIAL: &str = "https://www.irealpro.com/main-playlists/";
/// The playlists on that page (name as the page and its links give it, songs, what is in it), checked 2026-12-02.
pub const LISTS: [(&str, usize, &str); 6] = [
    ("Jazz 1460", 1460, "Jazz standards"),
    ("Brazilian 220", 220, "Bossa nova, samba and choro"),
    ("Latin 50", 50, "Latin jazz and salsa"),
    ("Blues 50", 54, "Blues in many keys and feels"),
    ("Pop 400", 403, "Pop and rock songs"),
    ("Country 50", 50, "Country songs"),
];

/// Where reading what was given is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load {
    #[default]
    Idle,
    Fetching(String),
    Failed(String),
    /// The charts found: each with its playlist's name.
    Found(Vec<(Chart, Option<String>)>),
}

pub struct Charts {
    /// What is typed: the links or the address first, then words to narrow the list.
    pub query: String,
    pub load: Arc<Mutex<Load>>,
    /// Charts picked, by their place in the list found.
    pub picked: BTreeSet<usize>,
    /// The row lit, among those shown.
    pub sel: usize,
    /// The first row shown.
    pub top: usize,
    /// Songs refused by the reader, said under the list.
    pub refused: usize,
    /// Where the charts go (the songs folder's `Chord charts`), to say which are there already.
    pub into: Option<std::path::PathBuf>,
    /// A recording the chart picked is laid on, instead of becoming a song of its own: (its title, its pack).
    pub target: Option<(String, std::path::PathBuf)>,
    /// The playlist being browsed (one of `LISTS`), when one was picked from the list.
    pub browsing: Option<String>,
    /// The playlist lit in the list to browse.
    pub list_sel: usize,
    /// Where iReal Pro's page is kept once fetched, so it is fetched only once.
    pub saved: Option<std::path::PathBuf>,
}

impl Charts {
    pub fn new(into: Option<std::path::PathBuf>) -> Charts {
        Charts {
            query: String::new(),
            load: Arc::default(),
            picked: BTreeSet::new(),
            sel: 0,
            top: 0,
            refused: 0,
            into,
            target: None,
            browsing: None,
            list_sel: 0,
            saved: None,
        }
    }

    /// Show one of iReal Pro's playlists: from the page kept on disk, else fetched once (off the UI thread) and kept.
    pub fn browse(&mut self, name: &str, ctx: egui::Context) {
        self.browsing = Some(name.to_string());
        self.query.clear();
        self.picked.clear();
        self.sel = 0;
        self.top = 0;
        self.refused = 0;
        let name = name.to_string();
        if let Some(text_) = self.saved.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
            *self.load.lock().unwrap_or_else(|e| e.into_inner()) = one_list(ireal::read_links(&text_), &name);
            return;
        }
        *self.load.lock().unwrap_or_else(|e| e.into_inner()) = Load::Fetching(ESSENTIAL.to_string());
        let (slot, saved) = (self.load.clone(), self.saved.clone());
        std::thread::spawn(move || {
            let got = match fetch_text(ESSENTIAL) {
                Ok(body) => {
                    let lists = ireal::read_links(&body);
                    if !lists.is_empty()
                        && let Some(f) = &saved
                    {
                        let _ = f.parent().map(std::fs::create_dir_all);
                        let _ = std::fs::write(f, &body);
                    }
                    one_list(lists, &name)
                }
                Err(e) => Load::Failed(e),
            };
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = got;
            ctx.request_repaint();
        });
    }

    /// Back to the list of playlists.
    pub fn back(&mut self) {
        self.browsing = None;
        self.query.clear();
        self.picked.clear();
        self.refused = 0;
        *self.load.lock().unwrap_or_else(|e| e.into_inner()) = Load::Idle;
    }

    fn state(&self) -> Load {
        self.load.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Charts read from some text: the list is shown, and the box is for words to narrow it from now on.
    pub fn take_text(&mut self, text_: &str) -> bool {
        let lists = ireal::read_links(text_);
        if lists.is_empty() {
            return false;
        }
        self.refused = lists.iter().map(|l| l.refused.len()).sum();
        *self.load.lock().unwrap_or_else(|e| e.into_inner()) = Load::Found(flatten(lists));
        self.query.clear();
        self.picked.clear();
        self.sel = 0;
        self.top = 0;
        true
    }

    /// The charts found that match the words typed: (their place in the list found, the chart, its playlist).
    pub fn shown(&self) -> Vec<(usize, Chart, Option<String>)> {
        let Load::Found(all) = self.state() else {
            return Vec::new();
        };
        let words: Vec<String> = self
            .query
            .to_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        all.into_iter()
            .enumerate()
            .filter(|(_, (c, _))| {
                let hay =
                    format!("{} {} {}", c.title_display(), c.composer_display(), c.style).to_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .map(|(i, (c, l))| (i, c, l))
            .collect()
    }

    /// The chart is in the songs folder already.
    pub fn have(&self, c: &Chart) -> bool {
        self.into
            .as_ref()
            .is_some_and(|d| ireal::feedpak_path(c, d).exists())
    }
}

/// One playlist's songs from those read off a page, by its name.
fn one_list(lists: Vec<Playlist>, name: &str) -> Load {
    let lists: Vec<Playlist> = lists
        .into_iter()
        .filter(|l| l.name.as_deref() == Some(name))
        .collect();
    if lists.is_empty() {
        return Load::Failed(format!("iReal Pro's page has no playlist called {name} any more"));
    }
    Load::Found(flatten(lists))
}

fn flatten(lists: Vec<Playlist>) -> Vec<(Chart, Option<String>)> {
    lists
        .into_iter()
        .flat_map(|l| {
            let name = l.name.clone();
            l.songs.into_iter().map(move |c| (c, name.clone()))
        })
        .collect()
}

/// A page's address, typed or pasted.
pub fn is_address(s: &str) -> bool {
    let s = s.trim();
    (s.starts_with("https://") || s.starts_with("http://")) && !s.contains(char::is_whitespace)
}

/// Fetch one page and read its links (none followed). Blocks: call it off the UI thread.
pub fn fetch_page(url: &str) -> Result<Vec<Playlist>, String> {
    let lists = ireal::read_links(&fetch_text(url)?);
    if lists.is_empty() {
        return Err("that page has no iReal Pro links on it".into());
    }
    Ok(lists)
}

/// Fetch one page's text, with an honest client name. Blocks: call it off the UI thread.
fn fetch_text(url: &str) -> Result<String, String> {
    use std::io::Read;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent(format!(
            "SongFu/{} (reads iReal Pro links on one page)",
            env!("CARGO_PKG_VERSION")
        ))
        .build()
        .into();
    let r = agent
        .get(url.trim())
        .call()
        .map_err(|e| format!("the page didn't answer ({e})"))?;
    let mut body = String::new();
    r.into_body()
        .into_with_config()
        .limit(MAX_PAGE)
        .reader()
        .read_to_string(&mut body)
        .map_err(|e| format!("the page couldn't be read ({e})"))?;
    Ok(body)
}

/// A one-line description of a chart: "John Coltrane  ·  Medium Up Swing  ·  F".
pub fn about(c: &Chart, list: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let who = c.composer_display();
    if !who.is_empty() {
        parts.push(who);
    }
    if !c.style.is_empty() {
        parts.push(c.style.clone());
    }
    if !c.key.is_empty() {
        parts.push(c.key.replace('-', " minor"));
    }
    if let Some(l) = list {
        parts.push(l.to_string());
    }
    parts.join("  \u{b7}  ")
}

/// Write charts as songs into `into`. (how many were added, what went wrong with the others)
pub fn add_charts(charts: &[Chart], into: &std::path::Path) -> (usize, Vec<String>) {
    let mut added = 0;
    let mut why = Vec::new();
    for c in charts {
        let choruses = if c.repeats > 0 { c.repeats } else { CHORUSES };
        match ChordPart::new(c, c.bpm as f64, choruses).and_then(|p| ireal::write_feedpak(&p, into)) {
            Ok(_) => added += 1,
            Err(e) => why.push(format!("{}: {e}", c.title_display())),
        }
    }
    (added, why)
}

impl LibView {
    /// Open the panel; `text_`: links to read at once (a dropped page, a paste).
    pub fn open_charts(&mut self, st: &mut AppState, text_: Option<&str>) {
        let into = crate::addsong::songs_dir(st).ok().map(|d| d.join(INTO));
        let mut c = Charts::new(into);
        c.saved = Some(st.data.root.join("ireal").join("main-playlists.html"));
        if let Some(t_) = text_ {
            c.take_text(t_);
        }
        self.charts = Some(c);
    }

    /// Enter: read what was typed (links, or a page to fetch), else add the charts picked (or the one lit).
    fn charts_enter(&mut self, st: &mut AppState) {
        let Some(c) = &mut self.charts else { return };
        match c.state() {
            Load::Found(_) => self.charts_add(st),
            Load::Fetching(_) => {}
            _ => {
                let q = c.query.trim().to_string();
                if q.is_empty() {
                    if c.browsing.is_none() {
                        let name = LISTS[c.list_sel.min(LISTS.len() - 1)].0;
                        c.browse(name, st.ctx.clone());
                    }
                    return;
                }
                if is_address(&q) {
                    *c.load.lock().unwrap_or_else(|e| e.into_inner()) = Load::Fetching(q.clone());
                    let (slot, ctx) = (c.load.clone(), st.ctx.clone());
                    std::thread::spawn(move || {
                        let got = match fetch_page(&q) {
                            Ok(lists) => Load::Found(flatten(lists)),
                            Err(e) => Load::Failed(e),
                        };
                        *slot.lock().unwrap_or_else(|e| e.into_inner()) = got;
                        ctx.request_repaint();
                    });
                    c.query.clear();
                } else if !c.take_text(&q) {
                    *c.load.lock().unwrap_or_else(|e| e.into_inner()) = Load::Failed(
                        "No iReal Pro links in that. Paste the links themselves, or a page's address.".into(),
                    );
                }
            }
        }
    }

    /// Open the panel to lay a chart on song `g` (a recording with its beats found).
    pub fn open_charts_on(&mut self, st: &mut AppState, g: usize) {
        let e = st.song(g).clone();
        let path = std::path::PathBuf::from(&e.path);
        if !e.is_feedpak() || !path.exists() {
            st.say("A chart can be laid on a feedpak song: one added from audio, or found online");
            return;
        }
        let mut c = Charts::new(None);
        c.target = Some((e.display_title(), path));
        self.charts = Some(c);
    }

    /// Lay the chart lit on the target recording: its first bar on the recording's first, as many choruses as fit.
    fn charts_lay(&mut self, st: &mut AppState) {
        let Some(c) = &self.charts else { return };
        let Some((title, pack)) = c.target.clone() else {
            return;
        };
        let Some((_, chart, _)) = c.shown().get(c.sel).cloned() else {
            return;
        };
        let beats = match qrs_formats::feedpak::FeedpakPackage::open(&pack) {
            Ok(mut pk) => pk.found_beats(),
            Err(e) => {
                st.say_error(format!("Couldn't open {title}: {e}"));
                return;
            }
        };
        // (its chords as the song's harmony track too, over the tab and the staff, unless that's switched off)
        let with_harmony = st.config.bool(crate::player::harmony::KEY_LAY, true);
        let laid = ireal::ChordPart::on_beats(&chart, &beats, ireal::Pairing::default(), 0)
            .and_then(|p| ireal::lay_feedpak(&p, &beats, &pack, with_harmony).map(|w| (p, w)));
        match laid {
            Ok((p, wrote)) => {
                st.rescan();
                let kept = if wrote == Some(qrs_formats::harmony::Wrote::KeptTheSongs) {
                    " The song's own chords over the tab are kept."
                } else {
                    ""
                };
                st.say(format!(
                    "{} laid on {title}: {} bars, {} chorus{}. Open its Chords part to see it, move it, and pick real or synth.{kept}",
                    chart.title_display(),
                    p.bars.len(),
                    p.choruses,
                    if p.choruses == 1 { "" } else { "es" }
                ));
                self.charts = None;
            }
            Err(e) => st.say_error(format!("Not laid on {title}: {e}")),
        }
    }

    fn charts_add(&mut self, st: &mut AppState) {
        if self.charts.as_ref().is_some_and(|c| c.target.is_some()) {
            self.charts_lay(st);
            return;
        }
        let Some(c) = &self.charts else { return };
        let shown = c.shown();
        let Load::Found(all) = c.state() else { return };
        let pick: Vec<Chart> = if c.picked.is_empty() {
            shown
                .get(c.sel)
                .map(|(_, ch, _)| ch.clone())
                .into_iter()
                .collect()
        } else {
            c.picked
                .iter()
                .filter_map(|&i| all.get(i).map(|x| x.0.clone()))
                .collect()
        };
        let pick: Vec<Chart> = pick.into_iter().filter(|ch| !c.have(ch)).collect();
        if pick.is_empty() {
            st.say("Those are in your library already");
            return;
        }
        let into = match crate::addsong::songs_dir(st) {
            Ok(d) => d.join(INTO),
            Err(e) => {
                st.say_error(e);
                return;
            }
        };
        let (added, why) = add_charts(&pick, &into);
        if added > 0 {
            st.rescan();
        }
        match (added, why.first()) {
            (0, Some(w)) => st.say_error(w.clone()),
            (n, None) => st.say(format!(
                "{n} chord chart{} added to {}",
                if n == 1 { "" } else { "s" },
                into.display()
            )),
            (n, Some(w)) => st.say(format!("{n} added; {} not: {w}", why.len())),
        }
        self.charts = None;
    }

    pub(super) fn handle_charts(&mut self, st: &mut AppState, ev: &Event) {
        let Some(c) = &mut self.charts else { return };
        let found = matches!(c.state(), Load::Found(_));
        match ev {
            Event::Text(s) => {
                for ch in s.chars().filter(|ch| !ch.is_control()) {
                    // (with the list up, Space picks the row lit; else it is typed)
                    if ch == ' ' && found && c.query.is_empty() {
                        continue;
                    }
                    if c.query.chars().count() < 4000 {
                        c.query.push(ch);
                    }
                }
                c.sel = 0;
                c.top = 0;
            }
            Event::Paste(s) => {
                // pasted links are read at once; anything else is typed
                if !c.take_text(s) {
                    let room = 4000usize.saturating_sub(c.query.chars().count());
                    c.query.extend(s.chars().filter(|ch| !ch.is_control()).take(room));
                }
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let n = c.shown().len();
                let lists_up = matches!(c.state(), Load::Idle) && c.query.is_empty() && c.browsing.is_none();
                match key {
                    Key::Backspace if c.query.is_empty() && c.browsing.is_some() => c.back(),
                    Key::Backspace => {
                        c.query.pop();
                    }
                    Key::Escape if c.browsing.is_some() => c.back(),
                    Key::Escape => self.charts = None,
                    Key::ArrowDown if lists_up => c.list_sel = (c.list_sel + 1).min(LISTS.len() - 1),
                    Key::ArrowUp if lists_up => c.list_sel = c.list_sel.saturating_sub(1),
                    Key::ArrowDown if n > 0 => c.sel = (c.sel + 1).min(n - 1),
                    Key::ArrowUp if n > 0 => c.sel = c.sel.saturating_sub(1),
                    Key::Space if found && c.query.is_empty() => {
                        if let Some((i, _, _)) = c.shown().get(c.sel) {
                            if !c.picked.remove(i) {
                                c.picked.insert(*i);
                            }
                        }
                    }
                    Key::A if modifiers.command && found => {
                        let all: Vec<usize> = c.shown().iter().map(|x| x.0).collect();
                        if all.iter().all(|i| c.picked.contains(i)) {
                            c.picked.clear();
                        } else {
                            c.picked.extend(all);
                        }
                    }
                    Key::Enter => self.charts_enter(st),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub(super) fn draw_charts(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        let Some(c) = &mut self.charts else { return };
        let th = t();
        let ctx = st.ctx.clone();
        let s = scale();
        let (w, h) = (ipx(area.width()), ipx(area.height()));
        let pad = px(28.0);
        let pw = trunc_px((760.0 * s).min(w - 40.0 * s));
        let row_h = px(54.0);
        let list_h = ROWS as f32 * row_h + px(16.0);
        let ph = pad + px(30.0) + px(18.0) + px(52.0) + px(14.0) + list_h + px(16.0) + px(48.0) + pad;
        let panel = Rect::from_min_size(
            area.min
                + vec2(
                    pixels(((w - ipx(pw)) / 2.0).floor() as f32),
                    pixels(ipx(px(16.0)).max(((h - ipx(ph)) / 2.0).floor()) as f32),
                ),
            vec2(pw, ph),
        );
        let outside = Self::modal(ui, area, panel, "charts");
        let p = ui.painter().clone();
        paint::floating(&p, panel, Some(28.0));
        let (x, wd) = (panel.min.x + pad, pw - 2.0 * pad);
        let state = c.state();
        let found = matches!(state, Load::Found(_));
        let title_ = match (&c.target, &c.browsing) {
            (Some((t_, _)), _) => format!("A chord chart on {t_}"),
            (None, Some(name)) => format!("Add chord charts  \u{203a}  {name}"),
            (None, None) => "Add chord charts".to_string(),
        };
        txt(
            &p,
            &title_,
            pos2(x, panel.min.y + pad),
            22.0,
            th.text,
            800,
            Align2::LEFT_TOP,
            Some(wd * 0.6),
        );
        let shown = c.shown();
        let total = match &state {
            Load::Found(all) => all.len(),
            _ => 0,
        };
        if found {
            let note = if c.picked.is_empty() {
                format!("{total} found  \u{b7}  Space picks, Ctrl+A all shown")
            } else {
                format!("{} picked of {total}", c.picked.len())
            };
            txt(
                &p,
                &note,
                pos2(panel.max.x - pad, panel.min.y + pad + px(8.0)),
                13.0,
                th.caption,
                600,
                Align2::RIGHT_TOP,
                Some(wd * 0.55),
            );
        }
        let mut y = panel.min.y + pad + px(30.0) + px(18.0);
        // the box: links or an address, then words to narrow the list
        let boxr = Rect::from_min_size(pos2(x, y), vec2(wd, px(52.0)));
        paint::inset(&p, boxr, Some(16.0), 3.0, Fill::Base);
        paint::ring(&p, boxr, Some(16.0), 2.0, th.accent, true);
        let start = boxr.min.x + px(18.0);
        let hint = if found {
            "words to narrow the list: a title, a composer, a style"
        } else {
            "paste iReal Pro links or a page's address, or pick a playlist below"
        };
        let typed = if c.query.is_empty() {
            txt(
                &p,
                hint,
                pos2(start + px(8.0), centery(boxr)),
                16.0,
                th.caption,
                500,
                Align2::LEFT_CENTER,
                Some(boxr.width() - px(44.0)),
            );
            Rect::from_min_size(pos2(start, centery(boxr)), Vec2::ZERO)
        } else {
            // (a long paste shows its end)
            let shown_q: String = if c.query.chars().count() > 70 {
                let n = c.query.chars().count();
                format!("\u{2026}{}", c.query.chars().skip(n - 69).collect::<String>())
            } else {
                c.query.clone()
            };
            txt(
                &p,
                &shown_q,
                pos2(start, centery(boxr)),
                17.0,
                th.text,
                600,
                Align2::LEFT_CENTER,
                Some(boxr.width() - px(40.0)),
            )
        };
        text::caret(&p, typed, start, centery(boxr), 17.0, th.accent);
        y = boxr.max.y + px(14.0);
        let list = Rect::from_min_size(pos2(x, y), vec2(wd, list_h));
        paint::well(&p, list, 20.0);
        let lines = |text_: &str, colour, weight: u16| {
            let st_ = Style::new(15.0, weight, colour);
            let mut ly = list.min.y + px(22.0);
            for line in text::wrap(&ctx, text_, st_, wd - px(48.0)) {
                ly = text::draw(
                    &p,
                    &line,
                    pos2(list.min.x + px(24.0), ly),
                    Align2::LEFT_TOP,
                    st_,
                    None,
                )
                .max
                .y + px(2.0);
            }
            ly
        };
        let mut clicked: Option<(usize, bool)> = None;
        let mut open_list: Option<&str> = None;
        match &state {
            Load::Idle if !c.query.is_empty() => {
                lines(
                    "Paste one or more iReal Pro links (irealb:// or irealbook://), a playlist's link, or the address of \
                     a page that has them: only that page is read, and none of its links is followed. Or drop a saved \
                     page on the window.",
                    th.caption,
                    500,
                );
            }
            Load::Idle => {
                // iReal Pro's own playlists, to browse
                txt(
                    &p,
                    "iReal Pro's Essential Playlists",
                    pos2(list.min.x + px(24.0), list.min.y + px(14.0)),
                    13.0,
                    th.caption,
                    700,
                    Align2::LEFT_TOP,
                    None,
                );
                let top = list.min.y + px(40.0);
                for (k, (name, songs, what)) in LISTS.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(list.min.x + px(8.0), top + k as f32 * row_h),
                        vec2(wd - px(16.0), row_h - px(4.0)),
                    );
                    let resp = interact(ui, r, ("chart-list", k), Sense::click());
                    let on = k == c.list_sel;
                    if on {
                        paint::raised(&p, r, Some(14.0), 4.0, Fill::Base, 0.0);
                    } else if resp.hovered() {
                        paint::raised(&p, r, Some(14.0), 2.0, Fill::Base, 0.0);
                    }
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        c.list_sel = k;
                        open_list = Some(name);
                    }
                    let mid = centery(r) + px(1.0);
                    let tx = r.min.x + px(20.0);
                    txt(
                        &p,
                        name,
                        pos2(tx, mid),
                        15.0,
                        if on { th.accent_ink } else { th.text },
                        800,
                        Align2::LEFT_BOTTOM,
                        Some(r.width() * 0.6),
                    );
                    txt(
                        &p,
                        what,
                        pos2(tx, mid),
                        13.0,
                        th.caption,
                        500,
                        Align2::LEFT_TOP,
                        Some(r.width() * 0.6),
                    );
                    txt(
                        &p,
                        &format!("{songs} songs  \u{203a}"),
                        pos2(r.max.x - px(16.0), centery(r)),
                        13.0,
                        th.caption,
                        600,
                        Align2::RIGHT_CENTER,
                        None,
                    );
                }
            }
            Load::Fetching(url) => {
                lines(&format!("Reading {url}\u{2026}"), th.caption, 500);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Load::Failed(why) => {
                lines(why, th.miss, 600);
            }
            Load::Found(_) => {
                if shown.is_empty() {
                    lines("No chart matches those words.", th.caption, 500);
                }
                c.sel = c.sel.min(shown.len().saturating_sub(1));
                let long = shown.len() > ROWS;
                // the scroll bar: drag the thumb, or click the track to jump there
                let mut bar = None;
                if long {
                    let track = Rect::from_min_max(
                        pos2(list.max.x - px(15.0), list.min.y + px(12.0)),
                        pos2(list.max.x - px(9.0), list.max.y - px(28.0)),
                    );
                    let resp = interact(
                        ui,
                        Rect::from_min_max(
                            pos2(track.min.x - px(5.0), track.min.y),
                            pos2(track.max.x + px(5.0), track.max.y),
                        ),
                        "chart-scroll",
                        Sense::click_and_drag(),
                    );
                    let (th_h, _) = thumb_size(track.height(), shown.len());
                    if (resp.dragged() || resp.clicked())
                        && let Some(at) = resp.interact_pointer_pos()
                    {
                        c.top = top_at(at.y - track.min.y, track.height(), shown.len());
                        c.sel = c.sel.clamp(c.top, c.top + ROWS - 1);
                    }
                    let hot = resp.hovered() || resp.dragged();
                    if hot {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    bar = Some((track, th_h, hot));
                }
                if c.sel < c.top {
                    c.top = c.sel;
                } else if c.sel >= c.top + ROWS {
                    c.top = c.sel + 1 - ROWS;
                }
                for (k, (i, chart, list_name)) in shown.iter().enumerate().skip(c.top).take(ROWS) {
                    let row = k - c.top;
                    let r = Rect::from_min_size(
                        pos2(list.min.x + px(8.0), list.min.y + px(8.0) + row as f32 * row_h),
                        vec2(wd - px(16.0) - if long { px(14.0) } else { 0.0 }, row_h - px(4.0)),
                    );
                    let resp = interact(ui, r, ("chart-row", *i), Sense::click());
                    let on = k == c.sel;
                    if on {
                        paint::raised(&p, r, Some(14.0), 4.0, Fill::Base, 0.0);
                    } else if resp.hovered() {
                        paint::raised(&p, r, Some(14.0), 2.0, Fill::Base, 0.0);
                    }
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        clicked = Some((k, resp.double_clicked()));
                    }
                    let have = c.have(chart);
                    // the box: picked, or there already
                    let bx = Rect::from_center_size(
                        pos2(r.min.x + px(22.0), centery(r)),
                        vec2(px(18.0), px(18.0)),
                    );
                    paint::inset(&p, bx, Some(5.0), 2.0, Fill::Base);
                    if c.picked.contains(i) || have {
                        p.circle_filled(bx.center(), px(5.0), if have { th.caption } else { th.accent });
                    }
                    let mid = centery(r) + px(1.0);
                    let tx = r.min.x + px(44.0);
                    let tag = if have { "in your library" } else { "" };
                    let tag_w = if have {
                        text::width(&ctx, tag, Style::new(12.0, 600, th.caption)) + px(12.0)
                    } else {
                        0.0
                    };
                    txt(
                        &p,
                        &chart.title_display(),
                        pos2(tx, mid),
                        15.0,
                        if on { th.accent_ink } else { th.text },
                        800,
                        Align2::LEFT_BOTTOM,
                        Some(r.max.x - tx - px(16.0) - tag_w),
                    );
                    txt(
                        &p,
                        &about(
                            chart,
                            if c.browsing.is_some() {
                                None
                            } else {
                                list_name.as_deref()
                            },
                        ),
                        pos2(tx, mid),
                        13.0,
                        th.caption,
                        500,
                        Align2::LEFT_TOP,
                        Some(r.max.x - tx - px(16.0) - tag_w),
                    );
                    if have {
                        txt(
                            &p,
                            tag,
                            pos2(r.max.x - px(14.0), centery(r)),
                            12.0,
                            th.caption,
                            600,
                            Align2::RIGHT_CENTER,
                            None,
                        );
                    }
                }
                if let Some((track, th_h, hot)) = bar {
                    let span = (track.height() - th_h).max(1.0);
                    let max_top = shown.len() - ROWS;
                    let y = track.min.y + span * c.top.min(max_top) as f32 / max_top as f32;
                    p.rect_filled(track, px(3.0), th.tick.gamma_multiply(0.35));
                    let thumb = Rect::from_min_size(pos2(track.min.x, y), vec2(track.width(), th_h));
                    paint::pill(&p, thumb, if hot { th.text_2 } else { th.tick });
                }
                if long {
                    txt(
                        &p,
                        &format!(
                            "{}-{} of {}",
                            c.top + 1,
                            (c.top + ROWS).min(shown.len()),
                            shown.len()
                        ),
                        pos2(list.max.x - px(9.0), list.max.y - px(6.0)),
                        11.0,
                        th.caption,
                        600,
                        Align2::RIGHT_BOTTOM,
                        None,
                    );
                }
            }
        }
        // the wheel scrolls the list
        if found && ui.rect_contains_pointer(list) {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            if dy.abs() > 0.5 {
                let step = if dy < 0.0 { 1 } else { -1 };
                let n = shown.len();
                c.top = (c.top as i64 + step).clamp(0, n.saturating_sub(ROWS) as i64) as usize;
                c.sel = c.sel.clamp(c.top, (c.top + ROWS - 1).min(n.saturating_sub(1)));
            }
        }
        // the keys
        let by = list.max.y + px(16.0);
        let style = ButtonStyle {
            size: 14.0,
            r: Some(14.0),
            ..Default::default()
        };
        let lists_up = matches!(state, Load::Idle) && c.query.is_empty() && c.browsing.is_none();
        let yes = if lists_up {
            "Open".to_string()
        } else if !found {
            "Read".to_string()
        } else if c.target.is_some() {
            "Lay it on the song".to_string()
        } else if c.picked.is_empty() {
            "Add this one".to_string()
        } else {
            format!("Add {}", c.picked.len())
        };
        let ow = button_width(&ctx, &yes, "Enter", 14.0, false);
        let no = if c.browsing.is_some() { "Back" } else { "Close" };
        let cw = button_width(&ctx, no, "Esc", 14.0, false);
        let ok = Rect::from_min_size(pos2(panel.max.x - pad - ow, by), vec2(ow, px(48.0)));
        let cancel = Rect::from_min_size(pos2(ok.min.x - px(12.0) - cw, by), vec2(cw, px(48.0)));
        let mut act: Option<&str> = None;
        if button(ui, cancel, "charts-no", no, "Esc", style).clicked() {
            act = Some("no");
        }
        let can = if found {
            !shown.is_empty()
        } else if lists_up {
            true
        } else {
            !c.query.trim().is_empty()
        };
        if button(
            ui,
            ok,
            "charts-yes",
            &yes,
            "Enter",
            ButtonStyle {
                primary: can,
                enabled: can,
                ..style
            },
        )
        .clicked()
        {
            act = Some("yes");
        }
        // laying on a recording: the chords over its tab and staff too, or not (config `chart_harmony`)
        let mut harmony_click = false;
        if c.target.is_some() && c.refused == 0 {
            let on = st.config.bool(crate::player::harmony::KEY_LAY, true);
            let label = "Also show the chords on the tab and staff";
            let st_ = Style::new(13.0, 600, if on { th.text_2 } else { th.caption });
            let lw = text::width(&ctx, label, st_).min(cancel.min.x - x - px(44.0));
            let r = Rect::from_min_size(pos2(x, by + px(10.0)), vec2(px(28.0) + lw, px(28.0)));
            let resp = interact(ui, r, "charts-harmony", Sense::click());
            let bx = Rect::from_center_size(pos2(x + px(10.0), centery(r)), vec2(px(18.0), px(18.0)));
            paint::inset(&p, bx, Some(5.0), 2.0, Fill::Base);
            if on {
                p.circle_filled(bx.center(), px(5.0), th.accent);
            }
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            txt(
                &p,
                label,
                pos2(x + px(28.0), centery(r)),
                13.0,
                if on { th.text_2 } else { th.caption },
                600,
                Align2::LEFT_CENTER,
                Some(lw + px(2.0)),
            );
            harmony_click = resp.clicked();
        }
        let foot = if c.target.is_some() && c.refused == 0 {
            String::new()
        } else if c.refused > 0 {
            format!(
                "{} chart{} couldn't be read",
                c.refused,
                if c.refused == 1 { "" } else { "s" }
            )
        } else if found {
            "Each becomes a song in Chord charts, in your songs folder".to_string()
        } else if lists_up {
            "From irealpro.com/main-playlists, read once and kept".to_string()
        } else {
            String::new()
        };
        txt(
            &p,
            &foot,
            pos2(x, by + px(24.0)),
            13.0,
            th.caption,
            500,
            Align2::LEFT_CENTER,
            Some(cancel.min.x - x - px(12.0)),
        );
        // -- what was clicked
        if let Some(name) = open_list {
            if let Some(c) = &mut self.charts {
                c.browse(name, ctx.clone());
            }
            return;
        }
        if harmony_click {
            let k = crate::player::harmony::KEY_LAY;
            let on = !st.config.bool(k, true);
            st.config.set(k, on);
            st.save_config();
        }
        if let Some((k, double)) = clicked {
            if let Some(c) = &mut self.charts {
                c.sel = k;
                if let Some((i, _, _)) = c.shown().get(k)
                    && !double
                    && !c.picked.remove(i)
                {
                    c.picked.insert(*i);
                }
            }
            if double {
                self.charts_add(st);
                return;
            }
        }
        match act {
            Some("yes") => self.charts_enter(st),
            Some("no") => match &mut self.charts {
                Some(c) if c.browsing.is_some() => c.back(),
                _ => self.charts = None,
            },
            _ if outside => self.charts = None,
            _ => {}
        }
    }
}

/// The scroll bar's thumb for `n` charts in a track `track_h` tall: (its height, the room it moves in).
fn thumb_size(track_h: f32, n: usize) -> (f32, f32) {
    let h = (track_h * ROWS as f32 / n.max(1) as f32).clamp(px(24.0).min(track_h), track_h);
    (h, (track_h - h).max(1.0))
}

/// The first row shown when the pointer is `y` down a track `track_h` tall (the thumb's middle follows it).
fn top_at(y: f32, track_h: f32, n: usize) -> usize {
    let max_top = n.saturating_sub(ROWS);
    let (h, span) = thumb_size(track_h, n);
    let f = ((y - h / 2.0) / span).clamp(0.0, 1.0);
    (f * max_top as f32).round() as usize
}

/// Screenshots: the panel with a list of made-up charts ("72i_charts_<what>").
pub fn staged(what: &str) -> Charts {
    let mut c = Charts::new(None);
    if what == "empty" {
        return c;
    }
    let chart = |title: &str, composer: &str, style: &str, key: &str| Chart {
        title: title.into(),
        composer: composer.into(),
        style: style.into(),
        key: key.into(),
        comp_style: String::new(),
        bpm: 0,
        repeats: 0,
        progression: "[T44C^7 |A-7 |D-7 |G7 Z".into(),
    };
    let list = Some("Made-up Set".to_string());
    let all = vec![
        (
            chart("Blue Example", "Tester Ann", "Medium Swing", "F"),
            list.clone(),
        ),
        (
            chart("Example Bossa", "Tester Bo", "Bossa Nova", "D-"),
            list.clone(),
        ),
        (
            chart("Made Up Waltz, The", "Tester Cy", "Waltz", "Bb"),
            list.clone(),
        ),
        (
            chart("Practice Ballad", "Tester Di", "Ballad", "Eb"),
            list.clone(),
        ),
        (
            chart("Rhythm Example", "Tester Ed", "Up Tempo Swing", "Bb"),
            list.clone(),
        ),
        (chart("Slow Example", "Tester Fay", "Slow Swing", "C"), list),
    ];
    *c.load.lock().unwrap() = Load::Found(all);
    if what == "picked" {
        c.picked.extend([0, 2]);
        c.sel = 2;
    }
    if what == "browse" {
        c.browsing = Some("Made-up Set".into());
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINKS: &str = "<html><body>\
        <a href=\"irealbook://Made Up One=Tester Ann=Ballad=C=n=[T44C^7 |A-7 |D-7 |G7 Z\">one</a>\
        <a href=\"https://example.com/elsewhere\">a link not followed</a>\
        <a href=\"irealbook://Made Up Two=Tester Bo=Bossa Nova=F=n=[T44F^7 |G-7 C7 Z=Two Set\">two</a>\
        </body></html>";

    #[test]
    fn a_pages_links_are_read_and_narrowed() {
        let mut c = Charts::new(None);
        // only the iReal Pro links on the page: nothing else is fetched or followed (read_links reads text only)
        assert!(c.take_text(LINKS));
        let shown = c.shown();
        assert_eq!(
            shown.iter().map(|x| x.1.title.as_str()).collect::<Vec<_>>(),
            ["Made Up One", "Made Up Two"]
        );
        assert_eq!(shown[1].2.as_deref(), Some("Two Set"));
        c.query = "bossa".into();
        assert_eq!(c.shown().iter().map(|x| x.0).collect::<Vec<_>>(), [1]);
        c.query = "tester nothing".into();
        assert!(c.shown().is_empty());
        // text with no links isn't taken
        assert!(!Charts::new(None).take_text("just some words"));
        assert!(is_address(" https://www.irealpro.com/main-playlists/ ") && !is_address("irealb://x"));
    }

    #[test]
    fn a_playlist_is_browsed_from_the_kept_page_without_a_fetch() {
        let dir = std::env::temp_dir().join(format!("qrs-browse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let page = dir.join("main-playlists.html");
        // two playlists on the kept page, made up for the test
        std::fs::write(
            &page,
            "<a href=\"irealbook://Made Up One=Tester Ann=Ballad=C=n=[T44C^7 |A-7 |D-7 |G7 Z=Made Up Two=Tester Bo=Bossa Nova=F=n=[T44F^7 |G-7 C7 Z=Two Set\">a</a>\
             <a href=\"irealbook://Made Up Three=Tester Cy=Waltz=Bb=n=[T34Bb^7 |Eb7 Z=Other Set\">b</a>",
        )
        .unwrap();
        let mut c = Charts::new(None);
        c.saved = Some(page);
        c.browse("Two Set", egui::Context::default());
        // read from disk at once: no fetch was started
        assert_eq!(
            c.shown().iter().map(|x| x.1.title.as_str()).collect::<Vec<_>>(),
            ["Made Up One", "Made Up Two"]
        );
        assert_eq!(c.browsing.as_deref(), Some("Two Set"));
        c.query = "bossa".into();
        assert_eq!(c.shown().len(), 1);
        c.back();
        assert!(c.browsing.is_none() && c.query.is_empty() && c.state() == Load::Idle);
        c.browse("No Such Set", egui::Context::default());
        assert!(matches!(c.state(), Load::Failed(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_scroll_bar_reaches_both_ends_of_a_long_list() {
        let n = 1460;
        assert_eq!(top_at(0.0, 400.0, n), 0);
        assert_eq!(top_at(400.0, 400.0, n), n - ROWS);
        let mid = top_at(200.0, 400.0, n);
        assert!((n / 2 - 20..n / 2 + 20).contains(&mid), "{mid}");
        // a short list cannot scroll
        assert_eq!(top_at(300.0, 400.0, 5), 0);
        let (h, _) = thumb_size(400.0, n);
        assert!(h >= px(24.0) && h < 400.0);
    }

    #[test]
    fn picked_charts_become_songs_once() {
        let dir = std::env::temp_dir().join(format!("qrs-charts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut c = Charts::new(Some(dir.clone()));
        c.take_text(LINKS);
        let charts: Vec<Chart> = c.shown().into_iter().map(|x| x.1).collect();
        assert!(!c.have(&charts[0]));
        assert_eq!(add_charts(&charts, &dir), (2, vec![]));
        assert!(c.have(&charts[0]) && c.have(&charts[1]));
        // again: both there already, nothing written twice
        let (n, why) = add_charts(&charts, &dir);
        assert_eq!(n, 0);
        assert!(why.iter().all(|w| w.contains("already")));
        assert_eq!(
            about(&charts[1], Some("Two Set")),
            "Bo Tester  \u{b7}  Bossa Nova  \u{b7}  F  \u{b7}  Two Set"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Songs from a saved page, for a look in the app: the charts whose titles are given, written into a folder.
/// QRS_IREAL_PAGE=page.html QRS_OUT=dir QRS_PICK="Autumn Leaves|Blue Bossa" cargo test -p qrs-app charts_from_page -- --ignored
#[cfg(test)]
#[test]
#[ignore]
fn charts_from_page() {
    let page = std::fs::read_to_string(std::env::var("QRS_IREAL_PAGE").unwrap()).unwrap();
    let out = std::path::PathBuf::from(std::env::var("QRS_OUT").unwrap());
    let want: Vec<String> = std::env::var("QRS_PICK")
        .unwrap()
        .split('|')
        .map(str::to_string)
        .collect();
    let mut c = Charts::new(Some(out.clone()));
    assert!(c.take_text(&page));
    let pick: Vec<Chart> = c
        .shown()
        .into_iter()
        .map(|x| x.1)
        .filter(|ch| want.contains(&ch.title))
        .collect();
    let (n, why) = add_charts(&pick, &out);
    println!("{n} written to {}  {why:?}", out.display());
}
