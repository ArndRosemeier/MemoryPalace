//! What a video file says about itself: picture size as shown (after the
//! track's turn), when it was taken, and where. Reads only the `moov`
//! header of MOV and MP4 files, skipping the media data by its size.
//!
//! Own code, kept small: the `mp4` crate stops on Apple's QuickTime files
//! (no `ftyp`, version 1 sound descriptions), the iPhone videos this app
//! must read. Docs: QuickTime File Format (Apple), ISO/IEC 14496-12.

use crate::library::days_from_civil;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// A video's facts; `None` where the file does not say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MovInfo {
    /// Picture size as shown: a portrait phone video is taller than wide.
    pub width: u32,
    pub height: u32,
    /// Capture time in local seconds since 1970, like EXIF times (Apple's
    /// own `creationdate` key, else the movie header's UTC time).
    pub time: Option<i64>,
    /// Where it was taken (Apple's ISO 6709 location key).
    pub gps: Option<(f64, f64)>,
    pub seconds: Option<f64>,
    /// Quarter turns clockwise that show the stored frames upright (an
    /// iPhone held upright records on its side: 1).
    pub turn: u8,
}

/// Seconds between 1904-01-01 (QuickTime's epoch) and 1970-01-01.
const QT_EPOCH: i64 = 2_082_844_800;
/// Headers larger than this are not believed (a broken file).
const MAX_MOOV: u64 = 64 << 20;

pub fn read(path: &Path) -> Result<MovInfo, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    // Find moov among the top-level boxes (mdat may come first).
    let mut at = 0u64;
    while at + 8 <= len {
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let mut head = [0u8; 16];
        f.read_exact(&mut head[..8]).map_err(|e| e.to_string())?;
        let mut size = u32::from_be_bytes(head[0..4].try_into().unwrap()) as u64;
        let kind: [u8; 4] = head[4..8].try_into().unwrap();
        let mut header = 8;
        if size == 1 {
            f.read_exact(&mut head[8..16]).map_err(|e| e.to_string())?;
            size = u64::from_be_bytes(head[8..16].try_into().unwrap());
            header = 16;
        } else if size == 0 {
            size = len - at;
        }
        if size < header {
            return Err("broken video file (a box smaller than its header)".into());
        }
        if &kind == b"moov" {
            let body = size - header;
            if body > MAX_MOOV {
                return Err("video header too large".into());
            }
            let mut moov = vec![0u8; body as usize];
            f.read_exact(&mut moov).map_err(|e| format!("video header cut short: {e}"))?;
            return parse_moov(&moov);
        }
        at = at.saturating_add(size);
    }
    Err("not a video file this app can read (no moov header)".into())
}

/// The boxes inside `data`: (type, body).
fn boxes(data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        if at + 8 > data.len() {
            return None;
        }
        let mut size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        let kind = &data[at + 4..at + 8];
        let mut header = 8;
        if size == 1 {
            if at + 16 > data.len() {
                return None;
            }
            size = u64::from_be_bytes(data[at + 8..at + 16].try_into().unwrap()) as usize;
            header = 16;
        } else if size == 0 {
            size = data.len() - at;
        }
        if size < header || size > data.len() - at {
            return None;
        }
        let body = &data[at + header..at + size];
        at += size;
        Some((kind, body))
    })
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).find(|(k, _)| k == kind).map(|(_, b)| b)
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

