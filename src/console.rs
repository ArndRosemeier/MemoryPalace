//! The console in the entrance hall: a riveted brass and copper desk in the
//! manner of a Jules Verne control room, worked with the mouse in the 3D
//! world, never through a window.
//!
//! - The **name drum** carries engraved brass plates: the folders where the
//!   selector stands. The wheel (over the drum) or the crank turns it; a
//!   click on the plate facing you goes into that folder; the chevron plate
//!   goes up a level.
//! - The **lever** with the garnet knob opens the folder the drum faces (or,
//!   facing the chevron, the folder being shown) as the palace's library.
//! - Two **gauges**: how many pictures the palace holds (log scale), and a
//!   needle that works while the library is being looked over.
//! - **Emblems** over the doors to the wings: a filing cabinet for the
//!   folders, a desk calendar for the months.
//!
//! The props come from AssetGenerator (`tools/props/console.py` there); the
//! plates and gauge faces are painted in `engrave.rs`.

use crate::browse::{Browser, Entry};
use crate::engrave::{self, Mark};
use crate::layout::{Sort, Tree};
use crate::palace::{self, Palace};
use engine::prelude::*;
use std::path::{Path, PathBuf};

/// Entries the drum turns per plate (degrees between plates).
const STEP_DEG: f32 = 30.0;
/// The angle of the plate that faces the visitor, up from level.
const FRONT_DEG: f32 = 35.0;
/// Drum axle and plate radius, in the desk's own coordinates (Y up, +Z to the visitor).
const AXLE: Vec3 = Vec3::new(0.0, 1.15, 0.06);
const PLATE_R: f32 = 0.168;
const PLATE_W: f32 = 0.47;
const PLATE_H: f32 = 0.072;
const PLATE_T: f32 = 0.008;
/// Plates on the drum at once (one slot per 30 degrees).
const SLOTS: usize = 12;
/// The crank's axle (right end of the drum axle) and the lever's pivot.
const CRANK: Vec3 = Vec3::new(0.36, 1.15, 0.06);
const LEVER: Vec3 = Vec3::new(0.53, 0.955, 0.3);
const LEVER_REST: f32 = -20.0;
const LEVER_PULLED: f32 = 42.0;
/// Gauge centres (faces toward +Z).
const GAUGES: [Vec3; 2] = [Vec3::new(-0.27, 1.43, -0.273), Vec3::new(0.27, 1.43, -0.273)];
/// The register plate: the folder being shown, on the sloping plate in front of the drum.
const REGISTER: Vec3 = Vec3::new(0.0, 0.951, 0.41);
/// The door emblems are built at desk size; over a door they are seen from afar.
const EMBLEM_SCALE: f32 = 1.5;
/// Half the desk's footprint, for walking round it.
const HALF: Vec2 = Vec2::new(0.78, 0.52);
/// How far in front of the desk the visitor first stands.
pub const STAND: f32 = 1.6;

static DESK: &[u8] = include_bytes!("../assets/props/prop_console_desk.glb");
static DRUM: &[u8] = include_bytes!("../assets/props/prop_console_drum.glb");
static CRANK_GLB: &[u8] = include_bytes!("../assets/props/prop_console_crank.glb");
static LEVER_GLB: &[u8] = include_bytes!("../assets/props/prop_console_lever.glb");
static EMBLEM_FOLDER: &[u8] = include_bytes!("../assets/props/prop_emblem_folder.glb");
static EMBLEM_MONTH: &[u8] = include_bytes!("../assets/props/prop_emblem_month.glb");
static CLICK: &[u8] = include_bytes!("../assets/sounds/click.mp3");
static CLUNK: &[u8] = include_bytes!("../assets/sounds/clunk.mp3");
static WHIRR: &[u8] = include_bytes!("../assets/sounds/whirr.mp3");

/// The console's meshes and sounds, loaded once.
pub struct Kit {
    desk: ModelScene,
    drum: ModelScene,
    crank: ModelScene,
    lever: ModelScene,
    folder: ModelScene,
    month: ModelScene,
    faces: [Mesh; 2],
    click: Sound,
    clunk: Sound,
    whirr: Sound,
}

