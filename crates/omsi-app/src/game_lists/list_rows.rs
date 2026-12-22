//! The rows of the menu's lists, a function a list.

use super::*;

type Rows = Vec<(String, String)>;

fn tr(t: &str) -> String {
    omsi_ui::tr(t).into_owned()
}

/// `rows`, or with none the reason (`note`), which leads back.
fn or_note(mut rows: Rows, note: &str) -> Rows {
    if rows.is_empty() {
        rows.push((tr(note), "back".into()));
    }
    rows
}

/// The bus's and the mods' controls a key can be added for.
pub(super) fn events(app: &App) -> Rows {
    let mut out = Vec::new();
    let names = crate::describe::names(&app.args.root, &app.settings.language);
    let mut events = names.events();
    if let Some(p) = app.player.as_ref() {
        for action in p.vehicle.ty.program.trigger_names() {
            if !events.iter().any(|(a, _)| a.eq_ignore_ascii_case(&action)) {
                events.push((action.clone(), names.control(&action)));
            }
        }
    }
    events.sort_by(|a, b| {
        a.1.to_ascii_lowercase()
            .cmp(&b.1.to_ascii_lowercase())
            .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
    });
    for (action, label) in events {
        out.push((
            format!("{label}  |  KY_{action}"),
            format!("key_event {action}"),
        ));
    }
    if out.is_empty() {
        out.push(("No vehicle events were found".into(), "back".into()));
    }
    out
}

pub(super) fn lines(app: &App) -> Rows {
    // (#3444) the duty driven: its trips beside it, without ending it
    let mut out: Rows = duty_row(app).into_iter().collect();
    if let Some(sch) = crate::duty_book::timetable(app) {
        let mut lines: Vec<&omsi_timetable::Line> = sch
            .data
            .lines
            .iter()
            .filter(|l| {
                l.user_allowed
                    && l.tours
                        .iter()
                        .any(|t| tour_listed(sch, &l.name, t, app.clock.time))
            })
            .collect();
        lines.sort_by(|a, b| natural(&a.name, &b.name));
        for l in lines {
            out.push((
                format!(
                    "{} {}  ({})",
                    tr("Line"),
                    l.name,
                    tr("{n} tours").replace(
                        "{n}",
                        &l.tours
                            .iter()
                            .filter(|t| tour_listed(sch, &l.name, t, app.clock.time))
                            .count()
                            .to_string()
                    )
                ),
                format!("line {}", l.name),
            ));
        }
    }
    or_note(out, "No timetable on this map")
}

pub(super) fn tours(app: &App, line: &str) -> Rows {
    let mut out = Vec::new();
    if let Some(l) =
        crate::duty_book::timetable(app).and_then(|s| s.data.lines.iter().find(|l| l.name == *line))
    {
        for t in sorted_tours(l).into_iter().filter(|t| {
            crate::duty_book::timetable(app)
                .is_some_and(|s| tour_listed(s, line, t, app.clock.time))
        }) {
            // (the tours in order of the time they start)
            out.push((
                format!("{} {}", tr("Tour"), t.number.trim()),
                format!("tour {}\u{1}{}", line, t.number),
            ));
        }
    }
    out
}

pub(super) fn drivers(app: &App) -> Rows {
    let mut out = Vec::new();
    for name in driver_names(app) {
        let mark = if app
            .session
            .career
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(&name))
        {
            format!("  {}", tr("(now)"))
        } else {
            String::new()
        };
        out.push((format!("{name}{mark}"), format!("driver {name}")));
    }
    out
}

pub(super) fn destinations(app: &App) -> Rows {
    let mut out = Vec::new();
    if let Some(p) = app.player.as_ref().filter(|p| p.vehicle.host.hof.is_some()) {
        let now = line_shown(&p.vehicle).unwrap_or_else(|| "-".into());
        out.push((format!("{}: {now}...", tr("Route number")), "routes".into()));
    }
    if let Some(hof) = app.player.as_ref().and_then(|p| p.vehicle.host.hof.clone()) {
        // (in the depot file's order, as OMSI lists them, not alphabetical; picked by
        // its row, since several may share a name or a code)
        for (i, t) in hof.termini.iter().enumerate() {
            out.push((
                format!("{:>3}  {}", t.code, t.menu_name().trim()),
                format!("dest {i}"),
            ));
        }
    }
    or_note(out, "This bus has no depot file (.hof) with destinations")
}

