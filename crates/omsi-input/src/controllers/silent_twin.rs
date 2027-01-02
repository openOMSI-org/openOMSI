//! A pad Windows lists twice, as the system's gamepad and as a DirectInput device: the
//! second is used where the first never says anything (#5667).

const PRESSES: u8 = 3;

#[derive(Default)]
pub(super) struct SilentTwins {
    system_heard: bool,
    presses: Vec<(String, u8)>,
}

impl SilentTwins {
    // shortcut: one answering system pad keeps all on the system's entry, until twins are paired
    pub(super) fn hear_system(&mut self) {
        self.system_heard = true;
    }

    pub(super) fn is_used(&self, guid: impl Fn() -> String) -> bool {
        !self.system_heard && !self.presses.is_empty() && {
            let guid = guid();
            (self.presses.iter()).any(|(g, n)| *n >= PRESSES && *g == guid)
        }
    }

    /// A button of a device left out for its twin moved: whether the device counts from now on.
    pub(super) fn button(&mut self, guid: &str, down: bool) -> bool {
        let k = match self.presses.iter().position(|(g, _)| g == guid) {
            Some(k) => k,
            None if self.system_heard || !down => return false,
            None => {
                self.presses.push((guid.to_string(), 0));
                self.presses.len() - 1
            }
        };
        let n = &mut self.presses[k].1;
        if down && !self.system_heard && *n < PRESSES {
            *n += 1;
        }
        // (a button held as the system's entry woke up is still let go)
        *n >= PRESSES && (!down || !self.system_heard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(t: &mut SilentTwins, guid: &str) -> bool {
        let down = t.button(guid, true);
        t.button(guid, false);
        down
    }

    #[test]
    fn a_pad_whose_system_entry_stays_silent_is_read_through_directinput() {
        let mut t = SilentTwins::default();
        assert!(!press(&mut t, "pad") && !press(&mut t, "pad"));
        assert!(!t.is_used(|| "pad".into()));
        assert!(press(&mut t, "pad"), "the third press counts");
        assert!(t.is_used(|| "pad".into()) && !t.is_used(|| "other".into()));
    }

    #[test]
    fn a_pad_goes_back_to_the_system_entry_once_that_one_speaks() {
        let mut t = SilentTwins::default();
        press(&mut t, "pad");
        press(&mut t, "pad");
        assert!(t.button("pad", true));
        t.hear_system();
        assert!(t.button("pad", false), "the button held is let go");
        assert!(!t.button("pad", true) && !t.is_used(|| "pad".into()));
    }

    #[test]
    fn a_pad_the_system_reads_is_not_read_twice() {
        let mut t = SilentTwins::default();
        press(&mut t, "pad");
        t.hear_system();
        for _ in 0..9 {
            assert!(!press(&mut t, "pad"));
        }
        assert!(!t.is_used(|| "pad".into()));
    }
}
