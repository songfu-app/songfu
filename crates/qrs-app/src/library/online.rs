//! Find a song online (new in this fork): a panel over the library to search YouTube or SoundCloud by words, see
//! each result's title, who put it up and its length, and add one. The search and the download are the song
//! engine's on this computer (`engine/src/songengine/online.py`, yt-dlp); the song is then made like any audio
//! file (`crate::enginejobs::add_online`).
//!
//! Before the first download the panel says who is responsible for the right to use it, and nothing is fetched
//! until that is accepted. config.json: `online_rights_ok`.

use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Align2, Event, Key, Rect, Sense, Ui, Vec2, pos2, vec2};
use qrs_engine::Hit;
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{fmt_time, t};
use qrs_ui::units::{pixels, px};
use qrs_ui::widgets::{ButtonStyle, button, button_width, interact};

use super::{LibView, Req, centery, ipx, scale, trunc_px, txt};
use crate::engineinstall::{Job, Phase};
use crate::state::AppState;

/// The sites searched: (the engine's name for it, what the person calls it).
pub const SITES: [(&str, &str); 2] = [("youtube", "YouTube"), ("soundcloud", "SoundCloud")];
pub const KEY_RIGHTS: &str = "online_rights_ok";
/// What is said before the first download.
pub const RIGHTS: &str = "You are responsible for having the right to use what you download, and for keeping to the \
                          site's terms. SongFu fetches the audio to this computer for your own practice and shares \
                          it with no one.";
/// Said while the engine on this computer starts for a search.
pub const STARTING: &str = "Starting the song engine on this computer. It answers in a few seconds: type your words \
                            meanwhile.";
/// Said where the search would be when the installed engine has no online part: it is asked for, never assumed.
pub fn offer_words() -> String {
    format!(
        "Finding a song online needs the song engine's online part (yt-dlp), which is installed only when you ask \
         for it. {RIGHTS}"
    )
}

/// Where the install of the online part is, for a panel that offers it.
#[derive(Clone, Debug, PartialEq)]
pub enum Gate {
    /// Not asked for yet (or put away after a failure).
    Offer,
    Installing(String),
    Failed(String),
    /// Installed: the engine is starting again with it.
    Done,
}

pub fn gate(phase: &Phase) -> Gate {
    match phase {
        Phase::Working(Job::Add("online"), pr) if pr.message.trim().is_empty() => {
            Gate::Installing("Installing the online part.".into())
        }
        Phase::Working(Job::Add("online"), pr) => {
            Gate::Installing(format!("Installing the online part. {}", pr.message.trim()))
        }
        Phase::Failed(Job::Add("online"), why) => Gate::Failed(why.clone()),
        Phase::Done(Job::Add("online")) => Gate::Done,
        _ => Gate::Offer,
    }
}

/// The longest wait for it (the first start may install its online part).
const START_LIMIT: std::time::Duration = std::time::Duration::from_secs(180);
/// The most results shown.
const ROWS: usize = 7;

/// Where a search is.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Search {
    #[default]
    Idle,
    Searching,
    /// What was found, for which words on which site.
    Found {
        query: String,
        site: usize,
        hits: Vec<Hit>,
    },
    Failed(String),
}

pub struct Finder {
    pub query: String,
    pub site: usize,
    pub search: Arc<Mutex<Search>>,
    pub sel: usize,
    /// A result picked before the notice was accepted: it waits for the answer.
    pub asking: Option<Hit>,
    /// Why nothing can be searched (no engine here, or one without its online part), as found on opening.
    pub blocked: Option<String>,
    /// The engine here was started on opening: the wait's end, once it comes (None: ready; else why not).
    pub waiting: Option<Arc<Mutex<Option<Option<String>>>>>,
    /// The engine installed from Settings has no online part: the panel offers to install it.
    pub offer: bool,
    /// The key that opened the panel also arrives as text: left out once.
    skip: Option<char>,
}

impl Finder {
    pub fn new(blocked: Option<String>, skip: Option<char>) -> Finder {
        Finder {
            query: String::new(),
            site: 0,
            search: Arc::default(),
            sel: 0,
            asking: None,
            blocked,
            waiting: None,
            offer: false,
            skip,
        }
    }

