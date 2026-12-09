//! The people widget: the pedestrians and passengers nearest the camera with their task,
//! and everything about the one chosen (their ways are drawn over the picture with
//! `ov.people.paths`).

use glam::DVec3;
use omsi_sim::people::{BusId, Place, State};
use omsi_ui::kit::Ui;
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Rect, Weight};

use super::{Ctx, LINE, cells, empty, heading, kv, var_control};
use crate::World;
use crate::commands::{fail, say};

const LISTED: usize = 200;

#[derive(Default)]
pub struct PeopleView {
    pub selected: Option<u32>,
    pub filter: String,
}

fn origin(world: &World) -> DVec3 {
    world
        .camera
        .map(|c| c.position)
        .or_else(|| world.bus.as_ref().map(|b| b.vehicle.position))
        .unwrap_or(DVec3::ZERO)
}

fn bus_name(b: BusId) -> String {
    match b {
        BusId::Player => "the player's bus".into(),
        BusId::Ai(id) => format!("AI bus #{id}"),
    }
}

fn place(p: &omsi_sim::people::Person) -> String {
    match p.place {
        Place::Ground => "on foot".into(),
        Place::Bus(b, _) => format!("in {}", bus_name(b)),
    }
}

fn nearest(p: &omsi_sim::people::PeopleSim, from: DVec3, q: &str) -> Vec<(usize, f64)> {
    let q = q.to_ascii_lowercase();
    let mut list: Vec<(usize, f64)> = p
        .people
        .iter()
        .enumerate()
        .filter(|(_, x)| {
            q.is_empty()
                || x.state_name().to_ascii_lowercase().contains(&q)
                || x.label().to_ascii_lowercase().contains(&q)
        })
        .map(|(k, x)| (k, (x.position - from).length()))
        .collect();
    list.sort_by(|a, b| a.1.total_cmp(&b.1));
    list
}

pub fn command(v: &mut PeopleView, world: &mut World, a0: &str) {
    let Some(p) = world.people else {
        return fail("no people in this game");
    };
    match a0 {
        "none" | "" => v.selected = None,
        "nearest" => {
            v.selected = nearest(p, origin(world), "")
                .first()
                .map(|(k, _)| p.people[*k].id);
            say(&format!("person {:?} chosen", v.selected));
        }
        id => match id.trim_start_matches('#').parse::<u32>() {
            Ok(id) if p.people.iter().any(|x| x.id == id) => v.selected = Some(id),
            _ => fail(&format!("no person {id}")),
        },
    }
}

