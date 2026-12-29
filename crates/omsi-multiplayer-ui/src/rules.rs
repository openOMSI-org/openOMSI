/// The rules of the chat and the voice chat, which wait until the player has accepted them.
#[derive(Default)]
pub struct OnlineRules {
    pub accepted: Option<bool>,
    /// The chat was opened or a talk key pressed: shown as soon as the mouse is free for it.
    pub asked: bool,
    pub put_off: bool,
    pub shown: bool,
}

impl OnlineRules {
    /// `room`: the card may come up by itself; `mouse`: it may take the mouse when asked for.
    pub fn step(&mut self, wanted: bool, room: bool, mouse: bool) {
        let accepted = self.accepted == Some(true);
        self.shown = !accepted && ((self.asked && mouse) || (wanted && room && !self.put_off));
    }

    pub fn accept(&mut self) {
        (self.accepted, self.shown) = (Some(true), false);
    }

    /// Whether they were shown.
    pub fn put_off(&mut self) -> bool {
        (self.asked, self.put_off) = (false, true);
        std::mem::take(&mut self.shown)
    }

    /// The session is over: they may come up again in the next one.
    pub fn session_over(&mut self) {
        (self.asked, self.put_off, self.shown) = (false, false, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_wait_for_room_unless_the_chat_is_opened() {
        let mut r = OnlineRules {
            accepted: Some(false),
            ..Default::default()
        };
        let shown = |r: &mut OnlineRules, wanted, room, mouse| {
            r.step(wanted, room, mouse);
            r.shown
        };
        assert!(!shown(&mut r, true, false, true) && !shown(&mut r, false, true, true));
        assert!(shown(&mut r, true, true, true));
        assert!(r.put_off() && !r.shown);
        assert!(!shown(&mut r, true, true, true));
        r.asked = true;
        assert!(!shown(&mut r, true, false, false), "the mouse steers");
        assert!(shown(&mut r, true, false, true));
        r.accept();
        assert!(!shown(&mut r, true, true, true));
    }
}