pub fn parse_moov(moov: &[u8]) -> Result<MovInfo, String> {
    let mut info = MovInfo::default();
    if let Some(mvhd) = child(moov, b"mvhd") {
        let (ctime, scale, dur) = if mvhd.first() == Some(&1) {
            (be64(mvhd, 4), be32(mvhd, 20), be64(mvhd, 24))
        } else {
            (be32(mvhd, 4).map(u64::from), be32(mvhd, 12), be32(mvhd, 16).map(u64::from))
        };
        // 0 means not set; cameras without a clock write that.
        info.time = ctime.filter(|&t| t > QT_EPOCH as u64).map(|t| t as i64 - QT_EPOCH);
        if let (Some(s), Some(d)) = (scale, dur) {
            if s > 0 {
                info.seconds = Some(d as f64 / s as f64);
            }
        }
    }
    for (kind, trak) in boxes(moov) {
        if kind != b"trak" {
            continue;
        }
        let video = child(trak, b"mdia").and_then(|m| child(m, b"hdlr")).is_some_and(|h| h.get(8..12) == Some(b"vide"));
        let Some(tkhd) = child(trak, b"tkhd").filter(|_| video) else { continue };
        // Version 1 has 64-bit times: 12 more bytes before the matrix.
        let m = if tkhd.first() == Some(&1) { 52 } else { 40 };
        let (Some(a), Some(b), Some(w), Some(h)) = (be32(tkhd, m), be32(tkhd, m + 4), be32(tkhd, m + 36), be32(tkhd, m + 40)) else {
            continue;
        };
        let (a, b) = (a as i32, b as i32);
        let (mut w, mut h) = (w >> 16, h >> 16);
        // The matrix's first column says where the frame's x axis goes:
        // down (b > 0) is a quarter turn clockwise (checked against
        // ffmpeg's autorotation on an iPhone video), left is half a turn.
        let turn = match (a.signum(), b.signum()) {
            (0, 1) => 1,
            (-1, 0) => 2,
            (0, -1) => 3,
            _ => 0,
        };
        if turn % 2 == 1 {
            std::mem::swap(&mut w, &mut h);
        }
        if w > 0 && h > 0 {
            info.width = w;
            info.height = h;
            info.turn = turn;
            break;
        }
    }
    if let Some(meta) = child(moov, b"meta") {
        let keys = apple_keys(meta);
        if let Some(t) = keys.iter().find(|(k, _)| k == "com.apple.quicktime.creationdate").and_then(|(_, v)| local_time(v)) {
            info.time = Some(t);
        }
        info.gps = keys.iter().find(|(k, _)| k == "com.apple.quicktime.location.ISO6709").and_then(|(_, v)| iso6709(v));
    }
    if info.width == 0 {
        return Err("the video has no picture track".into());
    }
    Ok(info)
}

/// QuickTime metadata: `keys` names, `ilst` values (text ones only).
fn apple_keys(meta: &[u8]) -> Vec<(String, String)> {
    let mut names = Vec::new();
    if let Some(keys) = child(meta, b"keys") {
        // version/flags, count, then (size, namespace, name) entries.
        let mut at = 8;
        while let Some(size) = be32(keys, at) {
            let size = size as usize;
            if size < 8 || at + size > keys.len() {
                break;
            }
            names.push(String::from_utf8_lossy(&keys[at + 8..at + size]).into_owned());
            at += size;
        }
    }
    let mut out = Vec::new();
    if let Some(ilst) = child(meta, b"ilst") {
        for (kind, item) in boxes(ilst) {
            let index = u32::from_be_bytes(kind.try_into().unwrap_or([0; 4])) as usize;
            let Some(name) = index.checked_sub(1).and_then(|i| names.get(i)) else { continue };
            // data: type (1 = UTF-8), locale, value.
            if let Some(data) = child(item, b"data") {
                if be32(data, 0) == Some(1) {
                    out.push((name.clone(), String::from_utf8_lossy(data.get(8..).unwrap_or_default()).into_owned()));
                }
            }
        }
    }
    out
}

/// "2024-05-01T19:45:32+0200" as local seconds (the zone is dropped, as
/// EXIF times have none).
pub fn local_time(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?);
    let sec = n(17..19).unwrap_or(0);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + sec)
}

