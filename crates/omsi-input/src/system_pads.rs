//! What the gamepads read from the system itself have in common (gilrs has no Android or iOS
//! backend, and cannot read an Xbox pad on macOS): the numbers of their buttons and axes.

use crate::controllers::Connected;
use gilrs::Button;

/// The buttons by their place in a pad's list; the D-pad comes last.
pub(crate) const BUTTONS: [Button; 16] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::LeftTrigger2,
    Button::RightTrigger2,
    Button::LeftThumb,
    Button::RightThumb,
    Button::Start,
    Button::Select,
    Button::DPadUp,
    Button::DPadRight,
    Button::DPadDown,
    Button::DPadLeft,
];

/// The number `gamectrler.cfg` has for the button: the D-pad's are those of the first hat.
pub(crate) fn number(place: usize) -> usize {
    if place < 12 {
        place
    } else {
        crate::controllers::HAT_BUTTONS + place - 12
    }
}

/// Left stick x and y, right stick x and y (up positive), left and right trigger (-1 at rest).
pub(crate) const AT_REST: [f32; 6] = [0.0, 0.0, 0.0, 0.0, -1.0, -1.0];

/// A button that moved: the pad's name, its place in `BUTTONS`, down.
pub(crate) type Edge = (String, usize, bool);

/// A connected pad as the drive takes it.
pub(crate) struct SystemPad {
    pub name: String,
    pub id: Option<(u16, u16)>,
    /// As `AT_REST` has them; a wheel's as they are: x, y, z, and their rotations.
    pub axes: [f32; 6],
    /// The axes whose place is known, by bit: a wheel's pedal says nothing before it moves.
    pub known: u8,
    /// Not a wheel: it drives without being set up.
    pub gamepad: bool,
}

impl From<SystemPad> for Connected {
    fn from(pad: SystemPad) -> Connected {
        let axes = pad.axes.into_iter().enumerate();
        Connected {
            name: pad.name,
            guid: None,
            hardware_id: pad.id,
            axes: axes.filter(|(k, _)| pad.known & 1 << k != 0).collect(),
            gamepad: pad.gamepad,
            ff: false,
            ff_capable: false,
            buttons: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_dpad_direction_is_numbered_as_the_first_hat() {
        let hat = crate::controllers::HAT_BUTTONS;
        assert_eq!([0, 11, 12, 15].map(super::number), [0, 11, hat, hat + 3]);
    }
}
