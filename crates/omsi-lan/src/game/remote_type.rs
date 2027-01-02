//! The type a remote player is drawn with: their own bus by content, a stand-in bus, or
//! a neutral box of its size (`remote_type`, split out of `game.rs`).

use super::*;

/// The type a remote player is drawn with (`remote_type`).
pub(super) struct RemoteType {
    pub(super) ty: Arc<omsi_sim::VehicleType>,
    /// A box stands in for their bus.
    pub(super) stand_in: bool,
    /// Another bus stands in for theirs (`RemoteVehicle::fallback`).
    pub(super) fallback: bool,
    /// ...because their bus (this file) is being read off the frame (`remote_load`).
    pub(super) reading: Option<std::path::PathBuf>,
    /// Their own bus is here but could not be read: this file.
    pub(super) read_failed: Option<std::path::PathBuf>,
    /// What reading their bus read (`mods::vehicles::audit`).
    pub(super) reads: Vec<std::path::PathBuf>,
}

/// What was known of a player's bus when it was made here.
#[derive(Clone, Copy, Default)]
pub(super) struct Known {
    ready: bool,
    hopeless: bool,
}

impl Known {
    pub(super) fn of(content: &str) -> Self {
        Known {
            ready: crate::mods::vehicles::ready(content),
            hopeless: crate::mods::vehicles::hopeless(content),
        }
    }

    /// The box made then gives way: to the bus itself, or to the one that stands in for it.
    pub(super) fn box_is_over(self, now: Known) -> bool {
        now.ready && !self.ready || now.hopeless && !self.hopeless
    }
}

/// A player's bus is made again for another bus, paint or version of it up to this often: many
/// times what a player who tries paints does.
const CHANGES: usize = 20;
const CHANGES_WITHIN: std::time::Duration = std::time::Duration::from_secs(300);

/// When each player's bus was made again for a change of it.
#[derive(Default)]
pub(super) struct Changes(hashbrown::HashMap<u32, std::collections::VecDeque<Instant>>);

impl Changes {
    fn count(&mut self, id: u32, now: Instant) {
        let recent = |t: &Instant| now.duration_since(*t) < CHANGES_WITHIN;
        self.0.retain(|_, v| {
            v.retain(recent);
            !v.is_empty()
        });
        self.0.entry(id).or_default().push_back(now);
    }

    fn too_many(&self, id: u32, now: Instant) -> bool {
        let recent = |t: &&Instant| now.duration_since(**t) < CHANGES_WITHIN;
        self.0
            .get(&id)
            .is_some_and(|v| v.iter().filter(recent).count() >= CHANGES)
    }
}

/// Is `rv` to be made again because its player changed the bus? After `CHANGES` it stays as
/// it is until the first of them is long enough ago, and follows then.
pub(super) fn changed(game: &LanGame, rv: &RemoteVehicle, pose: &Pose) -> bool {
    differs(rv, pose) && !game.bus_changes.too_many(pose.id, Instant::now())
}

/// `rv` is let go: counted when it is for a change of its bus.
pub(super) fn let_go(game: &mut LanGame, rv: &RemoteVehicle, pose: &Pose) {
    if differs(rv, pose) {
        game.bus_changes.count(pose.id, Instant::now());
    }
    game.drawn.events.push(RemoteEvent::Gone(pose.id));
}

fn differs(rv: &RemoteVehicle, pose: &Pose) -> bool {
    let (bus, paint, content) = &rv.made_as;
    (bus, paint, content) != (&pose.bus, &pose.paint, &pose.content)
}

/// The players' buses are read and made before a server's parked ones (`tick_receive` takes
/// them in that order), and one parked bus is made, or let go to be made again, a frame: a
/// game that comes back to a yard has them read already, and two dozen made in one frame
/// stopped it. (Let go without its turn, every box that waited saw the reader free.)
pub(super) fn its_turn(game: &LanGame, id: u32) -> bool {
    !omsi_net::is_parked(id)
        || !game
            .drawn
            .events
            .iter()
            .any(|e| matches!(e, RemoteEvent::Made(m) if omsi_net::is_parked(*m)))
}

