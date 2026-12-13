//! The settings machine in the entrance hall: a riveted iron cabinet in the
//! manner of the console, with huge controls that move (Arnd: "Make them as
//! huge mechanical controls on a machine thats visible."). Reference
//! picture: `/mnt/project-files/palace/refs/machine/settings-machine.webp`.
//!
//! Four levers swing over brass scales (picture lights, room lights, walk
//! speed, turn speed): drag one sideways, or turn the mouse wheel over it.
//! A copper knife switch on slate turns vsync on and off, a big brass dial
//! has three stops for the rendering quality, and a gauge shows frames per
//! second. Every change goes to `Settings` (saved with the last folder).

use crate::console::{show_tip, Kit};
use crate::engrave::{fbm, noise, plate, Mark, Picture};
use crate::settings::Settings;
use engine::prelude::*;

/// The cabinet: width, height of the front (on its plinth) and depth.
const W: f32 = 3.0;
const TOP: f32 = 2.85;
const DEPTH: f32 = 0.5;
/// Its front face (local z).
const FACE: f32 = DEPTH;
/// The levers: pivots, arm length, swing either side (degrees).
const LEVER_Y: f32 = 1.72;
const ARM: f32 = 0.56;
const SWING: f32 = 35.0;
const LEVER_X: [f32; 4] = [-1.05, -0.35, 0.35, 1.05];
/// The lower row: switch, quality dial, volume knob, gauge.
const LOW_Y: f32 = 0.95;
const SWITCH_X: f32 = -1.1;
const DIAL_X: f32 = -0.37;
const VOLUME_X: f32 = 0.37;
const GAUGE_X: f32 = 1.1;
/// The volume knob's turn either side of up (degrees).
const VOLUME_SWING: f32 = 135.0;
/// Degrees between the dial's stops.
const DIAL_STEP: f32 = 45.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    PictureLights,
    RoomLights,
    WalkSpeed,
    TurnSpeed,
    Vsync,
    Quality,
    Volume,
}

impl Control {
    const LEVERS: [Control; 4] = [Control::PictureLights, Control::RoomLights, Control::WalkSpeed, Control::TurnSpeed];

    fn name(self) -> &'static str {
        match self {
            Control::PictureLights => "PICTURE LIGHTS",
            Control::RoomLights => "ROOM LIGHTS",
            Control::WalkSpeed => "WALK SPEED",
            Control::TurnSpeed => "TURN SPEED",
            Control::Vsync => "VSYNC",
            Control::Quality => "QUALITY",
            Control::Volume => "VIDEO SOUND",
        }
    }

    /// A lever's range: (low, high).
    fn range(self) -> (f32, f32) {
        match self {
            Control::PictureLights => (0.0, 2.0),
            Control::RoomLights => (0.2, 2.0),
            Control::WalkSpeed => (0.5, 2.5),
            Control::TurnSpeed => (0.3, 2.5),
            Control::Volume => (0.0, 1.5),
            _ => (0.0, 1.0),
        }
    }

    fn get(self, s: &Settings) -> f32 {
        match self {
            Control::PictureLights => s.picture_lights,
            Control::RoomLights => s.room_lights,
            Control::WalkSpeed => s.walk_speed,
            Control::TurnSpeed => s.look_speed,
            Control::Vsync => s.vsync as u8 as f32,
            Control::Quality => s.quality as f32,
            Control::Volume => s.video_volume,
        }
    }

    fn set(self, s: &mut Settings, v: f32) {
        let (lo, hi) = self.range();
        match self {
            Control::PictureLights => s.picture_lights = v.clamp(lo, hi),
            Control::RoomLights => s.room_lights = v.clamp(lo, hi),
            Control::WalkSpeed => s.walk_speed = v.clamp(lo, hi),
            Control::TurnSpeed => s.look_speed = v.clamp(lo, hi),
            Control::Vsync => s.vsync = v > 0.5,
            Control::Quality => s.quality = v.round().clamp(0.0, 2.0) as u8,
            Control::Volume => s.video_volume = v.clamp(lo, hi),
        }
    }

    /// Where the control's value stands, 0 .. 1.
    fn fraction(self, s: &Settings) -> f32 {
        match self {
            Control::Quality => s.quality as f32 / 2.0,
            Control::Vsync => s.vsync as u8 as f32,
            _ => {
                let (lo, hi) = self.range();
                (self.get(s) - lo) / (hi - lo)
            }
        }
    }
}

/// What a frame did to the settings.
#[derive(Default)]
pub struct Changed {
    /// Some setting differs from last frame.
    pub any: bool,
    /// A gesture ended: write the settings file.
    pub save: bool,
}

