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
pub const MAX_DOORS: usize = 12;
/// The Months hall opens straight into every year up to this many (Arnd:
/// "just build a bigger room. Only if there are more than 50 years go for
/// decades"); more gather into decade halls named "1990 to 1999".
pub const MAX_YEAR_DOORS: usize = 50;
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
    /// Where it was taken: the map hall (`maproom.rs`) makes doors from the
    /// GPS points; pictures with no place hang behind a wall door.
    Place,
}

impl Sort {
    /// Every wing, in the order of the doors in the entrance hall.
    pub const ALL: [Sort; 3] = [Sort::Folder, Sort::Month, Sort::Place];

    pub fn hall_name(self) -> &'static str {
        match self {
            Sort::Folder => "Folders",
            Sort::Month => "Months",
            Sort::Place => "Places",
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
            Sort::Month => {
                // A hall of years, each opening into its months (Arnd).
                let years = by_year(&mut tree, lib, 0..lib.media.len());
                attach_years(&mut tree, hall, years, lib);
                continue;
            }
            Sort::Place => no_place(lib),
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

/// One hall per year, in time order, each with a door for every month that
/// has pictures (at most 12). Returns the year halls, not yet attached.
fn by_year(tree: &mut Tree, lib: &Library, items: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut months: BTreeMap<i64, BTreeMap<u32, Vec<usize>>> = BTreeMap::new();
    for i in items {
        let (y, mo) = year_month(lib.media[i].time);
        months.entry(y).or_default().entry(mo).or_default().push(i);
    }
    let mut years = Vec::new();
    for (y, ms) in months {
        let hall = tree.nodes.len();
        tree.nodes.push(Node::new(y.to_string(), Some(Sort::Month), None));
        for (mo, items) in ms {
            let g = add_gallery(tree, make_group(lib, month_name(y, mo), items), Sort::Month);
            tree.nodes[g].parent = Some(hall);
            tree.nodes[hall].children.push(g);
        }
        years.push(hall);
    }
    years
}

/// Hang year halls under `hall`: each year its own door up to
/// [`MAX_YEAR_DOORS`], else decade halls named "1990 to 1999".
fn attach_years(tree: &mut Tree, hall: usize, years: Vec<usize>, lib: &Library) {
    let sort = Sort::Month;
    if years.len() <= MAX_YEAR_DOORS {
        for y in years {
            tree.nodes[y].parent = Some(hall);
            tree.nodes[hall].children.push(y);
        }
    } else {
        let mut decades: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
        for y in years {
            let year: i64 = tree.nodes[y].name.parse().unwrap_or(0);
            decades.entry(year.div_euclid(10) * 10).or_default().push(y);
        }
        let halls: Vec<usize> = decades
            .into_iter()
            .map(|(d, ys)| {
                let id = tree.nodes.len();
                tree.nodes.push(Node::new(format!("{d} to {}", d + 9), Some(sort), None));
                for y in ys {
                    tree.nodes[y].parent = Some(id);
                    tree.nodes[id].children.push(y);
                }
                id
            })
            .collect();
        attach(tree, hall, halls, lib, 0, sort);
    }
}

/// Hang `items` under `hall` (a new node at the end of the tree) as years
/// and months, for a door that opens onto more pictures than one room holds.
pub fn hang_by_month(tree: &mut Tree, lib: &Library, hall: usize, items: &[usize]) {
    let years = by_year(tree, lib, items.iter().copied());
    attach_years(tree, hall, years, lib);
}

/// The pictures with no GPS position: one gallery (continued as needed).
fn no_place(lib: &Library) -> Vec<Group> {
    let items: Vec<usize> = (0..lib.media.len()).filter(|&i| lib.media[i].gps.is_none()).collect();
    if items.is_empty() {
        return Vec::new();
    }
    vec![make_group(lib, "Unknown places".into(), items)]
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
        let mut node = &tree.nodes[r];
        while node.items.is_empty() {
            match node.children.first() {
                Some(&c) => node = &tree.nodes[c],
                None => return 0,
            }
        }
        year_month(lib.media[node.items[0]].time).0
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
        assert_eq!(names(&t, 0), ["Folders", "Months", "Places"]);
        assert_eq!(names(&t, wing(&t, Sort::Place)), ["Unknown places"], "a picture with no GPS hangs behind a wall door");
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
        assert_eq!(names(&t, m), ["2010", "2011"]);
        let y2010 = t.nodes[m].children[0];
        assert_eq!(names(&t, y2010), ["January 2010"]);
        assert_eq!(t.nodes[t.nodes[y2010].children[0]].items.len(), 2);
    }

    #[test]
    fn a_year_hall_has_a_door_for_each_month_with_pictures() {
        let v: Vec<(&str, i32, u32)> = (1..=12).filter(|m| m % 4 != 0).map(|m| ("x.jpg", 2019, m)).collect();
        let t = build(&lib(&v));
        let m = wing(&t, Sort::Month);
        assert_eq!(names(&t, m), ["2019"], "one year is still a hall of years");
        let months = names(&t, t.nodes[m].children[0]);
        assert_eq!(months.len(), 9, "empty months are left out: {months:?}");
        assert_eq!(months[0], "January 2019");
    }

    #[test]
    fn every_year_has_its_own_door_in_the_months_hall() {
        let v: Vec<(&str, i32, u32)> = (1990..2024).map(|y| ("x.jpg", y, 6)).collect();
        let t = build(&lib(&v));
        let m = wing(&t, Sort::Month);
        assert_eq!(t.nodes[m].children.len(), 34, "no decade halls in between");
        assert_eq!(names(&t, m)[0], "1990");
        let v: Vec<(&str, i32, u32)> = (1960..2024).map(|y| ("x.jpg", y, 6)).collect();
        let t = build(&lib(&v));
        let m = wing(&t, Sort::Month);
        assert_eq!(
            names(&t, m),
            ["1960 to 1969", "1970 to 1979", "1980 to 1989", "1990 to 1999", "2000 to 2009", "2010 to 2019", "2020 to 2029"],
            "more than 50 years: decades, named by their years"
        );
        assert_eq!(names(&t, t.nodes[m].children[0])[0], "1960");
    }

    #[test]
    fn a_map_door_with_thousands_of_pictures_opens_onto_years_and_months() {
        let v: Vec<(&str, i32, u32)> = (0..2000).map(|i| ("x.jpg", 2015 + (i % 3), (i % 12 + 1) as u32)).collect();
        let l = lib(&v);
        let mut t = build(&l);
        let hall = t.nodes.len();
        t.nodes.push(Node::new("Lisbon", Some(Sort::Place), Some(0)));
        let items: Vec<usize> = (0..l.media.len()).collect();
        hang_by_month(&mut t, &l, hall, &items);
        assert_eq!(names(&t, hall), ["2015", "2016", "2017"]);
        let hung: usize = t.nodes[hall..].iter().map(|n| n.items.len()).sum();
        assert_eq!(hung, 2000, "every picture hangs once");
        assert!(t.nodes[hall..].iter().all(|n| n.items.len() <= MAX_PER_ROOM), "no room holds more than one room's worth");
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
            let most = if n.name == "Months" { MAX_YEAR_DOORS } else { MAX_DOORS };
            assert!(n.children.len() <= most, "{} has {} doors", n.name, n.children.len());
        }
        let leaves = t.nodes.iter().filter(|n| !n.items.is_empty() && n.wing == Some(Sort::Folder)).count();
        assert_eq!(leaves, 260);
    }
}
