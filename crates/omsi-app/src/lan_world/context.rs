/// Script-side data belongs to the host's AI instance, including schedule_active.
pub(super) fn ai_context(host: &omsi_sim::VehicleHost) -> omsi_net::ai_context::Context {
    omsi_net::ai_context::Context {
        active: host.schedule_active,
        line: host.tt_line.clone(),
        terminus: host.tt_terminus_index,
        stops: host
            .tt_stops
            .iter()
            .enumerate()
            .map(|(i, s)| {
                (
                    host.tt_stop_ids.get(i).copied().unwrap_or(0),
                    s.0.clone(),
                    s.1,
                    s.2,
                )
            })
            .collect(),
        index: host.tt_busstop_index,
        delay: host.tt_delay,
        system: host.system_values(),
    }
}

pub(crate) fn apply_ai_context(
    host: &mut omsi_sim::VehicleHost,
    context: &omsi_net::ai_context::Context,
) {
    host.apply_ai_system_values(&context.system);
    // Between host snapshots, scripts need a progressing local frame clock.
    host.external_ai_clock = false;
    host.schedule_active = context.active;
    host.tt_line.clone_from(&context.line);
    host.tt_terminus_index = context.terminus;
    host.tt_busstop_index = context.index;
    host.tt_delay = context.delay;
    host.tt_stops = context
        .stops
        .iter()
        .map(|s| (s.1.clone(), s.2, s.3))
        .collect();
    host.tt_stop_ids = context.stops.iter().map(|s| s.0).collect();
}

/// The host's laid-out trips of the AI cars it tells its clients about, by the car's id in
/// the table (#4019): the trip (line, terminus, stops) is cloned, laid out and hashed only when
/// the car's trip changes, not for every car in range on every 0.1 s tick for every client.
#[derive(Default)]
pub(super) struct Trips {
    trips: std::collections::HashMap<u32, (u64, Option<omsi_net::ai_context::Trip>, f64)>,
    clock: f64,
    swept: f64,
}

/// What tells one trip from the next without laying it out: the line, the terminus, how many
/// stops and every one of them with its departure.
fn trip_key(host: &omsi_sim::VehicleHost) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    eat(host.tt_line.as_bytes());
    eat(&host.tt_terminus_index.to_le_bytes());
    eat(&(host.tt_stops.len() as u32).to_le_bytes());
    // (every stop, not only the ends: a trip may change one in the middle, #4821 review)
    for s in &host.tt_stops {
        eat(s.0.as_bytes());
        eat(&s.1.to_bits().to_le_bytes());
        eat(&s.2.to_bits().to_le_bytes());
    }
    eat(&(host.tt_stop_ids.len() as u32).to_le_bytes());
    for id in &host.tt_stop_ids {
        eat(&id.to_le_bytes());
    }
    h
}

impl Trips {
    /// Time passes; the trips of cars no client was told about for ten seconds go.
    pub(super) fn tick(&mut self, dt: f32) {
        self.clock += dt as f64;
        if self.clock - self.swept >= 1.0 {
            self.swept = self.clock;
            let now = self.clock;
            self.trips.retain(|_, t| now - t.2 < 10.0);
        }
    }

    /// Car `id`'s trip, laid out again only when it changed.
    pub(super) fn of(
        &mut self,
        id: u32,
        host: &omsi_sim::VehicleHost,
    ) -> Option<&omsi_net::ai_context::Trip> {
        let key = trip_key(host);
        let now = self.clock;
        let t = self.trips.entry(id).or_insert((key ^ 1, None, now));
        if t.0 != key {
            *t = (key, ai_context(host).trip(), now);
        }
        t.2 = now;
        t.1.as_ref()
    }
}

/// The values of a car's context that move while it runs (`omsi_net::ai_context::Live`).
pub(super) fn live(host: &omsi_sim::VehicleHost) -> omsi_net::ai_context::Live {
    omsi_net::ai_context::Live {
        active: host.schedule_active,
        index: host.tt_busstop_index,
        delay: host.tt_delay,
        system: host.system_values(),
    }
}
