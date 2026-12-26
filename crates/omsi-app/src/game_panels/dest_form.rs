//! The destination form (the quick menu's destination tile, OMSI's `Tform_setline`): the
//! depot file, the route number and two free lines of text for the displays, "Select" to set
//! them all at once and "Clear display" to leave the displays empty. A first line that names
//! one of the depot file's destinations (and no second line) picks that destination, its
//! roller blind included; any other text becomes a destination of its own
//! (`Hof::with_free_text`), which the matrix displays show through their scripts. The depot
//! file and the destination can be picked from lists in the form, and the duty's trip can fill
//! it in ([`pick`], #5133).

mod pick;

use super::{button, card, grow_row, input, note, text, title};
use omsi_plugin::api::Value;
use omsi_plugin::ui::{Anchor, Panel, Weight};
use omsi_ui::theme::Palette;

/// What is typed into the form.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DestForm {
    pub route: String,
    pub lines: [String; 2],
    pub(super) said: Option<String>,
    /// The name of the depot file the form chooses from.
    pub(super) depot: String,
    /// Another depot file than the bus's, given to it by "Select".
    pub(super) hof: Option<std::sync::Arc<omsi_vehicle::Hof>>,
    /// The row of the depot file `lines[0]` was picked from.
    pub(super) pick: Option<usize>,
    pub(super) list: Option<pick::List>,
}

impl DestForm {
    pub(crate) fn panel(&self, pal: Palette) -> Panel {
        let help = self.said.as_deref().map(str::to_owned).unwrap_or_else(|| omsi_ui::tr("A destination of the depot file is found by its name; any other text is shown as it is typed.").into_owned());
        if let Some(list) = &self.list {
            let list = list.elements(pal);
            return card(Anchor::Center, 0.0, 0.0, 420.0, 236, pal, list);
        }
        let depot = format!("{}: {}", omsi_ui::tr("Depot file"), self.depot);
        let children = vec![
            title(&omsi_ui::tr("Destination display")),
            grow_row(vec![button("depot", &depot, Some("expand_more"))]),
            text(&omsi_ui::tr("Route number"), 13.0, Weight::Medium),
            input("route", &self.route, "137", 12),
            text(&omsi_ui::tr("Destination, two lines"), 13.0, Weight::Medium),
            input("line1", &self.lines[0], &omsi_ui::tr("First line"), 60),
            input(
                "line2",
                &self.lines[1],
                &omsi_ui::tr("Second line (may stay empty)"),
                60,
            ),
            // (the depot file's destinations to pick from, as OMSI's form lists them, #2219)
            grow_row(vec![button(
                "list",
                &omsi_ui::tr("Choose from the depot file"),
                Some("view_list"),
            )]),
            grow_row(vec![button(
                "timetable",
                &omsi_ui::tr("Read from the timetable"),
                Some("departure_board"),
            )]),
            grow_row(vec![
                button("clear", &omsi_ui::tr("Clear display"), Some("delete")),
                button("select", &omsi_ui::tr("Select"), Some("check")),
                button("close", &omsi_ui::tr("Close"), Some("close")),
            ]),
            note(&help, pal),
        ];
        card(Anchor::Center, 0.0, 0.0, 420.0, 236, pal, children)
    }

    /// The row of `hof` the form means: the one picked, while its name still stands there,
    /// else the one [`named`].
    fn terminus(&self, hof: &omsi_vehicle::Hof) -> Option<usize> {
        let [name, second] = &self.lines;
        self.pick
            .filter(|_| second.trim().is_empty())
            .filter(|&ti| {
                hof.termini
                    .get(ti)
                    .is_some_and(|t| t.menu_name().trim() == name)
            })
            .or_else(|| named(hof, &self.lines))
    }
}

/// The form opened, filled with what the bus shows.
pub(crate) fn open(app: &mut crate::App) {
    let Some(p) = app.player.as_ref() else {
        app.service_msg = Some(("No vehicle to set a destination for".into(), 3.0));
        return;
    };
    let route = crate::game_lists::form_route(&p.vehicle, p.blind_pick.as_ref());
    let shown = p.vehicle.host.hof.as_deref().and_then(|hof| {
        let ti = crate::schedule::shown_destination(&p.vehicle, hof, p.blind_pick.as_ref())?;
        hof.termini.get(ti).map(|t| (ti, t.menu_name()))
    });
    let depot = p.vehicle.host.hof.as_ref();
    let mut form = DestForm {
        route,
        depot: depot.map_or_else(|| "-".into(), |h| h.name.trim().to_string()),
        ..Default::default()
    };
    if let Some((ti, name)) = shown.filter(|(_, n)| n != omsi_vehicle::hof::FREE_TEXT) {
        form.lines[0] = name.trim().to_string();
        form.pick = Some(ti);
    }
    app.menus.game_panels.dest = Some(form);
}

