use crate::vehicle::PaintScheme;

const WEATHER_PREFIX: &str = "openomsi-weather:";
const WEATHER_TAGS: &[&str] = &[
    "warm",
    "cold",
    "winter",
    "rain",
    "warm-rain",
    "cold-rain",
    "winter-rain",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Warmth {
    #[default]
    Mild,
    Warm,
    Cold,
}

/// How far (C) the temperature has to pass a warmth band's edge before the clothing changes.
pub const WARMTH_MARGIN: f32 = 1.5;

/// Weather and season conditions that decide which tagged human clothing variant to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClothingConditions {
    warmth: Warmth,
    raining: bool,
    winter: bool,
}

impl ClothingConditions {
    /// Make clothing conditions from the outside temperature, falling rain, and map season.
    pub fn new(temp_c: f32, raining: bool, winter: bool) -> Self {
        let warmth = if temp_c.is_finite() && temp_c <= 5.0 {
            Warmth::Cold
        } else if temp_c.is_finite() && temp_c <= 15.0 {
            Warmth::Warm
        } else {
            Warmth::Mild
        };
        Self {
            warmth,
            raining,
            winter,
        }
    }

    pub fn raining(&self) -> bool {
        self.raining
    }

    /// As `new`, but the temperature has to pass a band's edge by `WARMTH_MARGIN` before
    /// the warmth leaves `previous`'s: a temperature hovering round 5 or 15 C does not dress
    /// the crowd back and forth.
    pub fn after(previous: Self, temp_c: f32, raining: bool, winter: bool) -> Self {
        let mut next = Self::new(temp_c, raining, winter);
        let (cold, warm) = (5.0, 15.0);
        let held = temp_c.is_finite()
            && match (previous.warmth, next.warmth) {
                (Warmth::Cold, Warmth::Warm | Warmth::Mild) => temp_c <= cold + WARMTH_MARGIN,
                (Warmth::Warm, Warmth::Cold) => temp_c > cold - WARMTH_MARGIN,
                (Warmth::Warm, Warmth::Mild) => temp_c <= warm + WARMTH_MARGIN,
                (Warmth::Mild, Warmth::Warm | Warmth::Cold) => temp_c > warm - WARMTH_MARGIN,
                _ => false,
            };
        if held {
            next.warmth = previous.warmth;
        }
        next
    }

    fn preferred_tags(self) -> &'static [&'static str] {
        match (self.warmth, self.raining, self.winter) {
            (Warmth::Cold, true, true) => &[
                "cold-rain",
                "winter-rain",
                "cold",
                "winter",
                "warm-rain",
                "warm",
                "rain",
            ],
            (Warmth::Cold, true, false) => &["cold-rain", "cold", "warm-rain", "warm", "rain"],
            (Warmth::Warm, true, true) => &["winter-rain", "winter", "warm-rain", "warm", "rain"],
            (Warmth::Warm, true, false) => &["warm-rain", "rain", "warm"],
            (Warmth::Mild, true, true) => &["winter-rain", "winter", "rain"],
            (Warmth::Mild, true, false) => &["rain"],
            (Warmth::Cold, false, true) => &["cold", "winter", "warm"],
            (Warmth::Cold, false, false) => &["cold", "warm"],
            (Warmth::Warm, false, true) => &["winter", "warm"],
            (Warmth::Warm, false, false) => &["warm"],
            (Warmth::Mild, false, true) => &["winter"],
            (Warmth::Mild, false, false) => &[],
        }
    }
}

/// The matching weather outfit's 1-based human variant index, if the type has one.
pub fn variant(variants: &[PaintScheme], conditions: ClothingConditions) -> Option<usize> {
    conditions.preferred_tags().iter().find_map(|tag| {
        variants
            .iter()
            .position(|scheme| weather_tag(&scheme.name) == Some(*tag))
            .map(|index| index + 1)
    })
}

/// Whether a CTC item name is reserved for weather clothing, not everyday random selection.
pub fn is_weather_variant(name: &str) -> bool {
    name.trim()
        .get(..WEATHER_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(WEATHER_PREFIX))
}

