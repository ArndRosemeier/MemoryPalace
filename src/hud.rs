//! The palace's own screen lettering: fonts and the key hints that fade
//! once you have read them (room names are 3D, see `lettering.rs`).
//!
//! Fonts (SIL Open Font License, texts in `assets/fonts/`): Alegreya Sans
//! for everyday HUD text, Cinzel for room titles (inscription capitals, as
//! cut over a museum door), IM Fell English Italic for the line under them.

use engine::egui::{self, Align2, Color32, FontFamily, FontId, Pos2};
use engine::prelude::*;
use std::sync::Arc;

const SANS: &[u8] = include_bytes!("../assets/fonts/AlegreyaSans-Regular.ttf");
const SANS_MEDIUM: &[u8] = include_bytes!("../assets/fonts/AlegreyaSans-Medium.ttf");
const TITLE: &[u8] = include_bytes!("../assets/fonts/Cinzel-Medium.ttf");
const ITALIC: &[u8] = include_bytes!("../assets/fonts/IMFellEnglish-Italic.ttf");

/// Key hints show this long after entering, then fade to a small reminder.
const HINT_TIME: f32 = 12.0;
const HINT_FADE: f32 = 1.5;

/// Give egui the palace's fonts (call once, on the first frame).
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (key, bytes) in [("sans", SANS), ("sans-medium", SANS_MEDIUM), ("title", TITLE), ("italic", ITALIC)] {
        defs.font_data.insert(key.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let with = |first: &str| {
        let mut list = vec![first.to_string()];
        list.extend(fallback.iter().cloned());
        list
    };
    defs.families.insert(FontFamily::Proportional, with("sans"));
    defs.families.insert(FontFamily::Name("medium".into()), with("sans-medium"));
    defs.families.insert(FontFamily::Name("title".into()), with("title"));
    defs.families.insert(FontFamily::Name("italic".into()), with("italic"));
    ctx.set_fonts(defs);
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Text with a soft dark shadow, in a named family.
fn lettering(p: &egui::Painter, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32, a: f32) -> egui::Rect {
    let shadow = Color32::from_black_alpha((150.0 * a) as u8);
    let off = (font.size / 18.0).max(1.0);
    for d in [egui::vec2(off, off), egui::vec2(0.0, off * 1.6)] {
        p.text(at + d, align, text, font.clone(), shadow);
    }
    p.text(at, align, text, font, color)
}

/// Key hints that step back once read: full for a while, then a small
/// reminder; H brings them back.
#[derive(Default)]
pub struct Hints {
    since: Option<f32>,
}

impl Hints {
    pub fn draw(&mut self, frame: &Frame, full: &str) {
        let since = *self.since.get_or_insert(frame.time);
        if frame.input.pressed(Key::H) {
            self.since = Some(frame.time);
        }
        let age = frame.time - since;
        let a = 1.0 - smooth((age - HINT_TIME) / HINT_FADE);
        let ctx = frame.ui.ctx();
        let screen = ctx.screen_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("hints")));
        let at = Pos2::new(screen.center().x, screen.bottom() - 26.0);
        if a > 0.01 {
            let c = Color32::from_rgba_unmultiplied(236, 226, 208, (a * 255.0) as u8);
            lettering(&p, at, Align2::CENTER_BOTTOM, full, FontId::proportional(17.0), c, a);
        }
        if a < 0.99 {
            let b = (1.0 - a) * 0.6;
            let c = Color32::from_rgba_unmultiplied(214, 204, 188, (b * 255.0) as u8);
            lettering(&p, at, Align2::CENTER_BOTTOM, "H shows the keys", FontId::proportional(14.0), c, b);
        }
    }
}