impl Kit {
    pub fn load() -> EngineResult<Kit> {
        let mut desk = Model::load_scene_bytes(DESK)?;
        // The amber tubes glow: the glass softly, the filament brightly.
        for part in &mut desk.parts {
            if part.albedo().is_some() {
                // Fully metallic brass mirrors the dark hall above and reads
                // black on the deck; a little diffuse keeps it golden.
                let mut m = part.surface_material();
                m.metallic = m.metallic.min(0.65);
                m.roughness = m.roughness.max(0.42);
                part.set_surface_material(m);
                continue;
            }
            let thin = part.bounds().is_some_and(|(lo, hi)| (hi.z - lo.z) < 0.02);
            let mut m = part.surface_material();
            m.emission = if thin { 3.0 } else { 0.35 };
            m.roughness = 0.1;
            part.paint_all(if thin { rgb(255, 176, 90) } else { rgb(196, 104, 34) });
            part.set_surface_material(m);
        }
        Ok(Kit {
            desk,
            drum: Model::load_scene_bytes(DRUM)?,
            crank: Model::load_scene_bytes(CRANK_GLB)?,
            lever: Model::load_scene_bytes(LEVER_GLB)?,
            folder: Model::load_scene_bytes(EMBLEM_FOLDER)?,
            month: Model::load_scene_bytes(EMBLEM_MONTH)?,
            faces: [face_mesh(engrave::Dial::Pictures)?, face_mesh(engrave::Dial::Search)?],
            click: Sound::from_bytes(CLICK)?,
            clunk: Sound::from_bytes(CLUNK)?,
            whirr: Sound::from_bytes(WHIRR)?,
        })
    }
}

/// What the visitor asked the console for this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Open this folder as the palace's library.
    Open(PathBuf),
}

/// A part the mouse can work.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    /// A plate on the drum, by entry index.
    Plate(usize),
    /// The drum itself (for the wheel).
    Drum,
    Crank,
    Lever,
}

struct Slot {
    entity: Option<EntityId>,
    /// (entry, browser generation, mark) shown now.
    shows: Option<(usize, u64, Mark)>,
}

/// The state the gauges read, given by the app each frame.
pub struct Readings {
    pub pictures: usize,
    pub working: bool,
}

pub struct Console {
    /// Feet of the desk's middle, and the way its front faces.
    origin: Vec3,
    yaw: f32,
    fixed: Vec<EntityId>,
    drum: Vec<EntityId>,
    crank: Vec<EntityId>,
    lever: Vec<EntityId>,
    needles: Vec<EntityId>,
    register: Option<(EntityId, u64)>,
    slots: Vec<Slot>,
    lamps: Vec<LampId>,
    hover_lamp: Option<LampId>,
    pub browser: Browser,
    /// The library open now (its plate wears a ringed star).
    current: Option<PathBuf>,
    /// The drum's turn in entries (eases to `browser.sel`).
    pos: f32,
    /// The lever: time since it was pulled (`None`: at rest).
    pull: Option<f32>,
    fired: bool,
    hover: Option<Control>,
    wheel: f32,
    needle: [f32; 2],
    /// Reported for verify runs: what the console last did.
    pub last: &'static str,
}

