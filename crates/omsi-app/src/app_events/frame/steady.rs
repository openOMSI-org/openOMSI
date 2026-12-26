//! The time a frame gives the simulation where V-sync paces the frames: the screen shows them
//! whole refreshes apart, however unevenly the processor starts them.

/// How many frames the measured means are taken over.
const MEAN_FRAMES: f64 = 128.0;
/// How many frames a difference to the wall clock is paid back over.
const PAY_FRAMES: f64 = 16.0;
/// A frame this many refreshes long gives its time as measured.
const LONG: f64 = 3.5;
/// How far (in refreshes) a step may leave the game's clock from the wall's.
const STRAY: f64 = 1.5;
/// The mean distance to a whole refresh of frames that keep to them (0.25: they do not).
const SPREAD: f64 = 0.24;

#[derive(Default)]
pub(crate) struct SteadySteps {
    /// The screen's reported period (s) while V-sync alone paces the frames.
    pub(crate) refresh: Option<f64>,
    /// The means of a frame's time, its whole refreshes and its distance to them (in refreshes).
    time: f64,
    whole: f64,
    spread: f64,
    /// The frames keep to the reported period.
    on: bool,
    /// Wall clock time not given yet (s; negative: given too early).
    owed: f64,
}

impl SteadySteps {
    /// The step for a frame measured as `raw` seconds.
    pub(crate) fn step(&mut self, raw: f64) -> f64 {
        self.owed += raw;
        let base = self.whole_refreshes(raw).unwrap_or(raw);
        let given = (base + (self.owed - base) / PAY_FRAMES).max(raw * 0.5);
        self.owed -= given;
        given
    }

    /// The time of the refreshes this frame took, or none where the measured time is to be used.
    fn whole_refreshes(&mut self, raw: f64) -> Option<f64> {
        let Some(reported) = self.refresh else {
            (self.time, self.whole, self.spread, self.on) = (0.0, 0.0, 0.0, false);
            return None;
        };
        let taken = raw / reported;
        if taken >= LONG {
            return None;
        }
        self.time += (raw - self.time) / MEAN_FRAMES;
        self.whole += (taken.round() - self.whole) / MEAN_FRAMES;
        self.spread += ((taken - taken.round()).abs() - self.spread) / MEAN_FRAMES;
        let period = self.time / self.whole;
        let off = (period / reported - 1.0).abs();
        self.on =
            self.whole > 0.8 && self.spread < SPREAD && off < if self.on { 0.04 } else { 0.02 };
        let base = (self.owed / period).round().max(1.0) * period;
        (self.on && (self.owed - base).abs() < STRAY * period).then_some(base)
    }
}

#[cfg(test)]
mod tests;
