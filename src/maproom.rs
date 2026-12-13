//! The Places wing's round map hall: a world map on the wall (`wallmap.rs`),
//! where the visitor drags out an area with the mouse; that area is laid
//! on the floor, finely painted, and granite obelisks
//! standing where pictures were taken. An obelisk is a door: click it and it
//! opens into a gallery of its pictures (`Palace::open_side`).
//!
//! Doors come from `geo::doors` (spatial closeness only, fixed nested
//! cells), for the pictures inside the marked area: a big area's obelisk
//! may hold a country, a small one's a street. When the area changes,
//! obelisks that are gone sink into the floor and new ones rise.
//! (The mouse wheel zoom came first; Arnd found it too clunky.)
//!
//! The floor picture is painted in the background (`worldmap.rs`); while a
//! new one is painted the last one is scaled and moved to match the view.

use crate::geo::{self, MapDoor, MapView};
use crate::palace::Palace;
use crate::wallmap::WallMap;
use crate::worldmap::WorldMap;
use engine::glam::{DVec2, Vec2};
use engine::parallel::Job;
use engine::prelude::*;
use std::sync::Arc;

static OBELISK_GLB: &[u8] = include_bytes!("../assets/props/prop_map_obelisk.glb");
static DOOR_GLB: &[u8] = include_bytes!("../assets/props/prop_map_door.glb");

/// The map disc's radius on the floor (inside the brass rim).
pub const MAP_R: f32 = crate::plan::MAP_HALL_R - 0.55;
/// Obelisks stand at least this far inside the rim.
const DOOR_R: f32 = MAP_R - 1.9;
/// Pixels across the floor picture.
const PAINT_PX: u32 = 2560;
/// The smallest area one can mark, map units (about 300 m).
const MIN_AREA: f64 = 1e-5;
/// The obelisk's footprint half sizes (local x, z) and the doorway.
const HALF: (f32, f32) = (1.45, 1.0);
const DOORWAY_HALF: f32 = 0.85;
/// The portal's plane, local z: 2 cm in front of the iron plate that
/// closes the doorway's back (the plate's face is at 0.26).
const PORTAL_Z: f32 = 0.28;
/// The obelisk's sill height: it stands this far sunk, so the doorway's
/// sill is level with the floor.
const SILL: f32 = 0.45;
/// How far below the floor a sunk obelisk waits (its full height).
const SUNK: f32 = 6.6;

struct Obelisk {
    door: MapDoor,
    /// Where it stands now, floor metres (map axes: x east, y south).
    floor: Vec2,
    yaw: f32,
    parts: Vec<EntityId>,
    leaf: Vec<EntityId>,
    /// 0 sunk .. 1 standing.
    rise: f32,
    /// False once it is no longer in the door set (it sinks, then goes).
    alive: bool,
    /// 0 shut .. 1 open.
    open: f32,
}

pub struct MapRoom {
    map: Arc<WorldMap>,
    obelisk: ModelScene,
    leaf: ModelScene,
    /// The hall it is set up in (node) and its middle.
    hall: Option<(usize, Vec3)>,
    view: MapView,
    /// The marked area (map units: low and high corners), and the one
    /// being dragged out on the wall map.
    area: Option<(DVec2, DVec2)>,
    drag: Option<(DVec2, DVec2)>,
    wall: Option<WallMap>,
    points: Vec<(usize, DVec2)>,
    places: Arc<crate::places::Places>,
    /// The town each picture is named after, by library index.
    town_of: Vec<Option<u32>>,
    disc: Option<(EntityId, MapView)>,
    rim: Option<EntityId>,
    /// Lamps over the map: one high in the middle, a ring under the dome.
    lamps: Vec<LampId>,
    /// Half see-through, for the obelisks: the map shows through them (Arnd).
    ghost: Option<CustomMaterialId>,
    painting: Option<(Job<crate::engrave::Picture>, MapView)>,
    obelisks: Vec<Obelisk>,
    /// The level the door set was made for, and the view.
    doors_for: Option<(u32, DVec2)>,
    /// Index of the obelisk whose door is open.
    opened: Option<usize>,
    /// Wheel movement not yet turned into zoom notches.
    wheel: f32,
    /// Where the hall stood when `PALACE_MAP_TRIP` set out.
    trip: Option<Vec3>,
}