    /// The engine started on opening has answered, or the wait is over: what blocked the search goes. True while
    /// it is still being waited for.
    pub fn poll_start(&mut self) -> bool {
        let Some(w) = &self.waiting else { return false };
        let Some(end) = w.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return true;
        };
        self.blocked = end;
        self.waiting = None;
        false
    }

    fn state(&self) -> Search {
        self.search.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The results on show, when they are for the words and site as they stand now.
    pub fn current(&self) -> Option<Vec<Hit>> {
        match self.state() {
            Search::Found { query, site, hits } if query == self.query.trim() && site == self.site => {
                Some(hits)
            }
            _ => None,
        }
    }
}

/// What Enter does: search for the words, or take the selected result (when the results are for these words).
#[derive(Debug, PartialEq)]
pub enum Enter {
    Nothing,
    Search,
    Take(usize),
}

pub fn enter(f: &Finder) -> Enter {
    if f.blocked.is_some() || f.query.trim().is_empty() || f.state() == Search::Searching {
        return Enter::Nothing;
    }
    match f.current() {
        Some(hits) if !hits.is_empty() => Enter::Take(f.sel.min(hits.len() - 1)),
        _ => Enter::Search,
    }
}

/// A result's second line: who put it up, and its length.
pub fn about(hit: &Hit) -> String {
    let length = hit.duration.map(fmt_time);
    match (hit.channel.trim(), length) {
        ("", Some(l)) => l,
        ("", None) => String::new(),
        (c, Some(l)) => format!("{c}  \u{b7}  {l}"),
        (c, None) => c.to_string(),
    }
}

impl LibView {
    /// Open the panel. The engine is asked once whether it can search (a local address answers at once). When none
    /// answers here, the app starts this computer's own, and the panel waits for it.
    pub fn open_online(&mut self, st: &AppState, key: Option<char>) {
        let blocked = if st.audio_mode == crate::state::AudioMode::Shots {
            None
        } else {
            crate::enginejobs::online_ready(&st.config).err()
        };
        let mut f = Finder::new(blocked, key);
        if f.blocked.is_some() && crate::enginejobs::lacks_online_part(&st.config) {
            // (the engine from Settings came without its online part: offered here, with the notice)
            f.offer = true;
            f.blocked = Some(offer_words());
        } else if f.blocked.is_some() && crate::enginejobs::start_for_online(&st.config) {
            f.blocked = Some(STARTING.into());
            Self::wait_for_engine(&mut f, st);
        }
        self.online = Some(f);
    }

    /// Wait in the background for this computer's engine to answer with its online part.
    fn wait_for_engine(f: &mut Finder, st: &AppState) {
        let end = Arc::new(Mutex::new(None));
        f.waiting = Some(end.clone());
        let (cfg, ctx) = (st.config.clone(), st.ctx.clone());
        std::thread::spawn(move || {
            let why = crate::enginejobs::wait_online(&cfg, START_LIMIT);
            *end.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
            ctx.request_repaint();
        });
    }

    /// "Install the online part" (or "Try again"): the engine's own setup adds it, in the background.
    fn online_install(&mut self, st: &AppState) {
        crate::engineinstall::dismiss();
        crate::enginejobs::install_job(&st.config, Job::Add("online"), None, st.ctx.clone());
    }

    /// The panel offers the online part: follow its install. Once it is in, the engine starts again with it (the
    /// job does that), and the panel waits for it like any engine started for a search.
    fn follow_online_install(&mut self, st: &AppState) {
        let Some(f) = &mut self.online else { return };
        if !f.offer {
            return;
        }
        match gate(&crate::engineinstall::phase()) {
            Gate::Offer => f.blocked = Some(offer_words()),
            Gate::Installing(words) => {
                f.blocked = Some(words);
                st.ctx
                    .request_repaint_after(std::time::Duration::from_millis(250));
            }
            Gate::Failed(why) => f.blocked = Some(why),
            Gate::Done => {
                crate::engineinstall::take_finished();
                f.offer = false;
                f.blocked = Some(STARTING.into());
                Self::wait_for_engine(f, st);
            }
        }
    }

    fn online_search(&mut self, st: &AppState) {
        let Some(f) = &mut self.online else { return };
        let (query, site) = (f.query.trim().to_string(), f.site);
        f.sel = 0;
        *f.search.lock().unwrap_or_else(|e| e.into_inner()) = Search::Searching;
        let (state, base, ctx) = (
            f.search.clone(),
            crate::enginejobs::base(&st.config),
            st.ctx.clone(),
        );
        std::thread::spawn(move || {
            let found = match crate::enginejobs::search(&base, &query, SITES[site].0) {
                Ok(hits) => Search::Found { query, site, hits },
                Err(why) => Search::Failed(why),
            };
            *state.lock().unwrap_or_else(|e| e.into_inner()) = found;
            ctx.request_repaint();
        });
    }

