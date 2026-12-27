//! Tests of the wipers' water film on the glass.

use super::*;

#[test]
fn the_panes_are_repainted_in_turn_not_all_in_one_frame() {
    for (fps, every) in [
        (144.0, 1.0 / 30.0),
        (60.0, 1.0 / 30.0),
        (30.0, 1.0 / 15.0),
        (60.0, 1.0 / 15.0),
        (240.0, 1.0 / 15.0),
    ] {
        let count = 12;
        let mut phases: Vec<f32> = (0..count).map(|k| first_paint_phase(k, count)).collect();
        let mut paints = vec![0; count];
        let mut most = 0;
        for frame in 0..(fps as usize * 4) {
            let mut now = 0;
            for (phase, painted) in phases.iter_mut().zip(&mut paints) {
                if repaint_due(phase, 1.0 / fps, every) {
                    *painted += 1;
                    now += 1;
                }
            }
            if frame > 0 {
                most = most.max(now);
            }
        }
        let fair = (count as f32 / (fps * every)).ceil() as usize + 1;
        assert!(most <= fair, "{fps} fps: {most} panes in one frame");
        let rate = (4.0 / every) as i32;
        assert!(
            paints.iter().all(|&n| (n - rate).abs() <= 2),
            "{fps} fps: {paints:?}"
        );
    }
}

#[test]
fn a_pane_hidden_at_its_turn_is_encoded_when_it_shows_even_while_paused() {
    let mut due = false;
    assert!(!take_mask_turn(&mut due, true, false));
    assert!(!take_mask_turn(&mut due, false, false));
    assert!(take_mask_turn(&mut due, false, true));
    assert!(!take_mask_turn(&mut due, false, true));
}

#[test]
fn sweep_edges_have_partial_coverage_without_a_shared_diagonal_seam() {
    let a = Vec3::ZERO;
    let b = Vec3::Z;
    let c = Vec3::X + Vec3::Z;
    let d = Vec3::X;
    let triangles = [
        SweepTriangle::new(a, b, c, false).unwrap(),
        SweepTriangle::new(a, c, d, false).unwrap(),
    ];
    let cell = (Vec3::X + Vec3::Z) / SIZE as f32;
    let coverage = |p| {
        triangles
            .iter()
            .map(|t| t.coverage(p, t.edge_filter(cell)))
            .sum::<f32>()
            .min(1.0)
    };
    // Move by fractions of a mask cell across the outer edge: whole once the blade is past it.
    for (fraction, share) in [(-0.5, 0.0), (-0.25, 0.25), (0.0, 1.0), (0.25, 1.0)] {
        let p = Vec3::new(fraction / SIZE as f32, 0.03, 0.5);
        assert!((coverage(p) - share).abs() < 1e-5, "{fraction}");
    }
    for t in [0.25, 0.5, 0.75] {
        assert!((coverage(Vec3::new(t, 0.03, t)) - 1.0).abs() < 1e-5);
    }
    assert_eq!(coverage(Vec3::new(0.5, 0.3, 0.5)), 0.0);
}

#[test]
fn a_turning_blade_leaves_no_stripes_at_any_frame_rate() {
    let bounds = [0.0, 0.0, 1.0 / 1.2, 1.0 / 0.9];
    let points: Vec<_> = (0..SIZE * SIZE)
        .map(|i| {
            let (x, y) = ((i % SIZE) as f32 + 0.5, (i / SIZE) as f32 + 0.5);
            Vec3::new(1.2 * x / SIZE as f32, 0.0, 0.9 * y / SIZE as f32)
        })
        .collect();
    let blade = |t: f32| {
        let angle = (90.0 - 45.0 * (t * std::f32::consts::PI).cos()).to_radians();
        let (sin, cos) = angle.sin_cos();
        [0.15, 0.75].map(|r| Vec3::new(0.6 + cos * r, 0.0, sin * r))
    };
    for frames in [24, 36, 72, 173] {
        let mut wet = vec![1.0; SIZE * SIZE];
        for k in 0..frames {
            let at = |k: i32| blade(k as f32 / frames as f32);
            wipe(&mut wet, &points, bounds, at(k), at(k + 1), false);
        }
        assert!(
            wet.iter().all(|w| *w <= 1.0),
            "a snow bank thicker than the cover"
        );
        for (p, w) in points.iter().zip(&wet) {
            let (x, y) = (p.x - 0.6, p.z);
            let angle = y.atan2(x).to_degrees();
            if (0.175..0.725).contains(&x.hypot(y)) && (49.0..131.0).contains(&angle) {
                assert!(*w <= 0.004, "{frames} frames a stroke, {p}: {w}");
            }
        }
    }
}

