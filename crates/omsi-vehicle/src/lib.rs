//! Vehicles.

pub mod cabin;
pub mod cam_approach;
pub mod damage_spec;
pub mod hof;
pub mod hof_template;
pub mod own_views;
pub mod paths;
pub mod rail_spec;
pub mod sound;
pub mod vehicle;

pub use cabin::PassengerCabin;
pub use damage_spec::{DamageSpec, EnginePlace, GlassKind};
pub use hof::Hof;
pub use hof_template::{HofTemplate, Slot};
pub use paths::VehiclePaths;
pub use sound::{SoundCfg, SoundEntry, VolCurve};
pub use vehicle::{Axle, Camera, Vehicle, VehicleKind, cut_box};
