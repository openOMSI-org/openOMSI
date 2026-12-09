//! What is drawn over the picture (`ov.*`): the bus's files (`ov.bus.*`), the AI cars' paths
//! ahead with their state, the lanes around the camera, and the people's ways. Each is a
//! switch; what the console and the menus turn on, the picture shows.

use glam::DVec3;
use omsi_ui::Color;
use omsi_ui::kit::Ui;

use super::bus_overlay::{self, Part};
use super::modding::Modding;
use super::traffic::TrafficView;
use crate::World;
use crate::scene::{Pen, Screen};
use crate::vars::{ARCHIVE, Kind, Vars};

/// How far ahead of an AI car its path is drawn (m).
const AHEAD: f32 = 120.0;
/// Above the road, so that the lines are not in it (m).
const LIFT: f64 = 0.35;

const CAR_PATH: Color = Color::rgba(80, 200, 255, 0.85);
const CAR_SELECTED: Color = Color::rgba(255, 220, 60, 1.0);
const CAR_HELD: Color = Color::rgba(255, 90, 90, 0.95);
const LANE: Color = Color::rgba(160, 160, 160, 0.45);
const LANE_LIGHT: Color = Color::rgba(255, 170, 60, 0.6);
const PERSON: Color = Color::rgba(120, 255, 140, 0.9);
const PERSON_PAX: Color = Color::rgba(240, 120, 255, 0.95);

pub fn define(v: &mut Vars) {
    for (k, name) in bus_overlay::KEYS.iter().zip(bus_overlay::NAMES) {
        v.bool_var(
            &format!("ov.bus.{k}"),
            false,
            ARCHIVE,
            &format!("Over the picture: the bus's {}.", name.to_lowercase()),
        );
    }
    v.bool_var(
        "ov.ai.paths",
        false,
        ARCHIVE,
        "Over the picture: each AI vehicle's lanes ahead, as it has planned them.",
    );
    v.bool_var(
        "ov.ai.labels",
        false,
        ARCHIVE,
        "Over the picture: each AI vehicle's number, speed and what holds it.",
    );
    v.bool_var(
        "ov.lanes",
        false,
        ARCHIVE,
        "Over the picture: the traffic lanes around the camera.",
    );
    v.bool_var(
        "ov.people.paths",
        false,
        ARCHIVE,
        "Over the picture: the people's ways ahead and the passengers' targets.",
    );
    v.bool_var(
        "ov.people.labels",
        false,
        ARCHIVE,
        "Over the picture: each person's number and task.",
    );
    v.define(
        "ov.radius",
        Kind::Float {
            min: 20.0,
            max: 2000.0,
            step: 10.0,
        },
        "250",
        ARCHIVE,
        "How far from the camera the traffic and people overlays reach (m).",
    );
}

/// Any overlay on (else nothing of the world is looked at).
pub fn any(v: &Vars) -> bool {
    v.vars()
        .any(|x| x.name.starts_with("ov.") && x.kind == Kind::Bool && x.on())
}

pub fn draw(ui: &mut Ui, vars: &Vars, world: &World, modding: &Modding, traffic: &mut TrafficView) {
    let Some(cam) = world.camera else { return };
    if !any(vars) {
        return;
    }
    let screen = Screen::new(cam, ui.size);
    let radius = vars.float("ov.radius").max(20.0);
    // the bus's files
    let on: [bool; 10] =
        std::array::from_fn(|k| vars.on(&format!("ov.bus.{}", bus_overlay::KEYS[k])));
    if on.iter().any(|x| *x) {
        if let Some(b) = world.bus.as_ref() {
            let v = &*b.vehicle;
            let mut parts = vec![Part {
                def: &v.ty.def,
                model: &v.ty.model,
                files: modding.parts.first(),
                position: v.position,
                rot: v.body_rotation(),
            }];
            for (k, t) in v.trailers.iter().enumerate() {
                parts.push(Part {
                    def: &t.ty.def,
                    model: &t.ty.model,
                    files: modding.parts.get(k + 1),
                    position: t.position,
                    rot: t.body_rotation(),
                });
            }
            bus_overlay::draw(ui, &screen, &on, &parts, &|n| v.var(n));
        }
    }
    let mut pen = Pen {
        ui,
        screen: &screen,
    };
    if let Some(t) = world.traffic {
        if vars.on("ov.lanes") {
            lanes(&mut pen, t, radius);
        }
        let (paths, labels) = (vars.on("ov.ai.paths"), vars.on("ov.ai.labels"));
        if paths || labels {
            cars(&mut pen, t, radius, paths, labels, traffic.selected);
        }
        if let Some(p) = world.people {
            let (paths, labels) = (vars.on("ov.people.paths"), vars.on("ov.people.labels"));
            if paths || labels {
                people(&mut pen, p, &t.net, radius, paths, labels);
            }
        }
    }
}

fn lift(p: DVec3) -> DVec3 {
    p + DVec3::new(0.0, 0.0, LIFT)
}

