//! Short stretches of a two-way road too narrow for two cars to meet (a planter, a crossing
//! with islands). Each counts as a junction of the two directions: who comes second waits
//! before it. Omsi.exe lets the cars brush through each other there.

use super::*;

/// Opposite centre lines closer than this leave no room for two cars (m).
const NARROW: f64 = 1.8;
/// A longer one is a single-track road, where waiting for the far end blocks it (m).
const LONGEST: f32 = 60.0;
/// Two narrow places with less than this between them are one: no car fits in there (m).
const JOINED: f32 = 8.0;

#[derive(Debug, Default, Clone)]
pub struct Narrows {
    /// The narrow part of a lane, from and to (m along it).
    parts: HashMap<usize, (f32, f32)>,
    pairs: Vec<(usize, usize)>,
}

fn box_of(l: &Lane) -> (DVec2, DVec2) {
    let none = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    (l.points.iter()).fold(none, |(lo, hi), p| {
        (lo.min(p.truncate()), hi.max(p.truncate()))
    })
}

/// The part of `a` with `b` coming the other way too close beside it.
fn narrow_part(a: &Lane, b: &Lane) -> Option<(f32, f32)> {
    let steps = a.length().ceil() as usize;
    let mut part: Option<(f32, f32)> = None;
    for k in 0..=steps {
        let s = (k as f32).min(a.length());
        let (p, h) = a.at(s);
        let near = b
            .nearest_point(p)
            .is_some_and(|(at, d)| d < NARROW && wrap_deg(b.at(at).1 - h).abs() > 150.0);
        if near {
            part = Some((part.map_or(s, |x| x.0), s));
        }
    }
    part.filter(|(from, to)| to - from >= 1.0)
}

impl Network {
    /// Is `l` a lane of such a stretch?
    pub fn is_narrow(&self, l: usize) -> bool {
        !self.crossings[l].is_empty() && self.narrows.parts.contains_key(&l)
    }

    /// Finds the narrow stretches on the lanes from `first` on, and where they go on into those
    /// known before.
    pub(super) fn narrows_from(&mut self, first: usize) {
        if first == 0 {
            self.narrows = Narrows::default();
        }
        let road = |l: &Lane| l.kind == LaneKind::Street && l.source != 2 && l.points.len() > 1;
        let mut found = std::mem::take(&mut self.narrows);
        let known = found.pairs.len();
        for i in first..self.lanes.len() {
            let a = &self.lanes[i];
            if !road(a) {
                continue;
            }
            let (lo, hi) = box_of(a);
            let (from, to) = (
                Self::grid_cell((lo - NARROW).extend(0.0)),
                Self::grid_cell((hi + NARROW).extend(0.0)),
            );
            let mut seen = Vec::new();
            for cell in (from.0..=to.0).flat_map(|x| (from.1..=to.1).map(move |y| (x, y))) {
                for &j in self.grid.get(&cell).map(Vec::as_slice).unwrap_or(&[]) {
                    let b = &self.lanes[j];
                    if j == i || (j >= first && j > i) || seen.contains(&j) || !road(b) {
                        continue;
                    }
                    seen.push(j);
                    let (blo, bhi) = box_of(b);
                    if (blo - hi).max_element() > NARROW || (lo - bhi).max_element() > NARROW {
                        continue;
                    }
                    if let (Some(x), Some(y)) = (narrow_part(a, b), narrow_part(b, a)) {
                        for (l, p) in [(i, x), (j, y)] {
                            let e = found.parts.entry(l).or_insert(p);
                            *e = (e.0.min(p.0), e.1.max(p.1));
                        }
                        found.pairs.push((i, j));
                    }
                }
            }
        }
        for &l in found.parts.keys() {
            self.crossings[l].clear();
        }
        let reach = self.narrow_reach(&found.parts);
        let mut n = 0;
        for &(a, b) in &found.pairs {
            let (x, y) = (reach[&a], reach[&b]);
            if x.0 + x.1 > LONGEST || y.0 + y.1 > LONGEST {
                continue;
            }
            for (l, other, mine, theirs) in [(a, b, x, y), (b, a, y, x)] {
                self.crossings[l].push(Crossing {
                    other,
                    at: 0.0,
                    other_at: 0.0,
                    merge: false,
                    joins: false,
                    weaves: false,
                    before: mine.0,
                    after: mine.1,
                    other_before: theirs.0,
                    other_after: theirs.1,
                });
            }
            n += 1;
        }
        if found.pairs.len() > known {
            log::info!("path network: {n} lane pairs too narrow for two cars to meet");
        }
        self.narrows = found;
    }

    /// How far the stretch each lane belongs to goes on before and after the lane's start (m).
    fn narrow_reach(&self, parts: &HashMap<usize, (f32, f32)>) -> HashMap<usize, (f32, f32)> {
        let joined = |a: usize, b: usize| match (parts.get(&a), parts.get(&b)) {
            (Some(x), Some(y)) => self.lanes[a].length() - x.1 + y.0 < JOINED,
            _ => false,
        };
        let mut reach: HashMap<usize, (f32, f32)> = (parts.iter())
            .map(|(&l, &(from, to))| (l, (-from, to)))
            .collect();
        // (a longer chain is over `LONGEST` by then)
        for _ in 0..LONGEST as usize {
            let mut changed = false;
            for &l in parts.keys() {
                let (mut before, mut after) = reach[&l];
                for &p in self.prev[l].iter().filter(|&&p| joined(p, l)) {
                    before = before.max(self.lanes[p].length() + reach[&p].0);
                }
                for &n in self.lanes[l].next.iter().filter(|&&n| joined(l, n)) {
                    after = after.max(self.lanes[l].length() + reach[&n].1);
                }
                let new = (before.min(LONGEST + 1.0), after.min(LONGEST + 1.0));
                changed |= new != reach[&l];
                reach.insert(l, new);
            }
            if !changed {
                break;
            }
        }
        reach
    }
}