impl MapRoom {
    pub fn new() -> EngineResult<MapRoom> {
        Ok(MapRoom {
            map: Arc::new(WorldMap::load()?),
            obelisk: Model::load_scene_bytes(OBELISK_GLB)?,
            leaf: Model::load_scene_bytes(DOOR_GLB)?,
            hall: None,
            view: MapView::world(),
            area: None,
            drag: None,
            wall: None,
            points: Vec::new(),
            places: Arc::new(crate::places::Places::load()?),
            town_of: Vec::new(),
            disc: None,
            rim: None,
            painting: None,
            obelisks: Vec::new(),
            doors_for: None,
            opened: None,
            trip: None,
            wheel: 0.0,
            lamps: Vec::new(),
            ghost: None,
        })
    }

    /// The pictures with a place, from the library (call when it changes).
    pub fn set_points(&mut self, palace: &Palace) {
        self.points = palace.lib.media.iter().enumerate().filter_map(|(i, m)| m.gps.map(|(la, lo)| (i, geo::project(la, lo)))).collect();
        self.town_of = palace.lib.media.iter().map(|m| m.gps.and_then(|(la, lo)| self.places.nearest(la, lo))).collect();
        self.doors_for = None;
        // Start over the pictures: the area that holds them all.
        self.area = scripted_area().or_else(|| start_area(&self.points));
        self.view = self.area.map_or(MapView::world(), view_for);
        if let Some(w) = &mut self.wall {
            w.set_points(self.points.iter().map(|p| p.1).collect());
        }
    }

    pub fn clear(&mut self, world: &mut World) {
        if let Some((d, _)) = self.disc.take() {
            world.despawn(d);
        }
        if let Some(r) = self.rim.take() {
            world.despawn(r);
        }
        for l in self.lamps.drain(..) {
            world.remove_lamp(l);
        }
        if let Some(mut w) = self.wall.take() {
            w.clear(world);
        }
        self.drag = None;
        for o in self.obelisks.drain(..) {
            for e in o.parts.into_iter().chain(o.leaf) {
                world.despawn(e);
            }
        }
        self.hall = None;
        self.opened = None;
        self.doors_for = None;
    }

    /// Engine world point of a floor point (map axes) in the hall. The map
    /// is turned half round, so a visitor coming in through the back door
    /// (on the hall's -z side) looks north.
    fn world_of(&self, f: Vec2) -> Vec3 {
        let c = self.hall.map_or(Vec3::ZERO, |h| h.1);
        Vec3::new(c.x - f.x, c.y, c.z - f.y)
    }

    fn floor_of(&self, p: Vec3) -> Vec2 {
        let c = self.hall.map_or(Vec3::ZERO, |h| h.1);
        Vec2::new(c.x - p.x, c.z - p.z)
    }

    /// The obelisks' material: their own look at half opacity, so the map
    /// under them still shows ("make the obelisks 50% transparent").
    fn ghost(&mut self, world: &mut World) -> EngineResult<CustomMaterialId> {
        if let Some(g) = self.ghost {
            return Ok(g);
        }
        const GHOST: &str = "fn material(m: MaterialIn, base: MaterialOut) -> MaterialOut {\n    var o = base;\n    o.color = vec4<f32>(base.color.rgb, 0.5);\n    return o;\n}\n";
        let g = world.add_material(CustomMaterial::new("map obelisk", GHOST).see_through())?;
        self.ghost = Some(g);
        Ok(g)
    }

