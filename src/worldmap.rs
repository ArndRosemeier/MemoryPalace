//! The map hall's floor picture: land, lakes, rivers and a graticule from
//! Natural Earth (public domain, packed by `tools/make_map.py`), painted
//! for one [`MapView`] as an inlay of cream stone in lapis, with brass
//! coastlines. Painting takes a while at full size: `maproom.rs` runs it
//! in the background and shows the last finished picture meanwhile.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};

use crate::engrave::{fbm, noise, Picture};
use crate::geo::{project, MapView};
use crate::places::Places;
use engine::glam::DVec2;
use engine::prelude::{EngineError, EngineResult};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// Town names: a plain, sturdy sans that reads from across the hall
/// (Arnd: the engraved capitals were too small and hard to see).
static LABEL_FONT: &[u8] = include_bytes!("../assets/fonts/AlegreyaSans-Medium.ttf");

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
    pub fn paint(&self, view: &MapView, half: f32, px: u32, places: Option<&Places>) -> Picture {
        let ppm = px as f64 / (2.0 * half as f64); // pixels per floor metre
        let s = view.scale() * ppm; // pixels per map unit
        let origin = view.centre - DVec2::splat(px as f64 * 0.5 / s);
        let labels = places.map(|p| town_labels(p, origin, DVec2::splat(px as f64 / s), s / ppm)).unwrap_or_default();
        let stone = Stone::new(px, px, ppm as f32, (0.0, 0.0));
        self.paint_area(origin, s, px, px, ppm as f32, &stone, &labels)
    }

    /// Paint the map from `origin` (the top-left corner, map units) at `s`
    /// pixels per map unit into a `w` x `h` picture. `ppm` (pixels per metre
    /// of the surface it lies on) sizes lines and lettering on the surface;
    /// `stone` (made for this picture's place on the surface) keeps the
    /// stone's grain continuous across tiles. `labels` are the towns to
    /// name ([`town_labels`]), worked out for the whole surface so tiles agree.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_area(&self, origin: DVec2, s: f64, w: u32, h: u32, ppm: f32, stone: &Stone, labels: &[TownLabel]) -> Picture {
        let mut pm = Pixmap::new(w, h).expect("map size");
        let (sea, land_c) = (tiny_skia::Color::from_rgba8(30, 54, 98, 255), tiny_skia::Color::from_rgba8(214, 197, 158, 255));
        pm.fill(sea);
        // Map point to pixel, for the copy of the world `shift` (-1, 0, 1).
        let to_px = |m: DVec2, shift: f64| -> (f32, f32) {
            let d = m + DVec2::new(shift, 0.0) - origin;
            ((d.x * s) as f32, (d.y * s) as f32)
        };
        let (wf, hf) = (w as f32, h as f32);
        let visible = |r: &Ring, shift: f64| {
            let (x0, y0) = to_px(r.lo, shift);
            let (x1, y1) = to_px(r.hi, shift);
            x1 >= -4.0 && y1 >= -4.0 && x0 <= wf + 4.0 && y0 <= hf + 4.0
        };
        // Outlines are cut to the picture (with a margin) before drawing:
        // zoomed in, a continent's outline runs millions of pixels out,
        // and the rasteriser then filled the whole sea as land.
        let (cx0, cy0, cx1, cy1) = (-64.0f32, -64.0f32, wf + 64.0, hf + 64.0);
        let path_of = |rings: &[Ring], close: bool| {
            let mut pb = PathBuilder::new();
            for shift in [-1.0, 0.0, 1.0] {
                for r in rings.iter().filter(|r| visible(r, shift)) {
                    let pts: Vec<(f32, f32)> = r.pts.iter().map(|p| to_px(*p, shift)).collect();
                    let pieces = if close { vec![clip_polygon(pts, (cx0, cy0, cx1, cy1))] } else { clip_line(&pts, (cx0, cy0, cx1, cy1)) };
                    for piece in pieces {
                        if piece.len() < 2 {
                            continue;
                        }
                        // Skip points closer than a third of a pixel: zoomed out,
                        // most of the outline collapses.
                        let mut last = piece[0];
                        pb.move_to(last.0, last.1);
                        for &q in &piece[1..] {
                            if (q.0 - last.0).abs() + (q.1 - last.1).abs() > 0.33 {
                                pb.line_to(q.0, q.1);
                                last = q;
                            }
                        }
                        if close {
                            pb.close();
                        }
                    }
                }
            }
            pb.finish()
        };
        // Close up, the finer 1:10m outlines.
        let data = if s > FINE_FROM { fine() } else { self };
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        let stroke = |w: f32| Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        // Line widths follow the surface (metres), not the picture size.
        let line_scale = (ppm / 58.0).clamp(0.5, 6.0);

        let land = path_of(&data.land, true);
        let lakes = path_of(&data.lakes, true);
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
        // The graticule: a line about every 150 pixels, at a round step.
        let step = graticule_step(150.0 * 360.0 / s);
        paint.set_color_rgba8(196, 160, 92, 90);
        let mut pb = PathBuilder::new();
        let lon0 = (-180.0f64 / step).floor() as i64;
        for k in lon0..=(180.0 / step).ceil() as i64 {
            let x = (k as f64 * step + 180.0) / 360.0;
            for shift in [-1.0, 0.0, 1.0] {
                let (a, _) = to_px(DVec2::new(x, 0.0), shift);
                if (-2.0..wf + 2.0).contains(&a) {
                    pb.move_to(a, 0.0);
                    pb.line_to(a, hf);
                }
            }
        }
        let mut lat = -80.0f64 - (-80.0f64).rem_euclid(step);
        while lat <= 80.0 {
            let (_, b) = to_px(project(lat, 0.0), 0.0);
            if (-2.0..hf + 2.0).contains(&b) {
                pb.move_to(0.0, b);
                pb.line_to(wf, b);
            }
            lat += step;
        }
        if let Some(p) = pb.finish() {
            pm.stroke_path(&p, &paint, &stroke(1.3 * line_scale), Transform::identity(), None);
        }
        // Rivers once the land is big enough to carry them.
        if s > RIVERS_FROM {
            if let Some(p) = path_of(&data.rivers, false) {
                paint.set_color_rgba8(58, 92, 136, 220);
                pm.stroke_path(&p, &paint, &stroke(1.4 * line_scale), Transform::identity(), None);
            }
        }
        for (p, wd) in [(&land, 2.0), (&lakes, 1.2)] {
            if let Some(p) = p {
                paint.set_color_rgba8(201, 158, 74, 255);
                pm.stroke_path(p, &paint, &stroke(wd * line_scale), Transform::identity(), None);
            }
        }
        let mut rgba = pm.take();
        stone.apply(&mut rgba);
        let mut pic = Picture { w, h, rgba };
        draw_towns(&mut pic, labels, |m| to_px(m, 0.0), ppm);
        pic
    }
}