#[test]
fn offset_glass_keeps_projected_endpoints_and_catches_crossing_runoff() {
    let sweep = SweepTriangle::new(
        Vec3::ZERO,
        Vec3::new(0.0, 0.04, 1.0),
        Vec3::new(0.1, 0.04, 1.0),
        false,
    )
    .unwrap();
    assert!(sweep.contains(Vec3::new(0.045, 0.1, 0.5)));
    assert!(!sweep.contains(Vec3::new(0.09, 0.1, 0.5)));
    assert!(sweep.crosses(Vec3::new(0.045, 0.1, 1.1), Vec3::new(0.045, 0.1, 0.2)));
    assert!(!sweep.crosses(Vec3::new(0.2, 0.1, 1.1), Vec3::new(0.2, 0.1, 0.2)));
    assert!(!sweep.contains(Vec3::new(0.045, 0.4, 0.5)));
    assert!(!sweep.crosses(Vec3::NAN, Vec3::ZERO));
}

#[test]
fn a_wipe_leaves_brief_sheen_then_rewets_gradually_without_a_frame_rate_dependency() {
    assert!(advance_wetness(WIPED_FILM, 0.1, 0.1) < 0.0);
    let after_two_seconds = advance_wetness(WIPED_FILM, 0.1, 2.0);
    assert!(after_two_seconds > 0.1 && after_two_seconds < 0.2);
    let mut stepped = WIPED_FILM;
    for _ in 0..120 {
        stepped = advance_wetness(stepped, 0.1, 1.0 / 60.0);
    }
    assert!((stepped - after_two_seconds).abs() < 1e-5);
    assert_eq!(advance_wetness(0.0, -0.025, 2.0), 0.0);
    assert_eq!(advance_wetness(WIPED_FILM, -0.025, 2.0), 0.0);
    assert_eq!(encode_wetness(0.0), 8);
    assert!(encode_wetness(WIPED_FILM) < 8);
    assert_eq!(encode_wetness(2.0), 255);
}

/// The pre-scanline box scan, kept as the reference: `wipe` must agree with it
/// cell for cell (the scanline clip only skips cells whose coverage is zero).
/// Oracle for the scanline clip only — it shares `sweep_misses` and the
/// `wet <= 0.004` skip with `wipe`, so it does not vouch for those.
fn wipe_box_reference(
    wet: &mut [f32],
    points: &[Vec3],
    bounds: [f32; 4],
    previous: [Vec3; 2],
    current: [Vec3; 2],
) -> bool {
    if previous[0]
        .distance_squared(current[0])
        .max(previous[1].distance_squared(current[1]))
        < 1e-8
    {
        return false;
    }
    if sweep_misses(previous, current, bounds) {
        return false;
    }
    let lo3 = previous[0].min(previous[1]).min(current[0]).min(current[1]) - Vec3::splat(0.1);
    let hi3 = previous[0].max(previous[1]).max(current[0]).max(current[1]) + Vec3::splat(0.1);
    let lo = pane_pixel(lo3, bounds)
        .floor()
        .clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    let hi = pane_pixel(hi3, bounds)
        .ceil()
        .clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    let triangles = [
        SweepTriangle::new(previous[0], previous[1], current[1], bounds[2] < 0.0),
        SweepTriangle::new(previous[0], current[1], current[0], bounds[2] < 0.0),
    ];
    let cell = if bounds[2] < 0.0 { Vec3::Y } else { Vec3::X } / (SIZE as f32 * bounds[2].abs())
        + Vec3::Z / (SIZE as f32 * bounds[3]);
    let filters = triangles
        .each_ref()
        .map(|t| t.as_ref().map(|t| t.edge_filter(cell)));
    let mut water = 0.0;
    for y in lo.y as usize..=hi.y as usize {
        for x in lo.x as usize..=hi.x as usize {
            let i = y * SIZE + x;
            if points[i].is_finite() && wet[i] > 0.004 {
                let coverage = triangles
                    .iter()
                    .zip(&filters)
                    .filter_map(|(t, f)| Some(t.as_ref()?.coverage(points[i], (*f)?)))
                    .sum::<f32>()
                    .min(1.0);
                water += (wet[i] - 0.004) * coverage;
                wet[i] = if coverage >= 1.0 {
                    WIPED_FILM
                } else {
                    wet[i] + (WIPED_FILM - wet[i]) * coverage
                };
            }
        }
    }
    if water > 0.0 {
        if let Some(plane) = triangles.iter().flatten().next() {
            push_water(
                wet,
                points,
                bounds,
                (previous, current),
                plane.normal,
                water,
                true,
            );
        }
    }
    water > 0.0
}