    /// A door's name: the towns its pictures were taken in, else the place
    /// in degrees (out at sea, in the wild).
    fn door_name(&self, d: &MapDoor, level: u32) -> String {
        let towns = d.items.iter().map(|&i| self.town_of.get(i).copied().flatten());
        self.places.name_of(towns).unwrap_or_else(|| d.name(level))
    }

    /// Walls the visitor walks round: every standing obelisk (its doorway
    /// open while its door is).
    pub fn solids(&self) -> Vec<(Vec2, Vec2)> {
        let mut segs = Vec::new();
        for (k, o) in self.obelisks.iter().enumerate() {
            if o.rise < 0.05 {
                continue;
            }
            let at = self.world_of(o.floor);
            let rot = Quat::from_rotation_y(o.yaw.to_radians());
            let p = |x: f32, z: f32| {
                let w = at + rot * Vec3::new(x, 0.0, z);
                Vec2::new(w.x, w.z)
            };
            let (hx, hz) = HALF;
            segs.push((p(-hx, -hz), p(hx, -hz)));
            segs.push((p(hx, -hz), p(hx, hz)));
            segs.push((p(-hx, hz), p(-hx, -hz)));
            if self.opened == Some(k) && o.open > 0.3 {
                // The doorway: its sides, and the portal at its back is the palace's.
                segs.push((p(hx, hz), p(DOORWAY_HALF, hz)));
                segs.push((p(-DOORWAY_HALF, hz), p(-hx, hz)));
                segs.push((p(DOORWAY_HALF, hz), p(DOORWAY_HALF, PORTAL_Z)));
                segs.push((p(-DOORWAY_HALF, hz), p(-DOORWAY_HALF, PORTAL_Z)));
            } else {
                segs.push((p(hx, hz), p(-hx, hz)));
            }
        }
        segs
    }