impl Console {
    /// Build the console in the middle of the entrance hall, its front to
    /// the side away from the hall's doors (so the visitor at the desk sees
    /// the doors beyond it), and put the wing emblems over the doors.
    pub fn raise(world: &mut World, kit: &Kit, palace: &Palace, current: Option<&Path>) -> EngineResult<Console> {
        let room = &palace.rooms[&Tree::ROOT];
        let (lo, hi) = room.plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let c = (lo + hi) * 0.5;
        let origin = room.origin + Vec3::new(c.x, 0.0, c.y);
        let doors: Vec3 = room.doors.iter().map(|d| d.at - origin).sum();
        let toward_doors = Vec3::new(doors.x, 0.0, doors.z).normalize_or(Vec3::Z);
        let yaw = palace::yaw_of(-toward_doors);
        let mut con = Console {
            origin,
            yaw,
            fixed: Vec::new(),
            drum: Vec::new(),
            crank: Vec::new(),
            lever: Vec::new(),
            needles: Vec::new(),
            register: None,
            slots: (0..SLOTS).map(|_| Slot { entity: None, shows: None }).collect(),
            lamps: Vec::new(),
            hover_lamp: None,
            browser: Browser::facing(current),
            current: current.map(Path::to_path_buf),
            pos: 0.0,
            pull: None,
            fired: false,
            hover: None,
            wheel: 0.0,
            needle: [engrave::pictures_angle(0), -engrave::SWEEP_DEG * 0.5],
            last: "",
        };
        con.pos = con.browser.sel as f32;
        let at = con.place(Vec3::ZERO);
        for part in &kit.desk.parts {
            let e = world.place(part.clone(), at)?;
            world.set_name(e, "console");
            con.fixed.push(e);
        }
        for part in &kit.drum.parts {
            con.drum.push(world.place(part.clone(), at)?);
        }
        for part in &kit.crank.parts {
            con.crank.push(world.place(part.clone(), at)?);
        }
        for part in &kit.lever.parts {
            con.lever.push(world.place(part.clone(), at)?);
        }
        for (i, g) in GAUGES.iter().enumerate() {
            con.fixed.push(world.place(kit.faces[i].clone(), con.place(*g))?);
            let mut needle = Shape::box_at((0.0, 0.035, 0.0), (0.006, 0.1, 0.003), rgb(24, 20, 18))?;
            needle.append_translated(&Shape::box_at((0.0, -0.012, 0.0), (0.012, 0.03, 0.003), rgb(24, 20, 18))?, Vec3::ZERO)?;
            needle.set_surface_material(SurfaceMaterial { roughness: 0.35, metallic: 0.7, ..SurfaceMaterial::default() });
            con.needles.push(world.place(needle, con.place(*g + Vec3::Z * 0.008))?);
            let mut cap = Shape::ball((0.0, 0.0, 0.0), 0.009, rgb(200, 150, 80))?;
            cap.set_surface_material(SurfaceMaterial { roughness: 0.3, metallic: 1.0, ..SurfaceMaterial::default() });
            con.fixed.push(world.place(cap, con.place(*g + Vec3::Z * 0.012))?);
        }
        // Light: the tubes' amber glow on the floor in front, a cool lamp
        // from above so the brass reads, and a small light on what the
        // mouse is over.
        con.lamps.push(world.add_lamp(Lamp::point(con.world(Vec3::new(0.0, 0.45, 0.75)), rgb(255, 160, 70), 0.45, 2.4))?);
        let above = con.world(Vec3::new(0.0, 3.2, 0.9));
        let aim = con.world(Vec3::new(0.0, 1.0, 0.0));
        con.lamps.push(world.add_lamp(Lamp::spot(above, (aim - above).normalize(), 55.0, rgb(255, 228, 196), 2.2, 5.0))?);
        con.raise_emblems(world, kit, palace)?;
        con.sync(world)?;
        Ok(con)
    }

    /// A filing cabinet over the door to the folders, a calendar over the months.
    fn raise_emblems(&mut self, world: &mut World, kit: &Kit, palace: &Palace) -> EngineResult<()> {
        let room = &palace.rooms[&Tree::ROOT];
        for d in &room.doors {
            let model = match palace.node(d.target).wing {
                Some(Sort::Folder) => &kit.folder,
                Some(Sort::Month) => &kit.month,
                None => continue,
            };
            // On a bracket shelf on the wall, over the door's name plate.
            let at = d.at + d.normal * (0.2 * EMBLEM_SCALE + 0.005) + Vec3::Y * (crate::plan::DOOR_H + 1.15);
            let place = Place::new(at.x, at.y, at.z).with_yaw_deg(palace::yaw_of(d.normal)).with_scale(EMBLEM_SCALE);
            for part in &model.parts {
                let e = world.place(part.clone(), place)?;
                world.set_name(e, "wing emblem");
                self.fixed.push(e);
            }
            let lamp_at = at + d.normal * 0.9 + Vec3::Y * 0.9;
            let aim = at + Vec3::Y * 0.2;
            self.lamps.push(world.add_lamp(Lamp::spot(lamp_at, (aim - lamp_at).normalize(), 40.0, rgb(255, 214, 160), 1.6, 3.0))?);
        }
        Ok(())
    }

    pub fn clear(&mut self, world: &mut World) {
        let all = self.fixed.drain(..).chain(self.drum.drain(..)).chain(self.crank.drain(..)).chain(self.lever.drain(..)).chain(self.needles.drain(..));
        for e in all.collect::<Vec<_>>() {
            world.despawn(e);
        }
        for s in &mut self.slots {
            if let Some(e) = s.entity.take() {
                world.despawn(e);
            }
        }
        if let Some((e, _)) = self.register.take() {
            world.despawn(e);
        }
        for l in self.lamps.drain(..).chain(self.hover_lamp.take()) {
            world.remove_lamp(l);
        }
    }

