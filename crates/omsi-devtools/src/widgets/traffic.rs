//! The traffic widget: the AI vehicles nearest the camera with their speed, lane and what
//! holds them, and everything about the one chosen (its path is drawn brighter and further
//! ahead over the picture, `ov.ai.paths`).

use glam::DVec3;
use omsi_ui::kit::Ui;
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Rect, Weight};

use super::{Ctx, LINE, cells, empty, heading, kv, var_control};
use crate::World;
use crate::commands::{fail, say};

/// The most cars listed.
const LISTED: usize = 200;

#[derive(Default)]
pub struct TrafficView {
    pub selected: Option<u64>,
    pub filter: String,
}

/// Where distances are measured from: the camera, or the player's bus.
fn origin(world: &World) -> DVec3 {
    world
        .camera
        .map(|c| c.position)
        .or_else(|| world.bus.as_ref().map(|b| b.vehicle.position))
        .unwrap_or(DVec3::ZERO)
}

fn type_name(car: &omsi_sim::ai_traffic::model::AiCar) -> String {
    car.vehicle
        .ty
        .def
        .path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string()
}

/// The cars by distance (index into `cars`, distance).
fn nearest(t: &omsi_sim::ai_traffic::TrafficSim, from: DVec3, q: &str) -> Vec<(usize, f64)> {
    let q = q.to_ascii_lowercase();
    let mut list: Vec<(usize, f64)> = t
        .cars
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.gone)
        .filter(|(_, c)| {
            q.is_empty()
                || c.id.to_string() == q
                || type_name(c).to_ascii_lowercase().contains(&q)
                || c.why.0.contains(q.as_str())
        })
        .map(|(k, c)| (k, (c.vehicle.position - from).length()))
        .collect();
    list.sort_by(|a, b| a.1.total_cmp(&b.1));
    list
}

pub fn command(v: &mut TrafficView, world: &mut World, name: &str, a0: &str) {
    let Some(t) = world.traffic else {
        return fail("no AI traffic in this game");
    };
    let from = origin(world);
    match name {
        "ai.select" => match a0 {
            "none" | "" => v.selected = None,
            "nearest" => {
                v.selected = nearest(t, from, "").first().map(|(k, _)| t.cars[*k].id);
                say(&format!("AI vehicle {:?} chosen", v.selected));
            }
            id => match id.parse::<u64>() {
                Ok(id) if t.cars.iter().any(|c| c.id == id) => v.selected = Some(id),
                _ => fail(&format!("no AI vehicle {id}")),
            },
        },
        _ => {
            let n = a0.parse::<usize>().unwrap_or(20);
            for (k, d) in nearest(t, from, "").into_iter().take(n) {
                let c = &t.cars[k];
                say(&format!(
                    "#{:<6} {:<28} {:6.1} km/h  {:6.0} m  lane {:<6} {} {:.0}",
                    c.id,
                    type_name(c),
                    c.state.speed * 3.6,
                    d,
                    c.state.lane,
                    c.why.0,
                    c.why.1
                ));
            }
            say(&format!(
                "{} AI vehicles, {} out of range",
                t.cars.len(),
                t.dormant.len()
            ));
        }
    }
}

