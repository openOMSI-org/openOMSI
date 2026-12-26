//! What the player made of the on-screen controls of a phone or tablet: where each one is, how
//! big, which are there, and the older look of the wheel and the pedals.

use glam::Vec2;
use std::collections::BTreeMap;

/// Where a control was put: its centre as a share of the screen, and its size against its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub at: Vec2,
    pub size: f32,
}

impl Place {
    pub fn new(at: Vec2, size: f32) -> Place {
        Place {
            at: at.clamp(Vec2::ZERO, Vec2::ONE),
            size: size.clamp(0.6, 2.0),
        }
    }

    /// The centre of a control `size` large (already scaled) on `screen`, all of it on the screen.
    pub fn centre(&self, size: Vec2, screen: Vec2) -> Vec2 {
        inside(self.at * screen, size, screen)
    }
}

/// `at` moved as little as puts a box `size` large round it on `screen`.
pub fn inside(at: Vec2, size: Vec2, screen: Vec2) -> Vec2 {
    let half = size * 0.5;
    at.min(screen - half).max(half)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TouchHud {
    pub classic_wheel: bool,
    pub classic_pedals: bool,
    /// By the control's name: its place, or `None` when taken off the screen. A control not
    /// named here is where the game puts it.
    pub controls: BTreeMap<String, Option<Place>>,
}

impl TouchHud {
    pub const KEYS: [&'static str; 3] = [
        "touch_classic_wheel",
        "touch_classic_pedals",
        "touch_layout",
    ];

    pub fn place(&self, id: &str) -> Option<Place> {
        self.controls.get(id).copied().flatten()
    }

    pub fn removed(&self, id: &str) -> bool {
        self.controls.get(id) == Some(&None)
    }

    /// One of [`Self::KEYS`] as the settings file has it; an entry that cannot be read is left out.
    pub fn set(&mut self, key: &str, value: &str) {
        let on = matches!(value.trim(), "1" | "true");
        match key {
            "touch_classic_wheel" => self.classic_wheel = on,
            "touch_classic_pedals" => self.classic_pedals = on,
            "touch_layout" => {
                self.controls = value.split(';').filter_map(read_control).collect();
            }
            _ => {}
        }
    }

    pub fn value(&self, key: &str) -> String {
        match key {
            "touch_classic_wheel" => (self.classic_wheel as u8).to_string(),
            "touch_classic_pedals" => (self.classic_pedals as u8).to_string(),
            _ => self
                .controls
                .iter()
                .map(|(id, place)| match place {
                    Some(p) => format!("{id}:{:.4},{:.4},{:.2}", p.at.x, p.at.y, p.size),
                    None => format!("{id}:off"),
                })
                .collect::<Vec<_>>()
                .join(";"),
        }
    }

    pub fn to_text(&self) -> String {
        Self::KEYS
            .map(|k| format!("{k}={}\n", self.value(k)))
            .concat()
    }
}

fn read_control(entry: &str) -> Option<(String, Option<Place>)> {
    let (id, place) = entry.trim().split_once(':')?;
    if id.is_empty() {
        return None;
    }
    if place == "off" {
        return Some((id.to_string(), None));
    }
    let n: Vec<f32> = place
        .split(',')
        .map(|v| v.trim().parse().ok().filter(|x: &f32| x.is_finite()))
        .collect::<Option<_>>()?;
    let [x, y, size] = n[..] else { return None };
    Some((id.to_string(), Some(Place::new(Vec2::new(x, y), size))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_comes_back_as_it_was_written() {
        let mut hud = TouchHud {
            classic_pedals: true,
            ..Default::default()
        };
        let horn = Place::new(Vec2::new(0.25, 0.75), 1.5);
        hud.controls.insert("horn".into(), Some(horn));
        hud.controls.insert("map".into(), None);
        let mut read = TouchHud::default();
        for line in hud.to_text().lines() {
            let (k, v) = line.split_once('=').unwrap();
            read.set(k, v);
        }
        assert_eq!(read, hud);
        assert_eq!(read.place("horn"), Some(horn));
        assert!(read.removed("map") && !read.removed("horn") && !read.removed("wheel"));
    }

    #[test]
    fn what_cannot_be_read_is_left_out_and_the_rest_is_held_in_range() {
        let mut hud = TouchHud::default();
        hud.set(
            "touch_layout",
            "a:1,2;b;:off;c:NaN,0,1;d:x,0,1;e:7,-1,99;f:off;",
        );
        assert_eq!(hud.controls.keys().collect::<Vec<_>>(), ["e", "f"]);
        assert_eq!(hud.place("e"), Some(Place::new(Vec2::new(1.0, 0.0), 2.0)));
    }

    #[test]
    fn a_control_stays_on_the_screen_when_the_screen_is_another() {
        let corner = Place::new(Vec2::ONE, 1.0);
        for screen in [Vec2::new(800.0, 360.0), Vec2::new(360.0, 800.0)] {
            let size = Vec2::splat(60.0);
            assert_eq!(corner.centre(size, screen), screen - size * 0.5);
        }
    }
}
