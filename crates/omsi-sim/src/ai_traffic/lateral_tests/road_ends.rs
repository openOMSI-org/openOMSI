use super::*;

#[test]
fn nobody_stands_in_a_dead_end_the_player_comes_to() {
    let f = Fixture::new();
    let fork = street(0.0, 0.0, 0.0, 200.0);
    let (at, dead) = (fork.end(), street(0.0, 200.0, 345.0, 300.0));
    let end = dead.end();
    let lanes = vec![fork, dead, street(at.x, at.y, 15.0, 1500.0)];
    let mut t = traffic(&f, net_of(lanes, &[]));
    for k in 0..(100.0 / DT) as usize {
        let far = if (k as f32) * DT < 60.0 { 600.0 } else { 100.0 };
        let v = Viewer::lan_player(end + DVec3::Y * far, 180.0);
        t.viewer = Some(v);
        if k % (1.0 / DT) as usize == 0 {
            t.net.mark_visible_ends(|p| !v.clears_road_end(p, 4.0));
            if t.cars.iter().all(|c| c.state.lane != 0 || c.state.s > 40.0) {
                add_car(&mut t, &f, 0, 10.0, 0x77 + k as u64, Some(10.0));
            }
        }
        t.tick(DT, None);
        let stands = |c: &&AiCar| c.state.lane == 1 && c.state.speed < 0.3;
        assert!(t.cars.iter().find(stands).is_none(), "one stands there");
    }
}

#[test]
fn a_car_drives_off_a_far_road_end_without_braking() {
    let f = Fixture::new();
    let mut t = traffic(&f, net_of(vec![street(0.0, 0.0, 0.0, 100.0)], &[]));
    t.viewer = Some(Viewer::lan_player(DVec3::new(0.0, -260.0, 0.0), 0.0));
    let id = add_car(&mut t, &f, 0, 10.0, 0x123, Some(10.0));
    for _ in 0..(22.0 / DT) as usize {
        t.tick(DT, None);
        let Some(c) = car(&t, id) else { return };
        assert!(c.state.speed > 5.0, "slows down at {} m", c.state.s);
    }
    panic!("still there");
}
