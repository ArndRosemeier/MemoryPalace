//! Pictures painted for the console: engraved brass name plates and enamel
//! gauge faces. Pixels only (RGBA), so they can be tested without a GPU;
//! `console.rs` puts them on meshes.
//!
//! Nothing here is smooth: brass is brushed, stained and worn at the
//! edges; enamel is crazed and yellowed. Every plate gets the same wear
//! from its text (seeded), so a plate looks the same each time it is drawn.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use engine::rng::{hash2i, SplitMix64};

pub(crate) static PLATE_FONT: &[u8] = include_bytes!("../assets/fonts/Cinzel-Medium.ttf");

/// An RGBA picture.
#[derive(Clone)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    fn new(w: u32, h: u32) -> Picture {
        Picture { w, h, rgba: vec![0; (w * h * 4) as usize] }
    }
    fn put(&mut self, x: i32, y: i32, c: [f32; 3], a: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || a <= 0.0 {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        for (px, ck) in self.rgba[i..i + 3].iter_mut().zip(c) {
            let old = *px as f32 / 255.0;
            *px = ((old + (ck - old) * a.min(1.0)).clamp(0.0, 1.0) * 255.0) as u8;
        }
        self.rgba[i + 3] = 255;
    }
    fn get(&self, x: u32, y: u32) -> [f32; 3] {
        let i = ((y * self.w + x) * 4) as usize;
        [self.rgba[i] as f32 / 255.0, self.rgba[i + 1] as f32 / 255.0, self.rgba[i + 2] as f32 / 255.0]
    }
}

/// Smooth value noise in 0..1 (bilinear over hashed lattice points).
pub(crate) fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let h = |i: i32, j: i32| (hash2i(seed, i, j) & 0xffff) as f32 / 65535.0;
    let (i, j) = (x0 as i32, y0 as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(fx), s(fy));
    let a = h(i, j) + (h(i + 1, j) - h(i, j)) * sx;
    let b = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * sx;
    a + (b - a) * sy
}

pub(crate) fn fbm(x: f32, y: f32, seed: u32) -> f32 {
    (noise(x, y, seed) * 0.55 + noise(x * 2.1, y * 2.1, seed + 1) * 0.3 + noise(x * 4.3, y * 4.3, seed + 2) * 0.15).clamp(0.0, 1.0)
}

fn seed_of(text: &str) -> u64 {
    crate::index::fnv(text.as_bytes())
}

/// What a plate shows besides its text.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    None,
    /// The palace has opened this folder before: a small engraved star.
    Known,
    /// The library open now: a star in a ring.
    Current,
    /// The way up: an engraved chevron instead of text.
    Up,
    /// A folder that cannot be read: dark red enamel.
    Problem,
}

pub const PLATE_W: u32 = 640;
pub const PLATE_H: u32 = 96;

/// Brushed, worn brass, a bevelled border and two rivets.
fn brass_ground(p: &mut Picture, seed: u64, problem: bool) {
    let mut rng = SplitMix64::new(seed);
    let s = (seed & 0xffff) as u32;
    let (w, h) = (p.w as f32, p.h as f32);
    for y in 0..p.h {
        for x in 0..p.w {
            let (fx, fy) = (x as f32, y as f32);
            // Brushed along the plate, with patches of tarnish.
            let brush = noise(fx * 0.02, fy * 0.9, s) * 0.12;
            let tarnish = fbm(fx / 90.0, fy / 40.0, s + 11);
            let base = if problem { [0.36, 0.07, 0.06] } else { [0.72, 0.52, 0.24] };
            let dark = if problem { [0.18, 0.03, 0.03] } else { [0.42, 0.28, 0.1] };
            let t = ((tarnish - 0.45) * 2.2).clamp(0.0, 1.0) * 0.8;
            let mut c = [0.0; 3];
            for k in 0..3 {
                c[k] = base[k] + (dark[k] - base[k]) * t + brush - 0.06;
            }
            // Verdigris in a few spots near the edges.
            let edge = (fx.min(w - fx) / 18.0).min(fy.min(h - fy) / 8.0).min(1.0);
            let green = ((fbm(fx / 25.0, fy / 25.0, s + 23) - 0.7) * 4.0).clamp(0.0, 1.0) * (1.0 - edge);
            if !problem {
                c = [c[0] + (0.32 - c[0]) * green, c[1] + (0.46 - c[1]) * green, c[2] + (0.36 - c[2]) * green];
            }
            // A bevelled border: light on the top-left rim, dark on the bottom-right.
            let rim = 5.0;
            let shade = if fx < rim || fy < rim {
                0.16
            } else if fx > w - rim - 1.0 || fy > h - rim - 1.0 {
                -0.2
            } else if fx < rim + 2.0 || fy < rim + 2.0 || fx > w - rim - 3.0 || fy > h - rim - 3.0 {
                -0.1
            } else {
                0.0
            };
            p.put(x as i32, y as i32, [c[0] + shade, c[1] + shade, c[2] + shade * 0.8], 1.0);
        }
    }
    // Scratches: thin light lines at random angles.
    for _ in 0..14 {
        let (x0, y0) = (rng.unit() * w, rng.unit() * h);
        let ang = (rng.unit() - 0.5) * 0.6;
        let len = 8.0 + rng.unit() * 50.0;
        for k in 0..len as i32 {
            let (x, y) = (x0 + k as f32 * ang.cos(), y0 + k as f32 * ang.sin());
            let c = p.get((x as u32).min(p.w - 1), (y as u32).min(p.h - 1));
            p.put(x as i32, y as i32, [c[0] + 0.14, c[1] + 0.12, c[2] + 0.08], 0.5);
        }
    }
    // Rivets at both ends.
    for cx in [16.0, w - 17.0] {
        disc(p, cx, h * 0.5, 6.0, if problem { [0.5, 0.12, 0.1] } else { [0.82, 0.62, 0.32] }, true);
    }
}

