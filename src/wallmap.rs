//! The wall map of the Places hall: the world (80° N to 60° S) on two
//! panels hung on two neighbouring walls, in brass frames. It is cut into
//! tiles; the tiles near the visitor are painted again, finer, while they
//! stand close (level of detail), from the 1:10m outlines up close.
//!
//! Click and drag on it to mark an area: a gilt frame shows it, and on
//! release `maproom.rs` lays that area on the floor. The mouse wheel over
//! it zooms the map round the pointer (Arnd), from the whole world down to
//! a town.

use std::collections::HashMap;
use std::sync::Arc;

use engine::glam::DVec2;
use engine::parallel::Job;
use engine::prelude::*;

use crate::engrave::Picture;
use crate::geo::project;
use crate::places::Places;
use crate::plan::Plan;
use crate::worldmap::{town_labels, Stone, WorldMap};

/// The map's top and bottom latitudes.
const TOP_LAT: f64 = 80.0;
const BOTTOM_LAT: f64 = -60.0;
/// The panels' face stands this far off the wall (clear of the panelling).
const INSET: f32 = 0.16;
/// The map's lower edge above the floor.
const BOTTOM: f32 = 1.25;
/// Kept free at the map's two outer ends, and the cut at the fold.
const END_MARGIN: f32 = 0.35;
const FOLD_CUT: f32 = 0.04;
/// About this big a tile (metres).
const TILE: f32 = 0.66;
/// Pixels per metre: the whole map, and tiles close by.
const BASE_PPM: f32 = 210.0;
const NEAR_PPM: [(f32, f32); 2] = [(2.4, 1500.0), (5.0, 700.0)];
/// Zoom per wheel notch, and the deepest zoom (times the whole world).
pub const ZOOM_STEP: f64 = 1.5;
const MAX_ZOOM: f64 = 4096.0;
/// Seconds after the last notch before the map is painted anew.
const SETTLE: f32 = 0.15;
/// Pixels per metre of the stand-in shown at once on a wheel notch: the
/// last painting stretched to the new view (Arnd: the zoom lagged by
/// seconds behind the wheel).
const PREVIEW_PPM: f32 = 105.0;
/// Stone grain kept for this many close-up tiles.
const STONE_CACHE: usize = 24;

struct Panel {
    /// Lower left corner of the map on this panel (world), and its axes.
    start: Vec3,
    dir: Vec3,
    normal: Vec3,
    /// Where this panel starts along the whole map (metres), and its length.
    t0: f32,
    len: f32,
}

struct Tile {
    panel: usize,
    /// Along the map (metres from its left end) and down from its top.
    t: (f32, f32),
    v: (f32, f32),
    entity: Option<EntityId>,
    /// Pixels per metre it is painted at now.
    ppm: f32,
    base: Option<Picture>,
}

type Painted<T> = Job<(Picture, T)>;

pub struct WallMap {
    map: Arc<WorldMap>,
    places: Arc<Places>,
    panels: Vec<Panel>,
    /// Whole map length and height (metres).
    length: f32,
    height: f32,
    tiles: Vec<Tile>,
    /// The map point at the map's top left corner, and map units per metre.
    corner: DVec2,
    unit: f64,
    /// Counts zoom changes: a painting for an older view is thrown away.
    generation: u32,
    /// Seconds until a new base painting starts (after zooming).
    repaint_in: Option<f32>,
    base_job: Option<(u32, Painted<Arc<Vec<Stone>>>)>,
    /// A tile being painted finer: (tile, ppm, generation, job).
    job: Option<(usize, f32, u32, Painted<Arc<Stone>>)>,
    /// The stone grain of the base painting's bands, and of close tiles
    /// (tile, ppm): the same for every view, so worked out once.
    base_stone: Option<Arc<Vec<Stone>>>,
    tile_stone: HashMap<(usize, u32), Arc<Stone>>,
    /// The last base painting and the view it shows (corner, unit), which
    /// a zoom stretches at once until the new one is painted.
    last: Option<(DVec2, f64, Arc<Picture>)>,
    preview_due: bool,
    fixed: Vec<EntityId>,
    lamps: Vec<LampId>,
    marks: Vec<EntityId>,
    /// The pictures' places (map units), their pins, and whether the pins
    /// must be laid out again (new points or a zoom).
    points: Vec<DVec2>,
    pins: Vec<Cluster>,
    pin_entity: Option<EntityId>,
    pins_dirty: bool,
}

