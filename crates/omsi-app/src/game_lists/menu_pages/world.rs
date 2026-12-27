//! The world window's pages: the clock, the weather, the traffic and the tools.

use super::*;

pub(in crate::game_lists) fn world_pages(app: &App) -> Vec<Page> {
    let client = app
        .net
        .lan
        .as_ref()
        .is_some_and(|l| l.role == omsi_net::Role::Client);
    let (mut time, mut weather, mut climate, mut tools) = (vec![], vec![], vec![], vec![]);
    if !client {
        time = time_rows(app);
        weather = metar_rows(app);
        // the METAR sync on: only its own rows (the weather is the report's)
        if !app.metar_locked() {
            weather.extend(sky_rows(app));
            climate = climate_rows(app);
        }
        tools.push(button(
            "Object editor",
            "Open",
            "Place and move objects in the world.",
            "editor",
        ));
    }
    let people = people_rows(app, client);
    vec![
        (
            "Time",
            sectioned_rows(
                time,
                "Clock and time speed",
                &[
                    ("clock_shift -3600", "Quick time changes"),
                    ("clock_set 21600", "Time presets"),
                    ("date", "Date"),
                    ("noop", "Date"),
                    ("clock_ontime", "Timetable"),
                    ("speed", "Time speed"),
                ],
            ),
        ),
        ("Weather", weather_rows(weather, climate)),
        (
            "Traffic and people",
            sectioned_rows(people, "Traffic", &[("pax", "Passengers")]),
        ),
        ("Tools", tools),
    ]
}

fn time_rows(app: &App) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    rows.extend(switch_row(
        app,
        "time_sync",
        "Real-time sync",
        "The game follows your device's date and time",
    ));
    if app.real_time_locked() {
        rows.push(synced_time_row(app));
        return rows;
    }
    rows.push(exact_time_row(app));
    rows.extend(slider_row(
        app,
        "hour",
        "Hour",
        "Set the hour of the day directly",
        &|v| crate::units::ClockFormat::now().time(v as f64 * 3600.0, false),
    ));
    rows.extend(slider_row(
        app,
        "minute",
        "Minute",
        "Set the minute directly",
        &|v| format!("{:02}", v as i64),
    ));
    // (forwards and back by a tap: the typed time wants Enter and the held keys Ctrl+Shift+Page Up,
    // neither of which a phone has)
    for (name, text, secs) in [
        ("Clock -1 hour", "-1 h", -3600),
        ("Clock -10 minutes", "-10 min", -600),
        ("Clock -1 minute", "-1 min", -60),
        ("Clock -1 second", "-1 s", -1),
        ("Clock +1 second", "+1 s", 1),
        ("Clock +1 minute", "+1 min", 60),
        ("Clock +10 minutes", "+10 min", 600),
        ("Clock +1 hour", "+1 h", 3600),
    ] {
        rows.push(button(
            name,
            text,
            "Move the clock.",
            &format!("clock_shift {secs}"),
        ));
    }
    for (name, secs) in [
        ("Morning", 6 * 3600),
        ("Noon", 12 * 3600),
        ("Evening", 18 * 3600),
        ("Night", 23 * 3600),
    ] {
        rows.push(button(
            name,
            &crate::units::ClockFormat::now().time(secs as f64, false),
            "Jump to this time of day.",
            &format!("clock_set {secs}"),
        ));
    }
    rows.extend(date_rows(app));
    rows.extend(on_time_row(app));
    if app.net.lan.is_none() {
        rows.extend(slider_row(
            app,
            "speed",
            "Time speed",
            "How fast the world's clock runs",
            &|v| format!("x{v}"),
        ));
    }
    rows
}

fn synced_time_row(app: &App) -> (String, String) {
    let (d, m) = app.clock.day_month();
    let text = format!(
        "{:04}-{m:02}-{d:02}  {}",
        app.clock.year,
        crate::units::ClockFormat::now().time(app.clock.time, true)
    );
    (
        row(
            "Date and time",
            'i',
            &text,
            "Synchronized with the real time",
            None,
        ),
        "noop".to_string(),
    )
}