/// A closed outline cut to a rectangle (Sutherland and Hodgman): the
/// parts outside run along the rectangle's edge instead.
fn clip_polygon(mut pts: Vec<(f32, f32)>, (x0, y0, x1, y1): (f32, f32, f32, f32)) -> Vec<(f32, f32)> {
    type Side = fn((f32, f32), f32) -> f32;
    let sides: [(Side, f32); 4] = [(|p, e| p.0 - e, x0), (|p, e| e - p.0, x1), (|p, e| p.1 - e, y0), (|p, e| e - p.1, y1)];
    for (inside, edge) in sides {
        if pts.is_empty() {
            break;
        }
        let mut out = Vec::with_capacity(pts.len());
        for i in 0..pts.len() {
            let (a, b) = (pts[(i + pts.len() - 1) % pts.len()], pts[i]);
            let (da, db) = (inside(a, edge), inside(b, edge));
            if (da >= 0.0) != (db >= 0.0) {
                let t = da / (da - db);
                out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
            if db >= 0.0 {
                out.push(b);
            }
        }
        pts = out;
    }
    pts
}

/// An open line cut to a rectangle: the runs of it that pass inside.
fn clip_line(pts: &[(f32, f32)], (x0, y0, x1, y1): (f32, f32, f32, f32)) -> Vec<Vec<(f32, f32)>> {
    let out_code = |p: (f32, f32)| (p.0 < x0) as u8 | ((p.0 > x1) as u8) << 1 | ((p.1 < y0) as u8) << 2 | ((p.1 > y1) as u8) << 3;
    let mut runs = Vec::new();
    let mut run: Vec<(f32, f32)> = Vec::new();
    for w in pts.windows(2) {
        // A segment wholly off one side is left out; the rest is drawn
        // (its ends may lie a little outside, which the picture cuts).
        if out_code(w[0]) & out_code(w[1]) != 0 {
            if run.len() > 1 {
                runs.push(std::mem::take(&mut run));
            }
            run.clear();
            continue;
        }
        if run.is_empty() {
            run.push(w[0]);
        }
        run.push(w[1]);
    }
    if run.len() > 1 {
        runs.push(run);
    }
    runs
}

/// Pixels per map unit from which the 1:10m outlines are used (about 10 km
/// a pixel) and rivers are drawn.
const FINE_FROM: f64 = 4000.0;
const RIVERS_FROM: f64 = 2500.0;

static WORLD10_BIN: &[u8] = include_bytes!("../assets/map/world10.bin");

/// The 1:10m map, read the first time a close look needs it.
fn fine() -> &'static WorldMap {
    static FINE: std::sync::OnceLock<WorldMap> = std::sync::OnceLock::new();
    FINE.get_or_init(|| WorldMap::parse(WORLD10_BIN).expect("assets/map/world10.bin is packed by tools/make_map.py"))
}

