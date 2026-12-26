//! What the destination form chooses from without leaving it (#5133): the bus's depot files, the
//! destinations of the one chosen, and the trip of the duty.

use super::super::{button, el, grow_row, input, note, title};
use super::DestForm;
use omsi_plugin::ui::{Element, Kind};
use omsi_ui::theme::Palette;
use omsi_vehicle::Hof;
use omsi_vehicle::hof::{depot_files, trip_in_depots};
use std::path::PathBuf;
use std::sync::Arc;

/// Rows of a page: the card stays as high as the form it stands in for.
const ROWS: usize = 8;

/// The list open in the form's place.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct List {
    /// The depot files of the rows; none: the rows are destinations.
    files: Vec<PathBuf>,
    /// A row's place in the files or in the depot file's destinations, and its text.
    rows: Vec<(usize, String)>,
    pub(super) find: String,
    page: usize,
}

impl List {
    fn depots(files: Vec<(String, PathBuf)>) -> Self {
        let (names, files): (Vec<_>, Vec<_>) = files.into_iter().unzip();
        Self {
            files,
            rows: names.into_iter().enumerate().collect(),
            ..Default::default()
        }
    }

    /// The destinations in the depot file's order, as OMSI lists them.
    pub(super) fn destinations(hof: &Hof) -> Self {
        Self {
            rows: hof
                .termini
                .iter()
                .enumerate()
                .filter(|(_, t)| t.texture_id != omsi_vehicle::hof::FREE_TEXT)
                .map(|(i, t)| (i, format!("{}  {}", t.code, t.menu_name().trim())))
                .collect(),
            ..Default::default()
        }
    }

    pub(super) fn found(&self) -> Vec<&(usize, String)> {
        let want = self.find.trim().to_lowercase();
        self.rows
            .iter()
            .filter(|(_, t)| t.to_lowercase().contains(&want))
            .collect()
    }

    pub(super) fn set_find(&mut self, typed: &str) {
        self.find = typed.to_string();
        self.page = 0;
    }

    pub(super) fn elements(&self, pal: Palette) -> Vec<Element> {
        let tr = omsi_ui::tr;
        let found = self.found();
        let pages = found.len().div_ceil(ROWS).max(1);
        let page = self.page.min(pages - 1);
        let mut c = vec![
            title(&tr(if self.files.is_empty() {
                "Choose from the depot file"
            } else {
                "Depot file"
            })),
            input("find", &self.find, &tr("Search..."), 60),
        ];
        if found.is_empty() {
            c.push(note(&tr("Nothing found"), pal));
        }
        c.extend(
            found
                .iter()
                .skip(page * ROWS)
                .take(ROWS)
                .map(|(i, t)| grow_row(vec![button(&format!("row {i}"), t, None)])),
        );
        if pages > 1 {
            c.push(note(&format!("{} / {pages}", page + 1), pal));
            c.push(grow_row(vec![
                button("prev", &tr("Previous"), Some("chevron_left")),
                button("next", &tr("Next"), Some("chevron_right")),
            ]));
        }
        c.push(el(None, Kind::Divider));
        c.push(grow_row(vec![button("back", &tr("Back"), None)]));
        c
    }
}

/// The depot file the form chooses from: the one picked in it, else the bus's.
pub(super) fn hof_of(app: &crate::App, form: &DestForm) -> Option<Arc<Hof>> {
    let bus = || app.player.as_ref()?.vehicle.host.hof.clone();
    form.hof.clone().or_else(bus)
}

