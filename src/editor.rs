//! Edit mode: shape the room you stand in.
//!
//! Tab turns it on. The part under the cursor (a wall, a corner, the floor,
//! the ceiling) gets a soft outline; a click selects it (Shift+click adds or
//! removes); the mouse wheel moves the selection away from you or towards
//! you, 0.5 m a notch (10 cm with Shift). Dragging along a wall marks a
//! stretch: the wheel then pushes it out as a nook (or in as a pier). With
//! walls, floor or ceiling selected, a strip of finishes shows at the bottom.
//! Ctrl+Z undoes; changes are saved to the library database after a second.
//!
//! The geometry rules are in `edit.rs`; the room is rebuilt by
//! `Palace::reshape`. This file only turns input into those calls.

use crate::build::{self, Surface};
use crate::edit::{self, Part};
use crate::palace::Palace;
use engine::egui;
use engine::prelude::*;
use std::collections::HashMap;

/// Wheel points per notch (one click of a mouse wheel; trackpads add up).
pub const NOTCH: f32 = 40.0;
/// Wheel notches further apart than this start a new undo step.
const GESTURE_GAP: f32 = 0.6;
/// Seconds after the last change before shapes are written to the database.
const SAVE_AFTER: f32 = 1.0;
const UNDO_DEPTH: usize = 100;
/// How long a message stays on screen.
const MESSAGE_TIME: f32 = 3.5;

/// The selection outline breathes, so it reads as "this one" at a glance.
const PULSE: &str = r#"
fn material(m: MaterialIn, base: MaterialOut) -> MaterialOut {
    var o = base;
    let beat = 0.5 + 0.5 * sin(m.time * 4.2);
    o.emission = vec3<f32>(1.0, 0.62, 0.20) * (1.3 + 2.2 * beat);
    return o;
}
"#;

/// A short sound where the editor did (or refused) something.
fn knock(world: &mut World, at: Vec3, ok: bool) {
    let stock = if ok { Stock::KnockSoft } else { Stock::KnockHard };
    world.play_sound(&Sound::stock(stock, 0), PlaySound::at(at));
}

#[derive(Default)]
pub struct Editor {
    pub on: bool,
    hover: Option<Part>,
    pub selected: Vec<Part>,
    /// Where the left button went down: wall and distance along it.
    press: Option<(Option<(usize, f32)>, bool)>,
    drag_to: Option<f32>,
    wheel: f32,
    /// Time of the last change, and the selection it was made with (for
    /// grouping undo steps and debouncing saves).
    last_change: f32,
    last_selection: Vec<Part>,
    undo: HashMap<String, Vec<edit::Shape>>,
    outline: Vec<EntityId>,
    outline_for: Option<(usize, Option<Part>, Vec<Part>, u64)>,
    revision: u64,
    room: usize,
    message: Option<(String, f32)>,
    swatches: HashMap<String, egui::TextureHandle>,
    /// The breathing glow of the selected outline.
    pulse: Option<CustomMaterialId>,
}

impl Editor {
    /// One frame of edit mode (and the saving of shapes, always).
    pub fn frame(&mut self, world: &mut World, frame: &Frame, palace: &mut Palace, feet: Vec3, eye: Vec3) -> EngineResult<()> {
        let input = &frame.input;
        if input.pressed(Key::Tab) {
            self.set_on(world, !self.on);
        }
        if palace.has_unsaved() && frame.time - self.last_change > SAVE_AFTER {
            if let Err(e) = palace.save() {
                self.say(format!("Could not save the room shapes: {e}"), frame.time);
            }
        }
        if self.room != palace.current {
            self.room = palace.current;
            self.selected.clear();
            self.press = None;
        }
        if !self.on {
            self.clear_outline(world);
            return Ok(());
        }
        let ctx = frame.ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.selected.is_empty() {
                self.set_on(world, false);
                return Ok(());
            }
            self.selected.clear();
        }
        if input.down(Key::Ctrl) && input.pressed(Key::Z) {
            self.undo_step(world, palace, feet, frame.time)?;
        }
        let over_ui = ctx.is_pointer_over_area();
        let shape = palace.shape_of(palace.current);
        let origin = palace.rooms[&palace.current].origin;
        let (ray_from, ray_dir) = world.cursor_ray(frame);
        self.hover = if over_ui { None } else { edit::pick(&shape, ray_from - origin, ray_dir).map(|h| h.0) };
        let along = if over_ui { None } else { edit::pick(&shape, ray_from - origin, ray_dir).and_then(|(p, _, s)| wall_of(p, &shape).map(|w| (w, s))) };

