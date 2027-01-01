use super::{WINTER_LOOK, WeatherModel};

/// The real seconds thin snow takes to go once nothing falls.
const FADE_SECS: f32 = 25.0;
/// The game's seconds from which a step is a jump of the clock.
const JUMP_SECS: f64 = 600.0;

impl WeatherModel {
    /// How white the ground is to be (0..1). Thin snow costs frames: it is there only while it snows.
    pub(super) fn snow_wanted(&self) -> f32 {
        let snowing = self.precip > 0.05 && self.temp < 1.5;
        if snowing || self.snow_cover >= WINTER_LOOK {
            (self.snow_cover / WINTER_LOOK).min(1.0)
        } else {
            0.0
        }
    }
}

/// The snow cover shown after a step of `game_secs`, `real_secs` of them for the player.
pub(super) fn follow(shown: f32, wanted: f32, game_secs: f64, real_secs: f32) -> f32 {
    if game_secs <= 0.0 {
        return shown;
    }
    if game_secs > JUMP_SECS {
        return wanted;
    }
    let most = real_secs.max(0.0) / FADE_SECS;
    shown + (wanted - shown).clamp(-most, most)
}
