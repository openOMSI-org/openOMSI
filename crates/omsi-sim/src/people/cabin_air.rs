//! What the air in a bus is like for those who step in (`BusNow::air`).

use super::*;

/// What passengers feel stepping into a bus (OMSI reads the same fields: the vehicle's
/// `Cabinair_Temp` and `Cabinair_relHum`, the weather's temperature and the daylight).
#[derive(Debug, Clone, Copy, Default)]
pub struct CabinAir {
    /// °C, when the bus keeps its cabin air (every bus does: its script or the engine).
    pub temp: Option<f32>,
    /// Relative humidity, a fraction.
    pub rel_hum: f32,
    /// The temperature outside (°C).
    pub outside: f32,
    /// `Envir_Brightness`: the daylight, 0 dark .. 1.
    pub brightness: f32,
}

impl CabinAir {
    pub fn of(v: &VehicleInstance) -> CabinAir {
        CabinAir {
            temp: v.var("Cabinair_Temp").filter(|t| t.is_finite()),
            rel_hum: v
                .var("Cabinair_relHum")
                .filter(|h| h.is_finite())
                .unwrap_or(0.0),
            outside: v.host.temperature,
            brightness: v.var("Envir_Brightness").unwrap_or(1.0),
        }
    }
}