        // Click, Shift+click, or drag along a wall.
        if input.mouse_clicked(MouseButton::Left) {
            self.press = Some((along, input.down(Key::Shift)));
            self.drag_to = None;
        }
        if let Some((Some((wall, _)), _)) = self.press {
            if let Some((w, s)) = along {
                if w == wall {
                    self.drag_to = Some(s);
                }
            }
        }
        if self.press.is_some() && !input.mouse_down(MouseButton::Left) {
            let (start, shift) = self.press.take().expect("press");
            let stretch = match (start, self.drag_to) {
                (Some((edge, from)), Some(to)) if (to - from).abs() >= edit::MIN_NOOK * 0.5 => {
                    Some(Part::Stretch { edge, from: from.min(to), to: from.max(to) })
                }
                _ => None,
            };
            match (stretch, self.hover) {
                (Some(s), _) => self.selected = vec![s],
                (None, Some(p)) if shift => {
                    if let Some(i) = self.selected.iter().position(|q| *q == p) {
                        self.selected.remove(i);
                    } else {
                        self.selected.push(p);
                    }
                }
                (None, Some(p)) => self.selected = vec![p],
                (None, None) => self.selected.clear(),
            }
        }

        // The wheel: away from you or towards you, a notch at a time.
        if !over_ui {
            self.wheel += ctx.input(|i| i.raw_scroll_delta.y);
        } else {
            self.wheel = 0.0;
        }
        let step = if input.down(Key::Shift) { edit::FINE } else { edit::STEP };
        while self.wheel.abs() >= NOTCH {
            let away = self.wheel > 0.0;
            self.wheel -= NOTCH * self.wheel.signum();
            if self.selected.is_empty() {
                self.say("Click a wall, corner or the ceiling first", frame.time);
                self.wheel = 0.0;
                break;
            }
            match self.nudge(world, palace, feet, eye, ray_dir, away, step, frame.time)? {
                Ok(()) => knock(world, eye + ray_dir * 2.0, true),
                Err(e) => {
                    knock(world, eye + ray_dir * 2.0, false);
                    self.say(e, frame.time);
                    self.wheel = 0.0;
                }
            }
        }

