//! Taking control of an AI bus from the map camera, as OMSI 2 does (manual 3.3.1, 3.3.5).

use super::{button, card, grow_row, note, title};
use crate::humans::{BusId, placed_bus_id};
use omsi_plugin::ui::{Anchor, Element, Panel};
use omsi_ui::theme::Palette;

pub(crate) fn panel(name: &str, follow: Option<Element>, pal: Palette) -> Panel {
    card(
        Anchor::Center,
        0.0,
        0.0,
        380.0,
        236,
        pal,
        [
            title(&omsi_ui::tr("Take control of this bus?")),
            note(name, pal),
        ]
        .into_iter()
        .chain(follow)
        .chain([grow_row(vec![
            button("yes", &omsi_ui::tr("Yes"), Some("check")),
            button("no", &omsi_ui::tr("Cancel"), Some("close")),
        ])])
        .collect(),
    )
}

/// The AI vehicle under the cursor, the nearest the ray meets (the `[boundingbox]`, as the
/// collisions take it), and whether it is a timetable bus.
pub(crate) fn vehicle_under_cursor(app: &crate::App) -> Option<(u64, bool)> {
    let (o, d, _) = app.cursor_ray_now()?;
    let d = d.as_dvec3();
    let t = app.session.traffic.as_ref()?;
    let mut best: Option<(u64, bool, f64)> = None;
    for c in t.cars.iter().filter(|c| !c.gone) {
        for b in omsi_sim::ai_traffic::model::vehicle_bodies(&c.vehicle) {
            if let Some(hit) = ray_box(&b, o, d).filter(|h| best.is_none_or(|x| *h < x.2)) {
                best = Some((c.id, c.is_bus(), hit));
            }
        }
    }
    best.map(|b| (b.0, b.1))
}

