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
    /// Where it was taken (latitude, longitude in degrees) from the EXIF
    /// GPS tags, if the camera wrote them.
    pub gps: Option<(f64, f64)>,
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
    /// Files with a media extension, and folders, that could not be read,
    /// and why. The HUD counts them, never dropped silently.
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
    /// gives the same library every time. `fresh` (a rescan) reads every
    /// file again, whatever the index knows.
    ///
    /// A file or folder the system will not let us read (no permission,
    /// locked, gone offline) is listed as unreadable and the scan goes on;
    /// only a root that cannot be read at all is an error. Such an entry is
    /// tried again by every scan ([`RETRY`]), since access can come back
    /// without the file changing.
    pub fn scan(root: &Path, index: &Index, fresh: bool, progress: &AtomicUsize, found: &std::sync::Mutex<Vec<Media>>) -> Result<Library, String> {
        if !root.is_dir() {
            return Err(format!("media folder {} does not exist or is not a folder", root.display()));
        }
        // (path, kind, size, modified, born): born is when the file says it was
        // made, the time a picture without a capture date sorts by.
        let mut files: Vec<(PathBuf, Kind, u64, i64, i64)> = Vec::new();
        let mut blocked: std::collections::BTreeMap<PathBuf, String> = std::collections::BTreeMap::new();
        for entry in walkdir::WalkDir::new(root).sort_by_file_name() {
            let entry = match entry {
                Ok(e) => e,
                Err(e) if e.depth() == 0 => return Err(reason(&e)),
                Err(e) => {
                    let at = e.path().map_or_else(|| PathBuf::from("(a folder that stopped answering)"), |p| rel(root, p));
                    blocked.insert(at, reason(&e));
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(kind) = Kind::of(entry.path()) else { continue };
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(e) => {
                    blocked.insert(rel(root, entry.path()), reason(&e));
                    continue;
                }
            };
            files.push((entry.path().to_path_buf(), kind, meta.len(), mtime_of(&meta), born_of(&meta)));
        }
        // Live Photos: a video with the same stem as a photo in the same
        // folder belongs to that photo.
        let mut stems = std::collections::HashMap::new();
        for (i, (p, k, _, _, _)) in files.iter().enumerate() {
            if *k != Kind::Video {
                stems.insert(p.with_extension(""), i);
            }
        }
        let mut live_of: Vec<Option<PathBuf>> = vec![None; files.len()];
        for (p, k, _, _, _) in &files {
            if *k == Kind::Video {
                if let Some(&photo) = stems.get(&p.with_extension("")) {
                    live_of[photo] = Some(rel(root, p));
                }
            }
        }
        // Known rows first (cheap), then read the rest on every core.
        let mut known: Vec<Option<Known>> = Vec::with_capacity(files.len());
        for (p, _, size, mtime, _) in &files {
            known.push(if fresh { None } else { index.get(&rel(root, p), *size, *mtime)? });
        }
        let todo: Vec<usize> = (0..files.len()).filter(|&i| known[i].is_none()).collect();
        progress.fetch_add(files.len() - todo.len(), Ordering::Relaxed);
        let read = parallel_map(todo.len(), |j| {
            let (path, kind, size, _, _) = &files[todo[j]];
            // A damaged file may trip a bug in a decoder: that file is
            // unreadable, the scan goes on.
            let r = crate::guard::catch(|| read_media(root, path, *kind, *size)).map_err(|e| match no_access(path) {
                Some(why) => (why, true),
                None => (e, false),
            });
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
                let (path, _, size, mtime, born) = &files[i];
                match r {
                    Ok(mut m) => {
                        m.time = if m.time == 0 { *born } else { m.time };
                        m.live = live_of[i].clone();
                        ix.put(&m, *mtime)?;
                        known[i] = Some(Known::Media(m));
                    }
                    Err((e, retry)) => {
                        ix.put_unreadable(&rel(root, path), *size, if retry { RETRY } else { *mtime }, &e)?;
                        known[i] = Some(Known::Unreadable(e));
                    }
                }
            }
            for (at, why) in &blocked {
                ix.put_unreadable(at, 0, RETRY, why)?;
            }
            Ok(())
        })?;
        let mut present: std::collections::HashSet<String> = files.iter().map(|(p, _, _, _, _)| crate::index::key(&rel(root, p))).collect();
        present.extend(blocked.keys().map(|p| crate::index::key(p)));
        index.forget_missing(&present)?;

        let mut media = Vec::new();
        let mut unreadable: Vec<(PathBuf, String)> = blocked.into_iter().collect();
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
            && self.media.iter().zip(&other.media).all(|(a, b)| a.rel == b.rel && a.time == b.time && a.bytes == b.bytes && a.gps == b.gps)
    }
}

