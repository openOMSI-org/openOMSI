//! A bay as far as the road reaches. Omsi.exe moves a timetable bus across to its stop's
//! box whether or not a path leads there (`route::bay_for`): into the bay beside the lane
//! where the map has one, but onto the pavement where the box stands behind it (#3728).
//! Nothing in the map tells the two apart, so the bus feels for the kerb: the ground from
//! its lane out to where its flank would stand. Where it steps up, the bus stops short of
//! it (no further in than its lane, `route::flank_and_room`); where it stays at road level, it
//! pulls in all the way. Held in its lane everywhere, it stopped on the road in front of
//! every bay (#4911).

use super::*;
use crate::timetable_run::{KERB_CLEARANCE, flank_and_room};
use glam::{DVec2, DVec3};

/// The ground rising this much (m) from one sample to the next is a kerb: a road's own
/// crossfall rises less than a centimetre over a sample, a kerb 10 to 15 cm.
const KERB_STEP: f64 = 0.06;
/// The ground is sampled this often across the road (m).
const SAMPLE: f64 = 0.25;
/// The bay is fitted to the kerb once the bus is this near its stop (m): before it starts
/// to move across, on tiles that are loaded.
pub(super) const KERB_LOOK: f32 = 60.0;

/// How far the bus moves across at a stop whose bay (Omsi.exe's) is `bay`, its flank `flank`
/// off its origin and `room` left in its lane, at a place of its lane `at` heading `heading`
/// (deg): the bay where the ground stays at road level out to the flank, short of the first
/// kerb otherwise (but never less than the lane allows). None where the ground there is not
/// known (its tile not loaded).
pub(crate) fn kerb_bay(
    bay: f32,
    flank: f32,
    room: f32,
    at: DVec3,
    heading: f32,
    ground: &dyn Fn(f64, f64) -> Option<f64>,
) -> Option<f32> {
    if bay.abs() <= room {
        return Some(bay);
    }
    let h = (heading as f64).to_radians();
    let side = DVec2::new(h.cos(), -h.sin()) * bay.signum() as f64;
    let point = |x: f64| at.truncate() + side * x;
    let mut last = ground(at.x, at.y)?;
    let reach = (bay.abs() + flank) as f64;
    let mut x = 0.0;
    while x < reach {
        x = (x + SAMPLE).min(reach);
        let p = point(x);
        match ground(p.x, p.y) {
            Some(z) if z - last <= KERB_STEP => last = z,
            _ => {
                // the kerb lies between the last two samples: the flank stops short of the
                // nearer one
                let edge = (x - SAMPLE) as f32;
                let fit = (edge - flank - KERB_CLEARANCE).clamp(room, bay.abs());
                return Some(fit * bay.signum());
            }
        }
    }
    Some(bay)
}

/// The places along its lane where the bus feels for the kerb at a stop whose point is `s`:
/// its front, its middle and near its rear as it will stand there.
fn kerb_samples(s: f32, length: f32) -> [f32; 3] {
    [s - 1.0, s - length * 0.5, s - (length - 1.0).max(0.0)]
}

/// `stop`'s bay fitted to the kerb (see `kerb_bay`), for a bus of type `ty` on `route`;
/// None where the ground is not known.
pub(crate) fn fit_stop(
    stop: &Stop,
    route: &[usize],
    net: &Network,
    ty: &crate::VehicleType,
    ground: &dyn Fn(f64, f64) -> Option<f64>,
) -> Option<f32> {
    let lane = net.lanes.get(*route.get(stop.ri)?)?;
    let (flank, room) = flank_and_room(stop.bay, ty, lane.width);
    if stop.bay.abs() <= room {
        return Some(stop.bay);
    }
    let length = ty.def.bounding_box.map(|b| b[1]).unwrap_or(12.0);
    let mut fit: Option<f32> = None;
    for s in kerb_samples(stop.s, length) {
        let (at, heading) = lane.at(s.clamp(0.0, lane.length()));
        if let Some(b) = kerb_bay(stop.bay, flank, room, at, heading, ground) {
            fit = Some(match fit {
                Some(f) if f.abs() < b.abs() => f,
                _ => b,
            });
        }
    }
    fit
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
        let Some(ground) = vehicle.ground.as_deref() else {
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

    /// A straight lane heading along +y (heading 0: its right is +x), the road at 0 out to
    /// `kerb` m to the right, the pavement 0.12 m up beyond it.
    fn road(kerb: f64) -> impl Fn(f64, f64) -> Option<f64> {
        move |x: f64, _y: f64| Some(if x > kerb { 0.12 } else { 0.0 })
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
        let left = |x: f64, _y: f64| Some(if x < -1.5 { 0.12 } else { 0.0 });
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
            let g = move |x: f64, _y: f64| Some(x * grade);
            assert_eq!(kerb_bay(3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &g), Some(3.0));
        }
    }

    #[test]
    fn unknown_ground_is_asked_again_later() {
        let none = |_x: f64, _y: f64| None;
        assert_eq!(kerb_bay(3.0, 1.25, 0.05, DVec3::ZERO, 0.0, &none), None);
        // a bay within the lane needs no ground
        assert_eq!(
            kerb_bay(0.04, 1.25, 0.05, DVec3::ZERO, 0.0, &none),
            Some(0.04)
        );
    }
}
