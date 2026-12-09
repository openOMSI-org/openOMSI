//! The developer tools' hot reload, the game's side: a file of the player's bus read again
//! (the tools ask for it with `reload <kind>`: on a button, or when they saw the file
//! change) and taken over by the bus as it drives (see
//! `omsi_sim::VehicleInstance::reload_definition` and the others). What cannot be taken over
//! is said, and the bus goes on as it was.

use omsi_devtools::ReloadKind as Kind;

use crate::App;

impl App {
    /// Read `kind` of the player's bus's files again and give it to the bus.
    pub(crate) fn devtools_reload(&mut self, kind: Kind) {
        let scripts_changed = self
            .devtools
            .as_deref()
            .is_some_and(|d| d.modding.scripts_changed);
        let msg = match self.player.as_mut() {
            None => "no bus of one's own".to_string(),
            Some(p) => {
                let at = std::time::Instant::now();
                let r = match kind {
                    Kind::Paths => reload_cabin(p, self.session.humans.as_mut()),
                    Kind::Sound => match self.sound.audio.as_ref() {
                        Some(a) => {
                            if let Some(mut s) = p.sounds.take() {
                                s.stop_all(a);
                            }
                            p.load_sounds(a);
                            Ok(format!(
                                "{} sounds",
                                p.sounds.as_ref().map(|s| s.len()).unwrap_or(0)
                            ))
                        }
                        None => Err("no sound".to_string()),
                    },
                    Kind::Bus => omsi_vehicle::Vehicle::load(&p.vehicle.ty.def.path)
                        .map_err(|e| e.to_string())
                        .and_then(|def| p.vehicle.reload_definition(def))
                        .map(|()| {
                            p.mirrors_dirty = true;
                            format!(
                                "{} mirrors, {} driver views",
                                p.vehicle.ty.def.cameras_reflexion.len(),
                                p.vehicle.ty.def.cameras_driver.len()
                            )
                        }),
                    Kind::Model => {
                        let def = &p.vehicle.ty.def;
                        match def
                            .model
                            .as_ref()
                            .map(|m| omsi_cfg::resolve_path(def.dir(), m))
                        {
                            Some(path) => omsi_model::Model::load(&path)
                                .map_err(|e| e.to_string())
                                .and_then(|m| p.vehicle.reload_model(m))
                                .map(|()| {
                                    "animations, lights and visibility taken over".to_string()
                                }),
                            None => Err("the bus has no model".to_string()),
                        }
                    }
                    Kind::Constfiles if scripts_changed => {
                        Err("a script changed since: place the bus anew".to_string())
                    }
                    Kind::Constfiles => {
                        let program = p.vehicle.recompile(&self.args.root);
                        p.vehicle
                            .reload_program(program)
                            .map(|()| "constants and curves taken over".to_string())
                    }
                    Kind::Scripts => {
                        Err("scripts are not read again: place the bus anew".to_string())
                    }
                };
                let name = kind.label();
                match r {
                    Ok(what) => format!(
                        "Reloaded {name} in {:.0} ms: {what}",
                        at.elapsed().as_secs_f64() * 1000.0
                    ),
                    Err(why) => format!("Reload failed for {name}: {why}"),
                }
            }
        };
        let msg = omsi_ui::tr(&msg).into_owned();
        // (the overlays and the list of files follow what the bus has now)
        match (self.devtools.as_deref_mut(), self.player.as_ref()) {
            (Some(d), Some(p)) => {
                d.modding.refresh(&p.vehicle);
                d.modding.say(msg.clone());
            }
            (Some(d), None) => d.modding.say(msg.clone()),
            (None, _) => log::info!("developer tools: {msg}"),
        }
        self.service_msg = Some((msg, 4.0));
    }
}

/// paths.cfg and `[passengercabin]` of the bus (and its coupled parts) read again: the
/// people's cabin of the bus made anew. While people are aboard a cabin with fewer places,
/// doors or path points than before is not taken (they stand on what would be gone).
fn reload_cabin(
    p: &mut crate::player::Player,
    humans: Option<&mut crate::humans::Humans>,
) -> Result<String, String> {
    let Some(h) = humans else {
        return Ok("Cabin drawn anew (no passengers in this game)".into());
    };
    let key = omsi_sim::people::PeopleSim::cabin_key_of(&p.vehicle);
    let old = h.cabins.remove(&key).flatten();
    let new = h.cabin_for(&p.vehicle);
    let aboard = h.people_in(omsi_sim::people::BusId::Player);
    let fewer = match (&old, &new) {
        (Some(o), Some(n)) => {
            n.seats.len() < o.seats.len()
                || n.entries.len() < o.entries.len()
                || n.exits.len() < o.exits.len()
                || n.graph.points.len() < o.graph.points.len()
        }
        (Some(_), None) => true,
        _ => false,
    };
    if aboard > 0 && fewer {
        h.cabins.insert(key, old);
        return Err(format!(
            "Cannot reload cabin: {aboard} people aboard and the new cabin has fewer places, doors or points - let them off first"
        ));
    }
    let Some(c) = new else {
        h.player_cabin = None;
        return Ok("no passenger cabin now".into());
    };
    let seats = h.seats.entry(omsi_sim::people::BusId::Player).or_default();
    seats.resize(c.seats.len(), false);
    h.entry_req.resize(c.entries.len().max(1), false);
    h.exit_req.resize(c.exits.len().max(1), false);
    h.entry_busy.resize(c.entries.len(), false);
    h.exit_busy.resize(c.exits.len(), false);
    let what = format!(
        "Cabin reloaded: {} path points, {} places, {} entries, {} exits",
        c.graph.points.len(),
        c.seats.len(),
        c.entries.len(),
        c.exits.len()
    );
    h.player_cabin = Some(c);
    Ok(what)
}
