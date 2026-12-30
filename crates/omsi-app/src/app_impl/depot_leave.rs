//! Out of the depot's gate into the shift: the picture goes dark, the shift's map is loaded and
//! the same bus stands at its start.

use super::*;
use std::thread::JoinHandle;

const FADE: f32 = 0.7;

pub(crate) enum Leaving {
    /// Told why it cannot go on, until this depot bus is away from the gate again.
    Refused(Option<String>),
    /// The picture goes dark, for so many seconds now.
    Dark(f32),
    /// The place on the shift's map is looked for.
    Placing(JoinHandle<Args>),
    /// The picture comes back on the shift's map.
    Light(f32),
}

impl Args {
    /// The shift this visit to the depot goes on with (`--shift`).
    pub(crate) fn next_shift(&self) -> Option<Args> {
        let list: Vec<String> = serde_json::from_str(self.shift.as_deref()?).ok()?;
        let parsed = <Args as clap::Parser>::try_parse_from(
            std::iter::once("openomsi".to_string()).chain(list),
        );
        parsed
            .inspect_err(|e| log::warn!("the shift after the depot: {e}"))
            .ok()
    }
}

fn is_at(exit: Option<[f64; 3]>, x: f64, y: f64) -> bool {
    exit.is_some_and(|[ex, ey, radius]| (x - ex).hypot(y - ey) < radius)
}

/// Asked before the depot is let go: a map that fails later ends the game.
fn map_opens(root: &std::path::Path, map: &str) -> bool {
    let file = omsi_cfg::resolve_path(root, map);
    omsi_map::GlobalCfg::load(&file)
        .inspect_err(|e| log::warn!("the shift's map: {e:#}"))
        .is_ok()
}

impl App {
    /// Called before simulation and drawing: false while there is no world to show.
    pub(crate) fn tick_leaving(&mut self, event_loop: &ActiveEventLoop, dt: f32) -> bool {
        use Leaving::*;
        let dt = dt.min(0.05);
        let next = match self.session.depot_ids.leaving.take() {
            None => {
                self.look_for_the_exit();
                return true;
            }
            Some(Refused(bus)) if bus == self.args.depot && self.at_the_exit() => Refused(bus),
            Some(Refused(_)) => return true,
            Some(Dark(t)) if t < FADE => Dark(t + dt),
            Some(Dark(_)) => return !self.leave_for_the_shift(),
            Some(Placing(job)) if !job.is_finished() => {
                self.gfx.loading.update(
                    omsi_loading::Phase::Map,
                    omsi_ui::tr("Opening map"),
                    "",
                    omsi_loading::Progress::Indeterminate,
                );
                self.present_loading();
                self.session.depot_ids.leaving = Some(Placing(job));
                return false;
            }
            Some(Placing(job)) => {
                match job.join() {
                    Ok(args) => self.args = args,
                    Err(_) => log::error!("the shift's start could not be worked out"),
                }
                self.session.depot_ids.leaving = Some(Light(0.0));
                self.load_world_now(event_loop);
                return false;
            }
            // (no camera: the map is still loading)
            Some(Light(t)) if self.camera.is_none() => Light(t),
            Some(Light(t)) if t < FADE => Light(t + dt),
            Some(Light(_)) => return true,
        };
        self.session.depot_ids.leaving = Some(next);
        true
    }

    fn at_the_exit(&self) -> bool {
        if self.args.shift.is_none() || self.session.on_foot.is_some() {
            return false;
        }
        let (Some(w), Some(p)) = (self.world.as_ref(), self.player.as_ref()) else {
            return false;
        };
        is_at(w.global.exit, p.vehicle.position.x, p.vehicle.position.y)
    }