/// The round graticule step (degrees) at or above `want` degrees.
fn graticule_step(want: f64) -> f64 {
    [0.01, 0.05, 0.25, 1.0, 5.0, 10.0, 30.0].into_iter().find(|&s| s >= want).unwrap_or(30.0)
}

/// The stone itself, which stays put on the floor while the map moves:
/// cloudy veins in the cream, gold flecks in the lapis, fine scratches and
/// worn, darker patches (nothing is smooth, Engine rule 13). It depends
/// only on the place on the surface, so it is worked out once per patch
/// and kept: it was most of a painting's time (2 of 2.5 s for the wall).
pub struct Stone {
    w: u32,
    h: u32,
    /// Per pixel: brightness on cream, on lapis (x 1/180), and a pyrite fleck.
    k: Vec<[u8; 3]>,
}

impl Stone {
    /// The stone of a `w` x `h` picture at `ppm` pixels per metre whose
    /// corner lies `off` metres into the surface. Rows on every core.
    pub fn new(w: u32, h: u32, ppm: f32, off: (f32, f32)) -> Stone {
        let mut k = vec![[0u8; 3]; (w * h) as usize];
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let rows = (h as usize).div_ceil(cores).max(1);
        std::thread::scope(|sc| {
            for (band, chunk) in k.chunks_mut(rows * w as usize).enumerate() {
                sc.spawn(move || {
                    for (n, cell) in chunk.iter_mut().enumerate() {
                        let (x, y) = ((n % w as usize) as f32, (band * rows + n / w as usize) as f32);
                        // Metres on the surface.
                        let (fx, fy) = (off.0 + x / ppm, off.1 + y / ppm);
                        let cloud = fbm(fx * 0.9, fy * 0.9, 71);
                        let vein = (1.0 - (fbm(fx * 0.35, fy * 0.35, 72) * 9.0).sin().abs()).powf(6.0);
                        let grime = fbm(fx * 0.18, fy * 0.18, 73);
                        let scratch = noise(fx * 40.0, fy * 0.6, 74) * noise(fx * 0.6, fy * 40.0, 75);
                        let base = 0.86 + cloud * 0.24 - vein * 0.12 - (grime - 0.5).max(0.0) * 0.35 - scratch * 0.05;
                        // Pyrite flecks in the lapis.
                        let fleck = engine::rng::hash2i(76, (fx * 120.0) as i32, (fy * 120.0) as i32) & 0xffff < 90;
                        let q = |v: f32| (v * 180.0).clamp(0.0, 255.0) as u8;
                        *cell = [q(base), q(base + vein * 0.2), fleck as u8];
                    }
                });
            }
        });
        Stone { w, h, k }
    }

