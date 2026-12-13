//! Raised 3D lettering from a font: the room names cut in gilt over the
//! galleries' walls.
//!
//! Glyph outlines come from ttf-parser, the faces are filled by lyon's
//! tessellator (both tested crates, holes and curves handled), and the sides
//! are the flattened outlines pulled out to the letters' depth. The mesh
//! stands on the wall plane: x along the wall, y up, +z out of the wall;
//! the text is centred on x = 0 with its baseline at y = 0.

use engine::prelude::*;
use lyon_tessellation::geom::point;
use lyon_tessellation::path::iterator::PathIterator;
use lyon_tessellation::path::{Path, PathEvent};
use lyon_tessellation::{BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, VertexBuffers};

/// Cinzel: inscription capitals (SIL Open Font License, `assets/fonts/`).
pub const TITLE_FONT: &[u8] = include_bytes!("../assets/fonts/Cinzel-Medium.ttf");

/// Outline of one glyph as a lyon path, in font units.
struct Outline {
    builder: lyon_tessellation::path::path::Builder,
    open: bool,
    dx: f32,
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.open {
            self.builder.end(true);
        }
        self.builder.begin(point(x + self.dx, y));
        self.open = true;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.builder.line_to(point(x + self.dx, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.builder.quadratic_bezier_to(point(x1 + self.dx, y1), point(x + self.dx, y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.builder.cubic_bezier_to(point(x1 + self.dx, y1), point(x2 + self.dx, y2), point(x + self.dx, y));
    }
    fn close(&mut self) {
        if self.open {
            self.builder.end(true);
            self.open = false;
        }
    }
}

/// The width of `text` in metres when its capitals are `cap_m` tall.
pub fn width(font: &[u8], text: &str, cap_m: f32) -> Result<f32, String> {
    let face = ttf_parser::Face::parse(font, 0).map_err(|e| format!("font: {e}"))?;
    let scale = cap_m / face.capital_height().unwrap_or(face.ascender()) as f32;
    Ok(advance(&face, text) * scale)
}

fn advance(face: &ttf_parser::Face, text: &str) -> f32 {
    text.chars().map(|c| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).unwrap_or(0) as f32).sum()
}

/// Raised letters: capitals `cap_m` tall, `depth_m` deep, centred on x = 0.
pub fn text_mesh(font: &[u8], text: &str, cap_m: f32, depth_m: f32, color: Color) -> Result<Mesh, String> {
    let face = ttf_parser::Face::parse(font, 0).map_err(|e| format!("font: {e}"))?;
    let scale = cap_m / face.capital_height().unwrap_or(face.ascender()) as f32;
    let mut outline = Outline { builder: Path::builder(), open: false, dx: -advance(&face, text) * 0.5 };
    for c in text.chars() {
        let Some(g) = face.glyph_index(c) else { continue };
        face.outline_glyph(g, &mut outline);
        if outline.open {
            outline.builder.end(true);
            outline.open = false;
        }
        outline.dx += face.glyph_hor_advance(g).unwrap_or(0) as f32;
    }
    let path = outline.builder.build();
    // About 1 mm of curve error at the letters' size.
    let tolerance = 0.001 / scale;
    let mut m = Mesh::new();
    let e = |x: engine::EngineError| x.to_string();

    // The front face.
    let mut geom: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &path,
            &FillOptions::tolerance(tolerance).with_fill_rule(FillRule::NonZero),
            &mut BuffersBuilder::new(&mut geom, |v: FillVertex| v.position().to_array()),
        )
        .map_err(|err| format!("lettering: {err:?}"))?;
    let ids = geom
        .vertices
        .iter()
        .map(|p| {
            let id = m.add_point((p[0] * scale, p[1] * scale, depth_m)).map_err(e)?;
            m.set_point_normal(id, Vec3::Z).map_err(e)?;
            m.set_point_color(id, color).map_err(e)?;
            Ok(id)
        })
        .collect::<Result<Vec<_>, String>>()?;
    for t in geom.indices.chunks(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let (pa, pb, pc) = (geom.vertices[a], geom.vertices[b], geom.vertices[c]);
        let cross = (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pb[1] - pa[1]) * (pc[0] - pa[0]);
        // Counter-clockwise seen from the front (+z).
        if cross >= 0.0 {
            m.add_triangle(ids[a], ids[b], ids[c]).map_err(e)?;
        } else {
            m.add_triangle(ids[a], ids[c], ids[b]).map_err(e)?;
        }
    }

    // The sides: each flattened contour pulled back to the wall. Which side
    // of a contour is solid depends on the font's winding, so it is found
    // from the signed area of all contours together (positive: solid on the
    // left of travel).
    let mut contours: Vec<Vec<[f32; 2]>> = Vec::new();
    for ev in path.iter().flattened(tolerance) {
        match ev {
            PathEvent::Begin { at } => contours.push(vec![[at.x * scale, at.y * scale]]),
            PathEvent::Line { to, .. } => {
                if let Some(c) = contours.last_mut() {
                    c.push([to.x * scale, to.y * scale]);
                }
            }
            _ => {}
        }
    }
    let area: f32 = contours.iter().map(|c| signed_area(c)).sum();
    let solid_left = area > 0.0;
    for c in &contours {
        let n = c.len();
        for i in 0..n {
            let (p, q) = (c[i], c[(i + 1) % n]);
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-6 {
                continue;
            }
            // Outward: away from the solid.
            let out = if solid_left { Vec3::new(dy / len, -dx / len, 0.0) } else { Vec3::new(-dy / len, dx / len, 0.0) };
            let corners = [Vec3::new(p[0], p[1], 0.0), Vec3::new(q[0], q[1], 0.0), Vec3::new(q[0], q[1], depth_m), Vec3::new(p[0], p[1], depth_m)];
            let quad = corners
                .iter()
                .map(|&v| {
                    let id = m.add_point(v).map_err(e)?;
                    m.set_point_normal(id, out).map_err(e)?;
                    m.set_point_color(id, color).map_err(e)?;
                    Ok(id)
                })
                .collect::<Result<Vec<_>, String>>()?;
            // Counter-clockwise seen from outside.
            let facing = (corners[1] - corners[0]).cross(corners[3] - corners[0]).dot(out);
            if facing >= 0.0 {
                m.add_quad(quad[0], quad[1], quad[2], quad[3]).map_err(e)?;
            } else {
                m.add_quad(quad[3], quad[2], quad[1], quad[0]).map_err(e)?;
            }
        }
    }
    // Centre on the ink, not the advance (side bearings differ).
    let Some((lo, hi)) = m.bounds() else { return Ok(m) };
    let mut centred = Mesh::new();
    centred.append_translated(&m, Vec3::new(-(lo.x + hi.x) * 0.5, 0.0, 0.0)).map_err(e)?;
    Ok(centred)
}

fn signed_area(c: &[[f32; 2]]) -> f32 {
    let n = c.len();
    (0..n).map(|i| c[i][0] * c[(i + 1) % n][1] - c[(i + 1) % n][0] * c[i][1]).sum::<f32>() * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_solid_and_centred() {
        let m = text_mesh(TITLE_FONT, "OBA", 0.5, 0.04, rgb(200, 160, 80)).unwrap();
        let b = m.bounds().unwrap();
        assert!(m.face_count() > 50);
        assert!((b.0.x + b.1.x).abs() < 0.05, "not centred: {b:?}");
        assert!((b.1.y - 0.5).abs() < 0.06, "capitals not 0.5 m: {b:?}");
        assert!((b.1.z - 0.04).abs() < 1e-4 && b.0.z.abs() < 1e-4);
        let w = width(TITLE_FONT, "OBA", 0.5).unwrap();
        assert!((w - (b.1.x - b.0.x)).abs() < 0.15);
    }
}
