//! The palace in the world: the rooms near the visitor, the portals between
//! them, and the pictures on their walls.
//!
//! Only the room the visitor stands in and the rooms its doors open into
//! exist at a time. Each sits on its own cell of a hidden grid, far enough
//! apart that no two ever overlap; portals make neighbouring doors open
//! into rooms of any size. Walking into a room builds its neighbours and
//! takes down rooms that are no longer next door.
//!
//! The one way to change what hangs where is [`Palace::ensure_around`] (rooms)
//! and [`Palace::update_pictures`] (textures); nothing else spawns or
//! despawns palace entities.

use crate::build;
use crate::edit::{self, Look};
use crate::images::Tier;
use crate::layout::{Node, Tree};
use crate::library::{Kind, Library};
use crate::loader::{Loader, Request};
use crate::plan::{self, Hung, Needs, Plan, DOOR_H, DOOR_W};
use engine::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// Metres between grid cells: more than the largest room plus its walls.
pub const CELL: f32 = 160.0;
/// Picture pixels put on the walls per frame (each picture is a texture
/// upload, compressed on the card). Four pictures a frame of any size made
/// frames of 50-100 ms on entering a room on Arnd's PC (all waiting on the
/// graphics card): now about one 1024 px picture, or many small ones, a
/// frame; at least one picture always goes.
const SWAP_PIXELS_PER_FRAME: u64 = 1_100_000;
/// Most lamps the palace keeps on: under the Engine's 256 a frame, with
/// room to spare (see `Palace::relight`).
const LAMP_BUDGET: usize = 230;
/// Seconds over which a room's picture lights come up as one walks in.
const LIGHT_FADE: f32 = 0.8;
/// Pictures shown at full resolution at once.
const MAX_FULL: usize = 4;

/// A door standing free in a room (the map hall's open obelisk).
struct SideDoor {
    hall: usize,
    gallery: usize,
    at: Vec3,
    normal: Vec3,
}

pub struct Door {
    /// The room this door opens into.
    pub target: usize,
    /// Centre on the floor and inward normal, world.
    pub at: Vec3,
    pub normal: Vec3,
    opening: Option<EntityId>,
    veil: Option<EntityId>,
    pub portal: Option<PortalId>,
}

pub struct Picture {
    pub media: usize,
    /// World pose of the picture surface.
    pub center: Vec3,
    pub normal: Vec3,
    pub w: f32,
    pub h: f32,
    entity: EntityId,
    shown: Option<Tier>,
    asked: Option<Tier>,
    failed: Option<String>,
    /// A video's gilt play button (hidden while it plays).
    button: Option<EntityId>,
}

pub struct Room {
    pub node: usize,
    pub cell: (i32, i32),
    pub origin: Vec3,
    pub plan: Plan,
    pub look: Look,
    pub doors: Vec<Door>,
    pub pictures: Vec<Picture>,
    entities: Vec<EntityId>,
    /// The ceiling fill: always on.
    fill: LampId,
    /// The lamps this room can have (sconces, then one spot per picture),
    /// switched on by `Palace::relight`, and those that are on now.
    lamp_specs: Vec<Lamp>,
    sconce_count: usize,
    lit: Vec<LampId>,
    /// Time since the room became the current one (lamps fade up).
    lit_age: f32,
    /// The middle of the room's name on its wall, and the wall's normal.
    pub title: Option<(Vec3, Vec3)>,
    /// Things standing in the room the visitor walks round (benches), as
    /// world (x, z) segments.
    obstacles: Vec<(Vec2, Vec2)>,
    /// The entrance hall: where the settings machine stands (wall foot, normal).
    pub machine: Option<(Vec3, Vec3)>,
}

/// Furnishings made in AssetGenerator (specs `prop_gallery_*`), loaded once.
pub struct Props {
    light: ModelScene,
    bench: ModelScene,
    /// Rug textures (generated with an image model, see docs/ASSETS.md),
    /// shared by every rug that shows them.
    rugs: Vec<engine::mesh::AlbedoMap>,
    /// The entrance hall's furnishings.
    hall: crate::furnish::HallKit,
}

impl Props {
    pub fn load() -> EngineResult<Props> {
        Ok(Props {
            light: Model::load_scene_bytes(include_bytes!("../assets/props/prop_gallery_picture_light.glb"))?,
            bench: Model::load_scene_bytes(include_bytes!("../assets/props/prop_gallery_bench.glb"))?,
            rugs: [&include_bytes!("../assets/rugs/rug_persian.jpg")[..], &include_bytes!("../assets/rugs/rug_green.jpg")[..]]
                .iter()
                .map(|bytes| {
                    let im = image::load_from_memory(bytes).map_err(|e| EngineError::InvalidValue(format!("rug texture: {e}")))?.to_rgba8();
                    Ok(engine::mesh::AlbedoMap { width: im.width(), height: im.height(), rgba: im.into_raw().into() })
                })
                .collect::<EngineResult<_>>()?,
            hall: crate::furnish::HallKit::load()?,
        })
    }
}

impl Room {
    pub fn local(&self, p: Vec3) -> Vec2 {
        Vec2::new(p.x - self.origin.x, p.z - self.origin.z)
    }
    pub fn contains(&self, p: Vec3) -> bool {
        self.plan.contains(self.local(p))
    }
}

pub struct Palace {
    pub lib: Library,
    pub tree: Tree,
    pub loader: Loader,
    pub rooms: HashMap<usize, Room>,
    pub current: usize,
    /// Decoded pictures waiting for a swap slot.
    ready: Vec<crate::loader::Done>,
    pub stats: Stats,
    props: std::rc::Rc<Props>,
    /// Room shapes the visitor made, by room key, and the ones not yet
    /// written to the library database.
    shapes: HashMap<String, edit::Shape>,
    unsaved: HashSet<String>,
    db: PathBuf,
    /// Something about the rooms the visitor should know (shown on the HUD).
    pub notice: Option<String>,
    /// Lamps switched on now (verify report; under `LAMP_BUDGET`).
    pub lamps_on: usize,
    /// Brightness set on the settings machine: (picture lights, room lamps).
    pub light_levels: (f32, f32),
    /// The open free-standing door of the map hall, if any.
    side: Option<SideDoor>,
    /// The first tree node of the open map door's rooms (all after it are its).
    pub side_first: Option<usize>,
    /// The video playing now (one at a time).
    playing: Option<Playing>,
}

/// A video on its wall: the player, the texture its frames go to, and
/// its sound.
struct Playing {
    media: usize,
    player: crate::video::Player,
    texture: TextureId,
    sound: Option<SoundId>,
}

#[derive(Default, Clone, serde::Serialize)]
pub struct Stats {
    pub small: usize,
    pub large: usize,
    pub full: usize,
    pub failed: usize,
    /// Videos without a poster, and why the first one has none.
    pub no_poster: usize,
    pub no_poster_why: Option<String>,
    pub swaps: usize,
}

impl Palace {
    pub fn new(lib: Library, cache: PathBuf, props: std::rc::Rc<Props>) -> Palace {
        let tree = crate::layout::build(&lib);
        let db = cache.join("index.sqlite");
        let mut notice = None;
        let mut shapes = HashMap::new();
        match crate::index::Index::open(&db).and_then(|ix| ix.rooms()) {
            Ok(rows) => {
                for (key, json) in rows {
                    match edit::Shape::from_json(&json) {
                        Ok(s) => {
                            shapes.insert(key, s);
                        }
                        Err(e) => notice = Some(format!("The shape of room {key} could not be read ({e}): it shows as planned")),
                    }
                }
            }
            Err(e) => notice = Some(format!("Room shapes could not be read: {e}")),
        }
        Palace {
            shapes,
            unsaved: HashSet::new(),
            db,
            notice,
            lamps_on: 0,
            light_levels: (1.0, 1.0),
            side: None,
            side_first: None,
            playing: None,
            props,
            lib,
            tree,
            loader: Loader::new(cache),
            rooms: HashMap::new(),
            current: Tree::ROOT,
            ready: Vec::new(),
            stats: Stats::default(),
        }
    }

    pub fn node(&self, id: usize) -> &Node {
        &self.tree.nodes[id]
    }

    /// The Places wing's hall: the round hall with the floor map.
    pub fn is_map_hall(&self, node: usize) -> bool {
        let n = &self.tree.nodes[node];
        n.wing == Some(crate::layout::Sort::Place) && n.parent == Some(Tree::ROOT)
    }

