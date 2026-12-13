//! The entrance hall's furnishings, after the reference pictures in
//! `/mnt/project-files/palace/refs/hall2/` (a 19th-century scientist's hall):
//! bookshelves and curiosity cabinets against the walls, an orrery, a floor
//! globe, a telescope, palms and a reading chair standing before them, maps
//! and ship's wheels on the walls, copper pipes with valves and gauges, and a
//! chandelier over the console. Props from AssetGenerator
//! (`tools/props/hall.py`).
//!
//! Everything is placed by rules on the hall's plan, so a shaped hall (or one
//! with more doors) is furnished as well: pieces go only on wall runs clear
//! of doors and corners, never in a doorway's path, and each standing piece
//! is a solid the visitor walks round.

use crate::plan::Plan;
use engine::prelude::*;

macro_rules! glb {
    ($name:literal) => {
        Model::load_scene_bytes(include_bytes!(concat!("../assets/props/", $name, ".glb")))?
    };
}

pub struct HallKit {
    bookshelf: ModelScene,
    cabinet: ModelScene,
    orrery: ModelScene,
    globe: ModelScene,
    telescope: ModelScene,
    palm: ModelScene,
    armchair: ModelScene,
    chandelier: ModelScene,
    wheel: ModelScene,
    valve: ModelScene,
    frame: ModelScene,
}

impl HallKit {
    pub fn load() -> EngineResult<HallKit> {
        Ok(HallKit {
            bookshelf: glb!("prop_hall_bookshelf"),
            cabinet: glb!("prop_hall_cabinet"),
            orrery: glb!("prop_hall_orrery"),
            globe: glb!("prop_hall_globe"),
            telescope: glb!("prop_hall_telescope"),
            palm: glb!("prop_hall_palm"),
            armchair: glb!("prop_hall_armchair"),
            chandelier: glb!("prop_hall_chandelier"),
            wheel: glb!("prop_hall_wheel"),
            valve: glb!("prop_hall_valve"),
            frame: glb!("prop_hall_frame"),
        })
    }
}

/// A piece that stands on a wall run.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Piece {
    Bookshelf,
    Cabinet,
    Orrery,
    Globe,
    Telescope,
    Palm,
    Armchair,
}

impl Piece {
    /// Width along the wall, depth out from it (m), and whether it stands
    /// against the wall (else a little out, with a picture above it).
    pub fn size(self) -> (f32, f32, bool) {
        match self {
            Piece::Bookshelf => (1.28, 0.45, true),
            Piece::Cabinet => (1.08, 0.54, true),
            Piece::Orrery => (0.95, 0.95, false),
            Piece::Globe => (0.9, 0.9, false),
            Piece::Telescope => (0.95, 1.0, false),
            Piece::Palm => (1.0, 1.0, false),
            Piece::Armchair => (1.5, 0.8, false),
        }
    }
}

/// The entrance hall's height (lower than other halls, as in the reference).
pub const HALL_HEIGHT: f32 = 5.6;
/// The lower pipe's axis: over the bookshelves, under the sconces' lamps.
const PIPE_Y: f32 = 2.6;
/// Middle of the row of framed maps high on the walls.
const UPPER_ROW_Y: f32 = 3.85;

/// Room left between pieces on a run.
const GAP: f32 = 0.22;
/// Out from the wall line, past the dado (its rail stands 0.13 m out).
const OFF_WALL: f32 = 0.14;
/// The order pieces are dealt in along the walls (a cabinet and shelves
/// first, as in the reference, then a standing piece between).
const DEAL: [Piece; 10] = [
    Piece::Bookshelf,
    Piece::Bookshelf,
    Piece::Orrery,
    Piece::Cabinet,
    Piece::Palm,
    Piece::Bookshelf,
    Piece::Armchair,
    Piece::Cabinet,
    Piece::Globe,
    Piece::Telescope,
];