    fn look_for_the_exit(&mut self) {
        if !self.at_the_exit() {
            return;
        }
        let Some(shift) = self.args.next_shift() else {
            return;
        };
        let refusal = if shift.depot != self.args.depot {
            let bus = shift.depot.map(|id| crate::depot_visit::told(&id));
            omsi_ui::i18n::tr_fill(
                "Your shift is driven with {bus}",
                &[("{bus}", &bus.unwrap_or_default())],
            )
        } else if !map_opens(&self.args.root, &shift.map) {
            format!("{}: {}", omsi_ui::tr("No map found"), shift.map)
        } else {
            self.session.depot_ids.leaving = Some(Leaving::Dark(0.0));
            return;
        };
        self.service_msg = Some((refusal, 6.0));
        self.session.depot_ids.leaving = Some(Leaving::Refused(self.args.depot.clone()));
    }

    /// Whether the depot is left: its world is gone and the shift's is on its way.
    pub(super) fn leave_for_the_shift(&mut self) -> bool {
        let (Some(mut next), Some(p)) = (self.args.next_shift(), self.player.as_ref()) else {
            return false;
        };
        crate::game_panels::take_control::as_it_is(&mut next, &p.vehicle);
        next.same_bus = true;
        next.paint = (p.vehicle.host.paint_scheme.flatten()).map(|i| i.to_string());
        // (a save of the yard loaded later in this game goes on with the shift again)
        next.shift = self.args.shift.clone();
        next.exit_after = self.args.exit_after;
        next.root = self.args.root.clone();
        let cycle = (self.session.weather_cycle.take())
            .filter(|_| crate::weather_cycle::is_cycle(next.weather.as_deref()));
        if cycle.is_some() {
            next.weather = self.args.weather.clone();
        }
        self.settle_depot_switch(true);
        self.save_career();
        self.save_session();
        self.record_depot_bus();
        self.session.career = Default::default();
        self.session.depot_base = Default::default();
        self.clear_room_world();
        self.session.weather_cycle = cycle;
        self.args.depot = None;
        let placing = std::thread::spawn(move || {
            crate::start_on_duty(&mut next);
            next
        });
        self.session.depot_ids.leaving = Some(Leaving::Placing(placing));
        true
    }

    /// The dark over the picture on the way out, in place of the closed pause menu.
    pub(super) fn frame_fade(&mut self, dt: f32) -> bool {
        let dark = match &self.session.depot_ids.leaving {
            Some(Leaving::Dark(t)) => t / FADE,
            Some(Leaving::Light(t)) => 1.0 - t / FADE,
            _ => return false,
        };
        let Some(s) = self.gfx.surface.as_ref() else {
            return false;
        };
        let (w, h) = (s.config.width as f32, s.config.height as f32);
        self.shell.begin(w, h, 1.0, dt);
        self.shell.opaque = false;
        let all = omsi_ui::Rect::new(0.0, 0.0, w, h);
        let black = omsi_ui::Color::BLACK.alpha(dark.clamp(0.0, 1.0));
        self.shell.ui.p().rect(all, black);
        self.shell.finish();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn the_shift_comes_with_the_visit() {
        let shift = r#"["--map","maps/M/global.cfg","--depot","b7","--line","5"]"#;
        let args = Args::parse_from(["openomsi", "--on-foot", "--shift", shift]);
        let next = args.next_shift().unwrap();
        assert_eq!(
            (next.map.as_str(), next.depot.as_deref()),
            ("maps/M/global.cfg", Some("b7"))
        );
        assert!(!next.on_foot && next.shift.is_none());
        let broken = Args::parse_from(["openomsi", "--shift", r#"["--no-such-thing"]"#]);
        assert!(broken.next_shift().is_none());
    }

    #[test]
    fn a_shift_on_a_missing_map_stays_at_the_depot() {
        assert!(!map_opens("none".as_ref(), "maps/M/global.cfg"));
    }

    #[test]
    fn a_map_without_an_exit_is_never_left() {
        assert!(!is_at(None, 0.0, 0.0));
        assert!(is_at(Some([94.0, 88.0, 7.0]), 96.0, 92.0));
        assert!(!is_at(Some([94.0, 88.0, 7.0]), 94.0, 98.0));
    }
}
