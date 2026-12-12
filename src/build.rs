//! Meshes for a room plan: walls with door gaps, floor, ceiling, mouldings,
//! door surrounds and picture frames. Every mesh is made in the room's own
//! frame; the room entity places it.
//!
//! Looks come from the Engine's texture layers (texgen), tinted by vertex
//! colour: no material of our own (Toolbox SHADERS.md: looks are data).

use crate::plan::{Plan, DOOR_H, DOOR_W, FRAME, MAT, WALL_T};
use engine::prelude::*;
use engine::texgen::{self, FacadeLayer, MedievalLayer};

/// One room's static meshes, each with its own look.
pub struct RoomMeshes {
    pub walls: Mesh,
    pub floor: Mesh,
    pub ceiling: Mesh,
    pub stone: Mesh,
    pub frames: Mesh,
    pub mats: Mesh,
}

/// The palette of the marble gallery style.
pub struct Style {
    pub wall: Color,
    pub floor: Color,
    pub ceiling: Color,
    pub stone: Color,
    pub frame: Color,
    pub mat: Color,
}

pub fn gallery() -> Style {
    Style {
        wall: rgb(176, 152, 122),
        floor: rgb(236, 230, 220),
        ceiling: rgb(236, 228, 212),
        stone: rgb(222, 212, 192),
        frame: rgb(196, 150, 72),
        mat: rgb(238, 234, 224),
    }
}

/// Push an oriented box: centre `c`, unit axes `ax`, `ay`, `az` (right
/// handed), half sizes `h`. Faces counter-clockwise from outside, each with
/// its own normal.
pub fn push_box(m: &mut Mesh, c: Vec3, ax: Vec3, ay: Vec3, az: Vec3, h: Vec3, color: Color) -> EngineResult<()> {
    let (x, y, z) = (ax * h.x, ay * h.y, az * h.z);
    let faces = [(x, y, z), (-x, z, y), (y, z, x), (-y, x, z), (z, x, y), (-z, y, x)];
    for (n, t1, t2) in faces {
        let q = [c + n - t1 - t2, c + n + t1 - t2, c + n + t1 + t2, c + n - t1 + t2];
        push_quad(m, q, n.normalize(), color)?;
    }
    Ok(())
}

/// A quad, corners counter-clockwise seen from the side `normal` points to.
pub fn push_quad(m: &mut Mesh, q: [Vec3; 4], normal: Vec3, color: Color) -> EngineResult<()> {
    let mut ids = Vec::with_capacity(4);
    for p in q {
        let id = m.add_point(p)?;
        m.set_point_normal(id, normal)?;
        m.set_point_color(id, color)?;
        ids.push(id);
    }
    m.add_quad(ids[0], ids[1], ids[2], ids[3])
}

/// A quad with texture coordinates: (0,0) at the top left corner.
pub fn picture_quad(w: f32, h: f32, color: Color) -> EngineResult<Mesh> {
    let mut m = Mesh::new();
    let (hw, hh) = (w * 0.5, h * 0.5);
    let corners = [(-hw, -hh, [0.0, 1.0]), (hw, -hh, [1.0, 1.0]), (hw, hh, [1.0, 0.0]), (-hw, hh, [0.0, 0.0])];
    let mut ids = Vec::with_capacity(4);
    for (x, y, uv) in corners {
        let id = m.add_point((x, y, 0.0))?;
        m.set_point_normal(id, Vec3::Z)?;
        m.set_point_color(id, color)?;
        m.set_point_uv(id, uv)?;
        ids.push(id);
    }
    m.add_quad(ids[0], ids[1], ids[2], ids[3])?;
    Ok(m)
}