    /// A point in the desk's coordinates, in the world.
    fn world(&self, local: Vec3) -> Vec3 {
        self.origin + Quat::from_rotation_y(self.yaw.to_radians()) * local
    }

    fn place(&self, local: Vec3) -> Place {
        let w = self.world(local);
        Place::new(w.x, w.y, w.z).with_yaw_deg(self.yaw)
    }

    /// The visitor's first pose: in front of the desk, facing it.
    pub fn stand(&self) -> (Vec3, f32) {
        (self.world(Vec3::new(0.0, 0.0, HALF.y + STAND)), self.yaw + 180.0)
    }

    /// The desk's outline, for walking round it.
    pub fn walls(&self) -> Vec<(Vec2, Vec2)> {
        let c = [Vec3::new(-HALF.x, 0.0, -HALF.y), Vec3::new(HALF.x, 0.0, -HALF.y), Vec3::new(HALF.x, 0.0, HALF.y), Vec3::new(-HALF.x, 0.0, HALF.y)];
        let w: Vec<Vec2> = c.iter().map(|p| self.world(*p)).map(|p| Vec2::new(p.x, p.z)).collect();
        (0..4).map(|i| (w[i], w[(i + 1) % 4])).collect()
    }

    /// The angle (degrees up from level, toward the visitor) of entry `i`'s plate.
    fn plate_angle(&self, i: usize) -> f32 {
        FRONT_DEG + (i as f32 - self.pos) * STEP_DEG
    }

    fn plate_place(&self, i: usize) -> (Vec3, Place) {
        let a = self.plate_angle(i).to_radians();
        let local = AXLE + Vec3::new(0.0, a.sin(), a.cos()) * PLATE_R;
        let w = self.world(local);
        (local, Place::new(w.x, w.y, w.z).with_yaw_deg(self.yaw).with_pitch_deg(-self.plate_angle(i)))
    }

    fn mark(&self, e: &Entry) -> Mark {
        match e {
            Entry::Up => Mark::Up,
            Entry::Problem(_) => Mark::Problem,
            Entry::Folder { path, known, .. } => {
                if self.current.as_deref().is_some_and(|c| c == path) {
                    Mark::Current
                } else if *known {
                    Mark::Known
                } else {
                    Mark::None
                }
            }
        }
    }

    /// Move the moving parts and redraw plates that changed.
    fn sync(&mut self, world: &mut World) -> EngineResult<()> {
        let drum_turn = self.pos * STEP_DEG;
        let w = self.world(AXLE);
        for &e in &self.drum {
            world.set_place(e, Place::new(w.x, w.y, w.z).with_yaw_deg(self.yaw).with_pitch_deg(drum_turn))?;
        }
        // The axle points rotate about the drum's own axle: the props are
        // built round it, so they are placed at the axle point.
        let c = self.world(CRANK);
        for &e in &self.crank {
            world.set_place(e, Place::new(c.x, c.y, c.z).with_yaw_deg(self.yaw).with_pitch_deg(drum_turn * 3.0))?;
        }
        let pull = match self.pull {
            Some(t) => {
                // Down in 0.3 s, held 0.25 s, back in 0.6 s.
                let k = if t < 0.3 {
                    (t / 0.3).powf(0.7)
                } else if t < 0.55 {
                    1.0
                } else {
                    1.0 - ((t - 0.55) / 0.6).clamp(0.0, 1.0)
                };
                LEVER_REST + (LEVER_PULLED - LEVER_REST) * k
            }
            None => LEVER_REST,
        };
        let l = self.world(LEVER);
        for &e in &self.lever {
            world.set_place(e, Place::new(l.x, l.y, l.z).with_yaw_deg(self.yaw).with_pitch_deg(pull))?;
        }
        for (k, g) in GAUGES.iter().enumerate() {
            let p = self.world(*g + Vec3::Z * 0.008);
            world.set_place(self.needles[k], Place::new(p.x, p.y, p.z).with_yaw_deg(self.yaw).with_roll_deg(-self.needle[k]))?;
        }
        // Plates: each visible entry on slot (entry % SLOTS).
        let gen = self.browser.generation;
        let mut wanted: Vec<Option<(usize, Mark)>> = vec![None; SLOTS];
        for (i, e) in self.browser.entries.iter().enumerate() {
            let a = self.plate_angle(i);
            if (-75.0..=160.0).contains(&a) {
                wanted[i % SLOTS] = Some((i, self.mark(e)));
            }
        }
        for (s, want) in wanted.into_iter().enumerate() {
            match want {
                None => {
                    if let Some(e) = self.slots[s].entity.take() {
                        world.despawn(e);
                    }
                    self.slots[s].shows = None;
                }
                Some((i, mark)) => {
                    let (_, place) = self.plate_place(i);
                    if self.slots[s].shows != Some((i, gen, mark)) {
                        if let Some(e) = self.slots[s].entity.take() {
                            world.despawn(e);
                        }
                        let pic = engrave::plate(&self.browser.entries[i].label(), mark);
                        let e = world.place(plate_mesh(PLATE_W, PLATE_H, PLATE_T, pic)?, place)?;
                        world.set_name(e, "name plate");
                        self.slots[s] = Slot { entity: Some(e), shows: Some((i, gen, mark)) };
                    } else if let Some(e) = self.slots[s].entity {
                        world.set_place(e, place)?;
                    }
                }
            }
        }
        // The register: the folder whose contents the drum shows.
        if self.register.as_ref().map(|r| r.1) != Some(gen) {
            if let Some((e, _)) = self.register.take() {
                world.despawn(e);
            }
            let text = self.browser.dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
            let pic = engrave::plate(&text, Mark::None);
            let w = self.world(REGISTER);
            let place = Place::new(w.x, w.y, w.z).with_yaw_deg(self.yaw).with_pitch_deg(-78.0);
            let e = world.place(plate_mesh(0.5, 0.075, 0.004, pic)?, place)?;
            self.register = Some((e, gen));
        }
        Ok(())
    }