/// A pin on the wall map: pictures taken close together at this zoom.
#[derive(Clone, Debug)]
pub struct Cluster {
    /// The pictures' middle, and their box (map units).
    pub at: DVec2,
    pub lo: DVec2,
    pub hi: DVec2,
    pub count: usize,
}

/// About this far apart (metres on the wall) pins stand at the most; a
/// pin splits into several as the map zooms in (Arnd).
const PIN_CELL_M: f32 = 0.45;
/// How far a pin's head stands off the map.
const PIN_OUT: f32 = 0.1;

/// The pins for `points` in the window from `corner`, `span` big (map
/// units), at `unit` map units per metre. Points go into square cells of a
/// fixed grid, a power of two in size, so the cells of a closer zoom lie
/// inside those of a farther one: a pin splits, it never jumps. Pins that
/// still end up close are merged, the bigger keeping its place.
pub fn clusters(points: &[DVec2], corner: DVec2, span: DVec2, unit: f64) -> Vec<Cluster> {
    let level = (1.0 / (PIN_CELL_M as f64 * unit)).log2().floor().clamp(0.0, 40.0);
    let cell = 0.5f64.powf(level);
    let mut cells: HashMap<(i64, i64), Cluster> = HashMap::new();
    for &p in points {
        let d = p - corner;
        if d.x < 0.0 || d.y < 0.0 || d.x > span.x || d.y > span.y {
            continue;
        }
        let key = ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        let c = cells.entry(key).or_insert(Cluster { at: DVec2::ZERO, lo: p, hi: p, count: 0 });
        c.at += p;
        c.lo = c.lo.min(p);
        c.hi = c.hi.max(p);
        c.count += 1;
    }
    let mut list: Vec<Cluster> = cells
        .into_values()
        .map(|mut c| {
            c.at /= c.count as f64;
            c
        })
        .collect();
    list.sort_by(|a, b| b.count.cmp(&a.count).then(a.at.x.total_cmp(&b.at.x)).then(a.at.y.total_cmp(&b.at.y)));
    let near = PIN_CELL_M as f64 * 0.55 * unit;
    let mut out: Vec<Cluster> = Vec::new();
    for c in list {
        if let Some(big) = out.iter_mut().find(|b| b.at.distance(c.at) < near) {
            big.lo = big.lo.min(c.lo);
            big.hi = big.hi.max(c.hi);
            big.count += c.count;
        } else {
            out.push(c);
        }
    }
    out
}

/// Where a ray met the map: the map point and how far along the ray.
pub struct Hit {
    pub at: DVec2,
    pub distance: f32,
    /// Metres along the map and down from its top.
    pub wall: (f32, f32),
}

fn y_top() -> f64 {
    project(TOP_LAT, 0.0).y
}
fn y_bottom() -> f64 {
    project(BOTTOM_LAT, 0.0).y
}