fn ray_box(b: &omsi_sim::collision::Obb, o: glam::DVec3, d: glam::DVec3) -> Option<f64> {
    let (sh, ch) = (b.heading.sin(), b.heading.cos());
    // into the box's frame: x across (right), y along the heading
    let local = |v: glam::DVec2| glam::DVec2::new(v.x * ch - v.y * sh, v.x * sh + v.y * ch);
    let lo = local(o.truncate() - b.center);
    let ld = local(d.truncate());
    let (mut t0, mut t1) = (0.0f64, 2000.0f64);
    for (p, v, lo_, hi) in [
        (lo.x, ld.x, -b.half.x, b.half.x),
        (lo.y, ld.y, -b.half.y, b.half.y),
        (o.z, d.z, b.z0, b.z1),
    ] {
        if v.abs() < 1e-9 {
            if p < lo_ || p > hi {
                return None;
            }
            continue;
        }
        let (a, c) = ((lo_ - p) / v, (hi - p) / v);
        t0 = t0.max(a.min(c));
        t1 = t1.min(a.max(c));
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

/// Not in a LAN client, whose traffic is the host's, nor with a timetable running: OMSI 2
/// changes no bus then.
pub(crate) fn ask(app: &mut crate::App, id: u64) -> bool {
    if app
        .net
        .lan
        .as_ref()
        .is_some_and(|l| l.role == omsi_net::Role::Client)
    {
        return false;
    }
    if let Some(reason) = refusal(app, id) {
        app.service_msg = Some((reason, 4.0));
        return true;
    }
    app.menus.game_panels.take = Some(id);
    true
}

/// The map camera's click on the bus: the question comes whether or not it can be taken over,
/// since the bus can be followed all the same; Yes then says why not.
pub(crate) fn ask_from_map(app: &mut crate::App, id: u64) -> bool {
    let role = app.net.lan.as_ref().map(|l| l.role);
    if role == Some(omsi_net::Role::Client) {
        return false;
    }
    app.menus.game_panels.take = Some(id);
    true
}

/// Why the bus cannot be taken over now.
fn refusal(app: &crate::App, id: u64) -> Option<String> {
    if app.session.duty.is_some() {
        let why = omsi_ui::tr("The bus cannot be changed while a timetable is active");
        return Some(why.into_owned());
    }
    refused_by_session(app, id)
}

/// A LAN host drives only its session's buses (`enforce_host_session_bus`): taken over,
/// any other was removed again at once - the AI bus, its trip and its riders with it.
fn refused_by_session(app: &crate::App, id: u64) -> Option<String> {
    app.net
        .lan
        .as_ref()
        .filter(|l| l.role == omsi_net::Role::Host)?;
    let list = match app.net.session_buses.as_ref() {
        Some(list) => list.clone(),
        None => app.args.session_bus_list(),
    };
    let car = app
        .session
        .traffic
        .as_ref()?
        .cars
        .iter()
        .find(|c| c.id == id)?;
    let bus = car.vehicle.ty.def.path.to_string_lossy();
    if list.is_empty() || omsi_lan::server_cfg::allows(&list, &bus) {
        return None;
    }
    let names: Vec<&str> = list
        .iter()
        .map(|v| v.rsplit('/').next().unwrap_or(v))
        .collect();
    Some(omsi_ui::i18n::tr_fill(
        "only these buses can be driven here ({list})",
        &[("{list}", &names.join(", "))],
    ))
}

pub(crate) fn car_label(c: &omsi_sim::ai_traffic::model::AiCar) -> String {
    let d = &c.vehicle.ty.def;
    let line = c.vehicle.host.tt_line.trim();
    let name = format!("{} {}", d.manufacturer.trim(), d.type_name.trim());
    if line.is_empty() {
        name.trim().to_string()
    } else {
        format!("{} - {} {line}", name.trim(), omsi_ui::tr("Line"))
    }
}

pub(crate) fn name_of(app: &crate::App, id: u64) -> Option<String> {
    let c = app
        .session
        .traffic
        .as_ref()?
        .cars
        .iter()
        .find(|c| c.id == id && !c.gone)?;
    Some(car_label(c))
}

/// (with its bus gone no panel shows the question, yet it would hold the mouse and keys)
pub(crate) fn forget_gone(app: &mut crate::App) {
    if app
        .menus
        .game_panels
        .take
        .is_some_and(|id| name_of(app, id).is_none())
    {
        app.menus.game_panels.take = None;
    }
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    let Some(id) = app.menus.game_panels.take.take() else {
        return;
    };
    if el == "follow" {
        super::follow_vehicle::toggle(app, id);
    } else if el == "yes" {
        if let Some(reason) = refusal(app, id) {
            app.service_msg = Some((reason, 4.0));
        } else if let Err(e) = take(app, id) {
            log::warn!("taking control of AI bus {id}: {e:#}");
            app.service_msg = Some((
                format!("{}: {e:#}", omsi_ui::tr("The bus could not be taken over")),
                5.0,
            ));
        }
    }
}

fn take(app: &mut crate::App, id: u64) -> anyhow::Result<()> {
    let w = app
        .world
        .clone()
        .ok_or_else(|| anyhow::anyhow!("no world"))?;
    let c = app
        .session
        .traffic
        .as_mut()
        .and_then(|t| t.cars.iter_mut().find(|c| c.id == id))
        .ok_or_else(|| anyhow::anyhow!("the bus has left"))?;
    c.prepare_for_player();
    let v = &c.vehicle;
    let bus = omsi_lan::game::content_relative(&v.ty.def.path, &app.args.root);
    let paint = v
        .host
        .paint_scheme
        .flatten()
        .and_then(|i| v.ty.paint_schemes.get(i))
        .map(|s| s.name.clone())
        .filter(|p| !p.is_empty());
    let hof = v
        .host
        .hof
        .as_ref()
        .map(|h| h.path.to_string_lossy().into_owned());
    let (at, heading, speed) = (v.position, v.heading, c.state.speed);
    let next_stop = usize::try_from(v.host.tt_busstop_index).ok();
    let mut args = crate::app_impl::placement_args(
        &app.args,
        bus.clone(),
        format!("{},{},{},{}", at.x, at.y, heading, at.z),
        paint,
        hof,
    );
    as_it_is(&mut args, v);
    let tour = app
        .session
        .schedule
        .as_ref()
        .and_then(|s| s.sim.tour_of_car(id));
    // (in OMSI 2 it is the same vehicle, never without a driver)
    let r = app
        .renderer
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("no renderer"))?;
    let mut prepared = crate::spawn::PreparedPlayer::load(&args)?;
    prepared.prefetch(w.placement_prefetch(r), args.paint.as_deref());
    let scene = app
        .scene
        .as_mut()
        .ok_or_else(|| anyhow::anyhow!("no scene"))?;
    let Some(mut q) = crate::spawn::spawn_player_prepared(&args, &w, r, scene, prepared)? else {
        anyhow::bail!("not placed")
    };
    q.vehicle.set_speed(speed);
    if let Some(h) = app.session.humans.as_mut() {
        h.remap_bus(BusId::Ai(id), BusId::Ai(placed_bus_id(q.uid)));
    }
    if let (Some(t), Some(r), Some(sc)) = (
        app.session.traffic.as_mut(),
        app.renderer.as_ref(),
        app.scene.as_mut(),
    ) {
        if t.remove_car(id) {
            crate::view_sync::apply_traffic(t, &mut app.gfx.sim_view.traffic, &w, r, sc);
        }
    }
    if let Some(s) = app.session.schedule.as_mut() {
        s.sim.forget_car(id);
    }
    log::info!(
        "took control of AI bus {id}: {bus} at ({:.1}, {:.1}), {:.0} km/h",
        at.x,
        at.y,
        speed * 3.6
    );
    app.session.depot_ids.taken_back(id, q.uid);
    app.session.placed.push(q);
    app.take_placed(app.session.placed.len() - 1);
    let Some((line, tour, trip)) = tour else {
        app.service_msg = Some((
            omsi_ui::i18n::tr_fill("You have control of the bus", &[]),
            4.0,
        ));
        return Ok(());
    };
    let now = app.clock.time;
    let pos = trip
        .or_else(|| {
            app.session
                .schedule
                .as_ref()
                .map(|s| s.sim.tour_trip_now(&line, &tour, now))
        })
        .unwrap_or(0);
    let stops = app
        .session
        .schedule
        .as_ref()
        .map(|s| s.sim.tour_trip_stops(&line, &tour, pos))
        .unwrap_or_default();
    let chosen = next_stop
        .and_then(|n| stops.iter().position(|s| s.1 == n))
        .or_else(|| stops.iter().position(|s| s.3 >= now - 60.0))
        .unwrap_or(0);
    crate::game_lists::start_duty_at(app, &line, &tour, pos, chosen);
    Ok(())
}

/// `args` place `v` again just as it is: its scripts, its coupled cars, its odometer, its dirt.
pub(crate) fn as_it_is(args: &mut crate::cli::Args, v: &omsi_sim::VehicleInstance) {
    (args.situation_vars, args.situation_strvars) = v.script_state();
    args.situation_cars = v.car_states();
    args.situation_odometer_km = Some(v.odometer_km());
    args.dirt = Some(v.dirt);
    args.road_dirt = Some(Box::new(v.road_dirt));
}

#[cfg(test)]
#[path = "take_control_tests.rs"]
mod tests;