    /// Take a result: straight away once the notice has been accepted, else the notice first.
    fn online_take(&mut self, st: &mut AppState, hit: Hit) {
        if st.config.bool(KEY_RIGHTS, false) {
            self.reqs.push(Req::AddOnline(hit));
            self.online = None;
        } else if let Some(f) = &mut self.online {
            f.asking = Some(hit);
        }
    }

    fn online_accept(&mut self, st: &mut AppState) {
        let Some(hit) = self.online.as_mut().and_then(|f| f.asking.take()) else {
            return;
        };
        st.config.set(KEY_RIGHTS, true);
        let _ = st.config.save();
        self.reqs.push(Req::AddOnline(hit));
        self.online = None;
    }

    fn online_enter(&mut self, st: &mut AppState) {
        let Some(f) = &self.online else { return };
        if f.offer {
            if !matches!(gate(&crate::engineinstall::phase()), Gate::Installing(_)) {
                self.online_install(st);
            }
            return;
        }
        match enter(f) {
            Enter::Nothing => {}
            Enter::Search => self.online_search(st),
            Enter::Take(i) => {
                if let Some(hit) = f.current().and_then(|h| h.get(i).cloned()) {
                    self.online_take(st, hit);
                }
            }
        }
    }

    pub(super) fn handle_online(&mut self, st: &mut AppState, ev: &Event) {
        let Some(f) = &mut self.online else { return };
        // the notice is up: only its two answers
        if f.asking.is_some() {
            if let Event::Key {
                key, pressed: true, ..
            } = ev
            {
                match key {
                    Key::Enter => self.online_accept(st),
                    Key::Escape => f.asking = None,
                    _ => {}
                }
            }
            return;
        }
        match ev {
            Event::Text(s) => {
                let skip = f.skip.take();
                for c in s.chars() {
                    if skip.is_some_and(|k| c.to_ascii_lowercase() == k) || c.is_control() {
                        continue;
                    }
                    if f.query.chars().count() < 120 {
                        f.query.push(c);
                    }
                }
            }
            Event::Paste(s) => {
                let room = 120usize.saturating_sub(f.query.chars().count());
                f.query.extend(s.chars().filter(|c| !c.is_control()).take(room));
            }
            Event::Key {
                key, pressed: true, ..
            } => {
                let n = f.current().map_or(0, |h| h.len().min(ROWS));
                match key {
                    Key::Backspace => {
                        f.query.pop();
                    }
                    Key::Escape => self.online = None,
                    Key::Tab => f.site = (f.site + 1) % SITES.len(),
                    Key::ArrowDown if n > 0 => f.sel = (f.sel + 1) % n,
                    Key::ArrowUp if n > 0 => f.sel = (f.sel + n - 1) % n,
                    Key::Enter => self.online_enter(st),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub(super) fn draw_online(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        if let Some(f) = &mut self.online
            && f.poll_start()
        {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.follow_online_install(st);
        let Some(f) = &self.online else { return };
        let th = t();
        let ctx = st.ctx.clone();
        let s = scale();
        let (w, h) = (ipx(area.width()), ipx(area.height()));
        let pad = px(28.0);
        let pw = trunc_px((720.0 * s).min(w - 40.0 * s));
        let row_h = px(58.0);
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
        let outside = Self::modal(ui, area, panel, "online");
        let p = ui.painter().clone();
        paint::floating(&p, panel, Some(28.0));
        let (x, wd) = (panel.min.x + pad, pw - 2.0 * pad);
        txt(
            &p,
            "Find a song online",
            pos2(x, panel.min.y + pad),
            22.0,
            th.text,
            800,
            Align2::LEFT_TOP,
            None,
        );
        // the two sites, at the right of the title (Tab goes between them)
        let mut act: Option<&str> = None;
        let mut set_site: Option<usize> = None;
        let mut right = panel.max.x - pad;
        for (i, (_, name)) in SITES.iter().enumerate().rev() {
            let bw = button_width(&ctx, name, "", 13.0, false);
            let r = Rect::from_min_size(pos2(right - bw, panel.min.y + pad - px(6.0)), vec2(bw, px(38.0)));
            let on = i == f.site;
            let style = ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                primary: on,
                plain: !on,
                ..Default::default()
            };
            if button(ui, r, ("online-site", i), name, "", style).clicked() {
                set_site = Some(i);
            }
            right = r.min.x - px(8.0);
        }
        let mut y = panel.min.y + pad + px(30.0) + px(18.0);
        // the words
        let boxr = Rect::from_min_size(pos2(x, y), vec2(wd, px(52.0)));
        paint::inset(&p, boxr, Some(16.0), 3.0, Fill::Base);
        if f.asking.is_none() && f.blocked.is_none() {
            paint::ring(&p, boxr, Some(16.0), 2.0, th.accent, true);
        }
        let start = boxr.min.x + px(18.0);
        let typed = if f.query.is_empty() {
            // (the hint starts after the cursor, which stands where typing begins)
            txt(
                &p,
                "a song, an artist, or both",
                pos2(start + px(8.0), centery(boxr)),
                16.0,
                th.caption,
                500,
                Align2::LEFT_CENTER,
                Some(boxr.width() - px(44.0)),
            );
            Rect::from_min_size(pos2(start, centery(boxr)), Vec2::ZERO)
        } else {
            txt(
                &p,
                &f.query,
                pos2(start, centery(boxr)),
                17.0,
                th.text,
                600,
                Align2::LEFT_CENTER,
                Some(boxr.width() - px(40.0)),
            )
        };
        if f.asking.is_none() {
            text::caret(&p, typed, start, centery(boxr), 17.0, th.accent);
        }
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
        let state = f.state();
        let hits = f.current();
        let mut take: Option<usize> = None;
        if let Some(hit) = &f.asking {
            // -- the notice, before the first download
            let ly = lines("Before your first download", th.text, 800);
            let st_ = Style::new(14.0, 500, th.text_2);
            let mut ly = ly + px(8.0);
            for line in text::wrap(&ctx, RIGHTS, st_, wd - px(48.0)) {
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
            txt(
                &p,
                &format!("To download: {}", hit.title),
                pos2(list.min.x + px(24.0), ly + px(16.0)),
                14.0,
                th.caption,
                600,
                Align2::LEFT_TOP,
                Some(wd - px(48.0)),
            );
        } else if let Some(why) = &f.blocked {
            lines(why, th.text_2, 500);
        } else if state == Search::Searching {
            lines(&format!("Searching {}\u{2026}", SITES[f.site].1), th.caption, 500);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        } else if let Search::Failed(why) = &state {
            lines(why, th.miss, 600);
        } else if let Some(hits) = &hits {
            if hits.is_empty() {
                lines("Nothing was found for those words.", th.caption, 500);
            }
            for (i, hit) in hits.iter().take(ROWS).enumerate() {
                let r = Rect::from_min_size(
                    pos2(list.min.x + px(8.0), list.min.y + px(8.0) + i as f32 * row_h),
                    vec2(wd - px(16.0), row_h - px(4.0)),
                );
                let resp = interact(ui, r, ("online-row", i), Sense::click());
                let on = i == f.sel;
                if on {
                    paint::raised(&p, r, Some(14.0), 4.0, Fill::Base, 0.0);
                } else if resp.hovered() {
                    paint::raised(&p, r, Some(14.0), 2.0, Fill::Base, 0.0);
                }
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    take = Some(i);
                }
                let mid = centery(r) + px(1.0);
                txt(
                    &p,
                    &hit.title,
                    pos2(r.min.x + px(16.0), mid),
                    15.0,
                    if on { th.accent_ink } else { th.text },
                    800,
                    Align2::LEFT_BOTTOM,
                    Some(r.width() - px(32.0)),
                );
                txt(
                    &p,
                    &about(hit),
                    pos2(r.min.x + px(16.0), mid),
                    13.0,
                    th.caption,
                    500,
                    Align2::LEFT_TOP,
                    Some(r.width() - px(32.0)),
                );
            }
        } else {
            lines(
                "Type what to look for and press Enter. The search and the download are made by the song engine on \
                 this computer.",
                th.caption,
                500,
            );
        }
        // the keys
        let by = list.max.y + px(16.0);
        let style = ButtonStyle {
            size: 14.0,
            r: Some(14.0),
            ..Default::default()
        };
        let installing = f.offer.then(|| gate(&crate::engineinstall::phase()));
        let (yes, no) = if let Some(g) = &installing {
            match g {
                Gate::Installing(_) => ("Installing\u{2026}", "Close"),
                Gate::Failed(_) => ("Try again", "Close"),
                _ => ("I understand: install the online part", "Close"),
            }
        } else if f.asking.is_some() {
            ("I understand: download", "Not now")
        } else if matches!(enter(f), Enter::Take(_)) {
            ("Download", "Close")
        } else {
            ("Search", "Close")
        };
        let ow = button_width(&ctx, yes, "Enter", 14.0, false);
        let cw = button_width(&ctx, no, "Esc", 14.0, false);
        let ok = Rect::from_min_size(pos2(panel.max.x - pad - ow, by), vec2(ow, px(48.0)));
        let cancel = Rect::from_min_size(pos2(ok.min.x - px(12.0) - cw, by), vec2(cw, px(48.0)));
        if button(ui, cancel, "online-no", no, "Esc", style).clicked() {
            act = Some("no");
        }
        let can = match &installing {
            Some(g) => !matches!(g, Gate::Installing(_)),
            None => f.asking.is_some() || enter(f) != Enter::Nothing,
        };
        if button(
            ui,
            ok,
            "online-yes",
            yes,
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
        if f.asking.is_none() {
            txt(
                &p,
                "Tab: the other site",
                pos2(x, by + px(24.0)),
                13.0,
                th.caption,
                500,
                Align2::LEFT_CENTER,
                Some(cancel.min.x - x - px(12.0)),
            );
        }
        // -- what was clicked
        let asking = f.asking.is_some();
        if let Some(i) = set_site
            && let Some(f) = &mut self.online
        {
            f.site = i;
        }
        if let Some(i) = take
            && let Some(hit) = hits.as_ref().and_then(|h| h.get(i).cloned())
        {
            if let Some(f) = &mut self.online {
                f.sel = i;
            }
            self.online_take(st, hit);
            return;
        }
        match act {
            Some("yes") if asking => self.online_accept(st),
            Some("yes") => self.online_enter(st),
            Some("no") if asking => {
                if let Some(f) = &mut self.online {
                    f.asking = None;
                }
            }
            Some("no") => self.online = None,
            _ if outside && !asking => self.online = None,
            _ => {}
        }
    }
}

/// Screenshots: the panel as a shot shows it ("72o_online_<what>"), with results that are made up of public facts.
pub fn staged(what: &str) -> Finder {
    let hit = |title: &str, channel: &str, duration: f64, id: &str| Hit {
        site: "youtube".into(),
        id: id.into(),
        title: title.into(),
        channel: channel.into(),
        duration: Some(duration),
        url: format!("https://www.youtube.com/watch?v={id}"),
    };
    let hits = vec![
        hit("Kevin MacLeod: Funkorama", "Kevin MacLeod Archive", 203.0, "a"),
        hit("Cold Funk - Funkorama", "Kevin MacLeod", 289.0, "b"),
        hit("Kevin MacLeod ~ Funkorama", "EricArchive", 202.0, "c"),
    ];
    let mut f = Finder::new(None, None);
    match what {
        "blocked" => {
            f.blocked =
                Some("Finding songs online needs the song engine on this computer. Start it in Settings \u{203a} Library.".into())
        }
        "offer" => {
            f.offer = true;
            f.blocked = Some(offer_words());
        }
        "empty" => {}
        _ => {
            f.query = "Kevin MacLeod Funkorama".into();
            *f.search.lock().unwrap() = Search::Found {
                query: f.query.clone(),
                site: 0,
                hits: hits.clone(),
            };
            if what == "notice" {
                f.asking = Some(hits[0].clone());
            }
        }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(title: &str, channel: &str, duration: Option<f64>) -> Hit {
        Hit {
            site: "youtube".into(),
            id: "x".into(),
            title: title.into(),
            channel: channel.into(),
            duration,
            url: "https://youtu.be/x".into(),
        }
    }

    fn found(f: &Finder, query: &str, site: usize, hits: Vec<Hit>) {
        *f.search.lock().unwrap() = Search::Found {
            query: query.into(),
            site,
            hits,
        };
    }

    #[test]
    fn the_online_part_is_offered_then_installed_then_waited_for() {
        use crate::engineinstall::Progress;
        // offered with the notice: nothing is installed until it is asked for
        assert!(offer_words().contains("installed only when you ask") && offer_words().contains(RIGHTS));
        assert_eq!(gate(&Phase::Idle), Gate::Offer);
        let pr = |message: &str| Progress {
            step: "packages".into(),
            message: message.into(),
            fraction: None,
        };
        assert_eq!(
            gate(&Phase::Working(Job::Add("online"), pr(""))),
            Gate::Installing("Installing the online part.".into())
        );
        assert_eq!(
            gate(&Phase::Working(
                Job::Add("online"),
                pr("Installing the engine's packages")
            )),
            Gate::Installing("Installing the online part. Installing the engine's packages".into())
        );
        assert_eq!(
            gate(&Phase::Failed(Job::Add("online"), "The download stopped.".into())),
            Gate::Failed("The download stopped.".into())
        );
        assert_eq!(gate(&Phase::Done(Job::Add("online"))), Gate::Done);
        // another job's news isn't this panel's
        assert_eq!(gate(&Phase::Done(Job::Install)), Gate::Offer);
        assert_eq!(gate(&Phase::Working(Job::Update, pr("x"))), Gate::Offer);
        // a panel that offers the part searches nothing until it is in
        let mut f = Finder::new(Some(offer_words()), None);
        f.offer = true;
        f.query = "funk".into();
        assert_eq!(enter(&f), Enter::Nothing);
    }

    #[test]
    fn a_result_says_who_put_it_up_and_how_long_it_is() {
        assert_eq!(about(&hit("A", "Someone", Some(201.0))), "Someone  \u{b7}  3:21");
        assert_eq!(about(&hit("A", "", Some(61.0))), "1:01");
        assert_eq!(about(&hit("A", "Someone", None)), "Someone");
        assert_eq!(about(&hit("A", " ", None)), "");
    }

    #[test]
    fn enter_searches_then_takes_the_selected_result() {
        let mut f = Finder::new(None, None);
        // nothing typed: nothing to do
        assert_eq!(enter(&f), Enter::Nothing);
        f.query = " a song ".into();
        assert_eq!(enter(&f), Enter::Search);
        // while a search is out, Enter waits for it
        *f.search.lock().unwrap() = Search::Searching;
        assert_eq!(enter(&f), Enter::Nothing);
        // results for these words: Enter takes the selected one
        found(&f, "a song", 0, vec![hit("One", "", None), hit("Two", "", None)]);
        f.sel = 1;
        assert_eq!(enter(&f), Enter::Take(1));
        f.sel = 9;
        assert_eq!(enter(&f), Enter::Take(1));
        // the words changed, or the site: the old results are not for them, so Enter searches again
        f.query.push_str(" live");
        assert_eq!((enter(&f), f.current()), (Enter::Search, None));
        f.query = "a song".into();
        f.site = 1;
        assert_eq!(enter(&f), Enter::Search);
        // nothing found, or the search failed: Enter tries again
        f.site = 0;
        found(&f, "a song", 0, vec![]);
        assert_eq!(enter(&f), Enter::Search);
        *f.search.lock().unwrap() = Search::Failed("YouTube didn't answer".into());
        assert_eq!(enter(&f), Enter::Search);
        // with no engine to ask, nothing happens
        f.blocked = Some("no engine".into());
        assert_eq!(enter(&f), Enter::Nothing);
    }

    #[test]
    fn a_search_waits_for_the_engine_started_for_it() {
        let mut f = Finder::new(Some(STARTING.into()), None);
        let end = Arc::new(Mutex::new(None));
        f.waiting = Some(end.clone());
        f.query = "a song".into();
        // still starting: the words can be typed, but Enter waits
        assert!(f.poll_start());
        assert_eq!(enter(&f), Enter::Nothing);
        // it answered: the search can go
        *end.lock().unwrap() = Some(None);
        assert!(!f.poll_start());
        assert_eq!((f.blocked.clone(), f.waiting.is_none()), (None, true));
        assert_eq!(enter(&f), Enter::Search);
        // it never answered: why not is said instead
        let mut f = Finder::new(Some(STARTING.into()), None);
        f.waiting = Some(Arc::new(Mutex::new(Some(Some("no engine".into())))));
        assert!(!f.poll_start());
        assert_eq!(f.blocked.as_deref(), Some("no engine"));
    }
}
