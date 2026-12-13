//! The palace's own lettering: fonts, the title card shown on entering a
//! room, and the key hints that fade once you have read them.
//!
//! Fonts (SIL Open Font License, texts in `assets/fonts/`): Alegreya Sans
//! for everyday HUD text, Cinzel for room titles (inscription capitals, as
//! cut over a museum door), IM Fell English Italic for the line under them.

use engine::egui::{self, Align2, Color32, FontFamily, FontId, Pos2, Stroke};
use engine::prelude::*;
use std::sync::Arc;

const SANS: &[u8] = include_bytes!("../assets/fonts/AlegreyaSans-Regular.ttf");
const SANS_MEDIUM: &[u8] = include_bytes!("../assets/fonts/AlegreyaSans-Medium.ttf");
const TITLE: &[u8] = include_bytes!("../assets/fonts/Cinzel-Medium.ttf");
const ITALIC: &[u8] = include_bytes!("../assets/fonts/IMFellEnglish-Italic.ttf");

/// How long a title card stays: in, held, out (seconds).
const CARD_IN: f32 = 0.6;
const CARD_HOLD: f32 = 2.6;
const CARD_OUT: f32 = 1.2;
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

/// 0 → 1 → 0 over a card's life.
fn envelope(age: f32) -> f32 {
    if age < 0.0 {
        0.0
    } else if age < CARD_IN {
        smooth(age / CARD_IN)
    } else if age < CARD_IN + CARD_HOLD {
        1.0
    } else {
        1.0 - smooth(((age - CARD_IN - CARD_HOLD) / CARD_OUT).min(1.0))
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn gold(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(246, 226, 180, (a * 255.0) as u8)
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

/// The room name, large and centred, as you come in.
#[derive(Default)]
pub struct TitleCard {
    shown_for: Option<usize>,
    text: String,
    sub: String,
    since: f32,
}

impl TitleCard {
    /// Start a card when the visitor is in a new room.
    pub fn enter(&mut self, room: usize, name: &str, pictures: usize, now: f32) {
        if self.shown_for == Some(room) {
            return;
        }
        self.shown_for = Some(room);
        self.text = name.to_uppercase();
        self.sub = match pictures {
            0 => "a quiet hall".to_string(),
            1 => "one picture".to_string(),
            n => format!("{n} pictures"),
        };
        self.since = now;
    }

    pub fn draw(&self, frame: &Frame) {
        let a = envelope(frame.time - self.since);
        if a <= 0.0 || self.text.is_empty() {
            return;
        }
        let ctx = frame.ui.ctx();
        let screen = ctx.screen_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("title card")));
        let mid = Pos2::new(screen.center().x, screen.top() + screen.height() * 0.3);
        // A dark band behind, feathered at both ends, so the title reads on any wall.
        let band_h = 120.0;
        let half_w = (screen.width() * 0.32).max(360.0);
        let steps = 24;
        for i in 0..steps {
            let t0 = i as f32 / steps as f32;
            let t1 = (i + 1) as f32 / steps as f32;
            let k = 1.0 - (t0 + t1) * 0.5;
            let alpha = (a * 110.0 * smooth(k)) as u8;
            for side in [-1.0f32, 1.0] {
                let x0 = mid.x + side * half_w * t0;
                let x1 = mid.x + side * half_w * t1;
                let r = egui::Rect::from_min_max(Pos2::new(x0.min(x1), mid.y - band_h * 0.5), Pos2::new(x0.max(x1), mid.y + band_h * 0.5));
                p.rect_filled(r, 0.0, Color32::from_black_alpha(alpha));
            }
        }
        // The title rises a little as it fades in.
        let rise = (1.0 - smooth(((frame.time - self.since) / CARD_IN).min(1.0))) * 10.0;
        let size = if self.text.chars().count() > 28 { 34.0 } else { 44.0 };
        let r = lettering(
            &p,
            mid + egui::vec2(0.0, -14.0 + rise),
            Align2::CENTER_CENTER,
            &self.text,
            FontId::new(size, FontFamily::Name("title".into())),
            gold(a),
            a,
        );
        // A gilt rule with a diamond in the middle.
        let y = r.bottom() + 10.0;
        let w = (r.width() * 0.5 + 30.0).min(half_w * 0.8);
        let line = Color32::from_rgba_unmultiplied(214, 178, 110, (a * 220.0) as u8);
        p.line_segment([Pos2::new(mid.x - w, y), Pos2::new(mid.x - 9.0, y)], Stroke::new(1.2_f32, line));
        p.line_segment([Pos2::new(mid.x + 9.0, y), Pos2::new(mid.x + w, y)], Stroke::new(1.2_f32, line));
        let d = 4.5;
        p.add(egui::Shape::convex_polygon(
            vec![Pos2::new(mid.x, y - d), Pos2::new(mid.x + d, y), Pos2::new(mid.x, y + d), Pos2::new(mid.x - d, y)],
            line,
            Stroke::NONE,
        ));
        lettering(
            &p,
            Pos2::new(mid.x, y + 22.0),
            Align2::CENTER_CENTER,
            &self.sub,
            FontId::new(21.0, FontFamily::Name("italic".into())),
            Color32::from_rgba_unmultiplied(232, 218, 196, (a * 235.0) as u8),
            a,
        );
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_fades_in_holds_and_goes() {
        assert_eq!(envelope(-1.0), 0.0);
        assert!(envelope(0.1) > 0.0 && envelope(0.1) < 1.0);
        assert_eq!(envelope(CARD_IN + 1.0), 1.0);
        assert_eq!(envelope(CARD_IN + CARD_HOLD + CARD_OUT + 0.1), 0.0);
    }

    #[test]
    fn a_room_gets_its_card_once() {
        let mut c = TitleCard::default();
        c.enter(3, "June 2021", 40, 1.0);
        c.enter(3, "June 2021", 40, 9.0);
        assert_eq!(c.since, 1.0);
        assert_eq!(c.sub, "40 pictures");
        c.enter(4, "Garden", 1, 9.0);
        assert_eq!((c.text.as_str(), c.sub.as_str(), c.since), ("GARDEN", "one picture", 9.0));
    }
}