/// The type a remote player drives - as that player has it. While it is on its way here as
/// that bus (or still being read off the frame: `remote_load`) a neutral box of its size
/// stands in for it (`mods::placeholder`); once it is not to be had as itself (given up, not
/// come for long, not readable, a game that says no fingerprint, a bus the server's
/// `vehicles` list does not allow) another bus does, as before there were boxes
/// (`fallback_type`), and the box only when there is none.
pub(super) fn remote_type(
    args: &LanConfig,
    pose: &Pose,
    player: Option<&omsi_sim::VehicleInstance>,
) -> Option<RemoteType> {
    let mut reading = None;
    let mut read_failed = None;
    let by_content = omsi_net::is_fingerprint(&pose.content);
    // (asked before it is asked for again below: `want` starts asking anew, and a bus being
    // asked for is never hopeless)
    let hopeless_by_now = by_content && crate::mods::vehicles::hopeless(&pose.content);
    let allowed = crate::server_cfg::SERVER_VEHICLES
        .get()
        .filter(|l| !l.is_empty());
    let loaded = if allowed.is_none_or(|l| crate::server_cfg::allows(l, &pose.bus)) {
        // the bus as its player has it, file for file (`mods::vehicles`): this machine's
        // own copy when it is the same, else the one fetched by its content - never another
        // version of it that happens to have the same path here. (A player whose game says
        // no fingerprint, an older one: the bus of that path here, as before.)
        let path = if by_content {
            use crate::mods::vehicles::Wanted;
            match crate::mods::vehicles::want(
                &args.root,
                pose.id,
                [&pose.content, &pose.core],
                &pose.bus,
                &pose.paint,
                args.allow_server_fleet,
            ) {
                Wanted::Local(p) | Wanted::Mounted(p) => Ok(p),
                Wanted::Pending(..) => Err("being made sure of by its content".to_string()),
                Wanted::Failed(e) => Err(e.to_string()),
            }
        } else {
            remote_bus_file(args, &pose.bus)
        };
        // (read on a thread of its own, its paint put on the GPU there too: a heavy coach
        // read here froze the frame for a good part of a second - `remote_load`)
        path.and_then(
            |path| match crate::remote_load::get(&args.root, &path, &pose.paint) {
                crate::remote_load::Got::Ready(ty, reads) => Ok((ty, reads)),
                crate::remote_load::Got::Reading => {
                    reading = Some(path);
                    Err("being read".to_string())
                }
                crate::remote_load::Got::Failed(why) => {
                    // (their own bus, here: read again after a while - see `lan::tick`)
                    if by_content {
                        read_failed = Some(path);
                    }
                    Err(why)
                }
            },
        )
    } else {
        Err("the server does not offer it".to_string())
    };
    let e = match loaded {
        Ok((ty, reads)) => {
            return Some(RemoteType {
                ty,
                stand_in: false,
                fallback: false,
                reading: None,
                read_failed: None,
                reads,
            });
        }
        Err(e) => e,
    };
    // not to be had as itself (for now): another bus, as before there were boxes
    let hopeless = !by_content || read_failed.is_some() || hopeless_by_now;
    // A substitute is explicitly marked fallback: it never claims the remote
    // fingerprint and never receives that bus's variable/animation tables.
    if hopeless && reading.is_none() {
        match fallback_type(args, pose, player) {
            Fallback::Ready(ty, which) => {
                log::info!(
                    "LAN: player {} drives {:?}, not to be had here as that bus ({e}); {which} stands in for it",
                    pose.id,
                    pose.bus
                );
                return Some(RemoteType {
                    ty,
                    stand_in: false,
                    fallback: true,
                    reading: None,
                    read_failed,
                    reads: Vec::new(),
                });
            }
            Fallback::Reading(path) => reading = Some(path),
            Fallback::None => {}
        }
    }
    // on its way (or nothing to stand in): a plain box of its size, until it is here as
    // itself (`mods::placeholder`)
    log::info!(
        "LAN: player {} drives {:?}, not here as that bus ({e}); a box of its size stands for it",
        pose.id,
        pose.bus
    );
    crate::mods::placeholder::of_size(
        &args.root,
        pose.length,
        pose.width,
        pose.height,
        pose.box_offset,
    )
    .map(|ty| RemoteType {
        ty,
        stand_in: true,
        fallback: false,
        reading,
        read_failed,
        reads: Vec::new(),
    })
}