    /// One frame in the palace. `free`: the mouse is the visitor's (not
    /// shaping the room, not looking closely).
    pub fn frame(&mut self, world: &mut World, frame: &Frame, palace: &mut Palace, feet: Vec3, free: bool) -> EngineResult<()> {
        // Set up in (or leave) the map hall.
        let hall = palace.rooms.keys().copied().find(|&n| palace.is_map_hall(n));
        let here = hall.map(|n| {
            let room = &palace.rooms[&n];
            let (lo, hi) = room.plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
            let c = (lo + hi) * 0.5;
            (n, room.origin + Vec3::new(c.x, 0.0, c.y))
        });
        if here != self.hall {
            self.clear(world);
            self.hall = here;
            if let Some((n, _)) = here {
                self.raise_rim(world)?;
                self.start_painting();
                let room = &palace.rooms[&n];
                self.wall = WallMap::raise(world, self.map.clone(), self.places.clone(), &room.plan, room.origin)?;
                if let Some(w) = &mut self.wall {
                    w.mark(world, self.area)?;
                    w.set_points(self.points.iter().map(|p| p.1).collect());
                }
            }
        }
        let Some((node, _)) = self.hall else { return Ok(()) };
        let in_hall = palace.current == node;
        let feet_f = self.floor_of(feet);

        if let Some(w) = &mut self.wall {
            w.frame(world, feet + Vec3::Y * 1.6, frame.dt)?;
            // PALACE_WALL_ZOOM=lon,lat,times (verify runs): the wall map zoomed there at 3 s.
            if frame.time > 3.0 && frame.time - frame.dt <= 3.0 {
                let z: Vec<f64> = std::env::var("PALACE_WALL_ZOOM").unwrap_or_default().split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if let [lon, lat, times] = z[..] {
                    w.zoom_on(geo::project(lat, lon), times);
                    w.mark(world, self.area)?;
                }
            }
            world.report("wall_map_zoom", format!("{:.1}", w.zoom()));
        }
        // Click and drag on the wall map marks an area; on release it is
        // laid on the floor (closing an open door first).
        let mut on_wall = false;
        if in_hall && free {
            let (o, d) = world.cursor_ray(frame);
            let hit = self.wall.as_ref().and_then(|w| w.hit(o, d)).filter(|h| h.distance < 30.0);
            // The wheel over the wall map zooms it round the pointer.
            self.wheel += frame.ui.ctx().input(|i| i.raw_scroll_delta.y);
            if let (Some(h), Some(w)) = (&hit, &mut self.wall) {
                let mut zoomed = false;
                while self.wheel.abs() >= crate::editor::NOTCH {
                    let up = self.wheel > 0.0;
                    self.wheel -= crate::editor::NOTCH * self.wheel.signum();
                    w.zoom_at(h.wall, if up { crate::wallmap::ZOOM_STEP } else { 1.0 / crate::wallmap::ZOOM_STEP });
                    zoomed = true;
                }
                if zoomed {
                    let shown = self.drag.or(self.area);
                    w.mark(world, shown)?;
                }
            } else {
                self.wheel = 0.0;
            }
            // A pin: its pictures, on hover, and laid on the floor on a click.
            let pin = if self.drag.is_none() { self.wall.as_ref().and_then(|w| w.pin_hit(o, d)).cloned() } else { None };
            if let Some(c) = &pin {
                let what = if c.count == 1 { "1 picture".to_string() } else { format!("{} pictures", c.count) };
                crate::console::show_tip(frame.ui.ctx(), &format!("{what} here\nClick to lay them on the floor"));
            }
            if frame.input.mouse_clicked(MouseButton::Left) {
                if let Some(c) = &pin {
                    // The pictures' box with a margin round it, never tiny.
                    let pad = ((c.hi - c.lo) * 0.25).max(DVec2::splat(0.002));
                    self.close_door(world, palace);
                    self.select(world, (c.lo - pad, c.hi + pad))?;
                    on_wall = true;
                } else if let Some(h) = &hit {
                    self.drag = Some((h.at, h.at));
                    on_wall = true;
                }
            }
            if let Some((a, b)) = self.drag {
                on_wall = true;
                let b = hit.map_or(b, |h| h.at);
                self.drag = Some((a, b));
                if !frame.input.mouse_down(MouseButton::Left) {
                    self.drag = None;
                    let (lo, hi) = (a.min(b), a.max(b));
                    if (hi - lo).min_element() >= MIN_AREA {
                        self.close_door(world, palace);
                        self.select(world, (lo, hi))?;
                    } else if let Some(w) = &mut self.wall {
                        w.mark(world, self.area)?;
                    }
                } else if let Some(w) = &mut self.wall {
                    w.mark(world, Some((a, b)))?;
                }
            }
        } else if self.drag.take().is_some() {
            if let Some(w) = &mut self.wall {
                w.mark(world, self.area)?;
            }
        }

        // A new floor picture when the painted one no longer fits the view.
        if let Some((job, v)) = &self.painting {
            if let Some(result) = job.poll() {
                let v = *v;
                self.painting = None;
                let pic = result.map_err(EngineError::InvalidValue)?;
                self.lay_disc(world, pic, v)?;
            }
        }
        let stale = self.disc.as_ref().is_none_or(|(_, v)| *v != self.view) && self.painting.as_ref().is_none_or(|(_, v)| *v != self.view);
        if stale {
            self.start_painting();
        }
        self.place_disc(world)?;

        // Doors: made again when the marked area changes.
        if self.doors_for.is_none() {
            self.doors_for = Some((self.view.level(), self.view.centre));
            let doors = geo::doors(&self.inside(), &self.view, DOOR_R);
            self.update_doors(world, doors, feet_f)?;
        }
        self.step_obelisks(world, frame.dt)?;

        // PALACE_MAP_OPEN=1 (verify runs): open the nearest standing door at 2 s.
        if self.opened.is_none() && frame.time > 2.0 && std::env::var("PALACE_MAP_OPEN").as_deref() == Ok("1") {
            let near = (0..self.obelisks.len()).filter(|&k| self.obelisks[k].alive && self.obelisks[k].rise > 0.95).min_by(|&a, &b| {
                let d = |k: usize| self.obelisks[k].floor.distance(feet_f);
                d(a).total_cmp(&d(b))
            });
            if let Some(k) = near {
                self.open_door(world, palace, node, k)?;
            }
        }
        // PALACE_MAP_TRIP=1 (verify runs, with PALACE_MAP_OPEN=1 on a door of
        // a few hundred pictures): go two rooms deep behind the open door and
        // back; the hall must still stand where it stood, with its door.
        if std::env::var("PALACE_MAP_TRIP").as_deref() == Ok("1") {
            if let Some(first) = palace.side_first {
                let at = *self.trip.get_or_insert(palace.rooms[&node].origin);
                let deep = palace.tree.nodes[first].children.first().copied().unwrap_or(first);
                let step = |t: f32| frame.time > t && frame.time - frame.dt <= t;
                if step(4.0) {
                    palace.ensure_around(world, deep)?;
                } else if step(6.0) {
                    palace.ensure_around(world, first)?;
                } else if step(8.0) {
                    palace.ensure_around(world, node)?;
                }
                if frame.time > 8.5 {
                    let still = palace.rooms.get(&node).is_some_and(|r| r.origin == at && r.doors.iter().any(|d| d.target == first));
                    world.check("the map hall stays standing behind its door", still && !self.lamps.is_empty());
                }
            }
        }
        // A click on an obelisk opens it.
        if in_hall && free && !on_wall && frame.input.mouse_clicked(MouseButton::Left) {
            let (o, d) = world.cursor_ray(frame);
            if let Some(k) = self.pick(o, d) {
                if self.opened != Some(k) {
                    self.open_door(world, palace, node, k)?;
                }
            }
        }
        world.report("map_zoom", format!("{:.2}", self.view.zoom));
        world.report("map_doors", self.obelisks.iter().filter(|o| o.alive).count());
        world.report("map_points", self.points.len());
        Ok(())
    }