    /// The control under a ray (world), nearest first.
    fn pick(&self, origin: Vec3, dir: Vec3) -> Option<Control> {
        let inv = Quat::from_rotation_y(-self.yaw.to_radians());
        let o = inv * (origin - self.origin);
        let d = inv * dir;
        let mut best: Option<(f32, Control)> = None;
        let mut take = |t: Option<f32>, c: Control| {
            if let Some(t) = t {
                if best.is_none_or(|b| t < b.0) {
                    best = Some((t, c));
                }
            }
        };
        // Plates first (they sit on the drum), as flat rectangles.
        for (i, _) in self.browser.entries.iter().enumerate() {
            let a = self.plate_angle(i);
            if !(-20.0..=110.0).contains(&a) {
                continue;
            }
            let r = a.to_radians();
            let n = Vec3::new(0.0, r.sin(), r.cos());
            let up = Vec3::new(0.0, r.cos(), -r.sin());
            let c = AXLE + n * (PLATE_R + PLATE_T * 0.5);
            let denom = d.dot(n);
            if denom >= -1e-4 {
                continue;
            }
            let t = (c - o).dot(n) / denom;
            let q = o + d * t - c;
            if t > 0.0 && q.x.abs() < PLATE_W * 0.5 && q.dot(up).abs() < PLATE_H * 0.5 {
                take(Some(t), Control::Plate(i));
            }
        }
        take(slab(o, d, Vec3::new(-0.3, 0.95, -0.15), Vec3::new(0.3, 1.36, 0.27)).map(|t| t + 0.02), Control::Drum);
        take(slab(o, d, Vec3::new(0.33, 0.95, -0.15), Vec3::new(0.56, 1.36, 0.25)), Control::Crank);
        take(slab(o, d, Vec3::new(0.46, 0.9, 0.0), Vec3::new(0.6, 1.4, 0.68)), Control::Lever);
        best.map(|b| b.1)
    }