pub struct Machine {
    origin: Vec3,
    yaw: f32,
    fixed: Vec<EntityId>,
    /// The moving part of each control, and the angle it shows now.
    levers: Vec<(Control, EntityId, f32)>,
    switch: (Option<EntityId>, f32),
    dial: (Option<EntityId>, f32),
    volume: (Option<EntityId>, f32),
    needle: (Option<EntityId>, f32),
    hover: Option<Control>,
    dragging: Option<Control>,
    wheel: f32,
    /// Frames per second, smoothed, for the gauge.
    fps: f32,
    /// A lamp on the machine's front from above.
    lamp: Option<LampId>,
}

fn iron() -> SurfaceMaterial {
    SurfaceMaterial { roughness: 0.55, metallic: 0.75, ..SurfaceMaterial::default() }
}
fn brass() -> SurfaceMaterial {
    SurfaceMaterial { roughness: 0.34, metallic: 0.65, ..SurfaceMaterial::default() }
}

/// One mesh of many parts in one material.
struct Parts {
    mesh: Mesh,
}

impl Parts {
    fn new() -> Parts {
        Parts { mesh: Mesh::new() }
    }
    fn add(&mut self, m: EngineResult<Mesh>) -> EngineResult<()> {
        self.mesh.append_translated(&m?, Vec3::ZERO)
    }
    fn finish(mut self, material: SurfaceMaterial) -> Mesh {
        self.mesh.set_surface_material(material);
        self.mesh
    }
}

impl Machine {
    /// Stand the machine with its back to a wall: `at` is the wall's foot
    /// (world), `normal` points into the room.
    pub fn raise(world: &mut World, at: Vec3, normal: Vec3, settings: &Settings) -> EngineResult<Machine> {
        let yaw = crate::palace::yaw_of(normal);
        let origin = at + normal * 0.06;
        let mut m = Machine {
            origin,
            yaw,
            fixed: Vec::new(),
            levers: Vec::new(),
            switch: (None, 0.0),
            dial: (None, 0.0),
            volume: (None, 0.0),
            needle: (None, 0.0),
            hover: None,
            dragging: None,
            wheel: 0.0,
            fps: 60.0,
            lamp: None,
        };
        m.build_body(world)?;
        m.build_controls(world, settings)?;
        let (from, aim) = (m.world(Vec3::new(0.0, TOP + 1.3, FACE + 1.7)), m.world(Vec3::new(0.0, 1.35, FACE)));
        m.lamp = Some(world.add_lamp(Lamp::spot(from, (aim - from).normalize(), 62.0, rgb(255, 228, 190), 4.5, 7.5))?);
        Ok(m)
    }

    fn world(&self, local: Vec3) -> Vec3 {
        self.origin + Quat::from_rotation_y(self.yaw.to_radians()) * local
    }

    fn put(&mut self, world: &mut World, mesh: Mesh, name: &str) -> EngineResult<EntityId> {
        let e = world.place(mesh, Place::new(self.origin.x, self.origin.y, self.origin.z).with_yaw_deg(self.yaw))?;
        world.set_name(e, name);
        self.fixed.push(e);
        Ok(e)
    }

    /// A flat picture on the front, `front` in front of the face.
    fn face_picture(&mut self, world: &mut World, pic: Picture, centre: Vec2, size: Vec2, front: f32, material: SurfaceMaterial) -> EngineResult<()> {
        let mut mesh = Mesh::new();
        let white = rgb(255, 255, 255);
        let (hw, hh) = (size.x * 0.5, size.y * 0.5);
        let mut ids = Vec::new();
        for (x, y, uv) in [(-hw, -hh, [0.0, 1.0]), (hw, -hh, [1.0, 1.0]), (hw, hh, [1.0, 0.0]), (-hw, hh, [0.0, 0.0])] {
            let id = mesh.add_point(Vec3::new(centre.x + x, centre.y + y, FACE + front))?;
            mesh.set_point_normal(id, Vec3::Z)?;
            mesh.set_point_color(id, white)?;
            mesh.set_point_uv(id, uv)?;
            ids.push(id);
        }
        mesh.add_triangle(ids[0], ids[1], ids[2])?;
        mesh.add_triangle(ids[0], ids[2], ids[3])?;
        mesh.set_albedo_rgba(pic.w, pic.h, pic.rgba)?;
        mesh.set_surface_material(material);
        self.put(world, mesh, "settings machine face")?;
        Ok(())
    }

