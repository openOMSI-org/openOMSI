//! openOMSI's own cyclists: some of the random traffic on the quiet streets of a map that
//! brings no bicycles of its own.

use super::*;

/// Their bicycle, among openOMSI's own content.
pub const BICYCLE: &str = "Vehicles\\openOMSI_Bicycle\\bicycle.ovh";
/// Of the vehicles put on a quiet street, the share that are cyclists.
const SHARE: f64 = 0.1;
/// The most of them on the road at once.
const MOST: usize = 10;
/// From the middle of the bicycle to the edge of its lane (m).
const TO_KERB: f32 = 0.6;
/// ... and to that of a parked car, clear of its doors (m).
const TO_PARKED: f32 = 2.0;

#[derive(Default)]
pub struct Cyclists {
    /// The player's setting `ai_cyclists`.
    pub on: bool,
    pub bicycle: Option<Arc<VehicleType>>,
}

pub fn is_ours(def: &omsi_vehicle::Vehicle) -> bool {
    let dir = def.path.parent().and_then(|d| d.file_name());
    dir.is_some_and(|d| d.eq_ignore_ascii_case("openOMSI_Bicycle"))
}

/// Where a cyclist is put on the road.
fn starts_on(net: &Network, lane: usize) -> bool {
    let l = &net.lanes[lane];
    crate::traffic::on_quiet_way(net, lane) && !l.ring && !l.invisible && l.width >= 2.4
}

/// How far from the middle of `lane` a cyclist at `s` rides (m, positive = right), with the
/// cars `parked` along it.
pub(super) fn kerb_side(net: &Network, lane: usize, s: f32, parked: &[(f32, f32)]) -> f32 {
    let l = &net.lanes[lane];
    if l.turn != 0 || l.source == 2 {
        return 0.0;
    }
    let kerb = -net.oncoming_sign();
    let free = parked
        .iter()
        .filter(|(at, lat)| (s - 6.0..s + 20.0).contains(at) && lat * kerb > 0.0)
        .map(|(_, lat)| lat * kerb - TO_PARKED)
        .fold(l.width.min(4.0) * 0.5 - TO_KERB, f32::min);
    kerb * free.max(0.0)
}

impl TrafficSim {
    /// The bicycle, when the next vehicle put on `lane` is to be a cyclist; `coming` more are
    /// on their way onto the road.
    pub fn pick_cyclist(&mut self, lane: usize, coming: usize) -> Option<Arc<VehicleType>> {
        let bicycle = self.cyclists.bicycle.clone()?;
        if !self.cyclists.on
            || !starts_on(&self.net, lane)
            || self.cars.iter().filter(|c| c.state.cyclist).count() + coming >= MOST
            || self.rand_f() >= SHARE
        {
            return None;
        }
        Some(bicycle)
    }

