//! From a library to a tree of rooms.
//!
//! The entrance hall opens into one wing per way of sorting ([`Sort`]):
//! the same pictures by their folders, and by the month they were taken.
//! Leaves are galleries of media; inner rooms are halls with a door to each
//! child. The grouping must work for any folder: one sorted into folders
//! (each folder that holds media becomes a gallery), one flat folder (media
//! grouped by capture month), or a mix. Halls hold at most [`MAX_DOORS`]
//! doors; bigger sets are split by decade, then year, then in even runs, so
//! every hall stays walkable.

use crate::library::{year_month, Library, Media};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Doors to children in one hall (plus the door back).
pub const MAX_DOORS: usize = 10;
/// Media in one gallery before it continues in a next room.
pub const MAX_PER_ROOM: usize = 160;

/// A way of sorting the library into rooms; each is a wing off the
/// entrance hall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    /// Galleries by the folders the files lie in (loose files by month).
    Folder,
    /// Galleries by the month a picture was taken (or its file was made).
    Month,
}

impl Sort {
    /// Every wing, in the order of the doors in the entrance hall.
    pub const ALL: [Sort; 2] = [Sort::Folder, Sort::Month];

    pub fn hall_name(self) -> &'static str {
        match self {
            Sort::Folder => "Folders",
            Sort::Month => "Months",
        }
    }
}

/// One room of the palace.
#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    /// The wing this room belongs to (`None`: the entrance hall).
    pub wing: Option<Sort>,
    /// Whether the name is part of the saved-shape key of the rooms below
    /// (the folder wing's hall is not, so shapes saved before the wings
    /// existed stay with their rooms).
    pub keyed: bool,
    /// Child rooms behind doors (halls only).
    pub children: Vec<usize>,
    /// Media hung on the walls (indices into the library), in time order.
    pub items: Vec<usize>,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    pub const ROOT: usize = 0;
}

/// A first grouping of media: a name, a time to sort by, and the items.
struct Group {
    name: String,
    time: i64,
    items: Vec<usize>,
}

pub fn build(lib: &Library) -> Tree {
    let mut tree = Tree { nodes: vec![Node::new("Entrance hall", None, None)] };
    if lib.media.is_empty() {
        return tree;
    }
    for sort in Sort::ALL {
        let hall = tree.nodes.len();
        tree.nodes.push(Node { keyed: sort != Sort::Folder, ..Node::new(sort.hall_name(), Some(sort), Some(Tree::ROOT)) });
        tree.nodes[Tree::ROOT].children.push(hall);
        let groups = match sort {
            Sort::Folder => by_folder(lib),
            Sort::Month => by_month(lib),
        };
        let leaves: Vec<usize> = groups.into_iter().map(|g| add_gallery(&mut tree, g, sort)).collect();
        attach(&mut tree, hall, leaves, lib, 0, sort);
    }
    tree
}

