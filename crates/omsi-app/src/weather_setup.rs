//! The weather of a session: its `.owt` file, the sky and clouds it makes, and how wet the streets are.

use std::io::Write;

use super::*;

// (the cloud kinds, a hand-set weather's text and the METAR airports: omsi_content::weather_choice)
pub(crate) use omsi_content::weather_choice::{
    CLOUD_KINDS, CustomWeather, cloud_kind_index, cloud_kind_nearest, cover_of, custom_weather,
    dew_point_c, metar_airports, relative_humidity,
};
use omsi_weather::climate::ClimateStats;
pub(crate) use omsi_weather::conditions::{
    DryingAir, cloud_drift_at, cloud_drift_step, initial_wetness, precip_of, road_wetness,
    snow_on_road, standing_water, street_condition,
};

/// Weather from `--weather`, else the clear-sky default.
pub(crate) fn load_weather(args: &Args) -> omsi_content::weather::Weather {
    load_weather_run(args).0
}

fn load_map_climate(args: &Args) -> (Option<ClimateStats>, Option<[f32; 366]>) {
    let (stats, cache) = (
        ClimateStats::for_map(&args.map, &args.root),
        ClimateStats::cache_for_map(&args.map, &args.root),
    );
    if let Some(ref s) = stats
        && cache.is_none()
    {
        // unwrap() cannot fail here since we know that the stats file exists
        let climate_cfg_path = ClimateStats::climate_file_path(&args.map, &args.root).unwrap();
        let climate_cfg_timestamp = std::fs::metadata(climate_cfg_path)
            .map(|md| {
                md.modified().map(|ts| {
                    ts.duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or(std::time::Duration::ZERO)
                })
            })
            .flatten()
            .unwrap_or(std::time::Duration::ZERO)
            .as_millis();
        let clock = omsi_sim::SimClock {
            year: 2001,
            day_of_year: 1,
            timegap: 1.0 / 60.0,
            ..Default::default()
        };
        let place = omsi_weather::season_phase::map_place(&args.root, &args.map);
        let cache =
            omsi_weather::weather_model::WeatherModel::mean_daily_precipitation(&clock, s, &place);
        // the path the reader looks for the cache at first (ClimateStats::cache_for_map)
        let Some(cp) = ClimateStats::cache_file_path(&args.map, &args.root) else {
            log::warn!("openomsi_climate_cache.cfg: the map path has no folder, cache not written");
            return (stats, Some(cache));
        };
        if let Err(e) = write_climate_cache(
            &cp,
            &cache,
            climate_cfg_timestamp,
            place.lat_deg,
            place.lon_deg,
        ) {
            log::warn!("openomsi_climate_cache.cfg: cannot write the cache: {e}");
        }
        (stats, Some(cache))
    } else {
        (stats, cache)
    }
}

/// Writes the precipitation cache to `cp`, through a temporary file next to it and a
/// rename: `File::create` on the target alone empties the cache already there before a
/// single byte of the new one lands, so a failure half-way (a crash, a full disk) would
/// destroy it.
fn write_climate_cache(
    cp: &Path,
    cache: &[f32; 366],
    climate_cfg_timestamp: u128,
    lat: f64,
    lon: f64,
) -> Result<(), std::io::Error> {
    let pid = std::process::id();
    let tmp = cp.with_extension(format!("cfg.{pid}.tmp"));
    let mut f = match std::fs::File::create(&tmp) {
        Ok(f) => f,
        Err(e) => {
            log::warn!(
                "writing openomsi_climate_cache.cfg: cannot create {:?}: {e}",
                cp
            );
            return Err(e);
        }
    };
    let v = omsi_weather::weather_model::WeatherModel::MODEL_VERSION;
    let mut write_content = || -> Result<(), std::io::Error> {
        writeln!(f, "[model_version]").map_err(|e| {
            log::warn!("writing openomsi_climate_cache.cfg: cannot write the header: {e}");
            let _ = std::fs::remove_file(&tmp);
            e
        })?;
        writeln!(f, "{}", v).map_err(|e| {
            log::warn!("writing openomsi_climate_cache.cfg: cannot write the version {v}: {e}");
            e
        })?;
        writeln!(f, "[map_location]").map_err(|e| {
            log::warn!("writing openomsi_climate_cache.cfg: cannot write the header: {e}");
            e
        })?;
        writeln!(f, "{}", lat as f32).map_err(|e| {
            log::warn!(
                "writing openomsi_climate_cache.cfg: cannot write the latitude {}: {e}",
                lat as f32
            );
            e
        })?;
        writeln!(f, "{}", lon as f32).map_err(|e| {
            log::warn!(
                "writing openomsi_climate_cache.cfg: cannot write the longitude {}: {e}",
                lon as f32
            );
            e
        })?;
        writeln!(f, "[climate_cfg_timestamp]").map_err(|e| {
            log::warn!("writing openomsi_climate_cache.cfg: cannot write the header: {e}");
            e
        })?;
        writeln!(f, "{}\n", climate_cfg_timestamp).map_err(|e| {
            log::warn!(
                "writing openomsi_climate_cache.cfg: cannot write the timestamp {climate_cfg_timestamp}: {e}"
            );
            e
        })?;
        writeln!(f, "[daily_precip]").map_err(|e| {
            log::warn!("writing openomsi_climate_cache.cfg: cannot write the header: {e}");
            e
        })?;
        for &c in cache {
            writeln!(f, "{}", c).map_err(|e| {
                log::warn!("writing openomsi_climate_cache.cfg: cannot write the value {c}: {e}");
                e
            })?;
        }
        Ok(())
    };
    if let Err(e) = write_content() {
        log::warn!("openomsi_climate_cache.cfg: write error occurred, removing the temp file");
        drop(f);
        let _ = std::fs::remove_file(&tmp);
        Err(e)
    } else {
        let flushed = f.flush().map_err(|e| {
            log::warn!("writing openomsi_climate_cache.cfg: cannot flush: {e}");
            e
        });
        drop(f);
        if flushed.is_ok() {
            // the cache in place only once it is whole
            if let Err(e) = std::fs::rename(&tmp, cp) {
                log::warn!(
                    "writing openomsi_climate_cache.cfg: cannot move {:?} to {:?}: {e}",
                    tmp,
                    cp
                );
                let _ = std::fs::remove_file(&tmp);
                Err(e)
            } else {
                Ok(())
            }
        } else {
            let _ = std::fs::remove_file(&tmp);
            flushed
        }
    }
}