        self.finish_strip(world, &ctx, palace, feet, frame.time)?;
        self.update_outline(world, palace)?;
        self.hud(frame, palace);
        Ok(())
    }

    pub fn set_on(&mut self, world: &mut World, on: bool) {
        self.on = on;
        // Escape deselects while editing; it quits the app only outside.
        world.set_escape_quits(!on);
        if !on {
            self.selected.clear();
            self.press = None;
            self.clear_outline(world);
        }
    }

    pub fn say(&mut self, text: impl Into<String>, now: f32) {
        self.message = Some((text.into(), now));
    }

    /// Keep the room's shape before a change, once per gesture.
    fn remember(&mut self, palace: &Palace, now: f32) {
        if now - self.last_change > GESTURE_GAP || self.selected != self.last_selection {
            let stack = self.undo.entry(palace.room_key(palace.current)).or_default();
            stack.push(palace.shape_of(palace.current));
            if stack.len() > UNDO_DEPTH {
                stack.remove(0);
            }
        }
        self.last_change = now;
        self.last_selection = self.selected.clone();
    }

    /// Move the selection one notch. `Ok(Err(reason))` when it cannot move.
    #[allow(clippy::too_many_arguments)]
    pub fn nudge(
        &mut self,
        world: &mut World,
        palace: &mut Palace,
        feet: Vec3,
        eye: Vec3,
        look: Vec3,
        away: bool,
        step: f32,
        now: f32,
    ) -> EngineResult<Result<(), String>> {
        let origin = palace.rooms[&palace.current].origin;
        let mut shape = palace.shape_of(palace.current);
        let mut next = Vec::new();
        let parts = self.selected.clone();
        for (i, part) in parts.iter().enumerate() {
            let corners = shape.floor.len();
            match edit::nudge(&shape, *part, eye - origin, look, away, step) {
                Ok((s, p)) => {
                    shape = s;
                    next.extend(p);
                    // Corners came or went: the other parts' numbers changed.
                    if shape.floor.len() != corners && i + 1 < parts.len() {
                        break;
                    }
                }
                Err(e) => return Ok(Err(e)),
            }
        }
        self.remember(palace, now);
        match palace.reshape(world, shape, feet)? {
            Ok(()) => {
                self.selected = next;
                self.last_selection = self.selected.clone();
                self.revision += 1;
                Ok(Ok(()))
            }
            Err(e) => {
                // Nothing changed: forget the undo step just taken.
                if let Some(stack) = self.undo.get_mut(&palace.room_key(palace.current)) {
                    if stack.last() == Some(&palace.shape_of(palace.current)) {
                        stack.pop();
                    }
                }
                self.last_change = 0.0;
                Ok(Err(e))
            }
        }
    }

    /// Give a surface of the current room a finish.
    pub fn set_finish(
        &mut self,
        world: &mut World,
        palace: &mut Palace,
        feet: Vec3,
        surface: Surface,
        name: &str,
        now: f32,
    ) -> EngineResult<Result<(), String>> {
        let mut shape = palace.shape_of(palace.current);
        let slot = match surface {
            Surface::Walls => &mut shape.look.walls,
            Surface::Floor => &mut shape.look.floor,
            Surface::Ceiling => &mut shape.look.ceiling,
        };
        if slot == name {
            return Ok(Ok(()));
        }
        *slot = name.to_string();
        self.last_change = 0.0; // always its own undo step
        self.remember(palace, now);
        let r = palace.reshape(world, shape, feet)?;
        if r.is_ok() {
            self.revision += 1;
        }
        Ok(r)
    }

    pub fn undo_step(&mut self, world: &mut World, palace: &mut Palace, feet: Vec3, now: f32) -> EngineResult<()> {
        let key = palace.room_key(palace.current);
        let Some(shape) = self.undo.get_mut(&key).and_then(|s| s.pop()) else {
            self.say("Nothing to undo in this room", now);
            return Ok(());
        };
        match palace.reshape(world, shape, feet)? {
            Ok(()) => {
                self.selected.clear();
                self.revision += 1;
                self.last_change = now;
            }
            Err(e) => self.say(format!("Cannot undo: {e}"), now),
        }
        Ok(())
    }

    /// The surface the selection's finishes are for.
    fn surface(&self) -> Option<Surface> {
        self.selected.first().map(|p| match p {
            Part::Floor => Surface::Floor,
            Part::Ceiling => Surface::Ceiling,
            _ => Surface::Walls,
        })
    }

    /// A strip of finishes along the bottom for the selected surface.
    fn finish_strip(&mut self, world: &mut World, ctx: &egui::Context, palace: &mut Palace, feet: Vec3, now: f32) -> EngineResult<()> {
        let Some(surface) = self.surface() else { return Ok(()) };
        let current = {
            let look = &palace.shape_of(palace.current).look;
            match surface {
                Surface::Walls => look.walls.clone(),
                Surface::Floor => look.floor.clone(),
                Surface::Ceiling => look.ceiling.clone(),
            }
        };
        let mut chosen = None;
        let finishes = build::finishes(surface);
        egui::Area::new(egui::Id::new("finishes")).anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -46.0)).show(ctx, |ui| {
            egui::Frame::new().fill(egui::Color32::from_black_alpha(170)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let title = match surface {
                        Surface::Walls => "Walls",
                        Surface::Floor => "Floor",
                        Surface::Ceiling => "Ceiling",
                    };
                    ui.label(egui::RichText::new(title).color(egui::Color32::from_rgb(240, 226, 200)).size(15.0));
                    for f in &finishes {
                        let tex = self.swatch(ctx, surface, f);
                        ui.vertical(|ui| {
                            let picked = f.name == current;
                            let img = egui::Image::new((tex.id(), egui::vec2(64.0, 64.0))).corner_radius(4.0);
                            let button = egui::ImageButton::new(img).selected(picked);
                            if ui.add(button).on_hover_text(f.name).clicked() {
                                chosen = Some(f.name);
                            }
                            let color = if picked { egui::Color32::from_rgb(255, 200, 110) } else { egui::Color32::from_rgb(210, 200, 185) };
                            ui.label(egui::RichText::new(f.name).size(11.0).color(color));
                        });
                    }
                });
            });
        });
        if let Some(name) = chosen {
            let eye = feet + Vec3::Y * 1.6;
            match self.set_finish(world, palace, feet, surface, name, now)? {
                Ok(()) => knock(world, eye, true),
                Err(e) => {
                    knock(world, eye, false);
                    self.say(e, now);
                }
            }
        }
        Ok(())
    }

    /// A small picture of a finish, made once from its texture layer.
    fn swatch(&mut self, ctx: &egui::Context, surface: Surface, f: &build::Finish) -> egui::TextureHandle {
        let key = format!("{surface:?}/{}", f.name);
        self.swatches
            .entry(key.clone())
            .or_insert_with(|| {
                let layer = engine::texgen::layer(f.layer);
                const S: usize = 64;
                let size = layer.size as usize;
                let tint = f.tint.to_srgba8();
                let mut px = Vec::with_capacity(S * S * 4);
                for y in 0..S {
                    for x in 0..S {
                        // A quarter of the tile, so the pattern reads at this size.
                        let (sx, sy) = (x * size / (S * 2), y * size / (S * 2));
                        let i = (sy * size + sx) * 4;
                        for (c, t) in tint.iter().take(3).enumerate() {
                            px.push((layer.albedo[i + c] as u32 * *t as u32 / 255) as u8);
                        }
                        px.push(255);
                    }
                }
                ctx.load_texture(key, egui::ColorImage::from_rgba_unmultiplied([S, S], &px), egui::TextureOptions::LINEAR)
            })
            .clone()
    }

    fn hud(&mut self, frame: &Frame, palace: &Palace) {
        frame.ui.text_styled(Anchor::Top, format!("Shaping {}", palace.node(palace.current).name), 20.0, rgb(255, 210, 130));
        let hint = match self.selected.first() {
            None => "Click a wall, corner, floor or ceiling. Drag along a wall to mark a nook. Tab: done",
            Some(Part::Stretch { .. }) => "Wheel pushes the marked stretch out as a nook (or in). Escape: deselect",
            Some(Part::Floor) => "Choose a floor below. Escape: deselect",
            Some(_) => "Wheel moves it away or towards you (Shift: 10 cm). Ctrl+Z undo. Escape: deselect",
        };
        frame.ui.text_styled(Anchor::Top, measure(&palace.shape_of(palace.current), self.selected.first().copied()), 16.0, rgb(240, 228, 206));
        frame.ui.text_styled(Anchor::Bottom, hint, 16.0, rgb(255, 226, 180));
        if let Some((text, at)) = &self.message {
            if frame.time - at < MESSAGE_TIME {
                frame.ui.text_styled(Anchor::Center, text, 18.0, rgb(255, 196, 160));
            } else {
                self.message = None;
            }
        }
    }

    fn clear_outline(&mut self, world: &mut World) {
        for e in self.outline.drain(..) {
            world.despawn(e);
        }
        self.outline_for = None;
    }

    /// Glowing lines round the hovered and selected parts.
    fn update_outline(&mut self, world: &mut World, palace: &Palace) -> EngineResult<()> {
        let key = (palace.current, self.hover, self.selected.clone(), self.revision);
        if self.outline_for.as_ref() == Some(&key) {
            return Ok(());
        }
        self.clear_outline(world);
        let shape = palace.shape_of(palace.current);
        let origin = palace.rooms[&palace.current].origin;
        for (parts, color, glow, t) in [
            (self.selected.clone(), rgb(255, 184, 70), 4.0, 0.05),
            (self.hover.into_iter().filter(|h| !self.selected.contains(h)).collect(), rgb(255, 240, 210), 1.6, 0.03),
        ] {
            if parts.is_empty() {
                continue;
            }
            let mut m = Mesh::new();
            for p in parts {
                outline(&mut m, &shape, p, t, color)?;
            }
            m.set_surface_material(SurfaceMaterial { emission: glow, roughness: 0.6, ..SurfaceMaterial::default() });
            let id = world.place(m, Place::new(origin.x, origin.y, origin.z))?;
            if glow > 2.0 {
                let pulse = match self.pulse {
                    Some(p) => p,
                    None => *self.pulse.insert(world.add_material(CustomMaterial::new("selection pulse", PULSE))?),
                };
                world.set_custom_material(id, pulse)?;
            }
            self.outline.push(id);
        }
        self.outline_for = Some(key);
        Ok(())
    }
}

