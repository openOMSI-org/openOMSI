//! The traction battery of an electric or hybrid bus: what the drive, the auxiliaries and the
//! climate draw, what braking gives back, and the charge written where the bus's scripts read it.
//!
//! OMSI has no notion of it. A mod either keeps a battery of its own (the Hamburg eCitaro
//! drains it by the frame, so twice as fast at our 60 steps a second as at OMSI's 30) or is a
//! diesel whose tank passes for the battery (the Heuliez GX337 Elec).

use super::*;
use omsi_script::VarId;

/// Battery to wheel, and wheel to battery.
const DRIVE_EFFICIENCY: f64 = 0.88;
const REGEN_EFFICIENCY: f64 = 0.80;
/// How much of the pedal's braking the motor does in place of the brakes. The scripts leave it
/// to the brakes; a real electric bus blends the two.
const BLENDED_BRAKING: f32 = 0.7;
/// The most a bus's battery takes back while braking, kW.
const REGEN_MAX_KW: f64 = 200.0;
/// Compressor, steering pump, cooling, 24 V network of a 12 m bus ready to drive, kW.
const AUXILIARY_KW: f64 = 3.5;
/// Heating below 16 °C and cooling above 23 °C, kW per degree for a 12 m bus.
const HEATING_KW: f64 = 0.45;
const COOLING_KW: f64 = 0.6;
const CLIMATE_MAX_KW: f64 = 18.0;
/// Empty to full at the depot, about what the pump of a diesel bus takes.
const CHARGE_SECONDS: f64 = 120.0;
/// A hybrid's battery (kWh), and the most its motor gives or takes (kW).
const HYBRID_KWH: f64 = 5.0;
const HYBRID_KW: f64 = 80.0;
/// The steps a second a script that counts by the frame was written for.
const OMSI_FPS: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// Battery alone: the game reckons the charge in place of the scripts.
    Electric,
    /// The scripts of the hybrid run its battery, by the frame.
    ScriptedHybrid,
    /// A hybrid whose scripts know a diesel only: the game holds the battery.
    PlainHybrid,
}

#[derive(Debug, Clone, Copy)]
struct Store {
    kind: Kind,
    /// The script variable holding the charge, and its value when full.
    var: Option<VarId>,
    full: f32,
    capacity_kwh: f64,
}

/// Where the bus's energy is, looked up once per vehicle.
#[derive(Debug, Clone, Copy)]
pub(super) struct Supply {
    tank: Option<VarId>,
    store: Option<Store>,
    ready: Option<VarId>,
}

#[derive(Debug, Clone, Default)]
pub struct Battery {
    kwh: f64,
    power_kw: f64,
    /// What was last written: any other value there was set from outside (a saved
    /// situation, the pump, a plugin) and is taken over.
    written: Option<f32>,
    used: Used,
}

/// What the vehicle has used since it was made.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Used {
    pub litres: f64,
    /// Out of an electric bus's battery, less what braking gave back.
    pub kwh: f64,
}

/// The charge of an electric or hybrid bus as the game shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Charge {
    /// 0 empty, 1 full.
    pub level: f32,
    pub kwh: f32,
    pub capacity_kwh: f32,
    /// Drawn from the battery; negative while it is charged.
    pub power_kw: f32,
    pub hybrid: bool,
}