/// The exact time, typed as hours, minutes and seconds.
fn exact_time_row(app: &App) -> (String, String) {
    match app.menus.menu_edit.as_ref() {
        Some(d) => {
            let mut c: Vec<char> = d.chars().collect();
            c.resize(6, '_');
            let typed = format!("{}{}:{}{}:{}{} (24h)", c[0], c[1], c[2], c[3], c[4], c[5]);
            (
                row(
                    "Exact time",
                    'E',
                    &typed,
                    "Press Enter to change, Esc to cancel",
                    None,
                ),
                "time_edit".to_string(),
            )
        }
        None => {
            let secs = crate::units::ClockFormat::now().time(app.clock.time, true);
            (
                row(
                    "Exact time",
                    'e',
                    &secs,
                    "Change the current time (Press Enter to change)",
                    None,
                ),
                "time_edit".to_string(),
            )
        }
    }
}

fn date_rows(app: &App) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    // the date: by a day, a week or a month, the time of day kept (the timetable's
    // day, the season and the map's chrono changes follow it as at midnight)
    let (d, m) = app.clock.day_month();
    let date = format!("{:04}-{m:02}-{d:02}", app.clock.year);
    rows.push((
        row(
            "Date",
            'd',
            &date,
            "The day the timetable, the season and the map's changes follow",
            None,
        ),
        "date".to_string(),
    ));
    for (name, text, secs) in [
        ("Date -1 month", "-1 month", app.clock.months_away(-1)),
        ("Date -1 week", "-1 week", -7.0 * 86400.0),
        ("Date -1 day", "-1 day", -86400.0),
        ("Date +1 day", "+1 day", 86400.0),
        ("Date +1 week", "+1 week", 7.0 * 86400.0),
        ("Date +1 month", "+1 month", app.clock.months_away(1)),
    ] {
        rows.push(button(
            name,
            text,
            "Move the date.",
            &format!("clock_shift {secs}"),
        ));
    }
    rows
}

/// The clock moved so that the duty driven is on time, while it is not.
fn on_time_row(app: &App) -> Option<(String, String)> {
    app.session.duty.as_ref()?;
    let d = app.player.as_ref()?.vehicle.host.tt_delay as f64;
    if d.abs() < 1.0 {
        return None;
    }
    let text = format!(
        "{}{}:{:02}",
        if d < 0.0 { "-" } else { "+" },
        (d.abs() / 60.0) as i64,
        d.abs() as i64 % 60
    );
    Some(button(
        "On time with the timetable",
        &text,
        "Move the clock so that the vehicle is on time",
        "clock_ontime",
    ))
}

fn metar_rows(app: &App) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    rows.extend(switch_row(
        app,
        "metar_sync",
        "METAR sync",
        "The weather follows the real METAR report",
    ));
    if app.net.lan.is_none() {
        rows.extend(switch_row(
            app,
            "metar_sun_sync",
            "Sync sunrise and sunset with METAR",
            "Sync sunrise and sunset with METAR",
        ));
    }
    let src = if app.settings.metar_station.is_empty() {
        format!("{} ({})", app.metar_station(), omsi_ui::tr("automatic"))
    } else {
        app.metar_station()
    };
    rows.push((
        row(
            "METAR source",
            'o',
            &src,
            "The airport used for real weather.",
            None,
        ),
        "metar_src".to_string(),
    ));
    let typed = if app.menus.menu_edit_icao {
        let mut s = app.menus.menu_edit.clone().unwrap_or_default();
        while s.len() < 4 {
            s.push('_');
        }
        format!("{s}  ({})", omsi_ui::tr("typing"))
    } else {
        app.metar_station()
    };
    rows.push((
        row(
            "ICAO",
            if app.menus.menu_edit_icao { 'E' } else { 'e' },
            &typed,
            "Enter any 4-letter ICAO station.",
            None,
        ),
        "metar_icao_edit".to_string(),
    ));
    if app.metar_locked() {
        rows.push(button(
            "METAR report",
            "Refresh now",
            "Fetch the selected station again without waiting for the next automatic update.",
            "metar_refresh",
        ));
    } else {
        rows.push(button(
            "METAR report",
            "Load once",
            "Load the selected station once without enabling continuous METAR sync.",
            "metar_once",
        ));
    }
    rows
}

