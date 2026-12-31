//! LAN play (see `lan_world`): a host keeps traffic around every player and tells the
//! clients its light programs; a client draws the host's cars instead of its own.

use omsi_sim::ai_traffic::laws::TrafficLaws;

use super::*;
use crate::scene::World;

impl Traffic {
    /// Draw the host's traffic from now on (`on`), or simulate our own again: either way
    /// every car there is now goes (ours make room for the host's, the host's copies
    /// cannot drive on by themselves).
    pub fn set_mirror(&mut self, on: bool) {
        if self.sim.mirror == on {
            return;
        }
        self.sim.mirror = on;
        self.sim.accident_session_changed();
        if !on {
            let day_time = self.sim.day_time;
            for ctl in &mut self.sim.lights {
                reset_light_runtime(ctl, day_time);
            }
        }
        let ids: Vec<u64> = self.sim.cars.iter().map(|c| c.id).collect();
        for id in ids {
            self.remove_car(id);
        }
        self.sim.initial = !on;
        log::info!(
            "traffic: {}",
            if on {
                "the LAN host's traffic is drawn instead of our own"
            } else {
                "simulating our own traffic again"
            }
        );
    }

    /// A car of the host's traffic, standing at `pos` (client). Its id is the host's.
    #[allow(clippy::too_many_arguments)]
    pub fn add_mirror_car(
        &mut self,
        world: &World,
        id: u64,
        ty: Arc<VehicleType>,
        scheme: Option<usize>,
        context: &omsi_net::ai_context::Context,
        hof: Option<Arc<omsi_vehicle::Hof>>,
        pos: DVec3,
        heading: f64,
        alone: bool,
    ) -> usize {
        let mut host = omsi_sim::VehicleHost::new(omsi_sim::SimClock::default());
        host.remote_sound_triggers = true;
        host.font_lib = Some(world.fonts.clone());
        host.hof = hof;
        if let Some(environment) = &self.script_environment {
            environment.apply_road(&mut host);
        }
        crate::lan_world::apply_ai_context(&mut host, context);
        let scheme = scheme.filter(|i| *i < ty.paint_schemes.len());
        host.paint_scheme = Some(scheme);
        let mut vehicle = VehicleInstance::new(ty.clone(), host);
        // (the host's poses say where it stands; nothing here pulls it onto the ground)
        vehicle.ground = None;
        vehicle.apply_paint_vars(scheme);
        // (`alone`: a further car of a train, whose neighbours are cars of their own here)
        let trailers = if alone {
            Vec::new()
        } else {
            self.attach_trailers(&mut vehicle, scheme)
        };
        load_part_fonts(&world.fonts, &mut vehicle);
        if !ty.model.text_textures.is_empty() {
            vehicle.init_text_textures(&mut world.fonts.lock(), &|p| {
                omsi_texture::decode_file(p)
                    .ok()
                    .map(|i| (i.width, i.height, i.rgba))
            });
        }
        vehicle.position = pos;
        vehicle.heading = heading;
        let (front, rear, half_width) = extents(&ty, 4.5);
        let mut state = AiState::new(0, 0.0, id, &TrafficLaws::default());
        state.front = front;
        state.rear = rear;
        state.length = front + rear;
        state.is_bicycle = omsi_sim::ai_traffic::model::is_bicycle(&ty.def);
        state.cyclist = omsi_sim::ai_traffic::cyclists::is_ours(&ty.def);
        let body = AiBody::new(&ty.def, MotionKind::Road);
        self.sim.cars.push(AiCar {
            id,
            state,
            vehicle,
            body,
            stopped: 0.0,
            lead_car: None,
            ignore_lead: None,
            joined: None,
            ignoring: false,
            red_halted: None,
            headway_own: None,
            jam_warn: 0.0,
            crawl: 0.0,
            progress: (0.0, 0.0),
            bus: (context.active > 0.5).then(|| Box::new(BusService::new(Vec::new()))),
            half_width,
            yielding: false,
            exit_wait: false,
            sign_halted: None,
            light_hold: false,
            since_player_at_light: f32::MAX,
            reserved: Vec::new(),
            amber: None,
            passing: None,
            gone: false,
            jam_head: false,
            jam_time: 0.0,
            in_circle: false,
            given: false,
            fresh: 0.0,
            merge_after: None,
            turn_from: f32::NEG_INFINITY,
            letting_bus: None,
            letting_in: None,
            letting_join: None,
            holding: None,
            why: ("", 0.0),
            held: false,
            geo_block: None,
            lead_info: None,
            junction_why: String::new(),
            wait_at: None,
            seed: 0,
            scheme: None,
            squeeze: None,
            pass_room: 0.0,
            pass_retry: 0.0,
            light_at: None,
            pull_out: 0.0,
            leaving_space: false,
            rail_trail: Default::default(),
            ai_secs: 0.0,
            script_owed: 0.0,
            consist_reversed: false,
            waits_on: None,
            yield_to: None,
            sideways: Default::default(),
            yield_pass: f32::MIN,
            tail_claims: Vec::new(),
            tail: 0.0,
            exit_claim: None,
            holds: Vec::new(),
            courtesy: false,
            horn: Default::default(),
            make_way: None,
            double_park: None,
            police: None,
            horn_room: None,
            recovery: Default::default(),
            park: None,
            guard: Default::default(),
        });
        self.looks.forget(id);
        self.events.push(TrafficEvent::Spawned {
            id,
            ty: ty.clone(),
            scheme,
            trailers,
        });
        self.sim.cars.len() - 1
    }

    /// A vehicle type the traffic has loaded already (the random traffic's types and the
    /// coupled parts), by file.
    pub fn loaded_type(&self, path: &Path) -> Option<Arc<VehicleType>> {
        self.sim
            .types
            .iter()
            .map(|t| &t.0)
            .chain(self.sim.trailer_types.values().flatten())
            .find(|t| t.def.path == path)
            .cloned()
    }
}