/// Whether the names a bus goes by say that it runs on a battery alone.
fn named_electric(names: &str) -> bool {
    let names = names.to_lowercase();
    let mut words = names.split(|c: char| !c.is_alphanumeric() && c != '-');
    // (a gearbox or another fuel: "Urbino 12 ZF portes electriques" is a diesel)
    if [
        "hyb", "diesel", "voith", "diwa", "ecolife", "trolley", "hydrogen", "cng", "gnv",
    ]
    .iter()
    .any(|w| names.contains(w))
        || words.clone().any(|w| w == "zf")
    {
        return false;
    }
    words.any(|w| {
        w.starts_with("electri")
            || w.starts_with("électri")
            || w.starts_with("elektr")
            || w.starts_with("eléctri")
            || matches!(w, "elec" | "ebus" | "e-bus" | "ecitaro" | "e-citaro")
            || w.strip_suffix('e')
                .is_some_and(|n| n.len() >= 2 && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// The variables that may be a traction battery's (`elec_battery_*` is the 24 V one).
fn traction_names(p: &Program) -> impl Iterator<Item = String> {
    p.var_names
        .iter()
        .map(|n| n.to_ascii_lowercase())
        .filter(|n| (n.contains("batt") || n.contains("akku")) && !n.starts_with("elec_"))
}

/// Whether a battery variable's own name says that it drives the bus.
fn drives(name: &str) -> bool {
    ["electric", "elektr", "traction", "traktion", "hochvolt"]
        .iter()
        .any(|w| name.contains(w))
}

impl Store {
    fn of(p: &Program, def: &Vehicle, tank: Option<VarId>) -> Option<Store> {
        let names = format!("{} {}", def.manufacturer, def.type_name);
        let electric = named_electric(&names);
        // (many a diesel keeps its 24 V battery in a variable with a capacity)
        let mut candidates = traction_names(p).filter(|n| {
            let signs = [electric, drives(n), tank.is_none()];
            n.contains("hybrid") || signs.iter().filter(|s| **s).count() >= 2
        });
        let own = candidates.find_map(|n| {
            let full = ["capacity", "kapazitaet", "max"]
                .iter()
                .find_map(|end| p.constant(&format!("{n}_{end}")))?;
            let var = p.var(&n).filter(|&v| p.runs_store(v))?;
            (full > 0.0).then_some((n, var, full))
        });
        if let Some((name, var, full)) = own {
            let hybrid = name.contains("hybrid");
            return Some(Store {
                kind: if hybrid {
                    Kind::ScriptedHybrid
                } else {
                    Kind::Electric
                },
                var: Some(var),
                full,
                capacity_kwh: if hybrid { HYBRID_KWH } else { kwh_of(full) },
            });
        }
        tank?;
        let hybrid = names.to_lowercase().contains("hyb");
        if !hybrid && !electric {
            return None;
        }
        // (a battery the game cannot read: another one beside it would contradict the bus)
        let unread = traction_names(p).any(|n| {
            [
                "soc", "charge", "level", "ladung", "kwh", "percent", "ampere",
            ]
            .iter()
            .any(|w| n.contains(w))
        });
        if unread {
            log::info!("{names}: its battery is not one the game knows, left to its scripts");
            return None;
        }
        if hybrid {
            return Some(Store {
                kind: Kind::PlainHybrid,
                var: None,
                full: 1.0,
                capacity_kwh: HYBRID_KWH,
            });
        }
        // (250 l is what OMSI's `tank_percent` takes for a full tank)
        let full = p.constant("engine_tank_capacity").filter(|c| *c > 0.0);
        let full = full.unwrap_or(250.0);
        Some(Store {
            kind: Kind::Electric,
            var: tank,
            full,
            capacity_kwh: kwh_of(full),
        })
    }
}

/// The battery's size when the script counts `full`: a plausible figure is meant in kWh.
fn kwh_of(full: f32) -> f64 {
    if (100.0..=800.0).contains(&full) {
        full as f64
    } else {
        350.0
    }
}

/// What the battery gives, kW: `wheel_w` at the driven wheels, `parts` coupled behind.
fn power_kw(wheel_w: f64, temperature: f64, ready: bool, parts: usize) -> f64 {
    let drive = if wheel_w >= 0.0 {
        wheel_w / 1000.0 / DRIVE_EFFICIENCY
    } else {
        (wheel_w / 1000.0 * REGEN_EFFICIENCY).max(-REGEN_MAX_KW)
    };
    if !ready {
        return drive;
    }
    let climate =
        (16.0 - temperature).max(0.0) * HEATING_KW + (temperature - 23.0).max(0.0) * COOLING_KW;
    drive + (AUXILIARY_KW + climate.min(CLIMATE_MAX_KW)) * (1.0 + 0.5 * parts as f64)
}

/// A hybrid's motor beside its diesel: the battery's power (kW) and the part of the diesel's
/// work it takes over (0 to 1). A battery below a fifth only gathers.
fn hybrid_assist(wheel_w: f64, level: f64) -> (f64, f64) {
    if wheel_w < 0.0 {
        let gives = (-wheel_w / 1000.0).min(HYBRID_KW) * REGEN_EFFICIENCY;
        return (if level < 1.0 { -gives } else { 0.0 }, 0.0);
    }
    let drive = wheel_w / 1000.0;
    let motor = drive.min(HYBRID_KW * ((level - 0.2) / 0.3).clamp(0.0, 1.0));
    if motor <= 0.0 {
        return (0.0, 0.0);
    }
    (motor / DRIVE_EFFICIENCY, motor / drive)
}

/// The charge and the fuel before the scripts run.
pub(super) struct Before {
    supply: Supply,
    charge: f32,
    tank: f32,
}

impl VehicleInstance {
    fn supply(&self) -> Supply {
        *self.supply.get_or_init(|| {
            let p = &self.ty.program;
            let tank = p
                .var("engine_tank_content")
                .filter(|&v| self.trolley.is_none() && p.runs_store(v));
            Supply {
                tank,
                store: match self.trolley {
                    Some(_) => None,
                    None => Store::of(p, &self.ty.def, tank),
                },
                ready: p.var("engine_on"),
            }
        })
    }

    fn var_or_zero(&self, var: Option<VarId>) -> f32 {
        var.map_or(0.0, |v| self.state.vars[v as usize])
    }

    pub(super) fn supply_before_scripts(&self) -> Before {
        let supply = self.supply();
        Before {
            supply,
            charge: self.var_or_zero(supply.store.and_then(|s| s.var)),
            tank: self.var_or_zero(supply.tank),
        }
    }

    /// The power at the driven wheels, W; below 0 while the bus brakes.
    fn wheel_power(&mut self) -> f64 {
        let mut torque = self.var_or_zero(self.v_m_wheel);
        if torque > 0.0 {
            torque *= self.engine_torque_factor();
        }
        let speed = self.physics.speed;
        let braked = BLENDED_BRAKING * std::mem::take(&mut self.brake_force) * speed.abs();
        let w = (torque * speed / self.driven_radius() - braked) as f64;
        if w.is_finite() { w } else { 0.0 }
    }

    /// One step of the battery and the count of what is used, after the scripts.
    pub(super) fn step_supply(&mut self, before: Before, dt: f32) {
        let Before {
            supply,
            charge,
            tank,
        } = before;
        match supply.store {
            Some(store) if store.kind == Kind::Electric => {
                return self.step_electric(store, supply.ready, charge, dt);
            }
            Some(store) if store.kind == Kind::ScriptedHybrid => {
                self.step_scripted_hybrid(store, charge, dt)
            }
            Some(store) => self.step_plain_hybrid(store, supply.tank, tank, dt),
            None => {}
        }
        let burnt = (tank - self.var_or_zero(supply.tank)) as f64;
        // (more at once is the script setting its tank, not the engine)
        if burnt > 0.0 && burnt < 1.0 {
            self.battery.used.litres += burnt;
        }
    }

    /// The scripts' own reckoning since `before` is replaced, except for a charge they give
    /// the standing bus (the eCitaro's cable).
    fn step_electric(&mut self, store: Store, ready: Option<VarId>, before: f32, dt: f32) {
        let Some(var) = store.var else { return };
        let per_unit = store.capacity_kwh / store.full as f64;
        let after = self.state.vars[var as usize];
        let speed = self.physics.speed;
        let wheel_w = self.wheel_power();
        let power_kw = power_kw(
            wheel_w,
            self.host.temperature as f64,
            ready.is_none_or(|v| self.state.vars[v as usize] > 0.5),
            self.trailers.len(),
        );
        let b = &mut self.battery;
        if b.written != Some(before) && before.is_finite() {
            b.kwh = before as f64 * per_unit;
        }
        if speed.abs() < 0.1 && after > before {
            b.kwh += (after - before) as f64 * per_unit;
        }
        b.power_kw = power_kw;
        let kwh = (b.kwh - power_kw * dt as f64 / 3600.0).clamp(0.0, store.capacity_kwh);
        b.used.kwh += b.kwh - kwh;
        b.kwh = kwh;
        let value = (b.kwh / per_unit) as f32;
        b.written = Some(value);
        self.state.vars[var as usize] = value;
    }

    /// The Volvo 7900 H adds to and takes from its battery every frame without the frame's
    /// time: brought to OMSI's 30 frames a second, its own balance of diesel and motor stays.
    fn step_scripted_hybrid(&mut self, store: Store, before: f32, dt: f32) {
        let Some(var) = store.var else { return };
        let change = (self.state.vars[var as usize] - before) * (dt * OMSI_FPS).min(1.0);
        if !change.is_finite() {
            return;
        }
        self.state.vars[var as usize] = before + change;
        let kwh = (change / store.full) as f64 * store.capacity_kwh;
        self.battery.power_kw = -kwh * 3600.0 / dt.max(1e-3) as f64;
    }

    fn step_plain_hybrid(&mut self, store: Store, tank: Option<VarId>, before: f32, dt: f32) {
        let wheel_w = self.wheel_power();
        let b = &mut self.battery;
        if b.written.is_none() {
            b.written = Some(0.0);
            b.kwh = 0.6 * store.capacity_kwh;
        }
        let (kw, share) = hybrid_assist(wheel_w, b.kwh / store.capacity_kwh);
        b.power_kw = kw;
        b.kwh = (b.kwh - kw * dt as f64 / 3600.0).clamp(0.0, store.capacity_kwh);
        if let Some(tank) = tank {
            let now = &mut self.state.vars[tank as usize];
            let burnt = before - *now;
            if burnt > 0.0 && burnt < 1.0 {
                *now += burnt * share as f32;
            }
        }
    }

    /// The traction battery of an electric or hybrid bus; None for any other vehicle.
    pub fn charge(&self) -> Option<Charge> {
        let store = self.supply().store?;
        let level = match store.var {
            Some(var) => self.state.vars[var as usize] / store.full,
            None => (self.battery.kwh / store.capacity_kwh) as f32,
        }
        .clamp(0.0, 1.0);
        Some(Charge {
            level,
            kwh: level * store.capacity_kwh as f32,
            capacity_kwh: store.capacity_kwh as f32,
            power_kw: self.battery.power_kw as f32,
            hybrid: store.kind != Kind::Electric,
        })
    }

    /// The charge of a bus that is charged where others are refuelled.
    pub fn electric_charge(&self) -> Option<Charge> {
        self.charge().filter(|c| !c.hybrid)
    }

    pub fn used(&self) -> Used {
        self.battery.used
    }

    pub fn set_electric_charge(&mut self, level: f32) {
        let store = self.supply().store.filter(|s| s.kind == Kind::Electric);
        if let Some((var, full)) = store.and_then(|s| Some((s.var?, s.full))) {
            self.state.vars[var as usize] = level.clamp(0.0, 1.0) * full;
        }
    }

    /// `secs` at the depot's charger or pump: `veh_tank`, and the charge for a battery that
    /// trigger does not fill. False when the bus has nothing to fill.
    pub fn pump(&mut self, secs: f32) -> bool {
        let before = self.electric_charge();
        let handled = self.service("veh_tank", secs);
        let Some(before) = before else {
            return handled;
        };
        if self
            .electric_charge()
            .is_some_and(|now| now.level <= before.level)
        {
            self.set_electric_charge(before.level + (secs as f64 / CHARGE_SECONDS) as f32);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const E_BUS: &str = "{init}\n1 (S.L.engine_on)\n300 (S.L.electric_battery)\n{end}\n\
        {frame}\n(L.L.electric_battery) (L.L.engine_on) 500 / - (S.L.electric_battery)\n\
        (L.L.cable) {if} (L.L.electric_battery) (L.S.Timegap) + (S.L.electric_battery) {endif}\n{end}\n\
        {trigger:veh_tank}\n1 (S.L.flap)\n{end}\n";

    fn bus(name: &str, script: &str, constants: &str) -> VehicleInstance {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("omsi-battery-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (osc, consts) = (dir.join("engine.osc"), dir.join("const.txt"));
        std::fs::write(&osc, script).unwrap();
        std::fs::write(&consts, constants).unwrap();
        let program = compile(&CompileInput {
            scripts: vec![osc],
            constfiles: vec![consts],
            declare_unknown: true,
            ..Default::default()
        });
        std::fs::remove_dir_all(dir).unwrap();
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let mut ty = crate::vehicle::tests::coupling_test_type(None);
        let t = Arc::get_mut(&mut ty).unwrap();
        t.program = Arc::new(program);
        t.def.type_name = name.into();
        let mut host = VehicleHost::new(Default::default());
        host.temperature = 20.0;
        VehicleInstance::new(ty, host)
    }

    fn e_bus() -> VehicleInstance {
        bus(
            "eCitaro G",
            E_BUS,
            "[const]\nelectric_battery_capacity\n350\n",
        )
    }

    #[test]
    fn standing_costs_the_same_at_any_step() {
        let used = |hz: u32| {
            let mut v = e_bus();
            for _ in 0..hz * 60 {
                v.update(1.0 / hz as f32);
            }
            300.0 - v.charge().unwrap().kwh
        };
        // a minute of the auxiliaries; the script alone took 3.6 kWh at 30 steps a second
        let want = (AUXILIARY_KW / 60.0) as f32;
        for hz in [30, 60, 120] {
            assert!((used(hz) - want).abs() < 0.005, "{hz} Hz: {}", used(hz));
        }
    }

    #[test]
    fn driving_draws_braking_gives_back_and_frost_costs() {
        let at = |w: f64, t: f64| power_kw(w, t, true, 0);
        assert!((at(100_000.0, 20.0) - (100.0 / 0.88 + 3.5)).abs() < 1e-6);
        assert!((at(-100_000.0, 20.0) - (-80.0 + 3.5)).abs() < 1e-6);
        assert!((at(-900_000.0, 20.0) - (-200.0 + 3.5)).abs() < 1e-6);
        assert!(at(0.0, -5.0) > at(0.0, 10.0) && at(0.0, 35.0) > at(0.0, 20.0));
        assert!((at(0.0, -60.0) - 21.5).abs() < 1e-6);
        assert_eq!(power_kw(0.0, -5.0, false, 1), 0.0);
    }

    /// A 13 t bus from stop to stop, 300 m apart at 40 km/h: city buses take 0.9 to 1.5 kWh/km.
    #[test]
    fn a_city_line_takes_what_a_real_electric_bus_does() {
        let (mass, dt) = (13_000.0_f64, 0.1);
        let (mut v, mut metres, mut kwh) = (0.0_f64, 0.0_f64, 0.0);
        let top = 40.0 / 3.6;
        for _ in 0..10 {
            let start = metres;
            while metres - start < 300.0 - v * v / 2.0 {
                let a = if v < top { 1.0 } else { 0.0 };
                let roll = 0.008 * mass * 9.81 + 0.5 * 1.2 * 0.6 * 8.0 * v * v;
                kwh += power_kw((mass * a + roll) * v, 10.0, true, 0) * dt / 3600.0;
                v += a * dt;
                metres += v * dt;
            }
            while v > 0.0 {
                let roll = 0.008 * mass * 9.81 + 0.5 * 1.2 * 0.6 * 8.0 * v * v;
                kwh += power_kw(-(mass - roll) * v, 10.0, true, 0) * dt / 3600.0;
                v = (v - dt).max(0.0);
                metres += v * dt;
            }
            kwh += power_kw(0.0, 10.0, true, 0) * 20.0 / 3600.0;
        }
        let per_km = kwh / (metres / 1000.0);
        assert!((0.9..=1.5).contains(&per_km), "{per_km:.2} kWh/km");
    }

    #[test]
    fn what_the_depot_a_save_or_the_cable_puts_in_stays() {
        let mut v = e_bus();
        v.update(1.0 / 60.0);
        v.set_var("electric_battery", 100.0);
        v.update(1.0 / 60.0);
        assert!((v.charge().unwrap().kwh - 100.0).abs() < 0.01);
        v.set_var("cable", 1.0);
        v.set_var("engine_on", 0.0);
        for _ in 0..600 {
            v.update(1.0 / 60.0);
        }
        assert!((v.charge().unwrap().kwh - 110.0).abs() < 0.05);
        assert!(v.pump(60.0));
        assert!((v.charge().unwrap().level - (110.0 / 350.0 + 0.5)).abs() < 0.001);
        v.refuel();
        assert_eq!(v.charge().unwrap().level, 1.0);
    }

    #[test]
    fn a_tank_is_the_battery_only_of_an_electric_bus() {
        let script = "{init}\n90 (S.L.engine_tank_content)\n{end}\n{frame}\n\
            (L.L.engine_tank_content) 0 max (S.L.engine_tank_content)\n{end}\n";
        let consts = "[const]\nengine_tank_capacity\n350\n";
        let elec = bus("GX337 Linium Elec 12 mk2 3 portes", script, consts);
        assert_eq!(elec.charge().unwrap().capacity_kwh, 350.0);
        for name in ["Urbino 12 ZF portes electriques ALMEX", "NL 202", "O560 E6"] {
            assert!(bus(name, script, consts).charge().is_none(), "{name}");
        }
        for name in ["Lion's City 12E", "7900E", "Urbino 12 electric", "E-Bus"] {
            assert!(named_electric(name), "{name}");
        }
    }

    #[test]
    fn the_brake_pedal_charges_a_bus_whose_script_has_no_retarder() {
        let mut v = e_bus();
        v.update(1.0 / 60.0);
        v.physics.speed = 10.0;
        v.brake_force = 10_000.0;
        assert!((v.wheel_power() + 70_000.0).abs() < 1.0);
        v.brake_force = 10_000.0;
        let before = v.charge().unwrap().kwh;
        let supply = v.supply_before_scripts();
        v.step_supply(supply, 1.0);
        let back = v.charge().unwrap().kwh - before;
        assert!((back - (56.0 - 3.5) / 3600.0).abs() < 1e-3, "{back}");
    }

    const DIESEL: &str = "{init}\n1 (S.L.engine_on)\n200 (S.L.engine_tank_content)\n{end}\n\
        {frame}\n(L.L.engine_tank_content) (L.S.Timegap) 0.01 * - (S.L.engine_tank_content)\n\
        (L.L.torque) (S.L.M_Wheel)\n{end}\n";

    fn minute(v: &mut VehicleInstance, torque: f32, speed: f32) -> f64 {
        let from = v.used().litres;
        v.set_var("torque", torque);
        for _ in 0..600 {
            v.physics.speed = speed;
            let before = v.supply_before_scripts();
            let p = v.ty.program.clone();
            v.vm.run_frame(&p, &mut v.state, &mut v.host);
            v.step_supply(before, 0.1);
        }
        v.used().litres - from
    }

    #[test]
    fn a_hybrid_without_a_battery_of_its_own_saves_what_braking_gave() {
        let mut diesel = bus("NL 202", DIESEL, "");
        let mut hybrid = bus("GX337 Hybride 2 portes", DIESEL, "");
        for v in [&mut diesel, &mut hybrid] {
            v.host.clock.timegap = 0.1;
        }
        let burnt = minute(&mut diesel, 2_000.0, 8.0);
        assert!((burnt - 0.6).abs() < 0.02, "{burnt}");
        assert!(diesel.charge().is_none());
        let saved = burnt - minute(&mut hybrid, 2_000.0, 8.0);
        assert!(saved > 0.1, "{saved}");
        let low = hybrid.charge().unwrap();
        assert!(low.hybrid && hybrid.electric_charge().is_none());
        minute(&mut hybrid, -3_000.0, 8.0);
        assert!(hybrid.charge().unwrap().level > low.level);
        assert_eq!(hybrid.used().kwh, 0.0);
    }

    #[test]
    fn an_auxiliary_battery_stays_with_the_scripts() {
        let frame = "{frame}\n(L.L.BATT) 0.01 - (S.L.BATT)\n{end}\n";
        let tank = "{init}\n24 (S.L.BATT)\n200 (S.L.engine_tank_content)\n{end}\n";
        let no_tank = "{init}\n24 (S.L.BATT)\n{end}\n";
        for (name, var, init) in [
            ("NL 202", "aux_battery", tank),
            ("NL 202", "electric_battery", tank),
            ("NL 202", "bordnetz_akku", no_tank),
            ("7900 Hybride 12 m", "aux_battery", tank),
            ("GX337 Elec 2 portes", "aux_battery", tank),
        ] {
            let script = format!("{init}\n{frame}").replace("BATT", var);
            let mut v = bus(name, &script, &format!("[const]\n{var}_capacity\n28\n"));
            v.update(1.0 / 60.0);
            v.update(1.0 / 60.0);
            let left = v.var(var).unwrap();
            assert!((left - 23.98).abs() < 1e-3, "{name} {var}: {left}");
        }
    }

    #[test]
    fn a_hybrid_battery_counted_by_the_frame_goes_at_omsi_s_pace() {
        let script = "{init}\n100 (S.L.hybrid_battery)\n{end}\n\
            {frame}\n(L.L.hybrid_battery) 0.01 - (S.L.hybrid_battery)\n{end}\n";
        let consts = "[const]\nhybrid_battery_capacity\n190\n";
        for hz in [30, 60, 120] {
            let mut v = bus("7900 Hybride 12 m", script, consts);
            for _ in 0..hz * 10 {
                v.update(1.0 / hz as f32);
            }
            let left = v.var("hybrid_battery").unwrap();
            assert!((left - 97.0).abs() < 0.05, "{hz} Hz: {left}");
            assert!(v.charge().unwrap().hybrid);
        }
    }
}
