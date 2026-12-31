//! The interface's colours for players who see some of them alike (the `colour_vision`
//! setting, #5344). What the screens say with a colour - late, early, on time, a warning, slow
//! traffic - goes through [`shown`], which gives a colour the player tells from the others, as
//! light as the one it stands for, so that it reads on the same grounds. Only the interface:
//! the picture of the world is not touched.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vision {
    /// openOMSI's own colours.
    Off,
    /// Red and green look alike: red becomes a deep orange, amber a yellow, green a grey.
    RedGreen,
    /// Blue and green look alike, and yellow and pink: green becomes a grey.
    BlueYellow,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Vision {
    /// The setting's value (`red_green`, `blue_yellow`); anything else is off.
    pub fn from_setting(v: &str) -> Vision {
        match v.trim().to_ascii_lowercase().as_str() {
            "red_green" => Vision::RedGreen,
            "blue_yellow" => Vision::BlueYellow,
            _ => Vision::Off,
        }
    }

    pub fn setting(self) -> &'static str {
        match self {
            Vision::Off => "off",
            Vision::RedGreen => "red_green",
            Vision::BlueYellow => "blue_yellow",
        }
    }

    pub fn now() -> Vision {
        match CURRENT.load(Ordering::Relaxed) {
            1 => Vision::RedGreen,
            2 => Vision::BlueYellow,
            _ => Vision::Off,
        }
    }

    /// Use these colours from now on (the settings read or changed).
    pub fn set(self) {
        CURRENT.store(self as u8, Ordering::Relaxed);
    }

    /// `c` as it is drawn: the hues that look alike moved apart, the rest as they are.
    pub fn shown(self, c: Color) -> Color {
        if self == Vision::Off {
            return c;
        }
        let [r, g, b, a] = c.0;
        let (hue, saturation, light) = hsl(r, g, b);
        if saturation < 0.25 {
            return c;
        }
        let [r, g, b] = match (self, hue) {
            (_, 80.0..170.0) => [0.2126 * r + 0.7152 * g + 0.0722 * b; 3],
            (Vision::RedGreen, h) if !(20.0..340.0).contains(&h) => rgb(24.0, 1.0, light),
            (Vision::RedGreen, 20.0..80.0) => rgb(54.0, saturation, light),
            _ => return c,
        };
        Color([r, g, b, a])
    }
}

/// `c` in the colours the player chose.
pub fn shown(c: Color) -> Color {
    Vision::now().shown(c)
}

/// [`shown`] for the 8-bit colours of the game's own overlays.
pub fn shown8(c: [u8; 4]) -> [u8; 4] {
    if Vision::now() == Vision::Off {
        return c;
    }
    let [r, g, b, _] = crate::theme::rgba8(shown(Color::rgba(c[0], c[1], c[2], 1.0)));
    [r, g, b, c[3]]
}

/// Whether what a colour says is to be said by a sign as well.
pub fn signs() -> bool {
    Vision::now() != Vision::Off
}

/// `time`, the time a bus is expected, with a sign when it is late (`+`) or early (`-`): only
/// with one of these settings on, else the colour alone says it.
pub fn signed_time(time: String, delay: f64) -> String {
    match delay {
        _ if !signs() => time,
        d if d > 59.0 => format!("+ {time}"),
        d if d < -59.0 => format!("- {time}"),
        _ => time,
    }
}

fn hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (d, light) = (hi - lo, (hi + lo) * 0.5);
    if d < 1e-4 {
        return (0.0, 0.0, light);
    }
    let sixth = if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (
        sixth * 60.0,
        d / (1.0 - (2.0 * light - 1.0).abs()).max(1e-4),
        light,
    )
}

fn rgb(hue: f32, saturation: f32, light: f32) -> [f32; 3] {
    let chroma = saturation.min(1.0) * light.min(1.0 - light);
    [0.0, 8.0, 4.0].map(|n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        light - chroma * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::rgba8;

    const LATE: Color = Color::hex(0xff453a);
    const ON_TIME: Color = Color::hex(0x2fa84f);
    const SLOW: Color = Color::hex(0xff9f0a);
    const EARLY: Color = Color::hex(0x2f7cf6);

    #[test]
    fn a_setting_is_read_back_as_written() {
        for v in [Vision::Off, Vision::RedGreen, Vision::BlueYellow] {
            assert_eq!(Vision::from_setting(v.setting()), v);
        }
        assert_eq!(Vision::from_setting("whatever"), Vision::Off);
    }

    #[test]
    fn off_changes_nothing_and_blue_and_greys_always_stay() {
        for c in [LATE, ON_TIME, SLOW, EARLY] {
            assert_eq!(Vision::Off.shown(c), c);
        }
        for v in [Vision::RedGreen, Vision::BlueYellow] {
            for c in [EARLY, Color::WHITE, Color::BLACK, Color::hex(0x8e8e93)] {
                assert_eq!(v.shown(c), c);
            }
        }
    }

    #[test]
    fn red_and_green_and_amber_are_told_apart_without_red_against_green() {
        let v = Vision::RedGreen;
        let [r, g, b, _] = rgba8(v.shown(ON_TIME));
        assert!(r == g && g == b, "on time is a grey: {r} {g} {b}");
        // (what is left between them is blue against yellow, and light against dark)
        let [_, late, ..] = rgba8(v.shown(LATE));
        let [_, slow, ..] = rgba8(v.shown(SLOW));
        assert!(
            slow > late + 60,
            "amber is far lighter than red: {slow} {late}"
        );
        assert_eq!(v.shown(LATE.alpha(0.4)).0[3], 0.4);
    }

    #[test]
    fn the_hue_goes_there_and_back() {
        for c in [LATE, ON_TIME, SLOW, EARLY] {
            let (h, s, l) = hsl(c.0[0], c.0[1], c.0[2]);
            for (was, now) in c.0.iter().zip(rgb(h, s, l)) {
                assert!((was - now).abs() < 0.01, "{c:?}");
            }
        }
    }
}
