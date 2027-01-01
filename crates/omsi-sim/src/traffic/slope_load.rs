use super::{Lane, LaneKind};

pub const GRAVITY: f32 = 9.81;
pub const BUS_W_PER_KG: f32 = 10.5;
pub const TRUCK_W_PER_KG: f32 = 8.5;
pub const CAR_W_PER_KG: f32 = 40.0;

const MAX_GRADE_SIN: f32 = 0.35;
const MIN_CLIMB_SPEED: f32 = 2.0;
// Must stay above AiState::drive's 0.05 standstill hold threshold.
const MIN_CLIMB_ACCEL: f32 = 0.08;
const MIN_MASS_KG: f32 = 100.0;
const MIN_MASS_RATIO: f32 = 0.25;
const MIN_BRAKE_SHARE: f32 = 0.5;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LoadPhysics {
    pub base_mass_kg: f32,
    pub passenger_mass_kg: f32,
    pub power_w: Option<f32>,
}

impl LoadPhysics {
    pub fn wheel_power_for(
        base_mass_kg: f32,
        is_bus: bool,
        heavy: bool,
        is_bicycle: bool,
    ) -> Option<f32> {
        if is_bicycle || !base_mass_kg.is_finite() || base_mass_kg < MIN_MASS_KG {
            return None;
        }
        let w_per_kg = if is_bus {
            BUS_W_PER_KG
        } else if heavy {
            TRUCK_W_PER_KG
        } else {
            CAR_W_PER_KG
        };
        Some(base_mass_kg * w_per_kg)
    }

    pub fn total_mass_kg(self) -> Option<f32> {
        if !self.base_mass_kg.is_finite() || self.base_mass_kg < MIN_MASS_KG {
            return None;
        }
        let pax = if self.passenger_mass_kg.is_finite() {
            self.passenger_mass_kg.max(0.0)
        } else {
            0.0
        };
        Some(self.base_mass_kg + pax)
    }

    pub fn mass_ratio(self) -> f32 {
        let Some(total) = self.total_mass_kg() else {
            return 1.0;
        };
        if total <= self.base_mass_kg {
            return 1.0;
        }
        (self.base_mass_kg / total).clamp(MIN_MASS_RATIO, 1.0)
    }

    pub fn climb_accel_cap(self, grade_sin: f32, speed: f32) -> Option<f32> {
        let power = self.power_w?;
        let total = self.total_mass_kg()?;
        if !power.is_finite() || power <= 0.0 || !grade_sin.is_finite() || grade_sin <= 0.0 {
            return None;
        }
        let sin_g = grade_sin.clamp(0.0, MAX_GRADE_SIN);
        let v = if speed.is_finite() {
            speed.max(1.0)
        } else {
            1.0
        };
        let raw = (power / total) / v - GRAVITY * sin_g;
        Some(if v < MIN_CLIMB_SPEED {
            raw.max(MIN_CLIMB_ACCEL)
        } else {
            raw
        })
    }

    pub fn downhill_brake(self, base_brake: f32, grade_sin: f32) -> f32 {
        if !grade_sin.is_finite() || grade_sin >= 0.0 {
            return base_brake;
        }
        let sin_g = grade_sin.clamp(-MAX_GRADE_SIN, 0.0);
        (base_brake + GRAVITY * sin_g).max(base_brake * MIN_BRAKE_SHARE)
    }

    pub fn lane_params(self, lane: &Lane, s: f32, accel: f32, decel: f32) -> (f32, f32, f32) {
        if lane.kind != LaneKind::Street {
            return (accel, decel, 0.0);
        }
        let grade = lane.grade_at(s);
        let ratio = self.mass_ratio();
        (
            accel * ratio,
            self.downhill_brake(decel * ratio, grade),
            grade,
        )
    }

    pub fn lane_mass_ratio(self, lane: Option<&Lane>) -> f32 {
        if lane.is_some_and(|l| l.kind == LaneKind::Street) {
            self.mass_ratio()
        } else {
            1.0
        }
    }

    pub fn apply_climb_cap(self, lane: &Lane, grade: f32, speed: f32, acc: f32) -> f32 {
        if lane.kind == LaneKind::Street {
            if let Some(cap) = self.climb_accel_cap(grade, speed) {
                return acc.min(cap);
            }
        }
        acc
    }
}
