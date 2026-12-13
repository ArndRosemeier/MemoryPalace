//! Rooms the visitor shapes. A [`Shape`] is a room's floor, height, doors and
//! finishes; the operations here move one part of it (a wall along its
//! normal, a corner along one of its walls, the ceiling up or down, a nook
//! pushed out of a stretch of wall) and check the result. Pure geometry, no
//! Engine calls, so every rule is tested without a GPU.
//!
//! The one way to change a room's shape is an operation here followed by
//! [`Shape::check`]; `palace.rs` then fits the pictures (`plan::fit`) and
//! rebuilds the room.
//!
//! Conventions as in `plan.rs`: (x, z) counter-clockwise, inward normal of
//! an edge with direction d is (-d.z, d.x). A positive move is outward (the
//! room grows); the editor turns "away from the viewer" into a sign.

use crate::plan::{Door, Plan, DOOR_W};
use engine::glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// One wheel notch, and one with Shift held.
pub const STEP: f32 = 0.5;
pub const FINE: f32 = 0.1;
pub const MIN_HEIGHT: f32 = 3.4;
pub const MAX_HEIGHT: f32 = 14.0;
/// Rooms stand on a 160 m grid; this leaves room to the next cell.
pub const MAX_SIZE: f32 = 120.0;
pub const MIN_WALL: f32 = 0.3;
/// A door's centre keeps this far from either end of its wall.
pub const DOOR_CLEAR: f32 = DOOR_W * 0.5 + 0.45;
/// Doors on one wall keep this far apart, centre to centre.
pub const DOOR_APART: f32 = DOOR_W + 0.9;
/// Shortest stretch of wall a nook is made from.
pub const MIN_NOOK: f32 = 0.8;

/// The finishes of a room, by name (see `build::finishes`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub walls: String,
    pub floor: String,
    pub ceiling: String,
}

impl Default for Look {
    fn default() -> Look {
        Look { walls: "Warm stucco".into(), floor: "Cream marble".into(), ceiling: "White plaster".into() }
    }
}

impl Look {
    /// The look a room starts with: halls in pale limestone, galleries in
    /// one of the deep gallery colours, chosen by the room's key so a room
    /// keeps its colour and neighbours differ.
    /// The entrance hall's: warm sandstone under a dark oak ceiling, after
    /// the scientist's-hall reference pictures (refs/hall2).
    pub fn entrance() -> Look {
        Look { walls: "Sandstone".into(), floor: "Cream marble".into(), ceiling: "Dark oak".into() }
    }

    pub fn for_room(key: &str, hall: bool) -> Look {
        if hall {
            return Look { walls: "Limestone".into(), floor: "Cream marble".into(), ceiling: "White plaster".into() };
        }
        const WALLS: [&str; 4] = ["Oxblood plaster", "Gallery green", "Prussian blue", "Warm stucco"];
        let h = key.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
        Look { walls: WALLS[(h % WALLS.len() as u32) as usize].into(), floor: "Cream marble".into(), ceiling: "White plaster".into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub floor: Vec<Vec2>,
    pub height: f32,
    /// In the room's door order (back door first, then children).
    pub doors: Vec<Door>,
    pub look: Look,
}

/// How a shape is stored in the library database.
#[derive(Serialize, Deserialize)]
struct Stored {
    floor: Vec<[f32; 2]>,
    height: f32,
    doors: Vec<(usize, f32)>,
    #[serde(default)]
    look: Look,
}

/// What a wheel notch acts on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Wall(usize),
    Corner(usize),
    Floor,
    Ceiling,
    /// A stretch of wall marked by dragging along it: becomes a nook.
    Stretch {
        edge: usize,
        from: f32,
        to: f32,
    },
}

impl Shape {
    pub fn of(plan: &Plan, look: Look) -> Shape {
        Shape { floor: plan.floor.clone(), height: plan.height, doors: plan.doors.clone(), look }
    }

    pub fn to_json(&self) -> String {
        let s = Stored {
            floor: self.floor.iter().map(|p| [p.x, p.y]).collect(),
            height: self.height,
            doors: self.doors.iter().map(|d| (d.edge, d.at)).collect(),
            look: self.look.clone(),
        };
        serde_json::to_string(&s).expect("a shape always serialises")
    }

