//! Room plans: a floor polygon, its walls, the doors in them and where each
//! picture hangs. Pure geometry, no Engine calls, so it is tested without a
//! GPU. `build.rs` turns a plan into meshes.
//!
//! Conventions: a plan is in the room's own frame, floor at y = 0, the
//! polygon counter-clockwise in (x, z) (so the inside is to the left of each
//! edge and the inward normal of an edge with direction d is (-d.z, d.x)).

use engine::glam::{Vec2, Vec3};

pub const DOOR_W: f32 = 1.7;
pub const DOOR_H: f32 = 2.7;
/// Wall kept clear of pictures round a door (its surround and sconces).
pub const DOOR_SPACE: f32 = 3.6;
/// Door to door along a wall: the stone surrounds with a narrow pier between
/// (Arnd: "Doors do not need much room between them."). Door plates stay
/// narrower (at most the door plus 0.7 m); one sconce lights each pier.
pub const DOOR_PITCH: f32 = 3.0;
/// Kept free at each corner.
pub const CORNER: f32 = 0.9;
pub const WALL_T: f32 = 0.8;
/// The long side of a picture, metres.
pub const PICTURE_LONG: f32 = 1.25;
/// Moulding round a picture: frame and mat, each side.
pub const FRAME: f32 = 0.07;
pub const MAT: f32 = 0.06;
pub const GAP: f32 = 0.55;
pub const EYE_ROW: f32 = 1.62;

/// A door on a wall edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Door {
    pub edge: usize,
    /// Distance of the door's centre from the edge's start.
    pub at: f32,
}

/// One picture on a wall.
#[derive(Clone, Copy, Debug)]
pub struct Hung {
    /// Index into the room's item list.
    pub slot: usize,
    /// Centre of the picture surface, room frame.
    pub center: Vec3,
    /// Inward normal of its wall (the way the picture faces).
    pub normal: Vec3,
    /// Picture size without frame.
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub floor: Vec<Vec2>,
    pub height: f32,
    pub doors: Vec<Door>,
    pub hung: Vec<Hung>,
}

/// Picture size for an aspect ratio (width / height).
pub fn picture_size(aspect: f32) -> (f32, f32) {
    let a = aspect.clamp(0.25, 4.0);
    if a >= 1.0 {
        (PICTURE_LONG, PICTURE_LONG / a)
    } else {
        (PICTURE_LONG * a, PICTURE_LONG)
    }
}

impl Plan {
    pub fn edge(&self, i: usize) -> (Vec2, Vec2) {
        let n = self.floor.len();
        (self.floor[i], self.floor[(i + 1) % n])
    }

    pub fn edge_len(&self, i: usize) -> f32 {
        let (a, b) = self.edge(i);
        (b - a).length()
    }

    /// Unit direction and inward normal of an edge, in (x, z).
    pub fn edge_frame(&self, i: usize) -> (Vec2, Vec2) {
        let (a, b) = self.edge(i);
        let d = (b - a).normalize();
        (d, Vec2::new(-d.y, d.x))
    }

    /// The door's centre on the floor, its inward normal (3D, room frame).
    pub fn door_pose(&self, door: &Door) -> (Vec3, Vec3) {
        let (a, _) = self.edge(door.edge);
        let (d, n) = self.edge_frame(door.edge);
        let p = a + d * door.at;
        (Vec3::new(p.x, 0.0, p.y), Vec3::new(n.x, 0.0, n.y))
    }

    /// The open stretches of an edge: [from, to) intervals between doors and
    /// corners, distances from the edge start.
    pub fn free_runs(&self, edge: usize, margin: f32) -> Vec<(f32, f32)> {
        let len = self.edge_len(edge);
        let mut cuts: Vec<(f32, f32)> = self.doors.iter().filter(|d| d.edge == edge).map(|d| (d.at - DOOR_SPACE * 0.5, d.at + DOOR_SPACE * 0.5)).collect();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut runs = Vec::new();
        let mut from = margin;
        for (a, b) in cuts {
            if a > from {
                runs.push((from, a));
            }
            from = from.max(b);
        }
        if len - margin > from {
            runs.push((from, len - margin));
        }
        runs
    }