    fn build_body(&mut self, world: &mut World) -> EngineResult<()> {
        let dark = rgb(46, 42, 38);
        let gold = rgb(178, 136, 64);
        let copper = rgb(196, 122, 74);
        // The iron: plinth, cabinet, and a cornice.
        let mut body = Parts::new();
        body.add(Shape::box_at((0.0, 0.09, DEPTH * 0.5 + 0.03), (W + 0.16, 0.18, DEPTH + 0.06), rgb(34, 31, 28)))?;
        body.add(Shape::box_at((0.0, 0.18 + (TOP - 0.18) * 0.5, DEPTH * 0.5 - 0.005), (W, TOP - 0.18, DEPTH - 0.01), dark))?;
        // Iron straps between the rows and down the middle.
        body.add(Shape::box_at((0.0, 1.32, FACE + 0.012), (W - 0.1, 0.06, 0.024), rgb(38, 35, 32)))?;
        self.put(world, body.finish(iron()), "settings machine")?;
        // The front: worn, mottled iron with rust in the corners (rule 13).
        self.face_picture(world, iron_face(512, 480), Vec2::new(0.0, (TOP + 0.18) * 0.5), Vec2::new(W - 0.02, TOP - 0.2), 0.002, iron())?;
        // Brass edging round the front and the cornice.
        let mut trim = Parts::new();
        let e = 0.06;
        for (c, s) in [
            (Vec3::new(0.0, TOP - e * 0.5, FACE + 0.02), Vec3::new(W + 0.04, e, 0.04)),
            (Vec3::new(0.0, 0.18 + e * 0.5, FACE + 0.02), Vec3::new(W + 0.04, e, 0.04)),
            (Vec3::new(-W * 0.5 + e * 0.5, (TOP + 0.18) * 0.5, FACE + 0.02), Vec3::new(e, TOP - 0.18, 0.04)),
            (Vec3::new(W * 0.5 - e * 0.5, (TOP + 0.18) * 0.5, FACE + 0.02), Vec3::new(e, TOP - 0.18, 0.04)),
            (Vec3::new(0.0, TOP + 0.05, DEPTH * 0.5 + 0.02), Vec3::new(W + 0.2, 0.1, DEPTH + 0.1)),
        ] {
            trim.add(Shape::box_at(c, s, gold))?;
        }
        // Brass corner plates.
        for x in [-W * 0.5 + 0.09, W * 0.5 - 0.09] {
            for y in [0.27, TOP - 0.09] {
                trim.add(Shape::box_at((x, y, FACE + 0.045), (0.12, 0.12, 0.01), gold))?;
            }
        }
        self.put(world, trim.finish(brass()), "settings machine trim")?;
        // Rivets along every edge and strap, about every 13 cm.
        let mut rivets = Parts::new();
        let row = |y: f32, z: f32, rivets: &mut Parts| -> EngineResult<()> {
            let n = ((W - 0.3) / 0.13) as usize;
            for k in 0..=n {
                let x = -W * 0.5 + 0.15 + (W - 0.3) * k as f32 / n as f32;
                rivets.add(Shape::ball((x, y, z), 0.014, rgb(70, 62, 52)))?;
            }
            Ok(())
        };
        row(TOP - 0.03, FACE + 0.045, &mut rivets)?;
        row(0.21, FACE + 0.045, &mut rivets)?;
        row(1.32, FACE + 0.03, &mut rivets)?;
        for x in [-W * 0.5 + 0.03, W * 0.5 - 0.03] {
            let n = ((TOP - 0.5) / 0.13) as usize;
            for k in 0..=n {
                let y = 0.3 + (TOP - 0.5) * k as f32 / n as f32;
                rivets.add(Shape::ball((x, y, FACE + 0.045), 0.014, rgb(70, 62, 52)))?;
            }
        }
        self.put(world, rivets.finish(iron()), "settings machine rivets")?;
        // Copper pipes rising from the top to the wall pipe, with flanges.
        let mut pipes = Parts::new();
        for x in [-1.15, -0.95, 0.95, 1.2] {
            let h = 0.75;
            pipes.add(Shape::cylinder((x, TOP + 0.1 + h * 0.5, 0.18), Vec3::Y, 0.05, h, 14, copper))?;
            pipes.add(Shape::cylinder((x, TOP + 0.13, 0.18), Vec3::Y, 0.075, 0.04, 14, gold))?;
            pipes.add(Shape::cylinder((x, TOP + 0.1 + h - 0.12, 0.18), Vec3::Y, 0.07, 0.04, 14, gold))?;
        }
        pipes.add(Shape::cylinder((0.0, TOP + 0.85, 0.18), Vec3::X, 0.06, 2.6, 14, copper))?;
        // A steam valve wheel on the cross pipe.
        pipes.add(Shape::cylinder((0.0, TOP + 0.85, 0.3), Vec3::Z, 0.13, 0.025, 20, rgb(150, 40, 30)))?;
        self.put(world, pipes.finish(SurfaceMaterial { roughness: 0.4, metallic: 0.8, ..SurfaceMaterial::default() }), "settings machine pipes")?;
        Ok(())
    }

