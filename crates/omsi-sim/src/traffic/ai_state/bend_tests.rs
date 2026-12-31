use super::*;

/// A bend just out of its reach never asks for less than the speed the car has.
#[test]
fn a_car_looks_as_far_for_bends_as_it_needs_to_brake() {
    for kmh in 20..=130 {
        let mut car = AiState::new(0, 0.0, 7, &TrafficLaws::default());
        car.speed = kmh as f32 / 3.6;
        let reach = car.bend_reach();
        assert!(bend_approach(2.5, reach - 2.5) >= car.speed || reach == 280.0);
        assert!(bend_approach(2.5, 280.0) >= car.speed * 0.95, "{kmh} km/h");
    }
}