impl WallMap {
    /// Hang the map on the two neighbouring walls of `plan` (a room at
    /// `origin`) that are free of doors, seen from the hall's middle.
    pub fn raise(world: &mut World, map: Arc<WorldMap>, places: Arc<Places>, plan: &Plan, origin: Vec3) -> EngineResult<Option<WallMap>> {
        let n = plan.floor.len();
        let busy = |e: usize| plan.doors.iter().any(|d| d.edge == e % n);
        let Some(first) = [n / 4, 3 * n / 4, n / 4 - 1, 3 * n / 4 - 1].into_iter().find(|&e| !busy(e) && !busy(e + 1)) else {
            return Ok(None);
        };
        let (lo, hi) = plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let centre = (lo + hi) * 0.5;
        // The shared corner, and the viewer's right when facing it.
        let fold = plan.floor[(first + 1) % n];
        let face = (fold - centre).normalize();
        let right = Vec2::new(-face.y, face.x);
        let mut edges = [first, (first + 1) % n];
        let mid = |e: usize| {
            let (a, b) = plan.edge(e);
            (a + b) * 0.5
        };
        edges.sort_by(|&a, &b| ((mid(a) - centre).dot(right)).total_cmp(&(mid(b) - centre).dot(right)));
        let mut panels = Vec::new();
        let mut t = 0.0;
        for (k, &e) in edges.iter().enumerate() {
            let (a, b) = plan.edge(e);
            let (d, nrm) = plan.edge_frame(e);
            // Left to right as the visitor sees it.
            let (l, r, dir) = if d.dot(right) > 0.0 { (a, b, d) } else { (b, a, -d) };
            let (l, r) = (l + nrm * INSET, r + nrm * INSET);
            let (cut_l, cut_r) = if k == 0 { (END_MARGIN, FOLD_CUT) } else { (FOLD_CUT, END_MARGIN) };
            let start = l + dir * cut_l;
            let len = (r - l).length() - cut_l - cut_r;
            if k == 1 {
                t += 2.0 * FOLD_CUT;
            }
            panels.push(Panel {
                start: origin + Vec3::new(start.x, BOTTOM, start.y),
                dir: Vec3::new(dir.x, 0.0, dir.y),
                normal: Vec3::new(nrm.x, 0.0, nrm.y),
                t0: t,
                len,
            });
            t += len;
        }
        let length = t;
        let height = ((y_bottom() - y_top()) * length as f64) as f32;
        let mut wall = WallMap {
            map,
            places,
            panels,
            length,
            height,
            tiles: Vec::new(),
            corner: DVec2::new(0.0, y_top()),
            unit: 1.0 / length as f64,
            generation: 0,
            repaint_in: None,
            base_job: None,
            job: None,
            base_stone: None,
            tile_stone: HashMap::new(),
            last: None,
            preview_due: false,
            fixed: Vec::new(),
            lamps: Vec::new(),
            marks: Vec::new(),
            points: Vec::new(),
            pins: Vec::new(),
            pin_entity: None,
            pins_dirty: false,
        };
        for p in 0..wall.panels.len() {
            let (t0, len) = (wall.panels[p].t0, wall.panels[p].len);
            let cols = (len / TILE).ceil().max(1.0) as usize;
            let rows = (height / TILE).ceil().max(1.0) as usize;
            for c in 0..cols {
                for r in 0..rows {
                    let t = (t0 + len * c as f32 / cols as f32, t0 + len * (c + 1) as f32 / cols as f32);
                    let v = (height * r as f32 / rows as f32, height * (r + 1) as f32 / rows as f32);
                    wall.tiles.push(Tile { panel: p, t, v, entity: None, ppm: 0.0, base: None });
                }
            }
        }
        wall.raise_frame(world)?;
        let mid = wall.point(length * 0.5, height * 0.5, 0.0) - origin;
        world.report("wall_map_middle", format!("{:.1},{:.1},{:.1}", mid.x, mid.y, mid.z));
        wall.start_base();
        Ok(Some(wall))
    }

    pub fn clear(&mut self, world: &mut World) {
        for e in self.fixed.drain(..).chain(self.marks.drain(..)).chain(self.pin_entity.take()).chain(self.tiles.iter_mut().filter_map(|t| t.entity.take())) {
            world.despawn(e);
        }
        for l in self.lamps.drain(..) {
            world.remove_lamp(l);
        }
    }

    /// The world point of map coordinates (metres along, metres down from
    /// the top), `front` metres off the map's face.
    fn point(&self, t: f32, v: f32, front: f32) -> Vec3 {
        let p = self.panel_at(t);
        let pn = &self.panels[p];
        pn.start + pn.dir * (t - pn.t0) + Vec3::Y * (self.height - v) + pn.normal * front
    }

    fn panel_at(&self, t: f32) -> usize {
        if self.panels.len() > 1 && t >= self.panels[1].t0 - FOLD_CUT {
            1
        } else {
            0
        }
    }

    /// Map units (Mercator square) of wall metres, and back.
    fn to_map(&self, t: f32, v: f32) -> DVec2 {
        self.corner + DVec2::new(t as f64, v as f64) * self.unit
    }
    fn to_wall(&self, m: DVec2) -> (f32, f32) {
        let w = (m - self.corner) / self.unit;
        (w.x as f32, w.y as f32)
    }

    /// The whole view in map units, and metres on the wall per map unit.
    fn window(&self) -> (DVec2, DVec2, f64) {
        (self.corner, DVec2::new(self.length as f64, self.height as f64) * self.unit, 1.0 / self.unit)
    }

