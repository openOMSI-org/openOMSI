//! The view editor on the bus's other views: the driver's beside the standard one, the
//! passengers', and those the player adds (`omsi_vehicle::own_views`, #5150).

use super::super::{button, grow_row, note, slider_row, text};
use super::{FOV, WIDTH, look_back};
use crate::player::Player;
use omsi_plugin::ui::{Anchor, Element, Panel, Weight};
use omsi_ui::theme::Palette;
use omsi_vehicle::own_views::{OwnViews, Shift, ViewId};
use std::sync::Arc;

/// Metres from where the bus's file has the camera.
const MOVE: (f32, f32) = (-1.5, 1.5);
const TURN: (f32, f32) = (-180.0, 180.0);
const TILT: (f32, f32) = (-60.0, 60.0);

/// The row that goes through the views, with the name of the one shown.
pub(super) fn chooser(p: &Player, view: &str) -> Vec<Element> {
    let (name, k, n) = match p.own_view_id(view) {
        Some(ViewId::Added(i)) => ("Added view", i, p.own_views.added_count()),
        Some(ViewId::Passenger(k)) => ("Passenger view", k, p.bus_pax_cameras()),
        _ => ("Driver view", p.cam_choice.0, p.driver_camera_count()),
    };
    let name = format!("{} {} / {}", omsi_ui::tr(name), k + 1, n.max(1));
    vec![
        text(&name, 14.0, Weight::Bold),
        grow_row(vec![
            button("prev", &omsi_ui::tr("Previous"), Some("chevron_left")),
            button("next", &omsi_ui::tr("Next"), Some("chevron_right")),
            button("add", &omsi_ui::tr("Add a view here"), Some("add")),
        ]),
    ]
}

/// The editor on the view looked through; None on the driver's standard one.
pub(super) fn panel(app: &crate::App, said: Option<&str>, pal: Palette) -> Option<Panel> {
    let p = app.player.as_ref()?;
    let id = p.own_view_id(&app.view)?;
    let tr = |t: &str| omsi_ui::tr(t).into_owned();
    let cm = |v: f32| format!("{:+.0} cm", v * 100.0);
    let deg = |v: f32| format!("{v:+.1}°");
    let s = p.own_views.shift(id);
    let mut c = vec![super::title(&tr("View editor"))];
    c.extend(chooser(p, &app.view));
    for (k, name) in ["Eye left / right", "Eye forward / back", "Eye up / down"]
        .into_iter()
        .enumerate()
    {
        let v = s.pos[k];
        c.push(slider_row(
            &format!("own{k}"),
            &tr(name),
            &cm(v),
            v,
            MOVE,
            0.01,
        ));
    }
    c.push(slider_row(
        "own3",
        &tr("Look left / right"),
        &deg(s.yaw),
        s.yaw,
        TURN,
        0.5,
    ));
    c.push(slider_row(
        "own4",
        &tr("Look up / down"),
        &deg(s.pitch),
        s.pitch,
        TILT,
        0.5,
    ));
    let fov = s.fov.unwrap_or(0.0);
    let shown = s
        .fov
        .map_or_else(|| tr("The vehicle's"), |f| format!("{f:.0}°"));
    c.push(slider_row(
        "own5",
        &tr("Field of view"),
        &shown,
        fov,
        FOV,
        1.0,
    ));
    c.push(grow_row(vec![
        button("save", &tr("Save for this vehicle"), Some("save")),
        match id {
            ViewId::Added(_) => button("delete", &tr("Delete"), Some("delete")),
            _ => button("own_reset", &tr("Reset"), Some("restart_alt")),
        },
        button("close", &tr("Close"), Some("close")),
    ]));
    c.extend(said.map(|said| note(said, pal)));
    Some(super::card(Anchor::Right, -12.0, 0.0, WIDTH, 170, pal, c))
}

/// A slider of [`panel`] moved: `own<k>`.
pub(super) fn change(app: &mut crate::App, k: &str, v: f32) {
    let Some(id) = app.player.as_ref().and_then(|p| p.own_view_id(&app.view)) else {
        return;
    };
    edit(app, |own| {
        let mut s = own.shift(id);
        match k {
            "0" | "1" | "2" => s.pos[usize::from(k.as_bytes()[0] - b'0')] = v,
            "3" => s.yaw = v,
            "4" => s.pitch = v,
            "5" => s.fov = (v >= 20.0).then_some(v),
            _ => {}
        }
        own.set(id, s);
    });
}

fn edit(app: &mut crate::App, change: impl FnOnce(&mut OwnViews)) {
    change(Arc::make_mut(&mut app.cam.own_views));
    if let Some(p) = app.player.as_mut() {
        p.own_views = app.cam.own_views.clone();
    }
}

pub(super) fn click(app: &mut crate::App, id: &str) {
    let Some(p) = app.player.as_ref() else { return };
    let now = p.own_view_id(&app.view);
    let (driver, pax) = (p.driver_camera_count().max(1), p.pax_camera_count());
    // the driver's views, then the passengers' and the added ones
    let place = match now {
        Some(ViewId::Passenger(_) | ViewId::Added(_)) => driver + p.cam_choice.1 % pax,
        _ => p.cam_choice.0 % driver,
    };
    let all = driver + pax;
    match (id, now) {
        ("prev", _) => show(app, (place + all - 1) % all),
        ("next", _) => show(app, (place + 1) % all),
        ("add", _) => {
            // what the player sees now, the turned head and the zoom with it
            let part = match app.view.as_str() {
                "driver" => p.trailer_driver_seat().map_or(0, |(k, _)| k + 1),
                "pax" => p.pax_camera().map_or(0, |(part, _)| part),
                _ => return,
            };
            let Some(seen) = app.camera.map(|c| p.local_of_part(part, &c)) else {
                return;
            };
            edit(app, |own| own.add(part, seen));
            show(app, all);
        }
        ("delete", Some(ViewId::Added(i))) => {
            edit(app, |own| own.remove(i));
            show(app, place - 1);
        }
        ("own_reset", Some(v)) => edit(app, |own| own.set(v, Shift::default())),
        _ => {}
    }
}

/// Take the view at `place` of the driver's and then the passengers'.
fn show(app: &mut crate::App, place: usize) {
    look_back(app);
    let Some(p) = app.player.as_mut() else { return };
    let driver = p.driver_camera_count().max(1);
    match place.checked_sub(driver) {
        Some(k) => {
            p.cam_choice.1 = k;
            app.view = "pax".into();
        }
        None => {
            p.cam_choice.0 = place;
            app.view = "driver".into();
        }
    }
    app.sync_view_look();
}
