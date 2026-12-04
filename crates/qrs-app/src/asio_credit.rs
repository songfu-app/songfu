//! Steinberg's credit for ASIO, in the builds that can use ASIO drivers (Windows: `qrs_audio::backend::has_asio`).
//! Such a build compiles in the Steinberg ASIO SDK, taken under GPLv3, and Steinberg's usage guidelines (in the SDK)
//! ask for: "ASIO®" where it's first named, the trademark line in the credits, and the ASIO Compatible logo in the
//! About box and where an ASIO driver is chosen. So Settings > About gets the two lines and the logo, and Settings >
//! Sound and the guided setup get "ASIO® driver" and the logo beside each ASIO driver. A build without the SDK (the
//! Mac's, Linux's) shows none of it.
//!
//! The logo is Steinberg's artwork, drawn unaltered (scaled only): white on the dark themes, the black and white
//! one on the light theme. See assets/asio/README.md.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;
use egui::{Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};
use qrs_ui::theme;

/// The line Steinberg asks for in a product's credits and documentation.
pub const TRADEMARK: &str = "ASIO is a registered trademark of Steinberg Media Technologies GmbH.";
/// Why this build's licence differs from SongFu's own (MIT).
pub const GPL_NOTE: &str = "This Windows build is distributed under GPLv3 because it includes the ASIO SDK.";
/// What a device list says beside an ASIO driver: the first place the app names ASIO, so with the registered sign.
pub const DRIVER: &str = "ASIO\u{ae} driver";

const WHITE: &[u8] = include_bytes!("../../../assets/asio/asio-compatible-white.png");
const BW: &[u8] = include_bytes!("../../../assets/asio/asio-compatible-bw.png");
/// The two images' sizes in pixels (checked by a test).
const WHITE_SIZE: [u32; 2] = [452, 288];
const BW_SIZE: [u32; 2] = [474, 443];

static STAGED: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// A test's own answer to `shown`, and how many logos were drawn on this thread.
    static FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static DRAWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Screenshot mode, for the docs' pictures taken on a Mac: show the credit as a Windows build does, with the
/// stand-in guitar interface as the ASIO driver (`QUICKRS_SHOT_ASIO=1`; never in the app as people run it).
pub fn stage() {
    STAGED.store(true, Ordering::Release);
}

/// Whether the stand-in device is shown as an ASIO driver (screenshot mode only).
pub fn staged() -> bool {
    STAGED.load(Ordering::Acquire)
}

/// Whether this build shows the ASIO credit: it has the ASIO SDK in it (or a screenshot run stands in for one).
pub fn shown() -> bool {
    #[cfg(test)]
    if let Some(on) = FORCED.with(|f| f.get()) {
        return on;
    }
    qrs_audio::backend::has_asio() || staged()
}

/// Settings > About's lines: the trademark line and the licence note, or nothing in a build without ASIO.
pub fn about_lines() -> &'static [&'static str] {
    if shown() { &[TRADEMARK, GPL_NOTE] } else { &[] }
}

/// The logo's size in points at `h` high, for the theme (the two images have different shapes).
pub fn logo_size(h: f32) -> egui::Vec2 {
    let [w, hh] = if theme::is_dark() { WHITE_SIZE } else { BW_SIZE };
    vec2((h * w as f32 / hh as f32).round(), h)
}

thread_local! {
    static LOGOS: RefCell<HashMap<(bool, u32, u32), Option<TextureHandle>>> = RefCell::new(HashMap::new());
}

/// The logo at exactly (w, h) physical pixels: scaled down once with a good filter (a 450 px image drawn 50 px wide
/// by the GPU alone would shimmer), with the alpha premultiplied first so the edges keep their colour.
fn texture(ctx: &egui::Context, dark: bool, w: u32, h: u32) -> Option<egui::TextureId> {
    LOGOS.with(|m| {
        m.borrow_mut()
            .entry((dark, w, h))
            .or_insert_with(|| {
                let mut img = image::load_from_memory(if dark { WHITE } else { BW })
                    .ok()?
                    .to_rgba8();
                for px in img.pixels_mut() {
                    let a = px[3] as u32;
                    for c in 0..3 {
                        px[c] = ((px[c] as u32 * a + 127) / 255) as u8;
                    }
                }
                let small =
                    image::imageops::resize(&img, w.max(1), h.max(1), image::imageops::FilterType::Lanczos3);
                Some(ctx.load_texture(
                    format!("asio-compatible-{dark}-{w}x{h}"),
                    ColorImage::from_rgba_premultiplied(
                        [small.width() as usize, small.height() as usize],
                        small.as_raw(),
                    ),
                    TextureOptions::LINEAR,
                ))
            })
            .as_ref()
            .map(|t| t.id())
    })
}

