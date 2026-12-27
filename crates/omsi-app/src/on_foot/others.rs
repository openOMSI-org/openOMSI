//! The other players on foot.

use super::*;

/// Other players on foot: their avatars.
pub(crate) fn remote_walkers(cx: &mut OnFootCx, dt: f32) {
    let mut walkers: Vec<(
        u32,
        Option<omsi_net::Walker>,
        String,
        Option<Arc<HumanType>>,
    )> = cx
        .net
        .remotes
        .remotes
        .iter()
        .map(|(id, r)| {
            (
                *id,
                r.last.walker,
                r.last.figure.clone(),
                cx.gfx.gfx.sim_view.lan.figure_type(*id),
            )
        })
        .collect();
    // A player who deletes their vehicle still has a walker in the session.
    if let Some(lan) = cx.net.lan.as_ref() {
        walkers.extend(
            omsi_lan::game::walkers_without_remote(&cx.net.remotes, lan).map(|pose| {
                (
                    pose.id,
                    pose.walker,
                    pose.figure.clone(),
                    cx.gfx.gfx.sim_view.lan.figure_type(pose.id),
                )
            }),
        );
    }
    if walkers.iter().all(|w| w.1.is_none()) && cx.net.remote_walkers.is_empty() {
        return;
    }
    if walkers.iter().any(|w| w.1.is_some()) && cx.people.humans.is_none() {
        let mut h = Humans::new(&cx.common.args.root, &mut cx.gfx.gfx.sim_view.people);
        h.avatar_only = true;
        *cx.people.humans = Some(h);
    }
    let (Some(h), Some(w), Some(r), Some(scene)) = (
        cx.people.humans.as_mut(),
        cx.world.world.as_ref(),
        cx.gfx.renderer.as_ref(),
        cx.gfx.scene.as_mut(),
    ) else {
        return;
    };
    let my_id = cx.net.lan.as_ref().map(|l| l.my_id).unwrap_or(0);
    let mut now = Vec::new();
    for (id, wk, figure, at_wheel) in walkers {
        let Some(wk) = wk else { continue };
        let glide = (cx.net.walker_glides)
            .entry(id)
            .or_insert_with(|| omsi_lan::walkers::Glide::new(&wk));
        let wk = glide.advance(&wk, dt as f64);
        let going = omsi_lan::walkers::velocity(&wk);
        // the figure they are drawn as at their wheel: their own, as their game draws
        // them, or the one of the map's drivers that stands in for it here - not a
        // passenger picked by their id, who got off the bus in someone else's clothes
        let kind = at_wheel
            .or_else(|| {
                omsi_net::human_path(&figure)
                    .and_then(|rel| crate::driver::named_type(&cx.common.args.root, &rel))
            })
            // (on foot with no bus: the map's driver their bus would get here)
            .or_else(|| crate::driver::driver_type(w, 1000 + id as u64))
            .map(|t| h.type_index(t) as u64)
            .unwrap_or(id as u64 * 13 + 5);
        // (the figure is chosen when the avatar is made: one that changed - their INFO
        // naming theirs after the first steps - makes it again)
        if cx
            .net
            .remote_walkers
            .iter()
            .any(|&(i, k)| i == id && k != kind)
        {
            h.avatar_remove(REMOTE_KEY + id);
        }
        // aboard a player's bus (ours, or a third player's): in that bus's frame as it
        // is drawn here, on its seat or its floor
        let aboard = wk.aboard.and_then(|a| {
            let bus = if a.owner == my_id {
                BusId::Player
            } else {
                BusId::Ai(crate::humans::remote_bus_id(a.owner))
            };
            let (at, bh) = h.cabin_world(bus, glam::Vec3::from(a.local))?;
            Some((bus, a.seat, at, bh))
        });
        let heading = wk.heading as f64;
        let cmd = match aboard {
            Some((bus, Some(k), at, _)) => AvatarCmd {
                seat: Some((bus, k as usize)),
                floor: Some(at.z),
                ..AvatarCmd::standing(at, heading)
            },
            Some((bus, None, at, _)) => AvatarCmd {
                vel: going,
                floor: Some(at.z),
                aboard: wk.aboard.map(|a| (bus, glam::Vec3::from(a.local))),
                crouch: wk.crouch,
                ..AvatarCmd::standing(at, heading)
            },
            // (sitting in a bus that is not a player's: not drawn - its seat is not known)
            None if wk.seated => continue,
            None => {
                let z = wk.z - wk.lift as f64;
                AvatarCmd {
                    vel: going,
                    lift: wk.lift as f64,
                    floor: w
                        .walk_height(wk.x, wk.y)
                        .filter(|g| z > g + 0.25)
                        .map(|_| z),
                    crouch: wk.crouch,
                    ..AvatarCmd::standing(DVec3::new(wk.x, wk.y, z), heading)
                }
            }
        };
        h.avatar(REMOTE_KEY + id, w, cmd, kind);
        crate::view_sync::apply_people(h, &mut cx.gfx.gfx.sim_view.people, w, r, scene);
        if !cx.net.remote_walkers.iter().any(|&(i, _)| i == id) {
            log::info!(
                "LAN: player {id} got up and walks at ({:.1}, {:.1})",
                wk.x,
                wk.y
            );
        }
        now.push((id, kind));
    }
    for (id, _) in std::mem::take(&mut cx.net.remote_walkers) {
        if !now.iter().any(|&(i, _)| i == id) {
            h.avatar_remove(REMOTE_KEY + id);
        }
    }
    cx.net
        .walker_glides
        .retain(|id, _| now.iter().any(|(i, _)| i == id));
    cx.net.remote_walkers = now;
}
