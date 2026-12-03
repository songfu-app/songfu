//! The app's mark at the top of the sidebar, loaded once as a texture. SongFu shows its own icon (the tape reel)
//! in every theme; quickRS's gold and graphite picks stay in assets for upstream.

use std::cell::RefCell;
use std::collections::HashMap;

use eframe::egui;
use egui::{ColorImage, TextureHandle, TextureId, TextureOptions};

const SONGFU: &[u8] = include_bytes!("../../../assets/icons/songfu-pick.png");

thread_local! {
    static PICKS: RefCell<HashMap<&'static str, Option<TextureHandle>>> = RefCell::new(HashMap::new());
}

pub fn pick(ctx: &egui::Context, name: &'static str) -> Option<TextureId> {
    PICKS.with(|m| {
        let mut m = m.borrow_mut();
        m.entry(name)
            .or_insert_with(|| {
                let bytes = SONGFU;
                let img = image::load_from_memory(bytes).ok()?.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                Some(ctx.load_texture(
                    name,
                    ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
                    TextureOptions::LINEAR,
                ))
            })
            .as_ref()
            .map(|t| t.id())
    })
}