    /// Whether the corner at vertex `v` points into the room (an inside
    /// corner of an L, the edges of a pier): the next wall turns away from
    /// the room side of the one before.
    pub fn reflex(&self, v: usize) -> bool {
        let n = self.floor.len();
        let (_, inward_prev) = self.edge_frame((v + n - 1) % n);
        let (d_next, _) = self.edge_frame(v % n);
        d_next.dot(inward_prev) < -1e-4
    }

    /// Wall pieces of an edge as (from, to) between door gaps (the door
    /// openings themselves, not the surround), for walls and collision.
    pub fn solid_runs(&self, edge: usize) -> Vec<(f32, f32)> {
        let len = self.edge_len(edge);
        let mut cuts: Vec<(f32, f32)> = self.doors.iter().filter(|d| d.edge == edge).map(|d| (d.at - DOOR_W * 0.5, d.at + DOOR_W * 0.5)).collect();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut runs = Vec::new();
        let mut from = 0.0;
        for (a, b) in cuts {
            runs.push((from, a));
            from = b;
        }
        runs.push((from, len));
        runs
    }

    /// Distance from `p` to the nearest wall line segment.
    pub fn wall_distance(&self, p: Vec2) -> f32 {
        (0..self.floor.len())
            .map(|i| {
                let (a, b) = self.edge(i);
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
                (a + ab * t - p).length()
            })
            .fold(f32::MAX, f32::min)
    }

