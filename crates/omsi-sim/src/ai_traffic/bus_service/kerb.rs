//! A bay as far as the road reaches. Omsi.exe moves a timetable bus across to its stop's
//! box whether or not a path leads there (`route::bay_for`): into the bay beside the lane
//! where the map has one, but onto the pavement where the box stands behind it (#3728).
//! Nothing in the map tells the two apart, so the bus feels for the kerb: the ground from
//! its lane out to where its flank would stand. Where it steps up, the bus stops short of
//! it (no further in than its lane, `route::flank_and_room`); where it stays at road level,
//! it pulls in all the way. Held in its lane everywhere, it stopped on the road in front of
//! every bay (#4911).
//!
//! The ground is what the wheels stand on (`VehicleInstance::contact`): the faces of the
//! roads and surface objects as they are. The heights the body follows
//! (`VehicleInstance::ground`) are blended over more than half a metre, and a kerb's step
//! melts into a slope there.

use super::*;
use crate::rigid::Ground;
use crate::timetable_run::{KERB_CLEARANCE, flank_and_room};
use glam::{DVec2, DVec3};

/// The ground rising this much (m) from one sample to the next is a kerb: a road's own
/// crossfall rises well under a centimetre over a sample, a kerb 10 to 15 cm.
const KERB_STEP: f64 = 0.06;
/// The ground is sampled this often across the road (m).
const SAMPLE: f64 = 0.1;
/// A face this far over the last one sampled is still looked for (m): a kerb, not a bridge.
const PROBE_UP: f64 = 0.5;
/// The bay is fitted to the kerb once the bus is this near its stop (m): before it starts
/// to move across, on tiles that are loaded.
pub(super) const KERB_LOOK: f32 = 60.0;

/// The face under (x, y) at or below `top`; None where nothing is known there (the tile is
/// not loaded).
fn face(ground: &dyn Ground, p: DVec2, top: f64) -> Option<f64> {
    ground.probe(p.x, p.y, top).below
}

/// How far the bus moves across at a stop whose bay (Omsi.exe's) is `bay`, its flank `flank`
/// off its origin and `room` left in its lane, at a place of its lane `at` heading `heading`
/// (deg): the bay where the ground stays at road level out to the flank, short of the first
/// kerb otherwise (but never less than the lane allows). None where any of that ground is
/// not known (a tile not loaded yet): it is asked again later, not taken as a kerb.
pub(crate) fn kerb_bay(
    bay: f32,
    flank: f32,
    room: f32,
    at: DVec3,
    heading: f32,
    ground: &dyn Ground,
) -> Option<f32> {
    if bay.abs() <= room {
        return Some(bay);
    }
    let h = (heading as f64).to_radians();
    let side = DVec2::new(h.cos(), -h.sin()) * bay.signum() as f64;
    let mut last = face(ground, at.truncate(), at.z + PROBE_UP)?;
    let reach = (bay.abs() + flank) as f64;
    let mut x = 0.0;
    while x < reach {
        x = (x + SAMPLE).min(reach);
        let z = face(ground, at.truncate() + side * x, last + PROBE_UP)?;
        if z - last > KERB_STEP {
            // the kerb lies between the last two samples: the flank stops short of the
            // nearer one
            let edge = (x - SAMPLE) as f32;
            let fit = (edge - flank - KERB_CLEARANCE).clamp(room, bay.abs());
            return Some(fit * bay.signum());
        }
        last = z;
    }
    Some(bay)
}

/// The places along its lane where the bus feels for the kerb at a stop whose point (where
/// its origin comes to rest, `route::shift_stops`) is `s`: near its front, its middle and
/// near its rear as it will stand there.
fn kerb_samples(s: f32, ty: &crate::VehicleType) -> [f32; 3] {
    let (length, along) = ty
        .def
        .bounding_box
        .map(|b| (b[1], b[4]))
        .unwrap_or((12.0, 0.0));
    let (mid, half) = (s + along, (length * 0.5 - 0.5).max(0.0));
    [mid + half, mid, mid - half]
}