    /// Paint the whole map at [`BASE_PPM`] in the background, in bands
    /// on every core.
    fn start_base(&mut self) {
        let (m, places, stones) = (self.map.clone(), self.places.clone(), self.base_stone.clone());
        let (w, h) = ((self.length * BASE_PPM) as u32, (self.height * BASE_PPM) as u32);
        let (origin, span, metres) = self.window();
        let s = BASE_PPM as f64 * metres;
        let work = move || {
            let labels = town_labels(&places, origin, span, metres);
            let cores = std::thread::available_parallelism().map_or(4, |n| n.get()) as u32;
            let rows = h.div_ceil(cores).max(1);
            let bands: Vec<(u32, u32)> = (0..h).step_by(rows as usize).map(|y0| (y0, rows.min(h - y0))).collect();
            let stones = stones.unwrap_or_else(|| Arc::new(bands.iter().map(|&(y0, bh)| Stone::new(w, bh, BASE_PPM, (0.0, y0 as f32 / BASE_PPM))).collect()));
            let parts: Vec<Picture> = std::thread::scope(|sc| {
                let (m, labels) = (&m, &labels);
                let running: Vec<_> = bands
                    .iter()
                    .zip(stones.iter())
                    .map(|(&(y0, bh), st)| sc.spawn(move || m.paint_area(origin + DVec2::new(0.0, y0 as f64 / s), s, w, bh, BASE_PPM, st, labels)))
                    .collect();
                running.into_iter().map(|r| r.join().expect("a band of the wall map")).collect()
            });
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for p in parts {
                rgba.extend_from_slice(&p.rgba);
            }
            (Picture { w, h, rgba }, stones)
        };
        if let Ok(job) = Job::start("wall map", work) {
            self.base_job = Some((self.generation, job));
        }
    }

    /// Every tile at once from the last painting, stretched to the view
    /// now (sea where it did not reach), until the new one is painted.
    fn preview(&mut self, world: &mut World) -> EngineResult<()> {
        let Some((c0, u0, full)) = self.last.clone() else {
            return Ok(());
        };
        for k in 0..self.tiles.len() {
            let (t, v) = (self.tiles[k].t, self.tiles[k].v);
            let (w, h) = (((t.1 - t.0) * PREVIEW_PPM).ceil() as u32, ((v.1 - v.0) * PREVIEW_PPM).ceil() as u32);
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for j in 0..h {
                for i in 0..w {
                    let m = self.to_map(t.0 + (i as f32 + 0.5) / PREVIEW_PPM, v.0 + (j as f32 + 0.5) / PREVIEW_PPM);
                    let old = (m - c0) / u0 * BASE_PPM as f64 - DVec2::splat(0.5);
                    let o = ((j * w + i) * 4) as usize;
                    rgba[o..o + 4].copy_from_slice(&bilinear(&full, old.x, old.y));
                }
            }
            self.show(world, k, Picture { w, h, rgba }, PREVIEW_PPM)?;
        }
        Ok(())
    }

    /// Zoom by `factor` (over 1: closer) keeping the map point under
    /// `wall` (metres along, down) where it is. The tiles keep their old
    /// pictures until the new ones are painted; the caller redraws the mark.
    pub fn zoom_at(&mut self, wall: (f32, f32), factor: f64) {
        let whole = 1.0 / self.length as f64;
        let unit = (self.unit / factor).clamp(whole / MAX_ZOOM, whole);
        if (unit - self.unit).abs() <= self.unit * 1e-9 {
            return;
        }
        let at = DVec2::new(wall.0 as f64, wall.1 as f64);
        let under = self.corner + at * self.unit;
        let mut corner = under - at * unit;
        // Keep the window on the world (80° N .. 60° S when zoomed out).
        let span = DVec2::new(self.length as f64, self.height as f64) * unit;
        corner.x = corner.x.clamp(0.0, (1.0 - span.x).max(0.0));
        let (lo, hi) = (y_top().min(1.0 - span.y), (y_bottom() - span.y).max(y_top()));
        corner.y = corner.y.clamp(lo.min(hi), hi);
        self.corner = corner;
        self.unit = unit;
        self.generation += 1;
        self.repaint_in = Some(SETTLE);
        self.job = None;
        self.preview_due = true;
        self.pins_dirty = true;
    }

    /// Zoom by `factor` round a map point that is on the wall now.
    pub fn zoom_on(&mut self, at: DVec2, factor: f64) {
        let wall = self.to_wall(at);
        self.zoom_at(wall, factor);
    }

    /// How far in the map is zoomed (1: the whole world).
    pub fn zoom(&self) -> f64 {
        1.0 / (self.unit * self.length as f64)
    }

