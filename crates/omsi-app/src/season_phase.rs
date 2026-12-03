//! The season and its phase in the game: `--season` setting the session's date and the
//! launcher's choice read as the game reads it. The season itself is
//! `omsi_weather::season_phase`.

use super::*;
pub(crate) use omsi_weather::season_phase::*;

/// A season chosen with `--season` (and its phase) sets the session's date: the year and
/// the time of day stay the player's (see [`phase_date`]); a saved situation keeps its own
/// date. The season is written back as [`SeasonChoice::word`] (what LAN players are told).
pub fn apply_season_date(args: &mut Args) {
    let Some(choice) = args.season.as_deref().and_then(SeasonChoice::parse) else {
        return;
    };
    args.season = Some(choice.word());
    if args.situation.is_some() {
        return;
    }
    let lat = map_lat_deg(&args.root, &args.map);
    let c = start_clock(args);
    let code = c.date_code();
    let now = (code / 10000, (code / 100 % 100) as u32, (code % 100) as u32);
    let (y, m, d) = phase_date(choice, now, lat);
    if (y, m, d) != now {
        args.date = Some(format!("{y:04}-{m:02}-{d:02}"));
        args.day_of_year = None;
    }
    log::info!(
        "season {}: date {y:04}-{m:02}-{d:02} ({} hemisphere, latitude {lat:.1}), texture season kind {}, plants mixed {:?}",
        choice.word(),
        if lat < 0.0 { "southern" } else { "northern" },
        choice.kind(),
        choice.mix().map(|m| (m.from, m.to, m.share))
    );
}

/// The plants' mix of looks for this session: a chosen season's phase, or, by date with
/// `OMSI_VARIABLE_SEASONS`, the map's season dates spread over the days around them.
/// Without either, OMSI's one look for the whole map stands.
pub fn mix_on(
    args: &Args,
    global: &omsi_map::GlobalCfg,
    day_of_year: i32,
    year: i32,
) -> Option<omsi_texture::SeasonMix> {
    if let Some(choice) = args.season.as_deref().and_then(SeasonChoice::parse) {
        return choice.mix();
    }
    if omsi_cfg::flags::OMSI_VARIABLE_SEASONS.is_set() {
        return omsi_weather::variable_seasons::mix_on(&global.seasons, day_of_year, year);
    }
    None
}