pub fn room_meshes(plan: &Plan, style: &Style) -> EngineResult<RoomMeshes> {
    let mut walls = Mesh::new();
    let mut stone = Mesh::new();
    let mut frames = Mesh::new();
    let mut mats = Mesh::new();
    let h = plan.height;
    let up = Vec3::Y;
    for e in 0..plan.floor.len() {
        let (a, _) = plan.edge(e);
        let (d2, n2) = plan.edge_frame(e);
        let (d, n) = (Vec3::new(d2.x, 0.0, d2.y), Vec3::new(n2.x, 0.0, n2.y));
        let a3 = Vec3::new(a.x, 0.0, a.y);
        let len = plan.edge_len(e);
        // Wall pieces between door openings; the first and last run on past
        // the corner by the wall's thickness so corners close.
        let runs = plan.solid_runs(e);
        let last = runs.len() - 1;
        for (k, &(s0, s1)) in runs.iter().enumerate() {
            let s0 = if k == 0 { s0 - WALL_T } else { s0 };
            let s1 = if k == last { s1 + WALL_T } else { s1 };
            if s1 - s0 < 1e-3 {
                continue;
            }
            let mid = a3 + d * ((s0 + s1) * 0.5) - n * (WALL_T * 0.5) + up * (h * 0.5);
            push_box(&mut walls, mid, d, up, n, Vec3::new((s1 - s0) * 0.5, h * 0.5, WALL_T * 0.5), style.wall)?;
            // Skirting board along the inner face.
            let skirt = a3 + d * ((s0.max(0.0) + s1.min(len)) * 0.5) + n * 0.02 + up * 0.11;
            let half = (s1.min(len) - s0.max(0.0)) * 0.5;
            if half > 0.01 {
                push_box(&mut stone, skirt, d, up, n, Vec3::new(half, 0.11, 0.025), style.stone)?;
            }
        }
        // Cornice under the ceiling, the whole edge.
        let cornice = a3 + d * (len * 0.5) + n * 0.07 + up * (h - 0.16);
        push_box(&mut stone, cornice, d, up, n, Vec3::new(len * 0.5 + 0.07, 0.16, 0.07), style.stone)?;
        // Over each door, the wall above the opening, and a stone surround.
        for door in plan.doors.iter().filter(|dr| dr.edge == e) {
            let c = a3 + d * door.at;
            let lintel = c - n * (WALL_T * 0.5) + up * ((DOOR_H + h) * 0.5);
            push_box(&mut walls, lintel, d, up, n, Vec3::new(DOOR_W * 0.5, (h - DOOR_H) * 0.5, WALL_T * 0.5), style.wall)?;
            for side in [-1.0f32, 1.0] {
                let post = c + d * (side * (DOOR_W * 0.5 + 0.17)) + n * 0.06 + up * (DOOR_H * 0.5);
                push_box(&mut stone, post, d, up, n, Vec3::new(0.17, DOOR_H * 0.5, 0.12), style.stone)?;
                // Reveal: the stone lining the opening's sides.
                let reveal = c + d * (side * (DOOR_W * 0.5 - 0.03)) - n * (WALL_T * 0.5) + up * (DOOR_H * 0.5);
                push_box(&mut stone, reveal, d, up, n, Vec3::new(0.03, DOOR_H * 0.5, WALL_T * 0.5 + 0.06), style.stone)?;
            }
            let head = c + n * 0.08 + up * (DOOR_H + 0.22);
            push_box(&mut stone, head, d, up, n, Vec3::new(DOOR_W * 0.5 + 0.42, 0.22, 0.14), style.stone)?;
            let keystone = c + n * 0.16 + up * (DOOR_H + 0.3);
            push_box(&mut stone, keystone, d, up, n, Vec3::new(0.16, 0.3, 0.1), style.stone)?;
        }
    }
    // Frames and mats round every picture.
    for hg in &plan.hung {
        let n = hg.normal;
        let d = up.cross(n); // right as seen from the room... any tangent works
        let c = hg.center;
        let (fw, fh) = (hg.w * 0.5 + MAT + FRAME, hg.h * 0.5 + MAT + FRAME);
        let depth = 0.045;
        let back = c - n * 0.02;
        // Four bars.
        push_box(&mut frames, back + up * (fh - FRAME * 0.5), d, up, n, Vec3::new(fw, FRAME * 0.5, depth), style.frame)?;
        push_box(&mut frames, back - up * (fh - FRAME * 0.5), d, up, n, Vec3::new(fw, FRAME * 0.5, depth), style.frame)?;
        push_box(&mut frames, back + d * (fw - FRAME * 0.5), d, up, n, Vec3::new(FRAME * 0.5, fh - FRAME, depth), style.frame)?;
        push_box(&mut frames, back - d * (fw - FRAME * 0.5), d, up, n, Vec3::new(FRAME * 0.5, fh - FRAME, depth), style.frame)?;
        // The mat sits just behind the picture surface.
        push_box(&mut mats, c - n * 0.03, d, up, n, Vec3::new(fw - FRAME, fh - FRAME, 0.02), style.mat)?;
    }
    let floor = flat(plan, 0.0, true, style.floor)?;
    let ceiling = flat(plan, h, false, style.ceiling)?;
    Ok(RoomMeshes { walls, floor, ceiling, stone, frames, mats })
}