    fn build_controls(&mut self, world: &mut World, s: &Settings) -> EngineResult<()> {
        let gold = rgb(182, 140, 66);
        let mut brass_parts = Parts::new();
        let mut iron_parts = Parts::new();
        // Name plates.
        let label = Vec2::new(0.6, 0.09);
        for (k, c) in Control::LEVERS.iter().enumerate() {
            self.face_picture(world, plate(c.name(), Mark::None), Vec2::new(LEVER_X[k], 2.5), label, 0.03, brass())?;
        }
        self.face_picture(world, plate(Control::Vsync.name(), Mark::None), Vec2::new(SWITCH_X, 0.45), label, 0.03, brass())?;
        self.face_picture(world, plate(Control::Quality.name(), Mark::None), Vec2::new(DIAL_X, 0.45), label, 0.03, brass())?;
        self.face_picture(world, plate(Control::Volume.name(), Mark::None), Vec2::new(VOLUME_X, 0.45), label, 0.03, brass())?;
        self.face_picture(world, plate("FRAMES", Mark::None), Vec2::new(GAUGE_X, 0.45), label, 0.03, brass())?;
        let small = Vec2::new(0.26, 0.039);
        for (k, word) in ["LOW", "MEDIUM", "HIGH"].iter().enumerate() {
            let a = (DIAL_STEP * (1.0 - k as f32)).to_radians();
            self.face_picture(world, plate(word, Mark::None), Vec2::new(DIAL_X - a.sin() * 0.4, LOW_Y + a.cos() * 0.37), small, 0.045, brass())?;
        }
        // Each lever: a brass scale fanned over its pivot, with ticks, a
        // mounting block and a boss; the arm moves.
        for (k, &c) in Control::LEVERS.iter().enumerate() {
            let x = LEVER_X[k];
            let p = Vec3::new(x, LEVER_Y, FACE);
            // The scale: a brass fan from 0.42 to 0.52 m out, ticked.
            let (a0, a1) = (-(SWING + 5.0), SWING + 5.0);
            brass_parts.add(fan(p + Vec3::Z * 0.03, 0.42, 0.52, a0, a1, gold))?;
            for i in 0..=10 {
                let a = -SWING + 2.0 * SWING * i as f32 / 10.0;
                let long = i % 5 == 0;
                iron_parts.add(fan(p + Vec3::Z * 0.035, if long { 0.43 } else { 0.46 }, 0.51, a - 0.5, a + 0.5, rgb(40, 30, 20)))?;
            }
            // The mounting block under the pivot, and the boss.
            iron_parts.add(Shape::box_at((x, LEVER_Y - 0.06, FACE + 0.03), (0.14, 0.2, 0.06), rgb(58, 52, 46)))?;
            brass_parts.add(Shape::cylinder((x, LEVER_Y, FACE + 0.1), Vec3::Z, 0.055, 0.05, 18, gold))?;
            let arm = lever_arm(c)?;
            let angle = SWING - 2.0 * SWING * c.fraction(s);
            let e = world.place(arm, self.pose(p + Vec3::Z * 0.12, angle, 0.0))?;
            world.set_name(e, "settings lever");
            self.fixed.push(e);
            self.levers.push((c, e, angle));
        }
        // The knife switch: a slate block, copper clips at the top.
        iron_parts.add(Shape::box_at((SWITCH_X, LOW_Y + 0.05, FACE + 0.045), (0.36, 0.56, 0.06), rgb(48, 50, 56)))?;
        for dx in [-0.07, 0.07] {
            brass_parts.add(Shape::box_at((SWITCH_X + dx, LOW_Y + 0.27, FACE + 0.09), (0.03, 0.08, 0.06), rgb(196, 122, 74)))?;
            brass_parts.add(Shape::box_at((SWITCH_X + dx, LOW_Y - 0.17, FACE + 0.08), (0.04, 0.05, 0.04), rgb(196, 122, 74)))?;
        }
        let blade = knife_blade()?;
        let on = if s.vsync { 0.0 } else { 70.0 };
        let e = world.place(blade, self.pose(Vec3::new(SWITCH_X, LOW_Y - 0.17, FACE + 0.09), 0.0, on))?;
        world.set_name(e, "settings switch");
        self.fixed.push(e);
        self.switch = (Some(e), on);
        // The dial: a brass ring, three stud stops, the knob turns.
        brass_parts.add(Shape::cylinder((DIAL_X, LOW_Y, FACE + 0.02), Vec3::Z, 0.27, 0.04, 40, gold))?;
        for k in 0..3 {
            let a = (DIAL_STEP * (1.0 - k as f32)).to_radians();
            iron_parts.add(Shape::ball(
                (DIAL_X - a.sin() * 0.24, LOW_Y + a.cos() * 0.24, FACE + 0.045),
                0.018,
                [rgb(120, 120, 120), rgb(200, 150, 60), rgb(240, 236, 220)][k],
            ))?;
        }
        let knob = dial_knob()?;
        let turn = DIAL_STEP * (1.0 - s.quality as f32);
        let e = world.place(knob, self.pose(Vec3::new(DIAL_X, LOW_Y, FACE + 0.04), turn, 0.0))?;
        world.set_name(e, "settings dial");
        self.fixed.push(e);
        self.dial = (Some(e), turn);
        // The volume knob: a brass plate with a ticked scale round it
        // (silent at the left, loud at the right); the knob turns.
        let vp = Vec3::new(VOLUME_X, LOW_Y, FACE);
        iron_parts.add(Shape::cylinder((VOLUME_X, LOW_Y, FACE + 0.015), Vec3::Z, 0.29, 0.03, 40, rgb(58, 52, 46)))?;
        brass_parts.add(fan(vp + Vec3::Z * 0.035, 0.2, 0.27, -(VOLUME_SWING + 6.0), VOLUME_SWING + 6.0, gold))?;
        for i in 0..=12 {
            let a = VOLUME_SWING - 2.0 * VOLUME_SWING * i as f32 / 12.0;
            let long = i % 4 == 0;
            iron_parts.add(fan(vp + Vec3::Z * 0.04, if long { 0.205 } else { 0.225 }, 0.265, a - 1.2, a + 1.2, rgb(40, 30, 20)))?;
        }
        let knob = dial_knob()?;
        let turn = VOLUME_SWING - 2.0 * VOLUME_SWING * Control::Volume.fraction(s);
        let e = world.place(knob, self.pose(Vec3::new(VOLUME_X, LOW_Y, FACE + 0.045), turn, 0.0))?;
        world.set_name(e, "settings volume");
        self.fixed.push(e);
        self.volume = (Some(e), turn);
        // The gauge: a brass case, an ivory face, a needle.
        brass_parts.add(Shape::cylinder((GAUGE_X, LOW_Y, FACE + 0.04), Vec3::Z, 0.2, 0.08, 36, gold))?;
        self.face_picture(
            world,
            crate::engrave::gauge_face(crate::engrave::Dial::Frames),
            Vec2::new(GAUGE_X, LOW_Y),
            Vec2::splat(0.28),
            0.095,
            SurfaceMaterial { roughness: 0.6, ..SurfaceMaterial::default() },
        )?;
        let mut needle = Shape::box_at((0.0, 0.07, 0.0), (0.012, 0.15, 0.006), rgb(30, 24, 20))?;
        needle.append_translated(&Shape::ball((0.0, 0.0, 0.0), 0.016, gold)?, Vec3::ZERO)?;
        let e = world.place(needle, self.pose(Vec3::new(GAUGE_X, LOW_Y, FACE + 0.11), 0.0, 0.0))?;
        world.set_name(e, "settings needle");
        self.fixed.push(e);
        self.needle = (Some(e), 0.0);
        // Valves and a little pipe under the gauge, as in the reference.
        for dx in [-0.12, 0.12] {
            brass_parts.add(Shape::cylinder((GAUGE_X + dx, LOW_Y - 0.3, FACE + 0.05), Vec3::Z, 0.03, 0.1, 12, gold))?;
            brass_parts.add(Shape::cylinder((GAUGE_X + dx, LOW_Y - 0.3, FACE + 0.105), Vec3::Z, 0.055, 0.015, 16, rgb(150, 40, 30)))?;
        }
        brass_parts.add(Shape::cylinder((GAUGE_X, LOW_Y - 0.3, FACE + 0.05), Vec3::X, 0.02, 0.24, 12, gold))?;
        self.put(world, brass_parts.finish(brass()), "settings brass")?;
        self.put(world, iron_parts.finish(iron()), "settings iron")?;
        Ok(())
    }