/// The place `s` m along the `ri`th lane of `route`, followed onto the lanes after or before
/// it where `s` runs past its ends: a map's splines are often shorter than a bus, whose front
/// or rear then stands beside the next or the last one. A lane change (a lane beside) ends
/// the walk at the lane's end.
fn route_at(route: &[usize], net: &Network, ri: usize, s: f32) -> Option<(DVec3, f32)> {
    let (mut k, mut s) = (ri, s);
    let mut lane = net.lanes.get(*route.get(k)?)?;
    while s > lane.length() {
        let Some(next) = route
            .get(k + 1)
            .filter(|&&n| !net.parallel(route[k], n))
            .and_then(|&n| net.lanes.get(n))
        else {
            break;
        };
        s -= lane.length();
        k += 1;
        lane = next;
    }
    while s < 0.0 && k > 0 {
        let Some(last) = Some(route[k - 1])
            .filter(|&p| !net.parallel(p, route[k]))
            .and_then(|p| net.lanes.get(p))
        else {
            break;
        };
        k -= 1;
        lane = last;
        s += lane.length();
    }
    Some(lane.at(s.clamp(0.0, lane.length())))
}

/// `stop`'s bay kept within its lane (`route::flank_and_room`): where a bus stands while the
/// ground of its stop is not all known yet, so it is never put out on a pavement.
pub(crate) fn bay_in_lane(
    stop: &Stop,
    route: &[usize],
    net: &Network,
    ty: &crate::VehicleType,
) -> f32 {
    let Some(lane) = route.get(stop.ri).and_then(|&l| net.lanes.get(l)) else {
        return stop.bay;
    };
    let room = flank_and_room(stop.bay, ty, lane.width).1;
    stop.bay.clamp(-room, room)
}

/// `stop`'s bay fitted to the kerb (see `kerb_bay`), for a bus of type `ty` on `route`: the
/// narrowest of the three places its body stands over. None until all of that ground is
/// known.
pub(crate) fn fit_stop(
    stop: &Stop,
    route: &[usize],
    net: &Network,
    ty: &crate::VehicleType,
    ground: &dyn Ground,
) -> Option<f32> {
    let lane = net.lanes.get(*route.get(stop.ri)?)?;
    let (flank, room) = flank_and_room(stop.bay, ty, lane.width);
    if stop.bay.abs() <= room {
        return Some(stop.bay);
    }
    let mut fit = stop.bay;
    for s in kerb_samples(stop.s, ty) {
        let (at, heading) = route_at(route, net, stop.ri, s)?;
        let b = kerb_bay(stop.bay, flank, room, at, heading, ground)?;
        if b.abs() < fit.abs() {
            fit = b;
        }
    }
    Some(fit)
}

