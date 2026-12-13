//! The first visit's loading screen: a slow walk down an endless gallery
//! whose walls fill with the pictures the scan has found so far.
//!
//! Stretches are built ahead of the camera and taken down behind it. Not
//! every picture is shown: a few per stretch, spread over what was found.

use crate::build::{self, push_box, push_quad};
use crate::images::Tier;
use crate::library::Media;
use crate::loader::{Loader, Request};
use engine::prelude::*;
use std::collections::VecDeque;
use std::path::Path;

const STRETCH: f32 = 9.0;
const WIDTH: f32 = 5.0;
const HEIGHT: f32 = 4.6;
const AHEAD: usize = 11;
const SPEED: f32 = 0.9;

struct Stretch {
    index: i32,
    entities: Vec<EntityId>,
    lamps: Vec<LampId>,
    /// Picture slots: (entity, centre, facing, size, media key once asked).
    slots: Vec<Slot>,
}

struct Slot {
    entity: EntityId,
    center: Vec3,
    yaw: f32,
    w: f32,
    h: f32,
    key: Option<usize>,
}

pub struct Corridor {
    stretches: VecDeque<Stretch>,
    next: i32,
    /// How many found pictures have been hung (they hang in order, sampled).
    shown: usize,
    pub z: f32,
    dust: Option<EmitterId>,
    fog: Option<FogVolumeId>,
    /// A warm glow closing the far end of what is built: light at the end.
    glow: Option<EntityId>,
}

impl Corridor {
    pub fn new() -> Corridor {
        Corridor { stretches: VecDeque::new(), next: 0, shown: 0, z: 0.0, dust: None, fog: None, glow: None }
    }

    pub fn eye(&self, time: f32) -> (Vec3, f32, f32) {
        // A slow walk with a gentle sway and a look from side to side.
        let x = (time * 0.21).sin() * 0.35;
        let y = 1.62 + (time * 1.7).sin() * 0.015;
        let yaw = (time * 0.13).sin() * 24.0;
        let pitch = (time * 0.09).sin() * 3.0 + 2.0;
        (Vec3::new(x, y, self.z), yaw, pitch)
    }

    /// Advance and keep stretches built ahead. `found` is everything the
    /// scan has read so far.
    pub fn update(&mut self, world: &mut World, dt: f32, found: &[Media], root: &Path, loader: &Loader) -> EngineResult<()> {
        self.z += SPEED * dt;
        let here = (self.z / STRETCH).floor() as i32;
        while self.next <= here + AHEAD as i32 {
            let s = self.raise(world, self.next)?;
            self.stretches.push_back(s);
            self.next += 1;
        }
        while self.stretches.front().is_some_and(|s| s.index < here - 1) {
            let s = self.stretches.pop_front().expect("front");
            for e in s.entities.into_iter().chain(s.slots.iter().map(|sl| sl.entity)) {
                world.despawn(e);
            }
            for l in s.lamps {
                world.remove_lamp(l);
            }
            for sl in &s.slots {
                if let Some(k) = sl.key {
                    loader.cancel(k);
                }
            }
        }
        // Hang found pictures in empty slots, sampling the list so the
        // walk shows the whole span found so far, not only the first.
        for s in self.stretches.iter_mut() {
            for sl in s.slots.iter_mut().filter(|sl| sl.key.is_none()) {
                if found.is_empty() {
                    break;
                }
                let pick = (self.shown * 7919) % found.len();
                self.shown += 1;
                let m = &found[pick];
                sl.key = Some(self.shown);
                let (w, h) = crate::plan::picture_size(m.aspect());
                sl.w = w * 0.8;
                sl.h = h * 0.8;
                loader.request(Request {
                    key: self.shown,
                    tier: Tier::Small,
                    priority: (sl.center.z - self.z).abs(),
                    path: root.join(&m.rel),
                    rel: m.rel.clone(),
                    kind: m.kind,
                    bytes: m.bytes,
                    time: m.time,
                });
            }
        }
        for done in loader.take_done() {
            let Ok(im) = done.result else { continue };
            for s in self.stretches.iter_mut() {
                for sl in s.slots.iter_mut().filter(|sl| sl.key == Some(done.key)) {
                    let (w, h) = im.dimensions();
                    let mut mesh = build::picture_quad(sl.w, sl.h, rgb(255, 255, 255))?;
                    mesh.set_albedo_rgba(w, h, im.clone().into_raw())?;
                    let e = world.place(mesh, Place::new(sl.center.x, sl.center.y, sl.center.z).with_yaw_deg(sl.yaw))?;
                    world.despawn(sl.entity);
                    sl.entity = e;
                }
            }
        }
        // Motes in the air and a soft haze that walk with the camera.
        let at = Vec3::new(0.0, 1.8, self.z + 4.0);
        match self.dust {
            Some(id) => world.particles_mut().set_emitter_position(id, at)?,
            None => {
                self.dust = Some(
                    world.particles_mut().start(
                        ParticleEmitter::new(at)
                            .with_silhouette(ParticleSilhouette::SoftOrb)
                            .with_blend(ParticleBlend::Additive)
                            .with_shape(ParticleShape::Sphere)
                            .with_spread(Vec3::new(2.2, 1.6, 6.0))
                            .with_rate(26.0)
                            .with_lifetime(9.0)
                            .with_size(0.018)
                            .with_size_variation(0.6)
                            .with_velocity(Vec3::new(0.0, 0.02, 0.0))
                            .with_velocity_jitter(Vec3::new(0.05, 0.04, 0.05))
                            .with_turbulence(0.15)
                            .with_color(rgba(255, 226, 170, 150))
                            .with_emissive_intensity(2.5),
                    )?,
                )
            }
        }
        let end = self.next as f32 * STRETCH;
        match self.glow {
            Some(g) => world.set_place(g, Place::new(0.0, HEIGHT * 0.5, end).with_yaw_deg(180.0))?,
            None => {
                let mut m = build::picture_quad(WIDTH + 0.4, HEIGHT + 0.2, rgb(255, 214, 160))?;
                m.set_surface_material(SurfaceMaterial { emission: 2.6, roughness: 1.0, ..SurfaceMaterial::default() });
                self.glow = Some(world.place(m, Place::new(0.0, HEIGHT * 0.5, end).with_yaw_deg(180.0))?);
            }
        }
        if self.fog.is_none() {
            self.fog = Some(world.add_fog_volume(FogVolume::new((0.0, HEIGHT * 0.5, 2000.0), (WIDTH, HEIGHT, 4000.0)).fog(rgb(120, 96, 70), 22.0))?);
        }
        Ok(())
    }