    /// Open a free-standing door (an obelisk of the map hall) into a
    /// gallery of `items`, made for it: the door stands at `at` (floor,
    /// world) facing `normal`, the gallery is built and the portal linked.
    /// One such door at a time; an earlier one closes. Returns the gallery.
    pub fn open_side(&mut self, world: &mut World, hall: usize, name: String, items: Vec<usize>, at: Vec3, normal: Vec3) -> EngineResult<usize> {
        if !self.close_side(world) {
            // The visitor is behind the open one (cannot happen from the hall).
            return Ok(self.side.as_ref().map_or(hall, |s| s.gallery));
        }
        // The door's rooms go at the end of the tree and are cut off again
        // when it closes. More pictures than one room holds: a hall of their
        // years and months (else one room of thousands: too big to draw).
        let first = self.tree.nodes.len();
        let gallery = first;
        let many = items.len() > crate::layout::MAX_PER_ROOM;
        let own = if many { vec![] } else { items.clone() };
        self.tree.nodes.push(Node { name, wing: Some(crate::layout::Sort::Place), keyed: true, children: vec![], items: own, parent: Some(hall) });
        if many {
            crate::layout::hang_by_month(&mut self.tree, &self.lib, gallery, &items);
        }
        self.side_first = Some(first);
        self.side = Some(SideDoor { hall, gallery, at, normal });
        if let Some(room) = self.rooms.get_mut(&hall) {
            room.doors.push(Door { target: gallery, at, normal, opening: None, veil: None, portal: None });
            let around = room.cell;
            let cell = self.free_cell(around);
            self.raise(world, gallery, cell)?;
            self.link_all(world)?;
            self.relight(world, false)?;
        }
        Ok(gallery)
    }

    /// Close the free-standing door again (its gallery comes down) unless
    /// the visitor stands in that gallery. Returns whether it is closed.
    pub fn close_side(&mut self, world: &mut World) -> bool {
        let Some(s) = self.side.take() else { return true };
        let first = self.side_first.unwrap_or(s.gallery);
        if self.current >= first {
            self.side = Some(s);
            return false;
        }
        let behind: Vec<usize> = self.rooms.keys().copied().filter(|&k| k >= first).collect();
        for k in behind {
            self.take_down(world, k, false);
        }
        if let Some(room) = self.rooms.get_mut(&s.hall) {
            if let Some(k) = room.doors.iter().position(|d| d.target == s.gallery) {
                let d = room.doors.remove(k);
                if let Some(p) = d.portal {
                    let _ = world.destroy_portal(p);
                }
                for e in [d.opening, d.veil].into_iter().flatten() {
                    world.despawn(e);
                }
            }
        }
        self.tree.nodes.truncate(first);
        self.side_first = None;
        true
    }

    /// The doors of a room in plan order: back door first, then children.
    fn targets(&self, node: usize) -> Vec<usize> {
        let n = &self.tree.nodes[node];
        n.parent.into_iter().chain(n.children.iter().copied()).collect()
    }

    /// Build `center` and every room its doors open into; take down the
    /// rest; link the portals between them.
    pub fn ensure_around(&mut self, world: &mut World, center: usize) -> EngineResult<()> {
        self.current = center;
        let mut wanted: Vec<usize> = vec![center];
        wanted.extend(self.targets(center));
        if let Some(s) = &self.side {
            if s.hall == center {
                wanted.push(s.gallery);
            }
        }
        let mut keep: HashSet<usize> = wanted.iter().copied().collect();
        // Behind an obelisk door (in its gallery or the halls past it) the map
        // hall stays standing: built again, it would lose the free-standing
        // door and its obelisks, and the way back led into the dark (Arnd).
        if let (Some(s), Some(first)) = (&self.side, self.side_first) {
            if center >= first {
                keep.insert(s.hall);
            }
        }
        let t0 = std::time::Instant::now();
        let gone: Vec<usize> = self.rooms.keys().copied().filter(|k| !keep.contains(k)).collect();
        for g in gone {
            self.take_down(world, g, false);
        }
        let t_down = t0.elapsed();
        if !self.rooms.contains_key(&center) {
            self.raise(world, center, (0, 0))?;
        }
        let around = self.rooms[&center].cell;
        for &w in &wanted {
            if !self.rooms.contains_key(&w) {
                let cell = self.free_cell(around);
                self.raise(world, w, cell)?;
            }
        }
        let t_raise = t0.elapsed();
        self.link_all(world)?;
        let t_link = t0.elapsed();
        self.relight(world, true)?;
        if timing() {
            let ms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
            eprintln!(
                "TIMING ensure_around: take down {:.1} ms, raise {:.1} ms, link {:.1} ms, relight {:.1} ms",
                ms(t_down),
                ms(t_raise - t_down),
                ms(t_link - t_raise),
                ms(t0.elapsed() - t_link)
            );
        }
        Ok(())
    }

    /// Switch lamps by where the visitor is. The Engine lights at most
    /// `MAX_LAMPS` (256) a frame and drops the least important ones when
    /// there are more, which changes as one moves: lamps popping on and off
    /// all round. So only the current room has its picture lights; the rooms
    /// through its doors keep their fill and, while the total allows, their
    /// sconces.
    pub fn relight(&mut self, world: &mut World, fade: bool) -> EngineResult<()> {
        let current = self.current;
        let levels = self.light_levels;
        let want_of = |r: &Room, sconces: bool| -> usize {
            if r.node == current {
                r.lamp_specs.len()
            } else if sconces {
                r.sconce_count
            } else {
                0
            }
        };
        let total = |sconces: bool, rooms: &HashMap<usize, Room>| -> usize { rooms.values().map(|r| 1 + want_of(r, sconces)).sum() };
        let sconces = total(true, &self.rooms) <= LAMP_BUDGET;
        for r in self.rooms.values_mut() {
            let want = want_of(r, sconces);
            if r.lit.len() == want {
                continue;
            }
            for l in r.lit.drain(..) {
                world.remove_lamp(l);
            }
            r.lit_age = if fade { 0.0 } else { LIGHT_FADE };
            for (i, spec) in r.lamp_specs[..want].iter().enumerate() {
                let mut lamp = *spec;
                lamp.intensity *= if i < r.sconce_count { levels.1 } else { levels.0 };
                // The current room's picture lights fade up (tick_lights).
                if fade && i >= r.sconce_count {
                    lamp.intensity = 0.0;
                }
                r.lit.push(world.add_lamp(lamp)?);
            }
        }
        self.lamps_on = total(sconces, &self.rooms);
        Ok(())
    }

    /// New brightness from the settings machine, shown at once on every lamp that is on.
    pub fn set_light_levels(&mut self, world: &mut World, pictures: f32, rooms: f32) -> EngineResult<()> {
        self.light_levels = (pictures, rooms);
        for r in self.rooms.values() {
            let k = if r.lit_age >= LIGHT_FADE { 1.0 } else { 0.0 };
            for (i, (id, spec)) in r.lit.iter().zip(&r.lamp_specs).enumerate() {
                let mut lamp = *spec;
                lamp.intensity *= if i < r.sconce_count { rooms } else { pictures * k };
                world.set_lamp(*id, lamp)?;
            }
        }
        Ok(())
    }

    /// Fade the current room's lamps up after entering it.
    pub fn tick_lights(&mut self, world: &mut World, dt: f32) -> EngineResult<()> {
        let Some(r) = self.rooms.get_mut(&self.current) else { return Ok(()) };
        if r.lit_age >= LIGHT_FADE {
            return Ok(());
        }
        r.lit_age = (r.lit_age + dt).min(LIGHT_FADE);
        let k = r.lit_age / LIGHT_FADE;
        let k = k * k * (3.0 - 2.0 * k);
        for (id, spec) in r.lit.iter().zip(&r.lamp_specs).skip(r.sconce_count) {
            let mut lamp = *spec;
            lamp.intensity *= k * self.light_levels.0;
            world.set_lamp(*id, lamp)?;
        }
        Ok(())
    }

