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

#[cfg(test)]
mod tests {
    use super::step_hat_state;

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
