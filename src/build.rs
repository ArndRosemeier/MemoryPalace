//! Meshes for a room plan: walls with door gaps, floor, ceiling, mouldings,
//! door surrounds and picture frames. Every mesh is made in the room's own
//! frame; the room entity places it.
//!
//! Looks come from the Engine's texture layers (texgen), tinted by vertex
//! colour: no material of our own (Toolbox SHADERS.md: looks are data).

use crate::plan::{Plan, DOOR_H, DOOR_W, FRAME, MAT, WALL_T};
use engine::glam::Vec2;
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
    /// Dado panelling: dark wood along the lower walls.
    pub wood: Mesh,
    /// The surround of the way back: dark green marble (Arnd: "Doors
    /// leading back need to be visually distinct").
    pub marble: Mesh,
    /// Plain gilt metal (no wood grain): the way back's flutes.
    pub gilt: Mesh,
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

/// A triangle, corners counter-clockwise seen from the side `normal` points to.
pub fn push_tri(m: &mut Mesh, t: [Vec3; 3], normal: Vec3, color: Color) -> EngineResult<()> {
    let mut ids = Vec::with_capacity(3);
    for p in t {
        let id = m.add_point(p)?;
        m.set_point_normal(id, normal)?;
        m.set_point_color(id, color)?;
        ids.push(id);
    }
    m.add_triangle(ids[0], ids[1], ids[2])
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

/// Colour of the way back's marble: verde antico, dark and green.
const VERDE: Color = Color { r: 0.06, g: 0.2, b: 0.13, a: 1.0 };

/// The room's meshes. `back`: the plan's first door leads back toward the
/// entrance hall; its surround is dark green marble with gilt fluting.
pub fn room_meshes(plan: &Plan, style: &Style, back: bool) -> EngineResult<RoomMeshes> {
    let mut walls = Mesh::new();
    let mut stone = Mesh::new();
    let mut marble = Mesh::new();
    let mut gilt = Mesh::new();
    let mut frames = Mesh::new();
    let mut mats = Mesh::new();
    let mut wood = Mesh::new();
    let h = plan.height;
    let up = Vec3::Y;
    let wood_c = rgb(188, 138, 94);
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
        // Corners pointing into the room (nooks, piers) get no run-on: it
        // would stick out of the next wall.
        let (start_in, end_in) = (plan.reflex(e), plan.reflex(e + 1));
        for (k, &(s0, s1)) in runs.iter().enumerate() {
            let s0 = if k == 0 && !start_in { s0 - WALL_T } else { s0 };
            let s1 = if k == last && !end_in { s1 + WALL_T } else { s1 };
            if s1 - s0 < 1e-3 {
                continue;
            }
            // The box is a little shallower than the wall's thickness: walls
            // move in 10 cm steps, so its hidden back never lands on the
            // face of a pier or nook behind it.
            let t = WALL_T - 0.013;
            let mid = a3 + d * ((s0 + s1) * 0.5) - n * (t * 0.5) + up * (h * 0.5);
            push_box(&mut walls, mid, d, up, n, Vec3::new((s1 - s0) * 0.5, h * 0.5, t * 0.5), style.wall)?;
            // Dado panelling along the inner face, stopping short of door
            // surrounds and running into the corners.
            let p0 = if k == 0 { 0.0 } else { s0 + 0.42 };
            let p1 = if k == last { len } else { s1 - 0.42 };
            if p1 - p0 > 0.2 {
                let ends = (k != 0 || !start_in, k != last || !end_in);
                dado(&mut wood, &mut stone, a3, d, n, p0, p1, ends, wood_c, style.stone)?;
            }
        }
        // A stone post at a corner pointing into the room, where the dado
        // of the two walls meets.
        if end_in {
            let (b, _) = plan.edge(e);
            let (d1, n1) = plan.edge_frame((e + 1) % plan.floor.len());
            let (d1, n1) = (Vec3::new(d1.x, 0.0, d1.y), Vec3::new(n1.x, 0.0, n1.y));
            push_box(&mut stone, Vec3::new(b.x, 0.42, b.y), d1, up, n1, Vec3::new(0.135, 0.42, 0.135), style.stone)?;
        }
        // A stepped cornice under the ceiling, the whole edge, and a frieze
        // band below it.
        // Every piece is sunk 1 cm into the wall (and the top one 2 cm into
        // the ceiling) so no face lies on another (tests: no z-fighting).
        for (y, hh, depth) in [(h - 0.08, 0.1, 0.2), (h - 0.24, 0.07, 0.14), (h - 0.36, 0.05, 0.09), (h - 0.47, 0.03, 0.05)] {
            let c = a3 + d * (len * 0.5) + n * (depth * 0.5 - 0.005) + up * y;
            push_box(&mut stone, c, d, up, n, Vec3::new(len * 0.5 + depth, hh, depth * 0.5 + 0.005), style.stone)?;
        }
        // Over each door, the wall above the opening, and a carved surround.
        for (k, door) in plan.doors.iter().enumerate().filter(|(_, dr)| dr.edge == e) {
            let c = a3 + d * door.at;
            // The way back stands out: green marble, gilt flutes.
            let way_back = back && k == 0;
            let (surround, sc) = if way_back { (&mut marble, VERDE) } else { (&mut stone, style.stone) };
            let lintel = c - n * (WALL_T * 0.5) + up * ((DOOR_H + h) * 0.5);
            push_box(&mut walls, lintel, d, up, n, Vec3::new(DOOR_W * 0.5, (h - DOOR_H) * 0.5, WALL_T * 0.5), style.wall)?;
            for side in [-1.0f32, 1.0] {
                let x = side * (DOOR_W * 0.5 + 0.17);
                // Pilaster on a plinth, under a capital.
                let post = c + d * x + n * 0.06 + up * (DOOR_H * 0.5);
                push_box(surround, post, d, up, n, Vec3::new(0.15, DOOR_H * 0.5, 0.12), sc)?;
                let plinth = c + d * x + n * 0.08 + up * 0.17;
                push_box(surround, plinth, d, up, n, Vec3::new(0.2, 0.17, 0.15), sc)?;
                let capital = c + d * x + n * 0.08 + up * (DOOR_H - 0.06);
                push_box(surround, capital, d, up, n, Vec3::new(0.21, 0.07, 0.15), sc)?;
                // Fluting: two shallow grooves read as raised strips.
                for f in [-0.07f32, 0.0, 0.07] {
                    let strip = c + d * (x + f) + n * 0.185 + up * (DOOR_H * 0.5);
                    if way_back {
                        push_box(&mut gilt, strip, d, up, n, Vec3::new(0.018, DOOR_H * 0.42, 0.006), rgb(236, 196, 112))?;
                    } else {
                        push_box(surround, strip, d, up, n, Vec3::new(0.018, DOOR_H * 0.42, 0.006), sc)?;
                    }
                }
                // Reveal: the stone lining the opening's sides.
                let reveal = c + d * (side * (DOOR_W * 0.5 - 0.025)) - n * (WALL_T * 0.5) + up * (DOOR_H * 0.5 + 0.01);
                push_box(surround, reveal, d, up, n, Vec3::new(0.035, DOOR_H * 0.5 + 0.01, WALL_T * 0.5 + 0.06), sc)?;
            }
            // Entablature: architrave, frieze, projecting cornice.
            let arch = c + n * 0.08 + up * (DOOR_H + 0.06);
            push_box(surround, arch, d, up, n, Vec3::new(DOOR_W * 0.5 + 0.4, 0.08, 0.13), sc)?;
            let frieze = c + n * 0.06 + up * (DOOR_H + 0.3);
            push_box(surround, frieze, d, up, n, Vec3::new(DOOR_W * 0.5 + 0.36, 0.14, 0.1), sc)?;
            let top = c + n * 0.12 + up * (DOOR_H + 0.5);
            push_box(surround, top, d, up, n, Vec3::new(DOOR_W * 0.5 + 0.48, 0.06, 0.18), sc)?;
            // No keystone: the door's name plate sits on the frieze there.
        }
    }
    // Deep gilded frames round every picture: an outer moulding standing
    // well off the wall, a stepped inner lip and a fine bead at the edge.
    for hg in &plan.hung {
        let n = hg.normal;
        let d = up.cross(n);
        let c = hg.center;
        let (fw, fh) = (hg.w * 0.5 + MAT + FRAME, hg.h * 0.5 + MAT + FRAME);
        ring(&mut frames, c + n * 0.008, d, up, n, fw, fh, FRAME, 0.05, style.frame)?;
        ring(&mut frames, c + n * 0.03, d, up, n, fw - FRAME * 0.45, fh - FRAME * 0.45, FRAME * 0.4, 0.02, style.frame)?;
        ring(&mut frames, c + n * 0.016, d, up, n, fw - FRAME + 0.012, fh - FRAME + 0.012, 0.016, 0.014, style.frame)?;
        ring(&mut frames, c + n * 0.03, d, up, n, fw + 0.008, fh + 0.008, 0.014, 0.012, style.frame)?;
        // The mat: a band round the picture, its inner edge 1 cm under the
        // picture's edge and 1.8 cm behind it. Nothing but the wall (4 cm
        // back) lies behind the picture itself: a mat face close behind it
        // showed through it as lit cream wedges when seen through a door.
        ring(&mut mats, c - n * 0.03, d, up, n, fw - FRAME, fh - FRAME, MAT + 0.01, 0.012, style.mat)?;
    }
    coffers(plan, &mut stone, style.stone)?;
    let floor = flat(plan, 0.0, true, style.floor)?;
    let ceiling = flat(plan, h, false, style.ceiling)?;
    Ok(RoomMeshes { walls, floor, ceiling, stone, frames, mats, wood, marble, gilt })
}