    pub fn from_json(json: &str) -> Result<Shape, String> {
        let s: Stored = serde_json::from_str(json).map_err(|e| format!("stored room shape is damaged: {e}"))?;
        let shape = Shape {
            floor: s.floor.iter().map(|p| Vec2::new(p[0], p[1])).collect(),
            height: s.height,
            doors: s.doors.iter().map(|&(edge, at)| Door { edge, at }).collect(),
            look: s.look,
        };
        shape.check()?;
        Ok(shape)
    }

    pub fn edge(&self, i: usize) -> (Vec2, Vec2) {
        let n = self.floor.len();
        (self.floor[i % n], self.floor[(i + 1) % n])
    }

    pub fn edge_len(&self, i: usize) -> f32 {
        let (a, b) = self.edge(i);
        (b - a).length()
    }

    /// Unit direction and outward normal of an edge.
    pub fn edge_out(&self, i: usize) -> (Vec2, Vec2) {
        let (a, b) = self.edge(i);
        let d = (b - a).normalize_or_zero();
        (d, Vec2::new(d.y, -d.x))
    }

    fn door_points(&self) -> Vec<Vec2> {
        self.doors.iter().map(|d| self.edge(d.edge).0 + self.edge_out(d.edge).0 * d.at).collect()
    }

    pub fn area(&self) -> f32 {
        let n = self.floor.len();
        (0..n).map(|i| self.floor[i].perp_dot(self.floor[(i + 1) % n])).sum::<f32>() * 0.5
    }

