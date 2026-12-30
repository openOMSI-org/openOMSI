//! Driving with the mouse, as Omsi.exe does: the cursor's place across the window is the
//! steering, from the middle up the throttle and down the brake (`app_events/frame/controls.rs`
//! applies them every frame).

/// OMSI's mouse steering (Omsi.exe 0x6f4284..0x6f447b): the cursor's place across the whole
/// window is the steering from full left to full right lock, divided by the speed in tens of
/// km/h once the bus is faster than 10 km/h (going backwards counts as standing). At 50 km/h
/// the same movement of the hand turns the wheels a fifth as far: the wheel "gets heavier".
/// The mouse's point may lie past the window's edges (app_impl/mouse_grab.rs): the caller
/// holds the result at the full lock.
pub(crate) fn mouse_steering(cursor_x: f32, width: f32, kmh: f32) -> f32 {
    let x = 2.0 * cursor_x / width.max(1.0) - 1.0;
    x / (kmh / 10.0).max(1.0)
}

/// How much of the way to the cursor the mouse's wheel and pedals leave behind this frame:
/// for `fade` seconds after the mouse steering was switched on they ease towards it (half
/// the way every `fade`), then within ~60 ms - the cursor comes in bursts, and taken as it
/// came the wheel moved in steps. Without `smooth` (#1092) they are where the cursor says at
/// once, as Omsi.exe sets the curvature and the pedals from it every frame.
pub(crate) fn mouse_follow(fade: f32, dt: f32, smooth: bool) -> f32 {
    if fade > 0.0 {
        (-std::f32::consts::LN_2 / fade * dt).exp()
    } else if smooth {
        (-dt / 0.06).exp()
    } else {
        0.0
    }
}

/// A mouse pedal's place for the cursor `input` of the way from the middle of the window to
/// its edge. `strength` above 1 reaches the floor sooner (2: half way); below 1 the start is
/// softer but the edge is still the floor - it used to stop the pedal at `strength`, and with
/// it below 1 the bus never had its full throttle (nor a script its kickdown at exactly 1).
/// The last few per cent are the pedal's end, as a wheel's pedal (`pedal_ends`): a cursor let
/// go a few pixels short of the edge, or one that left the window there (a free cursor's last
/// report before the edge), read 0.99 and the engine never had its full load.
pub(crate) fn mouse_pedal_target(input: f32, strength: f32) -> f32 {
    let input = input.clamp(0.0, 1.0);
    let strength = strength.clamp(0.25, 4.0);
    let v = if strength >= 1.0 {
        (input * strength).min(1.0)
    } else {
        input.powf(1.0 / strength)
    };
    omsi_input::pedal::pedal_ends(v)
}

/// A mouse pedal following the cursor, `k` of the way left behind each frame. The last bit
/// is snapped: in f32 the easing stops one step short of the target (1 - 6e-8 at 60 fps), and
/// the stock gearbox scripts kick down only at a throttle of exactly 1 - the cursor at the top
/// edge never gave it.
pub(crate) fn mouse_pedal(current: f32, target: f32, k: f32) -> f32 {
    let v = target + (current - target) * k;
    if (v - target).abs() < 1e-4 { target } else { v }
}

#[cfg(test)]
mod tests {
    use super::{mouse_follow, mouse_pedal, mouse_pedal_target, mouse_steering};

    /// The mouse's wheel eases after the cursor by default; with the smoothing off it is where
    /// the cursor says the same frame, as in OMSI (#1092) - only the first second after
    /// switching the mouse steering on still eases, whichever it is.
    #[test]
    fn the_wheel_follows_the_cursor_at_once_without_smoothing() {
        let dt = 1.0 / 60.0;
        let k = mouse_follow(0.0, dt, true);
        assert!(k > 0.7 && k < 0.8, "{k}");
        assert_eq!(mouse_follow(0.0, dt, false), 0.0);
        assert_eq!(mouse_pedal(0.3, 0.9, mouse_follow(0.0, dt, false)), 0.9);
        let steer = 0.9 + (0.3 - 0.9) * mouse_follow(0.0, dt, false);
        assert_eq!(steer, 0.9);
        for smooth in [true, false] {
            let k = mouse_follow(1.0, dt, smooth);
            assert!((k - 0.5f32.powf(dt)).abs() < 1e-6, "{smooth}: {k}");
        }
    }

    #[test]
    fn the_mouse_pedal_reaches_the_floor() {
        for fps in [30.0f32, 60.0, 144.0] {
            let k = (-(1.0 / fps) / 0.06f32).exp();
            let (mut t, mut b) = (0.0, 1.0);
            for _ in 0..(fps as usize) {
                t = mouse_pedal(t, 1.0, k);
                b = mouse_pedal(b, 0.0, k);
            }
            // exactly: the kickdown compares the throttle with 1
            assert_eq!(t, 1.0, "{fps} fps");
            assert_eq!(b, 0.0, "{fps} fps");
        }
        // on the way it still eases
        let k = (-(1.0 / 60.0f32) / 0.06).exp();
        let t = mouse_pedal(0.0, 1.0, k);
        assert!(t > 0.2 && t < 0.3, "{t}");
    }

    #[test]
    fn mouse_pedal_strength_moves_the_full_pedal_threshold() {
        assert_eq!(mouse_pedal_target(0.5, 1.0), 0.5);
        assert_eq!(mouse_pedal_target(0.5, 2.0), 1.0);
        assert_eq!(mouse_pedal_target(1.0, 2.0), 1.0);
        // softer: less at the start, but the edge of the window is still the floor
        assert_eq!(mouse_pedal_target(0.5, 0.5), 0.25);
        assert_eq!(mouse_pedal_target(1.0, 0.5), 1.0);
    }

    /// The cursor a few pixels short of the top edge (or a free cursor that left the window
    /// there) is the floor: at 0.99 the engine never had its full load, nor the gearbox
    /// scripts their kickdown, which they ask at exactly 1.
    #[test]
    fn the_last_bit_of_the_mouse_pedal_is_the_floor() {
        for strength in [0.5, 0.75, 1.0, 1.5] {
            assert_eq!(mouse_pedal_target(0.99, strength), 1.0, "{strength}");
            assert_eq!(mouse_pedal_target(0.01, strength), 0.0, "{strength}");
        }
        assert_eq!(mouse_pedal_target(0.9, 1.0), 0.9);
    }

    #[test]
    fn the_mouse_steers_less_the_faster_the_bus() {
        let w = 1600.0;
        // standing and slow: the whole width is the whole lock
        assert_eq!(mouse_steering(0.0, w, 0.0), -1.0);
        assert_eq!(mouse_steering(1600.0, w, 5.0), 1.0);
        assert_eq!(mouse_steering(800.0, w, 0.0), 0.0);
        assert!((mouse_steering(1200.0, w, 10.0) - 0.5).abs() < 1e-6);
        // faster: divided by the speed in tens of km/h
        assert!((mouse_steering(1200.0, w, 50.0) - 0.1).abs() < 1e-6);
        assert!((mouse_steering(1600.0, w, 100.0) - 0.1).abs() < 1e-6);
        // backwards like standing
        assert!((mouse_steering(1200.0, w, -20.0) - 0.5).abs() < 1e-6);
        // it moves smoothly: no step anywhere across the window
        let mut last = mouse_steering(0.0, w, 30.0);
        for px in 1..=1600 {
            let s = mouse_steering(px as f32, w, 30.0);
            assert!((s - last).abs() < 0.001, "step at {px}");
            last = s;
        }
    }
}
