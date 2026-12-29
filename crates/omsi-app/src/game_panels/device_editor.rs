//! "Bus equipment" (Esc → Vehicle): fits ticket printers, validators, on-board computers and
//! displays of other packs - `.device` files in the vehicle folders - into the bus driven, in
//! the place of the bus's own. Offline only: the other players' games read the bus without them.

use super::{button, card, divider, grow_row, note, row, slider_row, title};
use omsi_launcher_model::bus_devices::{self, Editor, KINDS};
use omsi_plugin::api::Value;
use omsi_plugin::ui::{Anchor, Element, Panel, RowAlign};
use omsi_ui::theme::Palette;
use std::path::{Path, PathBuf};

const WIDTH: f32 = 440.0;
/// Metres to each side of where the device stood when the panel was opened.
const REACH: f32 = 0.6;

fn store() -> Option<PathBuf> {
    crate::lan::data_dir().map(|d| d.join("bus-devices.json"))
}

fn offline(args: &crate::Args) -> bool {
    args.lan_host.is_none() && args.lan_join.is_none()
}

/// The type of the player's bus, with the equipment chosen for it.
pub(crate) fn load_type(args: &crate::Args, bus: &Path) -> anyhow::Result<omsi_sim::VehicleType> {
    let fitted = (store().filter(|_| offline(args)))
        .map(|s| bus_devices::fittings(&s, &args.root, bus))
        .unwrap_or_default();
    omsi_sim::VehicleType::load_fitted(&args.root, bus, &fitted)
}

pub(super) fn panel(e: &Editor, pal: Palette) -> Panel {
    let tr = |t: &str| omsi_ui::tr(t).into_owned();
    let wide = |e: Element| Element { grow: true, ..e };
    let heading = wide(title(&tr("Bus equipment")));
    let close = button("close", "", Some("close"));
    let mut c = vec![row(vec![heading, close], RowAlign::Start)];
    for (i, item) in e.items.iter().enumerate() {
        let (kind, name) = e.describe(item);
        let icon = (i == e.selected).then_some("check");
        let label = format!("{}: {name}", tr(kind));
        c.push(wide(button(&format!("item{i}"), &label, icon)));
    }
    if let Some(item) = e.items.get(e.selected) {
        let (choice, middle) = (&item.choice, item.middle);
        c.push(grow_row(vec![
            button("prev", "", Some("chevron_left")),
            button("next", "", Some("chevron_right")),
            button("remove", &tr("Remove"), None),
        ]));
        for (k, name) in [
            "Position left / right",
            "Position forward / back",
            "Position up / down",
        ]
        .into_iter()
        .enumerate()
        {
            let (v, m) = (choice.pos[k], middle[k]);
            let shown = format!("{:.1} cm", v * 100.0);
            let (id, range) = (format!("pos{k}"), (m - REACH, m + REACH));
            c.push(slider_row(&id, &tr(name), &shown, v, range, 0.002));
        }
        for (id, name, v, most) in [
            ("turn", "Turn", choice.turn, 180.0),
            ("tilt", "Tilt", choice.tilt, 90.0),
        ] {
            let shown = format!("{v:.0}°");
            c.push(slider_row(id, &tr(name), &shown, v, (-most, most), 1.0));
        }
        let taking_out = e.taking_out.then_some("check");
        c.push(grow_row(vec![
            button("take_out", &tr("Take out a part"), taking_out),
            button("put_back", &tr("Reset"), None),
        ]));
        if e.taking_out {
            let how = "Click the parts to take out: the new one stands in their place.";
            c.push(note(&tr(how), pal));
        }
        let n = choice.hidden.len().to_string();
        c.push(note(&tr("Parts taken out: {n}").replace("{n}", &n), pal));
        if e.refused {
            let why = "That part belongs to the bus itself and stays in.";
            c.push(note(&tr(why), pal));
        }
    }
    c.push(divider());
    let (here, missing): (Vec<usize>, Vec<usize>) = (0..KINDS.len()).partition(|k| e.has_kind(*k));
    for two in here.chunks(2) {
        let add = |k: &usize| button(&format!("add{k}"), &tr(KINDS[*k].1), Some("add"));
        c.push(grow_row(two.iter().map(add).collect()));
    }
    if !missing.is_empty() {
        let names: Vec<String> = missing.iter().map(|k| tr(KINDS[*k].1)).collect();
        let none = tr("Not installed: {names}. A pack has its equipment in .device files.");
        c.push(note(&none.replace("{names}", &names.join(", ")), pal));
    }
    c.push(wide(button(
        "fit",
        &tr("Fit and reload the bus"),
        Some("check"),
    )));
    // (on the driver's side: the parts to click are towards the aisle)
    let (anchor, x) = match e.driver_right {
        true => (Anchor::Right, -12.0),
        false => (Anchor::Left, 12.0),
    };
    card(anchor, x, 0.0, WIDTH, 200, pal, c)
}