#[test]
fn scanline_wipe_matches_the_box_scan() {
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 40) as f32) / (1u64 << 24) as f32
        }
        fn range(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * self.next()
        }
    }
    let mut rng = Lcg(0x5eed_1234);
    for side in [false, true] {
        let bounds = if side {
            [0.0, 0.0, -1.0, 1.0]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };
        let point = |u: f32, v: f32, depth: f32| {
            if side {
                Vec3::new(depth, u, v)
            } else {
                Vec3::new(u, depth, v)
            }
        };
        // Production points are cell centres (`film_points_in_cab` samples at
        // `(index + 0.5) / SIZE`), so the grid here is too: `pane_pixel` of a point
        // in row `y` is `y + 0.5`, the convention the scanline clip relies on.
        let points: Vec<Vec3> = (0..SIZE * SIZE)
            .map(|i| {
                let (x, y) = ((i % SIZE) as f32, (i / SIZE) as f32);
                if (x as usize * 7 + y as usize * 13) % 37 == 0 {
                    Vec3::NAN
                } else {
                    point((x + 0.5) / SIZE as f32, (y + 0.5) / SIZE as f32, 0.0)
                }
            })
            .collect();
        let base_wet: Vec<f32> = (0..SIZE * SIZE).map(|_| rng.range(-0.04, 1.6)).collect();
        for case in 0..80 {
            let ends: [Vec3; 4] = std::array::from_fn(|_| {
                if case % 10 == 9 {
                    // Near-stationary sliver: the degenerate-clip fallback path.
                    point(
                        rng.range(0.2, 0.8),
                        rng.range(0.2, 0.8),
                        rng.range(-0.01, 0.01),
                    )
                } else {
                    point(
                        rng.range(-0.2, 1.2),
                        rng.range(-0.2, 1.2),
                        rng.range(-0.05, 0.05),
                    )
                }
            });
            let (previous, current) = if case % 10 == 9 {
                // A sub-pixel sliver: a blade a fraction of a cell long moving a
                // fraction of a cell sideways. Its pixel-space determinant
                // (length × height ≈ 0.026 × 0.13 px²) is under the clip's 0.01
                // threshold, so this exercises the box-scan fallback — while the
                // travel (0.001 m) stays above `wipe`'s 1e-8 early-out.
                let (u, v, d) = (
                    rng.range(0.3, 0.7),
                    rng.range(0.3, 0.7),
                    rng.range(-0.01, 0.01),
                );
                let blade = |du: f32, dv: f32| point(u + du, v + dv, d);
                (
                    [blade(0.0, 0.0), blade(0.0, 0.0002)],
                    [blade(0.001, 0.0), blade(0.001, 0.0002)],
                )
            } else {
                ([ends[0], ends[1]], [ends[2], ends[3]])
            };
            let mut scanned = base_wet.clone();
            let mut boxed = base_wet.clone();
            let got = wipe(&mut scanned, &points, bounds, previous, current, true);
            let want = wipe_box_reference(&mut boxed, &points, bounds, previous, current);
            assert_eq!(got, want, "side={side} case={case}");
            if let Some(i) = scanned.iter().zip(&boxed).position(|(a, b)| a != b) {
                let ndiff = scanned.iter().zip(&boxed).filter(|(a, b)| a != b).count();
                let maxdiff = scanned
                    .iter()
                    .zip(&boxed)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max);
                let first_big = scanned
                    .iter()
                    .zip(&boxed)
                    .position(|(a, b)| (a - b).abs() > 0.01);
                panic!(
                    "side={side} case={case} first diff at pixel ({}, {}) scanned={} boxed={} ndiff={ndiff} maxdiff={maxdiff} first_big={first_big:?} prev={previous:?} curr={current:?}",
                    i % SIZE,
                    i / SIZE,
                    scanned[i],
                    boxed[i]
                );
            }
        }
    }
}