/// [`load_weather`], and the physical model's run when the weather is the model's, for the
/// session to keep in its `SkyState` and carry on with its clock.
pub(crate) fn load_weather_run(
    args: &Args,
) -> (
    omsi_content::weather::Weather,
    Option<crate::weather_model::ModelRun>,
) {
    if crate::weather_tomorrow::selected(args.weather.as_deref()) {
        let w = CustomWeather::default().to_weather();
        omsi_sim::host::set_ambient_weather(w.temp.0, w.temp.1);
        publish_page_weather(&w);
        return (w, None);
    }
    // no weather chosen, or `natural`: the physical model (weather_model.rs)
    if crate::weather_model::is_natural(args.weather.as_deref()) {
        let (climate_stats, climate_cache) = load_map_climate(args);
        let seed = match args.weather_seed.as_deref() {
            None => 0,
            Some(raw) => match omsi_weather::weather_model::parse_seed(raw) {
                Some(s) => s,
                None => {
                    log::warn!("invalid --weather-seed {raw:?}; using default seed 0");
                    0
                }
            },
        };
        let (run, w) = crate::weather_model::ModelRun::start_with_seed(
            &crate::situation::start_clock(args),
            &climate_stats,
            &climate_cache,
            seed,
        );
        omsi_sim::host::set_ambient_weather(w.temp.0, w.temp.1);
        crate::weather_setup::publish_page_weather(&w);
        return (w, Some(run));
    }
    (load_chosen_weather(args), None)
}

/// Nothing falls, no road is wet and no snow lies.
pub(crate) fn is_dry(w: &omsi_content::weather::Weather, wetness: f32) -> bool {
    precip_of(w).1 <= 0.0 && wetness <= 0.0 && initial_wetness(w) <= 0.0 && w.snow_cover() <= 0.0
}

/// Whether the drive is known to begin in dry weather, before it is loaded.
pub(crate) fn starts_dry(args: &Args) -> bool {
    let chosen = args.weather.as_deref();
    let unknown = crate::weather_tomorrow::selected(chosen)
        || crate::weather_cycle::is_cycle(chosen)
        || chosen.is_some_and(|w| w.to_ascii_lowercase().starts_with("metar:"));
    if unknown {
        return false;
    }
    // (the model's weather depends on the map's place, which `World::open` sets too late for it)
    if let Some(dir) = omsi_cfg::resolve_path(&args.root, &args.map).parent() {
        omsi_sim::daylight::set_place(omsi_scene::sun_place(dir));
    }
    is_dry(&load_weather_run(args).0, 0.0)
}