/// The weather in force: its preset, the clouds, the rain and the snow.
fn sky_rows(app: &App) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    rows.push((
        row(
            "Preset",
            'o',
            &weather_shown(app),
            "A ready-made weather",
            None,
        ),
        "weather".to_string(),
    ));
    rows.push(button(
        "Custom weather",
        "Edit current",
        "Freeze the weather currently in force and edit it as a custom weather.",
        "weather_custom",
    ));
    if app.session.weather.is_some() {
        rows.push(button(
            "Save as preset",
            "Save",
            "Keeps the weather as it is now under a name, to choose again on any drive.",
            "weather_save",
        ));
    }
    // how much of the sky is covered: a slider, as the launcher's panel has it (the five
    // cloud types are the points it runs between)
    rows.extend(slider_row(
        app,
        "cloud_cover",
        "Cloud cover",
        "How much of the sky the clouds cover.",
        &|v| {
            if v <= 0.0 {
                omsi_ui::tr("Clear sky").into_owned()
            } else {
                format!("{:.0} %", v * 100.0)
            }
        },
    ));
    rows.extend(slider_row(
        app,
        "visibility",
        "Visibility",
        "How far one can see; less is fog.",
        &|v| {
            if v >= 1000.0 {
                format!("{:.1} km", v / 1000.0)
            } else {
                format!("{} m", v as i64)
            }
        },
    ));
    let kind = app
        .session
        .weather
        .as_ref()
        .map(|w| {
            (w.precip.first().copied().unwrap_or(0.0).max(0.0) as usize).min(PRECIP_KINDS.len() - 1)
        })
        .unwrap_or(0);
    rows.push((
        row(
            "Precipitation",
            'o',
            PRECIP_KINDS[kind],
            "Rain or snow.",
            None,
        ),
        "precipkind".to_string(),
    ));
    rows.extend(slider_row(
        app,
        "rain_amt",
        "Precipitation strength",
        "How hard it rains or snows.",
        &pct,
    ));
    rows.extend(slider_row(
        app,
        "wet",
        "Wet roads",
        "How wet the roads are now (they dry in the sun, wet in the rain).",
        &pct,
    ));
    rows.extend(switch_row(
        app,
        "snow_cover",
        "Snow cover",
        "Snow lying on the world and ground.",
    ));
    rows.extend(switch_row(
        app,
        "snow_road",
        "Snow on road",
        "Treat the road surface as snow-covered.",
    ));
    rows
}

fn climate_rows(app: &App) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    rows.extend(slider_row(
        app,
        "temp",
        "Temperature",
        "The air temperature.",
        &|v| format!("{} °C", v as i64),
    ));
    let dew_temp = app
        .session
        .weather
        .as_ref()
        .map(|w| w.temp.0)
        .unwrap_or(15.0);
    rows.extend(slider_row(
        app,
        "humidity",
        "Humidity",
        "Relative humidity of the air.",
        &|v| {
            format!(
                "{:.0} % | {}",
                v,
                omsi_ui::tr("dew point {t} °C").replace(
                    "{t}",
                    &format!("{:.0}", crate::weather_setup::dew_point_c(dew_temp, v))
                )
            )
        },
    ));
    rows.extend(slider_row(
        app,
        "wind_speed",
        "Wind speed",
        "How fast the wind blows; it drives the clouds.",
        &|v| format!("{} m/s", v as i64),
    ));
    rows.extend(slider_row(
        app,
        "wind_dir",
        "Wind direction",
        "The direction of the wind in degrees (0 is north).",
        &|v| format!("{}°", v as i64),
    ));
    rows
}

fn people_rows(app: &App, client: bool) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    rows.extend(slider_row(
        app,
        "traffic",
        "Traffic",
        "How many vehicles drive around the map.",
        &|v| omsi_ui::tr("{n} vehicles").replace("{n}", &(v as i64).to_string()),
    ));
    if !client && app.session.traffic.is_some() {
        rows.push(button(
            "Clear AI traffic",
            "Clear",
            "Remove the current AI cars from the road; random traffic will return automatically.",
            "traffic_clear",
        ));
        rows.push(button("Set to the time it is now", "Refresh", "Put the timetable buses out again for the time it is now, and the people waiting at the stops anew.", "refresh_now"));
    }
    rows.extend(slider_row(
        app,
        "pax",
        "Passengers",
        "How many passengers wait at the stops and ride.",
        &pct,
    ));
    rows
}