/// The floor (facing up) or ceiling (facing down) polygon.
fn flat(plan: &Plan, y: f32, up: bool, color: Color) -> EngineResult<Mesh> {
    let mut m = Mesh::new();
    let normal = if up { Vec3::Y } else { -Vec3::Y };
    let ids: Vec<PointId> = plan
        .floor
        .iter()
        .map(|p| {
            let id = m.add_point((p.x, y, p.y))?;
            m.set_point_normal(id, normal)?;
            m.set_point_color(id, color)?;
            Ok(id)
        })
        .collect::<EngineResult<_>>()?;
    for t in crate::plan::triangulate(&plan.floor) {
        // Counter-clockwise in (x, z) faces down; the floor turns it over.
        if up {
            m.add_triangle(ids[t[0]], ids[t[2]], ids[t[1]])?;
        } else {
            m.add_triangle(ids[t[0]], ids[t[1]], ids[t[2]])?;
        }
    }
    Ok(m)
}

/// One finish a visitor can give walls, a floor or a ceiling: an Engine
/// texture layer, its tile size, a tint (vertex colour) and a gloss.
#[derive(Clone, Copy)]
pub struct Finish {
    pub name: &'static str,
    pub layer: texgen::Layer,
    pub tile: f32,
    pub tint: Color,
    pub roughness: f32,
}

/// Which surfaces of a room a finish is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Surface {
    Walls,
    Floor,
    Ceiling,
}

fn fin(name: &'static str, layer: impl Into<texgen::Layer>, tile: f32, tint: Color, roughness: f32) -> Finish {
    Finish { name, layer: layer.into(), tile, tint, roughness }
}

/// The finishes offered for a surface, the default first.
pub fn finishes(surface: Surface) -> Vec<Finish> {
    use FacadeLayer as F;
    use MedievalLayer as M;
    match surface {
        Surface::Walls => vec![
            fin("Warm stucco", F::Stucco, 2.0, rgb(176, 152, 122), 0.9),
            fin("Cream plaster", F::Plaster, 3.0, rgb(232, 218, 190), 0.9),
            fin("Sage plaster", F::Plaster, 3.0, rgb(140, 158, 128), 0.9),
            fin("Oxblood plaster", F::Plaster, 3.0, rgb(128, 46, 40), 0.85),
            fin("Midnight plaster", F::Plaster, 3.0, rgb(44, 56, 88), 0.85),
            fin("Limewash", M::Limewash, 2.4, rgb(240, 236, 226), 0.95),
            fin("Limestone", F::Limestone, 3.0, rgb(255, 255, 255), 0.8),
            fin("Sandstone", F::Sandstone, 2.4, rgb(255, 255, 255), 0.85),
            fin("Red brick", F::BrickRed, 2.25, rgb(255, 255, 255), 0.9),
            fin("White brick", F::BrickWhite, 2.25, rgb(255, 255, 255), 0.9),
            fin("Half-timber", F::Timber, 2.4, rgb(255, 255, 255), 0.85),
            fin("Marble", F::Marble, 2.4, rgb(255, 255, 255), 0.15),
            fin("Granite", F::Granite, 2.4, rgb(255, 255, 255), 0.2),
        ],
        Surface::Floor => vec![
            fin("Cream marble", F::Marble, 2.4, rgb(236, 230, 220), 0.1),
            fin("Granite", F::Granite, 2.4, rgb(255, 255, 255), 0.15),
            fin("Oak boards", M::Boards, 2.0, rgb(214, 178, 132), 0.5),
            fin("Flagstone", M::Flagstone, 2.4, rgb(255, 255, 255), 0.8),
            fin("Limestone", F::Limestone, 3.0, rgb(255, 255, 255), 0.45),
            fin("Cobbles", M::Cobbles, 2.1, rgb(255, 255, 255), 0.8),
        ],
        Surface::Ceiling => vec![
            fin("White plaster", F::Plaster, 3.0, rgb(236, 228, 212), 0.95),
            fin("Warm stucco", F::Stucco, 2.0, rgb(214, 196, 168), 0.95),
            fin("Oak boards", M::Boards, 2.0, rgb(190, 154, 112), 0.6),
            fin("Limestone", F::Limestone, 3.0, rgb(255, 255, 255), 0.85),
            fin("Midnight blue", F::Plaster, 3.0, rgb(30, 40, 72), 0.9),
        ],
    }
}