/// A chosen weather: a hand-set one, a METAR report, an `.owt` file.
fn load_chosen_weather(args: &Args) -> omsi_content::weather::Weather {
    let rel = args
        .weather
        .clone()
        .filter(|w| !crate::weather_cycle::is_cycle(Some(w)))
        .unwrap_or_else(|| "Weather/#CAVOK.owt".into());
    if let Some(w) = CustomWeather::parse(&rel).map(|c| c.to_weather()) {
        log::info!(
            "weather custom: fog range {} m, precip {:?}, temp {:?}",
            w.fog.0,
            w.precip,
            w.temp
        );
        omsi_sim::host::set_ambient_weather(w.temp.0, w.temp.1);
        crate::weather_setup::publish_page_weather(&w);
        return w;
    }
    // OMSI 2's current weather: `metar:<ICAO>` fetches the airport's report
    let loaded = if rel.starts_with(REPORT) {
        // a report the host or server tells (see `report_wire`): its values, no download
        Ok(from_report(&rel).unwrap_or_else(|| omsi_content::weather::from_metar("", "CAVOK")))
    } else {
        match rel
            .strip_prefix("metar:")
            .or_else(|| rel.strip_prefix("METAR:"))
        {
            Some(icao) => Ok(fetch_metar(icao.trim())),
            None => omsi_content::weather::Weather::load(&omsi_cfg::resolve_path(&args.root, &rel)),
        }
    };
    match loaded {
        Ok(w) => {
            log::info!(
                "weather {}: fog range {} m, precip {:?}, temp {:?}",
                w.name,
                w.fog.0,
                w.precip,
                w.temp
            );
            let mut w = w;
            // No weather chosen: the clear default (#CAVOK, no cloud at all) gets a few fair-
            // weather cumulus clouds, as long as clouds are wanted - a sky without a single
            // cloud was the first thing that looked wrong.
            if args.weather.is_none()
                && args.session_settings.clouds
                && w.clouds.0.trim().starts_with("-1")
            {
                w.clouds = ("Cumulus 1".into(), 100.0);
                w.decorative_clouds = true;
            }
            // the vehicles' {init} reads the temperature
            omsi_sim::host::set_ambient_weather(w.temp.0, w.temp.1);
            crate::weather_setup::publish_page_weather(&w);
            w
        }
        Err(e) => {
            log::warn!("weather {rel}: {e}");
            omsi_content::weather::Weather {
                fog: (50000.0, 1.0),
                ..Default::default()
            }
        }
    }
}

/// Sky gradient textures from envir.cfg uploaded into the scene.
pub(crate) fn setup_sky(
    args: &Args,
    renderer: &Renderer,
    scene: &mut Scene,
    envir: Option<&omsi_content::Envir>,
    weather: Option<&omsi_content::weather::Weather>,
    sky_clouds: &mut SkyClouds,
) {
    const STOCK: [&str; 3] = [
        "Texture\\himmel01.bmp",
        "Texture\\himmel04.bmp",
        "Texture\\himmel05.bmp",
    ];
    let names = envir
        .map(|e| e.sky_textures.clone())
        .unwrap_or_else(|| STOCK.map(String::from));
    let mut ids = Vec::new();
    for (n, stock) in names.iter().zip(STOCK) {
        let p = omsi_cfg::resolve_path(&args.root, n);
        // a sky pack's picture that cannot be read leaves the stock one in its place: giving
        // up here took the clouds with it, whatever the weather (#749)
        let img = omsi_texture::decode_file(&p).or_else(|e| {
            log::warn!("sky texture {}: {e}", p.display());
            omsi_texture::decode_file(&omsi_cfg::resolve_path(&args.root, stock))
        });
        match img {
            Ok(img) => ids.push(renderer.add_texture(scene, &img, false)),
            Err(e) => {
                log::warn!("sky texture {stock}: {e}");
                return;
            }
        }
    }
    // the weather's cloud type (Weather/clouds.cfg: Cumulus 1..3, Overcast 1) with its own
    // texture, whose alpha is the clouds' shape; `Texture\clouds.tga` when there is none
    let kind = weather
        .map(|w| w.clouds.0.trim().to_string())
        .unwrap_or_default();
    let typed = cloud_texture(&args.root, &kind);
    let cover = typed.or_else(|| {
        omsi_texture::decode_file(&omsi_cfg::resolve_path(&args.root, "Texture\\clouds.tga")).ok()
    });
    let t = std::time::Instant::now();
    let field = cloud_field(cover.as_ref());
    log::debug!(
        "cloud field made in {:.0} ms",
        t.elapsed().as_secs_f64() * 1000.0
    );
    let clouds = Some(renderer.add_texture_data(scene, &cloud_field_levels(field)));
    // the classic sky draws the cloud type's texture itself, its alpha the cover (the
    // renderer's mip chain weighs the colour by it, as for any cut-out texture)
    let ty = cloud_type(&args.root, &kind);
    let vanilla = ty.as_ref().and_then(|t| {
        omsi_texture::decode_file(&omsi_cfg::resolve_path(
            &omsi_cfg::resolve_path(&args.root, "Texture"),
            &t.texture,
        ))
        .map_err(|e| log::warn!("cloud texture {}: {e}", t.texture))
        .ok()
    });
    *sky_clouds = ty.filter(|_| vanilla.is_some()).map(|t| (kind.clone(), t));
    let vanilla = vanilla.map(|img| renderer.add_texture(scene, &img, true));
    let sun = omsi_texture::decode_file(&omsi_cfg::resolve_path(&args.root, "Texture\\sonne.bmp"))
        .map_err(|e| log::warn!("sun texture: {e}"))
        .ok()
        .map(|img| renderer.add_texture(scene, &img, false));
    renderer.set_sky_textures_vanilla(scene, [ids[0], ids[1], ids[2]], clouds, vanilla, sun);
}

