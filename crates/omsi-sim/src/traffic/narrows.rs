//! Short stretches of a two-way road too narrow for two cars to meet (a planter, a crossing
//! with islands). Each counts as a junction of the two directions: who comes second waits
//! before it. Omsi.exe lets the cars brush through each other there.

use super::*;

/// Opposite centre lines closer than this leave no room for two cars (m).
const NARROW: f64 = 1.8;
/// A longer one is a single-track road, where waiting for the far end blocks it (m).
const LONGEST: f32 = 60.0;

/// The lanes with such a place, each with those that come the other way there.
#[derive(Debug, Default, Clone)]
pub struct Narrows(HashMap<usize, Vec<usize>>);

type Box2 = (DVec2, DVec2);

/// The box around a lane that can have such a place.
fn road_box(l: &Lane) -> Option<Box2> {
    let road = l.kind == LaneKind::Street && l.source != 2 && l.points.len() > 1;
    (road && l.length() <= LONGEST).then(|| {
        let none = (DVec2::INFINITY, DVec2::NEG_INFINITY);
        l.points.iter().fold(none, |(lo, hi), p| {
            (lo.min(p.truncate()), hi.max(p.truncate()))
        })
    })
}

/// Do the two run against each other too close for a metre or more?
fn narrow(a: &Lane, b: &Lane) -> bool {
    if (a.end() - a.start()).dot(b.end() - b.start()) >= 0.0 {
        return false;
    }
    let steps = a.length().ceil() as usize;
    let close = |k: &usize| {
        let (p, h) = a.at((*k as f32).min(a.length()));
        b.nearest_point(p)
            .is_some_and(|(at, d)| d < NARROW && wrap_deg(b.at(at).1 - h).abs() > 150.0)
    };
    (0..=steps).filter(close).nth(1).is_some()
}

impl Network {
    /// Is `l` a lane of such a stretch?
    pub fn is_narrow(&self, l: usize) -> bool {
        !self.crossings[l].is_empty() && self.narrows.0.contains_key(&l)
    }

    /// Finds the narrow stretches on the lanes from `first` on, and where they go on into those
    /// known before.
    pub(super) fn narrows_from(&mut self, first: usize) {
        let mut found = std::mem::take(&mut self.narrows.0);
        if first == 0 {
            found.clear();
        }
        let boxes: Vec<_> = self.lanes[first..].iter().map(road_box).collect();
        let mut new = Vec::new();
        for i in first..self.lanes.len() {
            for j in self.narrow_beside(i, first, &boxes) {
                found.entry(i).or_default().push(j);
                found.entry(j).or_default().push(i);
                new.push(i);
            }
        }
        let mut n = 0;
        let mut seen = hashbrown::HashSet::new();
        for start in new {
            if !seen.insert(start) {
                continue;
            }
            // (the whole stretch, both ways)
            let mut stretch = vec![start];
            let mut k = 0;
            while k < stretch.len() {
                let l = stretch[k];
                let joined = self.prev[l].iter().chain(&self.lanes[l].next);
                let more = joined.filter(|x| found.contains_key(*x)).chain(&found[&l]);
                stretch.extend(more.copied().filter(|&x| seen.insert(x)));
                k += 1;
            }
            // (each place is counted in both directions)
            let long = stretch.iter().map(|&l| self.lanes[l].length()).sum::<f32>() > 2.0 * LONGEST;
            for &l in &stretch {
                self.crossings[l].clear();
                if long {
                    continue;
                }
                for &other in &found[&l] {
                    self.crossings[l].push(Crossing {
                        other,
                        at: 0.0,
                        other_at: 0.0,
                        merge: false,
                        joins: false,
                        weaves: false,
                        before: 0.0,
                        after: self.lanes[l].length(),
                        other_before: 0.0,
                        other_after: self.lanes[other].length(),
                    });
                }
            }
            n += usize::from(!long);
        }
        if n > 0 {
            log::info!("path network: {n} places too narrow for two cars to meet");
        }
        self.narrows.0 = found;
    }

    /// The lanes that come the other way too close beside lane `i`: of those before `first`,
    /// and of the later ones before `i`.
    fn narrow_beside(&self, i: usize, first: usize, boxes: &[Option<Box2>]) -> Vec<usize> {
        let mut out = Vec::new();
        let Some((lo, hi)) = boxes[i - first] else {
            return out;
        };
        let from = Self::grid_cell((lo - NARROW).extend(0.0));
        let to = Self::grid_cell((hi + NARROW).extend(0.0));
        for cell in (from.0..=to.0).flat_map(|x| (from.1..=to.1).map(move |y| (x, y))) {
            for &j in self.grid.get(&cell).map(Vec::as_slice).unwrap_or(&[]) {
                let other = match j.checked_sub(first) {
                    Some(_) if j >= i => None,
                    Some(k) => boxes[k],
                    None => road_box(&self.lanes[j]),
                };
                let Some((blo, bhi)) = other else { continue };
                let apart = (blo - hi).max_element().max((lo - bhi).max_element());
                let (a, b) = (&self.lanes[i], &self.lanes[j]);
                if apart <= NARROW && !out.contains(&j) && narrow(a, b) && narrow(b, a) {
                    out.push(j);
                }
            }
        }
        out
    }
}