    fn free_cell(&self, around: (i32, i32)) -> (i32, i32) {
        let used: HashSet<(i32, i32)> = self.rooms.values().map(|r| r.cell).collect();
        for ring in 1i32..20 {
            let mut best = None;
            for dx in -ring..=ring {
                for dz in -ring..=ring {
                    if dx.abs().max(dz.abs()) != ring {
                        continue;
                    }
                    let c = (around.0 + dx, around.1 + dz);
                    if !used.contains(&c) {
                        let d = dx * dx + dz * dz;
                        if best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, c));
                        }
                    }
                }
            }
            if let Some((_, c)) = best {
                return c;
            }
        }
        unreachable!("no free cell within 20 rings (at most 12 rooms exist at once)")
    }

    /// A room's key in the database: the names from the entrance hall down
    /// (leaving out halls that are not `keyed`), so a shape stays with its
    /// room across rescans.
    pub fn room_key(&self, node: usize) -> String {
        let mut names = Vec::new();
        let mut at = Some(node);
        while let Some(n) = at {
            if n == node || self.tree.nodes[n].keyed {
                names.push(self.tree.nodes[n].name.clone());
            }
            at = self.tree.nodes[n].parent;
        }
        names.reverse();
        names.join("/")
    }

    /// The room with this key ([`Self::room_key`]), if the library still
    /// has it. Rooms made on the way (behind map obelisks) are not found:
    /// they exist only for one visit.
    pub fn node_by_key(&self, key: &str) -> Option<usize> {
        let end = self.side_first.unwrap_or(self.tree.nodes.len());
        (0..end).find(|&n| self.room_key(n) == key)
    }

    /// A room made on the way (behind a map obelisk), not kept between starts.
    pub fn is_passing(&self, node: usize) -> bool {
        self.side_first.is_some_and(|f| node >= f)
    }

    fn aspects(&self, node: usize) -> Vec<f32> {
        self.tree.nodes[node].items.iter().map(|&i| self.lib.media[i].aspect()).collect()
    }

    /// The shape a room has now: the visitor's, or the planned one.
    pub fn shape_of(&self, node: usize) -> edit::Shape {
        if let Some(s) = self.shapes.get(&self.room_key(node)) {
            return s.clone();
        }
        match self.rooms.get(&node) {
            Some(r) => edit::Shape::of(&r.plan, r.look.clone()),
            None => edit::Shape::of(&self.planned(node), self.first_look(node)),
        }
    }

    fn planned(&self, node: usize) -> Plan {
        let n = &self.tree.nodes[node];
        if self.is_map_hall(node) {
            return plan::round_hall(n.children.len(), n.parent.is_some());
        }
        let mut plan = plan::plan_room(&Needs { aspects: &self.aspects(node), child_doors: n.children.len(), has_back_door: n.parent.is_some() });
        if node == Tree::ROOT {
            // A cosier hall than the others, as in its reference (refs/hall2).
            plan.height = crate::furnish::HALL_HEIGHT;
        }
        plan
    }

    /// The plan and look a room is built with: the visitor's shape when it
    /// still fits the room's pictures and doors, else the planned room (and
    /// a notice saying so).
    fn plan_for(&mut self, node: usize) -> (Plan, Look) {
        let key = self.room_key(node);
        if let Some(s) = self.shapes.get(&key).cloned() {
            let doors = self.targets(node).len();
            let fitted = if s.doors.len() != doors {
                Err(format!("it had {} doors and now needs {doors}", s.doors.len()))
            } else {
                plan::fit(s.floor.clone(), s.height, s.doors.clone(), &self.aspects(node))
            };
            match fitted {
                Ok(p) => return (p, s.look),
                Err(e) => {
                    self.notice = Some(format!("Room {}: your shape no longer fits ({e}), so it shows as planned", self.tree.nodes[node].name));
                    return (self.planned(node), s.look);
                }
            }
        }
        (self.planned(node), self.first_look(node))
    }

    fn first_look(&self, node: usize) -> Look {
        if node == Tree::ROOT {
            return Look::entrance();
        }
        Look::for_room(&self.room_key(node), self.tree.nodes[node].items.is_empty())
    }

    /// Change the current room's shape or finishes. `Ok(Err(reason))` when
    /// the shape cannot be used (pictures do not fit, the visitor stands
    /// where a wall would go); nothing changes then.
    pub fn reshape(&mut self, world: &mut World, shape: edit::Shape, feet: Vec3) -> EngineResult<Result<(), String>> {
        let node = self.current;
        if let Err(e) = shape.check() {
            return Ok(Err(e));
        }
        let plan = match plan::fit(shape.floor.clone(), shape.height, shape.doors.clone(), &self.aspects(node)) {
            Ok(p) => p,
            Err(e) => return Ok(Err(e)),
        };
        // The entrance hall may grow but never get smaller than built
        // (Arnd): its console, machine and furniture are planned for that.
        if node == Tree::ROOT {
            let built = self.planned(node);
            if let Err(e) = no_smaller_than(&plan, &built) {
                return Ok(Err(e));
            }
        }
        let Some(room) = self.rooms.get(&node) else { return Ok(Err("no room here".into())) };
        let local = room.local(feet);
        if !plan.contains(local) || plan.wall_distance(local) < crate::walker::RADIUS + 0.05 {
            return Ok(Err("you are standing where the wall would go: step back first".into()));
        }
        let cell = room.cell;
        let key = self.room_key(node);
        self.shapes.insert(key.clone(), shape.clone());
        self.unsaved.insert(key);
        let kept = self.take_down(world, node, true);
        self.build(world, node, cell, plan, shape.look, kept)?;
        self.link_all(world)?;
        self.relight(world, false)?;
        Ok(Ok(()))
    }

    /// Write changed room shapes to the library database.
    pub fn save(&mut self) -> Result<(), String> {
        if self.unsaved.is_empty() {
            return Ok(());
        }
        let ix = crate::index::Index::open(&self.db)?;
        ix.batch(|ix| {
            for key in &self.unsaved {
                if let Some(s) = self.shapes.get(key) {
                    ix.put_room(key, &s.to_json())?;
                }
            }
            Ok(())
        })?;
        self.unsaved.clear();
        Ok(())
    }

    pub fn has_unsaved(&self) -> bool {
        !self.unsaved.is_empty()
    }

    /// Build one room on `cell`.
    fn raise(&mut self, world: &mut World, node: usize, cell: (i32, i32)) -> EngineResult<()> {
        let t = std::time::Instant::now();
        let (plan, look) = self.plan_for(node);
        let planned = t.elapsed();
        self.build(world, node, cell, plan, look, HashMap::new())?;
        if timing() {
            eprintln!(
                "TIMING raise {:?}: plan {:.1} ms, build {:.1} ms",
                self.tree.nodes[node].name,
                planned.as_secs_f64() * 1e3,
                (t.elapsed() - planned).as_secs_f64() * 1e3
            );
        }
        Ok(())
    }

    /// Build a room from its plan. Pictures in `kept` (by media) are moved
    /// to their new place with whatever they already show.
    fn build(&mut self, world: &mut World, node: usize, cell: (i32, i32), plan: Plan, look: Look, mut kept: HashMap<usize, Picture>) -> EngineResult<()> {
        let n = self.tree.nodes[node].clone();
        let origin = Vec3::new(cell.0 as f32 * CELL, 0.0, cell.1 as f32 * CELL);
        let style = build::style(&look).map_err(EngineError::InvalidValue)?;
        let lap = std::time::Instant::now();
        let mut meshes = build::room_meshes(&plan, &style, n.parent.is_some())?;
        build::dress(&mut meshes, &look)?;
        let t_meshes = lap.elapsed();
        let at = Place::new(origin.x, origin.y, origin.z);
        let mut entities = Vec::new();
        for (name, m) in [
            ("walls", meshes.walls),
            ("floor", meshes.floor),
            ("ceiling", meshes.ceiling),
            ("stone", meshes.stone),
            ("marble", meshes.marble),
            ("gilt", meshes.gilt),
            ("frames", meshes.frames),
            ("mats", meshes.mats),
            ("wood", meshes.wood),
        ] {
            if m.face_count() > 0 {
                let e = world.place(m, at)?;
                world.set_name(e, name);
                entities.push(e);
            }
        }
        let t_placed = lap.elapsed();
        let targets = self.targets(node);
        let mut doors = Vec::new();
        for (k, d) in plan.doors.iter().enumerate() {
            let (p, nrm) = plan.door_pose(d);
            let target = targets[k];
            let door = Door { target, at: origin + p, normal: nrm, opening: None, veil: None, portal: None };
            // A name plate over every door, in raised gilt letters.
            let label = if Some(target) == n.parent { format!("Back to {}", self.tree.nodes[target].name) } else { self.tree.nodes[target].name.clone() };
            let plate = world.place(build::door_plate(&label)?, build::plate_place(door.at, nrm))?;
            world.set_name(plate, "door plate");
            entities.push(plate);
            doors.push(door);
        }
        // The map hall's open free-standing door (it has no place in the plan).
        if let Some(s) = self.side.as_ref().filter(|s| s.hall == node) {
            doors.push(Door { target: s.gallery, at: s.at, normal: s.normal, opening: None, veil: None, portal: None });
        }
        let t_doors = lap.elapsed();
        let mut pictures = Vec::new();
        for hg in &plan.hung {
            let media = n.items[hg.slot];
            match kept.remove(&media) {
                Some(mut p) => {
                    p.center = origin + hg.center;
                    p.normal = hg.normal;
                    world.set_place(p.entity, pose(p.center, p.normal))?;
                    pictures.push(p);
                }
                None => pictures.push(self.hang_placeholder(world, origin, hg, media)?),
            }
        }
        for p in kept.into_values() {
            self.loader.cancel(p.media);
            world.despawn(p.entity);
        }
        for p in &mut pictures {
            if self.lib.media[p.media].kind == Kind::Video {
                p.button = Some(play_button(world, p)?);
            }
        }
        let (fill, mut lamp_specs, sconces) = light(world, &plan, origin, pictures.is_empty())?;
        entities.extend(sconces);
        // The room's name in gilt letters high on a wall, lit from below.
        let entry = targets.iter().position(|&t| Some(t) == n.parent);
        let mut title_at = None;
        if let Some(spot) = plan.title_spot(entry) {
            let (e, lights, at) = title(world, &plan, origin, &n.name, spot)?;
            entities.push(e);
            lamp_specs.extend(lights);
            title_at = Some(at);
        }
        // The entrance hall is furnished as a scientist's hall (furnish.rs).
        let mut solids = Vec::new();
        let mut machine = None;
        if node == Tree::ROOT {
            let f = crate::furnish::furnish(world, &self.props.hall, &plan, origin)?;
            entities.extend(f.entities);
            lamp_specs.extend(f.lamps);
            solids = f.solids;
            machine = f.machine;
        }
        let sconce_count = lamp_specs.len();
        // A brass picture light over every picture; the real lamps behind
        // them are capped (picture_lamps).
        let mut light_places = Vec::new();
        for p in &pictures {
            let top = p.center + Vec3::Y * (p.h * 0.5 + plan::FRAME + plan::MAT + 0.02);
            let stretch = (p.w * 0.55 / 0.46).clamp(0.8, 1.7);
            light_places.push(pose(top + p.normal * 0.004, p.normal).with_stretch(Vec3::new(stretch, 1.0, 1.0)));
        }
        let boxes: Vec<(Vec3, Vec3, f32, f32)> = pictures.iter().map(|p| (p.center, p.normal, p.w, p.h)).collect();
        lamp_specs.extend(picture_lamps(&boxes));
        if !light_places.is_empty() {
            for part in &self.props.light.parts {
                let e = world.spawn_instanced(part.clone());
                world.set_name(e, "picture light");
                world.set_instances(e, &light_places)?;
                entities.push(e);
            }
        }
        // Benches only where there is something to sit and look at.
        let mut obstacles = if pictures.is_empty() { Vec::new() } else { self.place_benches(world, &plan, origin, &mut entities)? };
        obstacles.extend(solids);
        self.lay_rug(world, &plan, origin, node, &mut entities)?;
        let mut room = Room {
            node,
            cell,
            origin,
            plan,
            look,
            doors,
            pictures,
            entities,
            fill,
            lamp_specs,
            sconce_count,
            lit: Vec::new(),
            lit_age: 0.0,
            title: title_at,
            obstacles,
            machine,
        };
        for d in &mut room.doors {
            d.veil = Some(veil(world, d)?);
        }
        if timing() {
            let ms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
            eprintln!(
                "TIMING   build: meshes {:.1} ms, place {:.1} ms, doors+plates {:.1} ms, rest (pictures, title, lights, benches, rug) {:.1} ms",
                ms(t_meshes),
                ms(t_placed - t_meshes),
                ms(t_doors - t_placed),
                ms(lap.elapsed() - t_doors)
            );
        }
        self.rooms.insert(node, room);
        Ok(())
    }

    /// Benches down the middle of a room big enough to sit in.
    fn place_benches(&self, world: &mut World, plan: &Plan, origin: Vec3, entities: &mut Vec<EntityId>) -> EngineResult<Vec<(Vec2, Vec2)>> {
        let (lo, hi) = bounds(plan);
        let size = hi - lo;
        let mut segs = Vec::new();
        if size.min_element() < 6.0 {
            return Ok(segs);
        }
        let c = (lo + hi) * 0.5;
        let along_x = size.x >= size.y;
        let long = size.max_element();
        let count = ((long - 4.0) / 8.0).floor().clamp(1.0, 4.0) as usize;
        let mut places = Vec::new();
        for k in 0..count {
            let t = (k as f32 + 0.5) / count as f32 - 0.5;
            let off = t * (long - 6.0).max(0.0);
            let local = if along_x { Vec2::new(c.x + off, c.y) } else { Vec2::new(c.x, c.y + off) };
            // A shaped room may not be a rectangle: only where it stands clear.
            if !plan.contains(local) || plan.wall_distance(local) < 2.0 {
                continue;
            }
            let at = origin + Vec3::new(local.x, 0.0, local.y);
            // The bench's length runs along the room.
            let yaw = if along_x { 0.0 } else { 90.0 };
            places.push(Place::new(at.x, 0.0, at.z).with_yaw_deg(yaw));
            let (hx, hz) = if along_x { (0.8, 0.3) } else { (0.3, 0.8) };
            let p = Vec2::new(at.x, at.z);
            let corners = [p + Vec2::new(-hx, -hz), p + Vec2::new(hx, -hz), p + Vec2::new(hx, hz), p + Vec2::new(-hx, hz)];
            for i in 0..4 {
                segs.push((corners[i], corners[(i + 1) % 4]));
            }
        }
        for part in &self.props.bench.parts {
            let e = world.spawn_instanced(part.clone());
            world.set_name(e, "bench");
            world.set_instances(e, &places)?;
            entities.push(e);
        }
        Ok(segs)
    }

    /// A rug down the middle of the room: a runner under the benches in a
    /// gallery, a big carpet in a hall. Only where it lies clear of walls.
    fn lay_rug(&self, world: &mut World, plan: &Plan, origin: Vec3, node: usize, entities: &mut Vec<EntityId>) -> EngineResult<()> {
        if self.is_map_hall(node) {
            return Ok(()); // the map is the floor there
        }
        let (lo, hi) = bounds(plan);
        let size = hi - lo;
        let c = (lo + hi) * 0.5;
        let hall = self.tree.nodes[node].items.is_empty();
        let along_x = size.x >= size.y;
        let key = self.room_key(node);
        let pick = if hall { 0 } else { key.bytes().map(|b| b as usize).sum::<usize>() % self.props.rugs.len() };
        let map = &self.props.rugs[pick];
        let aspect = map.width as f32 / map.height as f32;
        for (off, len, wid) in rug_layout(size.max_element(), size.min_element(), hall, aspect) {
            let at = if along_x { c + Vec2::new(off, 0.0) } else { c + Vec2::new(0.0, off) };
            let (hx, hz) = if along_x { (len * 0.5, wid * 0.5) } else { (wid * 0.5, len * 0.5) };
            let corners = [at + Vec2::new(-hx, -hz), at + Vec2::new(hx, -hz), at + Vec2::new(hx, hz), at + Vec2::new(-hx, hz)];
            if corners.iter().any(|&p| !plan.contains(p) || plan.wall_distance(p) < 0.6) {
                continue;
            }
            self.one_rug(world, origin, at, corners, along_x, len, wid, map.clone(), entities)?;
        }
        Ok(())
    }

    /// One carpet: the picture on a quad, a slim band of wool round it.
    #[allow(clippy::too_many_arguments)]
    fn one_rug(
        &self,
        world: &mut World,
        origin: Vec3,
        c: Vec2,
        corners: [Vec2; 4],
        along_x: bool,
        len: f32,
        wid: f32,
        map: engine::mesh::AlbedoMap,
        entities: &mut Vec<EntityId>,
    ) -> EngineResult<()> {
        let mut m = Mesh::new();
        // The texture runs along the rug's length, at its own proportions.
        let uv = |p: Vec2| {
            let l = p - c;
            if along_x {
                [l.x / len + 0.5, l.y / wid + 0.5]
            } else {
                [l.y / len + 0.5, 1.0 - (l.x / wid + 0.5)]
            }
        };
        let ids: Vec<PointId> = corners
            .iter()
            .map(|&p| {
                let id = m.add_point((p.x, 0.012, p.y))?;
                m.set_point_normal(id, Vec3::Y)?;
                m.set_point_color(id, rgb(255, 255, 255))?;
                m.set_point_uv(id, uv(p))?;
                Ok(id)
            })
            .collect::<EngineResult<_>>()?;
        m.add_quad(ids[3], ids[2], ids[1], ids[0])?;
        m.set_albedo_map(map)?;
        m.set_surface_material(SurfaceMaterial { roughness: 0.97, ..SurfaceMaterial::default() });
        let rug = world.place(m, Place::new(origin.x, origin.y, origin.z))?;
        world.set_name(rug, "rug");
        entities.push(rug);
        // Its edge: round the rug, not under it (a face under the rug would
        // fight with it).
        let mut edge = Mesh::new();
        let (d1, d2) = (corners[1] - corners[0], corners[3] - corners[0]);
        let (u, v) = (Vec3::new(d1.x, 0.0, d1.y).normalize(), Vec3::new(d2.x, 0.0, d2.y).normalize());
        let (hu, hv, band) = (d1.length() * 0.5, d2.length() * 0.5, 0.03);
        let mid = Vec3::new(c.x, 0.0105, c.y);
        for side in [-1.0f32, 1.0] {
            build::push_box(&mut edge, mid + u * side * (hu + band * 0.5), u, Vec3::Y, v, Vec3::new(band * 0.5, 0.0075, hv + band), rgb(60, 30, 26))?;
            build::push_box(&mut edge, mid + v * side * (hv + band * 0.5), u, Vec3::Y, v, Vec3::new(hu, 0.0075, band * 0.5), rgb(60, 30, 26))?;
        }
        edge.set_surface_material(SurfaceMaterial { roughness: 0.95, ..SurfaceMaterial::default() });
        let edge = world.place(edge, Place::new(origin.x, origin.y, origin.z))?;
        world.set_name(edge, "rug edge");
        entities.push(edge);
        Ok(())
    }

    fn hang_placeholder(&self, world: &mut World, origin: Vec3, hg: &Hung, media: usize) -> EngineResult<Picture> {
        let m = &self.lib.media[media];
        let color = if m.kind == Kind::Video { rgb(24, 22, 26) } else { rgb(196, 190, 178) };
        let center = origin + hg.center;
        let entity = world.place(build::picture_quad(hg.w, hg.h, color)?, pose(center, hg.normal))?;
        world.set_name(entity, "picture");
        Ok(Picture { media, center, normal: hg.normal, w: hg.w, h: hg.h, entity, shown: None, asked: None, failed: None, button: None })
    }

    /// Take a room down. With `keep_pictures` its pictures stay in the world
    /// (returned by media) to be moved into the rebuilt room.
    fn take_down(&mut self, world: &mut World, node: usize, keep_pictures: bool) -> HashMap<usize, Picture> {
        let mut kept = HashMap::new();
        if self.playing.as_ref().is_some_and(|pl| self.rooms.get(&node).is_some_and(|r| r.pictures.iter().any(|p| p.media == pl.media))) {
            self.stop_video(world);
        }
        let Some(mut room) = self.rooms.remove(&node) else { return kept };
        for p in &mut room.pictures {
            if let Some(b) = p.button.take() {
                world.despawn(b);
            }
        }
        for d in &room.doors {
            if let Some(p) = d.portal {
                // The other side's opening is cleared below in `link_all`.
                let _ = world.destroy_portal(p);
            }
            for e in [d.opening, d.veil].into_iter().flatten() {
                world.despawn(e);
            }
        }
        if keep_pictures {
            for p in room.pictures.drain(..) {
                kept.insert(p.media, p);
            }
        }
        for p in &room.pictures {
            self.loader.cancel(p.media);
            world.despawn(p.entity);
        }
        for e in room.entities {
            world.despawn(e);
        }
        world.remove_lamp(room.fill);
        for l in room.lit {
            world.remove_lamp(l);
        }
        // Doors elsewhere that led here close again.
        for r in self.rooms.values_mut() {
            for d in &mut r.doors {
                if d.target == node {
                    d.portal = None;
                    if let Some(o) = d.opening.take() {
                        world.despawn(o);
                    }
                }
            }
        }
        self.ready.retain(|done| !room.pictures.iter().any(|p| p.media == done.key));
        kept
    }

    /// Open every door whose far room exists; veil the others.
    fn link_all(&mut self, world: &mut World) -> EngineResult<()> {
        let ids: Vec<usize> = self.rooms.keys().copied().collect();
        for &a in &ids {
            for k in 0..self.rooms[&a].doors.len() {
                let (target, open) = {
                    let d = &self.rooms[&a].doors[k];
                    (d.target, d.portal.is_some())
                };
                if open || !self.rooms.contains_key(&target) {
                    if !open {
                        let d = &mut self.rooms.get_mut(&a).expect("room").doors[k];
                        if d.veil.is_none() {
                            d.veil = Some(veil(world, d)?);
                        }
                    }
                    continue;
                }
                // The far room's door back to `a`.
                let Some(kb) = self.rooms[&target].doors.iter().position(|d| d.target == a) else { continue };
                let oa = opening(world, &self.rooms[&a].doors[k])?;
                let ob = opening(world, &self.rooms[&target].doors[kb])?;
                let portal = world.create_portal(oa, ob, PortalSettings::TELEPORTING)?;
                for (room, door, op) in [(a, k, oa), (target, kb, ob)] {
                    let d = &mut self.rooms.get_mut(&room).expect("room").doors[door];
                    if let Some(v) = d.veil.take() {
                        world.despawn(v);
                    }
                    if let Some(o) = d.opening.replace(op) {
                        world.despawn(o);
                    }
                    d.portal = Some(portal);
                }
            }
        }
        Ok(())
    }

    /// Take every room down (before building a changed library).
    pub fn clear(&mut self, world: &mut World) {
        let all: Vec<usize> = self.rooms.keys().copied().collect();
        for n in all {
            self.take_down(world, n, false);
        }
    }

    /// A picture of the current room by index.
    pub fn current_picture(&self, i: Option<usize>) -> Option<&Picture> {
        self.rooms.get(&self.current)?.pictures.get(i?)
    }

    /// The room a point is in, if any.
    pub fn room_at(&self, p: Vec3) -> Option<usize> {
        self.rooms.values().find(|r| r.contains(p)).map(|r| r.node)
    }

    /// Ask for the texture each picture needs from where the eye is, and put
    /// finished ones on the walls (a few a frame).
    pub fn update_pictures(&mut self, world: &mut World, eye: Vec3, focal_px: f32, sync: bool) -> EngineResult<()> {
        // PALACE_BLANK=1 leaves every picture a plain panel: for screenshots
        // that leave the machine (reference repaints), so no one's photos do.
        if engine::env::flag("PALACE_BLANK", false) {
            return Ok(());
        }
        // What each picture should show.
        let mut wants: Vec<(usize, usize, Tier, f32)> = Vec::new(); // room, index, tier, priority
        let mut full_candidates: Vec<(f32, usize, usize)> = Vec::new();
        let playing = self.playing();
        for (&node, room) in &self.rooms {
            let here = node == self.current;
            for (i, p) in room.pictures.iter().enumerate() {
                if p.failed.is_some() || playing == Some(p.media) {
                    continue;
                }
                // A video shows its poster (poster.rs), never more than Large.
                let video = self.lib.media[p.media].kind == Kind::Video;
                let to = eye - p.center;
                let dist = to.length().max(0.05);
                let facing = to.dot(p.normal) > 0.0;
                let px = p.h * focal_px / dist;
                let tier = if !here || !facing || px < 170.0 { Tier::Small } else { Tier::Large };
                // Full size once it fills most of the screen's height (a
                // close look fills 86% of it: at 720 lines that is 619 px).
                if here && !video && facing && px > 650f32.min(focal_px * 0.9) {
                    full_candidates.push((dist, node, i));
                }
                let priority = if here { dist } else { 1000.0 + dist };
                wants.push((node, i, tier, priority));
            }
        }
        full_candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let full: HashSet<(usize, usize)> = full_candidates.iter().take(MAX_FULL).map(|c| (c.1, c.2)).collect();
        for (node, i, mut tier, priority) in wants {
            if full.contains(&(node, i)) {
                tier = Tier::Full;
            }
            let p = &mut self.rooms.get_mut(&node).expect("room").pictures[i];
            // Never show less than Small; go down from Full when it is no
            // longer needed, keep Large once loaded (it is cheap).
            let target = match (p.shown, tier) {
                (Some(Tier::Large), Tier::Small) => Tier::Large,
                _ => tier,
            };
            if p.shown == Some(target) || p.asked == Some(target) {
                continue;
            }
            // Show something small first, quickly, before the big one.
            let ask = if p.shown.is_none() && target != Tier::Small && p.asked.is_none() { Tier::Small } else { target };
            if p.asked == Some(ask) {
                continue;
            }
            let m = &self.lib.media[p.media];
            self.loader.request(Request {
                key: p.media,
                tier: ask,
                priority: if ask == Tier::Small { priority * 0.25 } else { priority },
                path: self.lib.path(m),
                rel: m.rel.clone(),
                kind: m.kind,
                bytes: m.bytes,
                time: m.time,
            });
            p.asked = Some(ask);
        }
        if sync {
            self.loader.wait_idle();
        }
        self.ready.extend(self.loader.take_done());
        // Nearest first; at most a few swaps a frame (all of them when sync).
        let budget = if sync { u64::MAX } else { SWAP_PIXELS_PER_FRAME };
        let mut swaps = 0;
        let mut pixels: u64 = 0;
        let mut keep = Vec::new();
        let ready = std::mem::take(&mut self.ready);
        for done in ready {
            let size = done.result.as_ref().map_or(0, |im| im.width() as u64 * im.height() as u64);
            if swaps > 0 && pixels + size > budget {
                keep.push(done);
                continue;
            }
            // A playing video keeps its frames; its poster comes back later.
            if playing == Some(done.key) {
                continue;
            }
            let Some((node, i)) = self.find_picture(done.key) else { continue };
            let glow = picture_glow(self.rooms[&node].pictures.len());
            let p = &mut self.rooms.get_mut(&node).expect("room").pictures[i];
            if p.asked == Some(done.tier) {
                p.asked = None;
            }
            match done.result {
                Ok(im) => {
                    let (w, h) = im.dimensions();
                    let mut mesh = build::picture_quad(p.w, p.h, rgb(255, 255, 255))?;
                    mesh.set_albedo_rgba(w, h, im.into_raw())?;
                    mesh.set_surface_material(SurfaceMaterial { roughness: 0.55, emission: glow, ..SurfaceMaterial::default() });
                    let e = world.place(mesh, pose(p.center, p.normal))?;
                    world.despawn(p.entity);
                    p.entity = e;
                    p.shown = Some(done.tier);
                    swaps += 1;
                    pixels += w as u64 * h as u64;
                }
                Err(err) if self.lib.media[p.media].kind == Kind::Video => {
                    // No poster: the dark screen and its play mark stay,
                    // and the HUD counts it (never silent).
                    p.failed = Some(err);
                }
                Err(err) => {
                    // Visible, never silent: a dark red frame that says why,
                    // the reason on the frame itself, read from close by.
                    let e = world.place(build::picture_quad(p.w, p.h, rgb(90, 24, 24))?, pose(p.center, p.normal))?;
                    world.set_label(e, Label::new(format!("Cannot show: {err}")).size(12.0).color(rgb(255, 200, 200)).above(0.0).max_distance(6.0))?;
                    world.despawn(p.entity);
                    p.entity = e;
                    p.failed = Some(err);
                }
            }
        }
        self.ready = keep;
        self.stats = Stats { swaps: self.stats.swaps + swaps, ..self.count() };
        Ok(())
    }

    /// Play the video at `i` in the current room; on the one playing, a
    /// click pauses it or goes on.
    pub fn toggle_video(&mut self, world: &mut World, i: usize) -> EngineResult<()> {
        let Some(media) = self.rooms.get(&self.current).and_then(|r| r.pictures.get(i)).map(|p| p.media) else { return Ok(()) };
        if self.lib.media[media].kind != Kind::Video {
            return Ok(());
        }
        if let Some(pl) = self.playing.as_mut().filter(|pl| pl.media == media) {
            let pause = !pl.player.paused();
            pl.player.set_paused(pause);
            // The button shows while it is paused.
            let p = &mut self.rooms.get_mut(&self.current).expect("current room").pictures[i];
            match (pause, p.button.take()) {
                (true, None) => p.button = Some(play_button(world, p)?),
                (true, b) => p.button = b,
                (false, Some(b)) => world.despawn(b),
                (false, None) => {}
            }
            return Ok(());
        }
        self.stop_video(world);
        let m = &self.lib.media[media];
        let path = self.lib.path(m);
        let turn = crate::mov::read(&path).map(|v| v.turn).unwrap_or(0);
        let (player, sound) = match crate::video::Player::open(&path, turn) {
            Ok(x) => x,
            Err(e) => {
                // Never silent: the HUD says why.
                self.notice = Some(format!("{} cannot play: {e}", m.name()));
                return Ok(());
            }
        };
        let texture = world.create_texture_rgba(player.width, player.height, [0u8, 0, 0, 255].repeat((player.width * player.height) as usize))?;
        let p = &mut self.rooms.get_mut(&self.current).expect("current room").pictures[i];
        // A white screen, so the frames show in their own colours.
        let mut screen = build::picture_quad(p.w, p.h, rgb(255, 255, 255))?;
        screen.set_surface_material(SurfaceMaterial { roughness: 0.4, ..SurfaceMaterial::default() });
        let e = world.place(screen, pose(p.center, p.normal))?;
        world.set_name(e, "video");
        world.set_entity_texture(e, texture)?;
        world.despawn(p.entity);
        p.entity = e;
        if let Some(b) = p.button.take() {
            world.despawn(b);
        }
        let sound = sound.map(|s| world.play_live(s, PlaySound::following(e)));
        self.playing = Some(Playing { media, player, texture, sound });
        Ok(())
    }

    /// The video playing (media index), if one is.
    pub fn playing(&self) -> Option<usize> {
        self.playing.as_ref().map(|pl| pl.media)
    }

    /// Next frame of the playing video; at its end it stops.
    pub fn tick_video(&mut self, world: &mut World, dt: f32) -> EngineResult<()> {
        let Some(pl) = self.playing.as_mut() else { return Ok(()) };
        if let Some(rgba) = pl.player.tick(dt) {
            world.update_texture_rgba(pl.texture, rgba)?;
        }
        if pl.player.ended() {
            if let Some(e) = pl.player.error.clone() {
                self.notice = Some(format!("The video stopped: {e}"));
            }
            self.stop_video(world);
        }
        Ok(())
    }

    /// Stop the playing video; its poster and play button come back.
    pub fn stop_video(&mut self, world: &mut World) {
        let Some(pl) = self.playing.take() else { return };
        if let Some(s) = pl.sound {
            world.stop_sound(s, 0.15);
        }
        let _ = world.remove_texture(pl.texture);
        let Some((node, i)) = self.find_picture(pl.media) else { return };
        let p = &mut self.rooms.get_mut(&node).expect("room").pictures[i];
        if let Ok(e) = build::picture_quad(p.w, p.h, rgb(24, 22, 26)).and_then(|m| world.place(m, pose(p.center, p.normal))) {
            world.set_name(e, "picture");
            world.despawn(p.entity);
            p.entity = e;
        }
        p.shown = None;
        p.asked = None;
        if p.button.is_none() {
            p.button = play_button(world, p).ok();
        }
    }

    fn find_picture(&self, media: usize) -> Option<(usize, usize)> {
        self.rooms.iter().find_map(|(&n, r)| r.pictures.iter().position(|p| p.media == media).map(|i| (n, i)))
    }

    fn count(&self) -> Stats {
        let mut s = Stats::default();
        for r in self.rooms.values() {
            for p in &r.pictures {
                match p.shown {
                    Some(Tier::Small) => s.small += 1,
                    Some(Tier::Large) => s.large += 1,
                    Some(Tier::Full) => s.full += 1,
                    None => {}
                }
                match &p.failed {
                    Some(why) if self.lib.media[p.media].kind == Kind::Video => {
                        s.no_poster += 1;
                        s.no_poster_why.get_or_insert_with(|| why.clone());
                    }
                    Some(_) => s.failed += 1,
                    None => {}
                }
            }
        }
        s
    }

    /// The picture under a ray in the current room: (index, distance).
    pub fn pick(&self, origin: Vec3, dir: Vec3) -> Option<usize> {
        let room = self.rooms.get(&self.current)?;
        let mut best: Option<(f32, usize)> = None;
        for (i, p) in room.pictures.iter().enumerate() {
            let denom = dir.dot(p.normal);
            if denom >= -1e-4 {
                continue;
            }
            let t = (p.center - origin).dot(p.normal) / denom;
            if t <= 0.0 {
                continue;
            }
            let hit = origin + dir * t - p.center;
            let side = Vec3::Y.cross(p.normal);
            if hit.dot(side).abs() <= p.w * 0.5 && hit.y.abs() <= p.h * 0.5 && best.is_none_or(|(bt, _)| t < bt) {
                best = Some((t, i));
            }
        }
        best.map(|b| b.1)
    }

    /// Wall segments the visitor cannot pass, in world (x, z): every solid
    /// wall piece, and doors that do not open yet.
    pub fn walls(&self) -> Vec<(Vec2, Vec2)> {
        let Some(room) = self.rooms.get(&self.current) else { return vec![] };
        let o = Vec2::new(room.origin.x, room.origin.z);
        let mut segs = Vec::new();
        for e in 0..room.plan.floor.len() {
            let (a, _) = room.plan.edge(e);
            let (d, _) = room.plan.edge_frame(e);
            for (s0, s1) in room.plan.solid_runs(e) {
                segs.push((o + a + d * s0, o + a + d * s1));
            }
        }
        segs.extend(room.obstacles.iter().copied());
        for d in &room.doors {
            if d.portal.is_none() {
                let side = Vec3::Y.cross(d.normal) * (DOOR_W * 0.5);
                segs.push((Vec2::new(d.at.x - side.x, d.at.z - side.z), Vec2::new(d.at.x + side.x, d.at.z + side.z)));
            }
        }
        segs
    }
}