    fn raise(&mut self, world: &mut World, index: i32) -> EngineResult<Stretch> {
        let z0 = index as f32 * STRETCH;
        let style = build::gallery();
        let mut walls = Mesh::new();
        let mut floor = Mesh::new();
        let mut stone = Mesh::new();
        let mid = z0 + STRETCH * 0.5;
        let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
        for side in [-1.0f32, 1.0] {
            push_box(&mut walls, Vec3::new(side * (WIDTH * 0.5 + 0.4), HEIGHT * 0.5, mid), z, y, -x, Vec3::new(STRETCH * 0.5, HEIGHT * 0.5, 0.4), style.wall)?;
            // A pilaster at the start of each stretch.
            push_box(&mut stone, Vec3::new(side * (WIDTH * 0.5 - 0.12), HEIGHT * 0.5, z0), x, y, z, Vec3::new(0.14, HEIGHT * 0.5, 0.3), style.stone)?;
        }
        push_quad(
            &mut floor,
            [Vec3::new(-WIDTH, 0.0, z0), Vec3::new(-WIDTH, 0.0, z0 + STRETCH), Vec3::new(WIDTH, 0.0, z0 + STRETCH), Vec3::new(WIDTH, 0.0, z0)],
            Vec3::Y,
            style.floor,
        )?;
        push_quad(
            &mut walls,
            [Vec3::new(-WIDTH, HEIGHT, z0), Vec3::new(WIDTH, HEIGHT, z0), Vec3::new(WIDTH, HEIGHT, z0 + STRETCH), Vec3::new(-WIDTH, HEIGHT, z0 + STRETCH)],
            -Vec3::Y,
            style.ceiling,
        )?;
        // Ceiling beam over the pilasters.
        push_box(&mut stone, Vec3::new(0.0, HEIGHT - 0.2, z0), x, y, z, Vec3::new(WIDTH * 0.5, 0.2, 0.3), style.stone)?;
        let mut rm = build::RoomMeshes {
            walls,
            floor,
            ceiling: Mesh::new(),
            stone,
            frames: Mesh::new(),
            mats: Mesh::new(),
            wood: Mesh::new(),
            marble: Mesh::new(),
            gilt: Mesh::new(),
        };
        build::dress(&mut rm, &crate::edit::Look::default())?;
        let mut entities = Vec::new();
        for m in [rm.walls, rm.floor, rm.stone] {
            entities.push(world.spawn(m));
        }
        let mut slots = Vec::new();
        let mut lamps = Vec::new();
        for side in [-1.0f32, 1.0] {
            for k in 0..2 {
                let zc = z0 + STRETCH * (0.3 + 0.4 * k as f32);
                let center = Vec3::new(side * (WIDTH * 0.5 - 0.03), 1.65, zc);
                let yaw = if side < 0.0 { 90.0 } else { -90.0 };
                let entity = world.place(build::picture_quad(0.9, 0.7, rgb(60, 54, 48))?, Place::new(center.x, center.y, center.z).with_yaw_deg(yaw))?;
                slots.push(Slot { entity, center, yaw, w: 0.9, h: 0.7, key: None });
            }
            let pos = Vec3::new(side * 0.6, HEIGHT - 0.4, mid);
            let aim = Vec3::new(side * WIDTH * 0.5, 1.6, mid);
            lamps.push(world.add_lamp(Lamp::spot(pos, (aim - pos).normalize(), 70.0, rgb(255, 210, 150), 7.0, 9.0))?);
        }
        Ok(Stretch { index, entities, lamps, slots })
    }

    /// Take everything down (the scan is done).
    pub fn clear(&mut self, world: &mut World, loader: &Loader) {
        for s in self.stretches.drain(..) {
            for e in s.entities.into_iter().chain(s.slots.iter().map(|sl| sl.entity)) {
                world.despawn(e);
            }
            for l in s.lamps {
                world.remove_lamp(l);
            }
            for sl in &s.slots {
                if let Some(k) = sl.key {
                    loader.cancel(k);
                }
            }
        }
        if let Some(d) = self.dust.take() {
            let _ = world.particles_mut().stop(d);
        }
        if let Some(g) = self.glow.take() {
            world.despawn(g);
        }
        if let Some(f) = self.fog.take() {
            world.remove_fog_volume(f);
        }
        let _ = loader.take_done();
    }
}
