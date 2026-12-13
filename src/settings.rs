//! What the app remembers between starts: the last library opened, and
//! what the visitor set on the settings machine in the entrance hall.
//!
//! A small JSON file in the app's own folder ([`crate::index::cache_base`]),
//! never in the media folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// The video volume as the sound thread reads it (f32 bits); set from
/// [`Settings::video_volume`] every frame, so a turn of the dial is heard
/// at once, also in a video already playing.
static VIDEO_VOLUME: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

pub fn set_video_volume(v: f32) {
    VIDEO_VOLUME.store(v.to_bits(), Ordering::Relaxed);
}

pub fn video_volume() -> f32 {
    f32::from_bits(VIDEO_VOLUME.load(Ordering::Relaxed))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The library opened last; opened again at the next start.
    pub folder: Option<PathBuf>,
    /// Brightness of the lights over the pictures (0 off .. 2, 1 as built).
    pub picture_lights: f32,
    /// Brightness of the wall lamps and chandeliers (0.2 .. 2).
    pub room_lights: f32,
    /// Walking speed, times the usual (0.5 .. 2.5).
    pub walk_speed: f32,
    /// How fast the right mouse turns the view, times the usual (0.3 .. 2.5).
    pub look_speed: f32,
    /// Wait for the screen's refresh (no tearing, less heat).
    pub vsync: bool,
    /// Rendering quality: 0 low, 1 medium, 2 high.
    pub quality: u8,
    /// Loudness of the videos' sound (0 silent .. 1.5, 1 as recorded).
    pub video_volume: f32,
    /// Where the visitor stood when the app last closed (Arnd: "persist the
    /// last position where the user was"); the next start begins there.
    pub last: Option<Spot>,
}

/// A place in a library: the room (by its key, which survives rebuilds),
/// the feet relative to that room's origin, and the view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub folder: PathBuf,
    pub room: String,
    pub at: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            folder: None,
            picture_lights: 1.0,
            room_lights: 1.0,
            walk_speed: 1.0,
            look_speed: 1.0,
            vsync: false,
            quality: 2,
            video_volume: 1.0,
            last: None,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        crate::index::cache_base().join("settings.json")
    }

    /// The saved settings. A missing file is a first start (defaults); a
    /// damaged one is an error the visitor sees, then defaults.
    pub fn load_from(path: &Path) -> Result<Settings, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} is damaged ({e}): starting without a folder", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(format!("cannot read {}: {e}", path.display())),
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Write beside, then rename: a crash never leaves half a file.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_a_missing_file_is_a_first_start() {
        let dir = std::env::temp_dir().join(format!("palace-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        assert_eq!(Settings::load_from(&path).unwrap(), Settings::default());
        let last = Some(Spot { folder: PathBuf::from("/photos"), room: "Folders/2024".into(), at: [1.5, 0.0, -2.0], yaw: 90.0, pitch: -5.0 });
        let s = Settings { folder: Some(PathBuf::from("/photos")), walk_speed: 1.8, vsync: true, last, ..Settings::default() };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), s);
        // A file from before the settings machine still opens, with defaults.
        std::fs::write(&path, r#"{ "folder": "/old" }"#).unwrap();
        let old = Settings::load_from(&path).unwrap();
        assert_eq!((old.folder, old.walk_speed, old.quality, old.last), (Some(PathBuf::from("/old")), 1.0, 2, None));
        assert_eq!(old.video_volume, 1.0, "files from before the volume dial play at full");
        std::fs::write(&path, "{ not json").unwrap();
        assert!(Settings::load_from(&path).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