#[test]
fn a_blade_at_any_slant_has_its_whole_ridge_ahead_of_it() {
    let bounds = [0.0, 0.0, 1.0, 1.0];
    let points: Vec<_> = (0..SIZE * SIZE)
        .map(|i| {
            let (x, y) = ((i % SIZE) as f32 + 0.5, (i / SIZE) as f32 + 0.5);
            Vec3::new(x / SIZE as f32, 0.0, y / SIZE as f32)
        })
        .collect();
    let blade = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [0.1, 0.45].map(|r| Vec3::new(0.5 + cos * r, 0.0, 0.5 + sin * r))
    };
    for angle in (0..360).step_by(5) {
        for turn in [-0.4, 0.4] {
            let (previous, current) = (blade(angle as f32), blade(angle as f32 + turn));
            let motion = [current[0] - previous[0], current[1] - previous[1]];
            let mut wet = vec![0.0; SIZE * SIZE];
            push_water(
                &mut wet,
                &points,
                bounds,
                (previous, current),
                Vec3::Y,
                1.0,
                true,
            );
            let mut ridge = 0;
            for (p, w) in points.iter().zip(&wet) {
                let distance = ridge_distance(*p, current, motion, Vec3::Y).unwrap_or(0.0);
                if (0.0091..0.0179).contains(&distance) {
                    assert!(*w > 1.0, "{angle} degrees, {turn}: a gap at {p}");
                    ridge += 1;
                }
            }
            assert!(ridge > 20, "{angle} degrees: {ridge} cells");
        }
    }
}

#[test]
fn collected_water_moves_down_or_with_airflow_without_moving_pinned_beads() {
    let points: Vec<_> = (0..SIZE * SIZE)
        .map(|i| {
            Vec3::new(
                (i % SIZE) as f32 / SIZE as f32,
                0.0,
                (i / SIZE) as f32 / SIZE as f32,
            )
        })
        .collect();
    let source = SIZE * 64 + 64;
    let mut scratch = Vec::new();
    for (velocity, neighbour) in [(-Vec3::Z, source - SIZE), (Vec3::X, source + 1)] {
        let mut wet = vec![0.5; SIZE * SIZE];
        wet[source] = 1.6;
        let before = wet.iter().sum::<f32>();
        drain_water(
            &mut wet,
            &points,
            [0.0, 0.0, 1.0, 1.0],
            velocity,
            0.5 / SIZE as f32,
            &mut scratch,
        );
        assert!((wet[source] - 1.3).abs() < 1e-5);
        assert!((wet[neighbour] - 0.8).abs() < 1e-5);
        assert!((wet.iter().sum::<f32>() - before).abs() < 0.01);
    }
    let mut wet = vec![0.5; SIZE * SIZE];
    drain_water(
        &mut wet,
        &points,
        [0.0, 0.0, 1.0, 1.0],
        -Vec3::Z,
        10.0,
        &mut scratch,
    );
    assert!(wet.iter().all(|w| *w == 0.5));
    wet[0] = 1.6;
    let before = wet.iter().sum::<f32>();
    drain_water(
        &mut wet,
        &points,
        [0.0, 0.0, 1.0, 1.0],
        -Vec3::Z,
        10.0,
        &mut scratch,
    );
    assert!(wet.iter().sum::<f32>() < before);
    assert!(wet.iter().all(|w| w.is_finite() && *w >= 0.0 && *w <= 2.0));
}

#[test]
fn combined_mesh_contact_follows_the_blade_instead_of_the_arm() {
    let mut points = Vec::new();
    for i in 0..120 {
        let t = i as f32 / 119.0;
        points.push(Vec3::new(t, 0.0, 0.5));
        points.push(Vec3::new(t, 0.01, 0.5));
        points.push(Vec3::new(0.5 + t * 0.5, 0.02, 0.5 - t * 0.4));
    }
    let ends = combined_blade_ends(&points).unwrap();
    assert!(ends[0].distance(ends[1]) > 0.98);
    assert!(ends.iter().all(|p| (p.z - 0.5).abs() < 0.01));
}