    /// A moving part's place: at `local` on the machine, turned `roll`
    /// about the face's normal and `pitch` about the horizontal.
    fn pose(&self, local: Vec3, roll: f32, pitch: f32) -> Place {
        let w = self.world(local);
        Place::new(w.x, w.y, w.z).with_yaw_deg(self.yaw).with_pitch_deg(pitch).with_roll_deg(roll)
    }

    pub fn clear(&mut self, world: &mut World) {
        for e in self.fixed.drain(..) {
            world.despawn(e);
        }
        if let Some(l) = self.lamp.take() {
            world.remove_lamp(l);
        }
        self.levers.clear();
    }

    /// The footprint the visitor walks round (world x, z).
    pub fn walls(&self) -> Vec<(Vec2, Vec2)> {
        let c = [(-W * 0.5 - 0.1, 0.0), (W * 0.5 + 0.1, 0.0), (W * 0.5 + 0.1, DEPTH + 0.25), (-W * 0.5 - 0.1, DEPTH + 0.25)].map(|(x, z)| {
            let p = self.world(Vec3::new(x, 0.0, z));
            Vec2::new(p.x, p.z)
        });
        (0..4).map(|k| (c[k], c[(k + 1) % 4])).collect()
    }

    fn pick(&self, origin: Vec3, dir: Vec3) -> Option<Control> {
        let inv = Quat::from_rotation_y(-self.yaw.to_radians());
        let o = inv * (origin - self.origin);
        let d = inv * dir;
        let mut best: Option<(f32, Control)> = None;
        let mut take = |t: Option<f32>, c: Control| {
            if let Some(t) = t {
                if t < 12.0 && best.is_none_or(|b| t < b.0) {
                    best = Some((t, c));
                }
            }
        };
        for (k, &c) in Control::LEVERS.iter().enumerate() {
            let x = LEVER_X[k];
            take(slab(o, d, Vec3::new(x - 0.32, LEVER_Y - 0.1, FACE), Vec3::new(x + 0.32, LEVER_Y + ARM + 0.1, FACE + 0.25)), c);
        }
        take(slab(o, d, Vec3::new(SWITCH_X - 0.2, LOW_Y - 0.28, FACE), Vec3::new(SWITCH_X + 0.2, LOW_Y + 0.4, FACE + 0.5)), Control::Vsync);
        take(slab(o, d, Vec3::new(DIAL_X - 0.3, LOW_Y - 0.3, FACE), Vec3::new(DIAL_X + 0.3, LOW_Y + 0.42, FACE + 0.14)), Control::Quality);
        take(slab(o, d, Vec3::new(VOLUME_X - 0.3, LOW_Y - 0.3, FACE), Vec3::new(VOLUME_X + 0.3, LOW_Y + 0.3, FACE + 0.14)), Control::Volume);
        best.map(|b| b.1)
    }