// (a `[cloudtype]` of Weather/clouds.cfg: omsi_weather::conditions)
pub(crate) use omsi_weather::conditions::{CloudType, cloud_type};

/// The cloud type the sky was last set up with (its name and entry): the classic sky's
/// cloud layer is drawn by it while the weather names it.
pub(crate) type SkyClouds = Option<(String, CloudType)>;

pub(crate) mod metar_sun;

/// What a scene's sky is drawn from besides the weather itself, kept by whoever owns the
/// scene (the window's session, the offscreen run, the showroom's look) and handed to
/// `weather_lighting`: the cloud type `setup_sky` set its textures up with, and the
/// physical weather model when the weather is the model's (`load_weather_run`).
#[derive(Default)]
pub(crate) struct SkyState {
    pub(crate) metar_sun: metar_sun::MetarSun,
    pub(crate) clouds: SkyClouds,
    pub(crate) model: Option<crate::weather_model::ModelRun>,
    /// The graphics' kind and whether clouds are wanted (see `startup::SessionSettings`).
    pub(crate) look: crate::startup::SessionSettings,
}

/// Edge of the cloud field texture (texels); it tiles.
const FIELD: usize = 512;

/// The texture both sky shaders draw their clouds from, seamless in both directions:
/// R the weather's own cloud picture (Weather/clouds.cfg) - where its clouds are, the sky
/// has more; G the shape of the cumulus, fractal noise bent by more noise, equalised so
/// that a threshold of 1 - f covers exactly the fraction f of the sky; B billows for the
/// cauliflower edges; A how tall each cloud grows. Stored in sRGB bytes so that the
/// shader reads the values back as they were made.
pub(crate) fn cloud_field(cover: Option<&omsi_texture::Image>) -> omsi_texture::Image {
    let n = FIELD;
    let lattice = |x: i64, y: i64, period: i64, seed: u32| -> f32 {
        let (x, y) = (x.rem_euclid(period) as u32, y.rem_euclid(period) as u32);
        let mut h = x.wrapping_mul(0x8da6_b343)
            ^ y.wrapping_mul(0xd816_3841)
            ^ seed.wrapping_mul(0xcb1a_b31f);
        h ^= h >> 13;
        h = h.wrapping_mul(0x5bd1_e995);
        h ^= h >> 15;
        (h & 0xffff) as f32 / 65535.0
    };
    // value noise with `period` cells across the tile, at a point of the tile (0..1)
    let noise = |u: f32, v: f32, period: i64, seed: u32| -> f32 {
        let (x, y) = (u * period as f32, v * period as f32);
        let (ix, iy) = (x.floor() as i64, y.floor() as i64);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
        let a = lattice(ix, iy, period, seed)
            + (lattice(ix + 1, iy, period, seed) - lattice(ix, iy, period, seed)) * sx;
        let b = lattice(ix, iy + 1, period, seed)
            + (lattice(ix + 1, iy + 1, period, seed) - lattice(ix, iy + 1, period, seed)) * sx;
        a + (b - a) * sy
    };
    let fbm = |u: f32, v: f32, period: i64, octaves: u32, seed: u32| -> f32 {
        let (mut sum, mut amp, mut norm, mut p) = (0.0, 0.5, 0.0, period);
        for o in 0..octaves {
            sum += amp * noise(u, v, p, seed + o * 101);
            norm += amp;
            amp *= 0.5;
            p *= 2;
        }
        sum / norm
    };
    let mut shape = vec![0f32; n * n];
    let mut billow = vec![0f32; n * n];
    let mut tall = vec![0f32; n * n];
    // (rows in parallel: 512 x 512 texels of a few octaves each)
    use rayon::prelude::*;
    shape
        .par_chunks_mut(n)
        .zip(billow.par_chunks_mut(n))
        .zip(tall.par_chunks_mut(n))
        .enumerate()
        .for_each(|(y, ((s_row, b_row), t_row))| {
            let v = y as f32 / n as f32;
            for x in 0..n {
                let u = x as f32 / n as f32;
                // bend the cumulus field with a coarser one, so that clouds are not blobs on a grid
                let wu = fbm(u, v, 4, 3, 11) - 0.5;
                let wv = fbm(u, v, 4, 3, 23) - 0.5;
                s_row[x] = fbm(u + wu * 0.12, v + wv * 0.12, 6, 5, 37);
                let mut b = 0.0;
                let mut amp = 0.5;
                let mut p = 24;
                for o in 0..3 {
                    b += amp * (1.0 - (noise(u, v, p, 53 + o) * 2.0 - 1.0).abs());
                    amp *= 0.5;
                    p *= 2;
                }
                b_row[x] = b / 0.875;
                t_row[x] = fbm(u, v, 3, 2, 71);
            }
        });
    // equalise the shape: its rank, so that a threshold is a fraction of the sky
    let mut order: Vec<u32> = (0..(n * n) as u32).collect();
    order.par_sort_unstable_by(|a, b| shape[*a as usize].total_cmp(&shape[*b as usize]));
    let mut equal = vec![0f32; n * n];
    for (rank, &i) in order.iter().enumerate() {
        equal[i as usize] = rank as f32 / (n * n - 1) as f32;
    }
    let stretch = |v: &mut Vec<f32>| {
        let (lo, hi) = v
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        for x in v.iter_mut() {
            *x = (*x - lo) / (hi - lo).max(1e-6);
        }
    };
    stretch(&mut billow);
    stretch(&mut tall);
    let to_srgb = |x: f32| -> u8 {
        let x = x.clamp(0.0, 1.0);
        let s = if x <= 0.003_130_8 {
            x * 12.92
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0 + 0.5) as u8
    };
    // the weather's picture, sampled bilinearly (it tiles as well), its brightness the cover
    let weather = |u: f32, v: f32| -> f32 {
        let Some(img) = cover else { return 0.5 };
        let (w, h) = (img.width as i64, img.height as i64);
        let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
        let (ix, iy) = (x.floor() as i64, y.floor() as i64);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let px = |xx: i64, yy: i64| {
            let i = ((yy.rem_euclid(h) * w + xx.rem_euclid(w)) * 4) as usize;
            (img.rgba[i] as f32 + img.rgba[i + 1] as f32 + img.rgba[i + 2] as f32) / (3.0 * 255.0)
        };
        let a = px(ix, iy) + (px(ix + 1, iy) - px(ix, iy)) * fx;
        let b = px(ix, iy + 1) + (px(ix + 1, iy + 1) - px(ix, iy + 1)) * fx;
        a + (b - a) * fy
    };
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let i = y * n + x;
            let o = i * 4;
            rgba[o] = to_srgb(weather(x as f32 / n as f32, y as f32 / n as f32));
            rgba[o + 1] = to_srgb(equal[i]);
            rgba[o + 2] = to_srgb(billow[i]);
            // (alpha is not sRGB-coded)
            rgba[o + 3] = (tall[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }
    omsi_texture::Image {
        width: n as u32,
        height: n as u32,
        rgba,
        has_alpha: true,
    }
}

/// The cloud field with its mip chain, each level the plain mean of four texels of the one
/// above. The renderer's own chain (`add_texture`) weighs a texel's colour by its alpha, which
/// keeps the colour of a transparent texel out of a leaf's silhouette - but the field's
/// alpha is how tall the cloud grows, not a coverage: weighed by it, the cumulus shape (G)
/// of a smaller level was the shape of its tall clouds alone, so the clouds changed their
/// outline from one level to the next, and a cloud on a low patch vanished where the sky
/// went over to the next level - a visible line across it. The colour channels hold linear
/// values in sRGB bytes (see `cloud_field`), so they are averaged decoded, as the GPU reads them.
pub(crate) fn cloud_field_levels(field: omsi_texture::Image) -> omsi_texture::TextureData {
    let decode = |b: u8| -> f32 {
        let s = b as f32 / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let encode = |x: f32| -> u8 {
        let x = x.clamp(0.0, 1.0);
        let s = if x <= 0.003_130_8 {
            x * 12.92
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0 + 0.5) as u8
    };
    let (w, h) = (field.width as usize, field.height as usize);
    let mut levels = vec![field.rgba];
    let (mut lw, mut lh) = (w, h);
    while lw > 1 || lh > 1 {
        let (nw, nh) = ((lw / 2).max(1), (lh / 2).max(1));
        let prev = levels.last().expect("level");
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                // (the field tiles: a texel past an odd edge wraps round)
                let px = [(2 * x) % lw, (2 * x + 1) % lw];
                let py = [(2 * y) % lh, (2 * y + 1) % lh];
                let texels = [
                    (px[0], py[0]),
                    (px[1], py[0]),
                    (px[0], py[1]),
                    (px[1], py[1]),
                ];
                for c in 0..4 {
                    let sum: f32 = texels
                        .iter()
                        .map(|&(tx, ty)| {
                            let v = prev[(ty * lw + tx) * 4 + c];
                            if c < 3 { decode(v) } else { v as f32 / 255.0 }
                        })
                        .sum();
                    let mean = sum / 4.0;
                    next[(y * nw + x) * 4 + c] = if c < 3 {
                        encode(mean)
                    } else {
                        (mean * 255.0 + 0.5) as u8
                    };
                }
            }
        }
        levels.push(next);
        lw = nw;
        lh = nh;
    }
    omsi_texture::TextureData {
        width: w as u32,
        height: h as u32,
        format: omsi_texture::PixelFormat::Rgba8,
        levels,
        has_alpha: true,
        gpu_mips: false,
    }
}