/// A room's name as raised gilt capitals between two gilt rules with
/// diamond studs at their ends, made to fit `spot` (wall frame: x along the
/// wall, y up from the baseline, +z out). Returns the mesh, the capitals'
/// height, the lettering's width and the gap to the rules.
pub fn title_mesh(name: &str, spot: &crate::plan::TitleSpot) -> EngineResult<(Mesh, f32, f32, f32)> {
    let text = name.to_uppercase();
    let font = crate::lettering::TITLE_FONT;
    let mut cap = spot.cap;
    let mut w = crate::lettering::width(font, &text, cap).map_err(EngineError::InvalidValue)?;
    let room = spot.room - 1.0;
    if w > room {
        cap *= room / w;
        w = room;
    }
    let gilt = rgb(242, 200, 116);
    let mut m = crate::lettering::text_mesh(font, &text, cap, 0.045, gilt).map_err(EngineError::InvalidValue)?;
    // The rules, 4 cm proud, and a diamond stud at each end.
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    let gap = (cap * 0.22).max(0.08);
    let half = w * 0.5 + 0.45;
    for ry in [-gap, cap + gap] {
        push_box(&mut m, Vec3::new(0.0, ry, 0.014), x, y, z, Vec3::new(half, 0.014, 0.019), gilt)?;
        let r = std::f32::consts::FRAC_1_SQRT_2;
        for side in [-1.0f32, 1.0] {
            push_box(&mut m, Vec3::new(side * (half + 0.06), ry, 0.02), Vec3::new(r, r, 0.0), Vec3::new(-r, r, 0.0), z, Vec3::new(0.045, 0.045, 0.025), gilt)?;
        }
    }
    m.set_surface_material(SurfaceMaterial { metallic: 1.0, roughness: 0.24, emission: 0.08, ..SurfaceMaterial::default() });
    Ok((m, cap, w, gap))
}