pub fn yaw_of(n: Vec3) -> f32 {
    n.x.atan2(n.z).to_degrees()
}

/// A video's play button, on its screen.
fn play_button(world: &mut World, p: &Picture) -> EngineResult<EntityId> {
    let r = (p.w.min(p.h) * 0.14).clamp(0.05, 0.16);
    let e = world.place(build::play_button(r)?, pose(p.center, p.normal))?;
    world.set_name(e, "play button");
    Ok(e)
}

fn pose(center: Vec3, normal: Vec3) -> Place {
    Place::new(center.x, center.y, center.z).with_yaw_deg(yaw_of(normal))
}

/// The portal surface in a door, facing into its own room.
fn opening(world: &mut World, d: &Door) -> EngineResult<EntityId> {
    let c = d.at + Vec3::Y * (DOOR_H * 0.5);
    let e = world.place(Mesh::opening(DOOR_W, DOOR_H)?, Place::new(c.x, c.y, c.z).with_yaw_deg(yaw_of(d.normal)))?;
    world.set_name(e, "portal");
    Ok(e)
}

/// A dark curtain in a door whose room is not built (it opens once the
/// visitor stands in a room next to it).
fn veil(world: &mut World, d: &Door) -> EngineResult<EntityId> {
    let c = d.at + Vec3::Y * (DOOR_H * 0.5) - d.normal * 0.05;
    let mut m = build::picture_quad(DOOR_W, DOOR_H, rgb(30, 22, 30))?;
    m.set_surface_material(SurfaceMaterial { roughness: 0.95, ..SurfaceMaterial::default() });
    let e = world.place(m, Place::new(c.x, c.y, c.z).with_yaw_deg(yaw_of(d.normal)))?;
    world.set_name(e, "veil");
    Ok(e)
}

