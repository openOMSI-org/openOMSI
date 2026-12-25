//! A dead zone for each axis the settings can give one to (#1344).

use super::Func;

/// An old pedal whose potentiometer trembles at rest wants its own dead zone, while the wheel
/// is smooth, and the other way round (#1344).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Zones {
    pub steer: Option<f32>,
    pub throttle: Option<f32>,
    pub brake: Option<f32>,
    pub throttlebrake: Option<f32>,
    pub clutch: Option<f32>,
}

impl Zones {
    pub const MAX: f32 = 0.3;

    pub fn parse(s: &str) -> Zones {
        let mut z = Zones::default();
        for part in s.split(';') {
            let Some((name, v)) = part.split_once('=') else {
                continue;
            };
            let Ok(v) = v.trim().replace(',', ".").parse::<f32>() else {
                continue;
            };
            if !v.is_finite() {
                continue;
            }
            let v = v.clamp(0.0, Self::MAX);
            match name.trim().to_ascii_lowercase().as_str() {
                "steer" | "steering" | "wheel" => z.steer = Some(v),
                "throttle" | "gas" => z.throttle = Some(v),
                "brake" => z.brake = Some(v),
                "throttlebrake" => z.throttlebrake = Some(v),
                "clutch" => z.clutch = Some(v),
                _ => {}
            }
        }
        z
    }

    pub fn write(&self) -> String {
        let mut out: Vec<String> = Vec::new();
        for (name, v) in [
            ("steer", self.steer),
            ("throttle", self.throttle),
            ("brake", self.brake),
            ("throttlebrake", self.throttlebrake),
            ("clutch", self.clutch),
        ] {
            if let Some(v) = v {
                out.push(format!("{name}={}", trim_zone(v.clamp(0.0, Self::MAX))));
            }
        }
        out.join(";")
    }

    pub fn get(&self, axis: &str) -> Option<f32> {
        match axis {
            "steer" => self.steer,
            "throttle" => self.throttle,
            "brake" => self.brake,
            "throttlebrake" => self.throttlebrake,
            "clutch" => self.clutch,
            _ => None,
        }
    }

    /// The setting's text with `axis` given `v` (None: the general zone again); the other
    /// parts stay as they were written, unknown ones too.
    pub fn with(spec: &str, axis: &str, v: Option<f32>) -> String {
        let mut parts: Vec<String> = spec
            .split(';')
            .map(str::trim)
            // (a part is this axis's when it alone gives the axis a zone, whatever it is called)
            .filter(|p| !p.is_empty() && Zones::parse(p).get(axis).is_none())
            .map(str::to_string)
            .collect();
        if let Some(v) = v {
            parts.push(format!("{axis}={}", trim_zone(v.clamp(0.0, Self::MAX))));
        }
        parts.join(";")
    }

    pub fn of(&self, f: Func, all: f32) -> f32 {
        let own = match f {
            Func::Steering => self.steer,
            Func::Throttle => self.throttle,
            Func::Brake => self.brake,
            Func::Clutch => self.clutch,
            Func::ThrottleBrake => self.throttlebrake,
            Func::LookX | Func::LookY => None,
        };
        own.unwrap_or(all).clamp(0.0, Self::MAX)
    }
}

fn trim_zone(v: f32) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

pub fn axis_zone(v: f32, f: Func, dz: f32) -> f32 {
    let dz = dz.clamp(0.0, Zones::MAX);
    match f {
        Func::ThrottleBrake => v.signum() * ((v.abs() - dz).max(0.0) / (1.0 - dz)),
        _ => ((v + 1.0 - 2.0 * dz).max(0.0) / (1.0 - dz)) - 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::Zones;

    #[test]
    fn one_axis_is_changed_and_the_rest_kept() {
        let spec = "gas=0.1; brake=0.08;leftover=zzz";
        let with = Zones::with(spec, "throttle", Some(0.2));
        assert_eq!(with, "brake=0.08;leftover=zzz;throttle=0.2");
        assert_eq!(Zones::parse(&with).get("throttle"), Some(0.2));
        assert_eq!(
            Zones::with(&with, "throttle", None),
            "brake=0.08;leftover=zzz"
        );
        assert_eq!(Zones::with("", "steer", Some(0.0)), "steer=0");
    }
}
