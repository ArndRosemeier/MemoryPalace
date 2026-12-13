//! The folder selector's contents: where it stands, what it lists, which
//! entry faces the visitor. Pure (no drawing), so it can be tested; the
//! console (`console.rs`) shows it on the plates of its name drum.
//!
//! The listing starts with a way up (unless at the top), then the
//! subfolders, sorted by name. At the top it lists the drives (Windows) or
//! the file system root and the home folder. A folder that cannot be read
//! shows as a problem entry with the reason, never as an empty list.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// Back to the folder that holds this one (or to the drives).
    Up,
    /// A folder. `known`: the palace has opened it before (it opens at once).
    Folder { path: PathBuf, name: String, known: bool },
    /// Why this folder's contents cannot be listed.
    Problem(String),
}

impl Entry {
    pub fn label(&self) -> String {
        match self {
            Entry::Up => String::new(),
            Entry::Folder { name, .. } => name.clone(),
            Entry::Problem(why) => why.clone(),
        }
    }
}

pub struct Browser {
    /// The folder whose subfolders are listed; `None` is the top (drives).
    pub dir: Option<PathBuf>,
    pub entries: Vec<Entry>,
    /// The entry facing the visitor.
    pub sel: usize,
    /// Changes every time the listing changes, so plates know to redraw.
    pub generation: u64,
}

impl Browser {
    /// Stand in the folder that holds `folder`, facing `folder` (or at the
    /// top when there is none).
    pub fn facing(folder: Option<&Path>) -> Browser {
        let mut b = Browser { dir: None, entries: Vec::new(), sel: 0, generation: 0 };
        match folder {
            Some(f) => {
                b.go(f.parent().map(Path::to_path_buf));
                b.face(f);
            }
            None => b.go(None),
        }
        b
    }

    fn go(&mut self, dir: Option<PathBuf>) {
        self.entries = list(dir.as_deref());
        self.dir = dir;
        // Face the first folder rather than the way up.
        self.sel = usize::from(self.entries.len() > 1 && self.entries[0] == Entry::Up);
        self.generation += 1;
    }

    fn face(&mut self, folder: &Path) {
        if let Some(i) = self.entries.iter().position(|e| matches!(e, Entry::Folder { path, .. } if same(path, folder))) {
            self.sel = i;
        }
    }

    /// Turn the drum by `steps` entries (kept within the list).
    pub fn step(&mut self, steps: i32) {
        let last = self.entries.len().saturating_sub(1) as i64;
        self.sel = (self.sel as i64 + steps as i64).clamp(0, last) as usize;
    }

    /// Go into the facing entry: into a folder, or up a level.
    pub fn enter(&mut self) {
        match self.entries.get(self.sel).cloned() {
            Some(Entry::Up) => {
                let from = self.dir.clone();
                self.go(self.dir.as_deref().and_then(parent_or_top));
                if let Some(f) = from {
                    self.face(&f);
                }
            }
            Some(Entry::Folder { path, .. }) => self.go(Some(path)),
            _ => {}
        }
    }

    /// The folder the lever would open: the facing folder, or, facing the
    /// way up, the folder being listed.
    pub fn chosen(&self) -> Option<PathBuf> {
        match self.entries.get(self.sel)? {
            Entry::Folder { path, .. } => Some(path.clone()),
            Entry::Up => self.dir.clone(),
            Entry::Problem(_) => None,
        }
    }
}

/// The parent folder, or `None` (the top) for a drive or the root.
fn parent_or_top(dir: &Path) -> Option<PathBuf> {
    dir.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf)
}

/// The same folder, however it is spelled (case, slashes, a trailing
/// separator, links).
pub fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

/// The entries of one level.
pub fn list(dir: Option<&Path>) -> Vec<Entry> {
    let Some(dir) = dir else {
        return roots().into_iter().map(|p| folder(p.clone(), p.display().to_string())).collect();
    };
    let mut out = vec![Entry::Up];
    let read = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => {
            out.push(Entry::Problem(format!("cannot read {}: {e}", dir.display())));
            return out;
        }
    };
    let mut folders: Vec<(String, PathBuf)> = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Hidden and system folders ($RECYCLE.BIN, .git) are not libraries.
        if name.starts_with('.') || name.starts_with('$') || name == "System Volume Information" {
            continue;
        }
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            folders.push((name, entry.path()));
        }
    }
    folders.sort_by_key(|(n, _)| n.to_lowercase());
    out.extend(folders.into_iter().map(|(n, p)| folder(p, n)));
    out
}

fn folder(path: PathBuf, name: String) -> Entry {
    let known = crate::index::cache_dir(&path).join("index.sqlite").is_file();
    Entry::Folder { path, name, known }
}

/// The top of the tree: drives on Windows, the root and home elsewhere.
pub fn roots() -> Vec<PathBuf> {
    if cfg!(windows) {
        (b'C'..=b'Z').map(|c| PathBuf::from(format!("{}:\\", c as char))).filter(|p| p.is_dir()).collect()
    } else {
        let mut v = vec![PathBuf::from("/")];
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(h));
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> PathBuf {
        let root = std::env::temp_dir().join(format!("palace-browse-{}", std::process::id()));
        for d in ["Photos/2019", "Photos/2020", "Photos/.hidden", "music"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("Photos/a.jpg"), b"x").unwrap();
        root
    }

    #[test]
    fn browsing_lists_folders_goes_in_and_comes_back_facing_where_it_was() {
        let root = tree();
        let photos = root.join("Photos");
        let mut b = Browser::facing(Some(&photos));
        assert_eq!(b.dir.as_deref(), Some(root.as_path()));
        assert_eq!(b.entries[b.sel].label(), "Photos");
        assert_eq!(b.chosen().as_deref(), Some(photos.as_path()));
        b.enter();
        let names: Vec<String> = b.entries.iter().map(Entry::label).collect();
        assert_eq!(names, ["", "2019", "2020"], "the way up, then folders; files and hidden folders are left out");
        assert_eq!(b.sel, 1);
        b.step(-5);
        assert_eq!(b.entries[b.sel], Entry::Up);
        assert_eq!(b.chosen().as_deref(), Some(photos.as_path()), "facing the way up, the lever opens this folder");
        b.enter();
        assert_eq!(b.entries[b.sel].label(), "Photos");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_unreadable_folder_says_why() {
        let entries = list(Some(Path::new("/no/such/folder/anywhere")));
        assert!(matches!(&entries[1], Entry::Problem(why) if why.contains("cannot read")));
    }
}