    /// The brass frame round both panels, and two lamps on the map.
    fn raise_frame(&mut self, world: &mut World) -> EngineResult<()> {
        let brass = rgb(176, 136, 62);
        let bar = 0.07;
        for p in &self.panels {
            let yaw = crate::palace::yaw_of(p.normal);
            let mid = p.start + p.dir * (p.len * 0.5);
            for y in [-bar * 0.5, self.height + bar * 0.5] {
                let mut m = Shape::box_at((0.0, 0.0, 0.0), (p.len + 2.0 * bar, bar, 0.05), brass)?;
                m.set_surface_material(SurfaceMaterial { roughness: 0.35, metallic: 0.9, ..SurfaceMaterial::default() });
                let at = mid + Vec3::Y * y + p.normal * 0.01;
                let e = world.place(m, Place::new(at.x, at.y, at.z).with_yaw_deg(yaw))?;
                world.set_name(e, "wall map frame");
                self.fixed.push(e);
            }
            for end in [0.0, p.len] {
                let mut m = Shape::box_at((0.0, 0.0, 0.0), (bar, self.height, 0.05), brass)?;
                m.set_surface_material(SurfaceMaterial { roughness: 0.35, metallic: 0.9, ..SurfaceMaterial::default() });
                let at = p.start + p.dir * (end + if end == 0.0 { -bar * 0.5 } else { bar * 0.5 }) + Vec3::Y * (self.height * 0.5) + p.normal * 0.01;
                let e = world.place(m, Place::new(at.x, at.y, at.z).with_yaw_deg(yaw))?;
                world.set_name(e, "wall map frame");
                self.fixed.push(e);
            }
            // A dark backing board behind the tiles, 4 cm back: at 1 cm it
            // flickered through the map from across the hall (Arnd).
            let back = Shape::box_at((0.0, 0.0, 0.0), (p.len, self.height, 0.03), rgb(40, 30, 22))?;
            let at = mid + Vec3::Y * (self.height * 0.5) - p.normal * 0.055;
            let e = world.place(back, Place::new(at.x, at.y, at.z).with_yaw_deg(yaw))?;
            world.set_name(e, "wall map board");
            self.fixed.push(e);
            // A lamp up and out from each panel, aimed at its middle.
            let aim = mid + Vec3::Y * (self.height * 0.5);
            let from = aim + p.normal * 4.5 + Vec3::Y * 2.6;
            self.lamps.push(world.add_lamp(Lamp::spot(from, (aim - from).normalize(), 75.0, rgb(255, 236, 210), 4.0, 12.0))?);
        }
        Ok(())
    }

    /// One frame: take finished paintings, and paint the tiles near `eye`
    /// finer (one at a time, nearest first); far tiles go back to the base.
    pub fn frame(&mut self, world: &mut World, eye: Vec3, dt: f32) -> EngineResult<()> {
        if std::mem::take(&mut self.preview_due) {
            self.preview(world)?;
        }
        if std::mem::take(&mut self.pins_dirty) {
            self.lay_pins(world)?;
        }
        if let Some((generation, job)) = &self.base_job {
            if let Some(result) = job.poll() {
                let fresh = *generation == self.generation;
                self.base_job = None;
                let (full, stones) = result.map_err(EngineError::InvalidValue)?;
                self.base_stone = Some(stones);
                if fresh {
                    for k in 0..self.tiles.len() {
                        let (t, v) = (self.tiles[k].t, self.tiles[k].v);
                        let pic = crop(
                            &full,
                            (t.0 * BASE_PPM) as u32,
                            (v.0 * BASE_PPM) as u32,
                            ((t.1 - t.0) * BASE_PPM).ceil() as u32,
                            ((v.1 - v.0) * BASE_PPM).ceil() as u32,
                        );
                        self.tiles[k].base = Some(pic.clone());
                        self.show(world, k, pic, BASE_PPM)?;
                    }
                    self.last = Some((self.corner, self.unit, Arc::new(full)));
                }
            }
        }
        // A new painting starts once the wheel rests, and only when the
        // last one is done: fast turning used to pile paintings up.
        if let Some(left) = &mut self.repaint_in {
            *left -= dt;
            if *left <= 0.0 && self.base_job.is_none() {
                self.repaint_in = None;
                self.start_base();
            }
        }
        if self.base_job.is_some() || self.repaint_in.is_some() {
            return Ok(());
        }
        if let Some((k, ppm, generation, job)) = &self.job {
            if let Some(result) = job.poll() {
                let (k, ppm, fresh) = (*k, *ppm, *generation == self.generation);
                self.job = None;
                let (pic, stone) = result.map_err(EngineError::InvalidValue)?;
                if self.tile_stone.len() >= STONE_CACHE {
                    self.tile_stone.clear();
                }
                self.tile_stone.insert((k, ppm as u32), stone);
                if fresh && self.want(k, eye) == ppm {
                    self.show(world, k, pic, ppm)?;
                }
            }
        }
        // Back to the base where the visitor walked away.
        for k in 0..self.tiles.len() {
            if self.want(k, eye) == BASE_PPM && self.tiles[k].ppm != BASE_PPM {
                if let Some(pic) = self.tiles[k].base.clone() {
                    self.show(world, k, pic, BASE_PPM)?;
                }
            }
        }
        if self.job.is_none() {
            let next = (0..self.tiles.len())
                .filter(|&k| self.want(k, eye) > self.tiles[k].ppm)
                .min_by(|&a, &b| self.distance(a, eye).total_cmp(&self.distance(b, eye)));
            if let Some(k) = next {
                let ppm = self.want(k, eye);
                let (t, v) = (self.tiles[k].t, self.tiles[k].v);
                let (w, h) = (((t.1 - t.0) * ppm).ceil() as u32, ((v.1 - v.0) * ppm).ceil() as u32);
                let origin = self.to_map(t.0, v.0);
                let (corner, span, metres) = self.window();
                let s = ppm as f64 * metres;
                let (m, places) = (self.map.clone(), self.places.clone());
                let stone = self.tile_stone.get(&(k, ppm as u32)).cloned();
                let work = move || {
                    // Names worked out for the whole wall, so tiles agree.
                    let labels = town_labels(&places, corner, span, metres);
                    let stone = stone.unwrap_or_else(|| Arc::new(Stone::new(w, h, ppm, (t.0, v.0))));
                    (m.paint_area(origin, s, w, h, ppm, &stone, &labels), stone)
                };
                if let Ok(job) = Job::start("wall map tile", work) {
                    self.job = Some((k, ppm, self.generation, job));
                }
            }
        }
        Ok(())
    }