/// The texture of a cloud type named in `Weather/clouds.cfg` (`[cloudtype]` name, texture,
/// size in metres, sct/ovc), as the sky shaders read it: the cover in the colour channels.
/// A scattered type's texture is white with the clouds in its alpha; an overcast one is a
/// picture of the cloud deck, its brightness is the cover.
fn cloud_texture(root: &Path, kind: &str) -> Option<omsi_texture::Image> {
    let file = cloud_type(root, kind)?.texture;
    let mut img = omsi_texture::decode_file(&omsi_cfg::resolve_path(
        &omsi_cfg::resolve_path(&root, "Texture"),
        &file,
    ))
    .ok()?;
    if img.has_alpha {
        for px in img.rgba.chunks_mut(4) {
            let a = px[3];
            px[0] = a;
            px[1] = a;
            px[2] = a;
            px[3] = 255;
        }
        img.has_alpha = false;
    }
    log::info!("clouds: {kind} ({file})");
    Some(img)
}

/// Cloud cover of a weather file: `[clouds] type density`, type -1 = clear, density up to
/// ~300 (Cumulus 3) - mapped to 0..1; the cover drifts with the wind.
pub(crate) fn clouds_of(
    w: &omsi_content::weather::Weather,
    drift: [f64; 4],
    clouds: bool,
) -> (f32, [f32; 2]) {
    if !clouds {
        return (0.0, [0.0; 2]);
    }
    // the cover decides, not the name (`cover_of`: a hand-set weather's own, else its type's)
    (cover_of(w), [drift[0] as f32, drift[1] as f32])
}