pub fn draw(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    let Some(t) = c.world.traffic else {
        return empty(ui, r, "No AI traffic in this game");
    };
    let from = origin(c.world);
    // the switches over the picture
    let half = (r.w - 10.0) / 2.0;
    var_control(
        ui,
        c.vars,
        "ov.ai.paths",
        "Paths",
        Rect::new(r.x, y, half, 26.0),
    );
    var_control(
        ui,
        c.vars,
        "ov.ai.labels",
        "Labels",
        Rect::new(r.x + half + 10.0, y, half, 26.0),
    );
    y += 30.0;
    var_control(
        ui,
        c.vars,
        "ov.lanes",
        "Lanes",
        Rect::new(r.x, y, half, 26.0),
    );
    var_control(
        ui,
        c.vars,
        "ov.radius",
        "Reach",
        Rect::new(r.x + half + 10.0, y, half, 26.0),
    );
    y += 34.0;
    let held = t.cars.iter().filter(|c| c.held && !c.gone).count();
    let line = format!(
        "{} on the road ({} held), {} out of range, target {}, {} lanes",
        t.cars.iter().filter(|c| !c.gone).count(),
        held,
        t.dormant.len(),
        t.target,
        t.net.lanes.len()
    );
    ui.text_in(
        &line,
        Rect::new(r.x, y, r.w, LINE),
        12.0,
        Weight::Regular,
        th().text_soft,
        Align::Left,
    );
    y += LINE + 2.0;
    let v = &mut *c.traffic;
    ui.text_input(
        "tr-q",
        Rect::new(r.x, y, r.w, 26.0),
        &mut v.filter,
        "Number, vehicle or reason",
        Some("search"),
    );
    y += 32.0;
    let list = nearest(t, from, &v.filter);
    let chosen = v
        .selected
        .and_then(|id| t.cars.iter().find(|c| c.id == id && !c.gone));
    let detail_h = if chosen.is_some() {
        (r.h * 0.45).max(200.0)
    } else {
        0.0
    };
    let list_h = (r.bottom() - y - detail_h).max(LINE * 3.0);
    cells(
        ui,
        Rect::new(r.x, y, r.w, LINE),
        &[
            (0.14, "No.", Align::Left),
            (0.34, "Vehicle", Align::Left),
            (0.16, "km/h", Align::Right),
            (0.14, "m", Align::Right),
            (0.22, "Held by", Align::Left),
        ],
        true,
    );
    y += LINE;
    let shown: Vec<(usize, f64)> = list.into_iter().take(LISTED).collect();
    let mut pick = None;
    let selected = v.selected;
    ui.scroll_area(
        "tr-list",
        Rect::new(r.x, y, r.w, list_h - LINE),
        &mut |ui, a| {
            for (row_k, (k, d)) in shown.iter().enumerate() {
                let row = Rect::new(a.x, a.y + row_k as f32 * LINE, a.w - 8.0, LINE);
                if !ui.rect_visible(row) {
                    continue;
                }
                let car = &t.cars[*k];
                if ui.row(&format!("tr-{}", car.id), row, selected == Some(car.id)) {
                    pick = Some(car.id);
                }
                let id = car.id.to_string();
                let name = type_name(car);
                let speed = format!("{:.1}", car.state.speed * 3.6);
                let dist = format!("{d:.0}");
                let why = if car.why.0.is_empty() {
                    String::new()
                } else {
                    format!("{} {:.0}", car.why.0, car.why.1)
                };
                cells(
                    ui,
                    row,
                    &[
                        (0.14, &id, Align::Left),
                        (0.34, &name, Align::Left),
                        (0.16, &speed, Align::Right),
                        (0.14, &dist, Align::Right),
                        (0.22, &why, Align::Left),
                    ],
                    false,
                );
            }
            shown.len() as f32 * LINE
        },
    );
    if let Some(id) = pick {
        v.selected = if v.selected == Some(id) {
            None
        } else {
            Some(id)
        };
    }
    y += list_h;
    let Some(car) = chosen else { return };
    let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(LINE));
    ui.scroll_area("tr-detail", area, &mut |ui, a| {
        let mut yy = a.y + 4.0;
        let st = &car.state;
        heading(ui, a, &mut yy, &format!("#{} {}", car.id, type_name(car)));
        kv(
            ui,
            a,
            &mut yy,
            "Speed",
            &format!("{:.1} km/h (most {:.0})", st.speed * 3.6, st.max_speed_kmh),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Lane",
            &format!("{} at {:.1} m", st.lane, st.s),
        );
        if let Some(lane) = t.net.lanes.get(st.lane) {
            kv(
                ui,
                a,
                &mut yy,
                "Lane length, limit",
                &format!("{:.0} m, {:.0} km/h", lane.length(), lane.speed_limit_kmh),
            );
            if !lane.name.is_empty() {
                kv(ui, a, &mut yy, "Lane name", &lane.name);
            }
        }
        kv(
            ui,
            a,
            &mut yy,
            "Next lanes",
            &st.planned_next
                .into_iter()
                .chain(st.ahead.iter().copied())
                .take(8)
                .map(|l| l.to_string())
                .collect::<Vec<_>>()
                .join(" "),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Held by",
            &if car.why.0.is_empty() {
                "nothing".to_string()
            } else {
                format!("{} at {:.1} m", car.why.0, car.why.1)
            },
        );
        kv(
            ui,
            a,
            &mut yy,
            "Standing for",
            &format!("{:.1} s", car.stopped),
        );
        if let Some(h) = &car.holding {
            kv(ui, a, &mut yy, "Holding", h);
        }
        kv(
            ui,
            a,
            &mut yy,
            "Car ahead",
            &car.lead_car.map_or("-".to_string(), |x| format!("#{x}")),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Accel, decel",
            &format!("{:.2}, {:.2} m/s2", st.accel, st.decel),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Blinker, braking",
            &format!("{}, {}", st.blinker, if st.braking { "yes" } else { "no" }),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Lane change",
            if st.change.is_some() { "changing" } else { "-" },
        );
        kv(
            ui,
            a,
            &mut yy,
            "Type",
            &format!(
                "{} (0 car, 1 taxi, 2 bus, 3 truck, -1 timetable)",
                st.veh_type
            ),
        );
        if let Some(b) = &car.bus {
            kv(ui, a, &mut yy, "Bus stops left", &b.stops.len().to_string());
            kv(ui, a, &mut yy, "Delay", &format!("{:.0} s", b.delay));
        }
        let p = car.vehicle.position;
        kv(
            ui,
            a,
            &mut yy,
            "Position",
            &format!("{:.1}, {:.1}, {:.1}", p.x, p.y, p.z),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Distance",
            &format!("{:.0} m", (p - from).length()),
        );
        yy - a.y + 8.0
    });
}