/// What stands in for a player's bus that is not to be had as itself (`remote_type`).
enum Fallback {
    /// This bus (and which, for the log).
    Ready(Arc<omsi_sim::VehicleType>, &'static str),
    /// One is being read off the frame (`remote_load`): a box meanwhile.
    Reading(std::path::PathBuf),
    None,
}

/// The bus that stands in for a player's that is not to be had as itself - as before there
/// were boxes: this machine's bus of that path (another version of it, when theirs is known by
/// its content), else the one our player drives, else on a server the first of the buses its
/// `vehicles` list allows.
fn fallback_type(
    args: &LanConfig,
    pose: &Pose,
    player: Option<&omsi_sim::VehicleInstance>,
) -> Fallback {
    let read =
        |path: std::path::PathBuf| match crate::remote_load::get(&args.root, &path, &pose.paint) {
            crate::remote_load::Got::Ready(ty, _) => Some(Ok(ty)),
            crate::remote_load::Got::Reading => Some(Err(path)),
            crate::remote_load::Got::Failed(_) => None,
        };
    let allowed = crate::server_cfg::SERVER_VEHICLES
        .get()
        .filter(|l| !l.is_empty());
    // (theirs by its path was tried already when theirs says no fingerprint)
    if omsi_net::is_fingerprint(&pose.content)
        && allowed.is_none_or(|l| crate::server_cfg::allows(l, &pose.bus))
    {
        match remote_bus_file(args, &pose.bus).ok().and_then(read) {
            Some(Ok(ty)) => return Fallback::Ready(ty, "this machine's bus of that path"),
            Some(Err(path)) => return Fallback::Reading(path),
            None => {}
        }
    }
    if let Some(p) = player {
        return Fallback::Ready(p.ty.clone(), "the bus our player drives");
    }
    match allowed
        .and_then(|l| l.first())
        .and_then(|first| remote_bus_file(args, first).ok())
        .and_then(read)
    {
        Some(Ok(ty)) => Fallback::Ready(ty, "the server's first bus"),
        Some(Err(path)) => Fallback::Reading(path),
        None => Fallback::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_changed_all_the_time_stays_as_it_is_for_a_while() {
        let mut changes = Changes::default();
        let now = Instant::now();
        for n in 0..CHANGES as u64 {
            let at = now + std::time::Duration::from_secs(n);
            assert!(!changes.too_many(7, at), "change {n}");
            changes.count(7, at);
        }
        let last = now + std::time::Duration::from_secs(CHANGES as u64);
        assert!(changes.too_many(7, last) && !changes.too_many(8, last));
        assert!(!changes.too_many(7, now + CHANGES_WITHIN));
        changes.count(8, now + CHANGES_WITHIN * 2);
        assert_eq!(changes.0.len(), 1, "a player who left is forgotten");
    }

    #[test]
    fn a_box_gives_way_once_the_bus_is_known_not_to_be_had() {
        let known = |ready, hopeless| Known { ready, hopeless };
        let asked = known(false, false);
        assert!(!asked.box_is_over(asked));
        assert!(asked.box_is_over(known(true, false)));
        assert!(asked.box_is_over(known(false, true)));
        // (nothing here to stand in: the box is not made again every frame)
        assert!(!known(false, true).box_is_over(known(false, true)));
    }
}