/// The classic sky's weather (see `omsi_render::VanillaSky`).
pub(crate) fn vanilla_sky(
    w: &omsi_content::weather::Weather,
    drift: [f64; 4],
    sky_clouds: &SkyClouds,
    clouds: bool,
) -> omsi_render::VanillaSky {
    // the visibility Omsi.exe fogs with (0x753120): the fog range, shortened by rain to
    // 100000 m / its intensity and by snow to 20000 m / its intensity
    let range = w.fog.0.max(1.0);
    let intensity = w.precip.get(1).copied().unwrap_or(0.0).max(1.0);
    let visibility = match w.precip.first().copied().unwrap_or(0.0) as i32 {
        1 => range.min(100_000.0 / intensity),
        2 => range.min(20_000.0 / intensity),
        _ => range,
    };
    let kind = w.clouds.0.trim();
    let ty = sky_clouds
        .as_ref()
        .filter(|(k, _)| k.eq_ignore_ascii_case(kind) && clouds)
        .map(|(_, t)| t.clone());
    omsi_render::VanillaSky {
        cloud_height: w.clouds.1,
        fog_range: w.fog.0,
        visibility,
        cloud_size: ty.as_ref().map_or(0.0, |t| t.size),
        overcast: ty.as_ref().is_some_and(|t| t.overcast),
        cloud_offset: [drift[2] as f32, drift[3] as f32],
    }
}

pub(crate) fn model_overcast(deck: f32) -> f32 {
    let deck = deck.clamp(0.0, 1.0);
    let t = ((deck - 0.15) / 0.70).clamp(0.0, 1.0);
    deck * t * t * (3.0 - 2.0 * t)
}

