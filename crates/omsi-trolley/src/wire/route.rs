//! Route-aware switch throwing for vehicles that have no driver to set the switch.

use super::*;

impl WireNet {
    /// Route-aware throw: a vehicle drives `path` (world points ahead of it, a few metres
    /// apart, in the order it passes them). Where the path runs through the frog of switch
    /// `sw` in the way the switch is entered by, the switch is put to the branch the path
    /// follows beyond the frog, and held there for `hold` seconds so that a contact plate
    /// (a vehicle with no indicator asks for straight) does not throw it back before the
    /// vehicle's poles are through. `fixed` switches are never moved. Returns the position
    /// asked for, or `None` when the path does not use this switch.
    pub fn route_switch(&self, sw: usize, path: &[DVec3], hold: f32) -> Option<bool> {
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
            let sp = &self.spans[e.0 as usize];
            let n = sp.pts.len();
            let mut pts: Vec<DVec3> = Vec::new();
            for k in 0..n {
                let k = if e.1 == 0 { k } else { n - 1 - k };
                if (sp.cum[k] - if e.1 == 0 { 0.0 } else { sp.cum[n - 1] }).abs() > REACH {
                    break;
                }
                pts.push(sp.pts[k]);
            }
            if pts.len() < 2 {
                pts = sp.pts.clone();
            }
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
        let mut d = self.dynamic.lock().unwrap();
        d.lock[sw] = d.lock[sw].max(hold);
        d.move_switch(sw, branch, frog);
        Some(branch)
    }
}
