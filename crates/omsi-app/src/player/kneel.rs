use super::*;

/// Some buses come up again when the button is let go before their five seconds are over.
const HELD: f32 = 6.0;

impl Player {
    /// Press the kneeling button `trigger`: one that lowers the bus stays held for a while.
    pub(crate) fn press_kneel(&mut self, trigger: String) {
        self.action(&trigger, true);
        if trigger.contains("down") || trigger.contains("dn") || trigger.ends_with("toggleon") {
            self.kneel_held = Some((trigger, HELD));
        } else {
            self.action(&trigger, false);
        }
    }

    pub(crate) fn release_kneel(&mut self) {
        if let Some((trigger, _)) = self.kneel_held.take() {
            self.action(&trigger, false);
        }
    }

    pub(super) fn tick_kneel(&mut self, dt: f32) {
        if let Some((_, left)) = self.kneel_held.as_mut() {
            *left -= dt;
            if *left <= 0.0 {
                self.release_kneel();
            }
        }
    }
}