/// The renderer's lighting for this weather at this moment: the daylight, then what the
/// cloud cover, the rain and the snow make of it.
pub(crate) fn weather_lighting(
    daylight: &omsi_sim::Daylight,
    w: &omsi_content::weather::Weather,
    cloud_drift: [f64; 4],
    wetness: f32,
    snow_cover: f32,
    shadows: bool,
    brightness: f32,
    sky: &SkyState,
) -> omsi_render::Lighting {
    let mut lighting = lights::lighting_from(daylight, w.fog.0);
    // (where the device draws the ordinary sky after all, the ordinary light goes with it)
    lighting.plain = sky.look.enhanced_sky && omsi_render::enhanced_possible();
    lighting.enhanced = sky.look.enhanced || lighting.plain;
    lighting.classic = sky.look.classic;
    let (density, offset) = clouds_of(w, cloud_drift, sky.look.clouds);
    lighting.cloud_density = density;
    lighting.cloud_offset = offset;
    lighting.vanilla_sky = vanilla_sky(w, cloud_drift, &sky.clouds, sky.look.clouds);
    let model_sky = sky.model.as_ref().map(|m| m.sky());
    let (kind, rate) = precip_of(w);
    // (the weather's own snow cover, or what the snowfalls have laid so far)
    let snow = w.snow_cover().max(snow_cover);
    lights::apply_weather(&mut lighting, density, kind, rate, snow);
    // (the roads are kept clear unless the weather says the snow lies on them: the traffic
    // and the gritters keep them black while the roofs and the verges turn white)
    lighting.roads_clear = 1.0 - (w.road_snow_cover() / snow.max(0.01)).min(1.0);
    // a thunderstorm: towering clouds over a warm shower (thunder in a snowfall is a rarity
    // not worth making up); the physical model says how active it is itself, below
    {
        let c = w.clouds.0.to_ascii_lowercase();
        let thundery = (c.contains("cumulus 3")
            || c.contains("cumulonimbus")
            || c.contains("gewitter")
            || c.contains("thunder"))
            && kind == 1
            && rate > 0.45
            && w.temp.0 > 8.0;
        lighting.storm = if let Some(s) = w.storm {
            s // the storm the weather names (a METAR's TS), trusted as it is
        } else if thundery {
            ((rate - 0.25) * 1.3).clamp(0.3, 1.0)
        } else {
            0.0
        };
    }
    // Brightness is a graphics preference now, the same on every map and in every weather
    // (#2052). An old `br=` in a custom-weather string is still read and written for file
    // compatibility, but it no longer decides how the world is lit.
    let k = brightness.clamp(0.0, 2.0);
    lighting.brightness = k;
    // Enhanced applies brightness after metering, so auto exposure cannot undo it.
    if !lighting.enhanced {
        lighting.sun_intensity *= k;
        lighting.secondary *= k;
        lighting.ambient *= k;
        lighting.sky_color *= k;
        lighting.fog_color *= k;
    }
    lighting.wetness = wetness;
    lighting.air_temp = w.temp.0;
    // [wind]: the air the snowfall, the smoke, the fog and the trees move with, blowing
    // from its direction as Omsi.exe's (0x753428)
    lighting.wind = crate::rain::weather_wind(w);
    omsi_sim::particles::set_wind(lighting.wind);
    // Omsi.exe hides the sun under an 'ovc' cloud type (the Overcast ones in clouds.cfg) and
    // draws no sun shadows below 350 m visibility
    let overcast = w
        .clouds
        .0
        .trim()
        .to_ascii_lowercase()
        .starts_with("overcast");
    lighting.shadows = shadows && !overcast && w.fog.0 > 350.0;
    // (a street lamp casts its shadow in any weather)
    lighting.lamp_shadows = shadows;
    // the physical model: how much of which cloud there is and what the air holds, which
    // the enhanced atmosphere turns into light (the `.owt` values above stay for the rest)
    if let Some(m) = model_sky.filter(|_| lighting.enhanced) {
        let closed = ((m.deck - 0.85) / 0.15).clamp(0.0, 1.0);
        if sky.look.clouds {
            lighting.cloud_density = m.cumulus.max(m.deck * 0.95);
        }
        lighting.overcast = model_overcast(m.deck);
        lighting.sun_intensity = 1.0 - closed;
        lighting.veil = m.veil;
        lighting.air = Some([m.haze, m.angstrom, m.aerosol_height]);
        lighting.cloud_layer = Some([m.cu_base, m.cu_top]);
        lighting.alto = m.alto;
        lighting.deck_tau = Some(m.deck_tau);
        lighting.storm = m.storm;
        lighting.shadows = shadows && closed < 0.5 && w.fog.0 > 350.0;
    }
    lighting
}

/// Tell the htmltexture pages the weather (`omsi.weather`), with the temperature the
/// vehicles get.
pub(crate) fn publish_page_weather(w: &omsi_content::weather::Weather) {
    let (kind, rate) = precip_of(w);
    omsi_sim::vehicle_api::set_page_weather(omsi_sim::vehicle_api::PageWeather {
        temperature: w.temp.0,
        abs_humidity: w.temp.1,
        visibility: w.fog.0,
        clouds: w.clouds.0.clone(),
        precip: (kind as f32, rate * 255.0),
    });
}

/// The sound sets hear a frozen snowy road as a dry one (`soundset::set_snowy_road`).
pub(crate) fn tell_sounds_of_snow(w: Option<&omsi_content::weather::Weather>) {
    let snowy = w.filter(|w| snow_on_road(w)).map(|w| w.temp.0);
    omsi_audio::soundset::set_snowy_road(snowy);
}