#[test]
fn a_combined_mesh_finds_the_blade_even_when_it_is_not_named_an_arm() {
    let mut points = Vec::new();
    for i in 0..120 {
        let t = i as f32 / 119.0;
        points.push(Vec3::new(t, 0.0, 0.5));
        points.push(Vec3::new(t, 0.01, 0.5));
    }
    // The arm is long enough to pull the whole mesh's principal axis off the rubber.
    for i in 0..240 {
        let t = i as f32 / 239.0;
        points.push(Vec3::new(0.5 + t * 0.4, 0.02, 0.5 - t * 0.6));
    }
    let plain = blade_ends(&points).unwrap();
    assert!((plain[0].z - plain[1].z).abs() > 0.15);
    let ends = combined_blade_ends(&points).unwrap();
    assert!(ends[0].distance(ends[1]) > 0.98);
    assert!(ends.iter().all(|p| (p.z - 0.5).abs() < 0.01));
}

#[test]
fn only_the_blades_traversed_strip_is_cleared_in_both_directions() {
    let start = [Vec3::new(0.0, 0.03, 0.0), Vec3::new(0.0, 0.03, 1.0)];
    let end = start.map(|p| p + Vec3::X * 0.4);
    let data = MeshData {
        positions: vec![Vec3::ZERO, Vec3::X, Vec3::Z, Vec3::X + Vec3::Z],
        indices: vec![0, 1, 2, 1, 3, 2],
        ranges: vec![(0, 6, 0)],
        ..Default::default()
    };
    let (points, bounds) = film_points(&data, 0).unwrap();
    for (from, to) in [(start, end), (end, start)] {
        let mut wet = vec![1.0; SIZE * SIZE];
        assert!(wipe(&mut wet, &points, bounds, from, to, true));
        for (&p, &wet) in points.iter().zip(&wet) {
            if p.x < 0.4 - 0.5 / SIZE as f32 {
                assert!(wet <= 0.004, "{p:?}: {wet}");
            } else if p.x > 0.435 || (to == start && p.x > 0.4 + 0.5 / SIZE as f32) {
                assert_eq!(wet, 1.0, "{p:?}");
            }
        }
        if to == end {
            assert!(points.iter().zip(&wet).any(|(p, w)| p.x > 0.4 && *w > 1.0));
        }
    }
    let mut wet = vec![1.0; SIZE * SIZE];
    wipe(
        &mut wet,
        &points,
        bounds,
        end,
        start.map(|p| p + Vec3::X * 0.2),
        true,
    );
    assert!(points.iter().zip(&wet).any(|(p, w)| p.x < 0.2 && *w > 1.0));
    assert!(wet.iter().all(|w| *w <= 2.0));
    let mut dry = vec![0.0; SIZE * SIZE];
    assert!(!wipe(&mut dry, &points, bounds, start, end, true));
    assert!(dry.iter().all(|w| *w == 0.0));
    let mut wet = vec![0.6; SIZE * SIZE];
    assert!(!wipe(&mut wet, &points, bounds, start, start, true));
    assert!(wet.iter().all(|w| *w == 0.6));
    let off_glass = start.map(|p| p - Vec3::Y * 0.3);
    wipe(
        &mut wet,
        &points,
        bounds,
        off_glass,
        off_glass.map(|p| p + Vec3::X * 0.4),
        true,
    );
    assert!(wet.iter().all(|w| *w == 0.6));
}

#[test]
fn pooled_water_becomes_runoff_and_stays_in_the_bank_if_capacity_is_full() {
    let bounds = [0.0, 0.0, 1.0, 1.0];
    let mut points = vec![Vec3::NAN; SIZE * SIZE];
    let i = SIZE * 64 + 64;
    points[i] = Vec3::new(0.5, 0.0, 0.5);
    let mut wet = vec![0.0; SIZE * SIZE];
    let mut drops = Drops::new(Vec2::ONE, 0.0, 1);
    wet[i] = 1.8;
    release_runoff(&mut wet, &points, bounds, &mut drops, -Vec2::Y * 0.12);
    assert_eq!(wet[i], WIPED_FILM);
    assert_eq!(drops.drops.len(), 1);
    assert!((drops.drops[0].water - 0.8 * 20000.0 / (SIZE * SIZE) as f32).abs() < 1e-5);
    assert!(drops.drops[0].velocity.y < 0.0);
    // Fill all 128 slots with drops away from this bank: excess must remain there.
    let mut full = Drops::new(Vec2::splat(2.0), 1.0, 2);
    let extra = Drops::new(Vec2::splat(2.0), 1.0, 3);
    let remaining = 128 - full.drops.len();
    full.drops.extend(extra.drops.into_iter().take(remaining));
    for drop in &mut full.drops {
        drop.pos = Vec2::ZERO;
    }
    wet[i] = 1.8;
    release_runoff(&mut wet, &points, bounds, &mut full, -Vec2::Y * 0.12);
    assert_eq!(wet[i], 1.8);
}

