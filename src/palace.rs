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
/// Pictures swapped onto the walls per frame (each is a texture upload).
const SWAPS_PER_FRAME: usize = 4;
/// Pictures shown at full resolution at once.
const MAX_FULL: usize = 4;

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
    lamps: Vec<LampId>,
    /// Thin haze in the air, so the picture lights show as soft beams.
    haze: Option<engine::local_fog::LocalFogId>,
    /// Things standing in the room the visitor walks round (benches), as
    /// world (x, z) segments.
    obstacles: Vec<(Vec2, Vec2)>,
}

/// Furnishings made in AssetGenerator (specs `prop_gallery_*`), loaded once.
pub struct Props {
    light: ModelScene,
    bench: ModelScene,
    /// Rug textures (generated with an image model, see docs/ASSETS.md),
    /// shared by every rug that shows them.
    rugs: Vec<engine::mesh::AlbedoMap>,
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
}

#[derive(Default, Clone, Copy, serde::Serialize)]
pub struct Stats {
    pub small: usize,
    pub large: usize,
    pub full: usize,
    pub failed: usize,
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
        let keep: HashSet<usize> = wanted.iter().copied().collect();
        let gone: Vec<usize> = self.rooms.keys().copied().filter(|k| !keep.contains(k)).collect();
        for g in gone {
            self.take_down(world, g, false);
        }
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
        self.link_all(world)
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
        plan::plan_room(&Needs { aspects: &self.aspects(node), child_doors: n.children.len(), has_back_door: n.parent.is_some() })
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
        let (plan, look) = self.plan_for(node);
        self.build(world, node, cell, plan, look, HashMap::new())
    }

    /// Build a room from its plan. Pictures in `kept` (by media) are moved
    /// to their new place with whatever they already show.
    fn build(&mut self, world: &mut World, node: usize, cell: (i32, i32), plan: Plan, look: Look, mut kept: HashMap<usize, Picture>) -> EngineResult<()> {
        let n = self.tree.nodes[node].clone();
        let origin = Vec3::new(cell.0 as f32 * CELL, 0.0, cell.1 as f32 * CELL);
        let style = build::style(&look).map_err(EngineError::InvalidValue)?;
        let mut meshes = build::room_meshes(&plan, &style)?;
        build::dress(&mut meshes, &look)?;
        let at = Place::new(origin.x, origin.y, origin.z);
        let mut entities = Vec::new();
        for (name, m) in [
            ("walls", meshes.walls),
            ("floor", meshes.floor),
            ("ceiling", meshes.ceiling),
            ("stone", meshes.stone),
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
        let targets = self.targets(node);
        let mut doors = Vec::new();
        for (k, d) in plan.doors.iter().enumerate() {
            let (p, nrm) = plan.door_pose(d);
            let target = targets[k];
            let door = Door { target, at: origin + p, normal: nrm, opening: None, veil: None, portal: None };
            // A name plate over every door.
            let plate_at = door.at + nrm * 0.18 + Vec3::Y * (DOOR_H + 0.3);
            let mut plate_mesh = Shape::box_at((0.0, 0.0, 0.0), (0.9, 0.22, 0.03), rgb(176, 132, 70))?;
            plate_mesh.set_surface_material(SurfaceMaterial { roughness: 0.3, metallic: 0.9, ..SurfaceMaterial::default() });
            let plate = world.place(plate_mesh, Place::new(plate_at.x, plate_at.y, plate_at.z).with_yaw_deg(yaw_of(nrm)))?;
            let label = if Some(target) == n.parent { format!("Back to {}", self.tree.nodes[target].name) } else { self.tree.nodes[target].name.clone() };
            world.set_label(plate, Label::new(label).size(15.0).above(0.0).max_distance(25.0).color(rgb(250, 236, 200)))?;
            world.set_name(plate, "door plate");
            entities.push(plate);
            doors.push(door);
        }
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
        let (mut lamps, sconces) = light(world, &plan, origin, pictures.is_empty())?;
        entities.extend(sconces);
        // A brass picture light over every picture, each with its own warm cone.
        let mut light_places = Vec::new();
        for p in &pictures {
            let top = p.center + Vec3::Y * (p.h * 0.5 + plan::FRAME + plan::MAT + 0.02);
            let stretch = (p.w * 0.55 / 0.46).clamp(0.8, 1.7);
            light_places.push(pose(top + p.normal * 0.004, p.normal).with_stretch(Vec3::new(stretch, 1.0, 1.0)));
            // The cone starts a little out from the hood, so it spreads over
            // the whole picture rather than burning a spot at its top edge.
            let at = top + p.normal * 0.32 + Vec3::Y * 0.12;
            let aim = p.center - Vec3::Y * (p.h * 0.2);
            lamps.push(world.add_lamp(Lamp::spot(at, (aim - at).normalize(), 72.0, rgb(255, 206, 150), 1.3, p.h + 1.8))?);
        }
        if !light_places.is_empty() {
            for part in &self.props.light.parts {
                let e = world.spawn_instanced(part.clone());
                world.set_name(e, "picture light");
                world.set_instances(e, &light_places)?;
                entities.push(e);
            }
        }
        // Benches only where there is something to sit and look at.
        let obstacles = if pictures.is_empty() { Vec::new() } else { self.place_benches(world, &plan, origin, &mut entities)? };
        self.lay_rug(world, &plan, origin, node, &mut entities)?;
        let (lo, hi) = bounds(&plan);
        let mid = origin + Vec3::new((lo.x + hi.x) * 0.5, plan.height * 0.5, (lo.y + hi.y) * 0.5);
        let haze =
            world.local_fog_mut().spawn(LocalFog::haze(mid, Vec3::new(hi.x - lo.x, plan.height, hi.y - lo.y)).visibility(240.0).color(rgb(236, 222, 200)))?;
        let mut room = Room { node, cell, origin, plan, look, doors, pictures, entities, lamps, haze: Some(haze), obstacles };
        for d in &mut room.doors {
            d.veil = Some(veil(world, d)?);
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
        let (lo, hi) = bounds(plan);
        let size = hi - lo;
        let c = (lo + hi) * 0.5;
        let hall = self.tree.nodes[node].items.is_empty();
        let along_x = size.x >= size.y;
        let (long, short) = (size.max_element(), size.min_element());
        let (len, wid) = if hall { (long * 0.55, short * 0.5) } else { ((long - 5.0).max(2.5), (short * 0.32).clamp(1.6, 3.2)) };
        if short < 5.0 || len < 2.0 {
            return Ok(());
        }
        let (hx, hz) = if along_x { (len * 0.5, wid * 0.5) } else { (wid * 0.5, len * 0.5) };
        let corners = [c + Vec2::new(-hx, -hz), c + Vec2::new(hx, -hz), c + Vec2::new(hx, hz), c + Vec2::new(-hx, hz)];
        if corners.iter().any(|&p| !plan.contains(p) || plan.wall_distance(p) < 0.6) {
            return Ok(());
        }
        let key = self.room_key(node);
        let pick = if hall { 0 } else { key.bytes().map(|b| b as usize).sum::<usize>() % self.props.rugs.len() };
        let mut m = Mesh::new();
        // The texture runs along the rug's length.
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
        m.set_albedo_map(self.props.rugs[pick].clone())?;
        m.set_surface_material(SurfaceMaterial { roughness: 0.97, ..SurfaceMaterial::default() });
        let rug = world.place(m, Place::new(origin.x, origin.y, origin.z))?;
        world.set_name(rug, "rug");
        entities.push(rug);
        // Its edge: a slim band of wool round it (round, not under: a face
        // under the rug would fight with it).
        let mut edge = Mesh::new();
        let (d1, d2) = (corners[1] - corners[0], corners[3] - corners[0]);
        let mid = (corners[0] + corners[2]) * 0.5;
        let (u, v) = (Vec3::new(d1.x, 0.0, d1.y).normalize(), Vec3::new(d2.x, 0.0, d2.y).normalize());
        let (hu, hv, band) = (d1.length() * 0.5, d2.length() * 0.5, 0.03);
        let c = Vec3::new(mid.x, 0.0105, mid.y);
        for side in [-1.0f32, 1.0] {
            build::push_box(&mut edge, c + u * side * (hu + band * 0.5), u, Vec3::Y, v, Vec3::new(band * 0.5, 0.0075, hv + band), rgb(60, 30, 26))?;
            build::push_box(&mut edge, c + v * side * (hv + band * 0.5), u, Vec3::Y, v, Vec3::new(hu, 0.0075, band * 0.5), rgb(60, 30, 26))?;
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
        if m.kind == Kind::Video {
            world.set_label(entity, Label::new(format!("Video: {}", m.name())).size(12.0).color(rgb(220, 220, 230)))?;
        }
        Ok(Picture { media, center, normal: hg.normal, w: hg.w, h: hg.h, entity, shown: None, asked: None, failed: None })
    }

    /// Take a room down. With `keep_pictures` its pictures stay in the world
    /// (returned by media) to be moved into the rebuilt room.
    fn take_down(&mut self, world: &mut World, node: usize, keep_pictures: bool) -> HashMap<usize, Picture> {
        let mut kept = HashMap::new();
        let Some(mut room) = self.rooms.remove(&node) else { return kept };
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
        for l in room.lamps {
            world.remove_lamp(l);
        }
        if let Some(h) = room.haze {
            world.local_fog_mut().remove(h);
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
        for (&node, room) in &self.rooms {
            let here = node == self.current;
            for (i, p) in room.pictures.iter().enumerate() {
                if self.lib.media[p.media].kind == Kind::Video || p.failed.is_some() {
                    continue;
                }
                let to = eye - p.center;
                let dist = to.length().max(0.05);
                let facing = to.dot(p.normal) > 0.0;
                let px = p.h * focal_px / dist;
                let tier = if !here || !facing || px < 170.0 { Tier::Small } else { Tier::Large };
                if here && facing && px > 650.0 {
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
        let budget = if sync { usize::MAX } else { SWAPS_PER_FRAME };
        let mut swaps = 0;
        let mut keep = Vec::new();
        let ready = std::mem::take(&mut self.ready);
        for done in ready {
            if swaps >= budget {
                keep.push(done);
                continue;
            }
            let Some((node, i)) = self.find_picture(done.key) else { continue };
            let p = &mut self.rooms.get_mut(&node).expect("room").pictures[i];
            if p.asked == Some(done.tier) {
                p.asked = None;
            }
            match done.result {
                Ok(im) => {
                    let (w, h) = im.dimensions();
                    let mut mesh = build::picture_quad(p.w, p.h, rgb(255, 255, 255))?;
                    mesh.set_albedo_rgba(w, h, im.into_raw())?;
                    mesh.set_surface_material(SurfaceMaterial { roughness: 0.55, ..SurfaceMaterial::default() });
                    let e = world.place(mesh, pose(p.center, p.normal))?;
                    world.despawn(p.entity);
                    p.entity = e;
                    p.shown = Some(done.tier);
                    swaps += 1;
                }
                Err(err) => {
                    // Visible, never silent: a dark red frame that says why.
                    let e = world.place(build::picture_quad(p.w, p.h, rgb(90, 24, 24))?, pose(p.center, p.normal))?;
                    world.set_label(e, Label::new(format!("Cannot show: {err}")).size(12.0).color(rgb(255, 200, 200)))?;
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
                if p.failed.is_some() {
                    s.failed += 1;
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

/// A dim fill from the ceiling. Pictures carry their own lights; a room
/// without pictures (a hall of doors) gets warm washes along its walls.
/// A dim fill from the ceiling, and brass wall sconces: a pair flanking
/// every door, and in halls (no pictures to carry their own lights) more
/// along the walls between doors. Returns the lamps and the sconce meshes.
fn light(world: &mut World, plan: &Plan, origin: Vec3, hall: bool) -> EngineResult<(Vec<LampId>, Vec<EntityId>)> {
    let (lo, hi) = bounds(plan);
    let c = (lo + hi) * 0.5;
    let size = (hi - lo).length();
    let fill = if hall { 1.2 } else { 2.2 };
    let mut lamps = vec![world.add_lamp(Lamp::point(origin + Vec3::new(c.x, plan.height - 0.8, c.y), rgb(255, 222, 180), fill, size))?];
    let mut spots: Vec<(Vec2, Vec2)> = Vec::new(); // wall point, inward normal
    for door in &plan.doors {
        let (a, _) = plan.edge(door.edge);
        let (d, n) = plan.edge_frame(door.edge);
        for side in [-1.0f32, 1.0] {
            let at = door.at + side * (DOOR_W * 0.5 + 0.75);
            if at > 0.4 && at < plan.edge_len(door.edge) - 0.4 {
                spots.push((a + d * at, n));
            }
        }
    }
    if hall {
        for e in 0..plan.floor.len() {
            let (a, _) = plan.edge(e);
            let (d, n) = plan.edge_frame(e);
            for (r0, r1) in plan.free_runs(e, plan::CORNER) {
                let count = ((r1 - r0) / 4.0).floor() as usize;
                for k in 0..count {
                    spots.push((a + d * (r0 + (r1 - r0) * (k as f32 + 0.5) / count as f32), n));
                }
            }
        }
    }
    let height = (plan.height * 0.5).clamp(2.5, 3.1);
    let mut places = Vec::new();
    for (wall, n) in spots {
        let p = origin + Vec3::new(wall.x, height, wall.y);
        let nrm = Vec3::new(n.x, 0.0, n.y);
        places.push(pose(p, nrm));
        let bulb = p + nrm * 0.24 + Vec3::Y * 0.2;
        lamps.push(world.add_lamp(Lamp::point(bulb, rgb(255, 212, 166), 1.4, 7.5))?);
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
    Ok((lamps, entities))
}

fn bounds(plan: &Plan) -> (Vec2, Vec2) {
    plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}