pub(super) fn routes(app: &App) -> Rows {
    let mut out = Vec::new();
    // any route number, typed as on OMSI's own field (#836): the scripts that read
    // it (a bus that switches its functions by route number) take what is typed
    match app.menus.menu_edit.as_ref() {
        Some(t) => out.push((
            format!(
                "{}: {t}_  ({})",
                tr("Route number"),
                tr("Enter sets it, Esc cancels")
            ),
            "route_type".into(),
        )),
        None => out.push((
            format!("{}...", tr("Type a route number")),
            "route_type".into(),
        )),
    }
    for l in route_numbers(app) {
        out.push((format!("{} {l}", tr("Route")), format!("route {l}")));
    }
    if out.len() == 1 {
        out.push((
            tr("No route numbers in the depot file or the timetable"),
            "back".into(),
        ));
    }
    out
}

pub(super) fn save_slots(app: &App) -> Rows {
    let mut out = Vec::new();
    match app.menus.menu_edit.as_ref() {
        Some(t) => out.push((
            format!("{}: {t}_  ({})", tr("Name"), tr("Enter saves, Esc cancels")),
            "named".into(),
        )),
        None => out.push((tr("Save under a name..."), "named".into())),
    }
    out.push((tr("A new slot"), "new".into()));
    for slot in app.save_slots().into_iter().filter(|s| s.editable) {
        out.push((
            format!("{} {}", tr("Save over:"), slot.name),
            format!("over {}", slot.file.to_string_lossy()),
        ));
    }
    out
}

/// The depot files a vehicle in `dir` can take, by their labels in alphabetical order.
fn labelled_depot_files(dir: &std::path::Path) -> Vec<(String, std::path::PathBuf)> {
    let mut files: Vec<_> = omsi_vehicle::hof::depot_files(dir)
        .into_iter()
        .map(|f| (hof_label(&f), f))
        .collect();
    files.sort_by_key(|(label, _)| label.to_lowercase());
    files
}

pub(super) fn depot_files(app: &App) -> Rows {
    let mut out = Vec::new();
    if let Some(p) = app.player.as_ref() {
        let now = p.vehicle.host.hof.as_ref().map(|h| h.path.clone());
        for (label, f) in labelled_depot_files(p.vehicle.ty.def.dir()) {
            let mark = if now.as_ref() == Some(&f) {
                format!("  {}", tr("(now)"))
            } else {
                String::new()
            };
            out.push((
                format!("{label}{mark}"),
                format!("hof {}", f.to_string_lossy()),
            ));
        }
    }
    or_note(out, "This bus has no depot files (.hof)")
}

pub(super) fn spots(app: &App) -> Rows {
    let mut out = Vec::new();
    if let Some(w) = app.world.as_ref() {
        // (the map's entry points as OMSI's list shows them: a name once, in its
        // order, and left out where every place of it is taken)
        for (name, places) in spot_groups(&w.global.entry_points) {
            if places
                .iter()
                .any(|&i| !spot_taken(app, w, &w.global.entry_points[i]))
            {
                let label = name.unwrap_or_else(|| {
                    format!(
                        "{} {}",
                        tr("entry"),
                        w.global.entry_points[places[0]].index + 1
                    )
                });
                out.push((label, format!("spot {}", places[0])));
            }
        }
    }
    or_note(out, "This map has no entry points")
}

/// The manufacturers to place a vehicle of, the depot's own vehicles and the favourites first.
pub(super) fn makers(app: &App) -> Rows {
    let mut out = Vec::new();
    if search_query(app).trim().is_empty() {
        let offered = crate::lan::server_offers();
        let driven = app.args.depot.clone().filter(|_| app.player.is_some());
        for b in crate::depot_bus::listed().into_iter().filter(|b| {
            offered
                .as_ref()
                .is_none_or(|o| crate::lan::offers(o, &b.bus))
                && driven.as_deref() != Some(b.id.as_str())
        }) {
            let plate = if b.plate.trim().is_empty() {
                String::new()
            } else {
                format!("  |  {}", b.plate.trim())
            };
            out.push((
                format!("{} {}{plate}", tr("My depot:"), b.name.trim()),
                format!("depot {}", b.id),
            ));
        }
    }
    let all = place_vehicles(app, &tr("Unknown manufacturer"));
    if search_query(app).trim().is_empty() {
        out.extend(place_quick::favourites(&all));
    }
    let mut groups: Vec<(String, String, Vec<&(String, String, String, String)>)> = Vec::new();
    for v in &all {
        match groups.iter_mut().find(|g| g.0 == v.0) {
            Some(g) => g.2.push(v),
            None => groups.push((v.0.clone(), v.1.clone(), vec![v])),
        }
    }
    groups.sort_by(|a, b| bus_cmp(&a.1, &b.1).then_with(|| a.0.cmp(&b.0)));
    let searching = !search_query(app).trim().is_empty();
    for (key, name, vs) in groups {
        if searching {
            // (searched for: every type, under its manufacturer's name)
            for v in vs {
                out.push((format!("{name}  |  {}", v.2), format!("bus {}", v.3)));
            }
        } else if vs.len() == 1 {
            // (a manufacturer with one type: that type at once)
            out.push((
                format!("{name}  |  {}", vs[0].2),
                format!("bus {}", vs[0].3),
            ));
        } else {
            out.push((
                format!(
                    "{name}  ({})",
                    tr("{n} models").replace("{n}", &vs.len().to_string())
                ),
                format!("maker {key}"),
            ));
        }
    }
    out
}