/// A field typed into.
pub(crate) fn change(app: &mut crate::App, id: &str, value: &Value) {
    let (Some(f), Value::Str(s)) = (app.menus.game_panels.dest.as_mut(), value) else {
        return;
    };
    match id {
        "route" => f.route = s.clone(),
        "line1" => f.lines[0] = s.clone(),
        "line2" => f.lines[1] = s.clone(),
        "find" => {
            if let Some(l) = f.list.as_mut() {
                l.set_find(s);
            }
        }
        _ => {}
    }
    if id == "line1" || id == "line2" {
        let form = f.clone();
        let lines = form.lines.clone();
        let hof = pick::hof_of(app, &form);
        let said = hof.and_then(|hof| found(&hof, &lines));
        if let Some(f) = app.menus.game_panels.dest.as_mut() {
            f.said = said;
        }
    }
}

/// The destination of the depot file that `lines` name, if they name one: the first line
/// as a destination's name (or its first text), with no second line - or the start of one
/// name only, as OMSI's form completes it ("krank": Krankenhaus, #4371).
pub(crate) fn named(hof: &omsi_vehicle::Hof, lines: &[String; 2]) -> Option<usize> {
    if !lines[1].trim().is_empty() {
        return None;
    }
    match beginning(hof, &lines[0]) {
        (Some(ti), _) => Some(ti),
        (None, starts) if starts.len() == 1 => Some(starts[0]),
        _ => None,
    }
}

/// The destination `typed` names in full (a destination's name or first text, case left
/// aside), and the destinations whose name begins with it.
pub(crate) fn beginning(hof: &omsi_vehicle::Hof, typed: &str) -> (Option<usize>, Vec<usize>) {
    let want = typed.trim().to_lowercase();
    if want.is_empty() {
        return (None, Vec::new());
    }
    let names = |t: &omsi_vehicle::hof::Terminus| {
        [
            t.menu_name().trim().to_lowercase(),
            t.display_name().trim().to_lowercase(),
        ]
    };
    let real = || {
        hof.termini
            .iter()
            .enumerate()
            .filter(|(_, t)| t.texture_id != omsi_vehicle::hof::FREE_TEXT)
    };
    let full = real()
        .find(|(_, t)| names(t).iter().any(|n| *n == want))
        .map(|(i, _)| i);
    let starts = real()
        .filter(|(_, t)| names(t).iter().any(|n| n.starts_with(&want)))
        .map(|(i, _)| i)
        .collect();
    (full, starts)
}

/// What the first line typed so far finds among the depot file's destinations (#4371): the
/// one it completes to, or how many begin with it - said under the form as it is typed.
/// Nothing with a second line: two lines are free text (see [`named`]), whatever the first
/// begins with.
fn found(hof: &omsi_vehicle::Hof, lines: &[String; 2]) -> Option<String> {
    if !lines[1].trim().is_empty() {
        return None;
    }
    match beginning(hof, &lines[0]) {
        (Some(_), _) => None,
        (None, starts) if starts.len() == 1 => Some(
            omsi_ui::tr("Destination found: {name}")
                .replace("{name}", &hof.termini[starts[0]].menu_name()),
        ),
        (None, starts) if starts.len() > 1 => Some(
            omsi_ui::tr("{n} destinations begin with this: type on")
                .replace("{n}", &starts.len().to_string()),
        ),
        _ => None,
    }
}

pub(crate) fn click(app: &mut crate::App, id: &str) {
    match id {
        "close" => app.menus.game_panels.dest = None,
        "timetable" => pick::from_timetable(app),
        "select" | "clear" => {
            let Some(form) = app.menus.game_panels.dest.clone() else {
                return;
            };
            let clear = id == "clear";
            let said = set(app, &form, clear);
            let bus = app.player.as_ref();
            if !clear && bus.is_some_and(|p| p.vehicle.host.hof.is_some()) {
                app.menus.game_panels.dest = None;
                app.service_msg = Some((said, 3.0));
                return;
            }
            if let Some(f) = app.menus.game_panels.dest.as_mut() {
                f.said = Some(said);
                if clear {
                    *f = DestForm {
                        said: f.said.take(),
                        depot: std::mem::take(&mut f.depot),
                        hof: f.hof.take(),
                        ..Default::default()
                    };
                }
            }
        }
        // (Enter in a field is a click on it: as "Select")
        "route" | "line1" | "line2" => click(app, "select"),
        _ => {
            pick::click(app, id);
        }
    }
}

