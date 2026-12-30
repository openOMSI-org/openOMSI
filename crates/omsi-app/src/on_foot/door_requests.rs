use super::*;
use omsi_lan::door_requests::{LEASE, REACH};

const SEND_EVERY: f32 = 0.2;

/// Use the cabin position when aboard: the bus may have moved since the walker tick.
fn location(f: &OnFoot, h: &Humans) -> (DVec3, Option<BusId>) {
    let inside = f.seat.map(|s| s.0).or(f.inside.map(|i| i.0));
    let local = f
        .seat
        .and_then(|(bus, seat)| h.seat_stand(bus, seat))
        .or(f.inside.map(|i| i.1));
    let at = inside
        .zip(local)
        .and_then(|(bus, local)| {
            h.last_buses
                .iter()
                .find(|b| b.id == bus)
                .map(|b| b.world(local))
        })
        .unwrap_or(f.pos);
    (at, inside)
}

impl App {
    pub(crate) fn request_passenger_door(&mut self) {
        let target = self
            .session
            .on_foot
            .as_ref()
            .zip(self.session.humans.as_ref())
            .and_then(|(f, h)| {
                if f.transit.is_some() {
                    return None;
                }
                let (at, inside) = location(f, h);
                h.nearest_door_request(at, inside, REACH)
            });
        let Some(target) = target else {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill(
                    "Stand near a bus entry outside, or an exit inside, to request the door",
                    &[],
                ),
                3.0,
            ));
            return;
        };
        if let Some(f) = self.session.on_foot.as_mut() {
            f.door_request = Some(target);
            f.door_request_send = 0.0;
        }
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill(
                if target.exit {
                    "Exit requested at door {}"
                } else {
                    "Entry requested at door {}"
                },
                &[("{}", &(target.index + 1))],
            ),
            3.0,
        ));
    }

    pub(crate) fn tick_passenger_door_request(&mut self, dt: f32) {
        let target = self
            .session
            .on_foot
            .as_ref()
            .zip(self.session.humans.as_ref())
            .and_then(|(f, h)| {
                let request = f.door_request?;
                let (at, inside) = location(f, h);
                (f.transit.is_none()
                    && h.door_request_near(request, at, inside, REACH)
                    && !h.requested_door_open(request))
                .then_some(request)
            });
        let Some(target) = target else {
            if let Some(h) = self.session.humans.as_mut() {
                h.clear_manual_door_request(0);
            }
            if let Some(f) = self.session.on_foot.as_mut() {
                f.door_request = None;
            }
            return;
        };
        let remote = match (target.bus, self.net.lan.as_ref()) {
            (BusId::Ai(id), Some(lan)) => crate::humans::remote_bus_player(id)
                .map(|owner| (owner, "player", 0))
                .or_else(|| {
                    (lan.role == omsi_net::Role::Client && id <= omsi_net::world::MAX_ID as u64)
                        .then_some((1, "ai", id))
                }),
            _ => None,
        };
        if let Some((owner, kind, id)) = remote {
            if let Some(h) = self.session.humans.as_mut() {
                h.clear_manual_door_request(0);
            }
            let Some(f) = self.session.on_foot.as_mut() else {
                return;
            };
            f.door_request_send -= dt.max(0.0);
            if f.door_request_send <= 0.0 {
                f.door_request_send = SEND_EVERY;
                if let Some(lan) = self.net.lan.as_mut() {
                    lan.command(
                        owner,
                        &format!(
                            "pax_request {kind} {id} {} {}",
                            if target.exit { "exit" } else { "entry" },
                            target.index
                        ),
                    );
                }
            }
        } else if let Some(h) = self.session.humans.as_mut() {
            h.set_manual_door_request(0, target, LEASE);
        }
    }
}