/// A dim fill from the ceiling, and brass wall sconces: a pair flanking
/// every door, and in halls (no pictures to carry their own lights) more
/// along the walls between doors. Returns the lamps and the sconce meshes.
fn light(world: &mut World, plan: &Plan, origin: Vec3, hall: bool) -> EngineResult<(LampId, Vec<Lamp>, Vec<EntityId>)> {
    let (lo, hi) = bounds(plan);
    let c = (lo + hi) * 0.5;
    let size = (hi - lo).length();
    let fill = if hall { 1.2 } else { 2.2 };
    let fill = world.add_lamp(Lamp::point(origin + Vec3::new(c.x, plan.height - 0.8, c.y), rgb(255, 222, 180), fill, size))?;
    let mut lamps = Vec::new();
    let spots = plan.sconce_spots(hall);
    let height = plan.sconce_height();
    let mut places = Vec::new();
    for (wall, n) in spots {
        let p = origin + Vec3::new(wall.x, height, wall.y);
        let nrm = Vec3::new(n.x, 0.0, n.y);
        places.push(pose(p, nrm));
        let bulb = p + nrm * 0.24 + Vec3::Y * 0.2;
        lamps.push(Lamp::point(bulb, rgb(255, 212, 166), 1.4, 7.5));
    }
    let mut entities = Vec::new();
    if !places.is_empty() {
        let (brass, glow) = build::sconce()?;
        for m in [brass, glow] {
            let e = world.spawn_instanced(m);
            world.set_name(e, "sconce");
            world.set_instances(e, &places)?;
            entities.push(e);
        }
    }
    Ok((fill, lamps, entities))
}