    fn start_painting(&mut self) {
        let (map, places) = (self.map.clone(), self.places.clone());
        let v = self.view;
        if let Ok(job) = Job::start("map floor", move || map.paint(&v, MAP_R, PAINT_PX, Some(&places))) {
            self.painting = Some((job, v));
        }
    }

    /// The floor picture as a disc, a hair over the floor.
    fn lay_disc(&mut self, world: &mut World, pic: crate::engrave::Picture, v: MapView) -> EngineResult<()> {
        if let Some((d, _)) = self.disc.take() {
            world.despawn(d);
        }
        let mut m = Mesh::new();
        let white = rgb(255, 255, 255);
        let centre = m.add_point(Vec3::ZERO)?;
        m.set_point_normal(centre, Vec3::Y)?;
        m.set_point_color(centre, white)?;
        m.set_point_uv(centre, [0.5, 0.5])?;
        let n = 128;
        let mut ring = Vec::with_capacity(n);
        for k in 0..n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            let f = Vec2::new(a.cos(), a.sin()) * MAP_R; // floor, map axes
                                                         // World offset is the floor turned half round.
            let id = m.add_point(Vec3::new(-f.x, 0.0, -f.y))?;
            m.set_point_normal(id, Vec3::Y)?;
            m.set_point_color(id, white)?;
            m.set_point_uv(id, [0.5 + f.x / (2.0 * MAP_R), 0.5 + f.y / (2.0 * MAP_R)])?;
            ring.push(id);
        }
        for k in 0..n {
            // Counter-clockwise seen from above.
            m.add_triangle(centre, ring[(k + 1) % n], ring[k])?;
        }
        m.set_albedo_rgba(pic.w, pic.h, pic.rgba)?;
        m.set_surface_material(SurfaceMaterial { roughness: 0.62, ..SurfaceMaterial::default() });
        let e = world.place(m, Place::new(0.0, 0.0, 0.0))?;
        world.set_name(e, "map floor");
        self.disc = Some((e, v));
        Ok(())
    }

    /// Scale and move the painted disc to match the view it is shown in.
    fn place_disc(&self, world: &mut World) -> EngineResult<()> {
        let Some((e, v)) = self.disc else { return Ok(()) };
        let k = (self.view.scale() / v.scale()) as f32;
        let mut off = v.centre - self.view.centre;
        off.x -= off.x.round();
        let f = (off * self.view.scale()).as_vec2();
        let at = self.world_of(f) + Vec3::Y * 0.012;
        world.set_place(e, Place::new(at.x, at.y, at.z).with_scale(k))
    }

    /// The brass rim round the map, engraved with the compass.
    fn raise_rim(&mut self, world: &mut World) -> EngineResult<()> {
        // Light the map evenly: the floor is the room's picture.
        let c = self.world_of(Vec2::ZERO);
        self.lamps.push(world.add_lamp(Lamp::point(c + Vec3::Y * 7.6, rgb(255, 236, 205), 6.0, 18.0))?);
        for k in 0..8 {
            let a = k as f32 / 8.0 * std::f32::consts::TAU;
            let at = c + Vec3::new(a.sin() * 8.5, 6.2, a.cos() * 8.5);
            self.lamps.push(world.add_lamp(Lamp::point(at, rgb(255, 226, 190), 2.2, 11.0))?);
        }
        let pic = crate::worldmap::rim_picture(2048);
        let mut m = Mesh::new();
        let white = rgb(255, 255, 255);
        let (r0, r1) = (MAP_R - 0.02, crate::plan::MAP_HALL_R + 0.3);
        let n = 128;
        let mut ids = Vec::new();
        for k in 0..=n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            let dir = Vec3::new(-a.sin(), 0.0, -a.cos());
            for (r, v) in [(r0, 1.0), (r1, 0.0)] {
                let id = m.add_point(dir * r)?;
                m.set_point_normal(id, Vec3::Y)?;
                m.set_point_color(id, white)?;
                m.set_point_uv(id, [k as f32 / n as f32 * 4.0, v])?;
                ids.push(id);
            }
        }
        for k in 0..n {
            let (a, b, c, d) = (ids[2 * k], ids[2 * k + 1], ids[2 * k + 2], ids[2 * k + 3]);
            m.add_triangle(a, c, b)?;
            m.add_triangle(b, c, d)?;
        }
        m.set_albedo_rgba(pic.w, pic.h, pic.rgba)?;
        m.set_surface_material(SurfaceMaterial { roughness: 0.32, metallic: 0.9, ..SurfaceMaterial::default() });
        let c = self.world_of(Vec2::ZERO) + Vec3::Y * 0.018;
        let e = world.place(m, Place::new(c.x, c.y, c.z))?;
        world.set_name(e, "map rim");
        self.rim = Some(e);
        Ok(())
    }

    fn update_doors(&mut self, world: &mut World, doors: Vec<MapDoor>, feet: Vec2) -> EngineResult<()> {
        let level = self.view.level();
        // Keep the obelisks whose door is still there; the others sink.
        let mut fresh = Vec::new();
        for d in doors {
            match self.obelisks.iter_mut().find(|o| o.alive && o.door.key == d.key) {
                Some(o) => o.door = d,
                None => fresh.push(d),
            }
        }
        let ghost = self.ghost(world)?;
        for d in fresh {
            // Never rise on the visitor: stand at least 2.6 m from the feet.
            let mut floor = d.floor;
            let away = floor - feet;
            if away.length() < 2.6 {
                floor = feet + away.normalize_or(Vec2::X) * 2.6;
            }
            // Face the visitor.
            let at = self.world_of(floor);
            let me = self.world_of(feet);
            let yaw = crate::palace::yaw_of((me - at).with_y(0.0).normalize_or(Vec3::Z));
            let name = format!("{}  ·  {} pictures", self.door_name(&d, level), d.items.len());
            let mut parts = Vec::new();
            for part in &self.obelisk.parts {
                let e = world.place(part.clone(), Place::new(at.x, -SUNK, at.z).with_yaw_deg(yaw))?;
                world.set_name(e, "map obelisk");
                world.set_custom_material(e, ghost)?;
                parts.push(e);
            }
            if let Some(&first) = parts.first() {
                world.set_label(first, Label::new(name).size(15.0).above(0.4).max_distance(30.0).color(rgb(250, 236, 200)))?;
            }
            let mut leaf = Vec::new();
            for part in &self.leaf.parts {
                let e = world.place(part.clone(), Place::new(at.x, -SUNK, at.z))?;
                world.set_name(e, "map door");
                world.set_custom_material(e, ghost)?;
                leaf.push(e);
            }
            self.obelisks.push(Obelisk { door: MapDoor { floor, ..d }, floor, yaw, parts, leaf, rise: 0.0, alive: true, open: 0.0 });
        }
        // The rest of the old set, not found again, sink.
        let current: Vec<String> = geo::doors(&self.inside(), &self.view, DOOR_R).into_iter().map(|d| d.key).collect();
        for (k, o) in self.obelisks.iter_mut().enumerate() {
            if o.alive && !current.contains(&o.door.key) && self.opened != Some(k) {
                o.alive = false;
            }
        }
        Ok(())
    }

    fn step_obelisks(&mut self, world: &mut World, dt: f32) -> EngineResult<()> {
        let view = self.view;
        let mut gone = Vec::new();
        for (k, o) in self.obelisks.iter_mut().enumerate() {
            // Slide with the map; past the rim it sinks.
            if o.alive {
                o.floor = view.to_floor(o.door.centre);
                if o.floor.length() > DOOR_R + 0.8 {
                    o.alive = self.opened == Some(k);
                }
            }
            let want = if o.alive { 1.0 } else { 0.0 };
            o.rise += (want - o.rise).clamp(-dt * 1.2, dt * 0.9);
            if !o.alive && o.rise <= 0.0 {
                gone.push(k);
            }
        }
        for k in 0..self.obelisks.len() {
            let o = &self.obelisks[k];
            let at = self.world_of(o.floor);
            let y = -SILL - (1.0 - smooth(o.rise)) * SUNK;
            let place = Place::new(at.x, y, at.z).with_yaw_deg(o.yaw);
            for &e in &o.parts {
                world.set_place(e, place)?;
            }
            // The leaf hangs on its left edge at the doorway's mouth and
            // swings out toward the visitor.
            let rot = Quat::from_rotation_y(o.yaw.to_radians());
            let hinge = at + rot * Vec3::new(-DOORWAY_HALF, 0.0, PORTAL_Z + 0.06);
            let lp = Place::new(hinge.x, y + SILL, hinge.z).with_yaw_deg(o.yaw - 100.0 * smooth(o.open));
            for &e in &o.leaf {
                world.set_place(e, lp)?;
            }
        }
        if let Some(k) = self.opened {
            if let Some(o) = self.obelisks.get_mut(k) {
                o.open = (o.open + dt / 0.8).min(1.0);
            }
        }
        for o in self.obelisks.iter_mut().enumerate().filter(|(k, _)| Some(*k) != self.opened).map(|(_, o)| o) {
            o.open = (o.open - dt / 0.6).max(0.0);
        }
        for &k in gone.iter().rev() {
            let o = self.obelisks.remove(k);
            for e in o.parts.into_iter().chain(o.leaf) {
                world.despawn(e);
            }
            if let Some(op) = self.opened {
                if op > k {
                    self.opened = Some(op - 1);
                }
            }
        }
        Ok(())
    }

    fn pick(&self, origin: Vec3, dir: Vec3) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for (k, o) in self.obelisks.iter().enumerate() {
            if !o.alive || o.rise < 0.9 {
                continue;
            }
            let at = self.world_of(o.floor);
            let inv = Quat::from_rotation_y(-o.yaw.to_radians());
            let lo = inv * (origin - at);
            let ld = inv * dir;
            if let Some(t) = slab(lo, ld, Vec3::new(-HALF.0, 0.0, -HALF.1), Vec3::new(HALF.0, 6.2, HALF.1)) {
                if best.is_none_or(|b| t < b.0) {
                    best = Some((t, k));
                }
            }
        }
        best.filter(|b| b.0 < 25.0).map(|b| b.1)
    }

    fn open_door(&mut self, world: &mut World, palace: &mut Palace, hall: usize, k: usize) -> EngineResult<()> {
        if !palace.close_side(world) {
            return Ok(());
        }
        let o = &self.obelisks[k];
        let at = self.world_of(o.floor);
        let rot = Quat::from_rotation_y(o.yaw.to_radians());
        let normal = rot * Vec3::Z;
        let door_at = at + normal * PORTAL_Z;
        let name = self.door_name(&o.door, self.view.level());
        palace.open_side(world, hall, name, o.door.items.clone(), door_at, normal)?;
        self.opened = Some(k);
        Ok(())
    }

    /// The pictures inside the marked area (all of them when none is).
    fn inside(&self) -> Vec<(usize, DVec2)> {
        match self.area {
            Some((lo, hi)) => self.points.iter().copied().filter(|&(_, p)| p.cmpge(lo).all() && p.cmple(hi).all()).collect(),
            None => self.points.clone(),
        }
    }

    /// Lay `area` on the floor: the view, the gilt mark on the wall, and
    /// a new door set (made next frame).
    fn select(&mut self, world: &mut World, area: (DVec2, DVec2)) -> EngineResult<()> {
        self.area = Some(area);
        self.view = view_for(area);
        self.doors_for = None;
        if let Some(w) = &mut self.wall {
            w.mark(world, self.area)?;
        }
        Ok(())
    }

    fn close_door(&mut self, world: &mut World, palace: &mut Palace) {
        if self.opened.is_some() && palace.close_side(world) {
            self.opened = None;
        }
    }
}