    /// A cyclist who had to turn onto a bigger road rides on there only until nobody looks.
    pub fn end_rides(&mut self) {
        for i in 0..self.cars.len() {
            let st = &self.cars[i].state;
            if st.cyclist && !crate::traffic::on_quiet_way(&self.net, st.lane) && !self.kept(i) {
                self.cars[i].gone = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::lateral_tests::{Fixture, add_car, car, car_mut, net_of, street, traffic};
    use super::*;
    use crate::traffic::LaneBuilder;
    use glam::{Mat4, Vec3};

    fn bicycle() -> VehicleType {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../omsi-cfg/src/builtin");
        VehicleType::load_ai(&root, &root.join(BICYCLE.replace('\\', "/"))).unwrap()
    }

    fn turned(ty: &VehicleType, mesh: usize, var: &str, value: f32) -> Mat4 {
        let id = |n: &str| ty.program.var(n);
        let mut vars = vec![0.0; ty.program.var_names.len()];
        vars[id(var).unwrap_or_else(|| panic!("no variable {var}")) as usize] = value;
        crate::anim::MeshAnimator::new(&ty.model.meshes[mesh], Mat4::IDENTITY, id).settled(&vars)
    }

    #[test]
    fn the_bicycle_loads_and_its_parts_turn_the_right_way() {
        let ty = bicycle();
        assert!(ty.program.errors.is_empty(), "{:?}", ty.program.errors);
        assert!(super::super::model::is_bicycle(&ty.def) && is_ours(&ty.def));
        assert_eq!(ty.model.meshes.len(), 9);
        assert_eq!(ty.paint_schemes.len(), 4);
        for (mesh, var, top) in [
            (2, "Wheel_Rotation_0_L", Vec3::new(0.0, 0.5645, 0.67)),
            (3, "Wheel_Rotation_1_L", Vec3::new(0.0, -0.5645, 0.67)),
            (4, "crank", Vec3::new(0.0, -0.1, 0.45)),
        ] {
            assert!(turned(&ty, mesh, var, 30.0).transform_point3(top).y > top.y + 0.05);
        }
        // the pedals go round with the crank and stay level
        let left = turned(&ty, 5, "crank", 90.0);
        let at = left.transform_point3(Vec3::new(-0.14, -0.1023, 0.449));
        assert!(
            (at - Vec3::new(-0.14, 0.046, 0.305)).length() < 0.01,
            "{at}"
        );
        assert!(left.transform_vector3(Vec3::Z).z > 0.999);
        // steering right brings the front of the basket to the right
        let front = turned(&ty, 1, "Axle_Steering_0_L", 0.3);
        assert!(front.transform_point3(Vec3::new(0.0, 0.6, 0.8)).x > 0.05);
    }

    #[test]
    fn none_of_our_own_vehicles_is_offered_to_the_player() {
        let vehicles =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../omsi-cfg/src/builtin/Vehicles");
        let mut files = Vec::new();
        for folder in std::fs::read_dir(vehicles).unwrap() {
            for file in std::fs::read_dir(folder.unwrap().path()).unwrap() {
                let path = file.unwrap().path();
                if path.extension().is_some_and(|e| e == "bus" || e == "ovh") {
                    files.push(path);
                }
            }
        }
        assert!(!files.is_empty());
        assert!(omsi_vehicle::vehicle::offered_vehicles(&files).is_empty());
    }

    #[test]
    fn both_lamps_are_lit_with_the_lights_on() {
        let host = crate::VehicleHost::new(crate::SimClock::default());
        let mut v = VehicleInstance::new(Arc::new(bicycle()), host);
        for lights in [false, true] {
            let frame = crate::vehicle::AiFrame {
                lights,
                ..Default::default()
            };
            for _ in 0..50 {
                v.update_ai(0.02, &frame);
            }
            assert_eq!(v.light_fade.len(), 2);
            assert!(v.light_fade.iter().all(|&b| (b > 0.9) == lights));
        }
    }

    #[test]
    fn no_more_than_the_most_come_in_one_pass() {
        let f = Fixture::new();
        let mut t = traffic(&f, net_of(vec![street(0.0, 0.0, 0.0, 200.0)], &[]));
        t.cyclists.on = true;
        t.cyclists.bicycle = Some(Arc::new(bicycle()));
        let mut coming = 0;
        for _ in 0..1000 {
            coming += t.pick_cyclist(0, coming).is_some() as usize;
        }
        assert_eq!(coming, MOST);
        t.cyclists.on = false;
        assert!((0..100).all(|_| t.pick_cyclist(0, 0).is_none()));
    }

    #[test]
    fn the_ride_is_over_on_an_avenue() {
        let f = Fixture::new();
        let mut net = net_of(
            vec![
                street(0.0, 0.0, 0.0, 60.0),
                street(0.0, 60.0, 0.0, 300.0),
                street(3.0, 60.0, 0.0, 300.0),
            ],
            &[(1, 2)],
        );
        net.lanes[0].speed_limit_kmh = Some(50.0);
        let mut t = traffic(&f, net);
        let rider = add_car(&mut t, &f, 0, 30.0, 0xb1, Some(5.0));
        car_mut(&mut t, rider).state.cyclist = true;
        let driver = add_car(&mut t, &f, 0, 10.0, 0xa1, Some(5.0));
        for _ in 0..(20.0 / fixed_step::SIM_DT) as usize {
            let quiet = car(&t, rider).unwrap().state.lane == 0;
            t.end_rides();
            t.tick(fixed_step::SIM_DT, None);
            assert!(!quiet || !car(&t, rider).unwrap().gone);
        }
        let (rider, driver) = (car(&t, rider).unwrap(), car(&t, driver).unwrap());
        assert!(rider.state.lane != 0 && rider.gone);
        assert!(rider.state.speed > 2.0, "it stops to wait for that");
        assert!(driver.state.lane != 0 && !driver.gone);
    }

    #[test]
    fn cyclists_keep_to_the_kerb_of_quiet_streets() {
        let lane = |limit: f32| {
            let mut l = LaneBuilder::arc(DVec3::ZERO, 0.0, 200.0, 0.0, 0.0, LaneKind::Street, 3.0);
            l.speed_limit_kmh = Some(limit);
            l
        };
        let mut net = Network {
            lanes: vec![lane(50.0), lane(100.0)],
            ..Default::default()
        };
        assert!(starts_on(&net, 0) && !starts_on(&net, 1));
        assert!((kerb_side(&net, 0, 50.0, &[]) - 0.9).abs() < 1e-3);
        let parked = [(60.0, 2.4)];
        assert!((kerb_side(&net, 0, 50.0, &parked) - 0.4).abs() < 1e-3);
        assert!((kerb_side(&net, 0, 80.0, &parked) - 0.9).abs() < 1e-3);
        net.left_hand = true;
        assert!((kerb_side(&net, 0, 50.0, &[]) + 0.9).abs() < 1e-3);
    }
}