/// Where a door's name plate hangs: over the opening, on the surround,
/// facing into the room (`at`, `n`: the door's floor centre and normal).
pub fn plate_place(at: Vec3, n: Vec3) -> Place {
    let c = at + n * 0.18 + Vec3::Y * (DOOR_H + 0.3);
    Place::new(c.x, c.y, c.z).with_yaw_deg(n.x.atan2(n.z).to_degrees())
}

/// A door's name plate: dark bronze with a gilt border and raised gilt
/// capitals, as wide as the name needs (up to a little past the door).
/// Long names get smaller letters, then are cut short with dots.
pub fn door_plate(name: &str) -> EngineResult<Mesh> {
    const H: f32 = 0.26;
    const MAX_W: f32 = DOOR_W + 0.7;
    let font = crate::lettering::TITLE_FONT;
    let fits = |t: &str, cap: f32| crate::lettering::width(font, t, cap).map_err(EngineError::InvalidValue);
    let mut text = name.to_uppercase();
    let mut cap = 0.095;
    let room = MAX_W - 0.24;
    let w = fits(&text, cap)?;
    if w > room {
        cap = (cap * room / w).max(0.065);
    }
    while fits(&text, cap)? > room && text.chars().count() > 1 {
        let keep: String = text.trim_end_matches("...").chars().collect();
        let mut keep: Vec<char> = keep.chars().collect();
        keep.pop();
        text = keep.into_iter().collect::<String>().trim_end().to_string() + "...";
    }
    let pw = (fits(&text, cap)? + 0.24).clamp(0.9, MAX_W);
    let bronze = rgb(78, 58, 38);
    let gilt = rgb(236, 196, 112);
    let mut m = Mesh::new();
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    push_box(&mut m, Vec3::ZERO, x, y, z, Vec3::new(pw * 0.5, H * 0.5, 0.015), bronze)?;
    // The border: a gilt bead 12 mm proud (past the 1 cm z-fight rule),
    // set in from the edge.
    ring(&mut m, Vec3::new(0.0, 0.0, 0.015), x, y, z, pw * 0.5 - 0.025, H * 0.5 - 0.025, 0.014, 0.012, gilt)?;
    // The letters stand on the face, 2 mm sunk into it.
    let letters = crate::lettering::text_mesh(font, &text, cap, 0.014, gilt).map_err(EngineError::InvalidValue)?;
    m.append_translated(&letters, Vec3::new(0.0, -cap * 0.5, 0.013))?;
    m.set_surface_material(SurfaceMaterial { roughness: 0.3, metallic: 0.9, ..SurfaceMaterial::default() });
    Ok(m)
}