#[test]
fn fresh_rain_is_carried_and_leaves_film_on_subsequent_strokes() {
    let data = MeshData {
        positions: vec![Vec3::ZERO, Vec3::X, Vec3::Z, Vec3::X + Vec3::Z],
        indices: vec![0, 1, 2, 1, 3, 2],
        ranges: vec![(0, 6, 0)],
        ..Default::default()
    };
    let (points, bounds) = film_points(&data, 0).unwrap();
    let low = [Vec3::new(0.0, 0.03, 0.2), Vec3::new(1.0, 0.03, 0.2)];
    let high = low.map(|p| p + Vec3::Z * 0.4);
    let mut wet = vec![0.0; SIZE * SIZE];
    for (from, to) in [(low, high), (high, low), (low, high)] {
        // Fresh arrivals after a previously cleared pane: much less than saturation.
        wet.fill(0.03);
        assert!(wipe(&mut wet, &points, bounds, from, to, true));
        assert!(
            points
                .iter()
                .zip(&wet)
                .any(|(p, w)| { (0.25..0.55).contains(&p.z) && *w == WIPED_FILM })
        );
        let direction = (to[0].z - from[0].z).signum();
        assert!(
            points
                .iter()
                .zip(&wet)
                .any(|(p, w)| { (p.z - to[0].z) * direction > 0.0 && *w > 1.0 })
        );
    }
}

#[test]
fn masks_use_geometry_when_texture_coordinates_repeat() {
    let data = MeshData {
        positions: vec![Vec3::ZERO, Vec3::X, Vec3::Z, Vec3::X + Vec3::Z],
        indices: vec![0, 1, 2, 1, 3, 2],
        ranges: vec![(0, 6, 0)],
        uvs: vec![Vec2::ZERO; 4],
        ..Default::default()
    };
    let (points, bounds) = film_points(&data, 0).unwrap();
    assert_eq!(bounds, [0.0, 0.0, 1.0, 1.0]);
    assert!(points.iter().all(|p| p.is_finite()));
    assert!(points[0].x < 0.01 && points[SIZE * SIZE - 1].x > 0.99);
    assert!(film_points(&data, 1).is_none());
}

#[test]
fn side_panes_use_longitudinal_coordinates_and_keep_the_map_in_the_cab() {
    let data = MeshData {
        positions: vec![
            Vec3::ZERO,
            Vec3::Y * 10.0,
            Vec3::Z,
            Vec3::Y * 10.0 + Vec3::Z,
        ],
        indices: vec![0, 1, 2, 1, 3, 2],
        ranges: vec![(0, 6, 0)],
        ..Default::default()
    };
    let (points, bounds) = film_points_in_cab(&data, 0, Some(Vec3::Y * 8.0)).unwrap();
    assert!(bounds[2] < 0.0);
    assert!(
        points
            .iter()
            .all(|p| p.is_finite() && p.y > 6.2 && p.y < 9.8)
    );
    let p = points[SIZE * SIZE / 2];
    assert_eq!(pane_depth(p, bounds), 0.0);
    assert!((pane_pixel(p, bounds).y - (SIZE / 2) as f32 - 0.5).abs() < 1e-4);
}

#[test]
fn diagonal_blade_contact_uses_its_long_axis() {
    let axis = Vec3::new(0.6, 0.0, 0.8);
    let points = [
        axis * -0.4,
        axis * 0.4,
        axis * -0.4 + Vec3::Y * 0.02,
        axis * 0.4 + Vec3::Y * 0.02,
    ];
    let ends = blade_ends(&points).unwrap();
    assert!((ends[0].distance(ends[1]) - 0.8).abs() < 1e-4);
    assert!(ends.iter().all(|p| (p.y - 0.01).abs() < 1e-4));
}