impl BusService {
    /// Fit the front stop's bay to the kerb once the bus comes near it (see `kerb_bay`):
    /// every use of the bay (pulling in, docking, the berth, the indicator out) then goes by
    /// where the bus can stand.
    pub(super) fn fit_bay_to_kerb(&mut self, st: &AiState, vehicle: &VehicleInstance, ctx: &Ctx) {
        let Some(stop) = self.stops.front() else {
            return;
        };
        if self.kerb_fitted == Some((stop.id, stop.ri)) {
            return;
        }
        let Some(ground) = vehicle.contact.as_deref() else {
            return;
        };
        if st.route_distance(ctx.net, stop.ri, stop.s) > KERB_LOOK {
            return;
        }
        if let Some(bay) = fit_stop(stop, &st.route, ctx.net, &vehicle.ty, ground) {
            self.kerb_fitted = Some((stop.id, stop.ri));
            if let Some(stop) = self.stops.front_mut() {
                stop.bay = bay;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rigid::GroundProbe;
    use crate::world_data::GroundTiles;
    use omsi_geometry::TileSurface;

    /// A straight lane heading along +y (heading 0: its right is +x), the road at 0 out to
    /// `kerb` m to the right, the pavement 0.12 m up beyond it.
    fn road(kerb: f64) -> impl Fn(f64, f64, f64) -> GroundProbe + Send + Sync {
        move |x: f64, _y: f64, _top: f64| GroundProbe {
            below: Some(if x > kerb { 0.12 } else { 0.0 }),
            above: None,
        }
    }

    #[test]
    fn a_bay_at_road_level_is_pulled_into_all_the_way() {
        // a 3 m lane and a bay 3 m wide beside it: the road is level out to 4.5 m (#4911)
        let bay = kerb_bay(3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &road(4.5)).unwrap();
        assert_eq!(bay, 3.0);
    }

    #[test]
    fn a_kerb_beside_the_lane_keeps_the_bus_in_it() {
        // the pole behind the pavement asks for 3 m, the kerb is at the lane's edge (#3728)
        let bay = kerb_bay(3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &road(1.5)).unwrap();
        assert_eq!(bay, 0.05);
        // on the left the same
        let left = |x: f64, _y: f64, _top: f64| GroundProbe {
            below: Some(if x < -1.5 { 0.12 } else { 0.0 }),
            above: None,
        };
        let bay = kerb_bay(-3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &left).unwrap();
        assert_eq!(bay, -0.05);
    }

    #[test]
    fn a_narrow_bay_is_pulled_into_as_far_as_it_reaches() {
        // the road is level out to 3.5 m: the flank stops short of the kerb
        let bay = kerb_bay(3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &road(3.5)).unwrap();
        assert!(
            bay > 1.5 && bay + 1.25 + KERB_CLEARANCE <= 3.5,
            "pulled in {bay:.2} m"
        );
    }

    #[test]
    fn the_road_s_crossfall_is_no_kerb() {
        // 2.5 % falling towards the kerb, or rising on a banked bend
        for grade in [-0.025, 0.025] {
            let g = move |x: f64, _y: f64, _top: f64| GroundProbe {
                below: Some(x * grade),
                above: None,
            };
            assert_eq!(kerb_bay(3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &g), Some(3.0));
        }
    }

    /// Two splines along +y, from 0 to 10 m and on to 40 m, the second following the first.
    fn short_spline_then_long() -> Network {
        use crate::traffic::{LaneBuilder, LaneKind};
        let y = |y: f64| DVec3::new(0.0, y, 0.0);
        let mut first = LaneBuilder::polyline(vec![y(0.0), y(10.0)], LaneKind::Street, 3.0);
        first.next.push(1);
        let second = LaneBuilder::polyline(vec![y(10.0), y(40.0)], LaneKind::Street, 3.0);
        Network {
            lanes: vec![first, second],
            ..Default::default()
        }
    }

    #[test]
    fn a_place_past_a_spline_s_end_is_on_the_next_or_the_last() {
        let net = short_spline_then_long();
        let (at, _) = route_at(&[0, 1], &net, 0, 15.0).unwrap();
        assert!((at.y - 15.0).abs() < 1e-4, "{at}");
        let (at, _) = route_at(&[0, 1], &net, 1, -4.0).unwrap();
        assert!((at.y - 6.0).abs() < 1e-4, "{at}");
        // the route's own ends hold it
        let (at, _) = route_at(&[0, 1], &net, 1, 45.0).unwrap();
        assert!((at.y - 40.0).abs() < 1e-4, "{at}");
    }

    /// A stop near the end of a short spline: the kerb beside the next one, where the bus's
    /// front stands, is found (it was looked for at the spline's end, and the bus pulled its
    /// front onto the pavement).
    #[test]
    fn a_kerb_beside_the_next_spline_is_found() {
        let net = short_spline_then_long();
        let bus = crate::timetable_run::tests::script_test_vehicle("{frame}\n{end}\n", "", "");
        let stop = Stop::from_tuple((0, 9.5, 3.05, 0.0, 7, 0.0));
        let kerb = |x: f64, y: f64, _top: f64| GroundProbe {
            below: Some(if y > 10.5 && x.abs() > 1.5 { 0.12 } else { 0.0 }),
            above: None,
        };
        let bay = fit_stop(&stop, &[0, 1], &net, &bus.ty, &kerb).unwrap();
        let room = flank_and_room(3.05, &bus.ty, 3.0).1;
        assert!((bay - room).abs() < 1e-5, "docked {bay:.2} m across");
        // ground not all known: put out in its lane, not on the pavement
        assert!((bay_in_lane(&stop, &[0, 1], &net, &bus.ty) - room).abs() < 1e-5);
    }

    /// A new trip (or the rest of one) brings Omsi.exe's bays back: its front stop is fitted
    /// again even with the id and route index of the one fitted last.
    #[test]
    fn a_new_trip_fits_its_stops_again() {
        let stop = Stop::from_tuple((1, 20.0, 3.05, 1200.0, 7, 0.0));
        let mut b = BusService::new(vec![stop.clone()]);
        b.kerb_fitted = Some((7, 1));
        b.restart(vec![stop], false);
        assert_eq!(b.kerb_fitted, None);
    }

    #[test]
    fn ground_not_all_known_is_asked_again_later() {
        let none = |_x: f64, _y: f64, _top: f64| GroundProbe::default();
        assert_eq!(kerb_bay(3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &none), None);
        // the scan running into a tile not loaded yet: not a kerb
        let half = |x: f64, _y: f64, _top: f64| GroundProbe {
            below: (x < 2.0).then_some(0.0),
            above: None,
        };
        assert_eq!(kerb_bay(3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &half), None);
        // a bay within the lane needs no ground
        assert_eq!(
            kerb_bay(0.04, 1.25, 0.05, DVec3::ZERO, 0.0, &none),
            Some(0.04)
        );
    }

    /// A tile with a road from x = 100 to `kerb` and a pavement 0.12 m up beyond it to x =
    /// 110, along y from 100 to 140, their faces as a map's splines give them to the wheels.
    fn kerb_tile(kerb: f32) -> GroundTiles {
        let quad = |x0: f32, x1: f32, z: f32| {
            format!(
                "4;\n{x0};{z};100;,\n{x1};{z};100;,\n{x0};{z};140;,\n{x1};{z};140;;\n2;\n3;0,2,1;,\n3;1,2,3;;\n"
            )
        };
        let mut surface = TileSurface::new(128);
        for mesh in [quad(100.0, kerb, 0.0), quad(kerb, 110.0, 0.12)] {
            let x = format!("xof 0303txt 0032\nMesh {{\n{mesh}}}\n");
            let mesh =
                omsi_geometry::mesh_from_o3d(&omsi_o3d::xfile::parse_x(x.as_bytes()).unwrap());
            surface.add_drive_mesh(&mesh, &glam::Mat4::IDENTITY, DVec3::ZERO, 0, 0);
        }
        surface.finish();
        let mut tiles = GroundTiles::default();
        tiles.surfaces.insert((0, 0), std::sync::Arc::new(surface));
        tiles
    }

    /// The faces the wheels stand on keep the kerb's step (the heights the body follows
    /// smooth it to under 6 cm a sample, and the bus climbed it).
    #[test]
    fn the_kerb_of_a_map_s_faces_is_found() {
        let at = DVec3::new(101.5, 120.0, 0.0);
        let probe = |tiles: GroundTiles| move |x, y, top| tiles.drive_probe(x, y, top);
        // the kerb at the lane's edge (the lane 3 m wide round x = 101.5)
        let bay = kerb_bay(3.05, 1.25, 0.05, at, 0.0, &probe(kerb_tile(103.0))).unwrap();
        assert!((bay - 0.05).abs() < 1e-5, "docked {bay:.2} m across");
        // a bay at road level out to x = 106
        let bay = kerb_bay(3.05, 1.25, 0.05, at, 0.0, &probe(kerb_tile(106.0))).unwrap();
        assert!((bay - 3.05).abs() < 1e-5, "docked {bay:.2} m across");
    }
}
