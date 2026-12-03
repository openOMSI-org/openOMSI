//! The number plates chooser: the map's `registrations.txt`, its blank plates included (#1751).

use crate::App;

/// The map's registrations as chooser lines, with a blank one labelled so it can be picked.
pub(super) fn rows(app: &App) -> Vec<(String, String)> {
    let tr = |t: &str| omsi_ui::tr(t).into_owned();
    let mut out = Vec::new();
    if let Some(w) = app.world.as_deref() {
        let mut seen_blank = false;
        for reg in w.registrations() {
            if reg.is_empty() {
                if seen_blank {
                    continue;
                }
                seen_blank = true;
            }
            out.push((
                if reg.is_empty() {
                    tr("Blank plate")
                } else {
                    reg.clone()
                },
                format!("plate\u{1}{reg}"),
            ));
        }
    }
    if out.is_empty() {
        out.push((tr("This map has no number plates"), "back".into()));
    }
    out
}

/// The vehicle page's row that opens the plate list (here, as menu_pages.rs is at its size cap).
pub(super) fn plate_row() -> (String, String) {
    super::opens(
        "Number plate",
        "Choose one of the map's number plates",
        "plate",
    )
}