    pub fn contains(&self, p: Vec2) -> bool {
        let mut inside = false;
        let n = self.floor.len();
        for i in 0..n {
            let (a, b) = (self.floor[i], self.floor[(i + 1) % n]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
        inside
    }
}

/// What a room has to hold.
pub struct Needs<'a> {
    /// Aspect ratios of the media to hang, in order.
    pub aspects: &'a [f32],
    /// Doors to children (the back door is extra).
    pub child_doors: usize,
    pub has_back_door: bool,
}

/// Plan a rectangular room big enough for its pictures and doors. The back
/// door is door 0 (middle of edge 0), then the child doors.
pub fn plan_room(needs: &Needs) -> Plan {
    let sizes: Vec<(f32, f32)> = needs.aspects.iter().map(|&a| picture_size(a)).collect();
    let run: f32 = sizes.iter().map(|s| s.0 + 2.0 * (FRAME + MAT) + GAP).sum();
    let two_rows = run > 70.0;
    let wall_need = if two_rows { run * 0.55 } else { run };
    let doors = needs.child_doors + usize::from(needs.has_back_door);
    let perimeter = wall_need + doors as f32 * DOOR_SPACE + 8.0 * CORNER + 2.0;
    // A room 1.5 times as long as wide.
    let mut w = (perimeter / 5.0 * 1.5).max(9.0);
    let mut d = (w / 1.5).max(7.0);
    if needs.aspects.is_empty() {
        // A hall: room for its doors and a little more.
        w = if doors > crate::layout::MAX_DOORS + 1 {
            // Many doors (the hall of years): round all four walls.
            (doors as f32 * DOOR_PITCH / 3.4 + 4.0).max(12.0)
        } else {
            (doors as f32 * DOOR_PITCH * 0.5 + 6.0).max(12.0)
        };
        d = (w * 0.8).max(10.0);
    }
    let height = if needs.aspects.is_empty() {
        7.5
    } else if two_rows {
        6.5
    } else {
        5.2
    };
    // The estimate above ignores the space lost at the end of each wall
    // run; grow the room a little at a time until everything fits.
    for _ in 0..60 {
        let floor = vec![Vec2::new(-w * 0.5, -d * 0.5), Vec2::new(w * 0.5, -d * 0.5), Vec2::new(w * 0.5, d * 0.5), Vec2::new(-w * 0.5, d * 0.5)];
        let mut plan = Plan { floor, height, doors: vec![], hung: vec![] };
        if needs.has_back_door {
            plan.doors.push(Door { edge: 0, at: w * 0.5 });
        }
        if place_child_doors(&mut plan, needs.child_doors, needs.has_back_door) && hang(&mut plan, &sizes, two_rows) {
            return plan;
        }
        w *= 1.05;
        d *= 1.05;
    }
    panic!("no room up to {w:.0} m fits {} pictures and {} doors (planner bug)", sizes.len(), doors)
}

/// The map hall of the Places wing: a round hall (16 sides) for the
/// floor map and its obelisk doors, the back door on edge 0 and the wall
/// doors (pictures with no place) round the far side.
pub fn round_hall(child_doors: usize, has_back_door: bool) -> Plan {
    const SIDES: usize = 16;
    let r = MAP_HALL_R / (std::f32::consts::PI / SIDES as f32).cos();
    let floor: Vec<Vec2> = (0..SIDES)
        .map(|k| {
            let a = -std::f32::consts::FRAC_PI_2 - std::f32::consts::PI / SIDES as f32 + k as f32 * std::f32::consts::TAU / SIDES as f32;
            Vec2::new(a.cos() * r, a.sin() * r)
        })
        .collect();
    let mut plan = Plan { floor, height: MAP_HALL_HEIGHT, doors: vec![], hung: vec![] };
    let mid = plan.edge_len(0) * 0.5;
    if has_back_door {
        plan.doors.push(Door { edge: 0, at: mid });
    }
    // The far side first, then out from it both ways.
    let mut edges = vec![SIDES / 2];
    for k in 1..SIDES / 2 {
        edges.push(SIDES / 2 + k);
        edges.push(SIDES / 2 - k);
    }
    for &e in edges.iter().take(child_doors.min(SIDES - 1)) {
        plan.doors.push(Door { edge: e, at: mid });
    }
    plan
}

/// The map hall's inner radius (to the middle of its walls) and height.
pub const MAP_HALL_R: f32 = 14.0;
pub const MAP_HALL_HEIGHT: f32 = 9.0;

/// Hang pictures on a given floor, height and doors (a room the visitor
/// shaped): one row if they fit, else two rows if the room is high enough.
/// `Err` says why they do not fit.
pub fn fit(floor: Vec<Vec2>, height: f32, doors: Vec<Door>, aspects: &[f32]) -> Result<Plan, String> {
    let sizes: Vec<(f32, f32)> = aspects.iter().map(|&a| picture_size(a)).collect();
    for two_rows in [false, true] {
        if two_rows && height < 4.6 {
            break;
        }
        let mut plan = Plan { floor: floor.clone(), height, doors: doors.clone(), hung: vec![] };
        if hang(&mut plan, &sizes, two_rows) {
            return Ok(plan);
        }
    }
    Err(format!("not enough wall for {} pictures", aspects.len()))
}

/// Child doors spread over the far wall first, then the side walls, then
/// beside the back door. False when the walls are too short for them.
fn place_child_doors(plan: &mut Plan, n: usize, back: bool) -> bool {
    if n == 0 {
        return true;
    }
    // Capacity of each edge in doors, in the order we fill them.
    let order = [2usize, 1, 3, 0];
    let mut left = n;
    let mut per_edge = [0usize; 4];
    while left > 0 {
        let mut progressed = false;
        for &e in &order {
            if left == 0 {
                break;
            }
            let len = plan.edge_len(e);
            let taken = per_edge[e] + usize::from(back && e == 0);
            let cap = ((len - 2.0 * CORNER) / DOOR_PITCH).floor() as usize;
            if taken < cap {
                per_edge[e] += 1;
                left -= 1;
                progressed = true;
            }
        }
        if !progressed {
            return false;
        }
    }
    for &e in &order {
        let k = per_edge[e];
        if k == 0 {
            continue;
        }
        let len = plan.edge_len(e);
        if e == 0 && back {
            // Around the back door at the middle: alternate left and right.
            for j in 0..k {
                let side = if j % 2 == 0 { -1.0 } else { 1.0 };
                let step = (j / 2 + 1) as f32 * DOOR_PITCH;
                plan.doors.push(Door { edge: 0, at: len * 0.5 + side * step });
            }
        } else {
            for j in 0..k {
                plan.doors.push(Door { edge: e, at: len * (j as f32 + 0.5) / k as f32 });
            }
        }
    }
    true
}

/// Hang pictures along the free runs of every wall, in order, starting on
/// the left wall as one walks in. False when they do not all fit.
fn hang(plan: &mut Plan, sizes: &[(f32, f32)], two_rows: bool) -> bool {
    let n_edges = plan.floor.len();
    // Columns: one picture, or two stacked when the room hangs two rows.
    let mut columns: Vec<Vec<usize>> = Vec::new();
    let mut i = 0;
    while i < sizes.len() {
        if two_rows && i + 1 < sizes.len() {
            columns.push(vec![i, i + 1]);
            i += 2;
        } else {
            columns.push(vec![i]);
            i += 1;
        }
    }
    let col_w = |c: &Vec<usize>| c.iter().map(|&s| sizes[s].0).fold(0.0, f32::max) + 2.0 * (FRAME + MAT);
    // Lay the columns into runs, then centre each run's pictures.
    let mut runs: Vec<(usize, f32, f32)> = Vec::new();
    for k in 0..n_edges {
        let e = (n_edges - 1 + k) % n_edges; // start on edge 3 (the left wall)
        for (a, b) in plan.free_runs(e, CORNER) {
            if b > a {
                runs.push((e, a, b));
            }
        }
    }
    let mut next = 0;
    for (e, a, b) in runs {
        let mut used = Vec::new();
        let mut width = 0.0;
        while next < columns.len() {
            let w = col_w(&columns[next]);
            let add = if used.is_empty() { w } else { w + GAP };
            if width + add > b - a {
                break;
            }
            width += add;
            used.push(next);
            next += 1;
        }
        if used.is_empty() {
            continue;
        }
        // Spread the spare length evenly between the pictures of this run.
        let spare = (b - a) - width;
        let gap = GAP + spare / (used.len() as f32 + 1.0);
        let (p0, _) = plan.edge(e);
        let (d, n) = plan.edge_frame(e);
        let mut s = a + gap - GAP;
        for &c in &used {
            let w = col_w(&columns[c]);
            let mid = s + w * 0.5;
            let base = p0 + d * mid + n * 0.04;
            let col = &columns[c];
            for (row, &slot) in col.iter().enumerate() {
                let (pw, ph) = sizes[slot];
                // Two rows: the tallest lower frame (1.25 m picture) still
                // clears the dado rail (0.82 m) by 6 cm, the upper row sits
                // 12 cm above it (tests: no z-fighting in a room's parts).
                let y = match (col.len(), row) {
                    (2, 0) => 3.28,
                    (2, _) => 1.64,
                    _ => EYE_ROW,
                };
                plan.hung.push(Hung { slot, center: Vec3::new(base.x, y, base.y), normal: Vec3::new(n.x, 0.0, n.y), w: pw, h: ph });
            }
            s += w + gap;
        }
    }
    next == columns.len()
}

/// Triangulate a simple polygon (ear clipping). Returns index triples,
/// counter-clockwise in (x, z) like the polygon.
pub fn triangulate(poly: &[Vec2]) -> Vec<[usize; 3]> {
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    let mut out = Vec::new();
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut guard = 0;
    while idx.len() > 3 && guard < 10_000 {
        guard += 1;
        let n = idx.len();
        let mut clipped = false;
        for i in 0..n {
            let (ia, ib, ic) = (idx[(i + n - 1) % n], idx[i], idx[(i + 1) % n]);
            let (a, b, c) = (poly[ia], poly[ib], poly[ic]);
            if cross(a, b, c) <= 1e-6 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let p = poly[j];
                cross(a, b, p) > 0.0 && cross(b, c, p) > 0.0 && cross(c, a, p) > 0.0
            });
            if inside {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_round_hall_holds_its_doors_and_is_counter_clockwise() {
        let p = round_hall(3, true);
        assert_eq!(p.doors.len(), 4);
        let area: f32 = (0..p.floor.len()).map(|i| p.floor[i].perp_dot(p.floor[(i + 1) % p.floor.len()])).sum::<f32>() * 0.5;
        assert!(area > 600.0, "area {area}");
        assert!(p.edge_len(0) >= DOOR_SPACE + 2.0 * CORNER);
    }

    #[test]
    fn the_biggest_room_fits_its_grid_cell() {
        // Rooms stand on a hidden grid (palace::CELL = 160 m); a full room
        // with every door must leave a margin to the next cell.
        for aspect in [0.5f32, 0.75, 1.5, 2.4] {
            let aspects = vec![aspect; crate::layout::MAX_PER_ROOM];
            let p = plan_room(&Needs { aspects: &aspects, child_doors: crate::layout::MAX_DOORS, has_back_door: true });
            let (lo, hi) = p.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), q| (lo.min(*q), hi.max(*q)));
            let size = hi - lo;
            assert!(size.max_element() < 120.0, "aspect {aspect}: room is {size} m");
            assert_eq!(p.hung.len(), aspects.len());
        }
    }