/// The room's name as raised gilt capitals at `spot`, between two gilt
/// rules with diamond studs at their ends, and the two lamps that graze it
/// from below. Returns the entity, the lamps, and the middle of the
/// lettering with the wall's normal.
fn title(world: &mut World, plan: &Plan, origin: Vec3, name: &str, spot: plan::TitleSpot) -> EngineResult<(EntityId, Vec<Lamp>, (Vec3, Vec3))> {
    let (m, cap, w, gap) = build::title_mesh(name, &spot)?;
    let (a, _) = plan.edge(spot.edge);
    let (d, n) = plan.edge_frame(spot.edge);
    let wall = a + d * spot.at;
    let (d3, nrm) = (Vec3::new(d.x, 0.0, d.y), Vec3::new(n.x, 0.0, n.y));
    // 5 mm into the wall: the letters' backs never lie on its face.
    let at = origin + Vec3::new(wall.x, spot.base, wall.y) - nrm * 0.005;
    let e = world.place(m, pose(at, nrm))?;
    world.set_name(e, "room title");
    let mid = at + Vec3::Y * (cap * 0.5);
    let lamps = [-1.0f32, 1.0]
        .iter()
        .map(|side| {
            let along = d3 * side * w * 0.28;
            let from = mid + along + nrm * 1.0 - Vec3::Y * (cap * 0.5 + gap + 0.35);
            let to = mid + along + Vec3::Y * (cap * 0.25);
            Lamp::spot(from, (to - from).normalize(), 120.0, rgb(255, 218, 168), 1.3, cap + 3.0)
        })
        .collect();
    Ok((e, lamps, (mid, nrm)))
}