pub(crate) fn apply_weather(
    v: &mut omsi_sim::VehicleInstance,
    w: &omsi_content::weather::Weather,
    wetness: f32,
) {
    let (kind, rate) = precip_of(w);
    v.host.precip_type = kind as f32;
    // (the strength whatever falls, as Omsi.exe's `PrecipRate`)
    v.host.precip_rate = omsi_weather::conditions::precip_strength(w);
    v.host.wind = crate::rain::weather_wind(w);
    v.host.street_cond = street_condition(w, wetness);
    v.host.snow_on_road = snow_on_road(w);
    v.host.standing_water = standing_water(wetness);
    v.set_var("PrecipType", kind as f32);
    v.set_var("PrecipRate", rate);
    v.host.temperature = w.temp.0;
    v.host.abs_humidity = w.temp.1;
    omsi_sim::host::set_ambient_weather(w.temp.0, w.temp.1);
    crate::weather_setup::publish_page_weather(&w);
}

/// `OMSI_DEBUG_SOUND[=seconds]`: how often the mixer says what every sound entry of the
/// player's bus is doing, and what the environment sounds play (5 s by default).
pub(crate) fn debug_sound_every() -> Option<f32> {
    static EVERY: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *EVERY.get_or_init(|| {
        omsi_cfg::flags::OMSI_DEBUG_SOUND
            .var()
            .map(|v| v.parse::<f32>().ok().filter(|s| *s > 0.0).unwrap_or(5.0))
    })
}

/// The weather of an airport's METAR report (aviationweather.gov), or a clear day when it
/// cannot be had (no network, an unknown station).
pub(crate) fn fetch_metar(icao: &str) -> omsi_content::weather::Weather {
    match try_metar(icao) {
        Some(w) => w,
        None => {
            log::warn!(
                "current weather at {icao}: no METAR report could be had; a clear day instead"
            );
            omsi_content::weather::from_metar(icao, "CAVOK")
        }
    }
}

/// The weather of an airport's METAR report, None when it cannot be had.
pub(crate) fn try_metar(icao: &str) -> Option<omsi_content::weather::Weather> {
    // (Tegel, OMSI's Berlin default, closed in 2020: Berlin's airport now reports)
    let icao = match icao.to_ascii_uppercase().as_str() {
        "EDDT" | "EDDI" | "" => "EDDB".to_string(),
        other => other.to_string(),
    };
    let url = format!("https://aviationweather.gov/api/data/metar?ids={icao}&format=raw");
    let text = ureq::get(&url)
        .timeout(std::time::Duration::from_secs(6))
        .call()
        .ok()
        .and_then(|r| r.into_string().ok())
        .map(|t| t.lines().next().unwrap_or("").trim().to_string())
        .filter(|t| !t.is_empty());
    let t = text?;
    log::info!("current weather at {icao}: {t}");
    let mut w = omsi_content::weather::from_metar(&icao, &t);
    w.path = std::path::PathBuf::from(format!("metar:{icao}"));
    Some(w)
}

/// The start of a weather text that carries a METAR report's values (not a file, not a
/// download): what a host or server with the METAR sync tells the players, who make the
/// weather from it themselves and need no sync of their own.
pub(crate) const REPORT: &str = "metar-report:";

/// `w` (made from a METAR report) as the text the session tells the players: the station and
/// the report up to its forecast, which `from_metar` does not read either.
pub(crate) fn report_wire(w: &omsi_content::weather::Weather) -> Option<String> {
    let path = w.path.to_string_lossy();
    let icao = path.strip_prefix("metar:")?;
    let mut raw: Vec<&str> = Vec::new();
    for t in w.description.split_whitespace() {
        if matches!(
            t.trim_end_matches('='),
            "TEMPO" | "BECMG" | "NOSIG" | "RMK" | "PROB30" | "PROB40"
        ) {
            break;
        }
        raw.push(t);
    }
    let raw = raw.join(" ");
    if icao.is_empty() || raw.is_empty() {
        return None;
    }
    // (the network's weather field holds 260 characters)
    Some(format!("{REPORT}{icao} {raw}").chars().take(250).collect())
}

/// The weather of a text made by `report_wire`.
pub(crate) fn from_report(s: &str) -> Option<omsi_content::weather::Weather> {
    let (icao, raw) = s.trim().strip_prefix(REPORT)?.split_once(' ')?;
    if !(3..=5).contains(&icao.len()) || !icao.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let mut w = omsi_content::weather::from_metar(icao, raw);
    w.path = std::path::PathBuf::from(format!("metar:{icao}"));
    Some(w)
}

#[cfg(test)]
#[path = "weather_setup_tests.rs"]
mod tests;
