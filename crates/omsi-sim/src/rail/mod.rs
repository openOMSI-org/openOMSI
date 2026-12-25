//! Rail vehicles: what kind they are, what kind of track they run on, and how they move.
//!
//! OMSI 2 has one rail kind (`[path]` type 2) and one vehicle flag for everything that
//! runs on it. Trams, metro trains and railway trains differ in how they are driven and
//! how they move - a tram brakes at 1.3 m/s² in the street, a train at 0.9 and needs a
//! kilometre to stop; a metro takes its current from a third rail, a tram from a wire -
//! so the game has to know which is which. [`RailClass`] says it for a vehicle (from what
//! its file declares, or an explicit `[rail_class]`), [`TrackClass`] for a piece of track,
//! and [`dynamics`] moves a consist along its track by the forces on it.

pub mod body;
pub mod brake;
pub mod chain;
pub mod class;
pub mod dynamics;
pub mod track;
pub mod trail;

/// Whether the rail physics beyond the original's are on: the pantograph against the wire, the
/// body on its springs, the power curve of AI trams, and grade, curve, air and adhesion for a
/// train its scripts drive.
/// They change how every existing vehicle drives, so they follow the road model: off in the
/// game (OMSI 2's behaviour), on only with the developer flag `OMSI_REALISTIC_ROAD=1`.
pub fn realistic() -> bool {
    crate::rigid::realistic_default()
}

pub use body::{Body, BodyOut, BodyParams, ROLL_SHOWN};
pub use class::{RailClass, TrackClass, TrackFacts};
pub use dynamics::{Conditions, Consist, Forces, Outcome, step};
pub use track::{RailMapConfig, TrackInfo, TrackRule, classify};
pub use trail::Trail;