/// A play button for a video's screen, radius `r`, facing +Z: a dark
/// bronze disc with a gilt rim and a gilt triangle pointing right. Its
/// back stands 1 cm off the screen (the z-fight rule), the triangle 2.6 cm.
pub fn play_button(r: f32) -> EngineResult<Mesh> {
    const SIDES: usize = 32;
    let bronze = rgb(40, 30, 22);
    let gilt = rgb(236, 196, 112);
    let mut m = Mesh::new();
    let at = |a: f32, rad: f32, z: f32| Vec3::new(a.cos() * rad, a.sin() * rad, z);
    let step = std::f32::consts::TAU / SIDES as f32;
    let (z0, z1, z2) = (0.010, 0.016, 0.020);
    for i in 0..SIDES {
        let (a, b) = (i as f32 * step, (i + 1) as f32 * step);
        let mid = Vec3::new(((a + b) * 0.5).cos(), ((a + b) * 0.5).sin(), 0.0);
        // Disc face inside the rim, and the disc's edge.
        let inner = r * 0.82;
        push_tri(&mut m, [Vec3::new(0.0, 0.0, z1), at(a, inner, z1), at(b, inner, z1)], Vec3::Z, bronze)?;
        // The rim: face, outer edge down to the disc's back, inner edge.
        push_quad(&mut m, [at(a, inner, z2), at(a, r, z2), at(b, r, z2), at(b, inner, z2)], Vec3::Z, gilt)?;
        push_quad(&mut m, [at(a, r, z0), at(b, r, z0), at(b, r, z2), at(a, r, z2)], mid, gilt)?;
        push_quad(&mut m, [at(b, inner, z1), at(a, inner, z1), at(a, inner, z2), at(b, inner, z2)], -mid, gilt)?;
    }
    // The triangle: centred on its centroid, 2 mm into the disc face.
    let s = r * 0.5;
    let tri = [Vec3::new(s, 0.0, 0.0), Vec3::new(-s * 0.5, s * 0.866, 0.0), Vec3::new(-s * 0.5, -s * 0.866, 0.0)];
    let (tz0, tz1) = (z1 - 0.002, 0.026);
    let lift = |p: Vec3, z: f32| Vec3::new(p.x, p.y, z);
    push_tri(&mut m, [lift(tri[0], tz1), lift(tri[1], tz1), lift(tri[2], tz1)], Vec3::Z, gilt)?;
    for k in 0..3 {
        let (a, b) = (tri[k], tri[(k + 1) % 3]);
        let n = Vec3::new(b.y - a.y, a.x - b.x, 0.0).normalize();
        push_quad(&mut m, [lift(a, tz0), lift(b, tz0), lift(b, tz1), lift(a, tz1)], n, gilt)?;
    }
    m.set_surface_material(SurfaceMaterial { roughness: 0.3, metallic: 0.9, ..SurfaceMaterial::default() });
    Ok(m)
}

