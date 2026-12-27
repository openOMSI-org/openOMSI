//! A trip's route as a small still map: the streets round it, the way it takes and its stops,
//! north up. The timetable page of the game menu shows it beside a tour's stops, as the
//! launcher's Drive page does.

use glam::{DVec3, Vec2};
use omsi_sim::traffic::{LaneKind, Network};
use omsi_ui::paint::Painter;
use omsi_ui::theme::th;
use omsi_ui::{Color, Rect};

/// Street pieces drawn at most: the longest stay when a map has more round the route.
const MAX_STREETS: usize = 5000;
/// The streets reach this share of the route's size past it (the picture is seldom square).
const AROUND: f32 = 0.75;
/// A step of the way longer than this (m) is a gap in the map's paths, not a street.
const GAP: f32 = 60.0;

/// The still map of one trip, in metres east and north of the route's middle.
#[derive(Debug, Default)]
pub struct TripSketch {
    streets: Vec<[Vec2; 2]>,
    way: Vec<Vec<Vec2>>,
    stops: Vec<Option<Vec2>>,
    /// Half the size of the route.
    half: Vec2,
}

impl TripSketch {
    /// The trip driving `lanes` of `net` and calling at `stops`; none when the map has neither.
    pub fn of_trip(
        net: &Network,
        lanes: &[usize],
        stops: Vec<Option<DVec3>>,
    ) -> Option<TripSketch> {
        let way: Vec<&[DVec3]> = lanes
            .iter()
            .filter_map(|&l| net.lanes.get(l))
            .map(|l| l.points.as_slice())
            .collect();
        // (the way back of a two-way path lies on the way there)
        let streets = net
            .lanes
            .iter()
            .filter(|l| l.kind == LaneKind::Street && !l.reversed)
            .map(|l| l.points.as_slice());
        Self::new(streets, &way, &stops)
    }

    fn new<'a>(
        streets: impl Iterator<Item = &'a [DVec3]>,
        way: &[&[DVec3]],
        stops: &[Option<DVec3>],
    ) -> Option<TripSketch> {
        let known = || way.iter().copied().flatten().chain(stops.iter().flatten());
        let first = *known().next()?;
        let (low, high) = known().fold((first, first), |(a, b), p| (a.min(*p), b.max(*p)));
        let mid = (low + high) * 0.5;
        let flat = |p: &DVec3| Vec2::new((p.x - mid.x) as f32, (p.y - mid.y) as f32);
        let half = flat(&high);
        let size = half.max_element().max(50.0) * 2.0;

        let reach = half + Vec2::splat(size * AROUND);
        let mut near = Vec::new();
        for lane in streets {
            let points = thinned(lane.iter().map(flat), size / 200.0);
            near.extend(
                points
                    .windows(2)
                    .map(|p| [p[0], p[1]])
                    .filter(|p| p.iter().any(|p| p.abs().cmple(reach).all())),
            );
        }
        if near.len() > MAX_STREETS {
            near.sort_by(|a, b| {
                b[0].distance_squared(b[1])
                    .total_cmp(&a[0].distance_squared(a[1]))
            });
            near.truncate(MAX_STREETS);
        }

        let mut runs: Vec<Vec<Vec2>> = Vec::new();
        for lane in way {
            let points: Vec<Vec2> = lane.iter().map(flat).collect();
            let Some(&start) = points.first() else {
                continue;
            };
            match runs.last_mut() {
                Some(run) if run.last().is_some_and(|p| p.distance(start) < GAP) => {
                    run.extend(points);
                }
                _ => runs.push(points),
            }
        }
        Some(TripSketch {
            streets: near,
            way: runs
                .into_iter()
                .map(|run| thinned(run.into_iter(), size / 400.0))
                .collect(),
            stops: stops.iter().map(|p| p.as_ref().map(flat)).collect(),
            half,
        })
    }

    /// Draws the map into `r` with the whole route in it; `chosen`: the stop marked. What lies
    /// past `r` is the caller's to clip.
    pub fn draw(&self, p: &mut Painter, r: Rect, chosen: Option<usize>) {
        let room = Vec2::new((r.w - 40.0).max(20.0), (r.h - 40.0).max(20.0));
        let scale = (room / (self.half * 2.0).max(Vec2::splat(100.0))).min_element();
        // (north is up, the picture's y goes down)
        let at = |v: Vec2| r.center() + Vec2::new(v.x, -v.y) * scale;
        let street = th().text_dim.alpha(0.35);
        for [a, b] in &self.streets {
            let (a, b) = (at(*a), at(*b));
            let n = (b - a).normalize_or_zero().perp() * 0.75;
            p.convex(&[a + n, b + n, b - n, a - n], street);
        }
        for run in &self.way {
            for s in run.windows(2) {
                p.line(at(s[0]), at(s[1]), 4.0, th().accent);
            }
        }
        let dark = Color::rgba(18, 14, 8, 1.0);
        for (i, stop) in self.stops.iter().enumerate() {
            let Some(stop) = stop else {
                continue;
            };
            // (the chosen one is drawn last, over its neighbours)
            if Some(i) != chosen {
                p.circle(at(*stop), 4.0, dark);
                p.circle(at(*stop), 2.5, Color::rgba(255, 255, 255, 1.0));
            }
        }
        if let Some(stop) = chosen.and_then(|i| self.stops.get(i).copied().flatten()) {
            p.circle(at(stop), 8.0, dark);
            p.circle(at(stop), 6.0, Color::rgba(255, 255, 255, 1.0));
            p.circle(at(stop), 3.0, th().accent);
        }
    }
}