    #[test]
    fn the_hall_of_years_holds_every_year_and_fits_its_cell() {
        let p = plan_room(&Needs { aspects: &[], child_doors: crate::layout::MAX_YEAR_DOORS, has_back_door: true });
        assert_eq!(p.doors.len(), crate::layout::MAX_YEAR_DOORS + 1);
        let (lo, hi) = p.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), q| (lo.min(*q), hi.max(*q)));
        assert!((hi - lo).max_element() < 120.0, "hall is {} m", hi - lo);
    }

    fn overlaps(a: &Hung, b: &Hung) -> bool {
        let pa = Vec2::new(a.center.x, a.center.z);
        let pb = Vec2::new(b.center.x, b.center.z);
        let same_wall = a.normal.abs_diff_eq(b.normal, 1e-4);
        let along = (pa - pb).length();
        same_wall && along < (a.w + b.w) * 0.5 + 2.0 * (FRAME + MAT) && (a.center.y - b.center.y).abs() < (a.h + b.h) * 0.5
    }

    #[test]
    fn every_picture_hangs_once_without_overlap() {
        for n in [0usize, 1, 7, 40, 160] {
            let aspects: Vec<f32> = (0..n).map(|i| if i % 3 == 0 { 0.75 } else { 1.33 }).collect();
            let p = plan_room(&Needs { aspects: &aspects, child_doors: 1, has_back_door: true });
            assert_eq!(p.hung.len(), n);
            for (i, a) in p.hung.iter().enumerate() {
                assert!(p.contains(Vec2::new(a.center.x, a.center.z)));
                for b in &p.hung[i + 1..] {
                    assert!(!overlaps(a, b), "pictures {} and {} overlap in a room of {n}", a.slot, b.slot);
                }
            }
        }
    }

    #[test]
    fn halls_fit_their_doors() {
        for n in 1..=crate::layout::MAX_DOORS {
            let p = plan_room(&Needs { aspects: &[], child_doors: n, has_back_door: true });
            assert_eq!(p.doors.len(), n + 1);
            for (i, a) in p.doors.iter().enumerate() {
                for b in &p.doors[i + 1..] {
                    if a.edge == b.edge {
                        assert!((a.at - b.at).abs() >= DOOR_PITCH - 1e-3);
                    }
                }
                assert!(a.at >= CORNER && a.at <= p.edge_len(a.edge) - CORNER);
            }
        }
    }

    #[test]
    fn triangulates_an_l_shape() {
        let l = [Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 2.0), Vec2::new(2.0, 2.0), Vec2::new(2.0, 4.0), Vec2::new(0.0, 4.0)];
        let tris = triangulate(&l);
        assert_eq!(tris.len(), 4);
        let area: f32 = tris.iter().map(|t| 0.5 * (l[t[1]] - l[t[0]]).perp_dot(l[t[2]] - l[t[0]])).sum();
        assert!((area - 12.0).abs() < 1e-4);
    }
}
#[cfg(test)]
mod every_count {
    use super::*;

