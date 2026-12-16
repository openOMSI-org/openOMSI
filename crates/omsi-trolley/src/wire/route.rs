//! Route-aware switch throwing for vehicles that have no driver to set the switch.

use super::*;

impl WireNet {
    /// Route-aware throw: a vehicle drives `path` (world points ahead of it, a few metres
    /// apart, in the order it passes them). Where the path runs through the frog of switch
    /// `sw` in the way the switch is entered by, the switch is put to the branch the path
    /// follows beyond the frog, and held there for `hold` seconds so that a contact plate
    /// (a vehicle with no indicator asks for straight) does not throw it back before the
    /// vehicle's poles are through. `fixed` switches are never moved, and a switch another
    /// vehicle (`who` is the asking one) holds is left alone unless this one is nearer the frog. Returns the position
    /// asked for, or `None` when the path does not use this switch.
    pub fn route_switch(&self, sw: usize, path: &[DVec3], hold: f32, who: u64) -> Option<bool> {
        const AT_FROG: f64 = 4.0;
        const REACH: f64 = 30.0;
        let s = self.switches.get(sw)?;
        if s.mode == SwitchMode::Fixed {
            return None;
        }
        let frog = self.nodes[s.node as usize].pos;
        let flat = |a: DVec3, b: DVec3| horizontal(a - b).length();
        // the path point nearest the frog, and that it passes the frog towards the branches
        let (i, near) = path
            .iter()
            .enumerate()
            .map(|(i, p)| (i, flat(*p, frog)))
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if near > AT_FROG || i + 1 >= path.len() {
            return None;
        }
        let heading = horizontal(path[i + 1] - path[i]).normalize_or(DVec3::X);
        if heading.dot(-self.end_dir(s.toe)) < 0.3 {
            return None;
        }
        let beyond: Vec<DVec3> = path[i..]
            .iter()
            .copied()
            .filter(|p| flat(*p, frog) <= REACH)
            .collect();
        if beyond.len() < 2 {
            return None;
        }
        // mean distance from the path to the first REACH metres of each way out
        let way = |e: (u32, u8)| -> f64 {
            let pts = self.way_points(e, REACH);
            beyond
                .iter()
                .map(|p| {
                    pts.windows(2)
                        .map(|w| {
                            let (a, d) = (horizontal(w[0]), horizontal(w[1] - w[0]));
                            let l2 = d.length_squared();
                            let t = if l2 < 1e-9 {
                                0.0
                            } else {
                                ((horizontal(*p) - a).dot(d) / l2).clamp(0.0, 1.0)
                            };
                            (horizontal(*p) - (a + d * t)).length()
                        })
                        .fold(f64::MAX, f64::min)
                })
                .sum::<f64>()
                / beyond.len() as f64
        };
        let branch = way(s.branch) < way(s.straight);
        // how far the vehicle still has to go to the frog: along the path to where the frog
        // projects onto the segments either side of the nearest sample (so a vehicle a metre
        // from the frog is a metre away, not zero, and the one behind it is farther)
        let to_frog = {
            let mut along = 0.0;
            let mut best = (f64::MAX, 0.0);
            for j in 0..i + 1 {
                let (a, b) = (horizontal(path[j]), horizontal(path[j + 1]));
                let (d, l2) = (b - a, (b - a).length_squared());
                let t = if l2 < 1e-9 {
                    0.0
                } else {
                    ((horizontal(frog) - a).dot(d) / l2).clamp(0.0, 1.0)
                };
                let miss = (horizontal(frog) - (a + d * t)).length();
                // only the segments next to the nearest sample can hold the frog's projection
                if j + 1 >= i && miss < best.0 {
                    best = (miss, along + t * l2.sqrt());
                }
                along += l2.sqrt();
            }
            best.1
        };
        let mut d = self.dynamic.lock().unwrap();
        // a switch that is held (by a vehicle nearer the frog, or by a contact plate) is left alone
        if d.lock[sw] > 0.0 && d.holder[sw].0 != who && to_frog >= d.holder[sw].1 {
            return None;
        }
        d.holder[sw] = (who, to_frog);
        d.lock[sw] = d.lock[sw].max(hold);
        d.move_switch(sw, branch, frog);
        Some(branch)
    }

    /// The points of the first `reach` metres of the way that leaves the frog by end `e`,
    /// running on through plain joints (two spans meeting) into the next span, so that a wire
    /// cut into short spans is judged over the same distance as a long one.
    fn way_points(&self, e: (u32, u8), reach: f64) -> Vec<DVec3> {
        let mut pts: Vec<DVec3> = Vec::new();
        let mut near = e;
        let mut done = 0.0;
        for _ in 0..64 {
            let sp = &self.spans[near.0 as usize];
            let n = sp.pts.len();
            for k in 0..n {
                let k = if near.1 == 0 { k } else { n - 1 - k };
                pts.push(sp.pts[k]);
                if done + (sp.cum[k] - if near.1 == 0 { 0.0 } else { sp.cum[n - 1] }).abs() > reach
                {
                    return pts;
                }
            }
            done += sp.len();
            let far = 1 - near.1;
            let node = &self.nodes[sp.ends[far as usize] as usize];
            match node.ends.as_slice() {
                [a, b] if node.switch.is_none() => {
                    near = if *a == (near.0, far) { *b } else { *a };
                }
                _ => break,
            }
        }
        pts
    }
}