/// The points of `lane` from `s0` to `s1` (m along it).
fn lane_part(lane: &omsi_sim::traffic::Lane, s0: f32, s1: f32, out: &mut Vec<DVec3>) {
    if lane.points.len() < 2 {
        return;
    }
    out.push(lift(lane.at(s0).0));
    for (p, d) in lane.points.iter().zip(&lane.dist) {
        if *d > s0 && *d < s1 {
            out.push(lift(*p));
        }
    }
    out.push(lift(lane.at(s1).0));
}

fn lanes(pen: &mut Pen, t: &omsi_sim::ai_traffic::TrafficSim, radius: f64) {
    let origin = pen.screen.origin;
    for lane in &t.net.lanes {
        let near = lane
            .points
            .iter()
            .step_by(4)
            .any(|p| (*p - origin).length() < radius);
        if !near {
            continue;
        }
        let c = if lane.traffic_light.is_some() {
            LANE_LIGHT
        } else {
            LANE
        };
        let pts: Vec<DVec3> = lane.points.iter().map(|p| lift(*p)).collect();
        pen.polyline(&pts, 1.0, c);
        // (the way it goes: a dot at its end)
        if let Some(end) = pts.last() {
            pen.dot(*end, 2.0, c);
        }
    }
}

fn cars(
    pen: &mut Pen,
    t: &omsi_sim::ai_traffic::TrafficSim,
    radius: f64,
    paths: bool,
    labels: bool,
    selected: Option<u64>,
) {
    let origin = pen.screen.origin;
    for car in &t.cars {
        if car.gone {
            continue;
        }
        let chosen = selected == Some(car.id);
        let pos = car.vehicle.position;
        if !chosen && (pos - origin).length() > radius {
            continue;
        }
        if paths {
            let c = if chosen {
                CAR_SELECTED
            } else if car.held {
                CAR_HELD
            } else {
                CAR_PATH
            };
            let reach = if chosen { AHEAD * 4.0 } else { AHEAD };
            let mut pts = Vec::new();
            let st = &car.state;
            let mut left = reach;
            if let Some(lane) = t.net.lanes.get(st.lane) {
                let end = (st.s + left).min(lane.length());
                lane_part(lane, st.s, end, &mut pts);
                left -= end - st.s;
            }
            let next = st.planned_next.into_iter().chain(st.ahead.iter().copied());
            for l in next {
                if left <= 0.0 {
                    break;
                }
                let Some(lane) = t.net.lanes.get(l) else {
                    break;
                };
                let end = left.min(lane.length());
                lane_part(lane, 0.0, end, &mut pts);
                left -= end;
            }
            pen.polyline(&pts, if chosen { 3.0 } else { 1.8 }, c);
            pen.dot(lift(pos), if chosen { 5.0 } else { 3.0 }, c);
        }
        if labels || chosen {
            let why = if car.why.0.is_empty() {
                String::new()
            } else {
                format!("  {} {:.0} m", car.why.0, car.why.1)
            };
            let text = format!("#{} {:.0} km/h{why}", car.id, car.state.speed * 3.6);
            let c = if chosen {
                CAR_SELECTED
            } else if car.held {
                CAR_HELD
            } else {
                Color::WHITE
            };
            pen.label(pos + DVec3::new(0.0, 0.0, 2.5), &text, c);
        }
    }
}

fn people(
    pen: &mut Pen,
    p: &omsi_sim::people::PeopleSim,
    net: &omsi_sim::traffic::Network,
    radius: f64,
    paths: bool,
    labels: bool,
) {
    use omsi_sim::people::State;
    let origin = pen.screen.origin;
    for person in &p.people {
        let pos = person.position;
        if (pos - origin).length() > radius {
            continue;
        }
        let pax = matches!(person.state, State::Pax(_));
        let c = if pax { PERSON_PAX } else { PERSON };
        if paths {
            match &person.state {
                State::Strolling(w) => {
                    let mut pts = vec![lift(pos)];
                    let mut left = 60.0f32;
                    for (k, leg) in w.legs.iter().enumerate().skip(w.leg) {
                        if left <= 0.0 {
                            break;
                        }
                        let from = if k == w.leg { w.s } else { leg.a };
                        let to = leg.b;
                        let steps = 6;
                        for i in 1..=steps {
                            let at = from + (to - from) * i as f32 / steps as f32;
                            pts.push(lift(leg.at(net, at).0));
                        }
                        left -= (to - from).abs();
                    }
                    pen.polyline(&pts, 1.4, c);
                }
                State::Leaving { to } => pen.line(lift(pos), lift(*to), 1.4, c),
                State::Pax(x) if !x.target_bus => pen.line(lift(pos), lift(x.target), 1.6, c),
                _ => {}
            }
            pen.dot(lift(pos), 2.5, c);
        }
        if labels {
            pen.label(pos + DVec3::new(0.0, 0.0, 2.0), &person.state_name(), c);
        }
    }
}
