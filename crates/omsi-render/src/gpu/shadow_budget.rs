use std::time::{Duration, Instant};

pub(crate) struct ShadowBudget {
    level: u8,
    samples: [f64; 8],
    next: usize,
    count: usize,
    pressure: i8,
    last: Option<Instant>,
}

impl Default for ShadowBudget {
    fn default() -> Self {
        Self {
            level: 4,
            samples: [0.0; 8],
            next: 0,
            count: 0,
            pressure: 0,
            last: None,
        }
    }
}

impl ShadowBudget {
    pub(crate) fn level(&self) -> u8 {
        if self
            .last
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            self.level
        } else {
            4
        }
    }

    pub(crate) fn sample(&mut self, ms: f64) {
        if !ms.is_finite() || !(0.0..=1000.0).contains(&ms) {
            return;
        }
        if self
            .last
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
        {
            *self = Self::default();
        }
        self.last = Some(Instant::now());
        self.samples[self.next] = ms;
        self.next = (self.next + 1) % self.samples.len();
        self.count = (self.count + 1).min(self.samples.len());
        if self.count < self.samples.len() {
            return;
        }
        let average = self.samples.iter().sum::<f64>() / self.samples.len() as f64;
        self.pressure = if average > 3.0 {
            (self.pressure.max(0) + 1).min(8)
        } else if average < 1.5 {
            (self.pressure.min(0) - 1).max(-32)
        } else {
            0
        };
        if self.pressure == 8 {
            self.level = self.level.saturating_sub(1).max(1);
            self.pressure = 0;
        } else if self.pressure == -32 {
            self.level = (self.level + 1).min(4);
            self.pressure = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_requires_recent_samples_and_recovers_slowly() {
        let mut b = ShadowBudget::default();
        for _ in 0..14 {
            b.sample(6.0);
        }
        assert_eq!(b.level(), 4);
        b.sample(6.0);
        assert_eq!(b.level(), 3);
        for _ in 0..50 {
            b.sample(6.0);
        }
        assert_eq!(b.level(), 1);
        for _ in 0..20 {
            b.sample(0.0);
        }
        assert_eq!(b.level(), 1);
        for _ in 0..120 {
            b.sample(0.0);
        }
        assert_eq!(b.level(), 4);
    }

    #[test]
    fn noise_invalid_samples_and_stale_results_do_not_reduce_quality() {
        let mut b = ShadowBudget::default();
        for _ in 0..100 {
            b.sample(2.0);
            b.sample(f64::NAN);
            b.sample(-1.0);
        }
        assert_eq!(b.level(), 4);
        for _ in 0..50 {
            b.sample(6.0);
        }
        assert_eq!(b.level(), 1);
        b.last = Some(Instant::now() - Duration::from_secs(3));
        assert_eq!(b.level(), 4);
        b.sample(0.0);
        assert_eq!(b.level(), 4);
        assert_eq!(b.count, 1);
    }
}
