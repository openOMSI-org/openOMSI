use super::*;

impl RigidBody {
    pub fn difflock(&self, axle: usize) -> f32 {
        self.axle_difflock.get(axle).copied().unwrap_or(0.0)
    }

    pub fn set_difflock(&mut self, axle: usize, lock: f32) {
        if !lock.is_finite() {
            return;
        }
        let axles = self.wheel_axle.iter().copied().max().map_or(0, |n| n + 1);
        if axle >= axles {
            return;
        }
        if self.axle_difflock.len() <= axle {
            self.axle_difflock.resize(axle + 1, 0.0);
        }
        self.axle_difflock[axle] = lock.clamp(0.0, 1.0);
    }

    pub fn set_total_mass_kg(&mut self, mass_kg: f32) {
        if !mass_kg.is_finite() {
            return;
        }
        let new_mass = mass_kg.clamp(100.0, 500_000.0);
        let old_mass = self.mass.max(1.0);
        if let Some(u) = self.unloaded.as_mut() {
            let load = (old_mass - u.mass).max(0.0);
            u.mass = (new_mass - load).max(100.0);
            u.body_freq *= (old_mass / new_mass).sqrt();
        }
        self.body_freq *= (old_mass / new_mass).sqrt();
        self.mass = new_mass;
    }

    pub(super) fn apply_difflock_drive(&self, contacts: &mut [Contact]) {
        if self.axle_difflock.is_empty() {
            return;
        }
        for i in 0..contacts.len() {
            let Some(wi) = contacts[i].wheel else {
                continue;
            };
            let Some(&axle) = self.wheel_axle.get(wi) else {
                continue;
            };
            let lock = self.difflock(axle);
            if lock <= 0.0 || !self.wheels[wi].driven {
                continue;
            }
            for j in (i + 1)..contacts.len() {
                let Some(wj) = contacts[j].wheel else {
                    continue;
                };
                if self.wheel_axle.get(wj).copied() != Some(axle) || !self.wheels[wj].driven {
                    continue;
                }
                let (di, dj) = (contacts[i].drive, contacts[j].drive);
                if di * dj <= 0.0 {
                    continue;
                }
                let ci = contacts[i].mu * contacts[i].grip;
                let cj = contacts[j].mu * contacts[j].grip;
                let ei = (di.abs() - ci).max(0.0);
                let ej = (dj.abs() - cj).max(0.0);
                if ei > 0.0 && dj.abs() < cj {
                    let shift = (ei * lock).min(cj - dj.abs()) * di.signum();
                    contacts[i].drive -= shift;
                    contacts[j].drive += shift;
                } else if ej > 0.0 && di.abs() < ci {
                    let shift = (ej * lock).min(ci - di.abs()) * dj.signum();
                    contacts[j].drive -= shift;
                    contacts[i].drive += shift;
                }
                break;
            }
        }
    }

    pub(super) fn apply_difflock_spin(&mut self) {
        if self.axle_difflock.is_empty() {
            return;
        }
        for axle in 0..self.axle_difflock.len() {
            let lock = self.axle_difflock[axle].clamp(0.0, 1.0);
            if lock <= 0.0 {
                continue;
            }
            let mut pair = [None; 2];
            let mut found = 0;
            for (wi, &a) in self.wheel_axle.iter().enumerate() {
                if a == axle && found < 2 {
                    pair[found] = Some(wi);
                    found += 1;
                }
            }
            let [Some(l), Some(r)] = pair else {
                continue;
            };
            let avg = 0.5 * (self.wheels[l].spin + self.wheels[r].spin);
            for wi in [l, r] {
                let w = &mut self.wheels[wi];
                w.spin += (avg - w.spin) * lock;
                w.rpm = w.spin * 60.0 / std::f32::consts::TAU;
            }
        }
    }
}

#[cfg(test)]
#[path = "difflock_tests.rs"]
mod difflock_tests;
