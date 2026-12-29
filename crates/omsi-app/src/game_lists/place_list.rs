//! "Place a vehicle": the launcher's bus list (`launcher/ui/js/pages/bus-list.js`), whose makes
//! and models open in place, under the player's depot buses and the starred ones.

use super::place_names::tell_apart;
use super::{App, HEADING, ListKind, search_matches, search_query};
use omsi_launcher_model::bus_list::{Bus, Family, Make, file_key, makes};
use std::collections::HashSet;

type Rows = Vec<(String, String)>;

const INDENT: &str = "    ";
/// Between a line's name and its detail (no-break spaces: in no bus's name).
const DETAIL: &str = "\u{a0} | \u{a0}";

#[derive(Default)]
pub(crate) struct State {
    /// The actions of the lines that are open.
    open: HashSet<String>,
    /// The line last chosen, to come back to.
    at: Option<(usize, String)>,
}

fn tr(t: &str) -> String {
    omsi_ui::tr(t).into_owned()
}

fn query(app: &App) -> &str {
    search_query(app).trim()
}

fn line(depth: usize, name: &str, detail: &str, action: String) -> (String, String) {
    let bar = if detail.is_empty() { "" } else { DETAIL };
    (
        format!("{}{name}{bar}{detail}", INDENT.repeat(depth)),
        action,
    )
}

/// A line's depth, name and detail.
pub(crate) fn parts(label: &str) -> (usize, &str, &str) {
    let text = label.trim_start_matches(' ');
    let (name, detail) = text.split_once(DETAIL).unwrap_or((text, ""));
    ((label.len() - text.len()) / INDENT.len(), name, detail)
}

/// A make or a model, which opens.
pub(crate) fn opens(action: &str) -> bool {
    action.starts_with("maker ") || action.starts_with("model ")
}

/// The lines under line `k` are shown.
pub(crate) fn is_open<'a>(label: impl Fn(usize) -> Option<&'a str>, k: usize) -> bool {
    let depth = |k| label(k).map_or(0, |l| parts(l).0);
    depth(k + 1) > depth(k)
}

/// The vehicles offered here (on a server only its own, #1183) that the search finds.
fn buses(app: &App, query: &str) -> Vec<Bus> {
    let offered = crate::lan::server_offers();
    let menus = &app.menus;
    menus
        .vehicle_list
        .iter()
        .filter(|(name, file)| {
            offered
                .as_deref()
                .is_none_or(|o| crate::lan::offers(o, file))
                && search_matches(name, file, query)
        })
        .map(|(name, file)| {
            let (maker, ty) = menus.vehicle_meta.get(file).cloned().unwrap_or_default();
            Bus {
                name: name.clone(),
                maker,
                ty,
                file: file.clone(),
            }
        })
        .collect()
}

pub(super) fn rows(app: &App) -> Rows {
    let query = query(app);
    let buses = buses(app, query);
    let stars = super::place_quick::stars();
    let mut out = Rows::new();
    if query.is_empty() {
        let title = tr("My depot:");
        let title = title.trim_end_matches([':', '：', ' ', '\u{a0}', '\u{202f}']);
        section(&mut out, title, depot_rows(app));
        section(&mut out, &tr("Starred"), starred_rows(&buses, &stars));
        if !out.is_empty() {
            out.push((tr("All buses"), HEADING.into()));
        }
    }
    if buses.is_empty() {
        out.push((tr("No bus found"), HEADING.into()));
    }
    let makes = makes(&buses, &stars);
    out.extend(tree(&makes, |action| {
        !query.is_empty() || app.menus.place_list.open.contains(action)
    }));
    out
}

fn section(out: &mut Rows, title: &str, rows: Rows) {
    if !rows.is_empty() {
        out.push((title.into(), HEADING.into()));
        out.extend(rows);
    }
}

/// The depot's buses but those in the world already.
fn depot_rows(app: &App) -> Rows {
    let offered = crate::lan::server_offers();
    let driven = app.args.depot.as_deref().filter(|_| app.player.is_some());
    crate::depot_bus::listed()
        .into_iter()
        .filter(|b| {
            offered
                .as_deref()
                .is_none_or(|o| crate::lan::offers(o, &b.bus))
                && driven != Some(b.id.as_str())
                && !app.session.depot_ids.here().any(|id| id == b.id)
        })
        .map(|b| line(1, b.name.trim(), b.plate.trim(), format!("depot {}", b.id)))
        .collect()
}

fn starred_rows(buses: &[Bus], stars: &[String]) -> Rows {
    buses
        .iter()
        .filter(|b| stars.contains(&file_key(&b.file)))
        .map(|b| line(1, &b.name, "", format!("bus {}", b.file)))
        .collect()
}

fn count(text: &str, n: usize) -> String {
    tr(text).replace("{n}", &n.to_string())
}