#[test]
fn manual_snow_removal_works_without_procedural_rain_masks() {
    let mut wipers = WindowWipers {
        blades: Vec::new(),
        films: Vec::new(),
        snow_panes: vec![SnowPane {
            mesh: 0,
            slot: 0,
            rain: 1,
            snow: 2,
            under: false,
        }],
        time: 0.0,
        mobile: Vec::new(),
        mesh_cache: Vec::new(),
        snow_pane_cover: 1.0,
    };
    let pane = &wipers.snow_panes[0];
    assert_eq!((pane.material(false), pane.material(true)), (2, 1));
    assert_eq!(pane.snow_share(wipers.snow_pane_cover), 1.0);
    wipers.clear_snow();
    // cleared glass shows nothing in the frost, not the film's water drops, and the snow
    // comes back little by little
    let pane = &wipers.snow_panes[0];
    assert_eq!(pane.material(false), 2);
    assert_eq!(pane.snow_share(wipers.snow_pane_cover), 0.0);
    assert_eq!(pane.snow_share(0.3), 0.3);
    assert!(wipers.textures().next().is_none());
    assert_eq!(wipers.materials().collect::<Vec<_>>(), [2]);
}

#[test]
fn wetness_mask_uploads_only_changed_rows() {
    // (every pixel on the pane)
    let points: Vec<(u16, u16, u16)> = (0..SIZE).map(|y| (y as u16, 0, SIZE as u16)).collect();
    let mut wet = vec![0.5; SIZE * SIZE];
    let mut pixels = [7, 9, 128, encode_wetness(0.5)].repeat(SIZE * SIZE);
    let mut local = false;
    assert_eq!(
        update_wetness_pixels(&mut pixels, &points, &wet, 0.5, &mut local),
        None,
    );
    wet[SIZE * 12 + 4] = 0.0;
    wet[SIZE * 15 + 9] = 1.0;
    assert_eq!(
        update_wetness_pixels(&mut pixels, &points, &wet, 0.5, &mut local),
        Some([0, 11, SIZE as u32, 6]),
    );
    assert!(local);
    assert!(pixels.chunks_exact(4).all(|p| p[0] == 7 && p[1] == 9));
    assert_eq!(
        update_wetness_pixels(&mut pixels, &points, &wet, 0.5, &mut local),
        None,
    );
    assert_eq!(
        update_wetness_pixels(&mut pixels, &points, &wet, 0.75, &mut local),
        Some([0, 0, SIZE as u32, SIZE as u32]),
    );
    // off the pane (no span) a pixel takes the uniform wetness, whatever `wet` holds
    let half: Vec<(u16, u16, u16)> = (0..SIZE)
        .map(|y| (y as u16, 0, (SIZE / 2) as u16))
        .collect();
    wet[SIZE * 20 + SIZE - 1] = 0.0;
    assert!(update_wetness_pixels(&mut pixels, &half, &wet, 0.75, &mut local).is_some());
    let off = (SIZE * 20 + SIZE - 1) * 4;
    assert_eq!(pixels[off + 3], encode_wetness(0.75));
    assert_eq!(
        update_wetness_pixels(&mut pixels, &half, &wet, 0.75, &mut local),
        None,
        "nothing changed since"
    );
}

#[test]
fn the_wiped_fields_edge_has_no_steps() {
    // the lower half of the mask is off the pane and must not bleed in
    let spans: Vec<(u16, u16, u16)> = (0..SIZE / 2).map(|y| (y as u16, 0, SIZE as u16)).collect();
    let mut wet = vec![9.0; SIZE * SIZE];
    for y in 0..SIZE / 2 {
        for x in 0..SIZE {
            wet[y * SIZE + x] = if x < 40 + y / 8 { 0.0 } else { 1.0 };
        }
    }
    let soft = soften(&spans, &wet);
    for y in 0..SIZE / 2 {
        let row = &soft[y * SIZE..(y + 1) * SIZE];
        assert_eq!((row[20], row[100]), (0.0, 1.0));
        assert!(row.windows(2).all(|w| (w[1] - w[0]).abs() <= 0.5));
    }
}

#[test]
fn texture_rain_only_at_low_or_by_the_legacy_override() {
    for quality in 0..=2 {
        for texture_rain in [false, true] {
            assert_eq!(
                procedural_wipers_enabled(quality, texture_rain),
                quality > 0 && !texture_rain
            );
        }
    }
}