    fn apply(&self, rgba: &mut [u8]) {
        debug_assert_eq!(rgba.len(), (self.w * self.h * 4) as usize);
        for (px, k) in rgba.chunks_exact_mut(4).zip(&self.k) {
            let [r, g, b] = [px[0] as f32, px[1] as f32, px[2] as f32];
            let lapis = b > r + 25.0;
            let (f, add) = if lapis { (k[1] as f32 / 180.0, if k[2] == 1 { [120.0, 96.0, 40.0] } else { [0.0; 3] }) } else { (k[0] as f32 / 180.0, [0.0; 3]) };
            px[0] = (r * f + add[0]).clamp(0.0, 255.0) as u8;
            px[1] = (g * f + add[1]).clamp(0.0, 255.0) as u8;
            px[2] = (b * f + add[2]).clamp(0.0, 255.0) as u8;
            px[3] = 255;
        }
    }
}

/// A town to name on the map: where (map units), its name, and its
/// lettering's height on the surface (metres).
#[derive(Clone)]
pub struct TownLabel {
    pub at: DVec2,
    pub name: String,
    pub size: f32,
}

/// The least prominent rank of town shown when the whole world is
/// `metres` across on the surface: none on the whole wall, capitals and
/// world cities a little closer in, then ever smaller towns (Arnd: "major
/// cities on the map when its a bit more detailed").
fn ranks_shown(metres: f64) -> Option<u8> {
    [(30.0, None), (70.0, Some(1)), (160.0, Some(2)), (400.0, Some(3)), (1000.0, Some(4)), (3000.0, Some(6)), (9000.0, Some(7))]
        .into_iter()
        .find(|&(m, _)| metres < m)
        .map_or(Some(10), |(_, r)| r)
}

/// Dot radius and the gap kept round a name (metres on the surface).
const DOT_M: f32 = 0.026;
const LABEL_PAD_M: f32 = 0.03;

/// The towns to name in the window from `origin` (map units) `span` wide
/// and high, where one map unit is `metres` on the surface: the more
/// prominent first, and none whose name would overlap one already placed.
/// Work it out for the whole surface, so that every tile agrees.
pub fn town_labels(places: &Places, origin: DVec2, span: DVec2, metres: f64) -> Vec<TownLabel> {
    let Some(max_rank) = ranks_shown(metres) else {
        return Vec::new();
    };
    let font = FontRef::try_from_slice(LABEL_FONT).expect("label font");
    let unit_w = |name: &str| -> f32 {
        let f = font.as_scaled(PxScale::from(1.0));
        name.chars().map(|c| f.h_advance(f.glyph_id(c))).sum()
    };
    let mut cand: Vec<(u8, usize, DVec2)> = places
        .list
        .iter()
        .enumerate()
        .filter(|(_, t)| t.rank <= max_rank)
        .map(|(i, t)| (t.rank, i, DVec2::new((t.lon as f64 + 180.0) / 360.0, project(t.lat as f64, t.lon as f64).y)))
        .filter(|(_, _, m)| {
            let d = *m - origin;
            d.x >= 0.0 && d.y >= 0.0 && d.x <= span.x && d.y <= span.y
        })
        .collect();
    cand.sort_by_key(|c| (c.0, c.1));
    let mut placed: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut out = Vec::new();
    for (rank, i, m) in cand {
        let town = &places.list[i];
        let size = if rank <= 2 { 0.16 } else { 0.125 };
        let d = (m - origin) * metres;
        let (x, y) = (d.x as f32, d.y as f32);
        let rect = (
            x - DOT_M - LABEL_PAD_M,
            y - size * 0.6 - LABEL_PAD_M,
            x + DOT_M * 2.5 + unit_w(&town.name) * size + size * 0.3 + LABEL_PAD_M,
            y + size * 0.6 + LABEL_PAD_M,
        );
        if placed.iter().any(|r| rect.0 < r.2 && r.0 < rect.2 && rect.1 < r.3 && r.1 < rect.3) {
            continue;
        }
        placed.push(rect);
        out.push(TownLabel { at: m, name: town.name.clone(), size });
    }
    out
}

