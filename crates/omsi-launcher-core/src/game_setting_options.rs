const START_TILES: [(&str, &str); 5] = [
    ("0", "Off"),
    ("49", "49 tiles (1200 m)"),
    ("81", "81 tiles (1500 m)"),
    ("169", "169 tiles (2000 m)"),
    ("225", "225 tiles (2500 m)"),
];

const PARKING_AID: [(&str, &str); 4] = [
    ("off", "Off"),
    ("sensors", "Sensors behind"),
    ("camera", "Sensors and camera behind"),
    ("both", "Behind, and sensors in front"),
];

const TRAFFIC_CURVE_OPTIONS: [(&str, &str); 13] = [
    ("0", "0%"),
    ("25", "25%"),
    ("50", "50%"),
    ("75", "75%"),
    ("100", "100%"),
    ("125", "125%"),
    ("150", "150%"),
    ("175", "175%"),
    ("200", "200%"),
    ("225", "225%"),
    ("250", "250%"),
    ("275", "275%"),
    ("300", "300%"),
];

const RENDER_SCALE_OPTIONS: [(&str, &str); 8] = [
    ("auto", "Auto"),
    ("2", "200%"),
    ("1.5", "150%"),
    ("1", "100%"),
    ("0.85", "85%"),
    ("0.75", "75%"),
    ("0.67", "67%"),
    ("0.5", "50%"),
];

const TOUCH_DOOR_OPTIONS: [(&str, &str); 2] = [
    ("standard", "Standard (physical doors)"),
    ("direct", "Direct OMSI triggers"),
];

const HEAD_TRACKING_PORTS: [&str; 8] = [
    "4242", "4243", "4244", "4245", "5000", "5005", "5550", "5555",
];

const PERF_OVERLAY_OPTIONS: &[(&str, &str)] = &[
    ("off", "Off"),
    ("compact", "Compact"),
    ("detailed", "Detailed"),
];

const AUTOSAVE_OPTIONS: [(&str, &str); 6] = [
    ("off", "Off"),
    ("1", "Every minute"),
    ("3", "Every 3 minutes"),
    ("5", "Every 5 minutes"),
    ("10", "Every 10 minutes"),
    ("stop", "When the bus stops"),
];

const MAINTENANCE_OPTIONS: [(&str, &str); 5] = [
    ("0", "Infinite (no wear)"),
    ("1", "Very bad"),
    ("2", "Bad"),
    ("3", "Normal"),
    ("4", "Good"),
];

const AUTO_ON_OFF: [(&str, &str); 3] = [("auto", "Auto"), ("on", "On"), ("off", "Off")];

const TRIPLE_LAYOUTS: [(&str, &str); 3] = [
    ("three", "Three screens"),
    ("left", "Main screen and left screen"),
    ("right", "Main screen and right screen"),
];

const COLOUR_VISION: [(&str, &str); 3] = [
    ("off", "Off"),
    ("red_green", "Red and green"),
    ("blue_yellow", "Blue and yellow"),
];

const VEHICLE_SMOKE: [(&str, &str); 3] = [
    ("all", "All vehicles"),
    ("player", "Player only"),
    ("off", "Off"),
];

const FIREWORKS: [(&str, &str); 4] = [
    ("auto", "Automatic"),
    ("all", "All"),
    ("fewer", "Fewer sparks"),
    ("off", "Off"),
];