    fn distance(&self, k: usize, eye: Vec3) -> f32 {
        let t = &self.tiles[k];
        let c = self.point((t.t.0 + t.t.1) * 0.5, (t.v.0 + t.v.1) * 0.5, 0.0);
        c.distance(eye)
    }

    fn want(&self, k: usize, eye: Vec3) -> f32 {
        let d = self.distance(k, eye);
        NEAR_PPM.iter().find(|(r, _)| d < *r).map_or(BASE_PPM, |&(_, p)| p)
    }

    /// Put `pic` on tile `k`.
    fn show(&mut self, world: &mut World, k: usize, pic: Picture, ppm: f32) -> EngineResult<()> {
        let (t, v, p) = (self.tiles[k].t, self.tiles[k].v, self.tiles[k].panel);
        let pn = &self.panels[p];
        let centre = self.point((t.0 + t.1) * 0.5, (v.0 + v.1) * 0.5, 0.0);
        let (hw, hh) = ((t.1 - t.0) * 0.5, (v.1 - v.0) * 0.5);
        // Built facing +Z round its middle, then turned to the wall's normal.
        let mut m = Mesh::new();
        let white = rgb(255, 255, 255);
        let mut ids = Vec::new();
        for (x, y, uv) in [(-hw, -hh, [0.0, 1.0]), (hw, -hh, [1.0, 1.0]), (hw, hh, [1.0, 0.0]), (-hw, hh, [0.0, 0.0])] {
            let id = m.add_point(Vec3::new(x, y, 0.0))?;
            m.set_point_normal(id, Vec3::Z)?;
            m.set_point_color(id, white)?;
            m.set_point_uv(id, uv)?;
            ids.push(id);
        }
        m.add_triangle(ids[0], ids[1], ids[2])?;
        m.add_triangle(ids[0], ids[2], ids[3])?;
        m.set_albedo_rgba(pic.w, pic.h, pic.rgba)?;
        m.set_surface_material(SurfaceMaterial { roughness: 0.7, ..SurfaceMaterial::default() });
        let e = world.place(m, Place::new(centre.x, centre.y, centre.z).with_yaw_deg(crate::palace::yaw_of(pn.normal)))?;
        world.set_name(e, "wall map");
        if let Some(old) = self.tiles[k].entity.replace(e) {
            world.despawn(old);
        }
        self.tiles[k].ppm = ppm;
        Ok(())
    }