fn tree(makes: &[Make], open: impl Fn(&str) -> bool) -> Rows {
    let mut out = Rows::new();
    for m in makes {
        if let ([f], 1) = (&m.families[..], m.count()) {
            // (a make with one bus: that bus at once, under the make's name)
            let (ty, file) = &f.versions[0];
            let (name, detail) = if m.name.is_empty() {
                (&f.name, ty)
            } else {
                (&m.name, &f.name)
            };
            let detail = if detail == name { "" } else { detail };
            out.push(line(0, name, detail, format!("bus {file}")));
            continue;
        }
        let action = format!("maker {}", m.name);
        let shown = open(&action);
        let other = tr("Other");
        let name = if m.name.is_empty() { &other } else { &m.name };
        out.push(line(0, name, &count("{n} buses", m.count()), action));
        if !shown {
            continue;
        }
        let singles: Vec<_> = m
            .families
            .iter()
            .filter(|f| f.versions.len() == 1)
            .map(|f| (f.name.as_str(), f.versions[0].1.as_str()))
            .collect();
        let mut single_details = tell_apart(&singles).into_iter();
        for f in &m.families {
            if let [(_, file)] = &f.versions[..] {
                let detail = single_details.next().unwrap_or_default();
                out.push(line(1, &f.name, &detail, format!("bus {file}")));
                continue;
            }
            let action = format!("model {}", f.key);
            let shown = open(&action);
            let detail = count("{n} versions", f.versions.len());
            out.push(line(1, &f.name, &detail, action));
            if shown {
                let versions: Vec<_> = f
                    .versions
                    .iter()
                    .map(|v| (v.0.as_str(), v.1.as_str()))
                    .collect();
                let details = tell_apart(&versions);
                out.extend(
                    versions
                        .iter()
                        .zip(&details)
                        .map(|((label, file), detail)| {
                            line(2, label, detail, format!("bus {file}"))
                        }),
                );
            }
        }
    }
    out
}

/// The first bus of a make or a model, for its picture.
pub(super) fn first_bus(app: &App, action: &str) -> Option<String> {
    let query = query(app);
    let makes = makes(&buses(app, query), &super::place_quick::stars());
    let family = makes.iter().find_map(|m| {
        if action.strip_prefix("maker ") == Some(m.name.as_str()) {
            return m.families.first();
        }
        let key = action.strip_prefix("model ")?;
        m.families.iter().find(|f| f.key == key)
    })?;
    Some(family.versions[0].1.clone())
}

/// Opens the make and the model of a bus.
fn reveal(app: &mut App, file: &str) {
    let makes = makes(&buses(app, ""), &[]);
    let holds = |f: &&Family| f.versions.iter().any(|v| v.1 == file);
    let found = makes
        .iter()
        .find_map(|m| Some((&m.name, &m.families.iter().find(holds)?.key)));
    if let Some((make, key)) = found {
        let open = &mut app.menus.place_list.open;
        open.insert(format!("maker {make}"));
        open.insert(format!("model {key}"));
    }
}

/// The bus driven, as the list has it.
fn driven(app: &App) -> Option<String> {
    let path = &app.player.as_ref()?.vehicle.ty.def.path;
    let key = file_key(&super::bus_preview::repaint_bus_path(&app.args.root, path));
    let vehicles = &app.menus.vehicle_list;
    let found = vehicles.iter().find(|v| file_key(&v.1) == key)?;
    Some(found.1.clone())
}

/// The list is asked for from the game: the make of the bus driven is open.
pub(crate) fn show(app: &mut App) {
    if let Some(file) = driven(app) {
        reveal(app, &file);
    }
    app.open_list(ListKind::PlaceMaker);
}

/// Line `k` was chosen: the list comes back to it.
pub(crate) fn remember(app: &mut App, kind: &ListKind, k: usize, action: &str) {
    if *kind != ListKind::PlaceMaker || !super::bus_preview::selectable(action) {
        return;
    }
    app.menus.place_list.at = Some((k, action.to_string()));
    if let Some(file) = action.strip_prefix("bus ") {
        reveal(app, file);
    }
}

/// The line the list just opened starts on (none: its first one): the one last chosen, or the
/// bus driven where neither a depot nor a starred bus is offered first.
pub(crate) fn start(app: &App) -> Option<usize> {
    if app.menus.list_kind != Some(ListKind::PlaceMaker) || !query(app).is_empty() {
        return None;
    }
    let rows = app.menus.admin_list.as_ref()?;
    let last = |action: &str| rows.iter().rposition(|r| r.1 == action);
    if let Some((k, action)) = &app.menus.place_list.at {
        let there = rows.get(*k).is_some_and(|r| r.1 == *action);
        return if there { Some(*k) } else { last(action) };
    }
    if rows.iter().any(|r| r.1 == HEADING) {
        return None;
    }
    last(&format!("bus {}", driven(app)?))
}

/// Open or close a make or a model (a search shows them all open).
pub(super) fn toggle(app: &mut App, action: &str) {
    if query(app).is_empty() {
        let open = &mut app.menus.place_list.open;
        if !open.remove(action) {
            open.insert(action.to_string());
        }
    }
}

/// Right on line `k` opens it, then goes in; Left closes it, or goes up to what holds it.
/// False when another list is open.
pub(crate) fn fold(app: &mut App, k: usize, right: bool) -> bool {
    if app.menus.list_kind != Some(ListKind::PlaceMaker) {
        return false;
    }
    let Some(rows) = app.menus.admin_list.as_ref() else {
        return false;
    };
    let Some((label, action)) = rows.get(k).cloned() else {
        return true;
    };
    let shown = is_open(|k| rows.get(k).map(|r| r.0.as_str()), k);
    let searching = !query(app).is_empty();
    if opens(&action) && shown != right && !searching {
        toggle(app, &action);
        app.refresh_list();
    } else if right && shown {
        app.menus.chooser = Some(k + 1);
    } else if !right {
        let depth = parts(&label).0;
        let up = rows[..k]
            .iter()
            .rposition(|r| opens(&r.1) && parts(&r.0).0 < depth);
        app.menus.chooser = up.or(app.menus.chooser);
    }
    true
}

#[cfg(test)]
#[path = "place_list_tests.rs"]
mod tests;
