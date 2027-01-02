//! The options as the setting `settings_view` has them: the essential ones, or all.

use super::*;
use omsi_settings_ui::essential;

const MEMORY: &str = "Display and memory";
/// Pages that are short already, or only there for those who need them.
const WHOLE: [&str; 2] = ["Graphics", "VR"];

pub(super) fn simple() -> bool {
    settings_file()["settings_view"] != "advanced"
}

pub(super) fn pages(app: &App, simple: bool) -> Vec<Page> {
    let mut pages = options_pages(app);
    if simple {
        pages.retain(|p| ![ADVANCED_GRAPHICS, MEMORY].contains(&p.0));
        for (_, rows) in pages.iter_mut().filter(|p| !WHOLE.contains(&p.0)) {
            *rows = essential::keep(std::mem::take(rows), HEADING, ADJUST);
        }
    }
    let (name, desc, id) = if simple {
        let desc = "Every single setting, for fine tuning";
        ("Advanced", desc, "settings_view advanced")
    } else {
        let desc = "Only the settings most players need";
        ("Simple", desc, "settings_view simple")
    };
    for (_, rows) in pages.iter_mut().filter(|p| !p.1.is_empty()) {
        rows.push(button(name, "Show", desc, id));
    }
    pages
}

/// While something is searched in the options: the rows of every page, whatever the view.
pub(super) fn found(app: &App, kind: &ListKind) -> Option<Vec<(String, String)>> {
    let search = &app.shell.settings_search;
    if !matches!(kind, ListKind::Options(_))
        || search.query.trim().is_empty()
        || search.page != kind.key()
    {
        return None;
    }
    let pages = options_pages(app).into_iter().map(|(title, rows)| {
        let title_shown = omsi_ui::tr(title).into_owned();
        (title_shown, WHOLE.contains(&title), rows)
    });
    let advanced = simple().then(|| omsi_ui::tr("Advanced"));
    Some(essential::searched(
        pages,
        HEADING,
        ADJUST,
        advanced.as_deref(),
    ))
}

/// Change the view and stay on the page shown, if the other view has it.
pub(super) fn choose(app: &mut App, kind: &ListKind, view: &str) -> ListKind {
    let title = pages_of(app, kind).and_then(|(pages, tab)| pages.get(tab).map(|p| p.0));
    let title = match title {
        Some(ADVANCED_GRAPHICS | MEMORY) => "Graphics",
        title => title.unwrap_or_default(),
    };
    remember_setting("settings_view", view);
    forget_page_titles(app);
    ListKind::Options(tab_of(app, ListKind::Options(0), title))
}
