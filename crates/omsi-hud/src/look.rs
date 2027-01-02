//! The look of the panels over the picture, their motion on the road and their places.

pub const SPARK_FRAMES: usize = 120;

pub const PLACE_KEYS: [&str; 3] = ["info_at", "timetable_at", "perf_at"];

/// A panel's place as shares of the room left beside and above it; `None`: its own place.
pub type Place = Option<[f32; 2]>;

pub fn read_place(text: &str) -> Place {
    let (x, y) = text.split_once(',')?;
    let share = |v: &str| v.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    Some([share(x)?.clamp(0.0, 1.0), share(y)?.clamp(0.0, 1.0)])
}

pub fn place_text(place: Place) -> String {
    place.map_or(String::new(), |[x, y]| format!("{x:.3},{y:.3}"))
}

/// The place of a panel of `size` whose top left corner is dragged to `at`.
pub fn place_at(at: [f32; 2], size: [f32; 2], screen: (f32, f32)) -> Place {
    let share = |p: f32, room: f32| {
        if room > 0.0 {
            (p / room).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    Some([
        share(at[0], screen.0 - size[0]),
        share(at[1], screen.1 - size[1]),
    ])
}

/// The settings `hud_style` (glass or classic), `info_bar_detail` (the bar's second row),
/// `hud_delay_box` (the delay on a solid plate), `developer_mode` and [`PLACE_KEYS`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudLook {
    pub glass: bool,
    pub detailed: bool,
    pub delay_box: bool,
    pub developer: bool,
    pub places: [Place; 3],
}

impl Default for HudLook {
    fn default() -> Self {
        Self {
            glass: true,
            detailed: true,
            delay_box: false,
            developer: false,
            places: [None; 3],
        }
    }
}

impl HudLook {
    pub fn read(&mut self, key: &str, value: &str) {
        if let Some(k) = PLACE_KEYS.iter().position(|p| *p == key) {
            self.places[k] = read_place(value);
            return;
        }
        match key {
            "hud_style" => self.glass = !value.eq_ignore_ascii_case("classic"),
            _ => self.detailed = !value.eq_ignore_ascii_case("simple"),
        }
    }

    /// The look as it is drawn: a screen with touch controls and a headset (not `flat`) keep the
    /// classic one and their own places.
    pub fn on_screen(self, flat: bool) -> Self {
        Self {
            glass: self.glass && flat,
            places: if flat { self.places } else { [None; 3] },
            ..self
        }
    }
}

impl std::fmt::Display for HudLook {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let style = if self.glass { "glass" } else { "classic" };
        let detail = if self.detailed { "detailed" } else { "simple" };
        write!(f, "hud_style={style}\ninfo_bar_detail={detail}\n")?;
        writeln!(f, "hud_delay_box={}", self.delay_box as u8)?;
        writeln!(f, "developer_mode={}", self.developer as u8)?;
        let places = PLACE_KEYS.iter().zip(self.places);
        places
            .into_iter()
            .try_for_each(|(key, at)| writeln!(f, "{key}={}", place_text(at)))
    }
}

#[derive(Default)]
pub struct Motion {
    moving: bool,
    pub calm: f32,
    pub fold: f32,
}

impl Motion {
    pub fn step(&mut self, speed: f32, stop_distance: Option<f64>, dt: f32) {
        self.moving = speed > if self.moving { 3.0 } else { 12.0 };
        let near = stop_distance.is_some_and(|d| d < 150.0);
        let ease = |v: f32, on: bool| (v + (if on { dt } else { -dt }) / 0.4).clamp(0.0, 1.0);
        self.calm = ease(self.calm, self.moving);
        self.fold = ease(self.fold, self.moving && !near);
    }

    // (in sixteenths, as the texts fade: each step is a texture)
    pub fn opacity(&self) -> f32 {
        1.0 - (self.calm * 4.0).round() / 16.0
    }

    pub fn rows(&self, most: usize) -> usize {
        let most = most.max(1);
        1 + ((most - 1) as f32 * (1.0 - self.fold)).round() as usize
    }
}

/// The curve of the last frames' times (`last`, the newest first) under a scale of `top`.
pub fn spark_pixels(last: &[f32], top: f32, w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut rgba = [rgb[0], rgb[1], rgb[2], 0].repeat((w * h) as usize);
    let at = |x: u32| {
        let back = ((w - 1 - x) as usize * SPARK_FRAMES) / w as usize;
        last.get(back)
            .map(|t| (h as f32 - 1.5) * (1.0 - (t / top).min(1.0)) + 0.75)
    };
    for x in 0..w {
        let Some(y) = at(x) else { continue };
        let before = x.checked_sub(1).and_then(at).unwrap_or(y);
        let (from, to) = (y.min(before) - 0.6, y.max(before) + 0.6);
        for row in 0..h {
            let cover = (to.min(row as f32 + 1.0) - from.max(row as f32)).clamp(0.0, 1.0);
            rgba[((row * w + x) * 4 + 3) as usize] = (cover * 200.0) as u8;
        }
    }
    rgba
}

pub fn dot_pixels(n: u32, c: [u8; 4]) -> Vec<u8> {
    let half = n as f32 * 0.5;
    (0..n * n)
        .flat_map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5 - half, (i / n) as f32 + 0.5 - half);
            let cover = (half - x.hypot(y) + 0.5).clamp(0.0, 1.0);
            [c[0], c[1], c[2], (c[3] as f32 * cover) as u8]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stops_close_on_the_road_and_open_near_the_next_one() {
        let mut m = Motion::default();
        assert_eq!((m.rows(6), m.opacity()), (6, 1.0));
        m.step(8.0, None, 1.0);
        assert_eq!(m.rows(6), 6, "still pulling away");
        m.step(40.0, Some(600.0), 1.0);
        assert_eq!((m.rows(6), m.opacity()), (1, 0.75));
        m.step(8.0, Some(400.0), 1.0);
        assert_eq!(m.rows(6), 1, "slow traffic is still the road");
        m.step(40.0, Some(100.0), 1.0);
        assert_eq!((m.rows(6), m.opacity()), (6, 0.75));
        m.step(0.0, None, 1.0);
        assert_eq!((m.rows(6), m.opacity()), (6, 1.0));
        assert_eq!(m.rows(0), 1);
    }

    #[test]
    fn the_curve_rises_with_a_slow_frame() {
        let mut last = [0.01; SPARK_FRAMES];
        last[0] = 0.033;
        let px = spark_pixels(&last, 0.033, 96, 14, [255; 3]);
        let alpha = |x: usize, y: usize| px[(y * 96 + x) * 4 + 3];
        assert!(alpha(95, 1) > 0 && alpha(10, 1) == 0);
        assert!((8..12).any(|y| alpha(10, y) > 100));
    }

    #[test]
    fn a_dragged_panel_stays_on_the_screen_and_is_kept() {
        let screen = (1600.0, 900.0);
        let at = place_at([700.0, 400.0], [200.0, 100.0], screen);
        assert_eq!(at, Some([0.5, 0.5]));
        assert_eq!(read_place(&place_text(at)), at);
        let off = place_at([-50.0, 2000.0], [200.0, 100.0], screen);
        assert_eq!(off, Some([0.0, 1.0]));
        let too_wide = place_at([10.0, 10.0], [1700.0, 100.0], screen);
        assert_eq!(too_wide.unwrap()[0], 0.0);
        assert_eq!((read_place(""), read_place("x,1")), (None, None));
        assert_eq!(place_text(None), "");
    }
}
