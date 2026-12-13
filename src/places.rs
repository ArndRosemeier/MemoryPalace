//! Place names for the map hall's doors: Natural Earth populated places
//! (`assets/map/places.bin`, packed by `tools/make_map.py places`). Each
//! picture is pinned to the most prominent town near it, and a door is named
//! after the towns most of its pictures were taken at.

use std::collections::HashMap;

use engine::prelude::*;

pub struct Town {
    pub name: String,
    pub lat: f32,
    pub lon: f32,
    /// 0 is the most prominent (capitals, world cities), 10 the least.
    pub rank: u8,
}

pub struct Places {
    pub list: Vec<Town>,
    /// Places by whole-degree cell.
    grid: HashMap<(i32, i32), Vec<u32>>,
}

/// How far a picture may be from a town to be named after it.
const NEAR_KM: f32 = 60.0;

static PLACES_BIN: &[u8] = include_bytes!("../assets/map/places.bin");

impl Places {
    pub fn load() -> EngineResult<Places> {
        // Built in, like the maps, so the installed program needs no files beside it.
        Places::parse(PLACES_BIN).ok_or_else(|| EngineError::InvalidValue("assets/map/places.bin: not a PPLC1 place list".into()))
    }

    fn parse(b: &[u8]) -> Option<Places> {
        let rest = b.strip_prefix(b"PPLC1")?;
        let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let mut at = 4;
        let mut list = Vec::with_capacity(n);
        let f = |o: usize| -> Option<f32> { Some(f32::from_le_bytes(rest.get(o..o + 4)?.try_into().ok()?)) };
        for _ in 0..n {
            let (lat, lon) = (f(at)?, f(at + 4)?);
            let rank = *rest.get(at + 8)?;
            let len = *rest.get(at + 13)? as usize;
            let name = String::from_utf8_lossy(rest.get(at + 14..at + 14 + len)?).into_owned();
            at += 14 + len;
            list.push(Town { name, lat, lon, rank });
        }
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, p) in list.iter().enumerate() {
            grid.entry(cell(p.lat, p.lon)).or_default().push(i as u32);
        }
        Some(Places { list, grid })
    }

    /// The town a picture taken at (lat, lon) is named after: among the towns
    /// within [`NEAR_KM`], the prominent ones win over a closer village.
    pub fn nearest(&self, lat: f64, lon: f64) -> Option<u32> {
        let (cy, cx) = cell(lat as f32, lon as f32);
        let mut best: Option<(f32, u32)> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let x = (cx + dx + 180).rem_euclid(360) - 180;
                for &i in self.grid.get(&(cy + dy, x)).into_iter().flatten() {
                    let p = &self.list[i as usize];
                    let km = km_between(lat, lon, p.lat as f64, p.lon as f64);
                    if km > NEAR_KM {
                        continue;
                    }
                    let score = km + p.rank as f32 * 6.0;
                    if best.is_none_or(|(s, _)| score < s) {
                        best = Some((score, i));
                    }
                }
            }
        }
        best.map(|(_, i)| i)
    }

    /// A door's name from the towns of its pictures: "Lisbon", "Lisbon and
    /// Porto", "Paris, Berlin and 6 more". None when no picture is near a town.
    pub fn name_of(&self, towns: impl Iterator<Item = Option<u32>>) -> Option<String> {
        let mut count: HashMap<u32, usize> = HashMap::new();
        for t in towns.flatten() {
            *count.entry(t).or_default() += 1;
        }
        let mut by: Vec<(u32, usize)> = count.into_iter().collect();
        by.sort_by(|a, b| b.1.cmp(&a.1).then(self.list[a.0 as usize].rank.cmp(&self.list[b.0 as usize].rank)).then(a.0.cmp(&b.0)));
        let names: Vec<&str> = by.iter().map(|&(i, _)| self.list[i as usize].name.as_str()).collect();
        match names.len() {
            0 => None,
            1 => Some(names[0].to_string()),
            2 => Some(format!("{} and {}", names[0], names[1])),
            n => Some(format!("{}, {} and {} more", names[0], names[1], n - 2)),
        }
    }
}

fn cell(lat: f32, lon: f32) -> (i32, i32) {
    (lat.floor() as i32, lon.floor() as i32)
}

fn km_between(la1: f64, lo1: f64, la2: f64, lo2: f64) -> f32 {
    let (p1, p2) = (la1.to_radians(), la2.to_radians());
    let dp = p2 - p1;
    let dl = (lo2 - lo1).to_radians();
    let a = (dp * 0.5).sin().powi(2) + p1.cos() * p2.cos() * (dl * 0.5).sin().powi(2);
    (2.0 * 6371.0 * a.sqrt().min(1.0).asin()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_take_the_name_of_the_town_they_were_taken_in() {
        let p = Places::load().expect("places.bin");
        let lisbon = p.nearest(38.72, -9.14).map(|i| p.list[i as usize].name.as_str());
        assert_eq!(lisbon, Some("Lisbon"));
        assert_eq!(p.nearest(0.0, -140.0), None, "the open sea has no town");
        let near = |la, lo| p.nearest(la, lo);
        let name = p.name_of([near(38.72, -9.14), near(38.71, -9.15), near(41.15, -8.61)].into_iter());
        assert_eq!(name.as_deref(), Some("Lisbon and Porto"));
    }
}