pub fn draw(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    let Some(p) = c.world.people else {
        return empty(ui, r, "No people in this game");
    };
    let from = origin(c.world);
    let half = (r.w - 10.0) / 2.0;
    var_control(
        ui,
        c.vars,
        "ov.people.paths",
        "Ways",
        Rect::new(r.x, y, half, 26.0),
    );
    var_control(
        ui,
        c.vars,
        "ov.people.labels",
        "Labels",
        Rect::new(r.x + half + 10.0, y, half, 26.0),
    );
    y += 34.0;
    let pax = p
        .people
        .iter()
        .filter(|x| matches!(x.state, State::Pax(_)))
        .count();
    let aboard = p.people.iter().filter(|x| x.inside(BusId::Player)).count();
    let line = format!(
        "{} people, {} passengers, {} in the player's bus, {} stops known",
        p.people.len(),
        pax,
        aboard,
        p.stops.len()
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
    let v = &mut *c.people;
    ui.text_input(
        "pp-q",
        Rect::new(r.x, y, r.w, 26.0),
        &mut v.filter,
        "Number, task or model",
        Some("search"),
    );
    y += 32.0;
    let list: Vec<(usize, f64)> = nearest(p, from, &v.filter)
        .into_iter()
        .take(LISTED)
        .collect();
    let chosen = v
        .selected
        .and_then(|id| p.people.iter().find(|x| x.id == id));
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
            (0.36, "Task", Align::Left),
            (0.30, "Where", Align::Left),
            (0.20, "m", Align::Right),
        ],
        true,
    );
    y += LINE;
    let mut pick = None;
    let selected = v.selected;
    ui.scroll_area(
        "pp-list",
        Rect::new(r.x, y, r.w, list_h - LINE),
        &mut |ui, a| {
            for (row_k, (k, d)) in list.iter().enumerate() {
                let row = Rect::new(a.x, a.y + row_k as f32 * LINE, a.w - 8.0, LINE);
                if !ui.rect_visible(row) {
                    continue;
                }
                let x = &p.people[*k];
                if ui.row(&format!("pp-{}", x.id), row, selected == Some(x.id)) {
                    pick = Some(x.id);
                }
                let id = x.id.to_string();
                let task = x.state.name();
                let wh = place(x);
                let dist = format!("{d:.0}");
                cells(
                    ui,
                    row,
                    &[
                        (0.14, &id, Align::Left),
                        (0.36, task, Align::Left),
                        (0.30, &wh, Align::Left),
                        (0.20, &dist, Align::Right),
                    ],
                    false,
                );
                ui.tooltip(row, &x.why);
            }
            list.len() as f32 * LINE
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
    let Some(x) = chosen else { return };
    let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(LINE));
    ui.scroll_area("pp-detail", area, &mut |ui, a| {
        let mut yy = a.y + 4.0;
        heading(ui, a, &mut yy, &x.label());
        kv(ui, a, &mut yy, "Task", &x.state_name());
        kv(ui, a, &mut yy, "Where", &place(x));
        kv(
            ui,
            a,
            &mut yy,
            "Speed",
            &format!("{:.2} m/s (pace {:.2})", x.vel.length(), x.pace),
        );
        kv(ui, a, &mut yy, "Age", &format!("{:.0} s", x.age));
        if x.stuck > 0.0 || x.stuck_total > 0.0 {
            kv(
                ui,
                a,
                &mut yy,
                "Stuck",
                &format!("{:.1} s now, {:.1} s in all", x.stuck, x.stuck_total),
            );
        }
        match &x.state {
            State::Strolling(w) => {
                kv(
                    ui,
                    a,
                    &mut yy,
                    "Walk",
                    &format!("leg {} of {}, at {:.1} m", w.leg + 1, w.legs.len(), w.s),
                );
            }
            State::Leaving { to } => kv(
                ui,
                a,
                &mut yy,
                "Going to",
                &format!("{:.1}, {:.1}", to.x, to.y),
            ),
            State::Pax(px) => {
                kv(ui, a, &mut yy, "Passenger task", px.task.name());
                kv(
                    ui,
                    a,
                    &mut yy,
                    "Bus",
                    &px.bus.map_or("-".to_string(), bus_name),
                );
                kv(
                    ui,
                    a,
                    &mut yy,
                    "Inside",
                    &px.inside.map_or("-".to_string(), bus_name),
                );
                kv(
                    ui,
                    a,
                    &mut yy,
                    "Stop",
                    &px.stop.map_or("-".to_string(), |s| s.to_string()),
                );
                let t = px.target;
                kv(
                    ui,
                    a,
                    &mut yy,
                    "Target",
                    &format!(
                        "{:.1}, {:.1}, {:.1}{}",
                        t.x,
                        t.y,
                        t.z,
                        if px.target_bus { " (in the bus)" } else { "" }
                    ),
                );
                kv(ui, a, &mut yy, "Transfers", &px.transfer_count.to_string());
            }
            _ => {}
        }
        let pos = x.position;
        kv(
            ui,
            a,
            &mut yy,
            "Position",
            &format!("{:.1}, {:.1}, {:.1}", pos.x, pos.y, pos.z),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Distance",
            &format!("{:.0} m", (pos - from).length()),
        );
        yy - a.y + 8.0
    });
}
