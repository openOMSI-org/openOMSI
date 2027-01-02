//! What the lines of the menu's lists do, a function a list.

use super::*;

/// The list "Back" leads to; the game menu with none.
pub(super) fn back(app: &mut App, kind: &ListKind) -> Option<ListKind> {
    // Leaving the options with edits pending asks first (a popup, not a page).
    if matches!(kind, ListKind::Options(_)) && app.menus.graphics_before.is_some() {
        open_graphics_popup(app);
        return Some(kind.clone());
    }
    match kind {
        ListKind::Tours(..) => Some(ListKind::Lines),
        ListKind::Events => Some(ListKind::Keyboard(0)),
        ListKind::Keyboard(_) => Some(ListKind::Controls),
        ListKind::Notes => {
            let pages = pages_of(app, &ListKind::Options(0))?.0;
            let has = |p: &Page| p.1.iter().any(|r| r.1 == "notes_page");
            Some(ListKind::Options(pages.iter().position(has).unwrap_or(0)))
        }
        ListKind::PlaceLivery(_) | ListKind::PlaceHof(..) | ListKind::PlacePlate(..) => {
            Some(place_quick::back(kind))
        }
        ListKind::AdminPlayers | ListKind::AdminClassic => Some(ListKind::Admin),
        ListKind::AdminPlayer(_) => Some(ListKind::AdminPlayers),
        ListKind::AdminConfirm(_, t) => Some(ListKind::AdminPlayer(*t)),
        _ => None,
    }
}

/// A line of the options or of the world window.
pub(super) fn settings_page(
    app: &mut App,
    kind: &ListKind,
    verb: &str,
    arg: &str,
    mv: Move,
) -> Option<ListKind> {
    if verb == "noop" || option_do(app, verb, arg, mv) {
        return Some(kind.clone());
    }
    // (the arrows and a click on a stepper only change values: no buttons)
    if !matches!(mv, Move::Next) {
        return Some(kind.clone());
    }
    match verb {
        "vr_nav_edit" if app.vr_active() && app.player.is_some() => {
            app.start_vr_nav_edit();
            return None;
        }
        "vr_nav_reset" if app.vr_active() && app.player.is_some() => {
            app.vr_nav_adjust("reset", 1.0);
            app.menus.list_dirty = true;
        }
        // (the preset, the clouds and the precipitation are picked from a drop-down: `App::chooser_pick`)
        "weather" | "cloudkind" | "precipkind" | "metar_src" | "sel" | "preset" | "level"
        | "autosetup" | "gfxprofile" | "reset" => {}
        "metar_icao_edit" => {
            if app.menus.menu_edit_icao {
                app.apply_icao_edit();
            } else {
                app.start_icao_edit();
            }
        }
        "ws_host_1_edit" => ws_host_edit(app, 0),
        "ws_host_2_edit" => ws_host_edit(app, 1),
        "ws_host_3_edit" => ws_host_edit(app, 2),
        "time_edit" | "clock_ontime" | "clock_set" | "clock_shift" => {
            clock_lines::clock_action(app, verb, arg)
        }
        "notes_page" => return Some(ListKind::Notes),
        "settings_view" => return Some(settings_view::choose(app, kind, arg)),
        "devtools" => {
            if open_graphics_popup(app) {
                return Some(kind.clone());
            }
            app.close_game_menu();
            app.devtools_command("open");
            return None;
        }
        "view_editor" => {
            crate::game_panels::view_editor::open(app);
            return None;
        }
        "hud_arrange" | "mirror_hud_edit" | "touch_edit" => {
            app.page_action(verb);
            return None;
        }
        "remote_panel" => {
            crate::game_panels::remote_panel::open(app);
            return None;
        }
        "overlay_panel" => {
            crate::game_panels::overlay_panel::open(app);
            return None;
        }
        "seat_reset" => {
            // (this bus's views as its .bus file has them again)
            app.settings.seat = [0.0; 3];
            app.settings.seat_pitch_deg = 0.0;
            remember_bus_seat(app);
        }
        "traffic_clear" => {
            crate::admin::clear_ai_traffic(app);
        }
        "refresh_now" => {
            crate::admin::refresh_for_the_time(app);
        }
        "optimise" => {
            app.start_optimiser(omsi_launcher_lib::optimise::chosen_target());
            return None;
        }
        "optimise_restore" => {
            app.restore_before_optimising();
            app.menus.list_dirty = true;
        }
        other => {
            app.page_action(other);
            return None;
        }
    }
    Some(kind.clone())
}

/// The host's field: typing starts, or what is typed is kept.
fn ws_host_edit(app: &mut App, n: usize) {
    if app.menus.menu_edit_ws_host == Some(n) {
        app.apply_ws_host_edit();
    } else {
        app.start_ws_host_edit(n);
    }
}

pub(super) fn vehicle_page(
    app: &mut App,
    kind: &ListKind,
    verb: &str,
    arg: &str,
    mv: Move,
) -> Option<ListKind> {
    if (verb.starts_with("tag_") || verb.starts_with("veh_")) && option_do(app, verb, arg, mv) {
        return Some(kind.clone());
    }
    if matches!(mv, Move::Next) {
        match verb {
            "bus_font_fallback" => {}
            "bus_font_refresh" => dropdown_apply(app, "bus_font_refresh"),
            "custom_number_edit" => {
                if app.menus.menu_edit_number {
                    app.apply_number_edit();
                } else {
                    app.start_number_edit();
                }
            }
            "custom_ident_edit" => {
                if app.menus.menu_edit_ident {
                    app.apply_ident_edit();
                } else {
                    app.start_ident_edit();
                }
            }
            _ => {
                app.page_action(verb);
                return None;
            }
        }
    }
    Some(kind.clone())
}