/// The pieces for one wall run of `len` metres, dealt from `next` on, and
/// where each one's middle lies along the run (the group is centred).
pub fn fill_run(len: f32, next: &mut usize) -> Vec<(Piece, f32)> {
    let mut picked: Vec<Piece> = Vec::new();
    let mut used = 0.0;
    // Try the next pieces in the deal; skip one that does not fit.
    for _ in 0..DEAL.len() * 2 {
        let p = DEAL[*next % DEAL.len()];
        let w = p.size().0;
        let need = if picked.is_empty() { w } else { w + GAP };
        if used + need <= len {
            picked.push(p);
            used += need;
            *next += 1;
        } else if picked.is_empty() || len - used < 0.9 {
            break;
        } else {
            *next += 1;
        }
    }
    let mut at = (len - used) * 0.5;
    picked
        .into_iter()
        .map(|p| {
            let w = p.size().0;
            let mid = at + w * 0.5;
            at += w + GAP;
            (p, mid)
        })
        .collect()
}

/// What `furnish` adds to the hall.
pub struct Furnished {
    pub entities: Vec<EntityId>,
    pub lamps: Vec<Lamp>,
    /// Footprints the visitor walks round (world x, z).
    pub solids: Vec<(Vec2, Vec2)>,
    /// Where the settings machine stands: the wall's foot in the middle of
    /// the longest free run (world), and the wall's normal.
    pub machine: Option<(Vec3, Vec3)>,
}

/// The settings machine needs this much free wall.
const MACHINE_RUN: f32 = 3.5;