    /// Every picture count with mixed shapes and door counts gets a room
    /// (a planner panic here crashed a real library on its first open).
    #[test]
    fn every_room_size_gets_a_plan() {
        let mut bad = 0;
        for pattern in 0..4 {
            for n in 0..=crate::layout::MAX_PER_ROOM {
                for doors in [0usize, 1, 10] {
                    let aspects: Vec<f32> = (0..n)
                        .map(|i| match pattern {
                            0 => 1.5,
                            1 => 0.75,
                            2 => {
                                if i % 2 == 0 {
                                    0.75
                                } else {
                                    1.5
                                }
                            }
                            _ => [1.33, 0.5625, 1.78, 0.75, 4.0][i % 5],
                        })
                        .collect();
                    let r = std::panic::catch_unwind(|| plan_room(&Needs { aspects: &aspects, child_doors: doors, has_back_door: true }));
                    if r.is_err() {
                        bad += 1;
                        if bad < 15 {
                            eprintln!("FAIL pattern {pattern} n {n} doors {doors}");
                        }
                    }
                }
            }
        }
        assert_eq!(bad, 0);
    }
}

/// Where a room's name goes: high on a wall, above whatever hangs there and
/// below the cornice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleSpot {
    pub edge: usize,
    /// Distance of the middle of the lettering from the edge's start.
    pub at: f32,
    /// Height of the baseline and of the capitals (m).
    pub base: f32,
    pub cap: f32,
    /// Longest the lettering may run along the wall.
    pub room: f32,
}

