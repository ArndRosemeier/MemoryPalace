//! The map hall's floor picture: land, lakes, rivers and a graticule from
//! Natural Earth (public domain, packed by `tools/make_map.py`), painted
//! for one [`MapView`] as an inlay of cream stone in lapis, with brass
//! coastlines. Painting takes a while at full size: `maproom.rs` runs it
//! in the background and shows the last finished picture meanwhile.

use crate::engrave::{fbm, noise, Picture};
use crate::geo::{project, MapView};
use engine::glam::DVec2;
use engine::prelude::{EngineError, EngineResult};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

static WORLD_BIN: &[u8] = include_bytes!("../assets/map/world.bin");

/// One outline or line, in map units (the Mercator unit square), with its box.
struct Ring {
    pts: Vec<DVec2>,
    lo: DVec2,
    hi: DVec2,
}

pub struct WorldMap {
    land: Vec<Ring>,
    lakes: Vec<Ring>,
    rivers: Vec<Ring>,
}

impl WorldMap {
    pub fn load() -> EngineResult<WorldMap> {
        Self::parse(WORLD_BIN)
    }

    fn parse(b: &[u8]) -> EngineResult<WorldMap> {
        let bad = |what: &str| EngineError::InvalidValue(format!("assets/map/world.bin: {what}"));
        if b.get(..5) != Some(b"PMAP1".as_slice()) {
            return Err(bad("not a packed map (PMAP1)"));
        }
        let mut at = 5usize;
        let u32_at = |at: &mut usize| -> EngineResult<u32> {
            let v = b.get(*at..*at + 4).ok_or_else(|| bad("cut short"))?;
            *at += 4;
            Ok(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        };
        let mut layers = Vec::new();
        for _ in 0..3 {
            let n = u32_at(&mut at)? as usize;
            let mut rings = Vec::with_capacity(n);
            for _ in 0..n {
                let k = u32_at(&mut at)? as usize;
                let raw = b.get(at..at + k * 8).ok_or_else(|| bad("cut short"))?;
                at += k * 8;
                let pts: Vec<DVec2> = raw
                    .chunks_exact(8)
                    .map(|c| {
                        let lon = f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64;
                        let lat = f32::from_le_bytes([c[4], c[5], c[6], c[7]]) as f64;
                        // Not wrapped: a ring touching 180° E stays at x = 1.
                        let p = project(lat, lon);
                        DVec2::new((lon + 180.0) / 360.0, p.y)
                    })
                    .collect();
                let lo = pts.iter().fold(DVec2::splat(f64::MAX), |a, p| a.min(*p));
                let hi = pts.iter().fold(DVec2::splat(f64::MIN), |a, p| a.max(*p));
                rings.push(Ring { pts, lo, hi });
            }
            layers.push(rings);
        }
        let rivers = layers.pop().unwrap_or_default();
        let lakes = layers.pop().unwrap_or_default();
        let land = layers.pop().unwrap_or_default();
        Ok(WorldMap { land, lakes, rivers })
    }

    /// Paint the floor square of half-width `half` metres round the hall's
    /// middle for `view`, `px` pixels across. Pixel (0, 0) is the floor's
    /// north-west corner (x east, y south, as `MapView::to_floor`).
    pub fn paint(&self, view: &MapView, half: f32, px: u32) -> Picture {
        let mut pm = Pixmap::new(px, px).expect("map size");
        let ppm = px as f64 / (2.0 * half as f64); // pixels per floor metre
        let s = view.scale() * ppm; // pixels per map unit
        let (sea, land_c) = (tiny_skia::Color::from_rgba8(30, 54, 98, 255), tiny_skia::Color::from_rgba8(214, 197, 158, 255));
        pm.fill(sea);
        // Map point to pixel, for the copy of the world `shift` (-1, 0, 1).
        let to_px = |m: DVec2, shift: f64| -> (f32, f32) {
            let d = m + DVec2::new(shift, 0.0) - view.centre;
            ((d.x * s + px as f64 * 0.5) as f32, (d.y * s + px as f64 * 0.5) as f32)
        };
        let visible = |r: &Ring, shift: f64| {
            let (x0, y0) = to_px(r.lo, shift);
            let (x1, y1) = to_px(r.hi, shift);
            x1 >= -4.0 && y1 >= -4.0 && x0 <= px as f32 + 4.0 && y0 <= px as f32 + 4.0
        };
        let path_of = |rings: &[Ring], close: bool| {
            let mut pb = PathBuilder::new();
            for shift in [-1.0, 0.0, 1.0] {
                for r in rings.iter().filter(|r| visible(r, shift)) {
                    // Skip points closer than a third of a pixel: zoomed out,
                    // most of the outline collapses.
                    let mut last = (f32::MAX, f32::MAX);
                    for (k, p) in r.pts.iter().enumerate() {
                        let q = to_px(*p, shift);
                        if k == 0 {
                            pb.move_to(q.0, q.1);
                        } else if (q.0 - last.0).abs() + (q.1 - last.1).abs() > 0.33 {
                            pb.line_to(q.0, q.1);
                        } else {
                            continue;
                        }
                        last = q;
                    }
                    if close {
                        pb.close();
                    }
                }
            }
            pb.finish()
        };
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        let stroke = |w: f32| Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        let line_scale = (px as f32 / 1536.0).max(0.5);

        let land = path_of(&self.land, true);
        let lakes = path_of(&self.lakes, true);
        // Coast: a dark bed, the land, then a brass line on the edge.
        if let Some(p) = &land {
            paint.set_color_rgba8(52, 36, 20, 255);
            pm.stroke_path(p, &paint, &stroke(4.2 * line_scale), Transform::identity(), None);
            paint.set_color(land_c);
            pm.fill_path(p, &paint, FillRule::EvenOdd, Transform::identity(), None);
        }
        if let Some(p) = &lakes {
            paint.set_color_rgba8(44, 74, 120, 255);
            pm.fill_path(p, &paint, FillRule::EvenOdd, Transform::identity(), None);
        }
        // The graticule: fewer lines zoomed out, finer zoomed in.
        let step = graticule_step(view.zoom);
        paint.set_color_rgba8(196, 160, 92, 90);
        let mut pb = PathBuilder::new();
        let lon0 = (-180.0f64 / step).floor() as i64;
        for k in lon0..=(180.0 / step).ceil() as i64 {
            let x = (k as f64 * step + 180.0) / 360.0;
            for shift in [-1.0, 0.0, 1.0] {
                let (a, _) = to_px(DVec2::new(x, 0.0), shift);
                if (-2.0..px as f32 + 2.0).contains(&a) {
                    pb.move_to(a, 0.0);
                    pb.line_to(a, px as f32);
                }
            }
        }
        let mut lat = -80.0f64 - (-80.0f64).rem_euclid(step);
        while lat <= 80.0 {
            let (_, b) = to_px(project(lat, 0.0), 0.0);
            if (-2.0..px as f32 + 2.0).contains(&b) {
                pb.move_to(0.0, b);
                pb.line_to(px as f32, b);
            }
            lat += step;
        }
        if let Some(p) = pb.finish() {
            pm.stroke_path(&p, &paint, &stroke(1.3 * line_scale), Transform::identity(), None);
        }
        // Rivers once the land is big enough to carry them.
        if view.zoom >= 1.0 {
            if let Some(p) = path_of(&self.rivers, false) {
                paint.set_color_rgba8(58, 92, 136, 220);
                pm.stroke_path(&p, &paint, &stroke(1.4 * line_scale), Transform::identity(), None);
            }
        }
        for (p, w) in [(&land, 2.0), (&lakes, 1.2)] {
            if let Some(p) = p {
                paint.set_color_rgba8(201, 158, 74, 255);
                pm.stroke_path(p, &paint, &stroke(w * line_scale), Transform::identity(), None);
            }
        }
        let mut rgba = pm.take();
        weather(&mut rgba, px, ppm as f32);
        Picture { w: px, h: px, rgba }
    }
}

/// Degrees between graticule lines at a zoom.
fn graticule_step(zoom: f64) -> f64 {
    match zoom {
        z if z < 1.5 => 30.0,
        z if z < 3.0 => 10.0,
        z if z < 4.5 => 5.0,
        z if z < 6.5 => 1.0,
        z if z < 9.0 => 0.25,
        z if z < 11.5 => 0.05,
        _ => 0.01,
    }
}

/// The stone itself, which stays put on the floor while the map moves:
/// cloudy veins in the cream, gold flecks in the lapis, fine scratches and
/// worn, darker patches (nothing is smooth, Engine rule 13).
fn weather(rgba: &mut [u8], px: u32, ppm: f32) {
    for y in 0..px {
        for x in 0..px {
            let i = ((y * px + x) * 4) as usize;
            // Floor metres.
            let (fx, fy) = (x as f32 / ppm, y as f32 / ppm);
            let cloud = fbm(fx * 0.9, fy * 0.9, 71);
            let vein = (1.0 - (fbm(fx * 0.35, fy * 0.35, 72) * 9.0).sin().abs()).powf(6.0);
            let grime = fbm(fx * 0.18, fy * 0.18, 73);
            let scratch = noise(fx * 40.0, fy * 0.6, 74) * noise(fx * 0.6, fy * 40.0, 75);
            let [r, g, b] = [rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32];
            let lapis = b > r + 25.0;
            let mut k = 0.86 + cloud * 0.24 - vein * 0.12 - (grime - 0.5).max(0.0) * 0.35 - scratch * 0.05;
            let mut add = [0.0f32; 3];
            if lapis {
                // Pyrite flecks.
                let h = engine::rng::hash2i(76, x as i32, y as i32) & 0xffff;
                if h < 90 {
                    add = [120.0, 96.0, 40.0];
                }
                k += vein * 0.2;
            }
            rgba[i] = (r * k + add[0]).clamp(0.0, 255.0) as u8;
            rgba[i + 1] = (g * k + add[1]).clamp(0.0, 255.0) as u8;
            rgba[i + 2] = (b * k + add[2]).clamp(0.0, 255.0) as u8;
            rgba[i + 3] = 255;
        }
    }
}

/// The brass rim round the map: a band with engraved ticks every five
/// degrees of compass, longer every 45, and the four points marked.
pub fn rim_picture(px: u32) -> Picture {
    let mut pm = Pixmap::new(px, 64).expect("rim size");
    pm.fill(tiny_skia::Color::from_rgba8(176, 136, 62, 255));
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(58, 38, 18, 255);
    for k in 0..72 {
        let x = k as f32 / 72.0 * px as f32;
        let long = k % 9 == 0;
        let h = if long { 40.0 } else { 18.0 };
        let w = if long { 3.0 } else { 1.6 };
        if let Some(r) = Rect::from_xywh(x - w * 0.5, 6.0, w, h) {
            pm.fill_rect(r, &paint, Transform::identity(), None);
        }
        if k % 18 == 0 {
            // A small diamond at north, east, south and west.
            let mut pb = PathBuilder::new();
            pb.move_to(x, 48.0);
            pb.line_to(x + 7.0, 55.0);
            pb.line_to(x, 62.0);
            pb.line_to(x - 7.0, 55.0);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
    }
    let mut rgba = pm.take();
    for (n, c) in rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((n as u32 % px) as f32, (n as u32 / px) as f32);
        let k = 0.82 + fbm(x * 0.02, y * 0.08, 81) * 0.3 - noise(x * 0.9, y * 0.05, 82) * 0.06;
        for v in &mut c[..3] {
            *v = (*v as f32 * k).clamp(0.0, 255.0) as u8;
        }
        c[3] = 255;
    }
    Picture { w: px, h: 64, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packed_map_loads() {
        let m = WorldMap::load().expect("world.bin");
        assert!(m.land.len() > 1000 && m.lakes.len() > 100 && m.rivers.len() > 100);
        assert!(m.land.iter().all(|r| r.pts.len() >= 4));
    }

    #[test]
    fn a_small_painting_has_sea_and_land() {
        let m = WorldMap::load().expect("world.bin");
        // Zoomed on Lisbon: land to the east, sea to the west.
        let mut v = MapView::world();
        v.centre = project(38.7, -9.1);
        v.zoom = 4.0;
        let pic = m.paint(&v, 14.0, 64);
        let at = |x: u32, y: u32| {
            let i = ((y * 64 + x) * 4) as usize;
            [pic.rgba[i], pic.rgba[i + 1], pic.rgba[i + 2]]
        };
        let east = at(40, 32); // about 3° east of Lisbon: Spain
        let west = at(6, 32);
        assert!(east[0] > east[2], "land is cream: {east:?}");
        assert!(west[2] > west[0], "sea is lapis: {west:?}");
    }
}
