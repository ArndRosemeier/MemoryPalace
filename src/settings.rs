//! What the app remembers between starts: the last library opened.
//!
//! A small JSON file in the app's own folder ([`crate::index::cache_base`]),
//! never in the media folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// The library opened last; opened again at the next start.
    pub folder: Option<PathBuf>,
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
        let s = Settings { folder: Some(PathBuf::from("/photos")) };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), s);
        std::fs::write(&path, "{ not json").unwrap();
        assert!(Settings::load_from(&path).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