/// Four bars round a rectangle: outer half sizes `fw` x `fh`, bars `bar`
/// wide, centred `depth` either side of `c` along the normal.
#[allow(clippy::too_many_arguments)]
fn ring(m: &mut Mesh, c: Vec3, d: Vec3, up: Vec3, n: Vec3, fw: f32, fh: f32, bar: f32, depth: f32, color: Color) -> EngineResult<()> {
    push_box(m, c + up * (fh - bar * 0.5), d, up, n, Vec3::new(fw, bar * 0.5, depth), color)?;
    push_box(m, c - up * (fh - bar * 0.5), d, up, n, Vec3::new(fw, bar * 0.5, depth), color)?;
    push_box(m, c + d * (fw - bar * 0.5), d, up, n, Vec3::new(bar * 0.5, fh - bar, depth), color)?;
    push_box(m, c - d * (fw - bar * 0.5), d, up, n, Vec3::new(bar * 0.5, fh - bar, depth), color)
}

/// Dado panelling from `p0` to `p1` along a wall: a panel face, raised
/// stiles, a moulded rail on top and a stone skirting in front.
#[allow(clippy::too_many_arguments)]
fn dado(wood: &mut Mesh, stone: &mut Mesh, a: Vec3, d: Vec3, n: Vec3, p0: f32, p1: f32, ends: (bool, bool), color: Color, stone_c: Color) -> EngineResult<()> {
    let up = Vec3::Y;
    // `ends`: whether each end may run on past p0 / p1 (not at a corner
    // pointing into the room, where a stone post covers the ends instead).
    let (e0, e1) = (if ends.0 { 1.0 } else { 0.0 }, if ends.1 { 1.0 } else { 0.0 });
    // Each piece starts 1 cm inside the wall and runs a little further at
    // its ends than the one behind it, so no two faces share a plane.
    let piece = |m: &mut Mesh, front: f32, y: f32, hh: f32, ext: f32, color: Color| {
        // Stone sits a little deeper in the wall than wood: their backs differ.
        let back = if ext >= 0.03 { 0.025 } else { 0.01 };
        // At a post the pieces stop short of the corner inside it, each at its own place.
        let (q0, q1) = (p0 - ext * e0 + (0.05 + ext) * (1.0 - e0), p1 + ext * e1 - (0.05 + ext) * (1.0 - e1));
        let mid = a + d * ((q0 + q1) * 0.5);
        push_box(m, mid + n * ((front - back) * 0.5) + up * y, d, up, n, Vec3::new((q1 - q0) * 0.5, hh, (front + back) * 0.5), color)
    };
    piece(wood, 0.036, 0.4, 0.36, 0.0, color)?;
    // Rail and its lip (kept under the lowest picture frames).
    piece(wood, 0.09, 0.77, 0.03, 0.012, color)?;
    piece(wood, 0.103, 0.808, 0.011, 0.024, color)?;
    // Rails framing the panels.
    piece(wood, 0.063, 0.27, 0.022, 0.006, color)?;
    piece(wood, 0.063, 0.68, 0.022, 0.006, color)?;
    // Stiles, about every 1.1 m.
    let count = ((p1 - p0) / 1.1).round().max(1.0) as usize;
    for k in 0..=count {
        let s = p0 + (p1 - p0) * k as f32 / count as f32;
        let s = s.clamp(p0 + 0.04, p1 - 0.04);
        push_box(wood, a + d * s + n * 0.027 + up * 0.475, d, up, n, Vec3::new(0.04, 0.183, 0.027), color)?;
    }
    // Skirting: a stone plinth with a rounded-looking top step.
    piece(stone, 0.1, 0.11, 0.11, 0.032, stone_c)?;
    piece(stone, 0.115, 0.233, 0.016, 0.04, stone_c)
}

