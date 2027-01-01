//! The once-a-minute look: a leak is traced by itself and told with the code behind it.

use crate::growth::{Growth, Step};
use crate::{Live, held, live, minute_passed, pause, stop, trace};

const EVERY: usize = 1 << 20;
const TOLD: usize = 8;
/// Less than this may be chance.
const ENOUGH: u64 = 10_000_000;

#[derive(Default)]
pub struct Watch {
    growth: Growth,
    since: Option<(Live, u64)>,
}

impl Watch {
    /// One minute later the program holds `bytes`, its heap and all else. `forced`: trace all
    /// the time. What there is to say goes to `tell`, a report from a thread of its own.
    pub fn minute(&mut self, bytes: u64, forced: bool, tell: fn(String)) {
        // (not the program's allocator, as on a phone)
        if live().total() == 0 {
            return;
        }
        minute_passed();
        match self.growth.minute(bytes, forced) {
            Step::Nothing => {}
            Step::Trace => {
                self.since = Some((live(), bytes));
                trace(EVERY);
                if !forced {
                    tell("it grows every minute: noted from now on is which code asks for memory and keeps it".into());
                }
            }
            Step::Report => {
                let Some((before, had)) = self.since.take() else {
                    return;
                };
                let now = live();
                let head = headline(&before, &now, bytes as i64 - had as i64);
                let report = move || {
                    // (or a thread of the game waits while the names are looked up)
                    pause();
                    let mut lines = vec![head];
                    for (n, h) in (held(1, TOLD).into_iter())
                        .filter(|h| h.bytes >= ENOUGH)
                        .enumerate()
                    {
                        lines.push(format!(
                            "kept {}: about {} MB ({} noted), asked for by {}",
                            n + 1,
                            h.bytes / 1_000_000,
                            h.blocks,
                            h.stack
                        ));
                    }
                    stop();
                    lines.into_iter().for_each(tell);
                };
                if (std::thread::Builder::new().name("heap report".into()))
                    .spawn(report)
                    .is_err()
                {
                    stop();
                }
            }
        }
    }
}

fn headline(before: &Live, now: &Live, grown: i64) -> String {
    let own = now.total() as i64 - before.total() as i64;
    format!(
        "{:+} MB while noted: {:+} MB in use by the program itself (by block size: {}), {:+} MB freed and kept, or outside it (driver, system)",
        grown / 1_000_000,
        own / 1_000_000,
        now.grown_since(before),
        (grown - own) / 1_000_000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leak_of_the_driver_is_not_laid_on_the_program() {
        let before = Live([0; crate::CLASSES]);
        let mut now = before;
        now.0[16] = 90_000_000;
        now.0[22] = 10_000_000;
        assert_eq!(
            headline(&before, &now, 2_100_000_000),
            "+2100 MB while noted: +100 MB in use by the program itself (by block size: 64 KB +90 MB, 4 MB +10 MB), +2000 MB freed and kept, or outside it (driver, system)"
        );
    }
}
