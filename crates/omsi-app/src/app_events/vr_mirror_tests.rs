use super::{mirror_updates, vr_mirror_updates};

/// The window's mirrors: the same count every frame once the frame time has settled,
/// never two after a slow frame below one a frame, and the rate kept.
#[test]
fn window_mirrors_take_a_steady_count() {
    for (fps, rate, want) in [
        (140.0f32, 75.0f32, None),
        (60.0, 75.0, Some(1)),
        (30.0, 75.0, Some(2)),
        (240.0, 75.0, None),
    ] {
        let (mut budget, mut avg) = (1.0, 0.0);
        let mut total = 0;
        for n in 0..(fps as usize * 4) {
            // (frame times wobbling by a tenth)
            let dt = (1.0 + if n % 3 == 0 { 0.1 } else { -0.05 }) / fps;
            let k = mirror_updates(&mut budget, &mut avg, dt, rate, 40.0, 2);
            assert!(k <= 1 || want == Some(2), "fps {fps}: {k}");
            if let Some(w) = want.filter(|_| n > fps as usize) {
                assert_eq!(k, w, "fps {fps} frame {n}");
            }
            total += k;
        }
        let per_s = total as f32 / 4.0;
        assert!(
            per_s >= 40.0 && per_s <= rate.max(fps) + 1.0,
            "fps {fps}: {per_s} a second"
        );
        if fps > rate {
            assert!((per_s - rate).abs() < 2.0, "fps {fps}: {per_s} a second");
        }
    }
    // three mirrors, 15 pictures a second of each asked for and 8 at least (#5151)
    for (fps, want) in [(40.0, 1), (28.0, 1), (24.0, 1), (18.0, 2), (12.0, 2)] {
        let k = mirror_updates(&mut 1.0, &mut 0.0, 1.0 / fps, 45.0, 24.0, 2);
        assert_eq!(k, want, "{fps} fps");
    }
    // a slow frame below one a frame: one mirror, not a burst
    let (mut budget, mut avg) = (0.0, 1.0 / 140.0);
    assert!(mirror_updates(&mut budget, &mut avg, 0.1, 75.0, 40.0, 2) <= 2);
    // two mirrors on Full at a 30 fps limit: exactly two are due, whatever the wobble
    let (mut budget, mut avg) = (0.0, 0.0);
    for frame in 0..600 {
        let dt = (1.0 + 0.02 * (frame as f32 * 1.7).sin()) / 30.0;
        let k = mirror_updates(&mut budget, &mut avg, dt, 60.0, 16.0, 2);
        assert_eq!(k, 2, "frame {frame}");
    }
    assert_eq!(mirror_updates(&mut budget, &mut avg, 0.0, 0.0, 40.0, 2), 0);
}

#[test]
fn mirrors_give_way_when_the_frame_rate_collapses() {
    // two mirrors at 23 fps: used to be two pictures a frame, now one (11 a second of each)
    let (mut budget, mut avg) = (0.0, 0.0);
    for _ in 0..200 {
        assert!(mirror_updates(&mut budget, &mut avg, 1.0 / 23.0, 75.0, 16.0, 2) <= 1);
    }
}

#[test]
fn every_frame_updates_all_mirrors_even_at_low_game_fps() {
    let mut budget = 0.75;
    for dt in [1.0 / 90.0, 1.0 / 30.0, 0.5] {
        assert_eq!(vr_mirror_updates(&mut budget, dt, -1.0, 8), 8);
        assert_eq!(budget, 0.0);
    }
}

#[test]
fn a_high_budget_is_not_limited_to_two_mirrors_per_frame() {
    let mut budget = 0.0;
    assert_eq!(vr_mirror_updates(&mut budget, 1.0 / 60.0, 240.0, 4), 4);
    assert_eq!(vr_mirror_updates(&mut budget, 0.5, 360.0, 4), 4);
    assert!(budget <= 0.5);
}

#[test]
fn fractional_credit_preserves_the_selected_total_rate() {
    for fps in [30, 60, 90] {
        let mut budget = 0.0;
        let updates: usize = (0..fps * 10)
            .map(|_| vr_mirror_updates(&mut budget, 1.0 / fps as f32, 16.0, 4))
            .sum();
        assert!((159..=160).contains(&updates), "fps={fps}: {updates}");
    }
}

#[test]
fn off_and_no_mirrors_discard_old_credit() {
    let mut budget = 2.5;
    assert_eq!(vr_mirror_updates(&mut budget, 0.1, 0.0, 4), 0);
    assert_eq!(budget, 0.0);
    assert_eq!(vr_mirror_updates(&mut budget, 0.1, -1.0, 0), 0);
    assert_eq!(vr_mirror_updates(&mut budget, 0.1, 360.0, 0), 0);
    assert_eq!(budget, 0.0);
}
