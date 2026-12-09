//! The vehicle widget: the player's bus as it drives - speed, engine, pedals, steering,
//! forces, position - and the game's own facts about it (`World::status`, group
//! "Vehicle").

use omsi_ui::Rect;
use omsi_ui::kit::Ui;

use super::{Ctx, LINE, buttons, empty, heading, kv};

/// Script variables most buses have, shown when this one has them.
const COMMON: [(&str, &str); 12] = [
    ("engine_n", "Engine (rpm)"),
    ("Throttle", "Throttle"),
    ("Brake", "Brake"),
    ("Antrieb_Getriebe_Gang", "Gear"),
    ("cockpit_gangwahlschalter", "Gear selector"),
    ("Velocity", "Velocity (script)"),
    ("bremse_halte", "Stop brake"),
    ("Handbremse", "Parking brake"),
    ("door_0", "Door 0"),
    ("door_1", "Door 1"),
    ("elec_busbar_main", "Main power"),
    ("Antrieb_Kraftstoff", "Fuel"),
];

pub fn draw(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    match buttons(
        ui,
        "veh-b",
        r,
        &mut y,
        &["Script variables", "Overlays", "Mirrors", "Files"],
    ) {
        Some(0) => c.run.push("open bus_vars".into()),
        Some(1) => c.run.push("open bus_overlays".into()),
        Some(2) => c.run.push("open mirrors".into()),
        Some(3) => c.run.push("open files".into()),
        _ => {}
    }
    let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(LINE));
    let world = &*c.world;
    ui.scroll_area("veh-list", area, &mut |ui, a| {
        let a = Rect::new(a.x, a.y, a.w - 10.0, a.h);
        let mut yy = a.y;
        let Some(b) = world.bus.as_ref() else {
            empty(ui, a, "No bus of one's own");
            return LINE;
        };
        let v = &*b.vehicle;
        let ph = &v.physics;
        let name =
            v.ty.def
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
        heading(ui, a, &mut yy, &name);
        kv(
            ui,
            a,
            &mut yy,
            "Speed",
            &format!("{:.1} km/h  ({:.2} m/s)", ph.velocity_kmh(), ph.speed),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Acceleration",
            &format!("{:.2} m/s2 along, {:.2} across", ph.accel.y, ph.accel.x),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Throttle, brake, clutch",
            &format!(
                "{:.2}, {:.2}, {:.2}",
                ph.controls.throttle, ph.controls.brake, ph.controls.clutch
            ),
        );
        kv(
            ui,
            a,
            &mut yy,
            "Steering",
            &format!("{:.1} deg of {:.0}", ph.steer_deg, ph.max_steer_deg),
        );
        kv(ui, a, &mut yy, "Mass", &format!("{:.0} kg", ph.mass_kg));
        kv(
            ui,
            a,
            &mut yy,
            "Wheelbase",
            &format!("{:.2} m", ph.wheelbase),
        );
        if let Some(rpm) = ph.wheels.iter().flatten().find(|w| w.driven).map(|w| w.rpm) {
            kv(ui, a, &mut yy, "Driven wheel", &format!("{rpm:.0} rpm"));
        }
        let p = v.position;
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
            "Heading, pitch, bank",
            &format!("{:.1}, {:.1}, {:.1} deg", v.heading, v.pitch, v.bank),
        );
        if !v.trailers.is_empty() {
            kv(ui, a, &mut yy, "Parts", &(v.trailers.len() + 1).to_string());
        }
        let prog = &v.ty.program;
        kv(
            ui,
            a,
            &mut yy,
            "Script variables",
            &format!(
                "{} numbers, {} strings",
                prog.var_names.len(),
                prog.str_var_names.len()
            ),
        );
        let common: Vec<_> = COMMON
            .iter()
            .filter_map(|(n, l)| v.var(n).map(|x| (*l, x)))
            .collect();
        if !common.is_empty() {
            yy += 4.0;
            heading(ui, a, &mut yy, "Scripts");
            for (l, x) in common {
                kv(ui, a, &mut yy, l, &super::modding::shown(x));
            }
        }
        let facts: Vec<_> = world.status.iter().filter(|s| s.0 == "Vehicle").collect();
        if !facts.is_empty() {
            yy += 4.0;
            heading(ui, a, &mut yy, "Game");
            for (_, k, val) in facts {
                kv(ui, a, &mut yy, k, val);
            }
        }
        yy - a.y + 8.0
    });
}