/// "+48.8935+008.7012+290.000/" as (latitude, longitude).
pub fn iso6709(s: &str) -> Option<(f64, f64)> {
    let s = s.trim().trim_end_matches('/');
    let mut cuts: Vec<usize> = s.char_indices().filter(|&(i, c)| i > 0 && (c == '+' || c == '-')).map(|(i, _)| i).collect();
    cuts.push(s.len());
    let lat: f64 = s.get(..cuts[0])?.parse().ok()?;
    let lon: f64 = s.get(cuts[0]..*cuts.get(1)?)?.parse().ok()?;
    (lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0)).then_some((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v
    }

    /// A version 0 track header with matrix (a, b) and size w x h.
    fn tkhd(a: i32, b: i32, w: u32, h: u32) -> Vec<u8> {
        let mut t = vec![0u8; 40];
        t.extend_from_slice(&a.to_be_bytes());
        t.extend_from_slice(&b.to_be_bytes());
        t.extend_from_slice(&[0u8; 28]);
        t.extend_from_slice(&(w << 16).to_be_bytes());
        t.extend_from_slice(&(h << 16).to_be_bytes());
        bx(b"tkhd", &t)
    }

    fn video_trak(a: i32, b: i32, w: u32, h: u32) -> Vec<u8> {
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(b"vide");
        let mut trak = tkhd(a, b, w, h);
        trak.extend(bx(b"mdia", &bx(b"hdlr", &hdlr)));
        bx(b"trak", &trak)
    }

    #[test]
    fn a_phone_video_turned_on_its_side_is_portrait_with_apple_date_and_place() {
        let mut mvhd = vec![0u8; 4];
        mvhd.extend_from_slice(&((QT_EPOCH + 1_000) as u32).to_be_bytes()); // created
        mvhd.extend_from_slice(&[0u8; 4]);
        mvhd.extend_from_slice(&600u32.to_be_bytes()); // time scale
        mvhd.extend_from_slice(&2400u32.to_be_bytes()); // 4 s
        let mut keys = vec![0u8; 4];
        keys.extend_from_slice(&2u32.to_be_bytes());
        for k in ["com.apple.quicktime.creationdate", "com.apple.quicktime.location.ISO6709"] {
            keys.extend_from_slice(&((k.len() + 8) as u32).to_be_bytes());
            keys.extend_from_slice(b"mdta");
            keys.extend_from_slice(k.as_bytes());
        }
        let data = |s: &str| {
            let mut d = 1u32.to_be_bytes().to_vec();
            d.extend_from_slice(&[0u8; 4]);
            d.extend_from_slice(s.as_bytes());
            bx(b"data", &d)
        };
        let mut ilst = bx(&1u32.to_be_bytes(), &data("2024-05-05T10:10:40+0200"));
        ilst.extend(bx(&2u32.to_be_bytes(), &data("+48.8935+008.7012+290.000/")));
        let mut meta = bx(b"keys", &keys);
        meta.extend(bx(b"ilst", &ilst));
        let mut moov = bx(b"mvhd", &mvhd);
        moov.extend(video_trak(0, 65536, 1920, 1080)); // a quarter turn
        moov.extend(bx(b"meta", &meta));
        let info = parse_moov(&moov).unwrap();
        assert_eq!((info.width, info.height, info.turn), (1080, 1920, 1));
        assert_eq!(info.time, local_time("2024-05-05T10:10:40"));
        assert_eq!(info.seconds, Some(4.0));
        let (la, lo) = info.gps.unwrap();
        assert!((la - 48.8935).abs() < 1e-9 && (lo - 8.7012).abs() < 1e-9);
    }

    #[test]
    fn damaged_boxes_end_the_reading_without_a_panic() {
        // A 64-bit size that would wrap round, after a sound box.
        let mut wraps = bx(b"free", &[0; 8]);
        wraps.extend_from_slice(&1u32.to_be_bytes());
        wraps.extend_from_slice(b"free");
        wraps.extend_from_slice(&u64::MAX.to_be_bytes());
        assert_eq!(boxes(&wraps).count(), 1);
        // A text value cut off right after its type.
        let mut keys = vec![0u8; 8];
        keys.extend_from_slice(&9u32.to_be_bytes());
        keys.extend_from_slice(b"mdtak");
        let mut meta = bx(b"keys", &keys);
        meta.extend(bx(b"ilst", &bx(&1u32.to_be_bytes(), &bx(b"data", &1u32.to_be_bytes()))));
        assert_eq!(apple_keys(&meta), [("k".to_string(), String::new())]);
    }

    #[test]
    fn an_upright_video_keeps_its_size_and_the_header_time() {
        let mut mvhd = vec![0u8; 4];
        mvhd.extend_from_slice(&((QT_EPOCH + 86_400) as u32).to_be_bytes());
        mvhd.extend_from_slice(&[0u8; 12]);
        let mut moov = bx(b"mvhd", &mvhd);
        moov.extend(video_trak(65536, 0, 1920, 1440));
        let info = parse_moov(&moov).unwrap();
        assert_eq!((info.width, info.height, info.time, info.gps, info.turn), (1920, 1440, Some(86_400), None, 0));
        assert!(parse_moov(&bx(b"mvhd", &mvhd)).is_err(), "no picture track");
    }
}