impl Plan {
    /// Height of the wall sconces' arms.
    pub fn sconce_height(&self) -> f32 {
        (self.height * 0.5).clamp(2.5, 3.1)
    }

    /// Where wall sconces go, as (wall point, inward normal): a pair flanking
    /// every door, and in halls (no pictures with their own lights) about
    /// every 4 m along the walls between doors.
    pub fn sconce_spots(&self, hall: bool) -> Vec<(Vec2, Vec2)> {
        let mut spots = Vec::new();
        for door in &self.doors {
            let (a, _) = self.edge(door.edge);
            let (d, n) = self.edge_frame(door.edge);
            for side in [-1.0f32, 1.0] {
                let mut at = door.at + side * (DOOR_W * 0.5 + 0.75);
                // A neighbour door close by: one sconce on the pier between.
                if let Some(o) = self.doors.iter().find(|o| o.edge == door.edge && (o.at - door.at) * side > 0.0 && (o.at - door.at).abs() < DOOR_SPACE) {
                    if side > 0.0 {
                        at = (o.at + door.at) * 0.5;
                    } else {
                        continue; // the door on that side places it
                    }
                }
                if at > 0.4 && at < self.edge_len(door.edge) - 0.4 {
                    spots.push((a + d * at, n));
                }
            }
        }
        if hall {
            for e in 0..self.floor.len() {
                let (a, _) = self.edge(e);
                let (d, n) = self.edge_frame(e);
                for (r0, r1) in self.free_runs(e, CORNER) {
                    let count = ((r1 - r0) / 4.0).floor() as usize;
                    for k in 0..count {
                        spots.push((a + d * (r0 + (r1 - r0) * (k as f32 + 0.5) / count as f32), n));
                    }
                }
            }
        }
        spots
    }

