//! The throttle, brake, clutch and steering keys: they work the pedals and the wheel, and
//! the script's trigger of the same name runs too, as in Omsi.exe - a tram's controller
//! notched by the throttle and `steering_neutral` keys (Rathgeber M5.65, #4616).

use super::{Player, QueuedTriggerRelease};
use omsi_sim::EngineAction;

/// The engine actions held whose trigger is told again every frame, as a held key of
/// keyboard.cfg is (see [`super::HeldRepeat`]), whatever worked them: a keyboard.cfg key
/// with the held flag, the game's own driving keys (arrows, WASD), a controller's button,
/// the touch pedals or a remote. The flag is "went down since the last frame" (its press
/// was that frame's call).
#[derive(Default)]
pub(crate) struct EngineRepeat(Vec<(EngineAction, bool)>);

impl Player {
    /// A pedal or wheel key from anything but a keyboard.cfg entry: held, its trigger is
    /// told every frame.
    pub(crate) fn engine_key(&mut self, a: EngineAction, pressed: bool) {
        self.engine_key_held(a, pressed, true);
    }

    /// `repeat`: the trigger is told every frame the key stays down (a keyboard.cfg entry
    /// without the held flag is told once).
    pub(super) fn engine_key_held(&mut self, a: EngineAction, pressed: bool, repeat: bool) {
        // (a driving key let go that was never down here - pressed under Shift as another
        // key - has no `_off` to give)
        let was_down = self.axes.held(a);
        self.axes.set(a, pressed);
        let name = a.name();
        if pressed && was_down {
            // a second press of a key already down (the arrow key and Num8 together, a
            // remote sending its press again) is not a new press: its trigger is not told
            // twice, it only joins the frame's repeat if it is a held one
            if repeat && !self.engine_repeat.0.iter().any(|(b, _)| *b == a) {
                self.engine_repeat.0.push((a, false));
            }
            return;
        }
        self.engine_repeat.0.retain(|(b, _)| *b != a);
        if pressed {
            if repeat {
                self.engine_repeat.0.push((a, true));
            }
            if self.vehicle.trigger(name) {
                self.mark_momentary_trigger(name);
            }
        } else if was_down {
            // (the first of two keys let go lets go of the pedal too: the script hears it
            // as the axes do)
            if self.take_momentary_frame_marker(name) {
                self.queued_trigger_releases
                    .push(QueuedTriggerRelease::Engine(a));
            } else {
                self.vehicle.trigger(&format!("{name}_off"));
            }
        }
    }

    /// Tell the held engine actions' triggers again (once a frame, from `tick`).
    pub(super) fn repeat_engine_keys(&mut self) {
        let due: Vec<EngineAction> = self
            .engine_repeat
            .0
            .iter_mut()
            .filter_map(|(a, fresh)| (!std::mem::take(fresh)).then_some(*a))
            .collect();
        // (the script's trigger only, as Omsi.exe calls it: no alias, no log line a frame)
        for a in due {
            if self.vehicle.ty.program.trigger(a.name()).is_some() {
                self.vehicle.trigger(a.name());
            }
        }
    }

    /// Let go of every pedal and wheel key, giving the `_off` of each one held: a key-up
    /// that never comes (focus lost, the editor opened, the driver gone on foot) left the
    /// script's `throttle` on without its `throttle_off`.
    pub(crate) fn release_engine_keys(&mut self) {
        for a in EngineAction::ALL {
            // Focus loss/editor entry must release even without another simulation frame.
            let mut queued = false;
            self.queued_trigger_releases.retain(|release| {
                let matched = matches!(release, QueuedTriggerRelease::Engine(b) if *b == a);
                queued |= matched;
                !matched
            });
            self.take_momentary_frame_marker(a.name());
            if self.axes.held(a) || queued {
                self.vehicle.trigger(&format!("{}_off", a.name()));
            }
        }
        self.engine_repeat.0.clear();
        self.axes.release_all();
    }
}