/// A coffered ceiling: a grid of deep beams about every 2.6 m, clipped to
/// the room's polygon.
fn coffers(plan: &Plan, m: &mut Mesh, color: Color) -> EngineResult<()> {
    let (lo, hi) = plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let h = plan.height;
    let (beam_w, beam_d) = (0.2, 0.32);
    for axis in 0..2 {
        // Lines of constant z (axis 0) or constant x (axis 1).
        let (a0, a1) = if axis == 0 { (lo.y, hi.y) } else { (lo.x, hi.x) };
        let count = ((a1 - a0) / 2.6).round().max(2.0) as usize;
        for k in 1..count {
            let v = a0 + (a1 - a0) * k as f32 / count as f32;
            for (s0, s1) in inside_spans(&plan.floor, axis, v) {
                let (s0, s1) = (s0 + 0.18, s1 - 0.18); // stop at the cornice
                if s1 - s0 < 0.5 {
                    continue;
                }
                let mid = (s0 + s1) * 0.5;
                // Tops 2 cm into the ceiling; the cross beams a hair deeper,
                // so their faces never share a plane where they cross.
                let deep = beam_d + 0.02 + axis as f32 * 0.015;
                let (c, dir) =
                    if axis == 0 { (Vec3::new(mid, h + 0.02 - deep * 0.5, v), Vec3::X) } else { (Vec3::new(v, h + 0.02 - deep * 0.5, mid), Vec3::Z) };
                let side = Vec3::Y.cross(dir);
                let bw = beam_w + axis as f32 * 0.016;
                push_box(m, c, dir, Vec3::Y, side, Vec3::new((s1 - s0) * 0.5, deep * 0.5, bw * 0.5), color)?;
                // A fillet under each beam.
                push_box(m, c - Vec3::Y * (deep * 0.5 + 0.02 - 0.005), dir, Vec3::Y, side, Vec3::new((s1 - s0) * 0.5, 0.025, bw * 0.32), color)?;
            }
        }
    }
    Ok(())
}

/// Where a line of constant z (axis 0) or x (axis 1) runs inside a polygon:
/// sorted (from, to) along the other coordinate.
fn inside_spans(poly: &[Vec2], axis: usize, v: f32) -> Vec<(f32, f32)> {
    let n = poly.len();
    let mut cuts = Vec::new();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (av, bv, au, bu) = if axis == 0 { (a.y, b.y, a.x, b.x) } else { (a.x, b.x, a.y, b.y) };
        if (av > v) != (bv > v) {
            cuts.push(au + (v - av) / (bv - av) * (bu - au));
        }
    }
    cuts.sort_by(f32::total_cmp);
    cuts.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect()
}