    /// Where a ray from the eye meets the map, if it does.
    pub fn hit(&self, origin: Vec3, dir: Vec3) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for p in &self.panels {
            let denom = dir.dot(p.normal);
            if denom >= -1e-4 {
                continue;
            }
            let dist = (p.start - origin).dot(p.normal) / denom;
            if dist <= 0.0 {
                continue;
            }
            let q = origin + dir * dist;
            let along = (q - p.start).dot(p.dir);
            let up = q.y - p.start.y;
            if (0.0..=p.len).contains(&along) && (0.0..=self.height).contains(&up) && best.as_ref().is_none_or(|b| dist < b.distance) {
                best = Some(Hit { at: self.to_map(p.t0 + along, self.height - up), distance: dist, wall: (p.t0 + along, self.height - up) });
            }
        }
        best
    }

    /// Show the marked area (map units, any two corners): a gilt outline
    /// None takes it away.
    /// The places of the pictures to pin (map units).
    pub fn set_points(&mut self, points: Vec<DVec2>) {
        self.points = points;
        self.pins_dirty = true;
    }

    /// Pins for the view now: a red enamel head on a brass collar and a
    /// steel needle, bigger for more pictures. All in one mesh.
    fn lay_pins(&mut self, world: &mut World) -> EngineResult<()> {
        let (corner, span, _) = self.window();
        self.pins = clusters(&self.points, corner, span, self.unit);
        if let Some(e) = self.pin_entity.take() {
            world.despawn(e);
        }
        let mut m = Mesh::new();
        let mut any = false;
        for c in &self.pins {
            let (t, v) = self.to_wall(c.at);
            if t < 0.02 || v < 0.02 || t > self.length - 0.02 || v > self.height - 0.02 {
                continue;
            }
            let n = self.panels[self.panel_at(t)].normal;
            let r = pin_radius(c.count);
            // The needle's end hides 2.5 cm behind the map, clear of it.
            let foot = self.point(t, v, 0.0);
            m.append_translated(&Shape::cylinder(foot + n * (PIN_OUT * 0.5 - 0.0125), n, 0.007, PIN_OUT + 0.025, 8, rgb(150, 150, 156))?, Vec3::ZERO)?;
            m.append_translated(&Shape::cylinder(foot + n * (PIN_OUT - 0.004), n, r * 0.75, 0.008, 16, rgb(190, 146, 68))?, Vec3::ZERO)?;
            m.append_translated(&Shape::ball(foot + n * (PIN_OUT + r * 0.8), r, rgb(168, 30, 24))?, Vec3::ZERO)?;
            any = true;
        }
        if any {
            m.set_surface_material(SurfaceMaterial { roughness: 0.3, metallic: 0.35, ..SurfaceMaterial::default() });
            let e = world.place(m, Place::new(0.0, 0.0, 0.0))?;
            world.set_name(e, "wall map pins");
            self.pin_entity = Some(e);
        }
        Ok(())
    }

    /// The pin a ray from the eye points at, if any.
    pub fn pin_hit(&self, origin: Vec3, dir: Vec3) -> Option<&Cluster> {
        let mut best: Option<(f32, &Cluster)> = None;
        for c in &self.pins {
            let (t, v) = self.to_wall(c.at);
            if t < 0.02 || v < 0.02 || t > self.length - 0.02 || v > self.height - 0.02 {
                continue;
            }
            let r = pin_radius(c.count) + 0.02;
            let centre = self.point(t, v, PIN_OUT);
            let along = (centre - origin).dot(dir);
            if along <= 0.0 || (origin + dir * along).distance(centre) > r.max(0.05) {
                continue;
            }
            if best.is_none_or(|b| along < b.0) {
                best = Some((along, c));
            }
        }
        best.map(|b| b.1)
    }

    pub fn mark(&mut self, world: &mut World, area: Option<(DVec2, DVec2)>) -> EngineResult<()> {
        for e in self.marks.drain(..) {
            world.despawn(e);
        }
        let Some((a, b)) = area else { return Ok(()) };
        let (ta, va) = self.to_wall(a.min(b));
        let (tb, vb) = self.to_wall(a.max(b));
        // An edge past the map's border is not drawn (it would lie on the frame).
        let shown = |x: f32, top: f32| (0.0..=top).contains(&x);
        let (left, right, high, low) = (shown(ta, self.length), shown(tb, self.length), shown(va, self.height), shown(vb, self.height));
        let (ta, tb) = (ta.clamp(0.0, self.length), tb.clamp(0.0, self.length));
        let (va, vb) = (va.clamp(0.0, self.height), vb.clamp(0.0, self.height));
        let gold = rgb(255, 206, 96);
        let line = 0.05;
        for p in 0..self.panels.len() {
            let pn = &self.panels[p];
            let (t0, t1) = (ta.max(pn.t0), tb.min(pn.t0 + pn.len));
            if t1 - t0 < 1e-3 {
                continue;
            }
            let yaw = crate::palace::yaw_of(pn.normal);
            // A gilt outline only: a wash over the area hid the map under it
            // (the engine draws a vertex colour's alpha opaque on this mesh).
            let mut quads: Vec<(f32, f32, f32, f32, Color, f32)> = Vec::new();
            for (v, on) in [(va, high), (vb, low)] {
                if on {
                    quads.push(((t0 + t1) * 0.5, v, t1 - t0, line, gold, 0.03));
                }
            }
            for (t, on) in [(ta, left), (tb, right)] {
                if on && t >= pn.t0 - 1e-3 && t <= pn.t0 + pn.len + 1e-3 {
                    quads.push((t, (va + vb) * 0.5, line, vb - va + line, gold, 0.03));
                }
            }
            for (t, v, w, h, color, front) in quads {
                let mut m = Shape::box_at((0.0, 0.0, 0.0), (w.max(0.002), h.max(0.002), if color == gold { 0.004 } else { 0.002 }), color)?;
                if color == gold {
                    m.set_surface_material(SurfaceMaterial { roughness: 0.3, metallic: 0.8, ..SurfaceMaterial::default() });
                }
                let at = self.point(t, v, front);
                let e = world.place(m, Place::new(at.x, at.y, at.z).with_yaw_deg(yaw))?;
                world.set_name(e, "wall map mark");
                self.marks.push(e);
            }
        }
        Ok(())
    }
}