/// Draw the ASIO Compatible logo `h` points high with its left middle at `at`, in a build that shows the credit.
/// Returns where it was drawn (None: this build has no ASIO, nothing drawn).
pub fn draw_logo(p: &Painter, at: Pos2, h: f32) -> Option<Rect> {
    if !shown() {
        return None;
    }
    let ppp = p.pixels_per_point();
    let size = logo_size(h);
    // (on whole pixels, so the small text in it stays sharp)
    let (w_px, h_px) = ((size.x * ppp).round().max(1.0), (size.y * ppp).round().max(1.0));
    let min = pos2(
        (at.x * ppp).round() / ppp,
        ((at.y - size.y / 2.0) * ppp).round() / ppp,
    );
    let rect = Rect::from_min_size(min, vec2(w_px / ppp, h_px / ppp));
    let tex = texture(p.ctx(), theme::is_dark(), w_px as u32, h_px as u32)?;
    p.image(
        tex,
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    #[cfg(test)]
    DRAWN.with(|d| d.set(d.get() + 1));
    Some(rect)
}

/// Tests: answer `shown` with `on` on this thread (None: the build's own answer again).
#[cfg(test)]
pub fn force(on: Option<bool>) {
    FORCED.with(|f| f.set(on));
}

/// Tests: how many logos were drawn on this thread since the last call.
#[cfg(test)]
pub fn take_drawn() -> usize {
    DRAWN.with(|d| d.replace(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a Windows build has the ASIO SDK in it (qrs-app turns qrs-audio's `asio` feature on there and nowhere
    /// else), so only a Windows build shows the credit: a Mac or Linux build shows neither lines nor logo.
    #[test]
    fn only_a_build_with_asio_shows_the_credit() {
        force(None);
        assert_eq!(qrs_audio::backend::has_asio(), cfg!(windows));
        assert_eq!(shown(), cfg!(windows));
        assert_eq!(about_lines().is_empty(), !cfg!(windows));
    }

    #[test]
    fn the_lines_are_steinbergs_wording() {
        force(Some(true));
        assert_eq!(
            about_lines(),
            [
                "ASIO is a registered trademark of Steinberg Media Technologies GmbH.",
                "This Windows build is distributed under GPLv3 because it includes the ASIO SDK.",
            ]
        );
        assert_eq!(DRIVER, "ASIO® driver");
        force(Some(false));
        assert!(about_lines().is_empty());
        force(None);
    }

    /// The logo is drawn, whole and in its own shape, only where the credit is shown.
    #[test]
    fn the_logo_is_drawn_only_with_the_credit() {
        for (bytes, size) in [(WHITE, WHITE_SIZE), (BW, BW_SIZE)] {
            let img = image::load_from_memory(bytes).unwrap();
            assert_eq!([img.width(), img.height()], size);
        }
        let ctx = egui::Context::default();
        let mut drawn = Vec::new();
        for on in [false, true] {
            force(Some(on));
            take_drawn();
            let mut rect = None;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                rect = draw_logo(ui.painter(), pos2(100.0, 50.0), 30.0);
            });
            out.textures_delta.clear();
            drawn.push((rect, take_drawn()));
        }
        force(None);
        assert_eq!(drawn[0], (None, 0));
        let (rect, n) = drawn[1];
        let rect = rect.unwrap();
        assert_eq!(n, 1);
        // the image's own proportions (within a pixel), its left middle where asked
        let want = logo_size(30.0);
        assert!(
            (rect.width() - want.x).abs() <= 1.0 && (rect.height() - 30.0).abs() <= 1.0,
            "{rect:?}"
        );
        assert!(
            (rect.min.x - 100.0).abs() <= 1.0 && (rect.center().y - 50.0).abs() <= 1.0,
            "{rect:?}"
        );
    }
}
