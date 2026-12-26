//! What the page of a line's tours shows beside them, as the launcher's Drive page does: the
//! map's other lines to go on to, and the route of the chosen trip on a small map.

use super::*;
use omsi_navigator::trip_sketch::TripSketch;

/// The page of a line's tours: kept while the page is open.
#[derive(Default)]
pub(crate) struct DutyPage {
    /// The line whose tours are shown.
    pub(crate) line: String,
    /// The timetable's lines: name and facts ("5 tours").
    pub(crate) lines: Vec<(String, String)>,
    /// The chosen trip's name and its map (none: the map's network has no path of it).
    sketch: Option<(String, Option<TripSketch>)>,
}

impl DutyPage {
    pub(crate) fn sketch(&self) -> Option<&TripSketch> {
        self.sketch.as_ref()?.1.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn of_lines(line: &str, lines: &[(&str, &str)]) -> DutyPage {
        DutyPage {
            line: line.into(),
            lines: lines.iter().map(|l| (l.0.into(), l.1.into())).collect(),
            sketch: None,
        }
    }
}

/// The page for the list that opens: the lines are read once, not with every picture.
pub(crate) fn opened(app: &App, kind: &ListKind) -> Option<DutyPage> {
    let ListKind::Tours(line, _) = kind else {
        return None;
    };
    let lines = list_rows::lines(app)
        .into_iter()
        .filter_map(|(label, action)| {
            let name = action.strip_prefix("line ")?;
            let facts = label
                .rsplit_once("  (")
                .map_or("", |(_, facts)| facts.trim_end_matches(')'));
            Some((name.to_string(), facts.to_string()))
        })
        .collect();
    Some(DutyPage {
        line: line.clone(),
        lines,
        sketch: None,
    })
}

/// The map of the trip chosen now, made anew when another is chosen (and once the navigator
/// has read the map's network).
pub(crate) fn update_sketch(app: &mut App) {
    let Some(page) = app.menus.duty_page.as_ref() else {
        return;
    };
    let Some((trip, stops)) = chosen_trip(app) else {
        // (nothing to show, for example a tour without stops: not the former one's route)
        if let Some(page) = app.menus.duty_page.as_mut() {
            page.sketch = None;
        }
        return;
    };
    if page.sketch.as_ref().is_some_and(|s| s.0 == trip) {
        return;
    }
    let (Some(sch), Some(nav)) = (
        crate::duty_book::timetable(app),
        app.menus.navigator.as_ref(),
    ) else {
        return;
    };
    let (Some(net), Some(places)) = (nav.map_net(), nav.places()) else {
        return;
    };
    let lanes = sch.trip_route_in(net, &trip);
    let stops = stops.iter().map(|id| places.get(id).copied()).collect();
    let sketch = TripSketch::of_trip(net, &lanes, stops);
    if let Some(page) = app.menus.duty_page.as_mut() {
        page.sketch = Some((trip, sketch));
    }
}

/// The name of the trip chosen on the page and the stops it calls at, in the order listed.
fn chosen_trip(app: &App) -> Option<(String, Vec<i64>)> {
    let k = app.menus.chooser?;
    let (line, number) = tour_at(app, k)?;
    let (_, _, at, _) = tour_choice(app, k)?;
    let sch = crate::duty_book::timetable(app)?;
    let stops = sch.tour_trip_stops(&line, &number, at);
    let tours = &sch.data.lines.iter().find(|l| l.name == line)?.tours;
    let tour = tours.iter().find(|t| t.number == number)?;
    let name = tour_trip_name(sch, tour, stops.first()?.0)?;
    let ids = sch
        .data
        .trips
        .iter()
        .find(|t| t.is_named(&name))?
        .station_ids();
    let stops = stops
        .iter()
        .map(|s| ids.get(s.1).copied().unwrap_or(-1))
        .collect();
    Some((name, stops))
}
