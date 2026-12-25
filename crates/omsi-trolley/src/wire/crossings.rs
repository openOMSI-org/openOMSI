//! Intersections between the physical conductors of two trolley spans.

use super::WireNet;
use glam::DVec3;

#[derive(Debug, Clone, Copy)]
pub struct Crossing {
    pub a: u32,
    pub b: u32,
    /// The side of each span (0 right/positive, 1 left/negative).
    pub side_a: u8,
    pub side_b: u8,
    /// Where on each span the crossing is (the length along the span).
    pub sa: f64,
    pub sb: f64,
    pub pos: DVec3,
}

/// How close two wires must be in height to cross rather than one passing above the other (m).
const CROSS_HEIGHT: f64 = 0.25;
/// Wire extent in XY, including the largest allowed mitre and half spacing.
const WIRE_REACH: f64 = 2.0;
const MAX_CELLS: i64 = 1_000_000; // (one straight piece's: more is a missing decimal point)

/// The cells of the box around a straight piece; none for a piece over `MAX_CELLS`.
pub(super) fn cells_around(a: DVec3, b: DVec3, margin: f64) -> impl Iterator<Item = (i32, i32)> {
    let c0 = super::cell_of(a.min(b) - DVec3::splat(margin));
    let c1 = super::cell_of(a.max(b) + DVec3::splat(margin));
    let side = |a: i32, b: i32| i64::from(b) - i64::from(a) + 1;
    let fits = side(c0.0, c1.0).saturating_mul(side(c0.1, c1.1)) <= MAX_CELLS;
    if !fits {
        log::warn!("trolley wires: the piece from {a} to {b} is too long, left out");
    }
    fits.then_some(c0.0..=c1.0)
        .into_iter()
        .flatten()
        .flat_map(move |cx| (c0.1..=c1.1).map(move |cy| (cx, cy)))
}

fn cross_2d(a0: DVec3, a1: DVec3, b0: DVec3, b1: DVec3) -> Option<(f64, f64)> {
    let (r, s) = (a1 - a0, b1 - b0);
    let den = r.x * s.y - r.y * s.x;
    if den.abs() < 1e-9 {
        return None;
    }
    let d = b0 - a0;
    let t = (d.x * s.y - d.y * s.x) / den;
    let u = (d.x * r.y - d.y * r.x) / den;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some((t, u))
    } else {
        None
    }
}

impl WireNet {
    pub(super) fn build_crossings(&mut self) {
        let boxes: Vec<(DVec3, DVec3)> = self
            .spans
            .iter()
            .map(|s| {
                let mut lo = s.pts[0];
                let mut hi = s.pts[0];
                for p in &s.pts {
                    lo = lo.min(*p);
                    hi = hi.max(*p);
                }
                (lo - DVec3::splat(WIRE_REACH), hi + DVec3::splat(WIRE_REACH))
            })
            .collect();
        let mut crossings = Vec::new();
        let mut on_span: Vec<Vec<(u32, f64)>> = vec![Vec::new(); self.spans.len()];
        for a in 0..self.spans.len() {
            let mut near = Vec::new();
            for cell in self.cells_of(a as u32) {
                let Some(list) = self.grid.get(&cell) else {
                    continue;
                };
                for &b in list {
                    if b as usize > a {
                        near.push(b);
                    }
                }
            }
            near.sort_unstable();
            near.dedup();
            for b in near {
                let (alo, ahi) = boxes[a];
                let (blo, bhi) = boxes[b as usize];
                if ahi.x < blo.x || bhi.x < alo.x || ahi.y < blo.y || bhi.y < alo.y {
                    continue;
                }
                for (side_a, side_b, sa, sb, pos) in self.wire_intersections(a, b) {
                    let ci = crossings.len() as u32;
                    crossings.push(Crossing {
                        a: a as u32,
                        b,
                        side_a,
                        side_b,
                        sa,
                        sb,
                        pos,
                    });
                    on_span[a].push((ci, sa));
                    on_span[b as usize].push((ci, sb));
                }
            }
        }
        self.crossings = crossings;
        self.span_crossings = on_span;
    }