/// The video half of a Live Photo hangs with its photo, not on its own.
fn drop_live_halves(media: &mut Vec<Media>) {
    let halves: std::collections::HashSet<PathBuf> = media.iter().filter_map(|m| m.live.clone()).collect();
    media.retain(|m| !halves.contains(&m.rel));
}

/// The modification time stored for what could not be accessed: no file has
/// it, so the index never trusts the row and the next scan tries again.
const RETRY: i64 = -1;

/// Why the walk could not go on at one entry, without the path (it is kept
/// beside the reason).
fn reason(e: &walkdir::Error) -> String {
    e.io_error().map_or_else(|| e.to_string(), |io| format!("no access: {io}"))
}

/// Why the system does not let us read this file, if it does not (a file
/// kept online or locked by another program may open and fail on reading).
fn no_access(path: &Path) -> Option<String> {
    let read = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut [0u8; 1]));
    read.err().map(|e| format!("no access: {e}"))
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

/// When the file was made: its creation time where the file system keeps
/// one, else its last change. A copy gets a new creation time but keeps
/// its last change, so the earlier of the two is taken.
fn born_of(meta: &std::fs::Metadata) -> i64 {
    let secs = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
    match (secs(meta.created()), secs(meta.modified())) {
        (Some(c), Some(m)) => c.min(m),
        (c, m) => c.or(m).unwrap_or(0),
    }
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
    let (mut width, mut height, exif) = match kind {
        Kind::Video => {
            let v = crate::mov::read(path)?;
            (v.width, v.height, Exif { time: v.time, orientation: 1, gps: v.gps })
        }
        Kind::Photo => {
            let dim = imagesize::size(path).map_err(|e| format!("not a readable image: {e}"))?;
            (dim.width as u32, dim.height as u32, exif_info(path))
        }
        Kind::Heic => {
            let data = std::fs::read(path).map_err(|e| e.to_string())?;
            let md = heif_oxide::read_metadata(&data).map_err(|e| format!("not a readable HEIC: {e:?}"))?;
            // heif-oxide reports the size after the file's own rotation.
            (md.width, md.height, Exif { orientation: 1, ..exif_info(path) })
        }
    };
    let orientation = exif.orientation;
    if (5..=8).contains(&orientation) {
        std::mem::swap(&mut width, &mut height);
    }
    if width == 0 || height == 0 {
        return Err("image has no pixels".into());
    }
    Ok(Media { rel: rel(root, path), kind, width, height, time: exif.time.unwrap_or(0), bytes: size, live: None, gps: exif.gps })
}

/// What the EXIF block says, as far as the palace cares.
pub struct Exif {
    /// Capture time (seconds since 1970, local time read as UTC).
    pub time: Option<i64>,
    /// 1 when absent.
    pub orientation: u32,
    /// (latitude, longitude) in degrees.
    pub gps: Option<(f64, f64)>,
}

impl Default for Exif {
    fn default() -> Exif {
        Exif { time: None, orientation: 1, gps: None }
    }
}

