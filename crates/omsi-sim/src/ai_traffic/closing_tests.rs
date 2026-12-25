//! A lane that goes on only where the map gives no traffic (#5129).

use super::lateral_tests::{Fixture, add_car, car, net_of, street, traffic};

const DT: f32 = super::fixed_step::SIM_DT;

/// The right lane goes on only into a lane the map gives no traffic (the bus U-turn at
/// Altstadt Spandau, #5129): a car moves over; with no lane beside, it drives on (#2466).
#[test]
fn a_car_moves_over_before_a_lane_without_traffic() {
    let f = Fixture::new();
    for beside in [true, false] {
        let mut lanes = vec![
            street(0.0, 0.0, 0.0, 150.0),
            street(0.0, 150.0, 0.0, 300.0),
            street(-3.5, 0.0, 0.0, 150.0),
            street(-3.5, 150.0, 0.0, 300.0),
        ];
        lanes[1].density = 0.0;
        if !beside {
            lanes.truncate(2);
        }
        let mut t = traffic(&f, net_of(lanes, if beside { &[(2, 0)] } else { &[] }));
        let id = add_car(&mut t, &f, 0, 110.0, 0x101, Some(8.0));
        for _ in 0..(25.0 / DT) as usize {
            t.tick(DT, None);
        }
        let c = car(&t, id).expect("still on the road");
        assert_eq!(c.state.lane, if beside { 3 } else { 1 });
    }
}