    /// Why this shape cannot be a room, if it cannot.
    pub fn check(&self) -> Result<(), String> {
        let n = self.floor.len();
        if n < 3 || self.floor.iter().any(|p| !p.is_finite()) || !self.height.is_finite() {
            return Err("the room would have no floor".into());
        }
        if self.height < MIN_HEIGHT - 1e-3 {
            return Err(format!("the ceiling cannot go below {MIN_HEIGHT} m"));
        }
        if self.height > MAX_HEIGHT + 1e-3 {
            return Err(format!("the ceiling cannot go above {MAX_HEIGHT} m"));
        }
        for i in 0..n {
            if self.edge_len(i) < MIN_WALL - 1e-3 {
                return Err("a wall would get too short".into());
            }
            // Two walls folding back onto each other.
            let (d0, _) = self.edge_out((i + n - 1) % n);
            let (d1, _) = self.edge_out(i);
            if d0.dot(d1) < -0.999 {
                return Err("walls would fold onto each other".into());
            }
        }
        for i in 0..n {
            for j in i + 1..n {
                if j == i + 1 || (i == 0 && j == n - 1) {
                    continue;
                }
                let (a, b) = self.edge(i);
                let (c, d) = self.edge(j);
                if segments_touch(a, b, c, d) {
                    return Err("walls would cross".into());
                }
            }
        }
        if self.area() < 9.0 {
            return Err("the room would get too small".into());
        }
        let (lo, hi) = self.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        if (hi - lo).max_element() > MAX_SIZE {
            return Err(format!("a room cannot be longer than {MAX_SIZE} m"));
        }
        for (k, d) in self.doors.iter().enumerate() {
            if d.edge >= n {
                return Err("a door lost its wall".into());
            }
            let len = self.edge_len(d.edge);
            if d.at < DOOR_CLEAR - 1e-3 || d.at > len - DOOR_CLEAR + 1e-3 {
                return Err("a door needs more wall round it".into());
            }
            for e in &self.doors[k + 1..] {
                if e.edge == d.edge && (e.at - d.at).abs() < DOOR_APART - 1e-3 {
                    return Err("two doors would run into each other".into());
                }
            }
        }
        Ok(())
    }
}

/// Segments ab and cd meet (touching counts).
fn segments_touch(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let o = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    let eps = 1e-4;
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    if ((d1 > eps && d2 < -eps) || (d1 < -eps && d2 > eps)) && ((d3 > eps && d4 < -eps) || (d3 < -eps && d4 > eps)) {
        return true;
    }
    let on = |p: Vec2, q: Vec2, r: Vec2| o(p, q, r).abs() <= eps * (q - p).length().max(1.0) && r.cmpge(p.min(q) - eps).all() && r.cmple(p.max(q) + eps).all();
    on(c, d, a) || on(c, d, b) || on(a, b, c) || on(a, b, d)
}

/// Drop zero-length walls and corners that lie straight on a wall (a nook
/// pushed back flush leaves both).
fn simplify(mut f: Vec<Vec2>) -> Vec<Vec2> {
    loop {
        let n = f.len();
        if n <= 3 {
            return f;
        }
        let gone = (0..n).find(|&i| {
            let (p, c, q) = (f[(i + n - 1) % n], f[i], f[(i + 1) % n]);
            let (u, v) = (c - p, q - c);
            u.length() < 0.02 || (u.perp_dot(v).abs() < 1e-3 * u.length() * v.length() && u.dot(v) > 0.0)
        });
        match gone {
            Some(i) => {
                f.remove(i);
            }
            None => return f,
        }
    }
}

/// Put doors given as points back on the walls of `floor`.
fn reattach(floor: &[Vec2], points: &[Vec2]) -> Result<Vec<Door>, String> {
    let n = floor.len();
    points
        .iter()
        .map(|&p| {
            let mut best: Option<(f32, Door)> = None;
            for e in 0..n {
                let (a, b) = (floor[e], floor[(e + 1) % n]);
                let len = (b - a).length();
                if len < 1e-4 {
                    continue;
                }
                let d = (b - a) / len;
                let at = (p - a).dot(d);
                let off = (p - a).perp_dot(d).abs();
                if (-1e-3..=len + 1e-3).contains(&at) && off < 0.01 && best.is_none_or(|(o, _)| off < o) {
                    best = Some((off, Door { edge: e, at }));
                }
            }
            best.map(|b| b.1).ok_or_else(|| "a door would lose its wall".to_string())
        })
        .collect()
}

/// The edge of `floor` that contains point `p`, if any.
fn edge_through(floor: &[Vec2], p: Vec2) -> Option<usize> {
    let n = floor.len();
    (0..n).find(|&e| {
        let (a, b) = (floor[e], floor[(e + 1) % n]);
        let len = (b - a).length();
        let d = (b - a) / len.max(1e-6);
        let at = (p - a).dot(d);
        (-1e-3..=len + 1e-3).contains(&at) && (p - a).perp_dot(d).abs() < 0.01
    })
}

/// Where two lines meet (point and direction each), unless near parallel.
fn meet(p: Vec2, d: Vec2, q: Vec2, e: Vec2) -> Option<Vec2> {
    let den = d.perp_dot(e);
    if den.abs() < 0.05 {
        return None;
    }
    Some(p + d * ((q - p).perp_dot(e) / den))
}

/// Move wall `e` outward by `by` metres (negative: inward). Its neighbours
/// stretch to meet it. Returns the new shape and the wall's index in it
/// (None when it merged away).
pub fn move_wall(s: &Shape, e: usize, by: f32) -> Result<(Shape, Option<usize>), String> {
    let n = s.floor.len();
    let (a, b) = s.edge(e);
    let (d, out) = s.edge_out(e);
    let off = out * by;
    let mut points = s.door_points();
    for (k, door) in s.doors.iter().enumerate() {
        if door.edge == e {
            points[k] += off;
        }
    }
    let prev = s.floor[(e + n - 1) % n];
    let next = s.floor[(e + 2) % n];
    let mut floor = Vec::with_capacity(n + 2);
    for i in 0..n {
        if i == e {
            match meet(a + off, d, prev, a - prev) {
                Some(p) => floor.push(p),
                None => floor.extend([a, a + off]),
            }
        } else if i == (e + 1) % n {
            match meet(a + off, d, next, b - next) {
                Some(p) => floor.push(p),
                None => floor.extend([b + off, b]),
            }
        } else {
            floor.push(s.floor[i]);
        }
    }
    // The wall's middle, to find it again after simplifying.
    let mid = (a + b) * 0.5 + off;
    finish(s, floor, &points).map(|shape| {
        let at = edge_through(&shape.floor, mid);
        (shape, at)
    })
}

/// Move corner `v` by `by` metres along `along` (a unit direction, one of
/// its two walls). Doors keep their distance from the far end of each wall.
pub fn move_corner(s: &Shape, v: usize, along: Vec2, by: f32) -> Result<(Shape, Option<usize>), String> {
    let mut floor = s.floor.clone();
    let moved = floor[v] + along * by;
    floor[v] = moved;
    let tmp = Shape { floor: floor.clone(), ..s.clone() };
    let mut doors = s.doors.clone();
    // Doors on the wall before keep `at` (measured from its fixed start);
    // on the wall after, from its fixed end.
    for d in &mut doors {
        if d.edge == v {
            d.at = tmp.edge_len(v) - (s.edge_len(v) - d.at);
        }
    }
    let points = Shape { doors, ..tmp }.door_points();
    finish(s, floor, &points).map(|shape| {
        let at = shape.floor.iter().position(|p| p.distance(moved) < 1e-3);
        (shape, at)
    })
}

/// Push a nook out of wall `e` between `from` and `to` (metres from its
/// start) by `by` metres (negative: a pier into the room). Returns the
/// shape and the nook's back wall.
pub fn nook(s: &Shape, e: usize, from: f32, to: f32, by: f32) -> Result<(Shape, usize), String> {
    let (from, to) = (from.min(to), from.max(to));
    let len = s.edge_len(e);
    let (from, to) = (from.max(MIN_WALL), to.min(len - MIN_WALL));
    if to - from < MIN_NOOK {
        return Err(format!("mark at least {MIN_NOOK} m of wall for a nook"));
    }
    if s.doors.iter().any(|d| d.edge == e && d.at + DOOR_CLEAR > from && d.at - DOOR_CLEAR < to) {
        return Err("a nook cannot cut through a door".into());
    }
    let (a, _) = s.edge(e);
    let (d, out) = s.edge_out(e);
    let (p1, p2) = (a + d * from, a + d * to);
    let mut floor = s.floor.clone();
    floor.splice(e + 1..e + 1, [p1, p1 + out * by, p2 + out * by, p2]);
    let mut shape = Shape { floor, height: s.height, doors: s.doors.clone(), look: s.look.clone() };
    // Doors past the nook, on this wall or later ones, shift by the four
    // new corners.
    for door in &mut shape.doors {
        if door.edge == e && door.at >= to {
            door.edge += 4;
            door.at -= to;
        } else if door.edge > e {
            door.edge += 4;
        }
    }
    shape.check()?;
    Ok((shape, e + 2))
}

/// Raise (positive) or lower the ceiling.
pub fn move_ceiling(s: &Shape, by: f32) -> Result<Shape, String> {
    let shape = Shape { height: ((s.height + by) * 100.0).round() / 100.0, ..s.clone() };
    shape.check()?;
    Ok(shape)
}

fn finish(s: &Shape, floor: Vec<Vec2>, door_points: &[Vec2]) -> Result<Shape, String> {
    let floor = simplify(floor);
    let doors = reattach(&floor, door_points)?;
    let shape = Shape { floor, height: s.height, doors, look: s.look.clone() };
    shape.check()?;
    Ok(shape)
}

/// What a ray from the eye (room frame) hits first: a wall (with the
/// distance along it), a corner, the floor or the ceiling.
pub fn pick(s: &Shape, eye: Vec3, dir: Vec3) -> Option<(Part, Vec3, f32)> {
    let n = s.floor.len();
    let mut best: Option<(f32, Part, Vec3, f32)> = None;
    let mut take = |t: f32, part: Part, along: f32| {
        if t > 0.0 && best.is_none_or(|b| t < b.0) {
            best = Some((t, part, eye + dir * t, along));
        }
    };
    let flat = Vec2::new(dir.x, dir.z);
    let e2 = Vec2::new(eye.x, eye.z);
    for i in 0..n {
        let (a, _) = s.edge(i);
        let (d, out) = s.edge_out(i);
        let den = flat.dot(out);
        if den <= 1e-5 {
            continue;
        }
        let t = (a - e2).dot(out) / den;
        let p = eye + dir * t;
        let along = (Vec2::new(p.x, p.z) - a).dot(d);
        let len = s.edge_len(i);
        if (0.0..=len).contains(&along) && (0.0..=s.height).contains(&p.y) {
            let part = if along < 0.45 {
                Part::Corner(i)
            } else if along > len - 0.45 {
                Part::Corner((i + 1) % n)
            } else {
                Part::Wall(i)
            };
            take(t, part, along);
        }
    }
    let inside = |p: Vec3| Plan { floor: s.floor.clone(), height: s.height, doors: vec![], hung: vec![] }.contains(Vec2::new(p.x, p.z));
    if dir.y < -1e-5 {
        let t = -eye.y / dir.y;
        if inside(eye + dir * t) {
            take(t, Part::Floor, 0.0);
        }
    }
    if dir.y > 1e-5 {
        let t = (s.height - eye.y) / dir.y;
        if inside(eye + dir * t) {
            take(t, Part::Ceiling, 0.0);
        }
    }
    best.map(|b| (b.1, b.2, b.3))
}

/// Move a part one notch "away from the viewer" (`away` true) or towards
/// them. `look` is the view direction; `step` the notch length. Returns the
/// new shape and the part to keep selected (None: deselect).
pub fn nudge(s: &Shape, part: Part, eye: Vec3, look: Vec3, away: bool, step: f32) -> Result<(Shape, Option<Part>), String> {
    let sign = if away { 1.0 } else { -1.0 };
    let e2 = Vec2::new(eye.x, eye.z);
    match part {
        Part::Wall(e) => {
            // Away from the eye along the wall's normal: outward when the
            // wall is in front, as it is from inside the room.
            let (a, b) = s.edge(e);
            let (_, out) = s.edge_out(e);
            let facing = ((a + b) * 0.5 - e2).dot(out).signum();
            let (shape, at) = move_wall(s, e, sign * facing * step)?;
            Ok((shape, at.map(Part::Wall)))
        }
        Part::Corner(v) => {
            let n = s.floor.len();
            let c = s.floor[v];
            let towards = [(s.floor[(v + n - 1) % n] - c).normalize_or_zero(), (s.floor[(v + 1) % n] - c).normalize_or_zero()];
            let view = (c - e2).normalize_or(Vec2::new(look.x, look.z));
            let axis = if towards[0].dot(view).abs() >= towards[1].dot(view).abs() { towards[0] } else { towards[1] };
            let axis = if axis.dot(view) < 0.0 { -axis } else { axis };
            let (shape, at) = move_corner(s, v, axis, sign * step)?;
            Ok((shape, at.map(Part::Corner)))
        }
        Part::Ceiling => {
            let up = if look.y >= 0.0 || s.height > eye.y { 1.0 } else { -1.0 };
            Ok((move_ceiling(s, sign * up * step)?, Some(Part::Ceiling)))
        }
        Part::Floor => Err("the floor stays where it is: choose a finish for it below".into()),
        Part::Stretch { edge, from, to } => {
            let (a, b) = s.edge(edge);
            let (_, out) = s.edge_out(edge);
            let facing = ((a + b) * 0.5 - e2).dot(out).signum();
            let (shape, back) = nook(s, edge, from, to, sign * facing * step)?;
            Ok((shape, Some(Part::Wall(back))))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: f32, d: f32) -> Shape {
        let floor = vec![Vec2::new(-w * 0.5, -d * 0.5), Vec2::new(w * 0.5, -d * 0.5), Vec2::new(w * 0.5, d * 0.5), Vec2::new(-w * 0.5, d * 0.5)];
        Shape { floor, height: 5.0, doors: vec![Door { edge: 0, at: w * 0.5 }, Door { edge: 2, at: w * 0.5 }], look: Look::default() }
    }

    #[test]
    fn a_wall_moves_along_its_normal_and_takes_its_door() {
        let s = rect(10.0, 8.0);
        let (m, at) = move_wall(&s, 0, 0.5).unwrap();
        assert_eq!(at, Some(0));
        assert!((m.area() - 10.0 * 8.5).abs() < 1e-3);
        assert_eq!(m.floor.len(), 4);
        // The door stays in the middle of its wall, now 0.5 m further out.
        assert!((m.doors[0].at - 5.0).abs() < 1e-3);
        let p = m.door_points()[0];
        assert!((p - Vec2::new(0.0, -4.5)).length() < 1e-3);
        m.check().unwrap();
    }

    #[test]
    fn walls_cannot_pass_through_each_other() {
        let s = rect(10.0, 8.0);
        let mut cur = s.clone();
        let mut refused = None;
        for _ in 0..40 {
            match move_wall(&cur, 1, -STEP) {
                Ok((m, _)) => cur = m,
                Err(e) => {
                    refused = Some(e);
                    break;
                }
            }
        }
        assert!(refused.is_some(), "pulling a wall in forever must be refused");
        cur.check().unwrap();
        assert!(cur.area() > 9.0);
    }

    #[test]
    fn a_nook_pushed_back_flush_leaves_a_plain_wall() {
        let s = rect(12.0, 8.0);
        // Edge 1 (the right wall) has no door.
        let (n1, back) = nook(&s, 1, 2.0, 5.0, STEP).unwrap();
        assert_eq!(n1.floor.len(), 8);
        assert!((n1.area() - (96.0 + 3.0 * 0.5)).abs() < 1e-3);
        // The door on edge 2 moved to edge 6 and stays where it was.
        assert_eq!(n1.doors[1].edge, 6);
        assert!((n1.door_points()[1] - s.door_points()[1]).length() < 1e-3);
        let (n2, _) = move_wall(&n1, back, STEP).unwrap();
        assert!((n2.area() - (96.0 + 3.0)).abs() < 1e-3);
        let (flat, at) = move_wall(&n2, back, -2.0 * STEP).unwrap();
        assert_eq!(flat.floor.len(), 4, "{:?}", flat.floor);
        assert_eq!(at, Some(1), "the nook's wall merged into the wall it came from");
        assert!((flat.area() - 96.0).abs() < 1e-3);
        assert_eq!(flat.doors[1].edge, 2);
    }

    #[test]
    fn nooks_keep_clear_of_doors() {
        let s = rect(12.0, 8.0);
        assert!(nook(&s, 0, 4.0, 8.0, STEP).is_err());
        assert!(nook(&s, 0, 0.5, 1.0, STEP).is_err(), "too short a stretch");
    }

    #[test]
    fn a_corner_slides_along_its_wall() {
        let s = rect(10.0, 8.0);
        // Corner 2 (5, 4) slides back along wall 1 towards corner 1.
        let (m, at) = move_corner(&s, 2, Vec2::new(0.0, -1.0), 2.0).unwrap();
        assert_eq!(at, Some(2));
        assert!((m.floor[2] - Vec2::new(5.0, 2.0)).length() < 1e-4);
        assert!((m.area() - (80.0 - 10.0)).abs() < 1e-3);
        // The door on the far wall keeps its distance from its far end.
        let door = m.door_points()[1];
        assert!((door - s.door_points()[1]).length() < 1.2, "door moved with its slanted wall");
        m.check().unwrap();
    }

    #[test]
    fn the_ceiling_stays_in_range() {
        let s = rect(10.0, 8.0);
        assert!((move_ceiling(&s, 1.0).unwrap().height - 6.0).abs() < 1e-4);
        assert!(move_ceiling(&s, -2.0).is_err());
        assert!(move_ceiling(&s, 10.0).is_err());
    }

    #[test]
    fn crossing_walls_are_refused() {
        let mut s = rect(10.0, 8.0);
        s.floor.swap(1, 2);
        s.doors.clear();
        assert!(s.check().is_err());
    }

    #[test]
    fn a_ray_picks_wall_corner_floor_and_ceiling() {
        let s = rect(10.0, 8.0);
        let eye = Vec3::new(0.0, 1.6, 0.0);
        assert!(matches!(pick(&s, eye, Vec3::new(1.0, 0.0, 0.0)), Some((Part::Wall(1), _, _))));
        assert!(matches!(pick(&s, eye, Vec3::new(0.0, -1.0, 0.0)), Some((Part::Floor, _, _))));
        assert!(matches!(pick(&s, eye, Vec3::new(0.0, 1.0, 0.0)), Some((Part::Ceiling, _, _))));
        let to_corner = Vec3::new(5.0, 0.0, 4.0).normalize();
        assert!(matches!(pick(&s, eye, to_corner), Some((Part::Corner(2), _, _))));
    }

    #[test]
    fn the_wheel_pushes_what_you_look_at_away() {
        let s = rect(10.0, 8.0);
        let eye = Vec3::new(0.0, 1.6, 0.0);
        // Looking at the right wall: away grows the room, towards shrinks it.
        let (grown, _) = nudge(&s, Part::Wall(1), eye, Vec3::X, true, STEP).unwrap();
        assert!(grown.area() > s.area());
        let (shrunk, _) = nudge(&s, Part::Wall(1), eye, Vec3::X, false, STEP).unwrap();
        assert!(shrunk.area() < s.area());
        let (high, _) = nudge(&s, Part::Ceiling, eye, Vec3::Y, true, STEP).unwrap();
        assert!(high.height > s.height);
        assert!(nudge(&s, Part::Floor, eye, -Vec3::Y, true, STEP).is_err());
    }

    #[test]
    fn shapes_survive_the_database() {
        let s = rect(10.0, 8.0);
        let back = Shape::from_json(&s.to_json()).unwrap();
        assert_eq!(back, s);
        assert!(Shape::from_json("{\"floor\": [[0,0],[1,0]], \"height\": 5, \"doors\": []}").is_err());
    }
}
