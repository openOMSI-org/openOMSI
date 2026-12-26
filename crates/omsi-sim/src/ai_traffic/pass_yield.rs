//! A pass given up, or interrupted for the player's bus driving off.

use super::*;

impl TrafficSim {
    /// Is car `i` still in its lane far enough for an oncoming car to get by, and able to
    /// stop before the obstacle (a car of two and a half metres needs that much of its lane)?
    pub(super) fn can_give_up_pass(&self, i: usize, p: &Passing) -> bool {
        let car = &self.cars[i];
        let st = &car.state;
        let shallow = st.lateral * self.net.oncoming_sign() < p.side - car.half_width - 1.45;
        shallow && st.odometer + pass_stop_distance(st.speed) + 0.4 < p.block
    }

    /// Car `i` moves back in behind what it was going round. Returns its stopping distance (m).
    pub(super) fn give_up_pass(&mut self, i: usize, mut p: Passing) -> f32 {
        let car = &mut self.cars[i];
        let (odo, lat) = (car.state.odometer, car.state.lateral);
        let stop_d = pass_stop_distance(car.state.speed);
        p.aborted = true;
        p.until = odo;
        // (where it would have waited anyway, if it can stop there)
        p.hold = (p.block - car.pass_room).max(odo + stop_d);
        car.passing = Some(p);
        car.state.lateral_target = 0.0;
        car.state.lateral_ramp = (lat, 0.0, odo, (p.block - odo - 0.5).clamp(2.0, 8.0));
        stop_d
    }

    /// A bus driving off while car `i` goes round it: the car stands out there until it is by.
    pub(super) fn let_passed_bus_go(&mut self, i: usize) {
        let car = &self.cars[i];
        let Some(mut p) = car.passing.filter(|p| p.round_player && !p.aborted) else {
            return;
        };
        let st = &car.state;
        let odo = st.odometer;
        if odo >= p.until && !p.waits {
            return;
        }
        let way = (st.way_point(&self.net, 3.0) - st.way_point(&self.net, 0.0))
            .truncate()
            .normalize_or_zero();
        let (mut hold, mut behind) = (false, false);
        for &(centre, heading, half_len, _, speed) in self.player.iter().chain(&self.others_now) {
            let h = heading.to_radians();
            let fwd = DVec2::new(h.sin(), h.cos());
            let rel = centre - car.vehicle.position;
            if way.dot(fwd) < 0.8
                || rel.z.abs() > BODY_LEVEL
                || rel.truncate().perp_dot(fwd).abs() > p.side as f64 + 3.0
            {
                continue;
            }
            let along = rel.truncate().dot(fwd) as f32;
            let (rear, front) = (along - half_len, along + half_len);
            if front < -st.rear || rear > st.front + 40.0 {
                continue;
            }
            let moving = speed > 0.3;
            let closing = (st.speed - speed).max(0.0);
            let room = if p.waits { 3.0 } else { 1.0 } + closing * closing / 5.0;
            if moving && rear - st.front >= room {
                behind = true;
                continue;
            }
            if rear - st.front < room {
                p.until = p
                    .until
                    .max(odo + front + st.rear + 2.0 + speed.clamp(0.0, 3.0));
            }
            hold |= moving && !(front < 0.0 && st.speed > speed + 1.0);
        }
        if hold {
            if !p.waits {
                p.hold = odo + pass_stop_distance(st.speed);
            }
        } else if behind {
            p.until = odo;
        }
        p.waits = hold;
        self.cars[i].passing = Some(p);
    }
}

/// Within what distance (m) a car at `speed` stops that gives up or interrupts a pass.
fn pass_stop_distance(speed: f32) -> f32 {
    speed * speed / (2.0 * 3.5)
}
