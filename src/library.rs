//! The media library: every photo and video under a folder, with what the
//! layout needs to know about each (kind, size, capture date, folder).
//!
//! Scanning reads only file names and headers, never whole images. The
//! result is cached beside nothing of the user's: in the app's own cache
//! folder, keyed by the library root.

use crate::index::{Index, Known};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// What a file is, by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// JPEG, PNG or WebP: decoded with the `image` crate.
    Photo,
    /// HEIC / HEIF (Apple): decoded with `heif-oxide`.
    Heic,
    /// MOV / MP4. Playback comes in a later milestone; for now a video
    /// hangs as a labelled frame so nothing is silently left out.
    Video,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "jpg" | "jpeg" | "png" | "webp" => Some(Kind::Photo),
            "heic" | "heif" => Some(Kind::Heic),
            "mov" | "mp4" | "m4v" => Some(Kind::Video),
            _ => None,
        }
    }
}

/// One file of the library.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Media {
    /// Path relative to the library root.
    pub rel: PathBuf,
    pub kind: Kind,
    /// Pixel size as displayed (EXIF orientation applied). Videos: 16x9.
    pub width: u32,
    pub height: u32,
    /// Capture time as seconds since 1970 (EXIF when present, else the
    /// file's modification time).
    pub time: i64,
    pub bytes: u64,
    /// The video half of an Apple Live Photo (same name, `.mov`), if any.
    pub live: Option<PathBuf>,
}

impl Media {
    pub fn aspect(&self) -> f32 {
        self.width.max(1) as f32 / self.height.max(1) as f32
    }
    pub fn name(&self) -> String {
        self.rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// Every media file under one root.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Library {
    pub root: PathBuf,
    pub media: Vec<Media>,
    /// Files with a media extension that could not be read, and why. They
    /// are shown in the entrance hall, never dropped silently.
    pub unreadable: Vec<(PathBuf, String)>,
}

impl Library {
    /// The library as the index last saw it, without touching the folder.
    /// `None` when the index is empty (a folder never opened before).
    pub fn from_index(root: &Path, index: &Index) -> Result<Option<Library>, String> {
        if index.is_empty()? {
            return Ok(None);
        }
        let mut media = Vec::new();
        let mut unreadable = Vec::new();
        for (rel, known) in index.all()? {
            match known {
                Known::Media(m) => media.push(m),
                Known::Unreadable(e) => unreadable.push((rel, e)),
            }
        }
        drop_live_halves(&mut media);
        Ok(Some(Library { root: root.to_path_buf(), media, unreadable }))
    }

    /// Walk `root`, read the headers of files the index does not know (or
    /// that changed), and bring the index up to date. `progress` counts
    /// files looked at. Files are visited in path order, so the same folder
    /// gives the same library every time.
    pub fn scan(root: &Path, index: &Index, progress: &AtomicUsize, found: &std::sync::Mutex<Vec<Media>>) -> Result<Library, String> {
        if !root.is_dir() {
            return Err(format!("media folder {} does not exist or is not a folder", root.display()));
        }
        let mut files: Vec<(PathBuf, Kind, u64, i64)> = Vec::new();
        for entry in walkdir::WalkDir::new(root).sort_by_file_name() {
            let entry = entry.map_err(|e| format!("cannot read {}: {e}", root.display()))?;
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(kind) = Kind::of(entry.path()) else { continue };
            let meta = entry.metadata().map_err(|e| format!("cannot read {}: {e}", entry.path().display()))?;
            files.push((entry.path().to_path_buf(), kind, meta.len(), mtime_of(&meta)));
        }
        // Live Photos: a video with the same stem as a photo in the same
        // folder belongs to that photo.
        let mut stems = std::collections::HashMap::new();
        for (i, (p, k, _, _)) in files.iter().enumerate() {
            if *k != Kind::Video {
                stems.insert(p.with_extension(""), i);
            }
        }
        let mut live_of: Vec<Option<PathBuf>> = vec![None; files.len()];
        for (p, k, _, _) in &files {
            if *k == Kind::Video {
                if let Some(&photo) = stems.get(&p.with_extension("")) {
                    live_of[photo] = Some(rel(root, p));
                }
            }
        }
        // Known rows first (cheap), then read the rest on every core.
        let mut known: Vec<Option<Known>> = Vec::with_capacity(files.len());
        for (p, _, size, mtime) in &files {
            known.push(index.get(&rel(root, p), *size, *mtime)?);
        }
        let todo: Vec<usize> = (0..files.len()).filter(|&i| known[i].is_none()).collect();
        progress.fetch_add(files.len() - todo.len(), Ordering::Relaxed);
        let read = parallel_map(todo.len(), |j| {
            let (path, kind, size, _) = &files[todo[j]];
            let r = read_media(root, path, *kind, *size);
            progress.fetch_add(1, Ordering::Relaxed);
            if let Ok(m) = &r {
                if m.kind != Kind::Video {
                    found.lock().expect("found list").push(m.clone());
                }
            }
            r
        });
        index.batch(|ix| {
            for (j, r) in read.into_iter().enumerate() {
                let i = todo[j];
                let (path, _, size, mtime) = &files[i];
                match r {
                    Ok(mut m) => {
                        m.time = if m.time == 0 { *mtime } else { m.time };
                        m.live = live_of[i].clone();
                        ix.put(&m, *mtime)?;
                        known[i] = Some(Known::Media(m));
                    }
                    Err(e) => {
                        ix.put_unreadable(&rel(root, path), *size, *mtime, &e)?;
                        known[i] = Some(Known::Unreadable(e));
                    }
                }
            }
            Ok(())
        })?;
        let present: std::collections::HashSet<String> = files.iter().map(|(p, _, _, _)| crate::index::key(&rel(root, p))).collect();
        index.forget_missing(&present)?;

        let mut media = Vec::new();
        let mut unreadable = Vec::new();
        for (i, k) in known.into_iter().enumerate() {
            match k.expect("every file was looked up or read") {
                Known::Media(mut m) => {
                    m.live = live_of[i].clone().or(m.live);
                    media.push(m)
                }
                Known::Unreadable(e) => unreadable.push((rel(root, &files[i].0), e)),
            }
        }
        drop_live_halves(&mut media);
        Ok(Library { root: root.to_path_buf(), media, unreadable })
    }

