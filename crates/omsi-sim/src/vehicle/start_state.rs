//! A bus put ready to drive by hand (#3452): the coolant's temperature and the air system's
//! pressure, set to a chosen value at the start or from the menu, as the cabin's is
//! (`set_cabin_temperature`). Only variables a script of the bus assigns are touched: a
//! varlist that merely declares them (shared by buses without that system) means nothing.

use super::*;

/// The coolant's temperature (°C): OMSI's `engine_temperature`.
const COOLANT: &str = "engine_temperature";

/// The air system's reservoirs and supply lines (Pa, as the stock `bremse.osc` keeps them),
/// and the names other scripts use for the same.
const AIR: [&str; 10] = [
    "bremse_p_Tank01",
    "bremse_p_Tank02",
    "bremse_p_Tank03",
    "bremse_p_Tank04",
    "bremse_p_leitung01",
    "bremse_p_leitung02",
    "air_tank_1",
    "air_tank_2",
    "air_tank_3",
    "air_tank_4",
];

/// The air pressures a player may set (bar): an empty system to the stock governor's cut-out.
pub const AIR_BAR_RANGE: (f32, f32) = (0.0, 12.0);
/// The coolant temperatures a player may set (°C).
pub const COOLANT_RANGE: (f32, f32) = (-30.0, 110.0);
/// The cabin temperatures a player may set (°C).
pub const CABIN_RANGE: (f32, f32) = (-30.0, 40.0);

impl VehicleInstance {
    /// The cabin's air temperature (°C), as the scripts and the engine keep it.
    pub fn cabin_temperature(&self) -> Option<f32> {
        self.ev(super::engine_vars::Ev::CabinTemp)
            .or_else(|| self.cabin_air.map(|(t, _, _)| t))
            .filter(|t| t.is_finite())
    }

    /// The coolant's temperature (°C), where a script of the bus works one out.
    pub fn coolant_temperature(&self) -> Option<f32> {
        self.script_stores(COOLANT)
            .then(|| self.var(COOLANT))
            .flatten()
    }

    /// Set the coolant's temperature (°C); false where the bus has none. The scripts carry on
    /// from it: it cools or warms as the engine runs.
    pub fn set_coolant_temperature(&mut self, celsius: f32) -> bool {
        if !celsius.is_finite() || !self.script_stores(COOLANT) {
            return false;
        }
        self.set_var(COOLANT, celsius.clamp(COOLANT_RANGE.0, COOLANT_RANGE.1))
    }

    /// The pressure in the air system's fullest reservoir (bar), where the bus has one.
    pub fn air_pressure_bar(&self) -> Option<f32> {
        AIR.iter()
            .filter(|n| self.script_stores(n))
            .filter_map(|n| self.var(n))
            .reduce(f32::max)
            .map(|pa| pa / 1e5)
    }

    /// Fill every reservoir and supply line of the air system to `bar`; false where the bus
    /// has none. The compressor and the brakes carry on from there.
    pub fn set_air_pressure_bar(&mut self, bar: f32) -> bool {
        if !bar.is_finite() {
            return false;
        }
        // (the stock script never lets a line fall under 100 hPa)
        let pa = (bar.clamp(AIR_BAR_RANGE.0, AIR_BAR_RANGE.1) * 1e5).max(1e4);
        let mut any = false;
        for name in AIR {
            if self.script_stores(name) {
                any |= self.set_var(name, pa);
            }
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus(script: &str, vars: &str) -> VehicleInstance {
        crate::timetable_run::tests::script_test_vehicle(script, vars, "")
    }

    #[test]
    fn the_coolant_is_set_and_then_simulated_on() {
        let mut v = bus(
            "{init}\n5 (S.L.engine_temperature)\n{end}\n{frame}\n(L.L.engine_temperature) 1 + (S.L.engine_temperature)\n{end}\n",
            "engine_temperature\n",
        );
        assert_eq!(v.coolant_temperature(), Some(5.0));
        assert!(v.set_coolant_temperature(80.0));
        assert_eq!(v.coolant_temperature(), Some(80.0));
        v.update(0.1);
        assert_eq!(v.coolant_temperature(), Some(81.0));
        // (out of range: held to it)
        assert!(v.set_coolant_temperature(500.0));
        assert_eq!(v.coolant_temperature(), Some(COOLANT_RANGE.1));
    }

    #[test]
    fn every_reservoir_and_line_is_filled() {
        let mut v = bus(
            "{init}\n200000 (S.L.bremse_p_Tank01) (S.L.bremse_p_tank02) (S.L.bremse_p_leitung01)\n{end}\n",
            "bremse_p_Tank01\nbremse_p_Tank02\nbremse_p_leitung01\n",
        );
        assert_eq!(v.air_pressure_bar(), Some(2.0));
        assert!(v.set_air_pressure_bar(8.5));
        for n in ["bremse_p_Tank01", "bremse_p_Tank02", "bremse_p_leitung01"] {
            assert_eq!(v.var(n), Some(850_000.0), "{n}");
        }
        assert_eq!(v.air_pressure_bar(), Some(8.5));
    }

    #[test]
    fn a_bus_without_the_system_is_left_alone() {
        // (declared by a shared varlist, assigned by no script)
        let mut v = bus("{init}\n{end}\n", "engine_temperature\nbremse_p_Tank01\n");
        assert_eq!(v.coolant_temperature(), None);
        assert_eq!(v.air_pressure_bar(), None);
        assert!(!v.set_coolant_temperature(80.0));
        assert!(!v.set_air_pressure_bar(8.0));
        assert_eq!(v.var("bremse_p_Tank01"), Some(0.0));
    }
}