    fn tip(c: Control, s: &Settings) -> String {
        let pct = |v: f32| format!("{:.0} %", v * 100.0);
        match c {
            Control::PictureLights => format!("Picture lights: {}\nDrag the lever sideways, or turn the wheel", pct(s.picture_lights)),
            Control::RoomLights => format!("Room lights: {}\nDrag the lever sideways, or turn the wheel", pct(s.room_lights)),
            Control::WalkSpeed => format!("Walk speed: {:.1} times\nDrag the lever sideways, or turn the wheel", s.walk_speed),
            Control::TurnSpeed => format!("Turn speed (right mouse): {:.1} times\nDrag the lever sideways, or turn the wheel", s.look_speed),
            Control::Vsync => {
                format!("Vsync: {}\nClick to throw the switch", if s.vsync { "on (waits for the screen, no tearing)" } else { "off (as fast as it goes)" })
            }
            Control::Quality => format!("Quality: {}\nClick or turn the wheel", ["low", "medium", "high"][s.quality.min(2) as usize]),
            Control::Volume => format!("Video sound: {}\nDrag sideways, or turn the wheel", pct(s.video_volume)),
        }
    }

    /// One frame: hover, drags, clicks and the wheel change `s`; the parts
    /// move to show it. `free`: the mouse is the visitor's.
    pub fn frame(&mut self, world: &mut World, frame: &Frame, kit: &Kit, s: &mut Settings, free: bool) -> EngineResult<Changed> {
        let input = &frame.input;
        let mut out = Changed::default();
        let before = s.clone();
        let (o, d) = world.cursor_ray(frame);
        let hover = if free && self.dragging.is_none() && !input.mouse_down(MouseButton::Right) { self.pick(o, d) } else { None };
        self.hover = hover.or(self.dragging);
        let ear = self.world(Vec3::new(0.0, 1.4, FACE + 0.3));
        // Dragging a lever: sideways on the screen moves it.
        if let Some(c) = self.dragging {
            if input.mouse_down(MouseButton::Left) && free {
                let (lo, hi) = c.range();
                c.set(s, c.get(s) + input.mouse_delta().x * 0.004 * (hi - lo));
            } else {
                self.dragging = None;
                out.save = true;
                world.play_sound(&kit.click, PlaySound::at(ear));
            }
        }
        if let Some(c) = hover {
            if input.mouse_clicked(MouseButton::Left) {
                match c {
                    Control::Vsync => {
                        s.vsync = !s.vsync;
                        out.save = true;
                        world.play_sound(&kit.clunk, PlaySound::at(ear));
                    }
                    Control::Quality => {
                        s.quality = (s.quality + 1) % 3;
                        out.save = true;
                        world.play_sound(&kit.click, PlaySound::at(ear));
                    }
                    lever => self.dragging = Some(lever),
                }
            }
            self.wheel += frame.ui.ctx().input(|i| i.raw_scroll_delta.y);
            while self.wheel.abs() >= crate::editor::NOTCH {
                let up = self.wheel > 0.0;
                self.wheel -= crate::editor::NOTCH * self.wheel.signum();
                match c {
                    Control::Vsync => s.vsync = up,
                    Control::Quality => s.quality = if up { (s.quality + 1).min(2) } else { s.quality.saturating_sub(1) },
                    lever => {
                        let (lo, hi) = lever.range();
                        lever.set(s, c.get(s) + if up { 0.05 } else { -0.05 } * (hi - lo));
                    }
                }
                out.save = true;
                world.play_sound(&kit.click, PlaySound::at(ear));
            }
            show_tip(frame.ui.ctx(), &Self::tip(c, s));
        } else {
            self.wheel = 0.0;
        }
        out.any = *s != before;
        // The parts follow (quickly, not at once: they are heavy).
        let k = 1.0 - (-frame.dt * 14.0).exp();
        for (i, &x) in LEVER_X.iter().enumerate().take(self.levers.len()) {
            let (c, e, shown) = self.levers[i];
            let want = SWING - 2.0 * SWING * c.fraction(s);
            let a = shown + (want - shown) * k;
            self.levers[i].2 = a;
            world.set_place(e, self.pose(Vec3::new(x, LEVER_Y, FACE + 0.12), a, 0.0))?;
        }
        let want = if s.vsync { 0.0 } else { 70.0 };
        self.switch.1 += (want - self.switch.1) * k;
        if let Some(e) = self.switch.0 {
            world.set_place(e, self.pose(Vec3::new(SWITCH_X, LOW_Y - 0.17, FACE + 0.09), 0.0, self.switch.1))?;
        }
        let want = VOLUME_SWING - 2.0 * VOLUME_SWING * Control::Volume.fraction(s);
        self.volume.1 += (want - self.volume.1) * k;
        if let Some(e) = self.volume.0 {
            world.set_place(e, self.pose(Vec3::new(VOLUME_X, LOW_Y, FACE + 0.045), self.volume.1, 0.0))?;
        }
        let want = DIAL_STEP * (1.0 - s.quality as f32);
        self.dial.1 += (want - self.dial.1) * k;
        if let Some(e) = self.dial.0 {
            world.set_place(e, self.pose(Vec3::new(DIAL_X, LOW_Y, FACE + 0.04), self.dial.1, 0.0))?;
        }
        // The gauge: 0 .. 240 frames a second over the face's sweep.
        if frame.dt > 0.0 {
            self.fps += (1.0 / frame.dt - self.fps) * (1.0 - (-frame.dt * 2.0).exp());
        }
        let half = crate::engrave::SWEEP_DEG * 0.5;
        let needle = half - (self.fps / 240.0).clamp(0.0, 1.0) * 2.0 * half;
        self.needle.1 = needle;
        if let Some(e) = self.needle.0 {
            world.set_place(e, self.pose(Vec3::new(GAUGE_X, LOW_Y, FACE + 0.11), needle, 0.0))?;
        }
        Ok(out)
    }
}