/// Ink dots and names for `labels`, a light halo under each name so it
/// reads on lapis and cream alike. `to_px` puts a map point in the picture.
fn draw_towns(pic: &mut Picture, labels: &[TownLabel], to_px: impl Fn(DVec2) -> (f32, f32), ppm: f32) {
    if labels.is_empty() {
        return;
    }
    let font = FontRef::try_from_slice(LABEL_FONT).expect("label font");
    let (w, h) = (pic.w as i32, pic.h as i32);
    let ink = [24.0f32, 16.0, 10.0];
    let halo = [236.0f32, 222.0, 188.0];
    let blend = |rgba: &mut [u8], x: i32, y: i32, c: [f32; 3], a: f32| {
        if x < 0 || y < 0 || x >= w || y >= h || a <= 0.0 {
            return;
        }
        let i = ((y * w + x) * 4) as usize;
        for k in 0..3 {
            rgba[i + k] = (rgba[i + k] as f32 * (1.0 - a) + c[k] * a) as u8;
        }
    };
    for l in labels {
        let (x, y) = to_px(l.at);
        let size = l.size * ppm;
        let r = DOT_M * ppm;
        let f = font.as_scaled(PxScale::from(size));
        let width: f32 = l.name.chars().map(|c| f.h_advance(f.glyph_id(c))).sum();
        // Off the picture: tiles draw only the names that touch them.
        if x + r * 2.5 + width + size < 0.0 || x - r - 2.0 > w as f32 || y + size < 0.0 || y - size > h as f32 {
            continue;
        }
        // The dot: ink with a cream ring.
        let ri = (r + 2.0).ceil() as i32;
        let (cx, cy) = (x.floor() as i32, y.floor() as i32);
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                let (px, py) = (cx + dx, cy + dy);
                let d = ((px as f32 + 0.5 - x).powi(2) + (py as f32 + 0.5 - y).powi(2)).sqrt();
                blend(&mut pic.rgba, px, py, halo, (r + 1.6 - d).clamp(0.0, 1.0) * 0.8);
                blend(&mut pic.rgba, px, py, ink, (r - d).clamp(0.0, 1.0));
            }
        }
        // The name: its coverage, then a plaque and the ink.
        let x0 = x + r * 2.5;
        let baseline = y + (f.ascent() + f.descent()) * 0.5;
        let (bw, bh) = (width.ceil() as i32 + 10, (size * 1.6).ceil() as i32 + 10);
        let (bx, by) = (x0.floor() as i32 - 5, (baseline - f.ascent()).floor() as i32 - 5);
        let mut cov = vec![0.0f32; (bw * bh) as usize];
        let mut pen = x0;
        for c in l.name.chars() {
            let id = f.glyph_id(c);
            let glyph = id.with_scale_and_position(PxScale::from(size), ab_glyph::point(pen, baseline));
            pen += f.h_advance(id);
            if let Some(o) = font.outline_glyph(glyph) {
                let b = o.px_bounds();
                o.draw(|gx, gy, v| {
                    let (px, py) = (b.min.x as i32 + gx as i32 - bx, b.min.y as i32 + gy as i32 - by);
                    if px >= 0 && py >= 0 && px < bw && py < bh {
                        let i = (py * bw + px) as usize;
                        cov[i] = (cov[i] + v).min(1.0);
                    }
                });
            }
        }
        // A cream plaque with a brown edge under the name, so it reads
        // on lapis, on cream and across rivers alike.
        let (pad, rad) = (size * 0.15, size * 0.25);
        let (l0, t0) = (x0 - pad, baseline - f.ascent() - pad * 0.5);
        let (l1, t1) = (x0 + width + pad, baseline - f.descent() + pad * 0.5);
        let (pl, pt, pr, pb) = (l0.floor() as i32 - 1, t0.floor() as i32 - 1, l1.ceil() as i32 + 1, t1.ceil() as i32 + 1);
        for py in pt..=pb {
            for px in pl..=pr {
                let (qx, qy) = (px as f32 + 0.5, py as f32 + 0.5);
                // Distance outside the rounded box (negative inside).
                let dx = (l0 + rad - qx).max(qx - (l1 - rad)).max(0.0);
                let dy = (t0 + rad - qy).max(qy - (t1 - rad)).max(0.0);
                let d = (dx * dx + dy * dy).sqrt() - rad;
                blend(&mut pic.rgba, px, py, [96.0, 66.0, 34.0], (0.5 - d).clamp(0.0, 1.0) * 0.9);
                blend(&mut pic.rgba, px, py, halo, (-0.9 - d).clamp(0.0, 1.0) * 0.92);
            }
        }
        for py in 0..bh {
            for px in 0..bw {
                blend(&mut pic.rgba, bx + px, by + py, ink, cov[(py * bw + px) as usize]);
            }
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
    fn an_outline_far_bigger_than_the_picture_is_cut_to_it() {
        let big = vec![(-1e6, -1e6), (1e6, -1e6), (1e6, 1e6), (-1e6, 1e6)];
        let c = clip_polygon(big, (0.0, 0.0, 10.0, 10.0));
        assert!(c.iter().all(|p| (0.0..=10.0).contains(&p.0) && (0.0..=10.0).contains(&p.1)), "{c:?}");
        let runs = clip_line(&[(-50.0, 5.0), (-40.0, 5.0), (5.0, 5.0), (50.0, 5.0)], (0.0, 0.0, 10.0, 10.0));
        assert_eq!(runs, vec![vec![(-40.0, 5.0), (5.0, 5.0), (50.0, 5.0)]]);
    }

    #[test]
    fn towns_are_named_only_closer_in_and_their_names_never_overlap() {
        let places = Places::load().expect("places.bin");
        let world = DVec2::new(1.0, 0.8);
        // The whole world on a 20 m wall: no names yet.
        assert!(town_labels(&places, DVec2::ZERO, world, 20.0).is_empty());
        // Europe on a wall that is 300 m to the world: some names, apart.
        let (origin, span) = (DVec2::new(0.47, 0.3), DVec2::new(0.1, 0.08));
        let names = town_labels(&places, origin, span, 300.0);
        assert!(names.len() >= 5, "{}", names.len());
        assert!(names.iter().any(|n| n.name == "Paris"), "capitals first");
        for (i, a) in names.iter().enumerate() {
            for b in &names[i + 1..] {
                let d = (a.at - b.at) * 300.0;
                assert!(d.x.abs() > 0.05 || d.y.abs() > 0.1, "{} and {} overlap", a.name, b.name);
            }
        }
    }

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
        let pic = m.paint(&v, 14.0, 64, None);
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