/// The area a library's map starts with: the box round its places, with
/// a margin (at least about 50 km across).
pub fn start_area(points: &[(usize, DVec2)]) -> Option<(DVec2, DVec2)> {
    if points.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    for &(_, p) in points {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let pad = DVec2::splat(((hi - lo).max_element() * 0.08).max(0.001));
    Some((lo - pad, hi + pad))
}

/// The floor view of an area: over its middle, zoomed so its corners lie
/// inside the doors' circle.
pub fn view_for((lo, hi): (DVec2, DVec2)) -> MapView {
    let half_diag = ((hi - lo) * 0.5).length().max(1e-7);
    let zoom = (DOOR_R as f64 / (half_diag * geo::WORLD_M)).log2();
    MapView { centre: (lo + hi) * 0.5, zoom: zoom.clamp(geo::MIN_ZOOM, geo::MAX_ZOOM) }
}

/// `PALACE_MAP_SELECT=lon0,lat0,lon1,lat1`: an area for verify runs (no mouse there).
fn scripted_area() -> Option<(DVec2, DVec2)> {
    let v: Vec<f64> = std::env::var("PALACE_MAP_SELECT").ok()?.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let [lon0, lat0, lon1, lat1] = v[..] else { return None };
    let (a, b) = (geo::project(lat0, lon0), geo::project(lat1, lon1));
    Some((a.min(b), a.max(b)))
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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
    fn the_start_area_holds_every_place_inside_the_doors_circle() {
        let pts: Vec<(usize, DVec2)> = [(38.7, -9.1), (52.5, 13.4), (48.1, 11.6)].iter().enumerate().map(|(i, &(la, lo))| (i, geo::project(la, lo))).collect();
        let v = view_for(start_area(&pts).unwrap());
        for &(_, p) in &pts {
            assert!(v.to_floor(p).length() <= DOOR_R + 1e-3, "{:?}", v.to_floor(p));
        }
        assert!(v.zoom >= 1.0, "zoomed in on Europe: {}", v.zoom);
    }
}