/// Carpets for a room `long` x `short` metres: (offset along the long side
/// from the middle, length, width). Each keeps its picture's proportions
/// (`aspect`, length over width) so the pattern is never stretched; a long
/// gallery gets a row of them, a hall one big carpet.
pub fn rug_layout(long: f32, short: f32, hall: bool, aspect: f32) -> Vec<(f32, f32, f32)> {
    if short < 5.0 {
        return Vec::new();
    }
    let room_for = if hall { long * 0.7 } else { long - 3.0 };
    let mut wid = (short * if hall { 0.62 } else { 0.58 }).min(7.0);
    let mut len = wid * aspect;
    if len > room_for {
        len = room_for;
        wid = len / aspect;
    }
    let gap = 1.0;
    let n = if hall { 1 } else { (((room_for + gap) / (len + gap)).floor() as usize).max(1) };
    let step = len + gap;
    (0..n).map(|i| ((i as f32 - (n - 1) as f32 * 0.5) * step, len, wid)).collect()
}

fn bounds(plan: &Plan) -> (Vec2, Vec2) {
    plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

/// PALACE_TIMING=1: print how long building rooms takes.
fn timing() -> bool {
    engine::env::flag("PALACE_TIMING", false)
}

/// Most real picture lamps in one room (Arnd: "why not just limit the
/// number of lights? We do not need that many. At least not that many real
/// ones."). A gallery of 160 pictures had 179 lamps, and their light
/// bouncing off floor and ceiling shimmered.
pub const MAX_PICTURE_LAMPS: usize = 24;

/// Self-light of the pictures in rooms past [`MAX_PICTURE_LAMPS`] (Arnd:
/// "Give big rooms that have that light problem an ambient light so that
/// pictures are bright enough."). The Engine adds `3 x emission x` the
/// picture's own colour, an even light no shared cone can miss; it stays
/// out of the bounce light, so it cannot shimmer.
pub const BIG_ROOM_GLOW: f32 = 0.1;

/// The self-light for pictures in a room holding `count` of them.
pub fn picture_glow(count: usize) -> f32 {
    if count > MAX_PICTURE_LAMPS {
        BIG_ROOM_GLOW
    } else {
        0.0
    }
}

/// The real lamps for pictures given as (centre, wall normal, width,
/// height): one warm cone per picture while there are at most
/// [`MAX_PICTURE_LAMPS`]; otherwise neighbouring pictures on a wall (both
/// rows) share a wider cone from farther out, as few groups as it takes.
pub fn picture_lamps(pictures: &[(Vec3, Vec3, f32, f32)]) -> Vec<Lamp> {
    use engine::glam::Vec2;
    let color = rgb(255, 206, 150);
    // One picture: the cone starts a little out from the hood, so it spreads
    // over the whole picture rather than burning a spot at its top edge.
    let single = |c: Vec3, n: Vec3, h: f32| -> (Vec3, Vec3) {
        let top = c + Vec3::Y * (h * 0.5 + plan::FRAME + plan::MAT + 0.02);
        (top + n * 0.32 + Vec3::Y * 0.12, c - Vec3::Y * (h * 0.2))
    };
    let groups = picture_groups(pictures, MAX_PICTURE_LAMPS);
    let mut out = Vec::new();
    for g in groups {
        let (c0, n, _, h0) = pictures[g[0]];
        if g.len() == 1 {
            let (at, aim) = single(c0, n, h0);
            out.push(Lamp::spot(at, (aim - at).normalize(), 72.0, color, 1.3, h0 + 1.8));
            continue;
        }
        let along = Vec3::Y.cross(n).normalize_or_zero();
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for &i in &g {
            let (c, _, w, h) = pictures[i];
            let u = c.dot(along);
            lo = lo.min(Vec2::new(u - w * 0.5, c.y - h * 0.5));
            hi = hi.max(Vec2::new(u + w * 0.5, c.y + h * 0.5));
        }
        let tallest = g.iter().copied().max_by(|&a, &b| pictures[a].3.total_cmp(&pictures[b].3)).unwrap_or(g[0]);
        let mid = (lo + hi) * 0.5;
        let half = (hi - lo) * 0.5;
        // The middle of the group on the wall plane.
        let c = c0 + along * (mid.x - c0.dot(along)) + Vec3::Y * (mid.y - c0.y);
        let reach = half.x.max(half.y);
        let d = (reach / 35f32.to_radians().tan()).clamp(0.6, 6.0);
        let at = c + n * d + Vec3::Y * (half.y * 0.3);
        let aim = c - Vec3::Y * (half.y * 0.2);
        let angle = (2.0_f32 * (reach * 1.15 / d).atan()).to_degrees().clamp(50.0, 120.0);
        // As bright on the pictures as a cone of their own (lamp light falls
        // off as 1 / (d^2 + 0.25)).
        let (ref_at, _) = single(pictures[tallest].0, n, pictures[tallest].3);
        let near = (ref_at - pictures[tallest].0).length_squared() + 0.25;
        let far = (at - c).length_squared() + 0.25;
        // A little under that: a wide cone throws much more light into the
        // room than a picture-sized one, and the bounce is what shimmered.
        let intensity = 1.3 * 0.7 * (far / near).min(12.0);
        out.push(Lamp::spot(at, (aim - at).normalize(), angle, color, intensity, d + reach + 2.0));
    }
    out
}

/// Pictures grouped for shared lamps: per wall, neighbours along it, the
/// groups no wider than needed to make at most `max` of them.
fn picture_groups(pictures: &[(Vec3, Vec3, f32, f32)], max: usize) -> Vec<Vec<usize>> {
    // Walls: same facing, same plane.
    let mut walls: Vec<(Vec3, f32, Vec<usize>)> = Vec::new();
    for (i, &(c, n, _, _)) in pictures.iter().enumerate() {
        let plane = c.dot(n);
        match walls.iter_mut().find(|(wn, wp, _)| wn.dot(n) > 0.99 && (wp - plane).abs() < 0.2) {
            Some(w) => w.2.push(i),
            None => walls.push((n, plane, vec![i])),
        }
    }
    for (n, _, list) in &mut walls {
        let along = Vec3::Y.cross(*n).normalize_or_zero();
        list.sort_by(|&a, &b| pictures[a].0.dot(along).total_cmp(&pictures[b].0.dot(along)));
    }
    let mut width = 0.0f32;
    loop {
        let mut groups = Vec::new();
        for (n, _, list) in &walls {
            let along = Vec3::Y.cross(*n).normalize_or_zero();
            let mut cur: Vec<usize> = Vec::new();
            let mut left = 0.0;
            for &i in list {
                let (c, _, w, _) = pictures[i];
                let u = c.dot(along);
                if !cur.is_empty() && u + w * 0.5 - left > width {
                    groups.push(std::mem::take(&mut cur));
                }
                if cur.is_empty() {
                    left = u - w * 0.5;
                }
                cur.push(i);
            }
            if !cur.is_empty() {
                groups.push(cur);
            }
        }
        if groups.len() <= max || width > 200.0 {
            return groups;
        }
        width = if width == 0.0 { 2.0 } else { width * 1.25 };
    }
}

#[cfg(test)]
mod rug_tests {
    use super::{picture_lamps, rug_layout, MAX_PICTURE_LAMPS};
    use engine::prelude::Vec3;

    #[test]
    fn rugs_keep_their_proportions_and_fill_the_room() {
        for (long, short, hall) in [(30.0f32, 10.0f32, false), (16.0, 11.0, false), (18.0, 14.0, true), (60.0, 24.0, false)] {
            let rugs = rug_layout(long, short, hall, 16.0 / 9.0);
            assert!(!rugs.is_empty());
            for (off, len, wid) in &rugs {
                assert!((len / wid - 16.0 / 9.0).abs() < 1e-3, "stretched");
                assert!(off.abs() + len * 0.5 <= long * 0.5, "past the end of the room");
                assert!(*wid >= short.min(12.0) * 0.4, "slim: {wid} m in a room {short} m wide");
            }
        }
        assert!(rug_layout(30.0, 4.0, false, 1.8).is_empty());
    }
    #[test]
    fn a_big_room_gets_a_capped_number_of_real_lamps() {
        // Two rows of 40 pictures on each long wall of a 60 m gallery.
        let mut pics = Vec::new();
        for (n, z) in [(Vec3::Z, -8.0f32), (Vec3::NEG_Z, 8.0)] {
            for row in [1.6f32, 3.4] {
                for k in 0..40 {
                    pics.push((Vec3::new(-29.0 + k as f32 * 1.5, row, z), n, 1.1, 1.4));
                }
            }
        }
        let lamps = picture_lamps(&pics);
        assert!(lamps.len() <= MAX_PICTURE_LAMPS && lamps.len() >= MAX_PICTURE_LAMPS / 2, "{} lamps", lamps.len());
        // A small room keeps a lamp per picture.
        assert_eq!(picture_lamps(&pics[..12]).len(), 12);
        // Only rooms past the cap get the pictures' own light.
        assert!(super::picture_glow(pics.len()) > 0.0);
        assert_eq!(super::picture_glow(12), 0.0);
    }
}

/// `Err` when `plan` is lower than `built` or leaves out any of its floor.
pub fn no_smaller_than(plan: &Plan, built: &Plan) -> Result<(), String> {
    if plan.height < built.height - 0.01 {
        return Err("The entrance hall cannot get lower than it was built".into());
    }
    let inside = |p: Vec2| plan.contains(p) || plan.wall_distance(p) < 0.02;
    if !built.floor.iter().all(|&p| inside(p)) {
        return Err("The entrance hall cannot get smaller than it was built".into());
    }
    Ok(())
}

#[cfg(test)]
mod hall_tests {
    use super::*;

    #[test]
    fn the_entrance_hall_may_grow_but_never_shrink() {
        let built = plan::plan_room(&Needs { aspects: &[], child_doors: 3, has_back_door: false });
        let c = built.floor.iter().fold(Vec2::ZERO, |a, p| a + *p) / built.floor.len() as f32;
        let scaled = |k: f32| {
            let mut p = built.clone();
            p.floor = built.floor.iter().map(|q| c + (*q - c) * k).collect();
            p
        };
        assert!(no_smaller_than(&built, &built).is_ok());
        assert!(no_smaller_than(&scaled(1.1), &built).is_ok());
        assert!(no_smaller_than(&scaled(0.95), &built).is_err());
        let mut low = built.clone();
        low.height -= 0.5;
        assert!(no_smaller_than(&low, &built).is_err());
    }
}