/// A filled disc, shaded like a dome when `dome`.
fn disc(p: &mut Picture, cx: f32, cy: f32, r: f32, c: [f32; 3], dome: bool) {
    for y in (cy - r - 1.0) as i32..=(cy + r + 1.0) as i32 {
        for x in (cx - r - 1.0) as i32..=(cx + r + 1.0) as i32 {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            let a = (r + 0.5 - d).clamp(0.0, 1.0);
            let lit = if dome { ((-dx - dy) / (r * 2.0)) * 0.3 } else { 0.0 };
            p.put(x, y, [c[0] + lit, c[1] + lit, c[2] + lit * 0.8], a);
        }
    }
}

/// Cut into the surface: dark in the groove, a light lip below it.
fn engrave_mask(p: &mut Picture, mask: &[f32], deep: [f32; 3]) {
    let (w, h) = (p.w as usize, p.h as usize);
    for y in 0..h {
        for x in 0..w {
            let m = mask[y * w + x];
            let above = if y > 1 { mask[(y - 2) * w + x] } else { 0.0 };
            if m > 0.0 {
                p.put(x as i32, y as i32, deep, m * 0.92);
            } else if above > 0.0 {
                let c = p.get(x as u32, y as u32);
                p.put(x as i32, y as i32, [c[0] + 0.18, c[1] + 0.15, c[2] + 0.1], above * 0.6);
            }
        }
    }
}

/// Text laid into a mask, shrunk to fit `max_w` (down to a minimum size,
/// then shortened with an ellipsis).
fn text_mask(mask: &mut [f32], w: u32, h: u32, text: &str, x0: f32, max_w: f32) {
    let font = FontRef::try_from_slice(PLATE_FONT).expect("plate font");
    let mut size = h as f32 * 0.62;
    let width = |s: &str, size: f32| -> f32 {
        let f = font.as_scaled(PxScale::from(size));
        s.chars().map(|c| f.h_advance(f.glyph_id(c))).sum()
    };
    let mut shown = text.to_string();
    while width(&shown, size) > max_w && size > h as f32 * 0.32 {
        size -= 1.0;
    }
    while width(&shown, size) > max_w && shown.chars().count() > 2 {
        let mut c: Vec<char> = shown.trim_end_matches('…').chars().collect();
        c.pop();
        shown = c.into_iter().collect::<String>() + "…";
    }
    let f = font.as_scaled(PxScale::from(size));
    let mut x = x0 + (max_w - width(&shown, size)).max(0.0) * 0.5;
    let baseline = h as f32 * 0.5 + (f.ascent() + f.descent()) * 0.5;
    for c in shown.chars() {
        let id = f.glyph_id(c);
        let glyph = id.with_scale_and_position(PxScale::from(size), ab_glyph::point(x, baseline));
        x += f.h_advance(id);
        if let Some(outline) = font.outline_glyph(glyph) {
            let b = outline.px_bounds();
            outline.draw(|gx, gy, v| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                    let i = (py as u32 * w + px as u32) as usize;
                    mask[i] = (mask[i] + v).min(1.0);
                }
            });
        }
    }
}

fn star_mask(mask: &mut [f32], w: u32, cx: f32, cy: f32, r: f32, ring: bool) {
    let h = mask.len() as u32 / w;
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            let a = dy.atan2(dx);
            // A five-pointed star: radius swings between r and r * 0.45.
            let k = ((a * 5.0 / 2.0 + std::f32::consts::FRAC_PI_2 * 5.0 / 2.0).cos().abs()).powf(3.0);
            let edge = r * (0.45 + 0.55 * k);
            let mut v = (edge - d + 0.5).clamp(0.0, 1.0);
            if ring {
                v = v.max((1.6 - (d - r * 1.45).abs()).clamp(0.0, 1.0));
            }
            let i = (y * w + x) as usize;
            mask[i] = mask[i].max(v);
        }
    }
}