impl Node {
    fn new(name: impl Into<String>, wing: Option<Sort>, parent: Option<usize>) -> Node {
        Node { name: name.into(), wing, keyed: true, children: vec![], items: vec![], parent }
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// "March 2010".
pub fn month_name(year: i64, month: u32) -> String {
    format!("{} {year}", MONTHS[(month.clamp(1, 12) - 1) as usize])
}

/// One gallery per month, in time order.
fn by_month(lib: &Library) -> Vec<Group> {
    let mut months: BTreeMap<(i64, u32), Vec<usize>> = BTreeMap::new();
    for (i, m) in lib.media.iter().enumerate() {
        months.entry(year_month(m.time)).or_default().push(i);
    }
    months.into_iter().map(|((y, mo), items)| make_group(lib, month_name(y, mo), items)).collect()
}

/// Galleries by folder; media lying directly in the root are grouped by
/// capture month. Sorted by time, then name.
fn by_folder(lib: &Library) -> Vec<Group> {
    let mut by_folder: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
    let mut loose: BTreeMap<(i64, u32), Vec<usize>> = BTreeMap::new();
    for (i, m) in lib.media.iter().enumerate() {
        match m.rel.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(folder) => by_folder.entry(folder.to_path_buf()).or_default().push(i),
            None => loose.entry(year_month(m.time)).or_default().push(i),
        }
    }
    let mut groups = Vec::new();
    for (folder, items) in by_folder {
        groups.push(make_group(lib, folder.to_string_lossy().replace('\\', "/"), items));
    }
    for ((y, mo), items) in loose {
        groups.push(make_group(lib, format!("{y}-{mo:02}"), items));
    }
    groups.sort_by(|a, b| a.time.cmp(&b.time).then_with(|| a.name.cmp(&b.name)));
    groups
}

fn make_group(lib: &Library, name: String, mut items: Vec<usize>) -> Group {
    items.sort_by(|&a, &b| order(&lib.media[a], &lib.media[b]));
    let mut times: Vec<i64> = items.iter().map(|&i| lib.media[i].time).collect();
    times.sort_unstable();
    let time = times[times.len() / 2];
    Group { name, time, items }
}

fn order(a: &Media, b: &Media) -> std::cmp::Ordering {
    a.time.cmp(&b.time).then_with(|| a.rel.cmp(&b.rel))
}

/// A gallery, continued in further rooms when it has too much to hang.
fn add_gallery(tree: &mut Tree, g: Group, sort: Sort) -> usize {
    let parts: Vec<&[usize]> = g.items.chunks(MAX_PER_ROOM).collect();
    let n = parts.len();
    let first = tree.nodes.len();
    for (k, part) in parts.into_iter().enumerate() {
        let name = if n == 1 { g.name.clone() } else { format!("{} ({}/{})", g.name, k + 1, n) };
        let id = tree.nodes.len();
        tree.nodes.push(Node { items: part.to_vec(), ..Node::new(name, Some(sort), None) });
        if k > 0 {
            // Each part opens into the next.
            tree.nodes[id - 1].children.push(id);
            tree.nodes[id].parent = Some(id - 1);
        }
    }
    first
}

/// Hang `rooms` under `hall`, through intermediate halls when there are
/// more than [`MAX_DOORS`].
fn attach(tree: &mut Tree, hall: usize, rooms: Vec<usize>, lib: &Library, depth: usize, sort: Sort) {
    if rooms.len() <= MAX_DOORS || depth > 6 {
        for r in rooms {
            tree.nodes[r].parent = Some(hall);
            tree.nodes[hall].children.push(r);
        }
        return;
    }
    for (name, members) in split(tree, &rooms, lib) {
        let id = tree.nodes.len();
        tree.nodes.push(Node::new(name, Some(sort), Some(hall)));
        tree.nodes[hall].children.push(id);
        attach(tree, id, members, lib, depth + 1, sort);
    }
}

/// Split rooms into at most [`MAX_DOORS`] runs: by decade or year when that
/// gives a walkable number of runs, else into even runs named by their
/// first and last rooms.
fn split(tree: &Tree, rooms: &[usize], lib: &Library) -> Vec<(String, Vec<usize>)> {
    let year_of = |r: usize| -> i64 {
        let node = &tree.nodes[r];
        node.items.first().map_or(0, |&i| year_month(lib.media[i].time).0)
    };
    for (label, key) in [("s", 10i64), ("", 1i64)] {
        let mut runs: Vec<(i64, Vec<usize>)> = Vec::new();
        for &r in rooms {
            let k = year_of(r).div_euclid(key) * key;
            match runs.last_mut() {
                Some((last, v)) if *last == k => v.push(r),
                _ => runs.push((k, vec![r])),
            }
        }
        if runs.len() >= 2 && runs.len() <= MAX_DOORS {
            return runs.into_iter().map(|(k, v)| (format!("{k}{label}"), v)).collect();
        }
    }
    let per = rooms.len().div_ceil(MAX_DOORS);
    rooms
        .chunks(per)
        .map(|c| {
            let a = &tree.nodes[c[0]].name;
            let b = &tree.nodes[*c.last().expect("chunk is not empty")].name;
            (if a == b { a.clone() } else { format!("{a} to {b}") }, c.to_vec())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{days_from_civil, Kind};

    fn lib(paths: &[(&str, i32, u32)]) -> Library {
        Library {
            root: PathBuf::from("/m"),
            media: paths
                .iter()
                .map(|&(p, y, mo)| Media {
                    rel: PathBuf::from(p),
                    kind: Kind::Photo,
                    width: 4,
                    height: 3,
                    time: days_from_civil(y as i64, mo as i64, 10) * 86400,
                    bytes: 1,
                    live: None,
                    gps: None,
                })
                .collect(),
            unreadable: vec![],
        }
    }

    fn wing(t: &Tree, sort: Sort) -> usize {
        t.nodes[0].children.iter().copied().find(|&c| t.nodes[c].wing == Some(sort)).expect("wing")
    }

    fn names(t: &Tree, hall: usize) -> Vec<&str> {
        t.nodes[hall].children.iter().map(|&c| t.nodes[c].name.as_str()).collect()
    }

    #[test]
    fn the_entrance_hall_opens_into_one_wing_per_sorting() {
        let t = build(&lib(&[("a/1.jpg", 2010, 1)]));
        assert_eq!(names(&t, 0), ["Folders", "Months"]);
        assert!(!t.nodes[wing(&t, Sort::Folder)].keyed && t.nodes[wing(&t, Sort::Month)].keyed);
        assert!(build(&lib(&[])).nodes.len() == 1, "an empty library is just the hall");
    }

    #[test]
    fn folders_become_galleries() {
        let t = build(&lib(&[("a/1.jpg", 2010, 1), ("a/2.jpg", 2010, 2), ("b/3.jpg", 2012, 1)]));
        let f = wing(&t, Sort::Folder);
        assert_eq!(names(&t, f), ["a", "b"]);
        assert_eq!(t.nodes[t.nodes[f].children[0]].items.len(), 2);
    }

    #[test]
    fn flat_folder_groups_by_month() {
        let t = build(&lib(&[("1.jpg", 2010, 1), ("2.jpg", 2010, 1), ("3.jpg", 2011, 5)]));
        assert_eq!(names(&t, wing(&t, Sort::Folder)), ["2010-01", "2011-05"]);
    }

    #[test]
    fn the_month_wing_ignores_folders() {
        let t = build(&lib(&[("a/1.jpg", 2010, 1), ("b/2.jpg", 2010, 1), ("a/3.jpg", 2011, 5)]));
        let m = wing(&t, Sort::Month);
        assert_eq!(names(&t, m), ["January 2010", "May 2011"]);
        assert_eq!(t.nodes[t.nodes[m].children[0]].items.len(), 2);
    }

    #[test]
    fn many_folders_split_into_walkable_halls() {
        let mut v = Vec::new();
        let names: Vec<String> = (0..260).map(|i| format!("{}-{:02}/x.jpg", 2000 + i / 12, i % 12 + 1)).collect();
        for (i, n) in names.iter().enumerate() {
            v.push((n.as_str(), 2000 + (i / 12) as i32, (i % 12 + 1) as u32));
        }
        let t = build(&lib(&v));
        for n in &t.nodes {
            assert!(n.children.len() <= MAX_DOORS, "{} has {} doors", n.name, n.children.len());
        }
        let leaves = t.nodes.iter().filter(|n| !n.items.is_empty() && n.wing == Some(Sort::Folder)).count();
        assert_eq!(leaves, 260);
    }
}