    /// One frame: hover, clicks, the wheel, the lever, the gauges. Returns
    /// what the visitor asked for. `free`: the mouse is not busy (not
    /// shaping the room, not over a window).
    pub fn frame(&mut self, world: &mut World, frame: &Frame, kit: &Kit, readings: &Readings, free: bool) -> EngineResult<Option<Action>> {
        let input = &frame.input;
        let mut action = None;
        let (o, d) = world.cursor_ray(frame);
        let hover = if free && !input.mouse_down(MouseButton::Right) { self.pick(o, d) } else { None };
        self.hover = hover;
        let ear = self.world(AXLE + Vec3::Z * 0.4);
        if let Some(h) = hover {
            if input.mouse_clicked(MouseButton::Left) {
                match h {
                    Control::Plate(i) if i == self.browser.sel => {
                        let before = self.browser.generation;
                        self.browser.enter();
                        if self.browser.generation != before {
                            // A new listing whirrs in from above.
                            self.pos = self.browser.sel as f32 + 3.0;
                            world.play_sound(&kit.whirr, PlaySound::at(ear));
                            self.last = "entered";
                        }
                    }
                    Control::Plate(i) => {
                        self.browser.sel = i;
                        world.play_sound(&kit.click, PlaySound::at(ear));
                        self.last = "turned";
                    }
                    Control::Crank | Control::Drum => {
                        self.turn(world, kit, 1, ear);
                    }
                    Control::Lever => {
                        if self.pull.is_none() {
                            self.pull = Some(0.0);
                            self.fired = false;
                        }
                    }
                }
            }
            // The wheel turns the drum while the mouse is over it.
            if matches!(h, Control::Plate(_) | Control::Drum | Control::Crank) {
                self.wheel += frame.ui.ctx().input(|i| i.raw_scroll_delta.y);
                while self.wheel.abs() >= crate::editor::NOTCH {
                    let up = self.wheel > 0.0;
                    self.wheel -= crate::editor::NOTCH * self.wheel.signum();
                    self.turn(world, kit, if up { -1 } else { 1 }, ear);
                }
            }
        } else {
            self.wheel = 0.0;
        }
        let lever_at = self.world(LEVER);
        if let Some(t) = &mut self.pull {
            *t += frame.dt;
            if *t >= 0.3 && !self.fired {
                self.fired = true;
                world.play_sound(&kit.clunk, PlaySound::at(lever_at));
                match self.browser.chosen() {
                    Some(p) => {
                        self.last = "opened";
                        action = Some(Action::Open(p));
                    }
                    None => self.last = "nothing to open",
                }
            }
            if *t > 1.2 {
                self.pull = None;
            }
        }
        // The drum eases to the facing entry.
        let target = self.browser.sel as f32;
        self.pos += (target - self.pos) * (1.0 - (-frame.dt * 9.0).exp());
        if (target - self.pos).abs() < 1e-3 {
            self.pos = target;
        }
        // Gauges: the picture count, and a working needle that trembles.
        let want = [
            engrave::pictures_angle(readings.pictures),
            if readings.working { 10.0 + 25.0 * (frame.time * 7.3).sin() * (frame.time * 2.1).cos() } else { -engrave::SWEEP_DEG * 0.5 },
        ];
        for (n, w) in self.needle.iter_mut().zip(want) {
            *n += (w - *n) * (1.0 - (-frame.dt * 4.0).exp());
        }
        // A small warm light on the part under the mouse.
        let glow_at = hover.map(|h| match h {
            Control::Plate(_) | Control::Drum => AXLE + Vec3::new(0.0, 0.12, 0.42),
            Control::Crank => CRANK + Vec3::new(0.18, 0.1, 0.3),
            Control::Lever => LEVER + Vec3::new(0.0, 0.35, 0.35),
        });
        match (glow_at, self.hover_lamp) {
            (Some(at), Some(l)) => world.set_lamp_position(l, self.world(at))?,
            (Some(at), None) => self.hover_lamp = Some(world.add_lamp(Lamp::point(self.world(at), rgb(255, 214, 150), 0.7, 0.9))?),
            (None, Some(l)) => {
                world.remove_lamp(l);
                self.hover_lamp = None;
            }
            (None, None) => {}
        }
        self.sync(world)?;
        world.report("console_sel", self.browser.sel);
        world.report("console_entries", self.browser.entries.len());
        world.report("console_last", self.last);
        Ok(action)
    }

    fn turn(&mut self, world: &mut World, kit: &Kit, steps: i32, ear: Vec3) {
        let before = self.browser.sel;
        self.browser.step(steps);
        if self.browser.sel != before {
            world.play_sound(&kit.click, PlaySound::at(ear));
            self.last = "turned";
        }
    }

    /// Scripted use for verify runs: turn to an entry, pull the lever.
    pub fn face_entry(&mut self, i: usize) {
        self.browser.sel = i.min(self.browser.entries.len().saturating_sub(1));
    }
}

/// Ray against a box: distance to the entry point.
fn slab(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3) -> Option<f32> {
    let inv = Vec3::ONE / d;
    let t0 = (lo - o) * inv;
    let t1 = (hi - o) * inv;
    let near = t0.min(t1).max_element();
    let far = t0.max(t1).min_element();
    (far >= near.max(0.0)).then_some(near.max(0.0))
}