/// Set the bus's displays to `form` (or empty them); what was done, in words.
fn set(app: &mut crate::App, form: &DestForm, clear: bool) -> String {
    let lines = if clear {
        [String::new(), String::new()]
    } else {
        form.lines.clone()
    };
    let route = form.route.trim();
    let depot = form.hof.as_ref().filter(|_| !clear);
    if let (Some(h), Some(p)) = (depot, app.player.as_mut()) {
        p.vehicle.host.hof = Some(h.clone());
        p.vehicle.set_yard(&h.name);
    }
    if !clear && lines.iter().all(|l| l.trim().is_empty()) {
        if !route.is_empty() {
            crate::game_lists::set_route_by_hand(app, route);
        }
        // (the same messages as with destination lines when there is no bus or depot file)
        return match app.player.as_ref() {
            None => String::new(),
            Some(p) if p.vehicle.host.hof.is_none() => {
                omsi_ui::tr("This bus has no depot file (.hof) with destinations").into_owned()
            }
            Some(_) if route.is_empty() && depot.is_some() => {
                omsi_ui::i18n::tr_fill("Depot file: {}", &[("{}", &form.depot)])
            }
            Some(_) => omsi_ui::tr("Route number set").into_owned(),
        };
    }
    let Some(p) = app.player.as_mut() else {
        return String::new();
    };
    if clear {
        // (the route number off the matrix and the rollers as well)
        for name in ["SetLineTo", "Matrix_Nr", "Linie"] {
            if let Some(i) = p.vehicle.ty.program.str_var(name) {
                p.vehicle.state.str_vars[i as usize] = String::new();
            }
        }
    }
    let Some(hof) = p.vehicle.host.hof.clone() else {
        return omsi_ui::tr("This bus has no depot file (.hof) with destinations").into_owned();
    };
    // (#4371) a route number typed with the destination is the IBIS's line, set with it: the
    // route the bus shows now (`Matrix_Nr`, written by its script) would undo it
    let line = if !clear && crate::game_lists::numeric_ibis_line(route) {
        route.to_string()
    } else {
        crate::game_lists::destination_line(&p.vehicle)
    };
    let non_ibis = !clear && !route.is_empty() && !crate::game_lists::numeric_ibis_line(route);
    let display = (non_ibis && crate::game_lists::display_route_line(route)).then_some(route);
    let keep = !clear && crate::game_lists::route_keeps_blind(&form.route);
    let end = (!clear).then(|| form.terminus(&hof)).flatten();
    let (ti, msg) = match end {
        Some(ti) => {
            p.set_destination_by_hand_with_display(&hof, &line, display, ti, keep);
            (
                ti,
                format!(
                    "{} {}",
                    omsi_ui::tr("Destination:"),
                    hof.termini[ti].menu_name()
                ),
            )
        }
        None => {
            let (free, ti) = hof.with_free_text([&lines[0], &lines[1]]);
            let free = std::sync::Arc::new(free);
            p.vehicle.host.hof = Some(free.clone());
            p.set_destination_by_hand_with_display(&free, &line, display, ti, keep);
            log::info!(
                "destination display set to free text: {:?} / {:?}",
                lines[0],
                lines[1]
            );
            (
                ti,
                if clear {
                    omsi_ui::tr("Display cleared").into_owned()
                } else {
                    omsi_ui::tr("Destination set as typed").into_owned()
                },
            )
        }
    };
    if non_ibis && display.is_none() {
        crate::game_lists::set_symbol_route(p, Some(ti), route);
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_vehicle::hof::{Hof, Terminus};

    #[test]
    fn a_destination_is_found_by_its_name_alone() {
        let hof = Hof {
            termini: vec![Terminus {
                code: 12,
                texture_id: "Rathaus Spandau".into(),
                strings: vec!["Rathaus".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            named(&hof, &["rathaus spandau".into(), String::new()]),
            Some(0)
        );
        assert_eq!(named(&hof, &["Rathaus".into(), " ".into()]), Some(0));
        assert_eq!(
            named(&hof, &["Rathaus".into(), "via Altstadt".into()]),
            None,
            "two lines: free text"
        );
        assert_eq!(named(&hof, &["Sonderfahrt".into(), String::new()]), None);
        assert_eq!(named(&hof, &[String::new(), String::new()]), None);
        // (#4371) the start of one destination's name is that destination, as OMSI completes it
        assert_eq!(named(&hof, &["rathaus sp".into(), String::new()]), Some(0));
        let two = Hof {
            termini: vec![
                hof.termini[0].clone(),
                Terminus {
                    code: 13,
                    texture_id: "Rathenower Str.".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            named(&two, &["Rath".into(), String::new()]),
            None,
            "two begin with it: free text"
        );
        assert_eq!(named(&two, &["ratheno".into(), String::new()]), Some(1));
        assert_eq!(beginning(&two, "rath").1, vec![0, 1]);
        // (the note under the form says what "Select" will do: nothing found with a
        // second line, which makes the two lines free text)
        let typed = |a: &str, b: &str| found(&two, &[a.into(), b.into()]);
        assert!(typed("ratheno", "").is_some());
        assert!(typed("Rath", "").is_some(), "two begin with it");
        assert_eq!(typed("ratheno", "via Altstadt"), None);
        assert_eq!(typed("Rath", "via Altstadt"), None);
        assert!(
            typed("ratheno", " ").is_some(),
            "a blank second line is none"
        );
    }

    /// (#4371) the route number and the destination typed together, then "Select": both
    /// are set at once, as OMSI's form does - not the destination alone with the route the
    /// bus showed before.
    #[test]
    fn route_and_destination_typed_together_are_both_set() {
        let mut app = crate::assemble_app(
            <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
            Default::default(),
        );
        let mut v = crate::schedule::tests::script_test_vehicle(
            "{trigger:ai_scheduled_settarget}\n(L.$.SetLineTo) (S.$.shown)\n{end}\n",
            "IBIS_LinieKurs\nIBIS_TerminusCode\nAI_target_index\nMatrix_ziel_animationtimer\n",
            "SetLineTo\nMatrix_Nr\nLinie\nshown\n",
        );
        v.set_var("IBIS_LinieKurs", 1301.0);
        v.host.hof = Some(std::sync::Arc::new(Hof {
            termini: vec![
                Terminus {
                    code: 211,
                    texture_id: "Rathaus".into(),
                    strings: vec!["RATHAUS".into()],
                    ..Default::default()
                },
                Terminus {
                    code: 305,
                    texture_id: "Krankenhaus".into(),
                    strings: vec!["KRANKENHAUS".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
        app.player = Some(crate::spawn::test_player(v, vec![]));
        crate::game_lists::set_route_by_hand(&mut app, "13");
        // (the matrix script wrote the route it shows, as a real bus's does each frame)
        let v = &mut app.player.as_mut().unwrap().vehicle;
        let i = v.ty.program.str_var("Matrix_Nr").unwrap();
        v.state.str_vars[i as usize] = "13".into();
        let form = DestForm {
            route: "52".into(),
            lines: ["Krankenhaus".into(), String::new()],
            ..Default::default()
        };
        set(&mut app, &form, false);
        let v = &mut app.player.as_mut().unwrap().vehicle;
        v.update(0.016);
        assert_eq!(v.var("IBIS_LinieKurs"), Some(52.0), "the route typed");
        assert_eq!(v.str_var("SetLineTo"), "52");
        assert_eq!(
            v.var("IBIS_TerminusCode"),
            Some(305.0),
            "the destination typed"
        );
    }

    #[test]
    fn traditional_chinese_localizes_navigator_distances_and_destination_form() {
        crate::with_test_language("ZHT", || {
            assert_eq!(omsi_ui::units::Units::Metric.distance(160.0), "160 米");
            assert_eq!(omsi_ui::tr("<1 min"), "<1 分鐘");
            assert_eq!(
                omsi_ui::tr(
                    "Nothing to couple: back up to a trailer's coupling (within 2.5 m, in line)"
                ),
                "沒有可連接的物件：請倒車至拖車掛鉤處（2.5 米以內，成一直線）"
            );

            let panel = format!("{:?}", DestForm::default().panel(Palette::OPENOMSI));
            for text in [
                "目的地顯示",
                "路線編號",
                "目的地(兩行)",
                "第一行",
                "第二行(可留空)",
                "從車廠檔案選擇",
                "清除顯示",
                "選擇",
                "關閉",
                "車庫檔中的目的地依名稱尋找;其他文字依輸入內容顯示。",
            ] {
                assert!(
                    panel.contains(text),
                    "destination form is missing translated text: {text}"
                );
            }
        });
    }

    #[test]
    fn form_preserves_ibis_line_while_passing_lettered_route_to_display_trigger() {
        let mut app = crate::assemble_app(
            <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
            Default::default(),
        );
        let mut v = crate::schedule::tests::script_test_vehicle(
            "{trigger:ai_scheduled_settarget}\n(L.$.SetLineTo) (S.$.shown)\n0 (S.L.IBIS_LinieKurs)\n(L.L.triggers) 1 + (S.L.triggers)\n{end}\n",
            "IBIS_LinieKurs\nIBIS_TerminusCode\nAI_target_index\nMatrix_ziel_animationtimer\ntriggers\n",
            "SetLineTo\nMatrix_Nr\nLinie\nshown\n",
        );
        v.set_var("IBIS_LinieKurs", 56.0);
        v.host.hof = Some(std::sync::Arc::new(Hof {
            termini: vec![Terminus {
                code: 211,
                texture_id: "Rathaus".into(),
                strings: vec!["RATHAUS".into()],
                ..Default::default()
            }],
            ..Default::default()
        }));
        app.player = Some(crate::spawn::test_player(v, vec![]));

        let form = DestForm {
            route: "R56".into(),
            lines: ["Rathaus".into(), String::new()],
            ..Default::default()
        };
        let msg = set(&mut app, &form, false);
        assert!(msg.contains("Rathaus"));
        let p = app.player.as_ref().unwrap();
        assert_eq!(p.vehicle.var("IBIS_LinieKurs"), Some(56.0));
        assert_eq!(p.vehicle.var("triggers"), Some(1.0));
        assert_eq!(p.vehicle.str_var("shown"), "R56");
        assert_eq!(p.vehicle.str_var("SetLineTo"), "R56");
        assert_eq!(p.vehicle.str_var("Matrix_Nr"), "R56");

        crate::game_lists::set_route_by_hand(&mut app, "SB15");
        let p = app.player.as_ref().unwrap();
        assert_eq!(p.vehicle.var("IBIS_LinieKurs"), Some(56.0));
        assert_eq!(p.vehicle.var("triggers"), Some(2.0));
        assert_eq!(p.vehicle.str_var("shown"), "SB15");
        assert_eq!(p.vehicle.str_var("SetLineTo"), "SB15");
        assert_eq!(p.vehicle.str_var("Matrix_Nr"), "SB15");

        let v2 = app.player.as_mut().unwrap();
        v2.vehicle.set_var("Matrix_ziel_animationtimer", 1.0);
        let form2 = DestForm {
            route: "CE19".into(),
            lines: ["Rathaus".into(), String::new()],
            ..Default::default()
        };
        set(&mut app, &form2, false);
        let v3 = &mut app.player.as_mut().unwrap().vehicle;
        assert_eq!(v3.str_var("Matrix_Nr"), "SB15");
        assert_eq!(v3.str_var("Linie"), "SB15");
        v3.set_var("Matrix_ziel_animationtimer", 0.0);
        v3.update(0.016);
        assert_eq!(v3.str_var("shown"), "CE19");
        assert_eq!(v3.str_var("Matrix_Nr"), "CE19");
        assert_eq!(v3.str_var("Linie"), "CE19");
        assert_eq!(v3.var("IBIS_LinieKurs"), Some(56.0));

        let sym = DestForm {
            route: "-10".into(),
            lines: ["Rathaus".into(), String::new()],
            ..Default::default()
        };
        set(&mut app, &sym, false);
        let p = app.player.as_ref().unwrap();
        assert_eq!(p.vehicle.str_var("shown"), "56");
        assert_eq!(p.vehicle.str_var("SetLineTo"), "-10");
        assert_eq!(p.vehicle.str_var("Matrix_Nr"), "-10");
        assert_eq!(p.vehicle.str_var("Linie"), "-10");
        assert_eq!(p.vehicle.var("IBIS_LinieKurs"), Some(56.0));
    }
}
