//! Time and weather: the game's clock and weather as variables (`time`, `date`,
//! `time.speed`, `pause`, `weather.*`), set from here or from the console, and the game's
//! facts about the world.

use omsi_ui::Rect;
use omsi_ui::kit::Ui;

use super::{Ctx, LINE, buttons, heading, status, var_rows};

const TIME: [(&str, &str); 4] = [
    ("time", "Time"),
    ("date", "Date"),
    ("time.speed", "Time speed"),
    ("pause", "Paused"),
];

const WEATHER: [(&str, &str); 13] = [
    ("weather.preset", "Weather file"),
    ("weather.visibility", "Visibility (m)"),
    ("weather.clouds", "Clouds"),
    ("weather.cloud_base", "Cloud base (m)"),
    ("weather.precip", "Precipitation"),
    ("weather.precip_rate", "Rate"),
    ("weather.temp", "Temperature (C)"),
    ("weather.pressure", "Pressure (hPa)"),
    ("weather.wind", "Wind (m/s)"),
    ("weather.wind_dir", "Wind from (deg)"),
    ("weather.wetness", "Wet roads"),
    ("weather.snow", "Snow cover"),
    ("weather.snow_road", "Snow on roads"),
];

pub fn draw(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let area = Rect::new(r.x, r.y, r.w, r.h.max(LINE));
    let vars = &mut *c.vars;
    let world = &*c.world;
    let run = &mut c.run;
    ui.scroll_area("world-list", area, &mut |ui, a| {
        let a = Rect::new(a.x, a.y, a.w - 10.0, a.h);
        let mut y = a.y;
        heading(ui, a, &mut y, "Time");
        let hours = [
            "03:00", "06:00", "09:00", "12:00", "15:00", "18:00", "21:00",
        ];
        if let Some(k) = buttons(ui, "world-h", a, &mut y, &hours) {
            run.push(format!("time {}", hours[k]));
        }
        var_rows(ui, vars, &TIME, a, &mut y);
        y += 4.0;
        heading(ui, a, &mut y, "Weather");
        var_rows(ui, vars, &WEATHER, a, &mut y);
        y += 4.0;
        heading(ui, a, &mut y, "World");
        status(ui, world, "World", a, &mut y);
        y - a.y + 8.0
    });
}
