use super::*;

#[test]
fn wet_roads_without_snow_do_not_visit_or_retain_vehicle_roofs() {
    let mut roofs = Roofs::default();
    roofs.step_at([(0, DVec3::ZERO, 0.0)].into_iter(), 0.5, 0.0);
    assert_eq!(roofs.amount(0), Some(0.5));
    roofs.weather = Some(0.0);
    let vehicles = std::iter::from_fn(|| -> Option<(u64, DVec3, f32)> {
        panic!("a wet-only frame must not traverse the vehicle population")
    });
    roofs.step_at(vehicles, 0.0, 0.0);
    assert!(roofs.map.is_empty());
    assert!(roofs.bare());
    assert_eq!(roofs.amount(0), None);
}
