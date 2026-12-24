//! Timetable drivers of buses with a manual, interlocked all-door switch.
use super::{BusService, Phase, VehicleInstance};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Switch {
    #[default]
    Unknown,
    Native,
    Idle,
    Requested,
    Opened,
    Closing,
    Skip,
}

const TARGETS: [&str; 4] = [
    "doorTarget_01",
    "doorTarget_23",
    "doorTarget_45",
    "doorTarget_67",
];

fn manual(v: &VehicleInstance) -> bool {
    let p = &v.ty.program;
    let native = |name| p.var(name).is_some_and(|id| p.reads(id) || p.stores(id));
    p.frame_ai.is_empty()
        && !native("AI_Scheduled_AtStation")
        && !native("AI_Scheduled_AtStation_Side")
        && v.has_trigger("door_all")
        && v.has_trigger("door_all_off")
        && v.script_stores(TARGETS[0])
        && v.script_stores(TARGETS[1])
        && v.var_slot("DoorOpen_Unlocked").is_some()
        && v.pax_reports_open("Entry", 0)
        && v.door_anim(0).is_some()
}

fn targeted(v: &VehicleInstance) -> bool {
    TARGETS
        .iter()
        .any(|name| v.var(name).is_some_and(|x| x > 0.5))
}

fn shut(v: &VehicleInstance) -> bool {
    (0..8).all(|i| v.door_anim(i).is_none_or(|x| x.abs() <= 0.01))
}

fn press(v: &mut VehicleInstance) {
    v.trigger("door_all");
    v.trigger("door_all_off");
}

impl BusService {
    pub(super) fn serve_manual_doors(&mut self, v: &mut VehicleInstance, speed: f32) {
        use Switch::*;
        if self.phase != Phase::Boarding || speed.abs() > 0.01 {
            return;
        }
        if self.switch == Unknown {
            self.switch = if manual(v) { Idle } else { Native };
        }
        if self.switch == Idle && v.has_door_request() {
            self.switch = Requested;
        }
        if self.switch != Requested || self.phase_t < 1.0 {
            return;
        }
        // Never toggle a switch that the script or a previous driver has taken over.
        if self.at_station_side() == 1.0
            || targeted(v)
            || !shut(v)
            || v.var("CG_active").is_some_and(|x| x > 0.5)
        {
            self.switch = Skip;
            return;
        }
        if v.var("DoorOpen_Unlocked").is_some_and(|x| x > 0.5) {
            press(v);
            self.switch = if targeted(v) { Opened } else { Skip };
        }
    }

    pub(super) fn manual_closed(&mut self, v: &mut VehicleInstance) -> bool {
        if self.switch == Switch::Opened {
            if targeted(v) {
                press(v);
            }
            self.switch = Switch::Closing;
        }
        self.switch != Switch::Closing || (!targeted(v) && shut(v))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(in crate::ai_traffic) enum Starter {
    #[default]
    Off,
    Ready,
    Held(f32),
}

impl Starter {
    pub(in crate::ai_traffic) fn for_spawn(v: &mut VehicleInstance) -> Self {
        let p = &v.ty.program;
        if !manual(v)
            || !v.script_stores("bremse_p_Tank04")
            || p.var("AI_Engine").is_some_and(|id| p.reads(id))
            || !v.has_trigger("kw_m_engine_startbutton")
            || !v.has_trigger("kw_m_engine_startbutton_off")
        {
            return Self::Off;
        }
        // A newly spawned service is already on the road. Give it the same
        // charged starting state as a ready bus, once, before the first frame.
        // Never refill it at stops: its own compressor and leaks take over.
        if v.var("bremse_p_Tank04").is_some_and(|p| p < 850_000.0) {
            v.set_air_pressure_bar(8.5);
        }
        Self::Ready
    }

    pub(in crate::ai_traffic) fn release(&mut self, v: &mut VehicleInstance) {
        if matches!(self, Self::Held(_)) {
            v.trigger("kw_m_engine_startbutton_off");
        }
        *self = Self::Off;
    }

    // Some switches need a sustained press before the motor drives the
    // compressor. Release it promptly, even if the script declines to start.
    pub(super) fn step(&mut self, v: &mut VehicleInstance, parked: bool, dt: f32) {
        if matches!(self, Self::Off) || (!parked && matches!(self, Self::Ready)) {
            return;
        }
        let running = v.var("engine_on").is_some_and(|x| x > 0.5)
            || v.var("e_motor_on").is_some_and(|x| x > 0.5)
            || v.var("engine_n").is_some_and(|n| n > 400.0);
        match *self {
            Self::Ready if running => *self = Self::Off,
            Self::Ready if parked && v.var("elec_busbar_main").is_some_and(|x| x > 0.3) => {
                v.trigger("kw_m_engine_startbutton");
                *self = Self::Held(0.0);
            }
            Self::Held(t) if !parked || running || t + dt >= 2.5 => self.release(v),
            Self::Held(t) => *self = Self::Held(t + dt),
            _ => {}
        }
    }
}
