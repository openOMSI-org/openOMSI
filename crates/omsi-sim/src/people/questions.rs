//! Passengers' questions ("Passengers ask the driver", #5338): somebody in the doorway of the
//! player's bus wants to know whether it stops where they are going, when it gets there or
//! whether it is the right way. The answers come from the duty's stops and times. A wrong one
//! annoys them or leaves them behind; without an answer they make up their own mind.

use super::*;
use crate::timetable_run::PlayerDuty;

/// One in so many of those stepping in asks.
const ONE_IN: u64 = 14;
/// They wait this long for an answer (s).
pub const PATIENCE: f64 = 12.0;
/// "Yes" and "No" among the answers.
const YES: usize = 0;
const NO: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Does this bus stop at ...?
    Stops,
    /// Is this the right direction for ...?
    Direction,
    /// When do we get to ...? With the answers offered (minutes).
    When([u32; 3]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub ask: Ask,
    pub stop: String,
    right: usize,
}

/// What an answer makes the asker do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outcome {
    boards: bool,
    annoyed: bool,
}

impl Question {
    pub fn answers(&self) -> usize {
        match self.ask {
            Ask::When(_) => 3,
            _ => 2,
        }
    }

    /// `answer`: what the driver said; none: nothing.
    fn outcome(&self, answer: Option<usize>) -> Outcome {
        let said = answer.unwrap_or(self.right);
        Outcome {
            boards: matches!(self.ask, Ask::When(_)) || said == YES,
            annoyed: said != self.right,
        }
    }
}

/// A question that has been put to the driver.
#[derive(Clone, Debug)]
struct Asked {
    who: u32,
    question: Question,
    since: f64,
    answer: Option<usize>,
}

/// A stop of the trip under way: its name, its time (s) and whether it lies ahead.
type Call = (String, f64, bool);

#[derive(Clone, Debug, Default)]
pub struct Questions {
    /// The setting "Passengers ask the driver".
    pub on: bool,
    now: Option<Asked>,
    /// The trip and the stop of it `route` was read at.
    read: Option<(u64, usize)>,
    route: Vec<Call>,
    late: f64,
    /// Whether the last answer was right, until the game has told it.
    judged: Option<bool>,
}

impl Questions {
    /// The question waiting for an answer at `time`.
    pub fn open(&self, time: f64) -> Option<&Question> {
        let q = self.now.as_ref()?;
        (q.answer.is_none() && time < q.since + PATIENCE).then_some(&q.question)
    }

    /// The driver answers; false when nobody asked or there is no such answer.
    pub fn answer(&mut self, k: usize) -> bool {
        let Some(q) = self.now.as_mut().filter(|q| q.answer.is_none()) else {
            return false;
        };
        if k >= q.question.answers() {
            return false;
        }
        q.answer = Some(k);
        self.judged = Some(k == q.question.right);
        true
    }

    pub fn take_judged(&mut self) -> Option<bool> {
        self.judged.take()
    }

    /// Once a frame: where the duty is, and a question nobody stands there for any more.
    pub(super) fn follow(&mut self, duty: Option<&PlayerDuty>, day_time: f64, time: f64) {
        if (self.now.as_ref()).is_some_and(|q| time > q.since + PATIENCE + 3.0) {
            self.now = None;
        }
        let Some(d) = duty.filter(|_| self.on) else {
            self.read = None;
            self.route.clear();
            return;
        };
        self.late = d.delay(day_time);
        let read = Some((d.trip_run(), d.next_stop));
        if self.read != read {
            self.read = read;
            let calls = d.trip().stops.iter().enumerate().filter(|(_, s)| s.calls());
            self.route = calls
                .map(|(k, s)| (s.name.trim().to_string(), s.arr, k > d.next_stop))
                .collect();
        }
    }
}

/// A question about the `route`, from somebody bound for `dest`; `r`: random numbers.
fn question(
    route: &[Call],
    late: f64,
    now: f64,
    dest: Option<&str>,
    r: [u64; 3],
) -> Option<Question> {
    let ahead: Vec<&Call> = route.iter().filter(|c| c.2).collect();
    let any = ahead.get(r[1] as usize % ahead.len().max(1))?;
    let theirs = dest.and_then(|d| ahead.iter().find(|c| c.0.eq_ignore_ascii_case(d.trim())));
    let to = *theirs.unwrap_or(any);
    // (some have got it wrong: the bus has been there and does not come by again)
    let been = |c: &&Call| !c.2 && ahead.iter().all(|a| a.0 != c.0);
    let behind: Vec<&Call> = route.iter().filter(been).collect();
    let wrong = (r[2] % 3 == 0)
        .then(|| behind.get(r[1] as usize % behind.len().max(1)))
        .flatten();
    let ask = match r[0] % 3 {
        0 => {
            let day = 86_400.0;
            let wait = (to.1 + late - now + day * 0.5).rem_euclid(day) - day * 0.5;
            let m = (wait / 60.0).round().max(1.0) as u32;
            let step = (m / 2).max(4);
            // (the right one is not always the first)
            let mut offered = match r[2] % 3 {
                0 => [m, m + step, m + 2 * step],
                _ if m > step => [m - step, m, m + step],
                _ => [m, m + step, m + 3 * step],
            };
            offered.sort_unstable();
            let right = offered.iter().position(|x| *x == m)?;
            return Some(Question {
                ask: Ask::When(offered),
                stop: to.0.clone(),
                right,
            });
        }
        1 => Ask::Stops,
        _ => Ask::Direction,
    };
    Some(Question {
        ask,
        stop: wrong.map_or(&to.0, |c| &c.0).clone(),
        right: if wrong.is_some() { NO } else { YES },
    })
}