/// A click on what opens a list, or in one. True when it was one.
pub(super) fn click(app: &mut crate::App, id: &str) -> bool {
    let Some(form) = app.menus.game_panels.dest.as_ref() else {
        return false;
    };
    let hof = hof_of(app, form);
    let depots = (id == "depot")
        .then(|| app.player.as_ref())
        .flatten()
        .map(|p| {
            List::depots(crate::game_lists::labelled_depot_files(
                p.vehicle.ty.def.dir(),
            ))
        });
    let Some(form) = app.menus.game_panels.dest.as_mut() else {
        return false;
    };
    match id {
        "depot" => match depots.filter(|l| !l.files.is_empty()) {
            Some(l) => form.list = Some(l),
            None => form.said = Some(omsi_ui::tr("This bus has no depot files (.hof)").into()),
        },
        "list" => match hof {
            Some(h) => form.list = Some(List::destinations(&h)),
            None => {
                let none = omsi_ui::tr("This bus has no depot file (.hof) with destinations");
                form.said = Some(none.into());
            }
        },
        "back" => form.list = None,
        "prev" | "next" => {
            if let Some(l) = form.list.as_mut() {
                let last = l.found().len().div_ceil(ROWS).max(1) - 1;
                l.page = match id {
                    "next" => (l.page + 1).min(last),
                    _ => l.page.saturating_sub(1),
                };
            }
        }
        // (Enter in the search: the first one found)
        "find" => {
            let first = form.list.as_ref().and_then(|l| Some(l.found().first()?.0));
            if let Some(i) = first {
                take_row(form, hof.as_deref(), i);
            }
        }
        _ => match id.strip_prefix("row ").and_then(|i| i.parse().ok()) {
            Some(i) => take_row(form, hof.as_deref(), i),
            None => return false,
        },
    }
    true
}

/// Row `i` of the open list goes into the form.
pub(super) fn take_row(form: &mut DestForm, hof: Option<&Hof>, i: usize) {
    let Some(list) = form.list.take() else {
        return;
    };
    if list.files.is_empty() {
        if let Some(hof) = hof {
            form.take_terminus(hof, i);
        }
    } else if let Some(file) = list.files.get(i) {
        match Hof::load(file) {
            Ok(h) => form.take_depot(h),
            Err(e) => {
                let e = e.to_string();
                form.said = Some(omsi_ui::i18n::tr_fill_words(
                    "Depot file: {e}",
                    &[("{e}", &e)],
                ));
            }
        }
    }
}

impl DestForm {
    /// Another depot file: "Select" gives it to the bus. A destination picked was the former's.
    pub(super) fn take_depot(&mut self, hof: Hof) {
        self.depot = hof.name.trim().to_string();
        self.hof = Some(Arc::new(hof));
        self.pick = None;
        self.said = None;
    }

    pub(super) fn take_terminus(&mut self, hof: &Hof, ti: usize) {
        if let Some(t) = hof.termini.get(ti) {
            self.lines = [t.menu_name().trim().to_string(), String::new()];
            self.pick = Some(ti);
            self.said = None;
        }
    }
}

/// The line and the destination of the duty's trip go into the form, with the depot file that
/// has them when the bus's has not.
pub(super) fn from_timetable(app: &mut crate::App) {
    let trip = app.session.duty.as_ref().map(|d| d.trip_for_ibis().0);
    let (Some(form), Some(p)) = (app.menus.game_panels.dest.as_ref(), app.player.as_ref()) else {
        return;
    };
    let now = hof_of(app, form);
    let found = trip.map(|trip| {
        let others = depot_files(p.vehicle.ty.def.dir())
            .into_iter()
            .filter(|f| now.as_ref().is_none_or(|h| h.path != *f))
            .filter_map(|f| Hof::load(&f).ok());
        let (line, terminus) = (trip.line.trim(), trip.terminus.trim());
        let stops: Vec<&str> = trip.stops.iter().map(|s| s.name.as_str()).collect();
        let end = trip_in_depots(now.as_deref(), others, line, terminus, &stops);
        (line.to_string(), terminus.to_string(), end)
    });
    let Some(form) = app.menus.game_panels.dest.as_mut() else {
        return;
    };
    match found {
        None => {
            form.said = Some(omsi_ui::tr("You have no duty: there is no trip to read").into());
        }
        Some((line, terminus, None)) => {
            form.said = Some(
                omsi_ui::tr("No depot file of this bus has line {line} to {terminus}")
                    .replace("{line}", &line)
                    .replace("{terminus}", &terminus),
            );
        }
        Some((line, _, Some((other, ti)))) => {
            form.route = line;
            if let Some(h) = other {
                form.take_depot(h);
            }
            if let Some(h) = form.hof.clone().or(now) {
                form.take_terminus(&h, ti);
            }
        }
    }
}

#[cfg(test)]
mod tests;