const AI_INCIDENTS: [(&str, &str); 4] = [
    ("off", "Off"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
];

pub fn game_setting_options(key: &str) -> Vec<(&'static str, &'static str)> {
    match key {
        "cloud_quality" => vec![("high", "High"), ("low", "Low")],
        "street_light" | "light_mode" | "audio_headphones" => AUTO_ON_OFF.to_vec(),
        "rain_quality" => vec![("high", "High"), ("medium", "Medium"), ("low", "Low")],
        "triple_layout" => TRIPLE_LAYOUTS.to_vec(),
        "vehicle_smoke" => VEHICLE_SMOKE.to_vec(),
        "fireworks" => FIREWORKS.to_vec(),
        "puddles" => vec![("high", "High"), ("low", "Low"), ("off", "Off")],
        "shadow_distance" => vec![
            ("normal", "Normal"),
            ("far", "Far"),
            ("farthest", "Farthest"),
        ],
        "touch_door_mode" => TOUCH_DOOR_OPTIONS.to_vec(),
        "graphics" => vec![
            ("vanilla", "Vanilla (as OMSI 2)"),
            ("vanilla_plus", "Vanilla+"),
            ("enhanced", "Enhanced"),
        ],
        "light_shadows" => vec![
            ("off", "Off"),
            ("street", "Street lamps and vehicles"),
            ("all", "Every light"),
        ],
        "msaa" => vec![
            ("1", "Off"),
            ("2", "2x MSAA"),
            ("4", "4x MSAA"),
            ("8", "8x MSAA"),
        ],
        "render_scale" => {
            let phone = cfg!(any(target_os = "android", target_os = "ios"));
            let over = |o: &(&str, &str)| matches!(o.0, "2" | "1.5");
            let scales = RENDER_SCALE_OPTIONS.into_iter();
            scales.filter(|o| !(phone && over(o))).collect()
        }
        "upscaler" => [("default", "Standard (Catmull-Rom)"), ("fsr1", "AMD FSR 1")]
            .into_iter()
            .chain(omsi_cfg::upscaler_files::menu_choices())
            .collect(),
        "frame_generation" => omsi_cfg::upscaler_files::frame_generation_menu(
            &omsi_cfg::upscaler_files::frame_generation_choices(),
        ),
        "upscale_quality" => vec![
            ("native", "Native"),
            ("quality", "Quality"),
            ("balanced", "Balanced"),
            ("performance", "Performance"),
            ("ultra_performance", "Ultra performance"),
        ],
        "fsr_quality" => vec![
            ("ultra", "Ultra Quality (77%)"),
            ("quality", "Quality (67%)"),
            ("balanced", "Balanced (59%)"),
            ("performance", "Performance (50%)"),
            ("auto", "Automatic (keeps the frame rate)"),
            ("custom", "Use render scale"),
        ],
        "anisotropy" => vec![
            ("1", "Off"),
            ("2", "2x"),
            ("4", "4x"),
            ("8", "8x"),
            ("16", "16x"),
        ],
        "shadow_size" => vec![
            ("256", "256"),
            ("512", "512"),
            ("1024", "1024"),
            ("2048", "2048"),
            ("4096", "4096"),
        ],
        "shadow_casters" => vec![
            ("all", "Every solid mesh"),
            ("omsi", "[shadow] meshes, as OMSI"),
        ],
        "max_fps" => vec![
            ("0", "Screen refresh rate"),
            ("30", "30 fps"),
            ("45", "45 fps"),
            ("60", "60 fps"),
            ("120", "120 fps"),
            ("144", "144 fps"),
            ("1000", "Unlimited"),
        ],
        "min_fps" => vec![
            ("0", "Off"),
            ("30", "30 fps"),
            ("45", "45 fps"),
            ("50", "50 fps"),
            ("60", "60 fps"),
        ],
        "view_distance" => vec![
            ("auto", "Default (1200 m)"),
            ("300", "300 m"),
            ("600", "600 m"),
            ("900", "900 m"),
            ("1200", "1200 m"),
            ("1500", "1500 m"),
            ("2000", "2000 m"),
            ("2500", "2500 m"),
        ],
        "start_tiles" => START_TILES.to_vec(),
        "max_obj_dist" => vec![
            ("auto", "Automatic"),
            ("300", "300 m"),
            ("500", "500 m"),
            ("750", "750 m"),
            ("900", "900 m"),
            ("1500", "1500 m"),
            ("3000", "3000 m"),
        ],
        "object_complexity" => vec![
            ("3", "All"),
            ("2", "Normal"),
            ("1", "Fewer (faster)"),
            ("0", "Few (fastest)"),
        ],
        "min_obj_size" => vec![
            ("0.005", "All"),
            ("0.013", "Normal"),
            ("0.02", "Fewer (faster)"),
            ("0.03", "Few (fastest)"),
        ],
        "mirror_size" => vec![
            ("0", "Off"),
            ("128", "Low (128)"),
            ("256", "Normal (256)"),
            ("512", "High (512)"),
            ("1024", "Very high (1024)"),
        ],
        "mirror_refresh" => vec![
            ("off", "None (frozen picture)"),
            ("eco", "Economical"),
            ("full", "Full"),
            ("every", "Every frame (smoothest)"),
        ],
        "mirror_hud" => vec![
            ("0", "Off"),
            ("2", "Left mirror"),
            ("1", "Right mirror"),
            ("3", "Left and right"),
            ("7", "Left, right and front"),
        ],
        "mirror_quality" => vec![
            ("standard", "Standard"),
            ("enhanced", "As the picture (Enhanced)"),
        ],
        "video_memory" => vec![
            ("0", "Automatic"),
            ("1000", "1 GB"),
            ("1500", "1.5 GB"),
            ("2000", "2 GB"),
            ("3000", "3 GB"),
            ("4000", "4 GB"),
            ("6000", "6 GB"),
            ("8000", "8 GB"),
            ("12000", "12 GB"),
            ("16000", "16 GB"),
        ],
        "drive_keys" => vec![
            ("omsi", "Custom controls (Controls page)"),
            ("simple", "W A S D + arrows"),
            ("wasd", "W A S D only"),
            ("arrows", "Arrow keys only"),
        ],
        "fullscreen_resolution" => game_setting_options("resolution"),
        "resolution" => vec![
            ("auto", "Automatic"),
            ("1280x720", "1280 x 720"),
            ("1280x800", "1280 x 800 (Steam Deck)"),
            ("1366x768", "1366 x 768"),
            ("1600x900", "1600 x 900"),
            ("1920x1080", "1920 x 1080"),
            ("1920x1200", "1920 x 1200"),
            ("2560x1440", "2560 x 1440"),
            ("3440x1440", "3440 x 1440 (21:9)"),
            ("3840x2160", "3840 x 2160"),
            ("5120x1440", "5120 x 1440 (32:9)"),
        ],
        "navigator_corner" => vec![
            ("top-left", "Top left"),
            ("top-center", "Centre"),
            ("top-right", "Top right"),
            ("bottom-left", "Bottom left"),
            ("bottom-right", "Bottom right"),
        ],
        "boarding" => vec![
            ("auto", "Pay and take the ticket"),
            ("pay", "The driver sells the ticket"),
            ("walk", "Just walk in"),
        ],
        "standing_chance" => vec![
            ("0", "Never"),
            ("5", "5%"),
            ("10", "10%"),
            ("25", "25%"),
            ("50", "50%"),
            ("100", "Always"),
        ],
        "parking_aid" => PARKING_AID.to_vec(),
        "time_format" => vec![("24h", "24-hour"), ("12h", "12-hour (AM/PM)")],
        "colour_vision" => COLOUR_VISION.to_vec(),
        "ai_incidents" => AI_INCIDENTS.to_vec(),
        "units" => vec![
            ("metric", "Metric (km/h, km, °C)"),
            ("uk", "British (mph, miles, yards, °C)"),
            ("us", "American (mph, miles, feet, °F)"),
        ],
        "head_tracking_source" => vec![
            ("auto", "Automatic"),
            ("tobii", "Tobii eye tracker"),
            ("opentrack", "opentrack (UDP)"),
        ],
        "head_tracking_port" => HEAD_TRACKING_PORTS.iter().map(|p| (*p, *p)).collect(),
        "pax_voices" => vec![
            ("all", "Greetings and tickets"),
            ("tickets", "Only the ticket asked for"),
            ("off", "Silent"),
        ],
        "hud_style" => vec![("glass", "Thin glass"), ("classic", "Classic")],
        "info_bar_detail" => vec![("simple", "Simple"), ("detailed", "Detailed")],
        "perf_overlay" => PERF_OVERLAY_OPTIONS.to_vec(),
        "autosave" => AUTOSAVE_OPTIONS.to_vec(),
        "maintenance" => MAINTENANCE_OPTIONS.to_vec(),
        "ai_unsched_factor" => vec![
            ("25", "25%"),
            ("50", "50%"),
            ("75", "75%"),
            ("100", "100%"),
            ("150", "150%"),
            ("200", "200%"),
        ],
        "ai_traffic_00" | "ai_traffic_06" | "ai_traffic_09" | "ai_traffic_15" | "ai_traffic_18" => {
            TRAFFIC_CURVE_OPTIONS.to_vec()
        }
        "ai_max_scheduled" => vec![
            ("0", "All"),
            ("10", "At most 10"),
            ("25", "At most 25"),
            ("50", "At most 50"),
        ],
        "ai_max_parked" => vec![
            ("-1", "None"),
            ("0", "Every space"),
            ("35", "At most 35"),
            ("100", "At most 100"),
            ("250", "At most 250"),
        ],
        // (OMSI's AIMaxHumans, #2087)
        "ai_max_humans" => vec![
            ("50", "50"),
            ("100", "100"),
            ("200", "200"),
            ("400", "400"),
            ("720", "720"),
            ("1000", "1000"),
        ],
        "parked_buses_drawn" => vec![
            ("-1", "Automatic"),
            ("0", "None"),
            ("5", "At most 5"),
            ("10", "At most 10"),
            ("25", "At most 25"),
        ],
        "language" => crate::LANGUAGES.iter().map(|l| (l.0, l.1)).collect(),
        // (openOMSI's own look as "openomsi": the setting reads it as "")
        "ui_theme" => vec![("dark", "Dark"), ("light", "Light theme")],
        "vr_scale" => vec![
            ("0.5", "50%"),
            ("0.65", "65%"),
            ("0.8", "80%"),
            ("1", "100%"),
        ],
        "vr_head_smoothing_ms" => vec![
            ("0", "Off"),
            ("5", "5 ms"),
            ("10", "10 ms"),
            ("20", "20 ms"),
            ("30", "30 ms"),
        ],
        "vr_mirror_rate" => vec![
            ("0", "Off"),
            ("8", "8/s"),
            ("16", "16/s"),
            ("24", "24/s"),
            ("32", "32/s"),
            ("48", "48/s"),
            ("60", "60/s"),
            ("90", "90/s"),
            ("120", "120/s"),
            ("180", "180/s"),
            ("240", "240/s"),
            ("360", "360/s"),
            ("-1", "Every frame"),
        ],
        _ => Vec::new(),
    }
}
