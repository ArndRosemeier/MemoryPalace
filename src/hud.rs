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

/// The brass medallion in the top right corner that takes the visitor
/// straight back to the entrance hall (Arnd: "a UI button to return to the
/// entrance hall immediately"): an engraved temple front on a brass disc,
/// no words. Returns true when it is clicked.
pub fn home_button(ctx: &egui::Context) -> bool {
    const R: f32 = 25.0;
    let screen = ctx.screen_rect();
    let center = Pos2::new(screen.right() - 22.0 - R, screen.top() + 22.0 + R);
    let rect = egui::Rect::from_center_size(center, egui::vec2(2.0 * R, 2.0 * R));
    let mut clicked = false;
    egui::Area::new(egui::Id::new("home button")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        let (rect, response) = ui.allocate_exact_size(rect.size(), egui::Sense::click());
        let response = response.on_hover_text("Back to the entrance hall (Home key)");
        clicked = response.clicked();
        let hot = response.hovered();
        let c = rect.center();
        let p = ui.painter();
        let lift = if hot { 1.12 } else { 1.0 };
        let tone =
            |r: u8, g: u8, b: u8| Color32::from_rgb((r as f32 * lift).min(255.0) as u8, (g as f32 * lift).min(255.0) as u8, (b as f32 * lift).min(255.0) as u8);
        // A soft shadow, the dark bezel, the brass face lit from the top left.
        p.circle_filled(c + egui::vec2(1.5, 2.5), R + 1.0, Color32::from_black_alpha(110));
        p.circle_filled(c, R, tone(70, 46, 20));
        p.circle_filled(c, R - 2.5, tone(150, 108, 44));
        p.circle_filled(c + egui::vec2(-2.0, -2.5), R - 5.0, tone(196, 152, 72));
        p.circle_filled(c + egui::vec2(-4.0, -5.0), R - 12.0, tone(214, 174, 96));
        p.circle_stroke(c, R - 4.0, egui::Stroke::new(1.0_f32, tone(110, 78, 32)));
        // The engraving: a pediment on two columns round an arched door.
        let ink = tone(62, 40, 16);
        let s = R / 25.0;
        let at = |x: f32, y: f32| c + egui::vec2(x * s, y * s);
        p.add(egui::Shape::convex_polygon(vec![at(-13.0, -5.0), at(0.0, -14.0), at(13.0, -5.0)], ink, egui::Stroke::NONE));
        p.rect_filled(egui::Rect::from_min_max(at(-12.0, -4.0), at(12.0, -2.0)), 0.0, ink);
        p.rect_filled(egui::Rect::from_min_max(at(-12.0, 11.0), at(12.0, 13.0)), 0.0, ink);
        for x in [-11.0, -7.5, 7.5, 11.0] {
            p.rect_filled(egui::Rect::from_min_max(at(x - 1.0, -2.0), at(x + 1.0, 11.0)), 0.0, ink);
        }
        let mut door = vec![at(-4.0, 11.0), at(4.0, 11.0)];
        for k in 0..=8 {
            let a = std::f32::consts::PI * k as f32 / 8.0;
            door.push(at(4.0 * a.cos(), 3.0 - 4.0 * a.sin()));
        }
        p.add(egui::Shape::convex_polygon(door, ink, egui::Stroke::NONE));
    });
    clicked
}

/// The small brass plate under the home medallion: the version, and a
/// click opens "What's new" (Arnd). Returns true when it is clicked.
pub fn whats_new_button(ctx: &egui::Context) -> bool {
    let screen = ctx.screen_rect();
    let size = egui::vec2(58.0, 20.0);
    // Centred under the home medallion (radius 25, 22 px from the corner).
    let centre = Pos2::new(screen.right() - 22.0 - 25.0, screen.top() + 22.0 + 50.0 + 8.0 + size.y * 0.5);
    let rect = egui::Rect::from_center_size(centre, size);
    let mut clicked = false;
    egui::Area::new(egui::Id::new("whats new button")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let response = response.on_hover_text("What's new");
        clicked = response.clicked();
        let lift = if response.hovered() { 1.12 } else { 1.0 };
        let tone =
            |r: u8, g: u8, b: u8| Color32::from_rgb((r as f32 * lift).min(255.0) as u8, (g as f32 * lift).min(255.0) as u8, (b as f32 * lift).min(255.0) as u8);
        let p = ui.painter();
        p.rect_filled(rect.translate(egui::vec2(1.0, 2.0)), 5.0, Color32::from_black_alpha(100));
        p.rect_filled(rect, 5.0, tone(70, 46, 20));
        p.rect_filled(rect.shrink(2.0), 4.0, tone(186, 142, 64));
        p.rect_stroke(rect.shrink(3.5), 3.0, egui::Stroke::new(1.0_f32, tone(110, 78, 32)), egui::StrokeKind::Inside);
        p.text(rect.center(), Align2::CENTER_CENTER, crate::version::current(), FontId::proportional(13.0), tone(58, 36, 14));
    });
    clicked
}

/// The "What's new" window: every version's notes, newest first, until
/// it is closed (its button, the button under the medallion again, Escape).
pub fn whats_new(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return;
    }
    let gold = Color32::from_rgb(240, 214, 160);
    let ink = Color32::from_rgb(232, 222, 204);
    egui::Window::new(egui::RichText::new("What's new").color(gold).size(18.0))
        .id(egui::Id::new("whats new"))
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(460.0, 420.0))
        .anchor(Align2::RIGHT_TOP, egui::vec2(-90.0, 22.0))
        .open(open)
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(28, 20, 12, 242))
                .stroke(egui::Stroke::new(1.5_f32, Color32::from_rgb(196, 152, 72)))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                for e in crate::version::entries() {
                    ui.label(egui::RichText::new(format!("{}   {}", e.version, e.date)).color(gold).size(16.0).strong());
                    for n in &e.notes {
                        ui.label(egui::RichText::new(format!("•  {n}")).color(ink).size(14.0));
                    }
                    ui.add_space(10.0);
                }
            });
        });
}
