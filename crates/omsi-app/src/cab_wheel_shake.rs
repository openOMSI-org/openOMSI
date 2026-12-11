//! The steering wheel in the cab shaken as a force feedback wheel is (#3555): with the
//! mouse, the keys or a wheel without a motor the jolts of the road and the scripts'
//! shaking (`FF_Vib_Amp`, `FF_Vib_Period`) went nowhere, and the cab felt dead. The same
//! signals the force feedback is made of turn the wheel in the cab a little, for the eye
//! only (`VehicleInstance::cab_wheel_shake`).

/// How far `FF_Vib_Amp` 1 turns the cab wheel either way at full strength (degrees).
const VIB_DEG: f32 = 2.5;
/// How far the hardest jolt kicks it (degrees).
const BUMP_DEG: f32 = 4.0;
/// A jolt's kick rings at this rate (Hz) and dies away at this rate (1/s), as the force
/// feedback's does.
const BUMP_HZ: f32 = 6.5;
const BUMP_DECAY: f32 = 9.0;

/// The shaking's own clock and the last jolt.
#[derive(Debug, Default, Clone)]
pub(crate) struct WheelShake {
    t: f32,
    kick: f32,
    kick_age: f32,
}

impl WheelShake {
    /// The cab wheel's turn this frame (degrees): the scripts' shaking (`vib_amp` 0..1,
    /// `vib_period` hundredths of a second) and a jolt (`bump` 0..1, as the force feedback
    /// takes it), at `strength` (Settings: 0 off, 1 as designed, up to 2). Nothing while
    /// nobody drives.
    pub(crate) fn step(
        &mut self,
        on: bool,
        (vib_amp, vib_period): (f32, f32),
        bump: f32,
        strength: f32,
        dt: f32,
    ) -> f32 {
        if !on || strength <= 0.0 {
            *self = Self::default();
            return 0.0;
        }
        let dt = dt.clamp(0.0, 0.1);
        self.t += dt;
        self.kick_age += dt;
        let ringing = self.kick * (-self.kick_age * BUMP_DECAY).exp();
        let bump = bump.clamp(0.0, 1.0);
        if bump > ringing {
            self.kick = bump;
            self.kick_age = 0.0;
        }
        let tau = std::f32::consts::TAU;
        let period = (vib_period * 0.01).max(0.02);
        let vib = vib_amp.clamp(0.0, 1.0) * VIB_DEG * (tau * self.t / period).sin();
        let kick = self.kick.sqrt()
            * BUMP_DEG
            * (tau * self.kick_age * BUMP_HZ).cos()
            * (-self.kick_age * BUMP_DECAY).exp();
        (vib + kick) * strength.min(2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut WheelShake, vib: (f32, f32), bump: f32, strength: f32, secs: f32) -> f32 {
        let mut most = 0.0f32;
        for k in 0..(secs / 0.01) as usize {
            let b = if k == 0 { bump } else { 0.0 };
            most = most.max(s.step(true, vib, b, strength, 0.01).abs());
        }
        most
    }

    #[test]
    fn the_cab_wheel_shakes_with_the_scripts_and_the_jolts() {
        let mut s = WheelShake::default();
        // off, or nobody driving: still
        assert_eq!(s.step(true, (1.0, 10.0), 1.0, 0.0, 0.01), 0.0);
        assert_eq!(s.step(false, (1.0, 10.0), 1.0, 1.0, 0.01), 0.0);
        // the scripts' shaking: up to its amplitude, twice as far at strength 2
        let one = run(&mut s, (1.0, 10.0), 0.0, 1.0, 1.0);
        // (sampled every 10 ms of a 100 ms swing: the peaks are met within 5 %)
        assert!(one > 0.9 * VIB_DEG && one <= VIB_DEG, "{one}");
        let two = run(&mut WheelShake::default(), (1.0, 10.0), 0.0, 2.0, 1.0);
        assert!((two - 2.0 * one).abs() < 1e-3, "{two}");
        // a jolt kicks it and dies away
        let mut s = WheelShake::default();
        let kick = run(&mut s, (0.0, 0.0), 1.0, 1.0, 0.05);
        assert!(kick > BUMP_DEG * 0.5, "{kick}");
        let later = run(&mut s, (0.0, 0.0), 0.0, 1.0, 1.0);
        assert!(
            s.step(true, (0.0, 0.0), 0.0, 1.0, 0.01).abs() < 0.01,
            "{later}"
        );
    }
}