pub(super) fn models(app: &App, key: &str) -> Rows {
    let all = place_vehicles(app, &tr("Unknown manufacturer"));
    let mine: Vec<(String, String, String)> = all
        .iter()
        .filter(|v| v.0 == *key)
        .map(|v| {
            let name = app
                .menus
                .vehicle_list
                .iter()
                .find(|x| x.1 == v.3)
                .map(|x| x.0.clone())
                .unwrap_or_else(|| v.2.clone());
            let ty = app
                .menus
                .vehicle_meta
                .get(&v.3)
                .map(|m| m.1.clone())
                .unwrap_or_default();
            (name, ty, v.3.clone())
        })
        .collect();
    let query = search_query(app);
    place_names::rows(place_names::families(&mine), |label, action| {
        search_matches(label, action, query)
    })
}

pub(super) fn paints(app: &App, bus: &str) -> Rows {
    let mut out = vec![(tr("Random livery"), "livery ".into())];
    // the model's own textures, without a paint scheme: since "Random livery" draws
    // among the schemes (0.2.46), the bus's main livery could not be had (#2598)
    // (named as the bus's [friendlyname] names its standard paint, as the launcher does)
    let standard = app
        .menus
        .vehicle_about
        .get(bus)
        .map(|a| a.1.clone())
        .filter(|p| !p.is_empty() && p.as_str() != "<nouse>")
        .unwrap_or_else(|| tr("Original paint"));
    out.push((standard, format!("livery {ORIGINAL_PAINT}")));
    let mut names = bus_def(app, bus).map(|d| liveries(&d)).unwrap_or_default();
    // (alphabetical)
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    for n in names {
        out.push((n.clone(), format!("livery {n}")));
    }
    out
}

pub(super) fn place_depot_files(app: &App, bus: &str) -> Rows {
    let mut out = vec![(tr("The map's depot file"), "placehof ".into())];
    if let Some(d) = bus_def(app, bus) {
        for (label, f) in labelled_depot_files(d.dir()) {
            let name = f
                .file_name()
                .map(|x| x.to_string_lossy().into_owned())
                .unwrap_or_default();
            out.push((label, format!("placehof {name}")));
        }
    }
    out
}

pub(super) fn other_vehicles(app: &App) -> Rows {
    // (the nearest first; the line's action is its place in `placed`)
    let here = app
        .player
        .as_ref()
        .map(|p| p.vehicle.position)
        .or_else(|| app.camera.as_ref().map(|c| c.position));
    let mut rows: Vec<(f64, String, String)> = app
        .session
        .placed
        .iter()
        .enumerate()
        .map(|(k, q)| {
            let def = &q.vehicle.ty.def;
            let name = format!("{} {}", def.manufacturer.trim(), def.type_name.trim())
                .trim()
                .to_string();
            let number = q
                .vehicle
                .ty
                .program
                .str_var("number")
                .and_then(|i| q.vehicle.state.str_vars.get(i as usize))
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty());
            let dist = here
                .map(|h| (q.vehicle.position - h).truncate().length())
                .unwrap_or(0.0);
            let label = match number {
                Some(n) => format!(
                    "{name}  |  {n}  |  {}",
                    crate::units::Units::now().distance(dist)
                ),
                None => format!("{name}  |  {}", crate::units::Units::now().distance(dist)),
            };
            (dist, label, format!("switchto {k}"))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let out = rows.into_iter().map(|(_, l, a)| (l, a)).collect();
    or_note(out, "There is no other vehicle to drive")
}

pub(super) fn fleet_numbers_of_bus(app: &App) -> Rows {
    let mut out = Vec::new();
    if let Some(p) = app.player.as_ref() {
        let mut numbers = fleet_numbers(&p.vehicle);
        // (in order of the numbers)
        numbers.sort_by(|a, b| natural(&a.0, &b.0));
        for (n, reg) in numbers {
            out.push((
                if reg.is_empty() {
                    n.clone()
                } else {
                    format!("{n}  ({reg})")
                },
                format!("number {n}\u{1}{reg}"),
            ));
        }
    }
    or_note(out, "This bus has no list of fleet numbers")
}