/// A lever's arm, from its pivot upward: an iron bar, a brass collar, a
/// red enamel ball.
fn lever_arm(_c: Control) -> EngineResult<Mesh> {
    let mut m = Shape::box_at((0.0, ARM * 0.5, 0.0), (0.045, ARM, 0.045), rgb(36, 33, 30))?;
    m.append_translated(&Shape::cylinder((0.0, ARM * 0.62, 0.0), Vec3::Y, 0.034, 0.05, 14, rgb(182, 140, 66))?, Vec3::ZERO)?;
    m.append_translated(&Shape::ball((0.0, ARM + 0.04, 0.0), 0.07, rgb(150, 34, 26))?, Vec3::ZERO)?;
    m.append_translated(&Shape::cylinder((0.0, 0.0, 0.0), Vec3::Z, 0.045, 0.05, 16, rgb(182, 140, 66))?, Vec3::ZERO)?;
    m.set_surface_material(SurfaceMaterial { roughness: 0.4, metallic: 0.5, ..SurfaceMaterial::default() });
    Ok(m)
}

/// The knife switch's blades, hinged at the bottom, with a crossbar and
/// a black grip.
fn knife_blade() -> EngineResult<Mesh> {
    let copper = rgb(200, 126, 76);
    let mut m = Mesh::new();
    for dx in [-0.07, 0.07] {
        m.append_translated(&Shape::box_at((dx, 0.22, 0.0), (0.016, 0.46, 0.035), copper)?, Vec3::ZERO)?;
    }
    m.append_translated(&Shape::box_at((0.0, 0.43, 0.0), (0.18, 0.025, 0.03), rgb(60, 50, 40))?, Vec3::ZERO)?;
    m.append_translated(&Shape::cylinder((0.0, 0.43, 0.08), Vec3::Z, 0.022, 0.14, 12, rgb(24, 22, 20))?, Vec3::ZERO)?;
    m.append_translated(&Shape::ball((0.0, 0.43, 0.16), 0.04, rgb(24, 22, 20))?, Vec3::ZERO)?;
    m.set_surface_material(SurfaceMaterial { roughness: 0.38, metallic: 0.7, ..SurfaceMaterial::default() });
    Ok(m)
}

