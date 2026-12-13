//! Decoding pictures at the size a wall needs.
//!
//! Three tiers: 256 px and 1024 px on the long side come from a disk cache
//! (made on first sight, from one decode), full resolution is decoded from
//! the original each time it is needed and never cached. EXIF orientation
//! is applied, so every result is upright.

use crate::library::Kind;
use image::{DynamicImage, RgbaImage};
use std::path::{Path, PathBuf};

/// Long side of each cached tier, in pixels.
pub const TIERS: [u32; 2] = [256, 1024];
/// GPUs sample at most this many pixels a side (wgpu's default limit).
pub const MAX_SIDE: u32 = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    Small,
    Large,
    Full,
}

impl Tier {
    pub fn long_side(self) -> u32 {
        match self {
            Tier::Small => TIERS[0],
            Tier::Large => TIERS[1],
            Tier::Full => MAX_SIDE,
        }
    }
}

/// Decode the whole picture, upright.
pub fn decode(path: &Path, kind: Kind) -> Result<RgbaImage, String> {
    match kind {
        Kind::Heic => {
            let im = heif_oxide::decode_file(path).map_err(|e| format!("HEIC decode failed: {e:?}"))?;
            let rgba = im.to_rgba8();
            RgbaImage::from_raw(im.width, im.height, rgba).ok_or_else(|| "HEIC decode gave a wrong buffer size".into())
        }
        Kind::Photo => {
            let reader = image::ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
            let mut decoder = reader.into_decoder().map_err(|e| format!("cannot decode: {e}"))?;
            let orientation = image::ImageDecoder::orientation(&mut decoder).ok();
            let mut im = DynamicImage::from_decoder(decoder).map_err(|e| format!("cannot decode: {e}"))?;
            if let Some(o) = orientation {
                im.apply_orientation(o);
            }
            Ok(im.to_rgba8())
        }
        // A video's poster: the frame the system's file browser shows, or
        // else its first frame from our own decoder.
        Kind::Video => crate::poster::grab(path, TIERS[1]).or_else(|shell| {
            let turn = crate::mov::read(path).map(|v| v.turn).unwrap_or(0);
            crate::video::first_frame(path, turn).map_err(|own| format!("{shell}; {own}"))
        }),
    }
}

/// Shrink so the long side is at most `long`.
pub fn fit(im: &RgbaImage, long: u32) -> RgbaImage {
    let (w, h) = im.dimensions();
    if w.max(h) <= long {
        return im.clone();
    }
    let s = long as f32 / w.max(h) as f32;
    let (nw, nh) = (((w as f32 * s).round() as u32).max(1), ((h as f32 * s).round() as u32).max(1));
    image::imageops::resize(im, nw, nh, image::imageops::FilterType::Triangle)
}

/// Where a cached tier of a file lives.
pub fn cache_path(cache: &Path, rel: &Path, bytes: u64, time: i64, tier: Tier) -> PathBuf {
    let key = format!("{}|{bytes}|{time}", crate::index::key(rel));
    let h = crate::index::fnv(key.as_bytes());
    cache.join("thumbs").join(format!("{:02x}", h & 0xff)).join(format!("{h:016x}_{}.jpg", tier.long_side()))
}

/// A picture at `tier`: from the disk cache when it is there; otherwise
/// decoded, and both cached tiers written on the way.
pub fn load(path: &Path, kind: Kind, cache: &Path, rel: &Path, bytes: u64, time: i64, tier: Tier) -> Result<RgbaImage, String> {
    if tier != Tier::Full {
        let p = cache_path(cache, rel, bytes, time, tier);
        if p.exists() {
            match image::open(&p) {
                Ok(im) => return Ok(im.to_rgba8()),
                // A broken cache file is rebuilt below, never shown.
                Err(_) => {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
    let full = decode(path, kind)?;
    let mut wanted = None;
    for t in [Tier::Large, Tier::Small] {
        let small = fit(&full, t.long_side());
        let p = cache_path(cache, rel, bytes, time, t);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create cache folder: {e}"))?;
        }
        DynamicImage::ImageRgba8(small.clone())
            .to_rgb8()
            .save_with_format(&p, image::ImageFormat::Jpeg)
            .map_err(|e| format!("cannot write cache {}: {e}", p.display()))?;
        if t == tier {
            wanted = Some(small);
        }
    }
    Ok(match wanted {
        Some(im) => im,
        None => fit(&full, MAX_SIDE),
    })
}
