//! OMSI 2's "AI driver" button (Omsi.exe 0x70d910, the quick menu's fifth tile): the bus
//! driven is given to the AI, which drives its trip on - or, without a timetable or off its
//! trip's way, drives it on as a service trip - with everybody aboard, the player standing
//! beside the driver's seat; pressed again there, the player takes the wheel back. Where no
//! way leads on from the bus, it cannot be given away.
//!
//! The question also offers the autopilot (`app_impl::autopilot`) where the bus has a trip:
//! the player stays at the wheel and the bus drives by itself. While that is on, the button
//! turns it off.

use super::{button, card, grow_row, note, title};
use crate::humans::BusId;
use omsi_plugin::ui::{Anchor, Panel};
use omsi_sim::ai_traffic::bus_service::given::Given;
use omsi_ui::theme::Palette;

/// What the AI does with the bus given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    /// It drives the player's trip on.
    Trip,
    /// It drives on without passengers' stops; `duty`: the player's trip is given up.
    ServiceTrip { duty: bool },
}

const STAY: &str = "Autopilot: you stay at the wheel and the bus drives itself, once the engine runs, a gear is in and the parking brake is off. A pedal or the wheel gives it back to you.";

pub(crate) fn panel(offer: Offer, pal: Palette) -> Panel {
    let what = match offer {
        Offer::Trip => "The AI drives your trip on from here, with everybody aboard.",
        Offer::ServiceTrip { duty: true } => {
            "The bus is off its trip's route: the AI drives it on as a service trip, and your tour ends."
        }
        Offer::ServiceTrip { duty: false } => {
            "There is no timetable: the AI drives the bus on as a service trip."
        }
    };
    let mut rows = vec![
        title(&omsi_ui::tr("Give the bus to the AI?")),
        note(&omsi_ui::tr(what), pal),
    ];
    if offer == Offer::Trip {
        rows.push(note(&omsi_ui::tr(STAY), pal));
        let autopilot = button("autopilot", &omsi_ui::tr("Autopilot"), Some("near_me"));
        rows.push(grow_row(vec![autopilot]));
    }
    rows.push(grow_row(vec![
        button("yes", &omsi_ui::tr("Yes"), Some("check")),
        button("no", &omsi_ui::tr("Cancel"), Some("close")),
    ]));
    card(Anchor::Center, 0.0, 0.0, 420.0, 236, pal, rows)
}

fn lan_client(app: &crate::App) -> bool {
    let role = app.net.lan.as_ref().map(|l| l.role);
    role == Some(omsi_net::Role::Client)
}

/// The traffic's bus the player rides in, standing or seated.
fn ridden(app: &crate::App) -> Option<u64> {
    let id = app.session.on_foot.as_ref()?.bus_aboard()?;
    let cars = &app.session.traffic.as_ref()?.cars;
    cars.iter().any(|c| c.id == id && !c.gone).then_some(id)
}

pub(crate) fn has_switchable_ai_bus(app: &crate::App) -> bool {
    !lan_client(app)
        && app
            .session
            .traffic
            .as_ref()
            .is_some_and(|t| t.cars.iter().any(|c| !c.gone && c.is_bus()))
}

pub(crate) fn ai_wheel_floor(app: &mut crate::App, id: u64) -> Option<glam::DVec3> {
    if lan_client(app) {
        return None;
    }
    let h = app.session.humans.as_mut()?;
    let v = &app
        .session
        .traffic
        .as_ref()?
        .cars
        .iter()
        .find(|c| c.id == id && !c.gone && c.is_bus())?
        .vehicle;
    let floor = h.driver_floor(v)?;
    h.vehicle_cabin_world(v, floor)
}

pub(crate) fn click_driver(app: &mut crate::App) -> bool {
    if app.view != "foot" || lan_client(app) {
        return false;
    }
    let Some(id) = ridden(app) else {
        return false;
    };
    let Some(mut ray) = app.cursor_ray_now() else {
        return false;
    };
    let eye = app.session.on_foot.as_ref().and_then(|f| f.eye_aboard());
    if let Some((cam, eye)) = app.camera.as_ref().zip(eye) {
        ray = crate::on_foot::ride_buttons::in_the_simulation(ray, cam.position, eye);
    }
    let hit = match (app.session.humans.as_mut(), app.session.traffic.as_ref()) {
        (Some(h), Some(t)) => t
            .cars
            .iter()
            .find(|c| c.id == id && !c.gone && c.is_bus())
            .is_some_and(|c| h.driver_swap_hit(&c.vehicle, ray.0, ray.1, 2.8)),
        _ => false,
    };
    if hit {
        super::take_control::ask(app, id);
    }
    hit
}

/// The line of the game menu and the tile: what it does now. None where it does nothing (a
/// LAN client's traffic is the host's; without a bus there is none to give).
pub(crate) fn line(app: &crate::App) -> Option<&'static str> {
    if app.input.autopilot.is_some() {
        Some("Autopilot off")
    } else if lan_client(app) || app.session.traffic.is_none() {
        None
    } else if ridden(app).is_some() {
        Some("Take the wheel from the AI")
    } else {
        app.player.is_some().then_some("Give the bus to the AI")
    }
}

/// Whether the AI drives the bus the player is in, or the autopilot does.
pub(crate) fn ai_drives(app: &crate::App) -> bool {
    ridden(app).is_some() || app.input.autopilot.is_some()
}