pub(super) fn keyboard_page(
    app: &mut App,
    kind: &ListKind,
    verb: &str,
    arg: &str,
    mv: Move,
) -> Option<ListKind> {
    if !matches!(mv, Move::Next | Move::Dec) {
        return Some(kind.clone());
    }
    match verb {
        "key_events" if matches!(mv, Move::Next) => Some(ListKind::Events),
        "key_reset" if matches!(mv, Move::Next) => {
            key_page::reset(app);
            Some(kind.clone())
        }
        "keybind" if matches!(mv, Move::Next) => {
            let mut p = arg.split_whitespace();
            let game = p.next() == Some("g");
            if let Some(index) = p.next().and_then(|n| n.parse::<usize>().ok()) {
                app.begin_key_capture(game, index);
            }
            Some(kind.clone())
        }
        _ => {
            shortcuts::run(app, verb, arg, mv);
            Some(kind.clone())
        }
    }
}

/// The tour chosen, from the trip and the stop picked beside it, else from the one due now.
pub(super) fn start_tour(app: &mut App, pick: Option<&(String, usize, usize)>, arg: &str) {
    if let Some((line, tour)) = arg.split_once('\u{1}') {
        let chosen = pick.filter(|p| p.0 == tour).map(|p| p.1).unwrap_or(0);
        let trip = pick
            .filter(|p| p.0 == tour)
            .map(|p| p.2)
            .unwrap_or_else(|| {
                crate::duty_book::timetable(app)
                    .map(|s| s.tour_trip_now(line, tour, app.clock.time))
                    .unwrap_or(0)
            });
        start_duty_at(app, line, tour, trip, chosen);
    }
}

pub(super) fn take_depot_file(app: &mut App, file: &str) {
    if let Some(p) = app.player.as_mut() {
        match omsi_vehicle::Hof::load(std::path::Path::new(file)) {
            Ok(h) => {
                let name = h.name.clone();
                p.vehicle.host.hof = Some(std::sync::Arc::new(h));
                p.vehicle.set_yard(&name);
                app.service_msg = Some((
                    omsi_ui::i18n::tr_fill("Depot file: {}", &[("{}", &name.trim())]),
                    3.0,
                ));
            }
            Err(e) => {
                app.service_msg = Some((
                    omsi_ui::i18n::tr_fill_words("Depot file: {e}", &[("{e}", &e.to_string())]),
                    4.0,
                ))
            }
        }
    }
}

pub(super) fn move_to_spot(app: &mut App, arg: &str) {
    let found = app.world.clone().and_then(|w| {
        let first = arg
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|&i| i < w.global.entry_points.len())?;
        // (the entry points of tiles that are not loaded come from the map index)
        w.index();
        // the first place of that name nobody stands on, in global.cfg's order: as
        // in OMSI, choosing the name again moves the bus on to the next one
        let (_, places) = spot_groups(&w.global.entry_points)
            .into_iter()
            .find(|(_, p)| p.contains(&first))?;
        let free = places
            .iter()
            .copied()
            .find(|&i| !spot_taken(app, &w, &w.global.entry_points[i]))
            .unwrap_or(first);
        w.entry_point_place(&w.global.entry_points[free])
            .map(|(pos, rot)| (pos, rot[0]))
    });
    match found {
        Some((pos, heading)) => {
            if crate::admin::request_teleport(app, pos, heading) {
                app.service_msg = Some((
                    omsi_ui::i18n::tr_fill("The bus stands at the start point", &[]),
                    3.0,
                ));
                app.service_event("teleport", app.menu_by(), None);
            }
        }
        None => app.service_msg = Some(("That start point is not in the map".into(), 3.0)),
    }
}

pub(super) fn type_route(app: &mut App) -> Option<ListKind> {
    // the first press starts typing, the next one (Enter) sets what is typed
    match app.menus.menu_edit.take() {
        Some(t) => {
            set_route_by_hand(app, &t);
            None
        }
        None => {
            app.menus.menu_edit = Some(String::new());
            crate::platform::text_input(app.window.as_deref(), true);
            Some(ListKind::RouteNumbers)
        }
    }
}

pub(super) fn show_destination(app: &mut App, arg: &str) {
    if let Some(p) = app.player.as_mut() {
        let hof = p.vehicle.host.hof.clone();
        let ti: usize = arg.trim().parse().unwrap_or(usize::MAX);
        if let Some((hof, t)) = hof.as_ref().and_then(|h| h.termini.get(ti).map(|t| (h, t))) {
            // (the line on the IBIS stays; only the destination changes)
            let line = destination_line(&p.vehicle);
            let name = t.menu_name();
            p.set_destination_by_hand(hof, &line, ti, true);
            log::info!(
                "destination display set by hand: {} {} (terminus code now {:?})",
                t.code,
                name.trim(),
                p.vehicle.var("IBIS_TerminusCode")
            );
            app.service_msg = Some((
                omsi_ui::i18n::said(
                    format!("{} {}", omsi_ui::tr("Destination:"), name.trim()),
                    format!("Destination: {}", name.trim()),
                ),
                3.0,
            ));
        }
    }
}