/// A part of a picture (clamped to it).
/// The colour of `pic` at pixel (x, y), between pixels; sea outside it.
fn bilinear(pic: &Picture, x: f64, y: f64) -> [u8; 4] {
    let sea = [34u8, 58, 100, 255];
    if x < -0.5 || y < -0.5 || x > pic.w as f64 - 0.5 || y > pic.h as f64 - 0.5 {
        return sea;
    }
    let (x, y) = (x.clamp(0.0, pic.w as f64 - 1.0), y.clamp(0.0, pic.h as f64 - 1.0));
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(pic.w - 1), (y0 + 1).min(pic.h - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let at = |x: u32, y: u32, c: usize| pic.rgba[((y * pic.w + x) * 4) as usize + c] as f32;
    let mut out = [255u8; 4];
    for (c, o) in out.iter_mut().enumerate().take(3) {
        let top = at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx;
        let bottom = at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx;
        *o = (top * (1.0 - fy) + bottom * fy) as u8;
    }
    out
}

/// A pin head's radius for `count` pictures: 4.5 cm for one, up to 11 cm,
/// so a pin is seen from across the hall.
fn pin_radius(count: usize) -> f32 {
    (0.045 + 0.022 * (count.max(1) as f32).log10()).min(0.11)
}

fn crop(p: &Picture, x: u32, y: u32, w: u32, h: u32) -> Picture {
    let (w, h) = (w.min(p.w.saturating_sub(x)).max(1), h.min(p.h.saturating_sub(y)).max(1));
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let row = row.min(p.h - 1);
        let i = ((row * p.w + x.min(p.w - 1)) * 4) as usize;
        rgba.extend_from_slice(&p.rgba[i..i + (w * 4) as usize]);
    }
    Picture { w, h, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_splits_into_several_as_the_map_zooms_in() {
        // Two towns 0.002 map units apart (about 80 km), 30 and 10 pictures.
        let mut pts = vec![DVec2::new(0.5, 0.4); 30];
        pts.extend(vec![DVec2::new(0.502, 0.4); 10]);
        let world = DVec2::new(1.0, 1.0);
        // The whole world on 20 m: one pin with all 40.
        let far = clusters(&pts, DVec2::ZERO, world, 1.0 / 20.0);
        assert_eq!(far.len(), 1);
        assert_eq!(far[0].count, 40);
        // 1000 m to the world: the towns are 2 m apart, two pins.
        let near = clusters(&pts, DVec2::new(0.49, 0.39), DVec2::splat(0.02), 1.0 / 1000.0);
        let mut counts: Vec<usize> = near.iter().map(|c| c.count).collect();
        counts.sort();
        assert_eq!(counts, vec![10, 30]);
        // Out of the window: no pins.
        assert!(clusters(&pts, DVec2::new(0.0, 0.0), DVec2::splat(0.1), 1.0 / 1000.0).is_empty());
    }

    #[test]
    fn a_crop_takes_the_right_pixels() {
        let p = Picture { w: 3, h: 2, rgba: (0..24).collect() };
        let c = crop(&p, 1, 1, 2, 1);
        assert_eq!((c.w, c.h), (2, 1));
        assert_eq!(c.rgba, vec![16, 17, 18, 19, 20, 21, 22, 23]);
    }
}