fn chevron_mask(mask: &mut [f32], w: u32, h: u32) {
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.55);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            // Two strokes meeting at the top: |dx| * 0.9 + dy = 0, 9 px thick.
            let d = (dx.abs() * 0.9 + dy) / (1.0f32 + 0.81).sqrt();
            let v = (4.5 - d.abs()).clamp(0.0, 1.0) * f32::from(dx.abs() < h as f32 * 0.42 && dy > -(h as f32) * 0.32);
            // A shaft below the point.
            let shaft = (4.0 - dx.abs()).clamp(0.0, 1.0) * f32::from(dy > -(h as f32) * 0.25 && dy < h as f32 * 0.3);
            let i = (y * w + x) as usize;
            mask[i] = mask[i].max(v).max(shaft);
        }
    }
}

/// An engraved brass name plate.
pub fn plate(text: &str, mark: Mark) -> Picture {
    let (w, h) = (PLATE_W, PLATE_H);
    let mut p = Picture::new(w, h);
    let problem = mark == Mark::Problem;
    brass_ground(&mut p, seed_of(text) ^ 0x5eed, problem);
    let mut mask = vec![0.0f32; (w * h) as usize];
    match mark {
        Mark::Up => chevron_mask(&mut mask, w, h),
        _ => {
            let star_space = 46.0;
            if matches!(mark, Mark::Known | Mark::Current) {
                star_mask(&mut mask, w, 48.0, h as f32 * 0.5, 11.0, mark == Mark::Current);
            }
            text_mask(&mut mask, w, h, text, 30.0 + star_space, w as f32 - 60.0 - star_space * 2.0);
        }
    }
    let deep = if problem { [0.95, 0.85, 0.7] } else { [0.07, 0.045, 0.02] };
    engrave_mask(&mut p, &mask, deep);
    p
}

/// What a gauge face shows in its middle instead of a word.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dial {
    /// How many pictures: a framed picture, a log scale 1 to 100 000.
    Pictures,
    /// Looking for changes: a magnifying glass, a plain 0 to 10 scale.
    Search,
    /// Frames a second (settings machine): a film strip, 0 to 240 in tens.
    Frames,
}

pub const FACE: u32 = 256;
/// The needle's sweep: from -135 degrees (left, low) to +135 (right, high).
pub const SWEEP_DEG: f32 = 270.0;

/// A yellowed enamel gauge face with ticks and a picture in the middle.
pub fn gauge_face(dial: Dial) -> Picture {
    let n = FACE;
    let mut p = Picture::new(n, n);
    let c = n as f32 * 0.5;
    let s = dial as u32 * 31 + 7;
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - c, y as f32 - c);
            let d = (dx * dx + dy * dy).sqrt() / c;
            let age = fbm(x as f32 / 40.0, y as f32 / 40.0, s);
            // Crazing: fine dark cracks where a noise crosses its middle.
            let craze = (1.0 - ((noise(x as f32 / 9.0, y as f32 / 9.0, s + 5) - 0.5).abs() * 40.0)).clamp(0.0, 1.0) * 0.12;
            let mut col = [0.9 - age * 0.12 - craze, 0.85 - age * 0.16 - craze, 0.72 - age * 0.22 - craze];
            // Darker towards the rim, as under a bezel.
            let rim = ((d - 0.86) * 6.0).clamp(0.0, 1.0) * 0.35;
            col = [col[0] - rim, col[1] - rim, col[2] - rim];
            p.put(x as i32, y as i32, col, 1.0);
        }
    }
    let ink = [0.1, 0.08, 0.07];
    // Ticks round the sweep: long ones on the decades, short between.
    let ticks = match dial {
        Dial::Pictures => 25,
        Dial::Search => 20,
        Dial::Frames => 24,
    };
    for t in 0..=ticks {
        let f = t as f32 / ticks as f32;
        let long = match dial {
            Dial::Pictures => t % 5 == 0,
            Dial::Search => t % 2 == 0,
            Dial::Frames => t % 6 == 0,
        };
        let a = (-SWEEP_DEG * 0.5 + SWEEP_DEG * f).to_radians();
        let (r0, r1) = if long { (0.66, 0.84) } else { (0.74, 0.84) };
        let width = if long { 2.2 } else { 1.2 };
        line(&mut p, c + a.sin() * c * r0, c - a.cos() * c * r0, c + a.sin() * c * r1, c - a.cos() * c * r1, width, ink);
    }
    // A red zone at the top of the scale (not on the frames gauge: fast is good there).
    for k in 0..if dial == Dial::Frames { 0 } else { 60 } {
        let f = 0.85 + 0.15 * k as f32 / 59.0;
        let a = (-SWEEP_DEG * 0.5 + SWEEP_DEG * f).to_radians();
        disc(&mut p, c + a.sin() * c * 0.88, c - a.cos() * c * 0.88, 2.2, [0.62, 0.1, 0.08], false);
    }
    match dial {
        Dial::Pictures => {
            // A little framed picture: a frame, a mountain and a sun.
            let (x0, y0, x1, y1) = (c - 26.0, c + 22.0, c + 26.0, c + 62.0);
            for (ax, ay, bx, by) in [(x0, y0, x1, y0), (x1, y0, x1, y1), (x1, y1, x0, y1), (x0, y1, x0, y0)] {
                line(&mut p, ax, ay, bx, by, 3.0, ink);
            }
            line(&mut p, x0 + 4.0, y1 - 4.0, c - 6.0, y0 + 14.0, 2.0, ink);
            line(&mut p, c - 6.0, y0 + 14.0, x1 - 4.0, y1 - 4.0, 2.0, ink);
            disc(&mut p, x1 - 11.0, y0 + 10.0, 4.0, ink, false);
        }
        Dial::Search => {
            ring(&mut p, c - 6.0, c + 36.0, 15.0, 3.0, ink);
            line(&mut p, c + 5.0, c + 47.0, c + 22.0, c + 64.0, 5.0, ink);
        }
        Dial::Frames => {
            // A strip of film: two rails with sprocket holes, three frames.
            let (x0, x1, y0, y1) = (c - 34.0, c + 34.0, c + 26.0, c + 58.0);
            for y in [y0, y1] {
                line(&mut p, x0, y, x1, y, 3.0, ink);
            }
            for k in 0..4 {
                let x = x0 + 68.0 * k as f32 / 3.0;
                line(&mut p, x, y0 + 7.0, x, y1 - 7.0, 2.0, ink);
            }
            for k in 0..7 {
                let x = x0 + 4.0 + 60.0 * k as f32 / 6.0;
                disc(&mut p, x, y0 + 3.5, 1.6, ink, false);
                disc(&mut p, x, y1 - 3.5, 1.6, ink, false);
            }
        }
    }
    p
}