fn weather_tag(name: &str) -> Option<&'static str> {
    let name = name.trim();
    let tag = name.get(WEATHER_PREFIX.len()..)?;
    name.get(..WEATHER_PREFIX.len())?
        .eq_ignore_ascii_case(WEATHER_PREFIX)
        .then_some(tag.trim())
        .and_then(|tag| {
            WEATHER_TAGS
                .iter()
                .copied()
                .find(|known| tag.eq_ignore_ascii_case(known))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scheme(name: &str) -> PaintScheme {
        PaintScheme {
            name: name.into(),
            dir: PathBuf::new(),
            textures: Vec::new(),
            set_vars: Vec::new(),
        }
    }

    #[test]
    fn classifies_the_issue_temperature_thresholds_inclusively() {
        assert_eq!(
            ClothingConditions::new(15.0, false, false).warmth,
            Warmth::Warm
        );
        assert_eq!(
            ClothingConditions::new(5.0, false, false).warmth,
            Warmth::Cold
        );
        assert_eq!(
            ClothingConditions::new(15.1, false, false).warmth,
            Warmth::Mild
        );
        assert_eq!(
            ClothingConditions::new(5.1, false, false).warmth,
            Warmth::Warm
        );
        assert_eq!(
            ClothingConditions::new(f32::NAN, false, false).warmth,
            Warmth::Mild
        );
    }

    #[test]
    fn selects_the_most_specific_available_weather_outfit() {
        let variants = [
            scheme("OpenOMSI-Weather: Warm"),
            scheme("openomsi-weather:cold-rain"),
            scheme("openomsi-weather:cold"),
            scheme("OpenOMSI-Weather: Rain"),
        ];
        let cold_rain = ClothingConditions::new(3.0, true, false);
        assert_eq!(variant(&variants, cold_rain), Some(2));
        assert_eq!(
            variant(&variants, ClothingConditions::new(15.0, false, false)),
            Some(1)
        );
        assert_eq!(
            variant(&variants, ClothingConditions::new(18.0, true, false)),
            Some(4)
        );
        assert_eq!(
            variant(&variants, ClothingConditions::new(3.0, false, false)),
            Some(3)
        );
        assert_eq!(
            variant(&variants, ClothingConditions::new(18.0, false, false)),
            None
        );
    }

    #[test]
    fn prefers_a_warm_rain_outfit_to_a_dry_warm_outfit_for_cold_rain() {
        let variants = [
            scheme("openomsi-weather:warm"),
            scheme("openomsi-weather:warm-rain"),
        ];
        assert_eq!(
            variant(&variants, ClothingConditions::new(0.0, true, false)),
            Some(2)
        );
    }

    #[test]
    fn falls_back_to_winter_clothing_when_a_cold_rain_set_is_missing() {
        let variants = [
            scheme("openomsi-weather:winter"),
            scheme("openomsi-weather:winter-rain"),
        ];
        assert_eq!(
            variant(&variants, ClothingConditions::new(0.0, true, true)),
            Some(2)
        );
    }

    #[test]
    fn selects_winter_clothing_from_the_map_season_and_warm_clothing_by_temperature() {
        let variants = [
            scheme("openomsi-weather:warm"),
            scheme("openomsi-weather:cold"),
            scheme("openomsi-weather:winter"),
        ];
        assert_eq!(
            variant(&variants, ClothingConditions::new(15.0, false, false)),
            Some(1)
        );
        assert_eq!(
            variant(&variants, ClothingConditions::new(5.0, false, false)),
            Some(2)
        );
        assert_eq!(
            variant(&variants, ClothingConditions::new(20.0, false, true)),
            Some(3)
        );
    }

    /// A temperature hovering round a band's edge keeps the clothing it had.
    #[test]
    fn the_warmth_changes_only_past_the_margin() {
        let cold = ClothingConditions::new(4.0, false, false);
        let warm = ClothingConditions::new(10.0, false, false);
        let mild = ClothingConditions::new(20.0, false, false);
        for t in [5.5, 6.4] {
            assert_eq!(
                ClothingConditions::after(cold, t, false, false),
                cold,
                "{t} C"
            );
        }
        assert_eq!(ClothingConditions::after(cold, 6.6, false, false), warm);
        assert_eq!(ClothingConditions::after(warm, 4.0, false, false), warm);
        assert_eq!(ClothingConditions::after(warm, 3.4, false, false), cold);
        assert_eq!(ClothingConditions::after(warm, 16.0, false, false), warm);
        assert_eq!(ClothingConditions::after(warm, 16.6, false, false), mild);
        assert_eq!(ClothingConditions::after(mild, 14.0, false, false), mild);
        assert_eq!(ClothingConditions::after(mild, 13.4, false, false), warm);
        // (rain is not held here: the people's settle time takes care of it)
        assert!(ClothingConditions::after(warm, 10.0, true, false) != warm);
    }
}
