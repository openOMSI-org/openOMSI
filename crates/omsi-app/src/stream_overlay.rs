use super::*;
use crate::units::{ClockFormat, Units};
use omsi_plugin::InfoValue;
use omsi_remote::overlay::{Panels, State, Stop, TEXTS, Trip};
use serde_json::json;

const SCRATCH_KJ: f64 = 5.0;

impl App {
    pub(crate) fn frame_stream_overlay(&mut self, dt: f32) {
        let (wanted, port) = (
            self.settings.stream_overlay,
            self.settings.stream_overlay_port,
        );
        self.integrations
            .overlay
            .switch(wanted, port, crate::remote::dir);
        if self.integrations.overlay.address().is_none() {
            return;
        }
        let lang = omsi_sim::vehicle_api::locale();
        if self.integrations.overlay.wants_texts(&lang) {
            let texts = TEXTS.iter().map(|k| (*k, omsi_ui::tr(k).into_owned()));
            self.integrations.overlay.set_texts(&lang, texts);
        }
        // (the events of a paused game wait for the plugins, and would be read again)
        if !self.paused {
            self.overlay_alerts();
        }
        if self.integrations.overlay.due(dt) {
            let state = self.overlay_state();
            self.integrations.overlay.publish(state);
        }
    }

    fn overlay_alerts(&mut self) {
        let overlay = &mut self.integrations.overlay;
        let speed = |kmh: f64| Units::now().speed_text(kmh.abs() as f32);
        for e in &self.integrations.plugin_events {
            use InfoValue::{Num, Text};
            match (e.name, e.args.as_slice()) {
                ("crash", [Num(kj), Num(kmh)]) if *kj >= SCRATCH_KJ => {
                    let force = format!("{kj:.0} kJ");
                    overlay.alert("crash", json!({ "force": force, "speed": speed(*kmh) }));
                }
                ("jolt", [Num(along), Num(across), Num(kmh), Num(riders)])
                    if *along < 0.0 && along.abs() > across.abs() =>
                {
                    let riders = format!("{riders:.0}");
                    overlay.alert(
                        "brake",
                        json!({ "passengers": riders, "speed": speed(*kmh) }),
                    );
                }
                ("trip_done", [_, Text(how), ..]) if how == "arrived" => {
                    let journey = self.session.journey.as_ref();
                    if let Some(score) = journey.and_then(|j| j.last_summary()).map(|s| s.score()) {
                        let total = format!("{:.0} %", score.total);
                        let grade = omsi_ui::tr(score.grade.title());
                        overlay.alert("done", json!({ "score": total, "grade": grade }));
                    }
                }
                _ => {}
            }
        }
    }

    fn overlay_state(&self) -> State {
        let career = &self.session.career;
        let tally = career.counted();
        let [served, early, late] = career.stops;
        State {
            bus: self
                .player
                .as_ref()
                .map(|p| crate::remote::bus_name(&p.vehicle)),
            map: self
                .world
                .as_ref()
                .map(|w| w.global.name.trim().to_string())
                .unwrap_or_default(),
            trip: self.overlay_trip(),
            passengers: self.session.humans.as_ref().map_or(0, |h| h.riding()),
            served: (served, (served - early - late).max(0)),
            crashes: tally.collisions,
            braking: tally.hard_braking,
            tickets: career.tickets.0,
            driven: Units::now().long_distance(career.metres / 1000.0, 1),
            driving: career.driving_rating(),
            players: self
                .net
                .lan
                .is_some()
                .then(|| crate::player_list::count(self)),
            code: self
                .net
                .lan
                .as_ref()
                .and_then(omsi_lan::short_code::public_code),
            panels: self.overlay_panels(),
        }
    }

    fn overlay_trip(&self) -> Option<Trip> {
        let (duty, p) = (self.session.duty.as_ref()?, self.player.as_ref()?);
        let trip = duty.trips.get(duty.trip_index)?;
        let next = omsi_sim::timetable_run::next_calling_stop(&trip.stops, duty.next_stop);
        let calls = || trip.stops.iter().enumerate().filter(|(_, s)| s.calls());
        let distance = trip.stops.get(next).and_then(|s| {
            let nav = self.menus.navigator.as_ref();
            let bus = p.vehicle.position;
            nav.and_then(|n| n.next_stop_distance_for(s.object_id))
                .or_else(|| s.position.map(|q| (q.x - bus.x).hypot(q.y - bus.y)))
        });
        Some(Trip {
            key: format!("{}/{}/{}", duty.tour, duty.trip_index, trip.name),
            line: duty.line.trim().to_string(),
            terminus: trip.terminus.trim().to_string(),
            stops: calls()
                .map(|(_, s)| Stop {
                    name: s.name.trim().to_string(),
                    time: ClockFormat::now().time(s.dep, false),
                })
                .collect(),
            next: calls().take_while(|(i, _)| *i < next).count(),
            at_stop: duty.at_stop() && next == duty.next_stop,
            distance: distance.map(|m| (m, Units::now().distance(m))),
            delay: p.vehicle.host.tt_delay.round() as i32,
        })
    }

    fn overlay_panels(&self) -> Panels {
        let (Some(ui), Some(surface)) = (self.ui.as_ref(), self.gfx.surface.as_ref()) else {
            return Panels::default();
        };
        let size = (surface.config.width, surface.config.height);
        let [x, y, w, h] = self.settings.hud_viewport(size);
        let share = |r: [f32; 4]| {
            [
                (r[0] - x) / w,
                (r[1] - y) / h,
                (r[2] - x) / w,
                (r[3] - y) / h,
            ]
        };
        let [bar, _, fps] = ui.hud_panels();
        Panels {
            bar: bar.map(share),
            fps: fps.map(share),
            detailed: self.settings.hud_look.detailed,
        }
    }
}