/// The dial's knob: a fluted brass cap with a pointer.
fn dial_knob() -> EngineResult<Mesh> {
    let gold = rgb(196, 154, 76);
    let mut m = Shape::cylinder((0.0, 0.0, 0.04), Vec3::Z, 0.16, 0.08, 24, gold)?;
    for k in 0..12 {
        let a = k as f32 / 12.0 * std::f32::consts::TAU;
        m.append_translated(&Shape::box_at((0.0, 0.0, 0.0), (0.02, 0.03, 0.07), rgb(150, 112, 50))?, Vec3::new(a.cos() * 0.162, a.sin() * 0.162, 0.04))?;
    }
    m.append_translated(&Shape::box_at((0.0, 0.11, 0.085), (0.025, 0.12, 0.012), rgb(40, 30, 22))?, Vec3::ZERO)?;
    m.set_surface_material(brass());
    Ok(m)
}

/// A flat ring sector facing out of the face (+z), round `c`, between
/// radii `r0` and `r1` and angles `a0`..`a1` (degrees from up, toward -x).
fn fan(c: Vec3, r0: f32, r1: f32, a0: f32, a1: f32, color: Color) -> EngineResult<Mesh> {
    let mut m = Mesh::new();
    let n = (((a1 - a0).abs() / 5.0).ceil() as usize).max(1);
    let mut ring = Vec::new();
    for k in 0..=n {
        let a = (a0 + (a1 - a0) * k as f32 / n as f32).to_radians();
        let dir = Vec3::new(-a.sin(), a.cos(), 0.0);
        let mut pair = Vec::with_capacity(2);
        for r in [r0, r1] {
            let id = m.add_point(c + dir * r)?;
            m.set_point_normal(id, Vec3::Z)?;
            m.set_point_color(id, color)?;
            pair.push(id);
        }
        ring.push((pair[0], pair[1]));
    }
    for k in 0..n {
        let ((i0, o0), (i1, o1)) = (ring[k], ring[k + 1]);
        // Angles grow toward -x: counter-clockwise seen from the front.
        m.add_triangle(i0, o1, i1)?;
        m.add_triangle(i0, o0, o1)?;
    }
    Ok(m)
}

/// The front's iron: dark, mottled, rubbed brighter in the middle and
/// rusting toward the edges.
fn iron_face(w: u32, h: u32) -> Picture {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let n = fbm(fx * 9.0, fy * 9.0, 71);
            let fine = noise(fx * 90.0, fy * 90.0, 72);
            let edge = (fx.min(1.0 - fx).min(fy.min(1.0 - fy)) * 7.0).min(1.0);
            let rust = ((fbm(fx * 5.0, fy * 5.0, 73) - 0.55) * 4.0 * (1.2 - edge)).clamp(0.0, 1.0);
            let base = 40.0 + n * 22.0 + fine * 8.0 + edge * 6.0;
            let c = [base + rust * 60.0, base * 0.95 + rust * 26.0, base * 0.9 + rust * 6.0];
            let i = ((y * w + x) * 4) as usize;
            for k in 0..3 {
                rgba[i + k] = c[k].clamp(0.0, 255.0) as u8;
            }
            rgba[i + 3] = 255;
        }
    }
    Picture { w, h, rgba }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levers_keep_settings_in_range_and_fractions_span_the_scale() {
        let mut s = Settings::default();
        for c in Control::LEVERS.into_iter().chain([Control::Volume]) {
            c.set(&mut s, 99.0);
            assert!((c.fraction(&s) - 1.0).abs() < 1e-6, "{c:?}");
            c.set(&mut s, -99.0);
            assert!(c.fraction(&s).abs() < 1e-6, "{c:?}");
        }
        Control::Quality.set(&mut s, 7.0);
        assert_eq!(s.quality, 2);
        let d = Settings::default();
        assert!((Control::PictureLights.fraction(&d) - 0.5).abs() < 1e-6);
    }
}