/// A brass wall sconce, made round its wall plate (origin on the wall,
/// facing +Z): a plate, a curved-looking arm, a cup and a glass shade. The
/// glow mesh is the lit shade.
pub fn sconce() -> EngineResult<(Mesh, Mesh)> {
    let brass_c = rgb(196, 152, 84);
    let mut brass = Mesh::new();
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    push_box(&mut brass, Vec3::new(0.0, 0.0, 0.012), x, y, z, Vec3::new(0.07, 0.14, 0.012), brass_c)?;
    push_box(&mut brass, Vec3::new(0.0, -0.02, 0.07), x, y, z, Vec3::new(0.015, 0.015, 0.06), brass_c)?;
    push_box(&mut brass, Vec3::new(0.0, 0.05, 0.14), x, y, z, Vec3::new(0.015, 0.075, 0.015), brass_c)?;
    push_box(&mut brass, Vec3::new(0.0, 0.07, 0.19), x, y, z, Vec3::new(0.015, 0.015, 0.05), brass_c)?;
    brass.append_translated(&Shape::cylinder((0.0, 0.0, 0.0), Vec3::Y, 0.045, 0.04, 12, brass_c)?, Vec3::new(0.0, 0.1, 0.24))?;
    brass.set_surface_material(SurfaceMaterial { roughness: 0.28, metallic: 0.95, ..SurfaceMaterial::default() });
    let mut glow = Shape::cylinder((0.0, 0.0, 0.0), Vec3::Y, 0.06, 0.16, 14, rgb(255, 226, 180))?;
    glow.append_translated(&Shape::ball((0.0, 0.0, 0.0), 0.06, rgb(255, 226, 180))?, Vec3::new(0.0, 0.08, 0.0))?;
    let mut shade = Mesh::new();
    shade.append_translated(&glow, Vec3::new(0.0, 0.2, 0.24))?;
    shade.set_surface_material(SurfaceMaterial { roughness: 0.4, emission: 3.0, ..SurfaceMaterial::default() });
    Ok((brass, shade))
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
            fin("Oxblood plaster", F::Plaster, 3.0, rgb(146, 44, 40), 0.85),
            fin("Gallery green", F::Plaster, 3.0, rgb(64, 100, 78), 0.85),
            fin("Prussian blue", F::Plaster, 3.0, rgb(64, 92, 138), 0.85),
            fin("Midnight plaster", F::Plaster, 3.0, rgb(44, 56, 88), 0.85),
            fin("Limewash", M::Limewash, 2.4, rgb(240, 236, 226), 0.95),
            fin("Limestone", F::Limestone, 3.0, rgb(236, 228, 214), 0.8),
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
            fin("Dark oak", M::Boards, 2.0, rgb(112, 74, 46), 0.55),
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
    texgen::layer(FacadeLayer::Marble).apply_scaled(&mut m.marble, 1.2)?;
    m.marble.set_surface_material(SurfaceMaterial { roughness: 0.22, ..SurfaceMaterial::default() });
    m.gilt.set_surface_material(SurfaceMaterial { roughness: 0.3, metallic: 0.9, ..SurfaceMaterial::default() });
    texgen::layer(MedievalLayer::Oak).apply_scaled(&mut m.frames, 0.6)?;
    texgen::layer(MedievalLayer::Oak).apply_scaled(&mut m.wood, 1.2)?;
    m.wood.set_surface_material(SurfaceMaterial { roughness: 0.42, ..SurfaceMaterial::default() });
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
        for key in ["a", "b", "c", "d", "e"] {
            style(&crate::edit::Look::for_room(key, false)).unwrap();
        }
        style(&crate::edit::Look::for_room("x", true)).unwrap();
    }

    /// The rule the app's scan uses too (`PALACE_ZFIGHT=1`): faces within
    /// 1 cm of each other fight; bottoms within half a metre of the floor
    /// are never seen.
    pub fn zfight_rule() -> engine::zfight::Options {
        engine::zfight::Options { gap: 0.01, ..engine::zfight::Options::ground_at(0.0) }
    }

    fn check_room(aspects: &[f32], doors: usize, look: &crate::edit::Look) {
        check_room_back(aspects, doors, true, look);
    }

    fn check_room_back(aspects: &[f32], doors: usize, back: bool, look: &crate::edit::Look) {
        let plan = crate::plan::plan_room(&crate::plan::Needs { aspects, child_doors: doors, has_back_door: back });
        check_plan(&plan, look, &format!("{} pictures, {doors} doors, back door {back}", aspects.len()));
    }

    fn check_plan(plan: &crate::plan::Plan, look: &crate::edit::Look, what: &str) {
        let m = room_meshes(plan, &style(look).unwrap(), !plan.doors.is_empty()).unwrap();
        let mut check = ZFightCheck::new().options(zfight_rule());
        for (name, mesh) in [
            ("walls", &m.walls),
            ("floor", &m.floor),
            ("ceiling", &m.ceiling),
            ("stone", &m.stone),
            ("marble", &m.marble),
            ("gilt", &m.gilt),
            ("frames", &m.frames),
            ("mats", &m.mats),
            ("wood", &m.wood),
        ] {
            check.add(name, mesh, Place::new(0.0, 0.0, 0.0));
        }
        for hg in &plan.hung {
            check.add(
                "picture",
                &picture_quad(hg.w, hg.h, rgb(200, 200, 200)).unwrap(),
                Place::new(hg.center.x, hg.center.y, hg.center.z).with_yaw_deg(hg.normal.x.atan2(hg.normal.z).to_degrees()),
            );
        }
        let (brass, glow) = sconce().unwrap();
        for (p, n) in plan.sconce_spots(plan.hung.is_empty()) {
            let place = Place::new(p.x, plan.sconce_height(), p.y).with_yaw_deg(n.x.atan2(n.y).to_degrees());
            check.add("sconce", &brass, place);
            check.add("sconce glow", &glow, place);
        }
        // Halls are checked as the entrance hall (no way in), galleries as
        // entered through their first door.
        let entry = if plan.hung.is_empty() { None } else { Some(0) };
        if let Some(spot) = plan.title_spot(entry) {
            let (m, ..) = title_mesh("Entrance hall", &spot).unwrap();
            let (a, _) = plan.edge(spot.edge);
            let (d, n) = plan.edge_frame(spot.edge);
            let w = a + d * spot.at - n * 0.005;
            check.add("title", &m, Place::new(w.x, spot.base, w.y).with_yaw_deg(n.x.atan2(n.y).to_degrees()));
        }
        let report = check.run();
        assert!(report.is_clean(), "{what}:\n{}", report.summary(25));
    }

    /// Door plates (long and short names) against the door surrounds,
    /// walls and sconces of a hall with five doors.
    #[test]
    fn door_plates_never_z_fight() {
        let plan = crate::plan::plan_room(&crate::plan::Needs { aspects: &[], child_doors: 5, has_back_door: true });
        let m = room_meshes(&plan, &style(&crate::edit::Look::default()).unwrap(), true).unwrap();
        let mut check = ZFightCheck::new().options(zfight_rule());
        for (name, mesh) in [("walls", &m.walls), ("stone", &m.stone), ("marble", &m.marble), ("wood", &m.wood)] {
            check.add(name, mesh, Place::new(0.0, 0.0, 0.0));
        }
        let (brass, glow) = sconce().unwrap();
        for (p, n) in plan.sconce_spots(true) {
            let place = Place::new(p.x, plan.sconce_height(), p.y).with_yaw_deg(n.x.atan2(n.y).to_degrees());
            check.add("sconce", &brass, place);
            check.add("sconce glow", &glow, place);
        }
        let names = ["Back to the entrance hall of a very long folder name indeed", "2020s", "Wo"];
        for (i, d) in plan.doors.iter().enumerate() {
            let (p, n) = plan.door_pose(d);
            check.add("door plate", &door_plate(names[i % names.len()]).unwrap(), plate_place(p, n));
        }
        let report = check.run();
        assert!(report.is_clean(), "{}", report.summary(25));
    }

    /// A video's play button over its screen, at the smallest and largest
    /// sizes the palace hangs it.
    #[test]
    fn play_buttons_never_z_fight_with_their_screen() {
        for (w, h) in [(0.4, 0.3), (1.6, 0.9)] {
            let mut check = ZFightCheck::new().options(zfight_rule());
            check.add("screen", &picture_quad(w, h, rgb(255, 255, 255)).unwrap(), Place::new(0.0, 1.5, 0.0));
            let r = (w.min(h) * 0.14f32).clamp(0.05, 0.16);
            check.add("play button", &play_button(r).unwrap(), Place::new(0.0, 1.5, 0.0));
            let report = check.run();
            assert!(report.is_clean(), "{}", report.summary(10));
        }
    }

    /// Halls and a small gallery (under 100 ms in release).
    #[test]
    fn room_parts_never_z_fight() {
        let look = crate::edit::Look::default();
        // Halls: the entrance hall (no way back) and halls further in.
        for (doors, back) in [(1, false), (2, false), (3, false), (2, true), (5, true)] {
            check_room_back(&[], doors, back, &look);
        }
        let few = [1.5, 0.75, 1.33, 1.0, 1.78, 0.56, 1.5, 1.5, 1.33, 0.75, 1.0, 1.5];
        check_room(&few, 1, &look);
    }

    /// A full gallery and a reshaped one.
    #[test]
    fn full_and_shaped_rooms_never_z_fight() {
        let look = crate::edit::Look::default();
        let few = [1.5, 0.75, 1.33, 1.0, 1.78, 0.56, 1.5, 1.5, 1.33, 0.75, 1.0, 1.5];
        let many: Vec<f32> = (0..90).map(|i| [1.5, 0.75, 1.33, 1.78][i % 4]).collect();
        check_room(&many, 3, &look);
        // A shaped room: a nook out of one wall, a pier into another.
        let plan = crate::plan::plan_room(&crate::plan::Needs { aspects: &few, child_doors: 1, has_back_door: true });
        let shape = crate::edit::Shape::of(&plan, look.clone());
        let free = (0..shape.floor.len()).find(|&e| shape.doors.iter().all(|d| d.edge != e)).expect("a wall without a door");
        let (shape, _) = crate::edit::nook(&shape, free, 1.5, 4.0, 1.5).unwrap();
        let other = (0..shape.floor.len()).rev().find(|&e| shape.doors.iter().all(|d| d.edge != e) && shape.edge_len(e) > 6.0).expect("another long wall");
        let (shape, _) = crate::edit::nook(&shape, other, 2.0, 4.0, -0.8).unwrap();
        let shaped = crate::plan::fit(shape.floor.clone(), shape.height, shape.doors.clone(), &few).unwrap();
        check_plan(&shaped, &look, "nook and pier");
    }
}
