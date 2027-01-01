use super::{App, BusId, DVec3, OnFoot};
use crate::app_impl::vehicle_in_reach;
use crate::humans::placed_bus_id;
use crate::player::{ClickTarget, Player};
use glam::Vec3;

pub(crate) struct PlacedHit {
    pub(crate) uid: u64,
    pub(crate) target: ClickTarget,
    pub(crate) label: Option<String>,
    pub(crate) dist: f32,
    pub(crate) inside: bool,
}

pub(crate) fn is_inside_placed(view: &str, on_foot: Option<&OnFoot>, uid: u64) -> bool {
    view == "foot"
        && on_foot.and_then(|f| f.seat.map(|s| s.0).or(f.inside.map(|i| i.0)))
            == Some(BusId::Ai(placed_bus_id(uid)))
}

pub(crate) fn drag_placed(placed: &mut [Player], uid: u64, dx: f32, dy: f32) {
    if let Some(q) = placed.iter_mut().find(|q| q.uid == uid) {
        q.drag(dx, dy);
    }
}

impl App {
    pub(crate) fn inside_placed_uid(&self) -> Option<u64> {
        let BusId::Ai(bus) = self.foot_bus().filter(|_| self.view == "foot")? else {
            return None;
        };
        self.session
            .placed
            .iter()
            .find(|q| placed_bus_id(q.uid) == bus)
            .map(|q| q.uid)
    }

    pub(crate) fn own_bus_beats(&self, o: DVec3, d: Vec3, spread: f32, dist: f32) -> bool {
        if self.view == "foot" && !self.foot_reaches_bus() {
            return false;
        }
        let Some(p) = self.player.as_ref() else {
            return false;
        };
        p.pick_control_in(o, d, spread, self.view == "outside", !self.cam.in_cab)
            .is_some_and(|(_, _, t)| t <= dist)
    }

    pub(crate) fn placed_control_at_ray(
        &self,
        o: DVec3,
        d: Vec3,
        spread: f32,
    ) -> Option<PlacedHit> {
        let blocked = self.vr_active()
            && self.input.mouse_drive
            && matches!(self.view.as_str(), "driver" | "pax");
        if self.session.placed.is_empty()
            || self.view == "free"
            || blocked
            || (self.view == "foot" && self.net.inside_remote.is_some())
        {
            return None;
        }
        let inside_uid = self.inside_placed_uid();
        let mut inside_block = None;
        if let Some(uid) = inside_uid {
            let q = self.session.placed.iter().find(|q| q.uid == uid)?;
            if let Some((target, label, dist)) = q.pick_control_in(o, d, spread, false, false) {
                return Some(PlacedHit {
                    uid,
                    target,
                    label,
                    dist,
                    inside: true,
                });
            }
            inside_block = q.body_hit(o, d);
        }
        let hit = self
            .session
            .placed
            .iter()
            .filter(|q| inside_uid != Some(q.uid) && vehicle_in_reach(&q.vehicle, o))
            .filter_map(|q| {
                let (target, label, dist) = q.pick_control_in(o, d, spread, true, true)?;
                Some(PlacedHit {
                    uid: q.uid,
                    target,
                    label,
                    dist,
                    inside: false,
                })
            })
            .min_by(|a, b| a.dist.total_cmp(&b.dist))?;
        let occluded = inside_block.is_some_and(|t| t < hit.dist)
            || self
                .player
                .as_ref()
                .and_then(|p| p.body_hit(o, d))
                .is_some_and(|t| t < hit.dist)
            || self
                .session
                .placed
                .iter()
                .filter(|q| {
                    q.uid != hit.uid && inside_uid != Some(q.uid) && vehicle_in_reach(&q.vehicle, o)
                })
                .any(|q| q.body_hit(o, d).is_some_and(|t| t < hit.dist));
        (!occluded).then_some(hit)
    }

    pub(crate) fn placed_hover(
        &self,
        ray: Option<(DVec3, Vec3, f32)>,
        own_hand: bool,
    ) -> Option<PlacedHit> {
        let (o, d, spread) = ray?;
        if own_hand && matches!(self.view.as_str(), "driver" | "pax") {
            return None;
        }
        self.placed_control_at_ray(o, d, spread)
            .filter(|hit| hit.inside || !own_hand || !self.own_bus_beats(o, d, spread, hit.dist))
    }

    pub(crate) fn placed_bus_click(&mut self) -> bool {
        self.cursor_ray_now()
            .is_some_and(|(o, d, s)| self.placed_bus_click_at(o, d, s))
    }

    pub(crate) fn placed_bus_click_at(&mut self, o: DVec3, d: Vec3, spread: f32) -> bool {
        let Some(hit) = self.placed_control_at_ray(o, d, spread) else {
            return false;
        };
        if !hit.inside && self.own_bus_beats(o, d, spread, hit.dist) {
            return false;
        }
        self.release_placed_bus(false, false);
        if let Some(p) = self.player.as_mut() {
            p.release();
        }
        let Some(q) = self.session.placed.iter_mut().find(|q| q.uid == hit.uid) else {
            return false;
        };
        (q.occlude_controls, q.drawn_outside) = (!hit.inside, !hit.inside);
        self.input.drag_delta = (0.0, 0.0);
        q.click_target(hit.target);
        (self.input.pressed_placed, self.input.dragging) = (Some(hit.uid), true);
        true
    }

    pub(crate) fn release_placed_bus(&mut self, keeping: bool, precise: bool) -> bool {
        let Some(uid) = self.input.pressed_placed.take() else {
            return false;
        };
        let (dx, dy) = std::mem::take(&mut self.input.drag_delta);
        if let Some(q) = self.session.placed.iter_mut().find(|q| q.uid == uid) {
            if dx != 0.0 || dy != 0.0 {
                q.drag(dx, dy);
            }
            match (keeping, precise) {
                (true, _) => q.release_keeping(),
                (false, true) => q.release_precise(),
                _ => q.release(),
            }
        }
        self.input.dragging = false;
        true
    }

    pub(crate) fn placed_bus_wheel(&mut self, amount: f32) -> bool {
        self.cursor_ray_now()
            .is_some_and(|(o, d, s)| self.placed_bus_wheel_at(o, d, s, amount))
    }

    pub(crate) fn placed_bus_wheel_at(
        &mut self,
        o: DVec3,
        d: Vec3,
        spread: f32,
        amount: f32,
    ) -> bool {
        let Some(hit) = self
            .placed_control_at_ray(o, d, spread)
            .filter(|h| matches!(h.target, ClickTarget::Bus(_)))
        else {
            return false;
        };
        let Some(q) = self.session.placed.iter_mut().find(|q| q.uid == hit.uid) else {
            return false;
        };
        (q.occlude_controls, q.drawn_outside) = (!hit.inside, !hit.inside);
        q.wheel(o, d, spread, amount);
        true
    }
}

#[cfg(test)]
mod tests;