pub fn exif_info(path: &Path) -> Exif {
    let Ok(file) = std::fs::File::open(path) else { return Exif::default() };
    let mut reader = std::io::BufReader::new(file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else { return Exif::default() };
    let orientation = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)).unwrap_or(1);
    let time = [exif::Tag::DateTimeOriginal, exif::Tag::DateTime]
        .iter()
        .find_map(|t| exif.get_field(*t, exif::In::PRIMARY))
        .and_then(|f| match &f.value {
            exif::Value::Ascii(v) if !v.is_empty() => exif::DateTime::from_ascii(&v[0]).ok(),
            _ => None,
        })
        .map(|d| days_from_civil(d.year as i64, d.month as i64, d.day as i64) * 86400 + d.hour as i64 * 3600 + d.minute as i64 * 60 + d.second as i64);
    let degrees = |tag: exif::Tag, reference: exif::Tag, negative: u8| -> Option<f64> {
        let f = exif.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Rational(v) = &f.value else { return None };
        let dms: Vec<f64> = v.iter().map(|r| r.to_f64()).collect();
        let value = dms.first()? + dms.get(1).unwrap_or(&0.0) / 60.0 + dms.get(2).unwrap_or(&0.0) / 3600.0;
        let sign = match exif.get_field(reference, exif::In::PRIMARY).map(|r| &r.value) {
            Some(exif::Value::Ascii(a)) if a.first().and_then(|s| s.first()) == Some(&negative) => -1.0,
            _ => 1.0,
        };
        Some(value * sign)
    };
    let gps = match (degrees(exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef, b'S'), degrees(exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef, b'W')) {
        // 0, 0 is what some cameras write when they had no fix.
        (Some(la), Some(lo)) if la.is_finite() && lo.is_finite() && la.abs() <= 90.0 && lo.abs() <= 180.0 && (la, lo) != (0.0, 0.0) => Some((la, lo)),
        _ => None,
    };
    Exif { time, orientation, gps }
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
    fn a_rescan_reads_every_file_again() {
        let dir = std::env::temp_dir().join(format!("palace-rescan-{}", std::process::id()));
        let media = dir.join("media");
        std::fs::create_dir_all(&media).unwrap();
        image::RgbImage::new(4, 4).save(media.join("a.jpg")).unwrap();
        let index = Index::open(&dir.join("index.db")).unwrap();
        let read = |fresh: bool| {
            let found = std::sync::Mutex::new(Vec::new());
            Library::scan(&media, &index, fresh, &AtomicUsize::new(0), &found).unwrap();
            found.into_inner().unwrap().len()
        };
        assert_eq!(read(false), 1, "a new file is read");
        assert_eq!(read(false), 0, "a known file comes from the index");
        assert_eq!(read(true), 1, "a rescan reads it again");
        drop(index);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_is_listed_and_the_rest_is_read() {
        let dir = std::env::temp_dir().join(format!("palace-damaged-{}", std::process::id()));
        let media = dir.join("media");
        std::fs::create_dir_all(&media).unwrap();
        image::RgbImage::new(4, 4).save(media.join("good.jpg")).unwrap();
        for name in ["bad.jpg", "bad.heic", "bad.mov", "empty.png"] {
            std::fs::write(media.join(name), if name.starts_with("bad") { &b"not what it says"[..] } else { b"" }).unwrap();
        }
        let index = Index::open(&dir.join("index.db")).unwrap();
        let lib = Library::scan(&media, &index, false, &AtomicUsize::new(0), &Default::default()).unwrap();
        assert_eq!((lib.media.len(), lib.unreadable.len()), (1, 4));
        drop(index);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn what_cannot_be_accessed_is_listed_and_tried_again() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("palace-blocked-{}", std::process::id()));
        let media = dir.join("media");
        let (shut, locked) = (media.join("b-shut"), media.join("c-locked.jpg"));
        std::fs::create_dir_all(&shut).unwrap();
        for p in [media.join("a.jpg"), shut.join("in.jpg"), locked.clone(), media.join("d.jpg")] {
            image::RgbImage::new(4, 4).save(p).unwrap();
        }
        let allow = |p: &Path, mode: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
        allow(&shut, 0);
        allow(&locked, 0);
        // Root may read everything: nothing to see there.
        if std::fs::read_dir(&shut).is_err() {
            let index = Index::open(&dir.join("index.db")).unwrap();
            let scan = || Library::scan(&media, &index, false, &AtomicUsize::new(0), &Default::default()).unwrap();
            let lib = scan();
            let names: Vec<String> = lib.unreadable.iter().map(|(p, _)| p.display().to_string()).collect();
            assert_eq!(lib.media.len(), 2, "the files round them are read");
            assert_eq!(names, ["b-shut", "c-locked.jpg"]);
            assert!(lib.unreadable.iter().all(|(_, why)| why.starts_with("no access")), "{:?}", lib.unreadable);
            let kept = Library::from_index(&media, &index).unwrap().unwrap();
            assert!(kept.same_as(&scan()), "the next start sees no change");
            allow(&shut, 0o755);
            allow(&locked, 0o644);
            let lib = scan();
            assert_eq!((lib.media.len(), lib.unreadable.len()), (4, 0), "access came back");
        }
        allow(&shut, 0o755);
        let _ = std::fs::remove_dir_all(&dir);
    }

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