/// A finish by name; `Err` names the unknown one (a damaged database).
pub fn finish(surface: Surface, name: &str) -> Result<Finish, String> {
    finishes(surface).into_iter().find(|f| f.name == name).ok_or_else(|| format!("unknown {surface:?} finish {name:?}"))
}

/// The style (vertex tints) for a room's finishes.
pub fn style(look: &crate::edit::Look) -> Result<Style, String> {
    let g = gallery();
    Ok(Style {
        wall: finish(Surface::Walls, &look.walls)?.tint,
        floor: finish(Surface::Floor, &look.floor)?.tint,
        ceiling: finish(Surface::Ceiling, &look.ceiling)?.tint,
        ..g
    })
}

/// Texture and finish each mesh. Layers are generated once and shared.
pub fn dress(m: &mut RoomMeshes, look: &crate::edit::Look) -> EngineResult<()> {
    let bad = EngineError::InvalidValue;
    for (mesh, f) in [
        (&mut m.walls, finish(Surface::Walls, &look.walls).map_err(bad)?),
        (&mut m.floor, finish(Surface::Floor, &look.floor).map_err(bad)?),
        (&mut m.ceiling, finish(Surface::Ceiling, &look.ceiling).map_err(bad)?),
    ] {
        texgen::layer(f.layer).apply_scaled(mesh, f.tile)?;
        mesh.set_surface_material(SurfaceMaterial { roughness: f.roughness, ..SurfaceMaterial::default() });
    }
    texgen::layer(FacadeLayer::Limestone).apply_scaled(&mut m.stone, 1.6)?;
    texgen::layer(MedievalLayer::Oak).apply_scaled(&mut m.frames, 0.6)?;
    // Gilded: the oak grain shows through as worn gold leaf.
    m.frames.set_surface_material(SurfaceMaterial { roughness: 0.32, metallic: 0.85, ..SurfaceMaterial::default() });
    m.mats.set_surface_material(SurfaceMaterial { roughness: 0.9, ..SurfaceMaterial::default() });
    Ok(())
}

/// Every layer a room can use, to generate in the background at start
/// (the defaults first, so the first room never waits for the rest).
pub fn layers() -> Vec<texgen::Layer> {
    let mut out: Vec<texgen::Layer> =
        vec![FacadeLayer::Stucco.into(), FacadeLayer::Marble.into(), FacadeLayer::Plaster.into(), FacadeLayer::Limestone.into(), MedievalLayer::Oak.into()];
    for s in [Surface::Walls, Surface::Floor, Surface::Ceiling] {
        for f in finishes(s) {
            if !out.contains(&f.layer) {
                out.push(f.layer);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_finish_exists_and_names_are_unique() {
        style(&crate::edit::Look::default()).unwrap();
        for s in [Surface::Walls, Surface::Floor, Surface::Ceiling] {
            let names: Vec<&str> = finishes(s).iter().map(|f| f.name).collect();
            let mut sorted = names.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), names.len(), "{s:?}");
        }
        assert!(finish(Surface::Floor, "Lava").is_err());
    }
}