    fn cells_of(&self, span: u32) -> Vec<(i32, i32)> {
        let mut cells = Vec::new();
        for w in self.spans[span as usize].pts.windows(2) {
            cells.extend(cells_around(w[0], w[1], WIRE_REACH));
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    fn wire_intersections(&self, a: usize, b: u32) -> Vec<(u8, u8, f64, f64, DVec3)> {
        let sa = &self.spans[a];
        let sb = &self.spans[b as usize];
        let mut out = Vec::new();
        for side_a in 0..=1 {
            for side_b in 0..=1 {
                for i in 0..sa.pts.len() - 1 {
                    let (a0, a1) = sa.wire_segment(i, side_a);
                    for j in 0..sb.pts.len() - 1 {
                        let (b0, b1) = sb.wire_segment(j, side_b);
                        let Some((t, u)) = cross_2d(a0, a1, b0, b1) else {
                            continue;
                        };
                        let za = a0.z + t * (a1.z - a0.z);
                        let zb = b0.z + u * (b1.z - b0.z);
                        if (za - zb).abs() > CROSS_HEIGHT {
                            continue;
                        }
                        let la = sa.cum[i] + t * sa.pts[i].distance(sa.pts[i + 1]);
                        let lb = sb.cum[j] + u * sb.pts[j].distance(sb.pts[j + 1]);
                        const END_EPS: f64 = 1e-1;
                        if la <= END_EPS
                            || sa.len() - la <= END_EPS
                            || lb <= END_EPS
                            || sb.len() - lb <= END_EPS
                        {
                            continue;
                        }
                        let pos = a0.lerp(a1, t);
                        // Adjacent polyline pieces can describe the same conductor crossing.
                        if out
                            .iter()
                            .any(|(as_, bs, x, y, _): &(u8, u8, f64, f64, DVec3)| {
                                *as_ == side_a
                                    && *bs == side_b
                                    && (*x - la).abs() < 1e-5
                                    && (*y - lb).abs() < 1e-5
                            })
                        {
                            continue;
                        }
                        out.push((side_a, side_b, la, lb, pos));
                    }
                }
            }
        }
        out
    }

    /// Crossings on a span: crossing id and distance along the span.
    pub fn crossings_of(&self, span: u32) -> &[(u32, f64)] {
        self.span_crossings
            .get(span as usize)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wires_crossing_at_the_same_height_are_detected() {
        let net = WireNet::parse(
            "[trolley_span]\np -20 0 5.5\np 20 0 5.5\n[trolley_span]\np 0 -20 5.5\np 0 20 5.5\n",
        );
        assert!(
            !net.crossings.is_empty(),
            "same-height wires crossing should be recorded"
        );
    }

    #[test]
    fn wire_passing_above_another_is_not_detected_as_a_crossing() {
        let net = WireNet::parse(
            "[trolley_span]\np -20 0 5.5\np 20 0 5.5\n[trolley_span]\np 0 -20 6.5\np 0 20 6.5\n",
        );
        assert!(
            net.crossings.is_empty(),
            "wires separated by 1 m should not cross"
        );
    }

    #[test]
    fn a_frog_records_its_inner_crossing_but_not_its_shared_node() {
        let net = WireNet::parse(
            "[trolley_span]\np -50 0 5.5\np 100 0 5.5\n[trolley_span]\np 100 0 5.5\np 400 0 5.5\n[trolley_span]\np 100 0 5.5\np 300 80 5.5\n[trolley_switch]\npos 100 0 5.5\nmode fixed\n",
        );
        assert_eq!(net.crossings.len(), 1, "only the inner conductors cross");
        let crossing = &net.crossings[0];
        assert_eq!((crossing.a, crossing.b), (1, 2));
        assert_ne!(crossing.side_a, crossing.side_b);
        assert!(crossing.sa > 0.1 && crossing.sb > 0.1);
    }

    #[test]
    fn frog_inner_crossings_survive_angle_spacing_and_span_splits() {
        for angle in [10.0_f64, 17.0, 22.0, 45.0] {
            for spacing in [0.2, 0.6, 2.0] {
                for split in [false, true] {
                    let direction =
                        DVec3::new(angle.to_radians().cos(), angle.to_radians().sin(), 0.0);
                    let end = direction * 50.0;
                    let branch = if split {
                        let mid = direction * 1.0;
                        format!(
                            "[trolley_span]\np 0 0 5.5\np {} {} 5.5\n[trolley_span]\np {} {} 5.5\np {} {} 5.5\n",
                            mid.x, mid.y, mid.x, mid.y, end.x, end.y,
                        )
                    } else {
                        format!("[trolley_span]\np 0 0 5.5\np {} {} 5.5\n", end.x, end.y)
                    };
                    let net = WireNet::parse(&format!(
                        "[trolley_net]\nspacing {spacing}\n\
                         [trolley_span]\np -50 0 5.5\np 0 0 5.5\n\
                         [trolley_span]\np 0 0 5.5\np 50 0 5.5\n\
                         {branch}[trolley_switch]\npos 0 0 5.5\nmode fixed\n",
                    ));
                    assert_eq!(
                        net.crossings.len(),
                        1,
                        "angle={angle}, spacing={spacing}, split={split}"
                    );
                    let crossing = &net.crossings[0];
                    assert_eq!(crossing.a, 1);
                    assert_ne!(crossing.side_a, crossing.side_b);
                }
            }
        }
    }

    #[test]
    fn an_angled_joint_does_not_create_wire_crossings() {
        let net = WireNet::parse(
            "[trolley_span]\np -50 0 5.5\np 0 0 5.5\n[trolley_span]\np 0 0 5.5\np 50 50 5.5\n",
        );
        assert!(
            net.crossings.is_empty(),
            "joined angled spans should not create crossings"
        );
    }

    #[test]
    fn spans_meeting_at_endpoints_do_not_create_crossings() {
        let net = WireNet::parse(
            "[trolley_span]\np -20 0 5.5\np 0 0 5.5\n[trolley_span]\np 0 0 5.5\np 0 20 5.5\n",
        );
        assert!(
            net.crossings.is_empty(),
            "endpoint meetings should not be recorded as crossings"
        );
    }

    #[test]
    fn crossing_in_the_middle_of_a_span_is_still_detected() {
        let net = WireNet::parse(
            "[trolley_span]\np -20 0 5.5\np 20 0 5.5\n[trolley_span]\np 0 -20 5.5\np 0 20 5.5\n",
        );
        assert!(
            !net.crossings.is_empty(),
            "interior crossings should still be recorded"
        );
    }

    #[test]
    fn shared_endpoint_does_not_hide_another_interior_crossing() {
        let net = WireNet::parse(
            "[trolley_span]\np 0 0 5.5\np 20 0 5.5\np 20 20 5.5\n[trolley_span]\np 0 0 5.5\np 10 -10 5.5\np 10 10 5.5\n",
        );
        assert!(
            !net.crossings.is_empty(),
            "a shared endpoint should not hide a separate interior crossing"
        );
    }
}