    /// The wall for the room's name: the one with the most free band
    /// between its pictures (or doors) and the cornice, preferring the wall
    /// that faces the visitor coming in through door `entry`.
    pub fn title_spot(&self, entry: Option<usize>) -> Option<TitleSpot> {
        let cornice = self.height - 0.55;
        // The wall the visitor faces on arriving: across from the door they
        // came in by, or in the entrance hall (no way in) the wall of its
        // first door, which the visitor faces at the start.
        let facing = match entry {
            Some(k) => Some(-self.edge_frame(self.doors[k].edge).1),
            None => self.doors.first().map(|d| self.edge_frame(d.edge).1),
        };
        let mut best: Option<(f32, TitleSpot)> = None;
        for e in 0..self.floor.len() {
            let (a, _) = self.edge(e);
            let (_, n) = self.edge_frame(e);
            let len = self.edge_len(e);
            if len < 3.0 {
                continue;
            }
            // The top of what is on this wall: picture frames with their
            // lights, door surrounds.
            let mut top: f32 = 0.0;
            for hg in &self.hung {
                let p = Vec2::new(hg.center.x, hg.center.z) - a;
                if p.dot(n).abs() < 0.3 && Vec2::new(hg.normal.x, hg.normal.z).dot(n) > 0.9 {
                    top = top.max(hg.center.y + hg.h * 0.5 + MAT + FRAME + 0.3);
                }
            }
            let has_door = self.doors.iter().any(|dr| dr.edge == e);
            if has_door {
                // The entrance hall (no way in) carries a wing's emblem over
                // each door (console::raise_emblems, about 0.45 m round
                // DOOR_H + 1.15); other rooms a name plate on the surround.
                top = top.max(if entry.is_none() { DOOR_H + 1.15 + 0.5 } else { DOOR_H + 0.62 });
            }
            // Wall sconces: flanking every door, and along every wall of a
            // hall (palace::light), their shades up to 0.35 m above the arm.
            if has_door || self.hung.is_empty() {
                top = top.max(self.sconce_height() + 0.4);
            }
            // Room for the gilt rule under the letters (palace::title).
            let top = top + 0.2;
            let band = cornice - top - 0.15;
            let cap = (band * 0.7).min(0.75);
            if cap < 0.22 {
                continue;
            }
            let base = top + 0.15 + (band - cap) * 0.5;
            // The wall in view wins over a bigger name on a wall behind or
            // beside the visitor (Arnd: "sometimes there are not").
            let bonus = facing.map_or(0.0, |f| f.dot(n).max(0.0) * 1.0);
            let score = cap + bonus + len * 0.005;
            let spot = TitleSpot { edge: e, at: len * 0.5, base, cap, room: len - 1.2 };
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, spot));
            }
        }
        best.map(|(_, s)| s)
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn a_name_fits_between_the_pictures_and_the_cornice() {
        let aspects = [1.5f32; 24];
        let p = plan_room(&Needs { aspects: &aspects, child_doors: 0, has_back_door: true });
        let s = p.title_spot(Some(0)).expect("a wall for the name");
        assert!(s.base + s.cap <= p.height - 0.55 + 1e-3);
        for hg in &p.hung {
            let on_wall = {
                let (a, _) = p.edge(s.edge);
                let (_, n) = p.edge_frame(s.edge);
                (Vec2::new(hg.center.x, hg.center.z) - a).dot(n).abs() < 0.3
            };
            if on_wall {
                assert!(hg.center.y + hg.h * 0.5 + MAT + FRAME < s.base, "letters over a picture");
            }
        }
        let hall = plan_room(&Needs { aspects: &[], child_doors: 6, has_back_door: false });
        assert!(hall.title_spot(None).is_some());
    }
}

#[cfg(test)]
mod title_everywhere {
    use super::*;

    /// Every planned room has a place for its name (Arnd: "sometimes there
    /// are not"). Slow-ish: many plans.
    #[test]
    #[ignore = "slow: run with --ignored"]
    fn every_planned_room_gets_a_title() {
        let mut missing = Vec::new();
        for n in (0..=crate::layout::MAX_PER_ROOM).step_by(7) {
            for doors in [0usize, 1, 3, 10] {
                for back in [false, true] {
                    // An entrance hall (no way back) has one door per
                    // sorting wing, a handful, each under an emblem.
                    if !back && doors > 3 {
                        continue;
                    }
                    let aspects: Vec<f32> = (0..n).map(|i| [1.33, 0.75, 1.78, 0.5625][i % 4]).collect();
                    let p = plan_room(&Needs { aspects: &aspects, child_doors: doors, has_back_door: back });
                    let entry = back.then_some(0);
                    match p.title_spot(entry) {
                        None => missing.push((n, doors, back)),
                        Some(s) => {
                            let (_, ns) = p.edge_frame(s.edge);
                            let ok = match entry {
                                // Across from the way in.
                                Some(k) => p.edge_frame(p.doors[k].edge).1.dot(ns) <= -0.5,
                                // The entrance hall: its door walls carry the
                                // wings' emblems, so any wall with room will do.
                                None => true,
                            };
                            if !ok {
                                missing.push((n, doors, back));
                            }
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "no name, or not facing the way in: {missing:?}");
    }
}
