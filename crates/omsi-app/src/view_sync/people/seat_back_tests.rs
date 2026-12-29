use super::*;

#[test]
fn only_a_back_deeper_than_the_seat_allows_is_moved_forward() {
    let hip = 0.9;
    let body = |rear: f32| {
        vec![
            Vec3::new(0.0, rear, hip + 0.2),
            Vec3::new(0.0, 0.1, hip + 0.2),
            Vec3::new(0.0, -2.0, 0.1),
        ]
    };
    // (the point far behind lies below the window: a foot, not a back)
    assert_eq!(seat_back_shift(&body(-0.10), hip, 0.15), 0.0);
    assert!((seat_back_shift(&body(-0.22), hip, 0.15) - 0.07).abs() < 1e-6);
    assert_eq!(seat_back_shift(&body(-1.0), hip, 0.15), 0.12);
    assert_eq!(seat_back_shift(&[], hip, 0.15), 0.0);
}

#[test]
fn leaving_the_seat_clears_its_forward_target_on_the_gpu_path() {
    let mut st = PersonView {
        seat_want: 0.12,
        seat_known: true,
        gpu_pose: true,
        ..Default::default()
    };
    clear_seat_target(&mut st, omsi_sim::human::Activity::Sit);
    assert_eq!(st.seat_want, 0.12);
    assert!(st.seat_known);
    // (standing up: the GPU pose must not keep the seat's displacement)
    clear_seat_target(&mut st, omsi_sim::human::Activity::Walk);
    assert_eq!(st.seat_want, 0.0);
    assert!(!st.seat_known);
}