/// A thin brass plate: the picture on its front face, its rim on the other
/// faces (taken from the picture's border pixels). Built round its middle,
/// front toward +Z, back face `t` behind.
fn plate_mesh(w: f32, h: f32, t: f32, pic: engrave::Picture) -> EngineResult<Mesh> {
    let mut m = Mesh::new();
    let (hw, hh) = (w * 0.5, h * 0.5);
    let rim_uv = [0.004, 0.5];
    let white = rgb(255, 255, 255);
    let quad = |m: &mut Mesh, p: [Vec3; 4], n: Vec3, uv: [[f32; 2]; 4]| -> EngineResult<()> {
        let mut ids = Vec::with_capacity(4);
        for k in 0..4 {
            let id = m.add_point(p[k])?;
            m.set_point_normal(id, n)?;
            m.set_point_color(id, white)?;
            m.set_point_uv(id, uv[k])?;
            ids.push(id);
        }
        m.add_quad(ids[0], ids[1], ids[2], ids[3])
    };
    let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    let z0 = -t;
    quad(&mut m, [v(-hw, -hh, 0.0), v(hw, -hh, 0.0), v(hw, hh, 0.0), v(-hw, hh, 0.0)], Vec3::Z, [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]])?;
    let r = [rim_uv; 4];
    quad(&mut m, [v(hw, -hh, z0), v(-hw, -hh, z0), v(-hw, hh, z0), v(hw, hh, z0)], -Vec3::Z, r)?;
    quad(&mut m, [v(-hw, hh, 0.0), v(hw, hh, 0.0), v(hw, hh, z0), v(-hw, hh, z0)], Vec3::Y, r)?;
    quad(&mut m, [v(-hw, -hh, z0), v(hw, -hh, z0), v(hw, -hh, 0.0), v(-hw, -hh, 0.0)], -Vec3::Y, r)?;
    quad(&mut m, [v(hw, -hh, 0.0), v(hw, -hh, z0), v(hw, hh, z0), v(hw, hh, 0.0)], Vec3::X, r)?;
    quad(&mut m, [v(-hw, -hh, z0), v(-hw, -hh, 0.0), v(-hw, hh, 0.0), v(-hw, hh, z0)], -Vec3::X, r)?;
    m.set_albedo_rgba(pic.w, pic.h, pic.rgba)?;
    m.set_surface_material(SurfaceMaterial { roughness: 0.38, metallic: 0.85, ..SurfaceMaterial::default() });
    Ok(m)
}

/// A gauge face: a disc facing +Z with its painted face.
fn face_mesh(dial: engrave::Dial) -> EngineResult<Mesh> {
    let pic = engrave::gauge_face(dial);
    let mut m = Mesh::new();
    let r = 0.105;
    let white = rgb(255, 255, 255);
    let centre = m.add_point(Vec3::ZERO)?;
    m.set_point_normal(centre, Vec3::Z)?;
    m.set_point_color(centre, white)?;
    m.set_point_uv(centre, [0.5, 0.5])?;
    let n = 48;
    let mut ring = Vec::with_capacity(n);
    for k in 0..n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        let id = m.add_point(Vec3::new(a.cos() * r, a.sin() * r, 0.0))?;
        m.set_point_normal(id, Vec3::Z)?;
        m.set_point_color(id, white)?;
        m.set_point_uv(id, [0.5 + a.cos() * 0.5, 0.5 - a.sin() * 0.5])?;
        ring.push(id);
    }
    for k in 0..n {
        m.add_triangle(centre, ring[k], ring[(k + 1) % n])?;
    }
    m.set_albedo_rgba(pic.w, pic.h, pic.rgba)?;
    m.set_surface_material(SurfaceMaterial { roughness: 0.25, ..SurfaceMaterial::default() });
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_hit_boxes_from_outside_and_miss_beside() {
        let (lo, hi) = (Vec3::splat(-1.0), Vec3::splat(1.0));
        assert_eq!(slab(Vec3::new(0.0, 0.0, -5.0), Vec3::Z, lo, hi), Some(4.0));
        assert_eq!(slab(Vec3::new(3.0, 0.0, -5.0), Vec3::Z, lo, hi), None);
        assert_eq!(slab(Vec3::new(0.0, 0.0, 5.0), Vec3::Z, lo, hi), None, "the box is behind");
    }
}
