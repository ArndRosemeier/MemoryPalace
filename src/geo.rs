//! Where pictures were taken, laid on the map hall's floor, and gathered
//! into doors by closeness alone (no borders, no place names).
//!
//! The map is the Web Mercator square ([`project`]): x east, y south, both
//! 0..1. On the floor it is [`WORLD_M`] metres across at zoom 0 and twice
//! that for each zoom step; [`MapView`] says which point of the map lies
//! under the hall's middle and how far in it is zoomed.
//!
//! Doors come from fixed nested cells (each level splits a cell in four):
//! at a zoom the level is chosen so a cell is a few metres across on the
//! floor, the pictures in each cell inside the hall make a door at their
//! mean position, and doors closer than [`MIN_GAP`] merge. The cells are
//! fixed, so a door at one zoom always holds the same pictures.

use engine::glam::{DVec2, Vec2};
use std::collections::BTreeMap;

/// The world's width on the floor at zoom 0, metres.
pub const WORLD_M: f64 = 24.0;
pub const MIN_ZOOM: f64 = 0.0;
/// About 650 m of the real world across the hall.
pub const MAX_ZOOM: f64 = 16.0;
/// Doors (obelisks) stand at least this far apart, metres on the floor.
pub const MIN_GAP: f32 = 3.4;
/// Levels deeper than the zoom: a cell is WORLD_M / 2^LEVEL_OFFSET metres
/// across on the floor (about 4 m).
const LEVEL_OFFSET: f64 = 2.5;

/// Web Mercator: (latitude, longitude) degrees to the unit square, y south.
pub fn project(lat: f64, lon: f64) -> DVec2 {
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    let x = (lon + 180.0) / 360.0;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    DVec2::new(x.rem_euclid(1.0), y.clamp(0.0, 1.0))
}

/// The inverse of [`project`].
pub fn unproject(p: DVec2) -> (f64, f64) {
    let lon = p.x * 360.0 - 180.0;
    let n = std::f64::consts::PI * (1.0 - 2.0 * p.y);
    let lat = n.sinh().atan().to_degrees();
    (lat, lon)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapView {
    /// The map point under the hall's middle.
    pub centre: DVec2,
    pub zoom: f64,
}

impl MapView {
    /// The whole world, centred.
    pub fn world() -> MapView {
        MapView { centre: DVec2::new(0.5, 0.5), zoom: MIN_ZOOM }
    }

    /// Floor metres per map unit.
    pub fn scale(&self) -> f64 {
        WORLD_M * 2f64.powf(self.zoom)
    }

    /// Where a map point lies on the floor (metres from the hall's middle,
    /// x east, y south).
    pub fn to_floor(self, m: DVec2) -> Vec2 {
        let mut d = m - self.centre;
        // The map wraps east to west: take the nearer copy.
        d.x -= d.x.round();
        (d * self.scale()).as_vec2()
    }

    #[cfg(test)]
    pub fn to_map(self, floor: Vec2) -> DVec2 {
        let p = self.centre + floor.as_dvec2() / self.scale();
        DVec2::new(p.x.rem_euclid(1.0), p.y)
    }

    /// Zoom to `zoom`, keeping the map point under `feet` (floor) where it is.
    pub fn zoom_about(&mut self, feet: Vec2, zoom: f64) {
        let under = self.centre + feet.as_dvec2() / self.scale();
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.centre = under - feet.as_dvec2() / self.scale();
        self.centre.x = self.centre.x.rem_euclid(1.0);
        self.centre.y = self.centre.y.clamp(0.0, 1.0);
    }

    /// The cell level doors are made at for this zoom.
    pub fn level(&self) -> u32 {
        (self.zoom + LEVEL_OFFSET).floor().clamp(0.0, 24.0) as u32
    }
}

/// A door on the map: the pictures it opens onto and where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct MapDoor {
    /// Stable name of the door's main cell: "L<level>/<x>_<y>".
    pub key: String,
    /// Indices into the library, in library order.
    pub items: Vec<usize>,
    /// Mean position of its pictures, on the map.
    pub centre: DVec2,
    /// Where it stands on the floor.
    pub floor: Vec2,
}

impl MapDoor {
    /// A name a person can read: the place in degrees, as finely as the
    /// door's cells are small ("38.72° N  9.14° W").
    pub fn name(&self, level: u32) -> String {
        let (lat, lon) = unproject(self.centre);
        let decimals = ((level as i32 - 3) / 3).clamp(0, 4) as usize;
        let ns = if lat >= 0.0 { 'N' } else { 'S' };
        let ew = if lon >= 0.0 { 'E' } else { 'W' };
        format!("{:.*}° {ns}  {:.*}° {ew}", decimals, lat.abs(), decimals, lon.abs())
    }
}

