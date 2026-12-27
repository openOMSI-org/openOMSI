//! Going round something on the other half of the road in fog: the time it takes is counted
//! at the speed the fog leaves, when it begins and all the while.

use super::*;

/// A car comes to a parked one with another coming the other way, its place `gap` m before
/// the obstacle's side of the road: did the car begin to go round before the other had gone
/// by, and did it give up again? It sees `before` m, and `after` m once it has begun.
fn goes_first(gap: f32, before: f32, after: f32) -> (bool, bool) {
    let f = Fixture::new();
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    let other = add_car(&mut t, &f, 1, 300.0 - gap, 0xb0b, Some(12.0));
    car_mut(&mut t, me).state.sight = before;
    let mut began = false;
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        if car(&t, other).is_none_or(|o| o.state.s > 310.0) {
            break;
        }
        if let Some(p) = car(&t, me).expect("the car is still there").passing {
            began = true;
            if p.aborted {
                return (true, true);
            }
            car_mut(&mut t, me).state.sight = after;
        }
    }
    (began, false)
}

#[test]
fn a_pass_in_fog_needs_a_longer_gap() {
    let clear = f32::INFINITY;
    assert_eq!(goes_first(234.0, clear, clear), (true, false), "clear");
    // (counted at the road's speed it pulled out here, and the other had to brake)
    assert_eq!(goes_first(234.0, 10.0, 10.0), (false, false), "fog");
}

#[test]
fn a_pass_the_fog_makes_too_long_is_given_up_in_time() {
    let clear = f32::INFINITY;
    assert_eq!(goes_first(185.0, clear, clear), (true, false), "clear");
    assert_eq!(goes_first(185.0, clear, 15.0), (true, true), "fog comes");
}
