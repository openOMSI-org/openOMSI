//! Help for a bus that has broken down: the control centre sends the workshop or another bus,
//! either of which takes its minutes to come, while the passengers aboard get impatient.

use crate::VehicleInstance;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Help {
    /// The workshop's team repairs the bus where it stands.
    Workshop,
    /// Another bus takes the passengers and the duty over.
    Replacement,
}

/// The longest the repair itself keeps the bus (minutes): what takes longer is patched up to
/// drive on, and is left for the depot.
const MOST_WORK: f32 = 15.0;
/// The minutes of work on a bus whose scripts name none.
const PLAIN_WORK: f32 = 5.0;
/// The minutes another bus needs to be made ready, on top of the way.
const READY: f32 = 3.0;
/// The passengers' first word comes after this long (s), and the next ones as far apart.
const PATIENCE: f32 = 150.0;

/// Whether something is wrong with the bus. One whose scripts cannot tell is taken at the
/// driver's word.
pub fn broken(v: &mut VehicleInstance) -> bool {
    v.has_damage() || v.repair_minutes().is_none_or(|m| m > 0.0)
}

/// How long the help takes (minutes), its way being `travel`.
pub fn minutes(help: Help, travel: f32, work: Option<f32>) -> f32 {
    let travel = travel.clamp(1.0, 60.0);
    match help {
        Help::Workshop => {
            let work = work.filter(|m| *m > 0.0).unwrap_or(PLAIN_WORK);
            travel + work.min(MOST_WORK)
        }
        Help::Replacement => travel + READY,
    }
}

/// A call for help that is under way.
#[derive(Clone, Copy, Debug)]
pub struct Call {
    pub help: Help,
    /// The bus that broke down (`Player::uid`).
    pub uid: u64,
    /// Seconds until the help is done, and since the call.
    left: f32,
    pub waited: f32,
    /// When (in `waited`) the passengers speak next.
    grumble: f32,
}

/// What a frame of waiting brought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// One of the passengers has a word to say about the wait.
    Grumble,
    /// The help is there and done.
    Done,
}

impl Call {
    pub fn new(help: Help, uid: u64, minutes: f32) -> Call {
        Call {
            help,
            uid,
            left: minutes * 60.0,
            waited: 0.0,
            grumble: PATIENCE,
        }
    }

    /// The minutes still to wait, begun ones whole.
    pub fn minutes_left(&self) -> u32 {
        (self.left / 60.0).ceil().max(0.0) as u32
    }

    /// `dt` seconds pass. The help finishes only with a bus that stands.
    pub fn step(&mut self, dt: f32, standing: bool) -> Option<News> {
        self.waited += dt;
        self.left = (self.left - dt).max(0.0);
        if self.left <= 0.0 && standing {
            return Some(News::Done);
        }
        if self.waited >= self.grumble {
            self.grumble += PATIENCE;
            return Some(News::Grumble);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_work_is_the_buss_own_within_reason() {
        let shop = |work| minutes(Help::Workshop, 10.0, work);
        assert_eq!(shop(Some(7.0)), 17.0);
        assert_eq!(shop(Some(400.0)), 25.0);
        assert_eq!(shop(None), 15.0);
        assert_eq!(minutes(Help::Replacement, 10.0, Some(400.0)), 13.0);
        assert_eq!(minutes(Help::Replacement, 0.0, None), 4.0);
    }

    #[test]
    fn the_help_comes_when_its_time_is_up_and_the_bus_stands() {
        let mut c = Call::new(Help::Workshop, 1, 1.0);
        assert_eq!(c.step(59.0, true), None);
        assert_eq!(c.minutes_left(), 1);
        assert_eq!(c.step(2.0, false), None);
        assert_eq!(c.step(2.0, true), Some(News::Done));
        assert_eq!(c.waited, 63.0);
    }

    #[test]
    fn the_passengers_speak_now_and_then() {
        let mut c = Call::new(Help::Replacement, 1, 10.0);
        let words = (0..540).filter(|_| c.step(1.0, true) == Some(News::Grumble));
        assert_eq!(words.count(), 3);
    }
}