impl PeopleSim {
    /// The player's duty as the questions are about it (once a frame).
    pub fn follow_duty(&mut self, duty: Option<&PlayerDuty>) {
        self.questions.follow(duty, self.time_of_day, self.time);
    }

    /// Passenger `i` stands in the doorway of the player's bus: they greet, or ask something
    /// and wait for the answer (none: they still do). What they do then: go on to their place,
    /// or back to the stop.
    pub(super) fn talk_at_the_door(&mut self, i: usize, bn: &BusNow) -> Option<Task> {
        if bn.id != BusId::Player {
            return Some(Task::InBusToPlace);
        }
        let who = self.people[i].id;
        let mut out = Outcome {
            boards: true,
            annoyed: false,
        };
        match self.questions.now.clone() {
            Some(q) if q.who == who => {
                if q.answer.is_none() && self.time < q.since + PATIENCE {
                    return None;
                }
                out = q.question.outcome(q.answer);
                self.questions.now = None;
            }
            None if self.asks_something(i) => return None,
            _ => {}
        }
        if out.boards {
            let content = self.content;
            self.greet_or_complain(i, bn);
            if out.annoyed {
                self.content = content;
            }
            return Some(Task::InBusToPlace);
        }
        if let Some(k) = self.pax(i).and_then(|p| p.seat) {
            self.free_seat(bn.id, k);
        }
        let open = bn.entry_open.iter().any(|o| *o);
        let p = self.pax_mut(i)?;
        p.seat = None;
        super::access::access_reset(p);
        // (not back to the door they have just turned round at)
        (p.shunned, p.shunned_open) = (Some(bn.id), open);
        Some(Task::WalkingToBusstop)
    }

    /// Whether passenger `i` asks the driver something now.
    fn asks_something(&mut self, i: usize) -> bool {
        if self.questions.route.is_empty() || self.rand() % ONE_IN != 0 {
            return false;
        }
        let r = [self.rand(), self.rand(), self.rand()];
        let dest = self.pax(i).and_then(|p| p.dest.clone());
        let q = &self.questions;
        let asked = question(&q.route, q.late, self.time_of_day, dest.as_deref(), r);
        let who = self.people[i].id;
        let since = self.time;
        self.questions.now = asked.map(|question| Asked {
            who,
            question,
            since,
            answer: None,
        });
        self.questions.now.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route() -> Vec<Call> {
        let call = |n: &str, t: f64, ahead| (n.to_string(), t, ahead);
        vec![
            call("Depot", 0.0, false),
            call("Market", 600.0, true),
            call("Station", 1800.0, true),
        ]
    }

    #[test]
    fn they_ask_about_their_own_stop() {
        for kind in [1, 2] {
            let q = question(&route(), 0.0, 0.0, Some("station"), [kind, 0, 1]).unwrap();
            assert_eq!((q.stop.as_str(), q.right, q.answers()), ("Station", YES, 2));
            let boards = |a| q.outcome(a).boards;
            assert_eq!(
                [boards(None), boards(Some(YES)), boards(Some(NO))],
                [true, true, false]
            );
            assert!(q.outcome(Some(NO)).annoyed && !q.outcome(None).annoyed);
        }
    }

    #[test]
    fn a_stop_the_bus_has_left_behind_is_a_no() {
        let q = question(&route(), 0.0, 0.0, Some("Station"), [1, 0, 3]).unwrap();
        assert_eq!((q.stop.as_str(), q.right), ("Depot", NO));
        assert!(!q.outcome(Some(NO)).annoyed && !q.outcome(Some(NO)).boards);
        assert!(q.outcome(Some(YES)).annoyed && q.outcome(Some(YES)).boards);
        assert!(!q.outcome(None).boards);
    }

    #[test]
    fn the_time_counts_the_delay() {
        for r in 0..3 {
            let q = question(&route(), 300.0, 900.0, Some("Station"), [0, 0, r]).unwrap();
            let Ask::When(m) = q.ask else { panic!("{q:?}") };
            assert_eq!(m[q.right], 20);
            assert!(m[0] < m[1] && m[1] < m[2], "{m:?}");
        }
        // (past midnight)
        let mut late = route();
        late[2].1 = 86_400.0 + 60.0;
        let q = question(&late, 0.0, 86_100.0 - 86_400.0, Some("Station"), [0, 0, 0]).unwrap();
        assert!(matches!(q.ask, Ask::When(m) if m[q.right] == 6));
    }

    #[test]
    fn nobody_asks_where_nothing_lies_ahead() {
        let mut r = route();
        r.iter_mut().for_each(|c| c.2 = false);
        assert_eq!(question(&r, 0.0, 0.0, None, [0, 1, 2]), None);
    }

    #[test]
    fn an_answer_counts_once() {
        let mut q = Questions::default();
        assert!(!q.answer(0));
        q.now = Some(Asked {
            who: 1,
            question: question(&route(), 0.0, 0.0, None, [1, 0, 1]).unwrap(),
            since: 5.0,
            answer: None,
        });
        assert!(q.open(6.0).is_some() && q.open(5.0 + PATIENCE).is_none());
        assert!(!q.answer(2));
        assert!(q.answer(0) && !q.answer(1));
        assert_eq!((q.take_judged(), q.take_judged()), (Some(true), None));
    }
}
