//! Settings › Library's FEEDFORGE card (new in this fork): the switch that turns FeedForge on (off by default), then
//! the account. Not connected: what connecting means, a box for the access key, Connect. Connected: whose key it is,
//! the key masked, when it ends (a warning from 30 days before), where the catalog copy is, Sync now, Replace key
//! and Disconnect. A key FeedForge accepts no more: said so, with a box for a new one.
//!
//! The key is typed into a box that shows dots, goes to `crate::feedforge::connect` and is cleared; what's saved is
//! shown as "ffp_…a1b2" only.

use eframe::egui;
use egui::{Align2, Color32, Painter, Rect, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use super::library::key_box_id;
use super::{SettingsView, caption_lines, centre_y, snap};
use crate::feedforge::{self as ff, Link, SyncNote};
use crate::state::AppState;

/// The card's state that lives while Settings is open.
#[derive(Default)]
pub struct FeedForgeCard {
    key_in: String,
    /// Replace key was pressed: the box shows although a key is saved.
    replacing: bool,
    /// The card's height last frame (it's drawn under what it holds).
    card_h: f32,
}

/// What Connect means, shown before any key is typed.
const NOTICE: [&str; 3] = [
    "FeedForge lists songs that players uploaded. The files are on other hosts (Dropbox, Google Drive and others), \
     not on FeedForge, and nobody at quickRS has checked them.",
    "You are responsible for having the right to use what you download.",
    "quickRS sends FeedForge your access key, requests for the catalog, and one request for each song you \
     download, under its own name. It never asks for your FeedForge password.",
];

/// Wrapped lines in a style; returns the y under them.
fn lines(p: &Painter, s: &str, x: f32, y: f32, w: f32, st: Style) -> f32 {
    let mut y = y;
    for line in text::wrap(p.ctx(), s, st, w) {
        y = text::draw(p, &line, pos2(x, y), Align2::LEFT_TOP, st, None).max.y;
    }
    y
}

/// A box for the key: what's typed shows as dots.
fn key_box(ui: &mut Ui, rect: Rect, value: &mut String) {
    let th = t();
    paint::inset(ui.painter(), rect, Some(12.0), 3.0, paint::Fill::Base);
    let edit = egui::TextEdit::singleline(value)
        .id(key_box_id("ffp"))
        .password(true)
        .frame(egui::Frame::NONE)
        .font(egui::FontId::new(14.0, text::family(500)))
        .text_color(th.text)
        .hint_text(egui::RichText::new("ffp_\u{2026}").color(th.caption))
        .desired_width(rect.width() - px(28.0));
    let inner = Rect::from_min_size(
        pos2(rect.min.x + px(14.0), centre_y(rect) - px(10.0)),
        vec2(rect.width() - px(28.0), px(20.0)),
    );
    ui.put(inner, edit);
}

/// Where the catalog copy is, in words, and whether that's a problem.
pub fn sync_words(songs: usize, note: &SyncNote) -> (String, bool) {
    let n = |n: usize| {
        let s = n.to_string();
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        format!("{out} song{}", if n == 1 { "" } else { "s" })
    };
    match note {
        SyncNote::Idle => (n(songs), false),
        SyncNote::Running(so_far) => (
            format!("Reading the catalog: {} so far\u{2026}", n(*so_far)),
            false,
        ),
        SyncNote::Paused(d) => (
            format!(
                "{}  \u{b7}  paused: FeedForge asked to slow down ({} s)",
                n(songs),
                d.as_secs().max(1)
            ),
            false,
        ),
        SyncNote::Done { whole: true, .. } => (format!("{}  \u{b7}  up to date", n(songs)), false),
        SyncNote::Done { whole: false, .. } => (
            format!("{}  \u{b7}  the rest comes at the next sync", n(songs)),
            false,
        ),
        SyncNote::Failed(e) => (format!("{}  \u{b7}  not synced: {e}", n(songs)), true),
    }
}

impl SettingsView {
    /// FEEDFORGE: the switch, then the account.
    pub(super) fn draw_feedforge(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(22.0);
        let wd_all = snap(body.width().min(760.0));
        let h = if self.ff.card_h > 0.0 {
            self.ff.card_h
        } else {
            px(150.0)
        };
        let card = Rect::from_min_size(body.min, vec2(wd_all, h));
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let mut y = self.heading(
            &p,
            "FEEDFORGE",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "experimental: off unless you turn it on",
            "",
        );
        let on = ff::on(&st.config);
        y += self.switch_row(
            ui,
            x,
            y,
            wd,
            "List FeedForge in the library",
            "feedforge.org's community catalog of feedpak songs, with your own access key",
            on,
            "ff:toggle",
            "md",
            "",
            700,
        );
        y += px(10.0);
        let bh = px(42.0);
        let style = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let body_st = Style::new(13.0, 500, th.text_2);
        if !on {
            y = caption_lines(
                &p,
                "Off: quickRS asks FeedForge nothing. FeedForge has not yet said whether apps other than feedBack \
                 may use its service, so this stays off unless you turn it on.",
                x,
                y,
                wd,
                13.0,
                3,
            );
        } else {
            let link = ff::link();
            // the box for a key: not connected, a key that ended, or Replace key
            let ask = self.ff.replacing || matches!(link, Link::Off | Link::Rejected);
            match &link {
                Link::Off => {
                    text::draw(
                        &p,
                        "Before you connect",
                        pos2(x, y),
                        Align2::LEFT_TOP,
                        Style::new(14.0, 800, th.text),
                        None,
                    );
                    y += px(26.0);
                    for n in NOTICE {
                        p.circle_filled(pos2(x + px(5.0), y + px(8.0)), px(2.5), th.caption);
                        y = lines(&p, n, x + px(18.0), y, wd - px(18.0), body_st) + px(8.0);
                    }
                    y += px(6.0);
                }
                Link::Checking => {
                    y = lines(&p, "Checking the key with FeedForge\u{2026}", x, y, wd, body_st) + px(6.0);
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
                Link::On { account, hint } => {
                    let who = if account.display_name.is_empty() || account.display_name == account.username {
                        format!("Connected as {}", account.username)
                    } else {
                        format!("Connected as {} ({})", account.display_name, account.username)
                    };
                    y = self.ff_status(&p, x, y, wd, &who, th.hit);
                    let ends = ff::key_ends(&account.expires_at, ff::today());
                    let key_line = match &ends {
                        Some((day, _)) => format!("Key {hint}  \u{b7}  ends on {day}"),
                        None => format!("Key {hint}"),
                    };
                    y = lines(&p, &key_line, x, y, wd, body_st) + px(4.0);
                    if let Some(w) = ff::key_warning(account, ff::today()) {
                        let w = format!(
                            "{w}. A new key is made on feedforge.org, under Profile \u{203a} Connected apps."
                        );
                        y = lines(&p, &w, x, y, wd, Style::new(13.0, 700, th.miss)) + px(4.0);
                    }
                    y = self.ff_catalog_line(&p, x, y, wd) + px(10.0);
                }
                Link::Rejected => {
                    y = self.ff_status(&p, x, y, wd, "FeedForge no longer accepts this key", th.miss);
                    y = lines(
                        &p,
                        "It ended or was taken back. The catalog copy stays listed in the library; downloads need a \
                         new key, made on feedforge.org under Profile \u{203a} Connected apps.",
                        x,
                        y,
                        wd,
                        body_st,
                    ) + px(4.0);
                    y = self.ff_catalog_line(&p, x, y, wd) + px(10.0);
                }
                Link::Unchecked(why) => {
                    y = self.ff_status(&p, x, y, wd, "The key couldn't be checked this time", th.text);
                    y = lines(
                        &p,
                        &format!("{why} The catalog copy stays listed in the library; Sync now tries again."),
                        x,
                        y,
                        wd,
                        body_st,
                    ) + px(4.0);
                    y = self.ff_catalog_line(&p, x, y, wd) + px(10.0);
                }
            }
            if let Some(said) = ff::said() {
                y = lines(&p, &said, x, y, wd, Style::new(13.0, 700, th.miss)) + px(10.0);
            }
            if ask {
                let (cl, sl) = ("Connect", "Open feedforge.org");
                let cw = widgets::button_width(&ctx, cl, "", 13.0, false);
                let sw = widgets::button_width(&ctx, sl, "", 13.0, false);
                let fw = (wd - cw - sw - px(24.0)).clamp(px(200.0), px(420.0));
                let fr = Rect::from_min_size(pos2(x, y), vec2(fw, bh));
                key_box(ui, fr, &mut self.ff.key_in);
                let ok = self.ff.key_in.trim().starts_with("ffp_") && link != Link::Checking;
                self.button(
                    ui,
                    Rect::from_min_size(pos2(fr.max.x + px(12.0), y), vec2(cw, bh)),
                    cl,
                    "",
                    "ff:connect",
                    ButtonStyle {
                        enabled: ok,
                        primary: ok,
                        ..style
                    },
                );
                self.button(
                    ui,
                    Rect::from_min_size(pos2(fr.max.x + cw + px(24.0), y), vec2(sw, bh)),
                    sl,
                    "",
                    "ff:site",
                    ButtonStyle { plain: true, ..style },
                );
                y += bh + px(10.0);
                y = caption_lines(
                    &p,
                    "A key starts with ffp_ and is made on feedforge.org, under Profile \u{203a} Connected apps. It is \
                     kept in your system's keychain, never in a file, and goes to feedforge.org only.",
                    x,
                    y,
                    wd,
                    12.0,
                    3,
                ) + px(8.0);
            }
            if link.has_key() && link != Link::Checking {
                let mut bx = x;
                let mut place = |me: &mut Self, ui: &Ui, label: &str, action: &str, st: ButtonStyle| {
                    let w = widgets::button_width(&ctx, label, "", 13.0, false);
                    me.button(
                        ui,
                        Rect::from_min_size(pos2(bx, y), vec2(w, bh)),
                        label,
                        "",
                        action,
                        st,
                    );
                    bx += w + px(12.0);
                };
                let busy = ff::syncing();
                if !matches!(link, Link::Rejected) {
                    place(
                        self,
                        ui,
                        if busy { "Syncing\u{2026}" } else { "Sync now" },
                        "ff:sync",
                        ButtonStyle {
                            enabled: !busy,
                            ..style
                        },
                    );
                }
                if self.ff.replacing {
                    place(self, ui, "Keep this key", "ff:keep", style);
                } else if link.connected() || matches!(link, Link::Unchecked(_)) {
                    place(self, ui, "Replace key", "ff:replace", style);
                }
                place(
                    self,
                    ui,
                    "Disconnect",
                    "ff:disconnect",
                    ButtonStyle { plain: true, ..style },
                );
                y += bh + px(10.0);
                y = caption_lines(
                    &p,
                    "Disconnect forgets the key and the catalog copy. Songs you downloaded stay in your library.",
                    x,
                    y,
                    wd,
                    12.0,
                    2,
                );
                if busy {
                    ctx.request_repaint_after(std::time::Duration::from_millis(300));
                }
            }
        }
        let h = y + pad - card.min.y;
        if (h - self.ff.card_h).abs() > 0.5 {
            self.ff.card_h = h;
            ctx.request_repaint();
        }
        card.min.y + h
    }

    /// A status line with a dot in `colour`; returns the y under it.
    fn ff_status(&self, p: &Painter, x: f32, y: f32, w: f32, words: &str, colour: Color32) -> f32 {
        let th = t();
        p.circle_filled(pos2(x + px(5.0), y + px(10.0)), px(4.0), colour);
        text::draw(
            p,
            words,
            pos2(x + px(18.0), y),
            Align2::LEFT_TOP,
            Style::new(15.0, 800, th.text),
            Some(w - px(18.0)),
        )
        .max
        .y + px(6.0)
    }

    /// The catalog copy: how many songs, and where its sync is.
    fn ff_catalog_line(&self, p: &Painter, x: f32, y: f32, w: f32) -> f32 {
        let th = t();
        // (a key that ended is said above: the copy's line is just what's in it)
        let note = match ff::link() {
            Link::Rejected => SyncNote::Idle,
            _ => ff::sync_state(),
        };
        let (words, bad) = sync_words(ff::catalog().songs.len(), &note);
        lines(
            p,
            &format!("Catalog copy: {words}"),
            x,
            y,
            w,
            Style::new(13.0, 500, if bad { th.miss } else { th.text_2 }),
        )
    }

    /// Screenshots: the Library page at its end, the FeedForge card as `crate::feedforge::stage_shot` made it
    /// ("feedforge_replace": Replace key pressed).
    pub(super) fn show_feedforge(&mut self, what: &str) {
        self.section = "library";
        self.ff = FeedForgeCard {
            replacing: what == "replace",
            ..Default::default()
        };
        self.scroll = 4000.0;
    }

    pub(super) fn ff_act(&mut self, st: &mut AppState, arg: &str) {
        if ff::staged() {
            return;
        }
        match arg {
            "toggle" => {
                let on = !st.config.bool(ff::KEY_ON, false);
                st.config.set(ff::KEY_ON, on);
                st.save_config();
                if on {
                    // (a key stored before: checked, and the catalog copy brought up to date)
                    ff::start(&st.config, &st.data.root, true);
                    self.say("FeedForge is on: connect with your access key");
                } else {
                    ff::turn_off();
                    self.ff = FeedForgeCard::default();
                    self.say("FeedForge is off: quickRS asks it nothing");
                }
            }
            "connect" => {
                let key = std::mem::take(&mut self.ff.key_in);
                if !key.trim().starts_with("ffp_") {
                    self.say("That isn't a FeedForge access key: it starts with ffp_");
                    return;
                }
                self.ff.replacing = false;
                ff::connect(&key);
            }
            "site" => crate::update::open_url(ff::SITE),
            "sync" => ff::sync_now(),
            "replace" => self.ff.replacing = true,
            "keep" => {
                self.ff.replacing = false;
                self.ff.key_in.clear();
            }
            "disconnect" => {
                self.ff = FeedForgeCard::default();
                match ff::disconnect() {
                    Ok(()) => self.say("Disconnected: the key and the catalog copy are forgotten"),
                    Err(e) => self.say(format!("Couldn't forget the key in your keychain: {e}")),
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_line_says_where_the_copy_is() {
        assert_eq!(sync_words(1, &SyncNote::Idle), ("1 song".into(), false));
        assert_eq!(
            sync_words(
                4212,
                &SyncNote::Done {
                    changed: 3,
                    removed: 1,
                    whole: true
                }
            ),
            ("4,212 songs  \u{b7}  up to date".into(), false)
        );
        assert_eq!(
            sync_words(900, &SyncNote::Running(1250)).0,
            "Reading the catalog: 1,250 songs so far\u{2026}"
        );
        let (w, bad) = sync_words(12, &SyncNote::Failed("couldn't reach FeedForge: no route".into()));
        assert!(bad && w.starts_with("12 songs") && w.contains("not synced"));
    }
}