/// The points at least `step` apart, with the first and the last.
fn thinned(points: impl Iterator<Item = Vec2>, step: f32) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::new();
    let mut last = None;
    for p in points {
        if out.last().is_none_or(|q| q.distance(p) >= step) {
            out.push(p);
            last = None;
        } else {
            last = Some(p);
        }
    }
    out.extend(last);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(from: (f64, f64), to: (f64, f64), n: usize) -> Vec<DVec3> {
        let (a, b) = (DVec3::new(from.0, from.1, 0.0), DVec3::new(to.0, to.1, 0.0));
        (0..=n).map(|i| a.lerp(b, i as f64 / n as f64)).collect()
    }

    #[test]
    fn a_route_is_one_run_until_the_map_has_a_gap() {
        let (a, b, c) = (
            line((0.0, 0.0), (500.0, 0.0), 50),
            line((500.0, 0.0), (500.0, 500.0), 50),
            line((900.0, 500.0), (1000.0, 500.0), 5),
        );
        let s = TripSketch::new(std::iter::empty(), &[&a, &b, &c], &[]).unwrap();
        assert_eq!(s.way.len(), 2);
        assert_eq!(s.half, Vec2::new(500.0, 250.0));
        assert_eq!(s.way[0].first(), Some(&Vec2::new(-500.0, -250.0)));
        assert_eq!(s.way[1].last(), Some(&Vec2::new(500.0, 250.0)));
    }

    #[test]
    fn only_streets_near_the_route_are_kept_and_not_too_many() {
        let way = line((0.0, 0.0), (1000.0, 0.0), 20);
        let near = line((0.0, 100.0), (1000.0, 100.0), 20);
        let far = line((0.0, 9000.0), (1000.0, 9000.0), 20);
        let s = TripSketch::new([&near[..], &far[..]].into_iter(), &[&way], &[]).unwrap();
        assert_eq!(s.streets.len(), 20);
        let many = vec![&near[..]; MAX_STREETS];
        let s = TripSketch::new(many.into_iter(), &[&way], &[]).unwrap();
        assert_eq!(s.streets.len(), MAX_STREETS);
    }

    #[test]
    fn stops_alone_make_a_map_and_nothing_makes_none() {
        assert!(TripSketch::new(std::iter::empty(), &[], &[None]).is_none());
        let stops = [Some(DVec3::new(10.0, 20.0, 0.0)), None];
        let s = TripSketch::new(std::iter::empty(), &[], &stops).unwrap();
        assert_eq!(s.stops, [Some(Vec2::ZERO), None]);
        // (a single stop has no size: the picture must not divide by it)
        s.draw(
            &mut Painter::default(),
            Rect::new(0.0, 0.0, 300.0, 200.0),
            Some(0),
        );
    }
}