/// Furnish the hall built from `plan` at `origin` (the console stands in
/// the middle, clear of the walls, so nothing here comes near it).
pub fn furnish(world: &mut World, kit: &HallKit, plan: &Plan, origin: Vec3) -> EngineResult<Furnished> {
    let mut out = Furnished { entities: Vec::new(), lamps: Vec::new(), solids: Vec::new(), machine: None };
    let mut deal = 0usize;
    let mut placed: Vec<(&ModelScene, Place, String)> = Vec::new();
    let mut valves: Vec<Place> = Vec::new();
    let mut pipes: Vec<(Vec3, Vec3)> = Vec::new();
    let title_edge = plan.title_spot(None).map(|t| t.edge);
    // The longest free run (not under the hall's name) holds the settings machine.
    let machine_run = (0..plan.floor.len())
        .filter(|&e| title_edge != Some(e))
        .flat_map(|e| plan.free_runs(e, 0.95).into_iter().map(move |r| (e, r)))
        .filter(|(_, (r0, r1))| r1 - r0 >= MACHINE_RUN)
        .max_by(|a, b| (a.1 .1 - a.1 .0).total_cmp(&(b.1 .1 - b.1 .0)));
    for e in 0..plan.floor.len() {
        let (a, _) = plan.edge(e);
        let (d, n) = plan.edge_frame(e);
        let n3 = Vec3::new(n.x, 0.0, n.y);
        let yaw = crate::palace::yaw_of(n3);
        let wall = |s: f32, out: f32, y: f32| origin + Vec3::new(a.x + d.x * s + n.x * out, y, a.y + d.y * s + n.y * out);
        for (r0, r1) in plan.free_runs(e, 0.95) {
            if machine_run == Some((e, (r0, r1))) {
                out.machine = Some((wall((r0 + r1) * 0.5, 0.0, 0.0), n3));
                continue;
            }
            // 0.2 m kept free at each end for the pipe's risers.
            for (piece, mid) in fill_run(r1 - r0 - 0.4, &mut deal) {
                let s = r0 + 0.2 + mid;
                let (w, depth, against) = piece.size();
                // Standing props are centred on their origin (AssetGenerator settles them).
                let out_m = if against { OFF_WALL + depth * 0.5 } else { OFF_WALL + 0.25 + depth * 0.5 };
                let at = wall(s, out_m, 0.0);
                let model = match piece {
                    Piece::Bookshelf => &kit.bookshelf,
                    Piece::Cabinet => &kit.cabinet,
                    Piece::Orrery => &kit.orrery,
                    Piece::Globe => &kit.globe,
                    Piece::Telescope => &kit.telescope,
                    Piece::Palm => &kit.palm,
                    Piece::Armchair => &kit.armchair,
                };
                // Standing pieces turn a little, so they do not line up like soldiers.
                let turn = match piece {
                    Piece::Telescope => 35.0,
                    Piece::Armchair => 12.0,
                    Piece::Globe => 20.0,
                    _ => 0.0,
                };
                placed.push((model, Place::new(at.x, at.y, at.z).with_yaw_deg(yaw + turn), format!("hall {piece:?}").to_lowercase()));
                // The footprint, as a box out from the wall.
                let (near, far) = (out_m - depth * 0.5, out_m + depth * 0.5);
                let corners = [wall(s - w * 0.5, near, 0.0), wall(s + w * 0.5, near, 0.0), wall(s + w * 0.5, far, 0.0), wall(s - w * 0.5, far, 0.0)];
                for k in 0..4 {
                    let (p, q) = (corners[k], corners[(k + 1) % 4]);
                    out.solids.push((Vec2::new(p.x, p.z), Vec2::new(q.x, q.z)));
                }
                // Above a standing piece: a framed map, or a ship's wheel over the chair.
                if !against {
                    let pic = wall(s, 0.03, 2.05);
                    let (m, y) = if piece == Piece::Armchair { (&kit.wheel, 2.0) } else { (&kit.frame, 2.05) };
                    placed.push((m, Place::new(pic.x, y, pic.z).with_yaw_deg(yaw), "hall picture".into()));
                }
                // A lamp in the reading lamp's shade.
                if piece == Piece::Armchair {
                    let side = at + Quat::from_rotation_y((yaw + turn).to_radians()) * Vec3::new(0.72, 0.0, -0.05);
                    out.lamps.push(Lamp::point(side + Vec3::Y * 1.02, rgb(255, 190, 120), 0.9, 3.5));
                }
            }
            // A copper pipe along the run under the sconces, with valves and
            // gauges where it passes between pieces, and a riser at each end.
            let y = PIPE_Y;
            let (p0, p1) = (wall(r0 + 0.1, 0.17, y), wall(r1 - 0.1, 0.17, y));
            pipes.push((p0, p1));
            pipes.push((wall(r0 + 0.1, 0.17, 0.0), p0));
            pipes.push((wall(r1 - 0.1, 0.17, 0.0), p1));
            let count = ((r1 - r0) / 2.4).floor() as usize;
            for k in 0..count {
                let s = r0 + (r1 - r0) * (k as f32 + 0.5) / count as f32;
                let v = wall(s, 0.08, y);
                valves.push(Place::new(v.x, v.y, v.z).with_yaw_deg(yaw));
            }
        }
        // A row of framed maps and a ship's wheel high on the walls, above
        // the sconces (not on the wall that carries the hall's name).
        let len = plan.edge_len(e);
        if title_edge != Some(e) && machine_run.is_none_or(|(me, _)| me != e) {
            for (r0, r1) in plan.free_runs(e, 0.7) {
                let count = ((r1 - r0) / 1.35).floor() as usize;
                for k in 0..count {
                    let s = r0 + (r1 - r0) * (k as f32 + 0.5) / count as f32;
                    let p = wall(s, 0.03, UPPER_ROW_Y);
                    let wheel = (e + k) % 5 == 2;
                    placed.push((if wheel { &kit.wheel } else { &kit.frame }, Place::new(p.x, p.y, p.z).with_yaw_deg(yaw), "hall upper picture".into()));
                }
            }
        }
        // A palm in each corner that points into the room's middle.
        let (b, _) = plan.edge(e);
        let next_n = plan.edge_frame((e + plan.floor.len() - 1) % plan.floor.len()).1;
        if !plan.reflex(e) {
            let diag = (n + next_n).normalize_or_zero();
            let c = origin + Vec3::new(b.x + diag.x * 0.85, 0.0, b.y + diag.y * 0.85);
            placed.push((&kit.palm, Place::new(c.x, 0.0, c.z).with_yaw_deg(yaw + 30.0), "hall corner palm".into()));
            let q = Vec2::new(c.x, c.z);
            let r = 0.45;
            let box4 = [q + Vec2::new(-r, -r), q + Vec2::new(r, -r), q + Vec2::new(r, r), q + Vec2::new(-r, r)];
            for k in 0..4 {
                out.solids.push((box4[k], box4[(k + 1) % 4]));
            }
        }
        // A second pipe high up along the whole wall, under the cornice.
        let y = plan.height - 0.95;
        pipes.push((wall(0.2, 0.2, y), wall(len - 0.2, 0.2, y)));
    }
    for (model, place, name) in placed {
        for part in &model.parts {
            let id = world.place(part.clone(), place)?;
            world.set_name(id, name.clone());
            out.entities.push(id);
        }
    }
    if !valves.is_empty() {
        for part in &kit.valve.parts {
            let id = world.spawn_instanced(part.clone());
            world.set_name(id, "valve");
            world.set_instances(id, &valves)?;
            out.entities.push(id);
        }
    }
    let mut pipe_mesh = Mesh::new();
    for (p, q) in pipes {
        let len = p.distance(q);
        if len < 0.05 {
            continue;
        }
        let c = Shape::cylinder((p + q) * 0.5, (q - p) / len, 0.045, len, 14, rgb(200, 128, 76))?;
        pipe_mesh.append_translated(&c, Vec3::ZERO)?;
        // Flanges at both ends.
        for end in [p, q] {
            let f = Shape::cylinder(end, (q - p) / len, 0.07, 0.03, 14, rgb(176, 134, 64))?;
            pipe_mesh.append_translated(&f, Vec3::ZERO)?;
        }
    }
    if pipe_mesh.face_count() > 0 {
        pipe_mesh.set_surface_material(SurfaceMaterial { roughness: 0.38, metallic: 0.85, ..SurfaceMaterial::default() });
        let id = world.place(pipe_mesh, Place::new(0.0, 0.0, 0.0))?;
        world.set_name(id, "pipes");
        out.entities.push(id);
    }
    // The chandelier over the console, on a rod from the ceiling.
    let (lo, hi) = plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let c = (lo + hi) * 0.5;
    let top = origin + Vec3::new(c.x, 5.0, c.y);
    for part in &kit.chandelier.parts {
        let id = world.place(part.clone(), Place::new(top.x, top.y, top.z))?;
        world.set_name(id, "chandelier");
        out.entities.push(id);
    }
    let rod_len = plan.height - 5.0 + 0.02;
    let mut rod = Shape::cylinder(Vec3::Y * (rod_len * 0.5), Vec3::Y, 0.014, rod_len, 10, rgb(40, 36, 32))?;
    rod.set_surface_material(SurfaceMaterial { roughness: 0.5, metallic: 0.8, ..SurfaceMaterial::default() });
    out.entities.push(world.place(rod, Place::new(top.x, top.y - 0.03, top.z))?);
    out.lamps.push(Lamp::point(top - Vec3::Y * 0.55, rgb(255, 204, 140), 2.4, 14.0));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_filled_without_overlap_and_centred() {
        let mut next = 0;
        let run = fill_run(6.0, &mut next);
        assert!(!run.is_empty());
        let mut end = 0.0f32;
        for (p, mid) in &run {
            let w = p.size().0;
            assert!(mid - w * 0.5 >= end - 1e-4, "{run:?}");
            end = mid + w * 0.5;
        }
        assert!(end <= 6.0 + 1e-4);
        let first = run[0].1 - run[0].0.size().0 * 0.5;
        assert!((first - (6.0 - end)).abs() < 1e-3, "centred: {first} vs {}", 6.0 - end);
        // A run too short for anything stays empty.
        assert!(fill_run(0.5, &mut next).is_empty());
    }
}