/// The button: the question for the bus the player is in.
pub(crate) fn ask(app: &mut crate::App) {
    if line(app).is_none() {
        return;
    }
    if app.input.autopilot.is_some() {
        app.toggle_autopilot();
        return;
    }
    if let Some(id) = ridden(app) {
        super::take_control::ask(app, id);
        return;
    }
    match offer(app) {
        Some(o) => app.menus.game_panels.give = Some(o),
        None => refuse(app),
    }
}

/// Another player rides in our bus: it would leave the session under them.
fn carries_a_player(app: &crate::App) -> bool {
    app.net.lan.as_ref().is_some_and(|l| {
        let aboard = |p: &omsi_net::Peer| p.pose.walker.and_then(|w| w.aboard);
        l.peers()
            .any(|p| aboard(p).is_some_and(|a| a.owner == l.my_id))
    })
}

const NO_WAY_ON: &str = "The AI cannot drive the bus on from here: put it on a street first";

fn refuse(app: &mut crate::App) {
    let why = if carries_a_player(app) {
        omsi_ui::tr("Another player is riding in your bus: the AI takes it once they have got off")
    } else {
        omsi_ui::tr(NO_WAY_ON)
    };
    app.service_msg = Some((why.into_owned(), 5.0));
}

/// The bus the player rides in has come to the end of its road.
pub(crate) fn road_ended(app: &mut crate::App) {
    let traffic = app.session.traffic.as_mut();
    let bus = traffic.and_then(|t| t.sim.road_ended.take());
    if bus.is_some() && bus == ridden(app) {
        app.service_msg = Some((omsi_ui::i18n::tr_fill(NO_WAY_ON, &[]), 8.0));
    }
}

fn offer(app: &mut crate::App) -> Option<Offer> {
    if carries_a_player(app) {
        return None;
    }
    let w = app.world.clone()?;
    let v = &app.player.as_ref()?.vehicle;
    let t = app.session.traffic.as_mut()?;
    let duty = app.session.duty.as_ref();
    if let (Some(d), Some(s)) = (duty, app.session.schedule.as_mut()) {
        if s.way_for_given(d, v, &w, t).is_some() {
            return Some(Offer::Trip);
        }
    }
    t.sim.lane_for_given(&Given::of(v))?;
    Some(Offer::ServiceTrip {
        duty: duty.is_some(),
    })
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    if app.menus.game_panels.give.take().is_none() {
        return;
    }
    if el == "autopilot" && app.input.autopilot.is_none() {
        app.toggle_autopilot();
    }
    if el != "yes" {
        return;
    }
    // (the wheel can be in one hand only)
    app.autopilot_off();
    if give(app).is_none() {
        refuse(app);
    }
}

/// Where the player goes on on foot: where they walk already, else beside the seat.
fn stands(app: &mut crate::App) -> Option<(glam::DVec3, f64, Option<glam::Vec3>)> {
    if let Some(f) = app.session.on_foot.as_ref() {
        return Some((f.pos, f.heading, f.inside.map(|i| i.1)));
    }
    app.load_walker();
    let v = &app.player.as_ref()?.vehicle;
    let h = app.session.humans.as_mut()?;
    let l = h.driver_stand(v)?;
    Some((h.vehicle_cabin_world(v, l)?, v.heading, Some(l)))
}

/// The bus driven goes to the AI as it stands or rolls now.
fn give(app: &mut crate::App) -> Option<()> {
    let w = app.world.clone()?;
    // (the bus may have rolled on since the question: where it is now counts)
    let offer = offer(app)?;
    let day_time = app.clock.time;
    let stands = stands(app);
    let v = &app.player.as_ref()?.vehicle;
    let t = app.session.traffic.as_mut()?;
    let id = match (offer, &app.session.duty, app.session.schedule.as_mut()) {
        (Offer::Trip, Some(d), Some(s)) => {
            let way = s.way_for_given(d, v, &w, t)?;
            s.drive_given_on(way, v, &w, t, day_time)?
        }
        (_, _, s) => {
            let bus = Given::of(v);
            let lane = t.sim.lane_for_given(&bus)?;
            let ci = t.put_given(&w, v, &bus, lane, None, false)?;
            if let Some(s) = s {
                s.sim.give_tour_back(None);
            }
            t.cars[ci].id
        }
    };
    if let (Some(r), Some(sc)) = (app.renderer.as_ref(), app.scene.as_mut()) {
        crate::view_sync::apply_traffic(t, &mut app.gfx.sim_view.traffic, &w, r, sc);
    }
    log::info!("the player's bus is the AI's: {id}, {offer:?}");
    if let Some(h) = app.session.humans.as_mut() {
        h.give_to_ai(id);
    }
    app.session.duty = None;
    let outside = app.beside_driver_door().map(|(p, h)| (p, h, None));
    let (at, heading, inside) = stands.or(outside)?;
    if app.session.depot_prev.is_some() {
        app.settle_depot_switch(true);
    }
    app.follow_depot_bus();
    (app.session.depot_ids.given).extend(app.args.depot.clone().map(|depot| (id, depot)));
    app.release_player();
    app.start_on_foot(at, heading);
    if let Some(f) = app.session.on_foot.as_mut() {
        f.inside = inside.map(|l| (BusId::Ai(id), l));
    }
    // (the button takes back the bus one rides in)
    if inside.is_some() {
        app.service_msg = Some((
            omsi_ui::i18n::tr_fill(
                "The AI drives now. To take the wheel back, use the AI driver button again",
                &[],
            ),
            6.0,
        ));
    }
    Some(())
}

#[cfg(test)]
#[path = "hand_over_tests.rs"]
mod tests;