    pub fn path(&self, m: &Media) -> PathBuf {
        self.root.join(&m.rel)
    }

    /// Whether two scans hold the same files with the same facts.
    pub fn same_as(&self, other: &Library) -> bool {
        self.media.len() == other.media.len()
            && self.unreadable.len() == other.unreadable.len()
            && self.media.iter().zip(&other.media).all(|(a, b)| a.rel == b.rel && a.time == b.time && a.bytes == b.bytes)
    }
}

/// The video half of a Live Photo hangs with its photo, not on its own.
fn drop_live_halves(media: &mut Vec<Media>) {
    let halves: std::collections::HashSet<PathBuf> = media.iter().filter_map(|m| m.live.clone()).collect();
    media.retain(|m| !halves.contains(&m.rel));
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

fn rel(root: &Path, p: &Path) -> PathBuf {
    p.strip_prefix(root).unwrap_or(p).to_path_buf()
}

/// Run `f(0..n)` on every core, results in index order.
pub fn parallel_map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(n.max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<T>>> = (0..n).map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= n {
                    break;
                }
                let v = f(i);
                *out[i].lock().expect("parallel_map slot") = Some(v);
            });
        }
    });
    out.into_iter().map(|m| m.into_inner().expect("parallel_map slot").expect("every index ran")).collect()
}

fn read_media(root: &Path, path: &Path, kind: Kind, size: u64) -> Result<Media, String> {
    let (mut width, mut height, exif_time, orientation) = match kind {
        Kind::Video => (16, 9, None, 1),
        Kind::Photo => {
            let dim = imagesize::size(path).map_err(|e| format!("not a readable image: {e}"))?;
            let (t, o) = exif_info(path);
            (dim.width as u32, dim.height as u32, t, o)
        }
        Kind::Heic => {
            let data = std::fs::read(path).map_err(|e| e.to_string())?;
            let md = heif_oxide::read_metadata(&data).map_err(|e| format!("not a readable HEIC: {e:?}"))?;
            let (t, _) = exif_info(path);
            // heif-oxide reports the size after the file's own rotation.
            (md.width, md.height, t, 1)
        }
    };
    if (5..=8).contains(&orientation) {
        std::mem::swap(&mut width, &mut height);
    }
    if width == 0 || height == 0 {
        return Err("image has no pixels".into());
    }
    Ok(Media { rel: rel(root, path), kind, width, height, time: exif_time.unwrap_or(0), bytes: size, live: None })
}

/// EXIF capture time (seconds since 1970, local time read as UTC) and
/// orientation (1 when absent).
pub fn exif_info(path: &Path) -> (Option<i64>, u32) {
    let Ok(file) = std::fs::File::open(path) else { return (None, 1) };
    let mut reader = std::io::BufReader::new(file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else { return (None, 1) };
    let orientation = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)).unwrap_or(1);
    let time = [exif::Tag::DateTimeOriginal, exif::Tag::DateTime]
        .iter()
        .find_map(|t| exif.get_field(*t, exif::In::PRIMARY))
        .and_then(|f| match &f.value {
            exif::Value::Ascii(v) if !v.is_empty() => exif::DateTime::from_ascii(&v[0]).ok(),
            _ => None,
        })
        .map(|d| days_from_civil(d.year as i64, d.month as i64, d.day as i64) * 86400 + d.hour as i64 * 3600 + d.minute as i64 * 60 + d.second as i64);
    (time, orientation)
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// (year, month) of a time in seconds since 1970.
pub fn year_month(t: i64) -> (i64, u32) {
    let z = t.div_euclid(86400) + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for (y, m) in [(1970, 1), (2010, 7), (2024, 5), (1904, 1), (2000, 2)] {
            let t = days_from_civil(y, m, 15) * 86400 + 3600;
            assert_eq!(year_month(t), (y, m as u32));
        }
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(Kind::of(Path::new("a/IMG_1.HEIC")), Some(Kind::Heic));
        assert_eq!(Kind::of(Path::new("b.JPG")), Some(Kind::Photo));
        assert_eq!(Kind::of(Path::new("c.mov")), Some(Kind::Video));
        assert_eq!(Kind::of(Path::new("d.txt")), None);
    }
}
