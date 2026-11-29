//! The setvar editor (Esc → Vehicle → "Setvars..."): a panel of the bus's own options, from
//! its repaints' `[setvar]`s and the ones given on the command line, with named presets for that
//! bus type. Values set here stay over the repaint's `[setvar]`, as one given with `--setvar` does.
//! The state and the file are
//! shared with the mX front end (`omsi_launcher_model::setvar_presets`).

use super::{button, card, divider, el, grow_row, input, note, row, text, title};
use omsi_launcher_model::setvar_presets as store;
use omsi_plugin::api::Value;
use omsi_plugin::ui::{Anchor, Element, Kind, Panel, RowAlign, Weight};
use omsi_ui::theme::Palette;

const WIDTH: f32 = 600.0;

#[derive(Default)]
pub(crate) struct SetvarEditor {
    state: store::Editor,
}

impl SetvarEditor {
    fn new(app: &crate::App) -> Self {
        let p = app.player.as_ref().expect("open checks for a player");
        let ty = &p.vehicle.ty;
        let mut vars: Vec<String> = ty
            .paint_schemes
            .iter()
            .flat_map(|s| s.set_vars.iter().map(|(n, _)| n.to_ascii_lowercase()))
            .chain(
                app.args
                    .setvar
                    .as_deref()
                    .into_iter()
                    .flat_map(|sv| sv.split(','))
                    .filter_map(|kv| kv.split_once('='))
                    .map(|(n, _)| n.trim().to_ascii_lowercase())
                    .filter(|n| !n.is_empty()),
            )
            .collect();
        let values = vars
            .iter()
            .filter_map(|n| p.vehicle.var(n).map(|v| (n.clone(), v.to_string())))
            .collect();
        vars.retain(|n| p.vehicle.var(n).is_some());
        let bus = p.vehicle.ty.def.path.to_string_lossy().to_string();
        Self {
            state: store::Editor::new(bus, vars, values),
        }
    }

    /// The variables of the bus you drive, with a field for each and its presets above them.
    pub(crate) fn panel(&self, pal: Palette) -> Panel {
        let tr = omsi_ui::tr;
        let e = &self.state;
        let (first, pages) = e.page();
        let mut c = vec![
            title("Setvars"),
            note(
                &tr(
                    "Change a value and it is set on the bus at once. Values you choose stay over the repaint's own setvars.",
                ),
                pal,
            ),
        ];
        let names = e.names();
        if !names.is_empty() {
            let at = e
                .chosen
                .as_deref()
                .and_then(|n| names.iter().position(|x| x == n))
                .unwrap_or(0);
            c.push(el(
                Some("presets"),
                Kind::Tabs {
                    tabs: names,
                    selected: at,
                },
            ));
            c.push(grow_row(vec![
                button("apply", &tr("Apply preset"), Some("check")),
                button("delete", &tr("Delete preset"), Some("delete")),
            ]));
        }
        c.push(divider());
        c.push(row(
            vec![
                input(
                    "preset_name",
                    &e.preset_name,
                    &tr("Name for the current setvars"),
                    store::NAME_LIMIT,
                ),
                button("save", &tr("Save preset"), Some("save")),
            ],
            RowAlign::Start,
        ));
        c.push(divider());
        c.push(input(
            "filter",
            &e.filter,
            &tr("Find a variable"),
            store::NAME_LIMIT * 2,
        ));
        let shown = e.filtered();
        for name in shown.iter().skip(first).take(store::PAGE_SIZE) {
            let value = e
                .values
                .get(name.as_str())
                .map(String::as_str)
                .unwrap_or("");
            let on = value.parse::<f32>().is_ok_and(|v| v > 0.5);
            let state = if on {
                tr("on").into_owned()
            } else {
                tr("off").into_owned()
            };
            c.push(row(
                vec![
                    Element {
                        grow: true,
                        ..text(name, 13.0, Weight::Regular)
                    },
                    button(&format!("t:{name}"), &state, None),
                    input(&format!("v:{name}"), value, "0 / 1", store::VALUE_LIMIT),
                ],
                RowAlign::Start,
            ));
        }
        if shown.is_empty() {
            c.push(note(&tr("No setvars match the filter."), pal));
        }
        c.push(row(
            vec![
                button("page_prev", &tr("Previous"), Some("chevron_left")),
                note(
                    &format!("{} / {}", first / store::PAGE_SIZE + 1, pages.max(1)),
                    pal,
                ),
                button("page_next", &tr("Next"), Some("chevron_right")),
            ],
            RowAlign::Between,
        ));
        if let Some(said) = &e.said {
            c.push(note(said, pal));
        }
        c.push(row(
            vec![
                note(&tr("Esc or Close leaves the values on the bus."), pal),
                button("close", &tr("Close"), Some("close")),
            ],
            RowAlign::Between,
        ));
        card(Anchor::Right, -12.0, 0.0, WIDTH, 235, pal, c)
    }
}

