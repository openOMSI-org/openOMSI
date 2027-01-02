//! When a program's memory grows as a leak does, from one look a minute.

use std::collections::VecDeque;

/// So many minutes in a row, each a step up, and together this much.
const MINUTES: usize = 5;
const EACH: u64 = 60_000_000;
const TOGETHER: u64 = 700_000_000;
const TRACED_FOR: u32 = 4;
/// After a report: only this much more is worth another.
const NEXT: u64 = 3_000_000_000;
const REPORTS: u32 = 4;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Step {
    Nothing,
    Trace,
    /// The blocks asked for since [`Step::Trace`] and still held are the ones to tell.
    Report,
}

#[derive(Default)]
pub struct Growth {
    last: VecDeque<u64>,
    /// It has grown as a leak does.
    pub climbed: bool,
    traced: Option<u32>,
    reported: u32,
    reported_at: u64,
}

impl Growth {
    /// One minute later the program holds `bytes`. `forced`: trace whatever they do.
    pub fn minute(&mut self, bytes: u64, forced: bool) -> Step {
        self.last.push_back(bytes);
        if self.last.len() > MINUTES + 1 {
            self.last.pop_front();
        }
        self.climbed |= self.climbs();
        if let Some(n) = &mut self.traced {
            *n += 1;
            if *n < TRACED_FOR {
                return Step::Nothing;
            }
            self.traced = None;
            self.reported += 1;
            self.reported_at = bytes;
            return Step::Report;
        }
        let due = self.reported < REPORTS
            && self.climbs()
            && (self.reported == 0 || bytes > self.reported_at + NEXT);
        if due || forced {
            self.traced = Some(0);
            return Step::Trace;
        }
        Step::Nothing
    }

    fn climbs(&self) -> bool {
        let l = &self.last;
        l.len() == MINUTES + 1
            && l.iter().zip(l.iter().skip(1)).all(|(a, b)| *b >= a + EACH)
            && l[MINUTES] >= l[0] + TOGETHER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(mb: impl IntoIterator<Item = u64>) -> Vec<(usize, Step)> {
        let mut g = Growth::default();
        (mb.into_iter().enumerate())
            .map(|(minute, mb)| (minute, g.minute(mb * 1_000_000, false)))
            .filter(|(_, s)| *s != Step::Nothing)
            .collect()
    }

    #[test]
    fn a_steady_climb_is_traced_and_told_and_again_only_much_later() {
        let leak = steps((0..30).map(|n| 3200 + n * 500));
        let expected = [
            (5, Step::Trace),
            (9, Step::Report),
            (16, Step::Trace),
            (20, Step::Report),
            (27, Step::Trace),
        ];
        assert_eq!(leak, expected);
    }

    #[test]
    fn a_new_part_of_the_map_is_no_leak() {
        let drive = [
            3900, 4300, 4600, 4650, 4640, 5000, 5100, 5050, 5200, 5210, 5600,
        ];
        assert_eq!(steps(drive), []);
        assert_eq!(steps((0..60).map(|n| 3904 + n * 16)), []);
    }
}
