//! Every price and every rate of the career, in one place.

use super::{Campaign, Difficulty};
use serde::Serialize;

pub const OWNER_SAVINGS: i64 = 9_000;

/// A day's wage by chapter: trainee, employee, driver with a line of their own.
pub const WAGES: [i64; 3] = [110, 150, 190];
pub const GOOD_TRIP: i64 = 8;
pub const GREAT_TRIP: i64 = 20;
pub const GOAL_BONUS: i64 = 25;

/// What a contract pays for a trip: a fixed part and one by the kilometre.
pub const TRIP_BASE: f64 = 50.0;
pub const TRIP_KM: f64 = 7.0;
/// The owner's own trips earn this many times a hired driver's: driving is worth more than
/// watching others drive.
pub const OWN_TRIP: f64 = 2.2;
pub const DRIVER_TRIPS: u32 = 5;
pub const MISSED_TRIP: i64 = 20;

pub const ENERGY_KM: f64 = 0.45;
pub const ENERGY_KM_ELECTRIC: f64 = 0.2;
pub const WEAR_TRIP: f64 = 0.35;
pub const REPAIR_POINT: i64 = 22;
pub const WASH: i64 = 30;
pub const INSPECTION: i64 = 280;
pub const INSPECTION_DAYS: i64 = 84;
pub const UNFIT: f64 = 25.0;

pub const PLACE: i64 = 1_500;
pub const WORKSHOP: i64 = 12_000;
pub const CHARGERS: i64 = 18_000;
pub const SECOND_DEPOT: i64 = 20_000;
pub const DEPOT_RENT: i64 = 90;
pub const DEPOT_PLACES: u32 = 3;
pub const DEPOT_MAX: u32 = 20;

pub const TRAINING: i64 = 400;
pub const LOAN_WEEK: f64 = 0.05;
pub const LOAN_INTEREST: f64 = 0.004;
pub const CONTRACT_DAYS: i64 = 28;

impl Difficulty {
    /// The mark from which a trip counts as a good one.
    pub fn good(self) -> f64 {
        match self {
            Difficulty::Easy => 60.0,
            Difficulty::Normal => 70.0,
            Difficulty::Hard => 80.0,
        }
    }

    /// The mark of a first class trip.
    pub fn great(self) -> f64 {
        match self {
            Difficulty::Easy => 82.0,
            Difficulty::Normal => 92.0,
            Difficulty::Hard => 96.0,
        }
    }

    /// The weeks in the red after which the bank closes the company; none closes it.
    pub fn red_weeks(self) -> Option<u32> {
        match self {
            Difficulty::Easy => None,
            Difficulty::Normal => Some(3),
            Difficulty::Hard => Some(2),
        }
    }

    pub fn breakdowns(self) -> f64 {
        match self {
            Difficulty::Easy => 0.0,
            Difficulty::Normal => 1.0,
            Difficulty::Hard => 1.8,
        }
    }
}

/// What the office asks for its services now, for the launcher to write on its buttons.
#[derive(Serialize, Clone, Debug)]
pub struct Prices {
    pub place: i64,
    pub workshop: i64,
    pub chargers: i64,
    pub depot: i64,
    pub training: i64,
    pub wash: i64,
    pub inspection: i64,
    pub repair_point: i64,
    pub credit: i64,
}

impl Prices {
    pub fn of(c: &Campaign) -> Prices {
        let workshop = c.firm.as_ref().is_some_and(|f| f.has_workshop());
        Prices {
            place: PLACE,
            workshop: WORKSHOP,
            chargers: CHARGERS,
            depot: SECOND_DEPOT,
            training: TRAINING,
            wash: WASH,
            inspection: INSPECTION,
            repair_point: if workshop {
                REPAIR_POINT / 2
            } else {
                REPAIR_POINT
            },
            credit: c.firm.as_ref().map_or(0, |f| f.credit()),
        }
    }
}