/// A pane of glass 2 m ahead (or behind, `y` below 0), drawn from the side `front` points to.
fn pane_facing(y: f32, front: Vec3, one_sided: bool) -> MeshData {
    let positions = vec![
        Vec3::new(-1.0, y, 0.0),
        Vec3::new(1.0, y, 0.0),
        Vec3::new(1.0, y, 1.0),
        Vec3::new(-1.0, y, 1.0),
    ];
    let indices = if front.y < 0.0 {
        vec![0, 2, 1, 0, 3, 2]
    } else {
        vec![0, 1, 2, 0, 2, 3]
    };
    MeshData {
        positions,
        indices,
        ranges: vec![(0, 6, 0)],
        one_sided,
        ..Default::default()
    }
}

fn under(panes: &[(MeshData, glam::Mat4)]) -> Vec<bool> {
    let points: Vec<_> = panes
        .iter()
        .map(|(data, _)| film_points(data, 0).unwrap())
        .collect();
    let transforms: Vec<_> = panes.iter().map(|p| p.1).collect();
    let layers: Vec<Layer> = panes
        .iter()
        .zip(&points)
        .enumerate()
        .map(|(k, ((data, to_vehicle), (points, bounds)))| {
            let faces = glass_faces(data, 0, *to_vehicle, bounds[2] < 0.0);
            (k, points.as_slice(), *bounds, faces)
        })
        .collect();
    under_layers(&layers, &transforms)
}

#[test]
fn a_layer_hides_only_what_is_seen_from_its_own_side() {
    let still = glam::Mat4::IDENTITY;
    let (ahead, back) = (Vec3::Y, -Vec3::Y);
    // the outer face at 2.02 m, the inner one at 2.00 m: (its front, one-sided)
    for (outer, inner, expected) in [
        // two faces of one glass: each side sees its own (#5020)
        ((ahead, true), (back, true), [false, false]),
        ((back, true), (ahead, true), [false, false]),
        // both seen from the same side, or from both: once, on the outer one (the EN92)
        ((ahead, true), (ahead, true), [false, true]),
        ((back, true), (back, true), [false, true]),
        ((ahead, false), (ahead, false), [false, true]),
        ((ahead, false), (back, true), [false, true]),
        ((ahead, false), (ahead, true), [false, true]),
        // only the inner one is seen from both sides: it carries the snow
        ((ahead, true), (ahead, false), [true, false]),
        ((back, true), (ahead, false), [true, false]),
    ] {
        for y in [2.0f32, -2.0] {
            let side = y.signum();
            let panes = [
                (pane_facing(y + 0.02 * side, outer.0 * side, outer.1), still),
                (pane_facing(y, inner.0 * side, inner.1), still),
            ];
            assert_eq!(under(&panes), expected, "{outer:?} over {inner:?} at {y}");
        }
    }
    // level layers: the first listed, unless only the second can hide the other
    let level = |a: bool, b: bool| {
        under(&[
            (pane_facing(2.0, ahead, a), still),
            (pane_facing(2.0, ahead, b), still),
        ])
    };
    assert_eq!(level(true, true), [false, true]);
    assert_eq!(level(true, false), [true, false]);
    assert_eq!(level(false, true), [false, true]);
}

#[test]
fn the_side_of_a_glass_follows_its_mesh_into_the_vehicle() {
    let faces = |data: &MeshData, m| glass_faces(data, 0, m, false);
    let out = pane_facing(2.0, Vec3::Y, true);
    assert_eq!(faces(&out, glam::Mat4::IDENTITY), 1.0);
    // turned about and set at the rear it still faces out; moved behind, it faces in
    assert_eq!(
        faces(&out, glam::Mat4::from_rotation_z(std::f32::consts::PI)),
        1.0
    );
    assert_eq!(
        faces(&out, glam::Mat4::from_translation(Vec3::Y * -4.0)),
        -1.0
    );
    // a mirrored mesh is not culled, nor is a two-sided one
    assert_eq!(
        faces(&out, glam::Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0))),
        0.0
    );
    assert_eq!(
        faces(&pane_facing(2.0, Vec3::Y, false), glam::Mat4::IDENTITY),
        0.0
    );
    // both faces of the glass in one slot
    let mut both = out.clone();
    both.indices.extend([0, 2, 1, 0, 3, 2]);
    both.ranges = vec![(0, 12, 0)];
    assert_eq!(faces(&both, glam::Mat4::IDENTITY), 0.0);
}