/// Open the editor for the bus you drive; the game menu closes so the bus stays in view.
pub(crate) fn open(app: &mut crate::App) {
    if crate::app_impl::on_server(&app.args) {
        app.service_msg = Some(("Setvars cannot be edited on a server".into(), 3.0));
        return;
    }
    if app.player.is_none() {
        app.service_msg = Some(("No vehicle to edit the setvars of".into(), 3.0));
        return;
    }
    app.close_game_menu();
    app.menus.game_panels.setvars = Some(SetvarEditor::new(app));
}

/// The tabs count from one; the editor's list counts from zero.
fn tab_index(value: &Value) -> Option<usize> {
    match value {
        Value::Int(n) if *n > 0 => Some((*n - 1) as usize),
        Value::Num(n) if *n >= 1.0 => Some((*n - 1.0) as usize),
        _ => None,
    }
}

/// A field was edited: keep its text and, when it is a number, set it on the bus now.
pub(crate) fn change(app: &mut crate::App, id: &str, value: &Value) {
    match id {
        "preset_name" => {
            if let (Value::Str(text), Some(e)) = (value, app.menus.game_panels.setvars.as_mut()) {
                e.state.set_name(text);
            }
        }
        "filter" => {
            if let (Value::Str(text), Some(e)) = (value, app.menus.game_panels.setvars.as_mut()) {
                e.state.set_filter(text);
            }
        }
        "presets" => {
            let preset = app
                .menus
                .game_panels
                .setvars
                .as_mut()
                .and_then(|e| e.state.choose(tab_index(value)));
            if let Some(preset) = preset {
                for (name, value) in &preset.vars {
                    set_on_bus(app, name, value);
                }
            }
        }
        _ => {
            let Some(name) = id.strip_prefix("v:") else {
                return;
            };
            let Value::Str(text) = value else { return };
            let text = app
                .menus
                .game_panels
                .setvars
                .as_mut()
                .and_then(|e| e.state.set_value(name, text));
            if let Some(text) = text {
                set_on_bus(app, name, &text);
            }
        }
    }
}

/// A button was clicked.
pub(crate) fn click(app: &mut crate::App, id: &str) {
    match id {
        "close" => app.menus.game_panels.setvars = None,
        "save" | "delete" => {
            if let Some(e) = app.menus.game_panels.setvars.as_mut() {
                let said = if id == "save" {
                    e.state.save()
                } else {
                    e.state.delete()
                };
                e.state.said = said;
            }
        }
        "apply" => {
            let preset = app
                .menus
                .game_panels
                .setvars
                .as_mut()
                .and_then(|e| e.state.apply());
            if let Some(preset) = preset {
                for (name, value) in &preset.vars {
                    set_on_bus(app, name, value);
                }
            }
        }
        "page_prev" | "page_next" => {
            let dir = if id == "page_next" { 1 } else { -1 };
            if let Some(e) = app.menus.game_panels.setvars.as_mut() {
                e.state.turn_page(dir);
            }
        }
        _ => {
            let Some(name) = id.strip_prefix("t:") else {
                return;
            };
            let next = app
                .menus
                .game_panels
                .setvars
                .as_mut()
                .and_then(|e| e.state.toggle(name));
            if let Some(next) = next {
                set_on_bus(app, name, &next);
            }
        }
    }
}

/// Set one variable on the bus, if the text is a value the game can use.
fn set_on_bus(app: &mut crate::App, name: &str, text: &str) {
    let Some(v) = store::value(text).and_then(|s| s.parse::<f32>().ok()) else {
        return;
    };
    if let Some(p) = app.player.as_mut() {
        p.vehicle.set_var_over_scheme(name, v);
    }
}