/// The doors in the hall for a view: pictures (library index, map point)
/// inside `radius` of the middle, gathered by cell, close doors merged.
pub fn doors(points: &[(usize, DVec2)], view: &MapView, radius: f32) -> Vec<MapDoor> {
    let level = view.level();
    let cells = 2f64.powi(level as i32);
    let mut by_cell: BTreeMap<(u64, u64), Vec<(usize, DVec2)>> = BTreeMap::new();
    for &(i, m) in points {
        if view.to_floor(m).length() > radius {
            continue;
        }
        let c = ((m.x * cells).floor().clamp(0.0, cells - 1.0) as u64, (m.y * cells).floor().clamp(0.0, cells - 1.0) as u64);
        by_cell.entry(c).or_default().push((i, m));
    }
    let mut found: Vec<MapDoor> = by_cell
        .into_iter()
        .map(|((cx, cy), pts)| {
            let centre = mean(&pts, view.centre);
            MapDoor { key: format!("L{level}/{cx}_{cy}"), items: pts.iter().map(|p| p.0).collect(), centre, floor: view.to_floor(centre) }
        })
        .collect();
    // The fullest first; a door too close to one already kept joins it.
    found.sort_by(|a, b| b.items.len().cmp(&a.items.len()).then_with(|| a.key.cmp(&b.key)));
    let mut kept: Vec<(MapDoor, Vec<(usize, DVec2)>)> = Vec::new();
    for d in found {
        match kept.iter_mut().find(|k| k.0.floor.distance(d.floor) < MIN_GAP) {
            Some(k) => {
                let n0 = k.0.items.len() as f64;
                let n1 = d.items.len() as f64;
                let mut off = d.centre - k.0.centre;
                off.x -= off.x.round();
                k.0.centre += off * (n1 / (n0 + n1));
                k.0.items.extend(d.items);
            }
            None => kept.push((d, Vec::new())),
        }
    }
    kept.into_iter()
        .map(|(mut d, _)| {
            d.items.sort_unstable();
            d.floor = view.to_floor(d.centre);
            // Pull a door that merged outwards back inside the hall.
            if d.floor.length() > radius {
                d.floor = d.floor.normalize() * radius;
            }
            d
        })
        .collect()
}

/// The mean of map points, across the date line correctly (near `around`).
fn mean(pts: &[(usize, DVec2)], around: DVec2) -> DVec2 {
    let mut sum = DVec2::ZERO;
    for &(_, m) in pts {
        let mut d = m - around;
        d.x -= d.x.round();
        sum += d;
    }
    let c = around + sum / pts.len().max(1) as f64;
    DVec2::new(c.x.rem_euclid(1.0), c.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(places: &[(f64, f64)]) -> Vec<(usize, DVec2)> {
        places.iter().enumerate().map(|(i, &(la, lo))| (i, project(la, lo))).collect()
    }

    #[test]
    fn projection_round_trips() {
        for (la, lo) in [(38.72, -9.14), (-33.9, 151.2), (64.1, -21.9), (0.0, 0.0)] {
            let (a, b) = unproject(project(la, lo));
            assert!((a - la).abs() < 1e-9 && (b - lo).abs() < 1e-9, "{la},{lo} -> {a},{b}");
        }
    }

    #[test]
    fn zooming_keeps_the_point_under_the_feet() {
        let mut v = MapView::world();
        let feet = Vec2::new(3.0, -2.0);
        let under = v.to_map(feet);
        v.zoom_about(feet, 5.5);
        assert!((v.to_map(feet) - under).length() < 1e-9);
        assert!(v.to_floor(under).distance(feet) < 1e-3);
    }

    #[test]
    fn zoomed_out_a_continent_is_one_door_and_zoomed_in_it_splits() {
        // Lisbon, Porto, Madrid; and Sydney.
        let p = pts(&[(38.72, -9.14), (38.71, -9.15), (41.15, -8.61), (40.42, -3.70), (-33.87, 151.21)]);
        let world = MapView::world();
        let d = doors(&p, &world, 13.0);
        assert_eq!(d.len(), 2, "{d:?}");
        assert_eq!(d.iter().map(|d| d.items.len()).max(), Some(4));
        // Over Iberia, closer in: Lisbon, Porto and Madrid apart; Sydney gone.
        let mut v = world;
        let iberia = world.to_floor(project(40.0, -6.5));
        v.zoom_about(iberia, 4.0);
        v.centre = project(40.0, -6.5);
        let d = doors(&p, &v, 13.0);
        assert_eq!(d.len(), 3, "{d:?}");
        assert!(d.iter().all(|d| !d.items.contains(&4)), "Sydney is outside the hall");
        for a in &d {
            for b in &d {
                assert!(a.key == b.key || a.floor.distance(b.floor) >= MIN_GAP);
            }
        }
    }

    #[test]
    fn the_same_zoom_gives_the_same_doors() {
        let p = pts(&[(48.85, 2.35), (48.86, 2.34), (51.5, -0.12), (52.52, 13.4)]);
        let mut v = MapView::world();
        v.centre = project(50.0, 5.0);
        v.zoom = 3.2;
        let a = doors(&p, &v, 13.0);
        v.zoom = 3.4;
        let b = doors(&p, &v, 13.0);
        let keys = |d: &[MapDoor]| d.iter().map(|d| (d.key.clone(), d.items.clone())).collect::<Vec<_>>();
        assert_eq!(keys(&a), keys(&b));
    }

    #[test]
    fn names_get_finer_with_the_level() {
        let d = MapDoor { key: String::new(), items: vec![], centre: project(38.7223, -9.1393), floor: Vec2::ZERO };
        assert_eq!(d.name(2), "39° N  9° W");
        assert_eq!(d.name(12), "38.722° N  9.139° W");
    }
}
