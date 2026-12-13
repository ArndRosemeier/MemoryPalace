//! The library index: what the scan learned about each file, kept in a
//! small SQLite database per library so a known folder opens at once.
//!
//! A row is trusted only while the file's size and modification time still
//! match; anything else is read again. Files that could not be read are
//! remembered with their reason, so they are not re-read every start but
//! still show up as unreadable.
//!
//! Mutate only through [`Index::put`] / [`Index::put_unreadable`] /
//! [`Index::forget_missing`]: they keep one row per relative path.

use crate::library::{Kind, Media};
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

pub struct Index {
    db: Connection,
}

/// What a row says about one file.
pub enum Known {
    Media(Media),
    Unreadable(String),
}

const SCHEMA_VERSION: i64 = 4;

impl Index {
    pub fn open(path: &Path) -> Result<Index, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let db = Connection::open(path).map_err(|e| format!("cannot open index {}: {e}", path.display()))?;
        Self::with(db)
    }

    /// Throw the index away and start a new one (the rescan, a failsafe for
    /// a database that an older or newer version left behind). The old file
    /// is kept beside it as `<name>.bak`; the room shapes the visitor made are
    /// carried over when they can still be read (else they stay in the .bak).
    pub fn rebuild(path: &Path) -> Result<Index, String> {
        let rooms = Index::open(path).and_then(|ix| ix.rooms()).unwrap_or_default();
        let side = |ext: &str| -> PathBuf {
            let mut s = path.as_os_str().to_owned();
            s.push(ext);
            PathBuf::from(s)
        };
        if path.exists() {
            std::fs::copy(path, side(".bak")).map_err(|e| format!("cannot keep a copy of {}: {e}", path.display()))?;
        }
        let gone = [path.to_path_buf(), side("-wal"), side("-shm")].iter().all(|p| !p.exists() || std::fs::remove_file(p).is_ok());
        let ix = if gone {
            Index::open(path)?
        } else {
            // Still open elsewhere (Windows keeps open files): empty it in place.
            let db = Connection::open(path).map_err(|e| format!("cannot open index {}: {e}", path.display()))?;
            db.execute_batch("PRAGMA writable_schema = OFF; DROP TABLE IF EXISTS files; DROP TABLE IF EXISTS rooms; PRAGMA user_version = 0;")
                .map_err(|e| format!("cannot empty index {}: {e}", path.display()))?;
            Self::with(db)?
        };
        ix.batch(|ix| {
            for (key, shape) in &rooms {
                ix.put_room(key, shape)?;
            }
            Ok(())
        })?;
        Ok(ix)
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Index, String> {
        Self::with(Connection::open_in_memory().map_err(|e| e.to_string())?)
    }

    fn with(db: Connection) -> Result<Index, String> {
        // A scan from before a rescan may still be writing: wait for it.
        db.busy_timeout(std::time::Duration::from_secs(60)).map_err(|e| e.to_string())?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(|e| e.to_string())?;
        if version == 2 {
            // Version 3 adds where a picture was taken. Rows of version 2
            // stay (the palace opens from them at once) and are read again
            // by the next background scan (`geo = 0`).
            db.execute_batch(
                "ALTER TABLE files ADD COLUMN lat REAL; ALTER TABLE files ADD COLUMN lon REAL; ALTER TABLE files ADD COLUMN geo INTEGER NOT NULL DEFAULT 0;",
            )
            .map_err(|e| e.to_string())?;
            db.pragma_update(None, "user_version", SCHEMA_VERSION).map_err(|e| e.to_string())?;
        } else if version == 3 {
            // Version 4 reads a video's shape, turn and capture date from
            // the file (mov.rs) where it took 16:9 and the file's date:
            // its rows are read again by the next background scan.
            db.execute_batch("UPDATE files SET geo = 0 WHERE kind = 'video';").map_err(|e| e.to_string())?;
            db.pragma_update(None, "user_version", SCHEMA_VERSION).map_err(|e| e.to_string())?;
        } else if version != SCHEMA_VERSION {
            db.execute_batch(
                "DROP TABLE IF EXISTS files;
                 CREATE TABLE files (
                    rel TEXT PRIMARY KEY,
                    size INTEGER NOT NULL,
                    mtime INTEGER NOT NULL,
                    kind TEXT NOT NULL,
                    width INTEGER NOT NULL,
                    height INTEGER NOT NULL,
                    time INTEGER NOT NULL,
                    live TEXT,
                    error TEXT,
                    lat REAL,
                    lon REAL,
                    geo INTEGER NOT NULL DEFAULT 0
                 );",
            )
            .map_err(|e| e.to_string())?;
            db.pragma_update(None, "user_version", SCHEMA_VERSION).map_err(|e| e.to_string())?;
        }
        // Room shapes the visitor made (edit.rs), by room key. Kept across
        // schema changes of `files`: they are the visitor's own work.
        db.execute_batch("CREATE TABLE IF NOT EXISTS rooms (key TEXT PRIMARY KEY, shape TEXT NOT NULL);").map_err(|e| e.to_string())?;
        db.pragma_update(None, "journal_mode", "WAL").map_err(|e| e.to_string())?;
        Ok(Index { db })
    }

    /// The row for `rel` if it still describes a file of this size and time.
    pub fn get(&self, rel: &Path, size: u64, mtime: i64) -> Result<Option<Known>, String> {
        let mut st = self
            .db
            .prepare_cached("SELECT kind, width, height, time, live, error, lat, lon FROM files WHERE rel = ?1 AND size = ?2 AND mtime = ?3 AND (geo = 1 OR error IS NOT NULL)")
            .map_err(|e| e.to_string())?;
        let mut rows = st.query(params![key(rel), size as i64, mtime]).map_err(|e| e.to_string())?;
        let Some(row) = rows.next().map_err(|e| e.to_string())? else { return Ok(None) };
        read_row(row, rel, size).map(Some)
    }

    /// Every row, in path order: the palace opens from this without
    /// touching the folder.
    pub fn all(&self) -> Result<Vec<(PathBuf, Known)>, String> {
        let mut st =
            self.db.prepare("SELECT kind, width, height, time, live, error, lat, lon, rel, size FROM files ORDER BY rel").map_err(|e| e.to_string())?;
        let mut rows = st.query([]).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let rel: String = row.get(8).map_err(|e| e.to_string())?;
            let size: i64 = row.get(9).map_err(|e| e.to_string())?;
            let rel = PathBuf::from(rel);
            let known = read_row(row, &rel, size as u64)?;
            out.push((rel, known));
        }
        Ok(out)
    }

    pub fn is_empty(&self) -> Result<bool, String> {
        self.db.query_row("SELECT COUNT(*) FROM files", [], |r| r.get::<_, i64>(0)).map(|n| n == 0).map_err(|e| e.to_string())
    }

    pub fn put(&self, m: &Media, mtime: i64) -> Result<(), String> {
        let kind = match m.kind {
            Kind::Photo => "photo",
            Kind::Heic => "heic",
            Kind::Video => "video",
        };
        self.db
            .prepare_cached("INSERT OR REPLACE INTO files VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?10, 1)")
            .and_then(|mut st| {
                let live = m.live.as_deref().map(key);
                let (lat, lon) = (m.gps.map(|g| g.0), m.gps.map(|g| g.1));
                st.execute(params![key(&m.rel), m.bytes as i64, mtime, kind, m.width as i64, m.height as i64, m.time, live, lat, lon])
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn put_unreadable(&self, rel: &Path, size: u64, mtime: i64, error: &str) -> Result<(), String> {
        self.db
            .prepare_cached("INSERT OR REPLACE INTO files VALUES (?1, ?2, ?3, 'photo', 0, 0, 0, NULL, ?4, NULL, NULL, 1)")
            .and_then(|mut st| st.execute(params![key(rel), size as i64, mtime, error]))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Drop rows of files that are gone.
    pub fn forget_missing(&self, present: &std::collections::HashSet<String>) -> Result<usize, String> {
        let all: Vec<String> = {
            let mut st = self.db.prepare("SELECT rel FROM files").map_err(|e| e.to_string())?;
            let rows = st.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        let gone: Vec<&String> = all.iter().filter(|r| !present.contains(*r)).collect();
        for r in &gone {
            self.db.execute("DELETE FROM files WHERE rel = ?1", params![r]).map_err(|e| e.to_string())?;
        }
        Ok(gone.len())
    }

    /// Every stored room shape: (room key, shape JSON).
    pub fn rooms(&self) -> Result<Vec<(String, String)>, String> {
        let mut st = self.db.prepare_cached("SELECT key, shape FROM rooms").map_err(|e| e.to_string())?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    pub fn put_room(&self, key: &str, shape: &str) -> Result<(), String> {
        self.db.execute("INSERT OR REPLACE INTO rooms (key, shape) VALUES (?1, ?2)", params![key, shape]).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Run `f` in one transaction (thousands of puts in one commit).
    pub fn batch<T>(&self, f: impl FnOnce(&Index) -> Result<T, String>) -> Result<T, String> {
        self.db.execute_batch("BEGIN").map_err(|e| e.to_string())?;
        match f(self) {
            Ok(v) => {
                self.db.execute_batch("COMMIT").map_err(|e| e.to_string())?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.db.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}

fn read_row(row: &rusqlite::Row, rel: &Path, size: u64) -> Result<Known, String> {
    let error: Option<String> = row.get(5).map_err(|e| e.to_string())?;
    if let Some(e) = error {
        return Ok(Known::Unreadable(e));
    }
    let kind: String = row.get(0).map_err(|e| e.to_string())?;
    let kind = match kind.as_str() {
        "photo" => Kind::Photo,
        "heic" => Kind::Heic,
        "video" => Kind::Video,
        other => return Err(format!("index has an unknown kind {other:?} for {}", rel.display())),
    };
    let live: Option<String> = row.get(4).map_err(|e| e.to_string())?;
    let lat: Option<f64> = row.get(6).map_err(|e| e.to_string())?;
    let lon: Option<f64> = row.get(7).map_err(|e| e.to_string())?;
    Ok(Known::Media(Media {
        gps: lat.zip(lon),
        rel: rel.to_path_buf(),
        kind,
        width: row.get::<_, i64>(1).map_err(|e| e.to_string())? as u32,
        height: row.get::<_, i64>(2).map_err(|e| e.to_string())? as u32,
        time: row.get(3).map_err(|e| e.to_string())?,
        bytes: size,
        live: live.map(PathBuf::from),
    }))
}

/// Paths are stored with forward slashes so an index reads the same on
/// every system.
pub fn key(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

/// The app's cache folder for one library: index and thumbnails.
pub fn cache_dir(root: &Path) -> PathBuf {
    let canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    cache_base().join(format!("{:016x}", fnv(key(&canon).as_bytes())))
}

/// The app's own folder: one cache folder per library, and the settings.
pub fn cache_base() -> PathBuf {
    std::env::var_os("PALACE_CACHE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("MemoryPalace")))
        .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(|p| PathBuf::from(p).join("memory-palace")))
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".cache").join("memory-palace")))
        .unwrap_or_else(|| PathBuf::from("cache"))
}

/// FNV-1a, for stable cache names (not for security).
pub fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rebuild_starts_over_but_keeps_room_shapes_and_a_copy() {
        let dir = std::env::temp_dir().join(format!("palace-rebuild-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("index.sqlite");
        {
            let ix = Index::open(&path).unwrap();
            ix.put_unreadable(Path::new("x.jpg"), 1, 1, "broken").unwrap();
            ix.put_room("Entrance hall", "{}").unwrap();
            // A database from another version.
            ix.db.pragma_update(None, "user_version", 99).unwrap();
        }
        let ix = Index::rebuild(&path).unwrap();
        assert!(ix.is_empty().unwrap(), "no file rows survive");
        assert_eq!(ix.rooms().unwrap(), vec![("Entrance hall".to_string(), "{}".to_string())]);
        assert!(dir.join("index.sqlite.bak").exists(), "the old file is kept");
        drop(ix);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn room_shapes_are_kept_by_key() {
        let ix = Index::in_memory().unwrap();
        ix.put_room("Entrance hall", "{\"a\":1}").unwrap();
        ix.put_room("Entrance hall", "{\"a\":2}").unwrap();
        ix.put_room("Entrance hall/2010-07", "{}").unwrap();
        let mut rooms = ix.rooms().unwrap();
        rooms.sort();
        assert_eq!(rooms, vec![("Entrance hall".to_string(), "{\"a\":2}".to_string()), ("Entrance hall/2010-07".to_string(), "{}".to_string())]);
    }

    #[test]
    fn rows_are_trusted_only_while_the_file_is_unchanged() {
        let ix = Index::in_memory().unwrap();
        let m = Media {
            rel: PathBuf::from("2024-05/IMG_1.HEIC"),
            kind: Kind::Heic,
            width: 4032,
            height: 3024,
            time: 1_700_000_000,
            bytes: 1234,
            live: None,
            gps: Some((38.7, -9.14)),
        };
        ix.put(&m, 99).unwrap();
        assert!(matches!(ix.get(&m.rel, 1234, 99).unwrap(), Some(Known::Media(k)) if k.width == 4032 && k.kind == Kind::Heic));
        assert!(ix.get(&m.rel, 1234, 100).unwrap().is_none());
        assert!(ix.get(&m.rel, 1235, 99).unwrap().is_none());
        ix.put_unreadable(Path::new("bad.jpg"), 5, 6, "truncated").unwrap();
        assert!(matches!(ix.get(Path::new("bad.jpg"), 5, 6).unwrap(), Some(Known::Unreadable(e)) if e == "truncated"));
        assert_eq!(ix.all().unwrap().len(), 2);
        let present: std::collections::HashSet<String> = [key(&m.rel)].into_iter().collect();
        assert_eq!(ix.forget_missing(&present).unwrap(), 1);
    }
}
