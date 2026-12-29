//! Cruise control (Num0, #3976): it works the pedals the bus's scripts read, as a driver's
//! foot would.

pub(crate) const MIN_KMH: f32 = 5.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cruise {
    pub(crate) kmh: f32,
    /// km/h · s
    integral: f32,
}

impl Cruise {
    pub(crate) fn new(kmh: f32) -> Cruise {
        Cruise { kmh, integral: 0.0 }
    }

    /// One continuous demand drives both pedals: positive is throttle, negative is
    /// brake, and it passes through zero at the target speed. The throttle therefore
    /// feathers down as the bus reaches the target instead of being cut there and
    /// stamped back on a moment later, which rocked the bus (#5008). The brake only
    /// engages once the demand is clearly negative, growing from zero at that point,
    /// so an overspeed is eased rather than braked against in one frame, and the
    /// engine brake and the retarder do the rest.
    pub(crate) fn pedals(&mut self, kmh: f32, dt: f32) -> (f32, f32) {
        if !kmh.is_finite() || !dt.is_finite() || dt <= 0.0 {
            return (0.0, 0.0);
        }
        let err = self.kmh - kmh;
        self.integral = (self.integral + err * dt).clamp(-10.0, 30.0);
        let mut u = 0.08 * err + 0.03 * self.integral;
        // Anti-windup: while the throttle is already saturated, do not pile up more
        // integral, or the bus keeps full throttle well past the target afterwards.
        if u > 1.0 && err > 0.0 {
            self.integral -= err * dt;
            u = 0.08 * err + 0.03 * self.integral;
        }
        let throttle = u.clamp(0.0, 1.0);
        let brake = if u < 0.0 {
            ((-u - 0.05) * 0.5).clamp(0.0, 0.4)
        } else {
            0.0
        };
        (throttle, brake)
    }

    pub(crate) fn overridden(&mut self) {
        self.integral = self.integral.min(0.0);
    }
}

/// The template is translated first: a key with the number in it is in no table.
pub(crate) fn on_text(kmh: f32, tr: impl Fn(&str) -> String) -> String {
    let (key, n) = if kmh < MIN_KMH {
        ("Cruise control works above {} km/h", MIN_KMH)
    } else {
        ("Cruise control: {} km/h", kmh.round())
    };
    tr(key).replace("{}", &(n as i32).to_string())
}

impl super::Player {
    pub(crate) fn toggle_cruise(&mut self) -> String {
        if self.cruise.take().is_some() {
            return omsi_ui::i18n::tr_fill("Cruise control off", &[]);
        }
        let kmh = self.vehicle.physics.velocity_kmh();
        if kmh >= MIN_KMH {
            self.cruise = Some(Cruise::new(kmh.round()));
        }
        omsi_ui::i18n::said(
            on_text(kmh, |key| omsi_ui::tr(key).into_owned()),
            on_text(kmh, str::to_string),
        )
    }

    pub(super) fn cruise_pedals(&mut self, dt: f32, throttle: f32, brake: f32) -> (f32, f32) {
        let Some(c) = self.cruise.as_mut() else {
            return (throttle, brake);
        };
        let kmh = self.vehicle.physics.velocity_kmh();
        match c.with_driver(kmh, dt, throttle, brake, self.axes.brake_key) {
            Some(pedals) => pedals,
            None => {
                self.cruise = None;
                self.cruise_note = Some("Cruise control off".into());
                (throttle, brake)
            }
        }
    }
}

impl Cruise {
    /// A touch of an analog brake within its resting noise is still the driver's: it goes
    /// through and the controller waits rather than winding up against it.
    fn with_driver(
        &mut self,
        kmh: f32,
        dt: f32,
        throttle: f32,
        brake: f32,
        brake_key: bool,
    ) -> Option<(f32, f32)> {
        if brake > 0.05 || brake_key || kmh < 1.0 {
            return None;
        }
        if brake > 0.0 {
            return Some((0.0, brake));
        }
        let (t, b) = self.pedals(kmh, dt);
        if throttle > t {
            self.overridden();
            return Some((throttle, 0.0));
        }
        Some((t, b))
    }
}

#[cfg(test)]
#[path = "cruise_tests.rs"]
mod tests;