pub(crate) fn open(app: &mut crate::App) {
    if app.net.lan.is_some() || crate::app_impl::on_server(&app.args) {
        return;
    }
    let (Some(p), Some(store)) = (app.player.as_ref(), store()) else {
        return;
    };
    let editor = Editor::new(store, &app.args.root, &p.vehicle.ty.def, p.uid);
    app.close_game_menu();
    app.menus.game_panels.device = Some(editor);
}

/// True when the panel was open.
pub(super) fn close(app: &mut crate::App) -> bool {
    app.menus
        .game_panels
        .device
        .take()
        .map(Editor::close)
        .is_some()
}

/// Every frame: in a session a fitted bus is read again without its equipment, however it came
/// to be driven, and the panel closes when it is no longer about the bus driven.
pub(super) fn keep_up(app: &mut crate::App) {
    if app.menus.pending_placement.is_some() {
        return;
    }
    let driven = app.player.as_ref().map(|p| (p.uid, &p.vehicle.ty.def));
    let gp = &mut app.menus.game_panels;
    let about = |e: &mut Editor| driven.is_some_and(|(uid, def)| e.is_about(&def.path, uid));
    let gone = gp.device.as_mut().is_some_and(|e| !about(e)) || app.net.lan.is_some();
    let fitted = driven.filter(|(_, def)| !def.devices.is_empty() && !offline(&app.args));
    // (asked once: a server may not have the bus)
    let strip = fitted.is_some_and(|(uid, _)| gp.stripped.replace(uid) != Some(uid));
    if gone {
        close(app);
    }
    if strip {
        app.reload_driven_vehicle();
    }
}

pub(super) fn click(app: &mut crate::App, id: &str) {
    if id == "close" {
        close(app);
        return;
    }
    let Some(e) = app.menus.game_panels.device.as_mut() else {
        return;
    };
    let number = |prefix: &str| id.strip_prefix(prefix)?.parse::<usize>().ok();
    match id {
        "prev" | "next" => e.step(id == "next"),
        "remove" => e.remove(),
        "take_out" => e.taking_out = !e.taking_out,
        "put_back" => {
            if let Some(item) = e.current() {
                item.choice.hidden.clear();
            }
        }
        "fit" if app.menus.pending_placement.is_none() => {
            e.fit();
            app.reload_driven_vehicle();
        }
        _ => {
            if let Some(i) = number("item") {
                e.select(i);
            } else if let Some(kind) = number("add") {
                e.add(kind);
            }
        }
    }
}

pub(super) fn change(app: &mut crate::App, id: &str, value: &Value) {
    let Some(e) = app.menus.game_panels.device.as_mut() else {
        return;
    };
    let (Some(item), Value::Num(v)) = (e.current(), value) else {
        return;
    };
    let (c, v) = (&mut item.choice, *v as f32);
    match id {
        "pos0" => c.pos[0] = v,
        "pos1" => c.pos[1] = v,
        "pos2" => c.pos[2] = v,
        "turn" => c.turn = v,
        "tilt" => c.tilt = v,
        _ => return,
    }
    let loading = app.menus.pending_placement.is_some();
    if let (Some(p), Some(n), false) = (app.player.as_mut(), item.fitted, loading) {
        let device = omsi_cfg::resolve_path(&app.args.root, &item.choice.device);
        p.vehicle.place_device(n, &device, &item.choice.place());
    }
}

/// A click beside the panel while parts are taken out.
pub(super) fn take_out(app: &mut crate::App) {
    let ray = app.cursor_ray_now();
    let part = ray.zip(app.player.as_ref()).and_then(|((o, d, _), p)| {
        let i = p.nearest_part(o, d)?;
        Some(p.vehicle.ty.part_to_take_out(i))
    });
    if let (Some(e), Some(part)) = (app.menus.game_panels.device.as_mut(), part) {
        e.take_out(part);
    }
}
