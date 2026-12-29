/// Update and return `(was, now)` for a Linux/macOS hat axis keyed by `(name, guid)`.
pub(super) fn step_hat_state(
    hats: &mut Vec<(String, Option<String>, [i8; 8])>,
    name: &str,
    guid: Option<&str>,
    axis: usize,
    value: f32,
) -> (i8, i8) {
    let k = match hats
        .iter()
        .position(|(n, g, _)| n == name && g.as_deref() == guid)
    {
        Some(k) => k,
        None => {
            hats.push((name.to_string(), guid.map(str::to_string), [0; 8]));
            hats.len() - 1
        }
    };
    let now = if value > 0.5 {
        1
    } else if value < -0.5 {
        -1
    } else {
        0
    };
    let was = std::mem::replace(&mut hats[k].2[axis], now);
    (was, now)
}

/// A hat's directions in the order of `HAT_BUTTONS`.
pub(super) const D_PAD: [gilrs::Button; 4] = [
    gilrs::Button::DPadUp,
    gilrs::Button::DPadRight,
    gilrs::Button::DPadDown,
    gilrs::Button::DPadLeft,
];

/// The directions (places in `D_PAD`) let go and pressed as a hat's axis goes from `was` to `now`.
pub(super) fn hat_directions(axis: usize, was: i8, now: i8) -> impl Iterator<Item = (usize, bool)> {
    let direction = move |v: i8| match (axis % 2 == 1, v) {
        (true, -1) => Some(0),
        (false, 1) => Some(1),
        (true, 1) => Some(2),
        (false, -1) => Some(3),
        _ => None,
    };
    [(was, false), (now, true)]
        .into_iter()
        .filter(move |_| was != now)
        .filter_map(move |(v, down)| Some((direction(v)?, down)))
}

#[cfg(test)]
mod tests {
    use super::{D_PAD, hat_directions, step_hat_state};
    use crate::controllers::hat_axis;
    use gilrs::Button::{DPadDown, DPadLeft, DPadRight, DPadUp};

    #[test]
    fn a_hat_is_the_d_pad_of_a_gamepad() {
        // (evdev's ABS_HAT0X and ABS_HAT0Y; the up/down one comes turned round when mapped)
        let (x, y) = (0x3_0010, 0x3_0011);
        let mut hats = Vec::new();
        let mut presses = Vec::new();
        for (code, value) in [(y, 1.0), (x, 1.0), (y, 0.0), (x, -1.0), (x, 0.0), (y, -1.0)] {
            let (axis, value) = hat_axis(code, value, code == y).unwrap();
            let (was, now) = step_hat_state(&mut hats, "Gamepad", None, axis, value);
            presses.extend(hat_directions(axis, was, now).map(|(d, down)| (D_PAD[d], down)));
        }
        let want = [
            (DPadUp, true),
            (DPadRight, true),
            (DPadUp, false),
            (DPadRight, false),
            (DPadLeft, true),
            (DPadLeft, false),
            (DPadDown, true),
        ];
        assert_eq!(presses, want);
    }

    #[test]
    fn same_named_pads_keep_independent_hat_state() {
        let mut hats = Vec::new();
        assert_eq!(
            step_hat_state(&mut hats, "Gamepad", Some("guid-1"), 0, 1.0),
            (0, 1)
        );
        assert_eq!(
            step_hat_state(&mut hats, "Gamepad", Some("guid-2"), 0, 1.0),
            (0, 1)
        );
        assert_eq!(
            step_hat_state(&mut hats, "Gamepad", Some("guid-1"), 0, 0.0),
            (1, 0)
        );
        assert_eq!(
            step_hat_state(&mut hats, "Gamepad", Some("guid-2"), 0, 1.0),
            (1, 1)
        );
        assert_eq!(hats.len(), 2);
    }
}