/// The room's size, and the selected part's, in words.
fn measure(s: &edit::Shape, part: Option<Part>) -> String {
    let (lo, hi) = s.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let size = hi - lo;
    let room = format!("{:.1} × {:.1} m, {:.0} m², ceiling {:.1} m", size.x, size.y, s.area(), s.height);
    let part = match part {
        Some(Part::Wall(e)) => format!("  ·  wall {:.2} m long", s.edge_len(e)),
        Some(Part::Stretch { from, to, .. }) => format!("  ·  stretch {:.2} m wide", to - from),
        _ => String::new(),
    };
    room + &part
}

/// The wall a picked part lies on, for marking stretches.
fn wall_of(p: Part, _shape: &edit::Shape) -> Option<usize> {
    match p {
        Part::Wall(e) => Some(e),
        _ => None,
    }
}

/// A thin glowing bar from `a` to `b`.
fn bar(m: &mut Mesh, a: Vec3, b: Vec3, t: f32, color: Color) -> EngineResult<()> {
    let len = a.distance(b);
    if len < 1e-3 {
        return Ok(());
    }
    let ax = (b - a) / len;
    let helper = if ax.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let az = ax.cross(helper).normalize();
    let ay = az.cross(ax);
    build::push_box(m, (a + b) * 0.5, ax, ay, az, Vec3::new(len * 0.5 + t * 0.5, t * 0.5, t * 0.5), color)
}