fn line(p: &mut Picture, ax: f32, ay: f32, bx: f32, by: f32, width: f32, c: [f32; 3]) {
    let (lo_x, hi_x) = (ax.min(bx) - width - 1.0, ax.max(bx) + width + 1.0);
    let (lo_y, hi_y) = (ay.min(by) - width - 1.0, ay.max(by) + width + 1.0);
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    for y in lo_y as i32..=hi_y as i32 {
        for x in lo_x as i32..=hi_x as i32 {
            let t = (((x as f32 - ax) * dx + (y as f32 - ay) * dy) / len2).clamp(0.0, 1.0);
            let (qx, qy) = (ax + dx * t - x as f32, ay + dy * t - y as f32);
            let d = (qx * qx + qy * qy).sqrt();
            p.put(x, y, c, (width * 0.5 + 0.5 - d).clamp(0.0, 1.0));
        }
    }
}

fn ring(p: &mut Picture, cx: f32, cy: f32, r: f32, width: f32, c: [f32; 3]) {
    for y in (cy - r - width) as i32..=(cy + r + width) as i32 {
        for x in (cx - r - width) as i32..=(cx + r + width) as i32 {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            p.put(x, y, c, (width * 0.5 + 0.5 - (d - r).abs()).clamp(0.0, 1.0));
        }
    }
}

/// Where the needle points (degrees from straight up, clockwise) for a
/// number of pictures on the log scale (1 at the left end, 100 000 at the right).
pub fn pictures_angle(count: usize) -> f32 {
    let f = ((count.max(1) as f32).log10() / 5.0).clamp(0.0, 1.0);
    -SWEEP_DEG * 0.5 + SWEEP_DEG * f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plates_are_opaque_and_the_same_every_time() {
        let a = plate("2019-05 Lisbon", Mark::Known);
        assert_eq!((a.w, a.h), (PLATE_W, PLATE_H));
        assert!(a.rgba.chunks(4).all(|px| px[3] == 255));
        assert_eq!(a.rgba, plate("2019-05 Lisbon", Mark::Known).rgba);
        // The text is cut in: the middle holds dark engraving.
        let dark = a.rgba.chunks(4).filter(|px| px[0] < 70).count();
        assert!(dark > 500, "{dark} dark pixels");
    }

    #[test]
    fn the_pictures_gauge_reads_on_a_log_scale() {
        assert_eq!(pictures_angle(0), -135.0);
        assert!((pictures_angle(1000) - (-135.0 + 270.0 * 0.6)).abs() < 1e-3);
        assert_eq!(pictures_angle(10_000_000), 135.0);
    }
}