/// The outline of one part, in the room's frame.
fn outline(m: &mut Mesh, s: &edit::Shape, part: Part, t: f32, color: Color) -> EngineResult<()> {
    let h = s.height;
    let at = |p: Vec2, y: f32| Vec3::new(p.x, y, p.y);
    // In front of the dado, cornice and skirting (up to 20 cm deep), so the
    // lines never lie on their faces.
    let inset = 0.235;
    let wall_box = |m: &mut Mesh, e: usize, from: f32, to: f32| -> EngineResult<()> {
        let (a, _) = s.edge(e);
        let (d, out) = s.edge_out(e);
        let p = a + d * from - out * inset;
        let q = a + d * to - out * inset;
        let (lo, hi) = (t, h - t);
        bar(m, at(p, lo), at(q, lo), t, color)?;
        bar(m, at(p, hi), at(q, hi), t, color)?;
        bar(m, at(p, lo), at(p, hi), t, color)?;
        bar(m, at(q, lo), at(q, hi), t, color)
    };
    let ring = |m: &mut Mesh, y: f32| -> EngineResult<()> {
        let n = s.floor.len();
        for i in 0..n {
            let (a, b) = s.edge(i);
            let (_, out) = s.edge_out(i);
            bar(m, at(a - out * inset, y), at(b - out * inset, y), t, color)?;
        }
        Ok(())
    };
    match part {
        Part::Wall(e) => wall_box(m, e, inset, s.edge_len(e) - inset),
        Part::Stretch { edge, from, to } => wall_box(m, edge, from, to),
        Part::Corner(v) => {
            let n = s.floor.len();
            let c = s.floor[v];
            let inward = ((s.floor[(v + n - 1) % n] - c).normalize_or_zero() + (s.floor[(v + 1) % n] - c).normalize_or_zero()).normalize_or_zero();
            let p = c + inward * (inset * std::f32::consts::SQRT_2);
            bar(m, at(p, 0.0), at(p, h), t * 2.5, color)
        }
        Part::Floor => ring(m, t),
        Part::Ceiling => ring(m, h - t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readout_names_the_room_and_the_wall() {
        let floor = vec![Vec2::new(0.0, 0.0), Vec2::new(12.0, 0.0), Vec2::new(12.0, 8.0), Vec2::new(0.0, 8.0)];
        let s = edit::Shape { floor, height: 5.2, doors: vec![], look: edit::Look::default() };
        assert_eq!(measure(&s, None), "12.0 × 8.0 m, 96 m², ceiling 5.2 m");
        assert!(measure(&s, Some(Part::Wall(1))).ends_with("wall 8.00 m long"));
    }
}
