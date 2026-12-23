//! The pages of the options, vehicle and world windows, and their titles.

use super::*;

mod vehicle;
use vehicle::vehicle_pages;

/// macOS only: the fullscreen picture's own render resolution (#4300).
fn fullscreen_resolution_row(file: &serde_json::Value) -> Option<(String, String)> {
    select_row(
        file,
        "fullscreen_resolution",
        "Fullscreen resolution",
        "At once",
    )
    .filter(|_| cfg!(target_os = "macos"))
}

fn collision_rows(app: &App) -> [Option<(String, String)>; 7] {
    let s = &app.settings;
    [
        switch_row(app, "coll_objects", "Collisions with objects", "Enables/disables collisions with objects such as buildings, streetlights, etc."),
        switch_row(app, "coll_vehicles", "Collisions with vehicles", "Enables/Disables Collisions with Other Vehicles"),
        switch_row(app, "realistic_damage", "Realistic damage", "Dents round a blow, scratches where the vehicle slid along, windscreens that crack in a web and side windows that crumble and fall out, an engine that runs worse and smokes once hit; off, vehicles take no damage, as in OMSI 2"),
        switch_row(app, "damage_lamps", "Lamps that fail", "A blow close to a headlamp, an indicator or a tail lamp makes it flicker or go out until the bus is repaired").filter(|_| s.realistic_damage),
        switch_row(app, "damage_steering", "Steering damage", "A hard blow at the front makes the steering pull to one side, turn slower and less far, and jam when it is wrecked, until the bus is repaired").filter(|_| s.realistic_damage),
        switch_row(app, "damage_engine", "Engine damage", "A blow near the engine makes it smoke black, stumble and lose power, and give no drive once it is wrecked, until the bus is repaired").filter(|_| s.realistic_damage),
        switch_row(app, "collision_pedestrians", "Collisions with people", "Enables/disables knocking down people"),
    ]
}

fn plugin_ws_rows(app: &App) -> Vec<(String, String)> {
    let host = |n: usize, name: &str, key: &str| {
        let (val, editing) = match n {
            0 => (
                &app.settings.ws_host_1,
                app.menus.menu_edit_ws_host == Some(0),
            ),
            1 => (
                &app.settings.ws_host_2,
                app.menus.menu_edit_ws_host == Some(1),
            ),
            _ => (
                &app.settings.ws_host_3,
                app.menus.menu_edit_ws_host == Some(2),
            ),
        };
        let typed = if editing {
            let mut s = app.menus.menu_edit.clone().unwrap_or_default();
            if s.is_empty() {
                s.push('_');
            }
            format!("{s}  ({})", omsi_ui::tr("typing"))
        } else if val.is_empty() {
            omsi_ui::tr("Not set").into_owned()
        } else {
            val.clone()
        };
        (
            row(
                name,
                if editing { 'E' } else { 'e' },
                &typed,
                "A host name or wss:// address a plugin may connect to (empty: not set). Merged with websocket-hosts.txt in the plugins folder.",
                None,
            ),
            key.to_string(),
        )
    };
    vec![
        host(0, "WebSocket host 1", "ws_host_1_edit"),
        host(1, "WebSocket host 2", "ws_host_2_edit"),
        host(2, "WebSocket host 3", "ws_host_3_edit"),
    ]
}
pub(super) fn options_pages(app: &App) -> Vec<Page> {
    let s = &app.settings;
    let file = settings_file();
    let pick = |key: &str, name: &str, desc: &str| select_row(&file, key, name, desc);
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    let cm = |v: f32| format!("{:+.0} cm", v * 100.0);
    let later = "Takes effect when the game starts the next time";
    let mode = session_mode(app);
    let shown = |key: &str| shown_in_mode(mode, key);
    let game: Vec<(String, String)> = [
        switch_row(app, "navigator", "Navigator", "Enables/Disables the Minimap"),
        switch_row(app, "nav_ai", "AI vehicles on the map", "Shows/hides the other (AI) vehicles on the Minimap and the city map"),
        switch_row(app, "nav_ai_cars", "Cars on the map too", "Off: only the traffic's buses and trolleybuses are shown on the maps, not the cars").filter(|_| s.nav_ai),
        switch_row(app, "nav_ai_all", "Every timetable bus of the map", "On the city map: the timetable's buses and trams all over the map, where the timetable has them. Off: only those on the road near you, as the small map shows them - much lighter on a large map with many timetable buses").filter(|_| s.nav_ai),
        switch_row(app, "nav_surface", "Map surface under the roads", "Shows the map's ground, water, woods, houses and paved surfaces on the Minimap and the city map (and the map's package, when it has one)"),
        switch_row(app, "nav_classic_2d", "Classic 2D navigator", "A lightweight top-down route map with streets and vehicles, without detailed surfaces, buildings or shadows"),
        switch_row(app, "nav_3d", "3D buildings on the map", "The houses stand in 3D with their shadows on the Minimap, and the city map tilts into 3D when zoomed in"),
        switch_row(app, "nav_widget", "Navigator as a widget", "Drag the Minimap anywhere and change its size at its bottom right corner"),
        switch_row(app, "nav_dynamic_arrows", "Dynamic route arrows", "Shows OMSI 2's route arrows over the road"),
        switch_row(app, "nav_map_arrows", "Map-placed route arrows", ""),
        pick("navigator_corner", "Corner", later),
        switch_row(app, "get_up", "Ability to get up (Ctrl+Shift+G)", "Allows you to get out of the car and explore the world"),
    ]
        .into_iter()
        .chain(collision_rows(app))
        .chain([
        switch_row(app, "timetable_win", "Timetable window (Insert)", "Displays a list of all stops (only when a tour is active)"),
        switch_row(app, "trip_summary", "Trip summary", "At the end of each trip: its stops with the times planned and driven, to copy or to save"),
        switch_row(app, "info_bar", "Information bar (Shift+Y)", "Displays information such as the time, speed, and other details at the top of the screen"),
        switch_row(app, "exact_fare", "Passengers pay the exact fare", "No change is given at the cash desk"),
        switch_row(app, "full_tank", "Start with a full tank", "Each new bus starts with its tank full (many maps have no petrol station); a saved situation keeps its own"),
        switch_row(app, "pax_bad_driving", "Passengers react to bad driving", "They complain about rough driving and may get off at the next stop"),
        switch_row(app, "pax_need_sign", "Passengers board by the destination sign only", "They get on only when the sign shows a destination that suits them, as in OMSI 2; off, a bus on duty also takes its line's passengers while its sign is not set"),
        switch_row(app, "pax_stop_numbers_exact", "Read the map's passenger numbers exactly", "Passengers: a stop the map gives 0.7 to keeps 0.7 people instead of being rounded up to 1 before the density multiplies, so a quiet hour (density under 1) can leave a stop empty; off: OMSI 2's own rounding"),
        switch_row(app, "passenger_connections", "Passenger connections between lines", "Some passengers change to another line instead of ending their trip. Single player only"),
        slider_row(app, "passenger_transfer_percent", "Connection chance", "How many of the passengers who could change to another line do so. Normally 20%", &|v|format!("{v:.0}%")).filter(|_|s.passenger_connections),
        switch_row(app, "passenger_hailing", "Passengers signal approaching buses", "People at a stop raise a hand when their bus comes. Needs the natural passenger animations"),
        switch_row(app, "passenger_hailing_requests", "Signal only at request stops", "Nobody signals at a stop where the bus stops anyway: the first and last of its trip, and those the timetable has it always serve").filter(|_| s.passenger_hailing),
        switch_row(app, "passenger_mass", "Passengers add weight to the bus", "A full bus pulls away, brakes and climbs like the heavier vehicle it is. Off: it drives the same, full or empty"),
        slider_row(app, "passenger_weight_kg", "Passenger weight", "Used for passengers who come without a weight of their own. Normally 75 kg", &|v| format!("{v:.0} kg")).filter(|_| s.passenger_mass),
        switch_row(app, "passenger_full_bus_reaction", "Passengers react to full buses", "People at a stop show that they saw it when their bus comes in full. Needs the natural passenger animations"),
        switch_row(app, "pax_short_rides_stand", "Short rides stand by a door", "Passengers with no set stop who ride only a few kilometres take a free standing place near an exit rather than a seat"),
        switch_row(app, "auto_announce", "Arrival announcements at the stop", "On depot files that keep two recordings per stop (the Chinese maps), the arrival one is played as the bus reaches the stop: the IBIS's next stop key, pressed as the driver would"),
        switch_row(app, "announce_arrival", "…the arrival recording at the stop", "The \"… arrived\" half of each stop, pressed as the bus stands at it; off leaves the stops to their scripts").filter(|_| s.auto_announce),
        switch_row(app, "announce_departure", "…the departure recording when pulling out", "The \"next stop is …\" half, which the bus's own scripts play; off stops the game making up for a script that does not step its counter").filter(|_| s.auto_announce),
        switch_row(app, "announce_approach", "…the next stop on the way in", "A city that announces before the stop rather than when pulling out: the next stop's recording is played a distance before it, once a stop").filter(|_| s.auto_announce),
        slider_row(app, "announce_approach_m", "Approach distance", "How far before the stop the approach announcement plays; two stops closer together than twice this announce halfway between them", &|v| format!("{v:.0} m")).filter(|_| s.auto_announce && s.announce_approach),
        pick("boarding", "Boarding", "How passengers get their tickets"),
        pick("standing_chance", "Standing passengers", "The chance a passenger stands although a seat is free"),
        pick("maintenance", "Maintenance", later),
        pick("ai_unsched_factor", "Random traffic", later),
        slider_row(app, "ai_recklessness", "AI driver recklessness", "Off preserves ordinary AI driving; higher values make some drivers speed, run late lights, omit indicators, weave gently within their lane, or fail to yield to a bus leaving a stop. Takes effect the next time traffic is loaded", &|v| if v < 1.0 { "Off".to_string() } else { format!("{v:.0}%") }),
        pick("ai_traffic_00", "Traffic at 00:00", later),
        pick("ai_traffic_06", "Traffic at 06:00", later),
        pick("ai_traffic_09", "Traffic at 09:00", later),
        pick("ai_traffic_15", "Traffic at 15:00", later),
        pick("ai_traffic_18", "Traffic at 18:00", later),
        pick("ai_max_scheduled", "Timetable vehicles", later),
        pick("ai_max_parked", "Parked cars", later),
        pick("ai_max_humans", "People at once", later),
        pick("parked_buses_drawn", "Parked buses on a server", "How many of the buses parked near you are drawn; fewer take less memory"),
        ])
        .flatten().collect();
    let mut graphics: Vec<(String, String)> = vec![
        pick("graphics", "Graphics", later),
        preset_row(&file, "Quality preset", "Sets the graphics mode and most of the options at once, from Low (Vanilla) to Ultra (Enhanced with everything on)"),
        app.can_optimise().then(|| button("Optimise for my PC", "Start", "Measures while you drive and adjusts the graphics for a smooth frame rate; your settings are saved first", "optimise")),
        omsi_launcher_lib::optimise::backup().is_some().then(|| button("Restore my previous settings", "Restore", "The graphics settings as they were before the last optimisation", "optimise_restore")),
        pick("msaa", "Anti-aliasing", later).filter(|_| s.temporal_upscaling().is_none()), // (DLSS, FSR 3 and MetalFX take the place of both)
        pick("render_scale", "Render scale", if s.upscaler == "fsr1" { "With FSR 1 it changes at once" } else { later }).filter(|_| s.temporal_upscaling().is_none()),
        pick("anisotropy", "Anisotropic", later),
        switch_row(app, "ray_tracing", "Real-Time Ray Tracing", "Enhanced: the sun's shadows, the ambient occlusion and the reflections traced with hardware ray queries, where the card has them; the heaviest option (takes effect when the game starts the next time)").filter(|_| shown("ray_tracing")),
        switch_row(app, "rt_gi", "Ray-traced global illumination (experimental)", "With Real-Time Ray Tracing: the light the surfaces round a point send back to it - a sunlit road brightening a wall, a red bus tinting the pavement, the light through the windows filling the saloon; traced at half size and gathered over a few frames, so it can lag or shimmer in motion").filter(|_| shown("rt_gi")),
        switch_row(app, "shadows", "Sun shadows", "All graphics modes: enables/disables the sun's shadows, drawn or ray-traced"),
        pick("shadow_size", "Shadow map", later).filter(|_| s.shadows),
        switch_row(app, "ssao", "Ambient occlusion", later).filter(|_| shown("ssao")),
        switch_row(app, "ssao_cheap", "Lightweight ambient occlusion (SSAO)", "Takes effect when the game starts the next time").filter(|_| shown("ssao") && s.ssao && !s.ray_tracing()),
        switch_row(app, "auto_lighten", "Lighten the picture when the card is slow", "On, a card that cannot keep up even at the smallest render scale gets ambient occlusion and frame generation turned off for the drive. Off, your graphics settings stay as set, however low the frame rate"),
        pick("shadow_casters", "Shadows cast by", later).filter(|_| s.shadows),
        switch_row(app, "detail_textures", "Detail texturing up close", "The ground and large walls get fine grain when close").filter(|_| shown("detail_textures")), switch_row(app, "ground_bump", "Ground bump from texture", "Enhanced: terrain with no normal map gets fine relief from its own texture, so a low sun catches the grit in soil and the blades in grass").filter(|_| shown("ground_bump")),
        slider_row(app, "brightness", "Brightness", "All graphics modes: how bright the world's light is, whatever the map and the weather; 100 % keeps the original look", &|v| format!("{:.0} %", v * 100.0)),
        slider_row(app, "night_brightness", "Night brightness", "Enhanced graphics: how much brighter the night is shown", &|v| if v < 0.01 { "Off".to_string() } else { format!("+{v:.2}") }).filter(|_| shown("night_brightness")), slider_row(app, "nightmap_glow", "Nightmap glow", "Enhanced graphics: how strongly nightmap-lit surfaces glow and blur in the main view; 0 keeps the original look, not LED glow or light maps", &|v| if v < 0.01 { "Off".to_string() } else { format!("{v:.2}") }).filter(|_| shown("nightmap_glow")),
        slider_row(app, "led_glow", "LED glow", "How strongly the dots of LED destination displays glow", &|v| format!("{}/15", v as i64)).filter(|_| shown("led_glow")),
        slider_row(app, "led_mips", "LED mip strength", "Lower: sharper LED dots that shimmer from a distance; higher: calmer, softer dots", &|v| format!("{v:.2}")).filter(|_| shown("led_mips")),
        slider_row(app, "reflections", "Reflective objects reflect", "Changes show at once; turned up from Off, they come back when the game starts the next time", &|v| if v < 0.005 { "Off".to_string() } else { format!("{:.0}%", v * 100.0) }).filter(|_| shown("reflections")),
        slider_row(app, "road_glare", "Road glare", "Enhanced: highlights of the sun, the headlights and the street lamps on roads and ground; 100% keeps the original appearance.", &pct).filter(|_| shown("road_glare")),
        slider_row(app, "traffic_headlights", "Traffic headlight brightness", "All graphics modes: other vehicles' white headlamp glow and road illumination, not the player bus or street lights", &pct).filter(|_| shown("traffic_headlights")),
        switch_row(app, "clouds", "Clouds", later),
        switch_row(app, "metar_sun_sync", "Sync sunrise and sunset with METAR", "Sync sunrise and sunset with METAR").filter(|_| app.net.lan.is_none()),
        switch_row(app, "sun_glow", "Sun glow", "Vanilla and Vanilla+: the glow and the star round the sun while it is in sight, as in OMSI 2").filter(|_| shown("sun_glow")),
        pick("cloud_quality", "Cloud quality", "Enhanced: the volumetric clouds marched in fewer steps - faster, a little grainier").filter(|_| shown("cloud_quality") && app.settings.clouds),
        pick("street_light", "Street light", "Enhanced: shade over a whole street and light bounced between surfaces; Auto turns it off on a small or shared graphics chip (about half a millisecond a frame)").filter(|_| shown("street_light")),
        pick("light_shadows", "Light has shadows", "With Enhanced graphics: which lights cast shadows, the street lamps and headlamps or every light. The more lights, the more work for the graphics card").filter(|_| shown("light_shadows")),
        switch_row(app, "cloud_shadows", "Cloud shadows and light shafts", "Enhanced: the clouds' shadow moving over the land and the sun's shafts through the gaps of a broken sky").filter(|_| shown("cloud_shadows")), switch_row(app, "light_glow", "Glow of lights", "Enhanced: the glare round bright lights and the lamps' halo in the night air").filter(|_| shown("light_glow")), switch_row(app, "volumetric_fog", "Volumetric fog", "Enhanced: fog you can see the light in - the sun's shafts, drifting banks of mist, the clouds' shadows in the air").filter(|_| shown("volumetric_fog")),
        pick("rain_quality", "Rain quality", "Lower is faster: the drops on the glass painted less often, less spray and fewer streaks; Low shows OMSI 2's own rain on the glass (from the next bus loaded)"),
        switch_row(app, "tyre_dust", "Tyre dust", "Off by default, as in OMSI 2; on, wheels on dirt, grass or gravel throw dry dust when the road is dry and the rain quality is above Low"),
        pick("vehicle_smoke", "Vehicle smoke", "Controls the vehicles' smoke particles, not scenery effects or glowing particles."),
        pick("puddles", if shown("ray_tracing") { "Real-Time Reflections" } else { "Puddles" }, "The wet roads' reflections in the rain: Low only near the bus and in fewer rays, much cheaper; Off none (the reflections on paint and glass stay)").filter(|_| app.settings.reflections > 0.0),
        switch_row(app, "rain_lights", "Lights on in a downpour", "By day in a heavy rain some of the houses' windows are lit, as it gets dark enough to switch the light on"),
        switch_row(app, "window_frost", "Frosted windows", "In freezing weather the bus's panes grow a white film where the rain drops would be; a warm cabin and the defroster clear it again"),
        switch_row(app, "windy_trees", "Windy trees", "The trees' leaves bend and sway in the wind and its gusts; with no wind they stand still"), switch_row(app, "stars_twinkle", "Twinkling stars", "On clear dark nights the stars twinkle and now and then a shooting star crosses the sky (Enhanced graphics)"), switch_row(app, "detailed_trees", "Detailed trees", "Close up, the trees' leaf pictures no longer show as streaks seen from the side, and their crowns get shade; costs a little graphics time"),
        switch_row(app, "road_snow", "Built-up snow on roads and roofs", "While it snows, snow builds up on the roads and on the vehicles' roofs, with ruts and tyre tracks, and thaws again; off: the weather's own snow on road, as in OMSI 2").filter(|_| shown("road_snow")),
        switch_row(app, "procedural_dirt", "Road dirt on the vehicles", "The vehicles gather road dirt where it lands - spray behind the wheels and on the lower sides on wet roads, film on the back, dust when dry, slush in winter - and the rain washes it; off: the bus's own dirt, as in OMSI 2").filter(|_| shown("procedural_dirt")),
    ]
        .into_iter()
        .flatten()
        .collect();
    add_graphics_action_rows(app, &file, &mut graphics);
    let mut display = vec![
        switch_row(
            app,
            "fullscreen",
            "Fullscreen",
            "Switches the window between windowed and fullscreen",
        ),
        fullscreen_resolution_row(&file),
        pick("resolution", "Window size", later),
        hud_safe_area_row(app),
        switch_row(
            app,
            "triple_screen",
            "Triple screen",
            "Three physical screen projections; OpenXR takes priority",
        ),
    ];
    extend_display_controls(app, shown("colour_grade"), &mut display);
    let display: Vec<(String, String)> = display.into_iter().chain([
        switch_row(app, "vsync", "V-sync", "Waits for the screen's refresh"),
        pick("max_fps", "Frame limit", "Frames a second at most"),
        pick("min_fps", "Minimum frame rate", "Below it, the game lowers the costly graphics for the drive, then raises them again when there is room. Your saved settings stay as they are"),
        switch_row(app, "fps", "Frame rate", "Show the frames per second in the top right corner"),
        pick("perf_overlay", "Performance details", "Where each frame's time goes, how busy the processor is and what slows the game down, with live graphs"),
        switch_row(app, "bench_log", "Benchmark recording", "While you play, every ten seconds the frame rate, the slow frames and where the time went are saved to the benchmarks folder in the settings folder"),
        switch_row(app, "sim_thread", "Simulation on its own thread", "The AI traffic, the people and the scenery scripts run beside the drawing, on another processor core (the AI cars one frame later); from the next start"),
        pick("view_distance", "View distance", later),
        pick("max_obj_dist", "Object distance", later),
        pick("min_obj_size", "Small objects", later),
        pick("mirror_size", "Mirrors", later),
        pick("light_mode", "Light mode for slower phones", "Smaller smallest picture, cheaper blended surfaces, no sun shadows, objects within 600 m and the simulation on its own thread; Auto turns it on once the phone cannot keep up (from the next start)").filter(|_| crate::platform::MOBILE),
        pick("mirror_refresh", "Bus mirror refresh", "How often the mirrors are drawn: every frame, the street moves through them as smoothly as through the windscreen"),
        pick("mirror_quality", "Mirror quality", "In Enhanced and Enhanced+: the mirrors shaded as the picture is, with its light and its sky, instead of the plain light").filter(|_| shown("mirror_quality")),
        switch_row(app, "mirror_shadows", "Shadows in the mirrors", "The mirrors show the sun's shadows (they look up the picture's shadow maps; no pass of their own)"),
        switch_row(app, "mirror_particles", "Smoke and spray in the mirrors", "The mirrors show exhaust and the spray of the wheels, as OMSI 2 does without its \"No PS in reflections\""),
        switch_row(app, "mirror_hud_every_frame", "Mirror panels every frame", "The mirror panels in the cab (Ctrl+M) are drawn every frame, as in ETS2, instead of taking turns with the other mirrors"),
        switch_row(app, "mirror_hud_blinkers", "Mirror panels with the indicators", "The mirror panels in the cab (Ctrl+M) appear only while an indicator flashes: the left one shows the left mirror, the right one the right mirror, the hazard lights all of them"),
        pick("video_memory", "Video memory", later),
        switch_row(app, "texture_vram_saver", "Lower texture quality to save video memory", "On: when the graphics card runs short of memory, textures are made blurrier to make room. Turning it on can avoid running out of video memory on small graphics cards, at the cost of blurry textures. Off: textures always keep their full quality."),
        switch_row(app, "texture_compression", "Compress textures on loading", later),
        switch_row(app, "gpu_texture_compression", "GPU texture compression (BC/ASTC/ETC2)", "Takes effect when the game starts the next time"),
        (!omsi_launcher_lib::graphics_profiles().is_empty()).then(|| opens("Load graphics profile", "Applies a graphics profile saved in the launcher", "gfxprofile")),
    ])
        .flatten()
        .collect();
    let sound = sound_rows(app, &file);
    let mut camera: Vec<(String, String)> = vec![
        switch_row(app, "head", "Head movement", "The view moves with the vehicle's acceleration"),
        switch_row(app, "cam_smooth", "Smooth viewpoint changes", "Enables a smooth transition between camera perspectives"),
        switch_row(app, "camcoll", "Camera collisions", "The outside camera cannot pass through objects"),
        switch_row(app, "steer_look", "View turns with steering", "Camera turns with the steering wheel (cockpit only)"),
        slider_row(app, "steer_look_angle", "Steering view angle", "How far the view turns at full steering lock", &|v| format!("{v:.0}°")),
        slider_row(app, "steer_look_response", "Steering view response", "How quickly the view follows the steering", &|v| format!("{:.0} ms", v * 1000.0)),
        slider_row(app, "head_idle", "Head sway at a standstill", "How much the view sways on its own when nothing is done to it - a head at rest is never quite still, most of it seen while the bus waits at a stop", &|v| if v <= 0.0 { "Off".to_string() } else { format!("{:.0}%", v * 100.0) }),
        slider_row(app, "head_idle_pace", "Sway pace", "How fast that sway moves (100% is the pace it is designed at)", &|v| format!("{:.0}%", v * 100.0)),
        switch_row(app, "hands_in_cab", "Driver's hands in the cab view", "Shows the driver's hand on the steering wheel (Cockpit only)"),
        switch_row(app, "body_in_cab", "Driver's body in the cab view", "Shows the driver's body below you in the driver's view, only the head hidden; the interior mirror then shows him without his head"),
        switch_row(app, "driver_like_omsi", "Driver sits as in OMSI 2", "The driver sits back on the seat with his hands off the wheel, as in OMSI 2, instead of leaning forward to hold it"),
        switch_row(app, "driver", "Driver at the wheel (outside views)", "Shows the driver in the outside views and in the mirrors"),
    ]
        .into_iter()
        .chain(head_tracking_rows(app, &pct))
        .chain(vec![
        slider_row(app, "look_sens", "Mouse look sensitivity", "How fast the view turns when looking round with the mouse (100% is OMSI's)", &pct),
        slider_row(app, "look_smoothing_ms", "Smooth the mouse look", "How long the view takes to come round to where the mouse or the stick turned it (off: at once, as OMSI)", &|v| if v <= 0.0 { "Off".to_string() } else { format!("{v:.0} ms") }),
        switch_row(app, "alt_view", "Right mouse button turns the view", "Shift+right zooms; off: right zooms as in OMSI, the wheel button turns"),
        switch_row(app, "precision_zoom", "Precision mouse zoom", "The mouse zoom follows the FOV curve instead of OMSI's linear way"),
        slider_row(app, "zoom_hold_amount", "Zoom on a key", "How far the view zooms while the zoom key is held (Controls: Zoom while held)", &|v| format!("{}x", format!("{:.2}", 1.0 / v.max(0.15)).trim_end_matches('0').trim_end_matches('.'))),
        switch_row(app, "zoom_hold_latch", "Zoom key stays", "One press zooms in, the next zooms out; off: only while the key is held"),
        switch_row(app, "others_detail", "Draw other players' buses in less detail when far away", "Multiplayer: beyond 120 m, and whenever the frame rate is under 20, other players' buses keep their body but lose the driver figures and destination displays nobody reads from there; they come back in full over 26 fps"),
        switch_row(app, "flashlight_cursor", "Flashlight follows the cursor", "With the cursor free (on foot, or in the cab while the mouse does not steer) the flashlight lights where it points; otherwise straight ahead"),
        switch_row(app, "software_cursor", "Draw the mouse cursor in the game", "For a G-SYNC screen that stutters when the mouse moves: the game draws its own arrow and Windows is never asked to move the hardware cursor"),
        slider_row(app, "fov", "Field of view", "Vertical field of view; in triple screen Default uses physical measurements, an override moves the virtual eye", &|v| if v < 20.0 { "Default".to_string() } else { format!("{v:.0}°") }),
        slider_row(app, "seat 1", "Seat forward and back", "Adjust the driver's seat position forward or backward", &cm),
        slider_row(app, "seat 2", "Seat height", "Adjust the driver's seat height", &cm),
        slider_row(app, "seat 0", "Seat left and right", "Adjust the driver's seat position from side to side", &cm),
        slider_row(app, "seat_pitch", "Head pitch", "Set the driver's neutral head tilt up or down, independent of the display setup", &|v| format!("{v:+.0}°")),
        ])
        .flatten()
        .collect();
    camera.extend(touch_camera_rows(app));
    camera.push(button(
        "Reset the seat position",
        "Reset",
        "Put the seat back where the vehicle has it.",
        "seat_reset",
    ));
    camera.extend(pick("mirror_hud", "Mirror panels on the screen", "Copies of the bus's mirrors over the picture in the cab, as in ETS2 (Ctrl+M shows or hides them); a bus whose panels you arranged keeps its own"));
    if app.player.is_some() && !app.vr_active() && s.mirror_size != 0 {
        camera.push(button("Arrange the mirror panels", "Open", "Drag them where you want them and change their size, saved for this vehicle (Ctrl+Shift+M).", "mirror_hud_edit"));
    }
    if app.player.is_some() && !app.vr_active() {
        camera.push(button("Edit the view and mirrors", "Open", "A panel at the side of the driver's view: the eye, the direction, the field of view and each mirror, saved for this vehicle.", "view_editor"));
    }
    if cfg!(windows) {
        camera.extend(
            vec![
                switch_row(app, "vr", "Use OpenXR headset", later),
                if s.vr {
                    pick("vr_scale", "Eye resolution", later)
                } else {
                    None
                },
                if s.vr {
                    pick("vr_head_smoothing_ms", "Head tracking smoothing", later)
                } else {
                    None
                },
                if s.vr {
                    pick("vr_mirror_rate", "Bus mirror refresh", later)
                } else {
                    None
                },
                if s.vr {
                    switch_row(
                        app,
                        "vr_desktop_mirror",
                        "Show headset picture on monitor",
                        later,
                    )
                } else {
                    None
                },
            ]
            .into_iter()
            .flatten(),
        );
    }
    let mut controls: Vec<(String, String)> = vec![
        pick("drive_keys", "Driving keys", "Which keys drive the vehicle"),
        switch_row(app, "mouse", "Steering with the mouse", "Steer and control the pedals using the mouse"),
        switch_row(app, "mouse_right", "A right click ends the mouse steering", "As in OMSI; off: the right button only looks round"),
        slider_row(app, "mouse_sens", "Mouse steering sensitivity", "Adjust how much the steering wheel turns based on mouse movement", &pct),
        slider_row(app, "mouse_pedal_strength", "Mouse pedal strength", "Adjust how much mouse travel is needed to reach full throttle or braking", &|v| if (v - 1.0).abs() < 0.01 { "OMSI".to_string() } else { format!("{:.0}%", v * 100.0) }),
        switch_row(app, "mouse_smooth", "Smooth mouse steering", "The wheel eases after the cursor; off: it follows at once, as in OMSI"),
        switch_row(app, "mouse_pedals", "The mouse works the pedals", "Up the throttle, down the brake, as in OMSI; off: the mouse only steers, the pedals stay on the keys"),
        switch_row(app, "mouse_hold", "Hold the cursor while steering", "The wheel reaches its lock past the window's edges; off: the system's crosshair, without delay, kept inside the window (Windows, Linux), as in OMSI"),
        slider_row(app, "key_pedal_speed", "Pedal keys speed", "How fast the throttle and brake keys press their pedals; slower is finer", &|v| if (v - 1.0).abs() < 0.01 { "OMSI".to_string() } else { format!("{:.0}%", v * 100.0) }),
        switch_row(app, "steering_linear", "Steering linearity (keys at OMSI's steady pace)", "Keyboard steering at OMSI's steady pace"),
        switch_row(app, "old_steering", "Old Steering (the wheel stays, turn it back yourself)", "The wheel stays where the keys left it"),
        switch_row(app, "red_steer_spd", "Dynamic steering (slower keys at speed, OMSI's redSteerSpd)", "The steering keys act slower at speed"),
        switch_row(app, "ff", "Force feedback and vibration", "Enable force feedback for the steering wheel and vibration for controllers"),
        switch_row(app, "ff_invert", "Invert force feedback by default", "For wheels without a saved direction"),
        slider_row(app, "wheel_range", "Wheel rotation", "The steering wheel's own rotation, lock to lock", &|v| format!("{v:.0}°")),
        slider_row(app, "wheel_lock", "Full lock at", "How far the wheel turns for the vehicle's full lock", &crate::game_lists::wheel_lock_label),
        slider_row(app, "cab_wheel_rotation", "Cab wheel rotation", "How far the steering wheel in the cab turns, lock to lock; 0 = as the bus's own model (Automatic). Set it to your wheel's rotation so both turn alike.", &|v| if v < 90.0 { omsi_ui::tr("Automatic").into_owned() } else { format!("{v:.0}°") }),
        slider_row(app, "cab_wheel_shake", "Cab wheel shake", "How much the steering wheel in the cab shakes with the road's jolts and the bus's own shaking - what a force feedback wheel would let you feel, for steering with the mouse, the keys or a wheel without a motor", &|v| if v <= 0.0 { omsi_ui::tr("Off").into_owned() } else { format!("{:.0}%", v * 100.0) }),
        slider_row(app, "pedal_t", "Throttle pedal strength", "Adjust how strongly pedal input affects the throttle", &|v| format!("x{v}")),
        slider_row(app, "pedal_b", "Brake pedal strength", "Adjust how strongly pedal input affects the brake", &|v| format!("x{v}")),
        switch_row(app, "blinker_cancel", "Indicators cancel themselves", "The bus's script turns the indicator off after a turn; off: it stays on until you turn it off"),
        switch_row(app, "brake_hold", "Keyboard brake stays on", "Keep the brake applied until the throttle is pressed"),
        switch_row(app, "auto_clutch", "Automatic clutch", "Automatically operate the clutch for you"),
        switch_row(app, "momentary_gears", "H-pattern shifter: return to neutral when the gear is released", "For a manual shifter without a neutral button; releasing a gear selects neutral immediately"),
        switch_row(app, "auto_shift", "Automated manual gearbox", "Shift a manual gearbox's gears for you by the engine speed"),
    ]
        .into_iter()
        .flatten()
        .collect();
    controls.splice(0..0, touch_control_rows(app));
    let interface: Vec<(String, String)> = vec![
        pick("language", "Language", "The language of the game's interface"),
        pick("ui_theme", "Interface theme", "The colours used by the game's interface, map and pause menu"),
        pick("units", "Units", "Speeds, distances and temperatures in the game's own texts"),
        pick("time_format", "Time format", ""),
        pick("ui_theme_pack", "Theme pack", "The look of the menus, the panels and the loading screen: openOMSI's own, or one a mod or plugin brings"),
        switch_row(app, "machine_translation", "Translate the remaining texts automatically (offline, downloads 620 MB once)", "Translates texts nobody has translated, on this machine"),
        slider_row(app, "ui_scale", "Game interface size", "The size of the texts, the menu, the timetable and the navigator", &pct),
        switch_row(app, "ui_scale_window", "Interface grows with the window", "On a window taller than 1080p the interface grows with it"),
        slider_row(app, "ui_opacity", "Interface opacity", "How much of the interface's backgrounds shows", &pct),
        switch_row(app, "tooltips", "Name of the button under the mouse", "Shows the name of what the cursor points at"),
        switch_row(app, "notes", "Driving hints", "Why the vehicle does not move, the change due, what a service did: as short notifications"),
        switch_row(app, "notes_driving", "Notes: why the bus does not move", "The handbrake, the engine, a door: what keeps the bus standing").filter(|_| s.notes),
        switch_row(app, "notes_script", "Notes: the bus's own messages", "What the bus's scripts write on the screen, the announcements among them").filter(|_| s.notes),
        switch_row(app, "notes_trip", "Notes: the end of a trip", "The trip's end and the next one").filter(|_| s.notes),
        switch_row(app, "notes_tickets", "Notes: tickets and change", "What a passenger asks for, what they paid and the change due").filter(|_| s.notes),
        switch_row(app, "notes_tickets_right", "Notes: tickets and change on the right", "Keep the ticket and change note in a panel on the right, for head tracking (TrackIR)").filter(|_| s.notes && s.notes_tickets),
        switch_row(app, "chat", "Chat in online games", "Shows the chat of a LAN session"),
        slider_row(app, "chat_size", "Chat size", "The chat's texts on top of the interface size (also Ctrl + the mouse wheel over the chat)", &pct),
        switch_row(app, "name_tags", "Other players' names above their buses", "Shows the names of the other players"),
        switch_row(app, "share_my_bus", "Share my bus with other players", "Players on the server see your bus as it is: its files go to the server, which passes them on. A bus with protected (payware) models, or whose author put a noshare file in its folder, is never sent"),
        Some(button("Remote cockpit", "Open", &app.remote_description(), "remote_panel")),
        Some(opens("Reset all settings...", "Everything but the language, the key bindings and the game folder goes back to how it came", "reset")),
    ]
        .into_iter()
        .flatten()
        .collect();
    let mut pages = vec![
        ("Gameplay", game),
        ("Graphics", graphics),
        ("Display and memory", display),
        ("Sound", sound),
        ("Camera", camera),
        ("Controls", controls),
        ("Interface", interface),
        ("Plugins", plugin_ws_rows(app)),
    ];
    if app.vr_active() && app.player.is_some() {
        let desc = "Navigator position (this bus)";
        let mut rows = vec![
            switch_row(app, "navigator", "Navigator", desc).unwrap(),
            button(
                "Move and rotate with the mouse...",
                "Open",
                desc,
                "vr_nav_edit",
            ),
        ];
        for (id, label) in [
            ("x", "Position right / left"),
            ("y", "Position forward / back"),
            ("z", "Position up / down"),
            ("width", "Display width"),
        ] {
            rows.extend(slider_row(app, &format!("vr_nav_{id}"), label, desc, &cm));
        }
        for (id, label) in [
            ("yaw", "Display rotation"),
            ("tilt", "Display tilt"),
            ("roll", "Display roll"),
        ] {
            rows.extend(slider_row(
                app,
                &format!("vr_nav_{id}"),
                label,
                desc,
                &|v| format!("{v:.0}°"),
            ));
        }
        rows.extend(slider_row(
            app,
            "vr_nav_opacity",
            "Interface opacity",
            desc,
            &pct,
        ));
        rows.push(button(
            "Reset navigator position",
            "Reset",
            desc,
            "vr_nav_reset",
        ));
        pages.push(("VR", rows));
    }
    for (title, rows) in &mut pages {
        *rows = section_option_rows(title, std::mem::take(rows));
    }
    pages
}

fn extend_display_controls(app: &App, enhanced: bool, display: &mut Vec<Option<(String, String)>>) {
    if app.settings.triple.enabled {
        display.extend(triple_rows(app));
    }
    display.extend(display_colour_rows(app, enhanced));
}

/// The post-processing controls are only relevant to the Enhanced renderer.
fn display_colour_rows(app: &App, enhanced: bool) -> Vec<Option<(String, String)>> {
    if !enhanced {
        return Vec::new();
    }
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    vec![
        slider_row(
            app,
            "colour_grade",
            "Colour grading",
            "Enhanced: strength of the automatic colour filter; 0% turns it off",
            &pct,
        ),
        slider_row(
            app,
            "colour_saturation",
            "Colour saturation",
            "Enhanced: colour intensity; 100% keeps the original saturation",
            &pct,
        ),
        slider_row(
            app,
            "colour_contrast",
            "Colour contrast",
            "Enhanced: tone curve contrast; 100% keeps the original contrast",
            &pct,
        ),
        slider_row(
            app,
            "tone_mapping",
            "Tone mapping",
            "Enhanced: choose the curve used to display bright light",
            &|v| {
                omsi_ui::tr(match v.round() as i32 {
                    1 => "Natural",
                    2 => "AgX",
                    3 => "PBR Neutral",
                    _ => "Default",
                })
                .into_owned()
            },
        ),
    ]
}

/// Splice the upscaler and motion-blur rows in. (Edits confirm via the Resume popup.)
fn add_graphics_action_rows(
    app: &App,
    file: &serde_json::Value,
    graphics: &mut Vec<(String, String)>,
) {
    let at = graphics
        .iter()
        .position(|r| r.1 == "sel render_scale")
        .map(|k| k + 1)
        .or_else(|| graphics.iter().position(|r| r.1 == "sel anisotropy"))
        .unwrap_or(graphics.len());
    graphics.splice(at..at, upscaler_rows(app, file));
    // (the driving motion blur and its strength, after the brightness: #3743)
    let at = graphics
        .iter()
        .position(|r| r.1 == "brightness")
        .map_or(graphics.len(), |k| k + 1);
    graphics.splice(at..at, motion_blur_rows(app));
}

/// The Sound page: the volumes, the voices and the bus radio.
fn sound_rows(app: &App, file: &serde_json::Value) -> Vec<(String, String)> {
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    vec![
        slider_row(app, "volume", "Volume", "Set how loud the game should be", &pct),
        slider_row(app, "vol_own_bus", "Own bus", "How loud the bus you drive is: its engine, its drivetrain and its interior", &pct),
        slider_row(app, "vol_radio", "Radio", "How loud the bus radio is, whatever the own bus slider says", &pct),
        slider_row(app, "vol_ai", "Traffic", "How loud the other vehicles are", &pct),
        switch_row(app, "ambient", "Ambience", "The place, the weather, the birds of the season and the town's life, from real recordings"),
        slider_row(app, "vol_ambient", "Ambience volume", "How loud the ambience is", &pct),
        slider_row(app, "vol_scenery", "Surroundings", "How loud the sounds of the scenery are", &pct),
        slider_row(app, "vol_traction", "Traction", "How loud the motor of the bus you drive is (trams and trolleybuses too)", &pct),
        slider_row(app, "vol_announce", "Announcements", "How loud the stop announcements of the bus you drive are", &pct),
        switch_row(app, "doppler", "Doppler effect", "Approaching sounds higher, receding ones lower"),
        switch_row(app, "audio_surround", "5.1 sound (five speakers)", "On a 5.1 system each sound comes from the speakers where it is: a door from the side it opens on, the engine from behind the cab. Two speakers only: off"),
        select_row(file, "pax_voices", "Passenger voices", "What passengers say"),
        switch_row(app, "voice_enabled", "Voice chat in multiplayer", "Hold the nearby (V) or radio (B) key to talk. The microphone is used only while a key is held; nothing is recorded"),
        switch_row(app, "voice_all_off", "Everybody else's voice chat off", "Single players are muted in the player list"),
        switch_row(app, "voice_talker_list", "Show who is talking", "A line for each player you hear"),
        slider_row(app, "voice_volume", "Voices: volume", "How loud the other players' voices are", &pct),
        slider_row(app, "voice_mic_gain", "Microphone gain", "How much your microphone is amplified", &pct),
    ]
        .into_iter()
        .chain(crate::radio::option_rows(app, &pct))
        .flatten()
        .collect()
}

/// The driving motion blur's switch and, while it is on, its strength (#3743).
fn motion_blur_rows(app: &App) -> Vec<(String, String)> {
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    let shown = shown_in_mode(session_mode(app), "driving_motion_blur");
    [
        switch_row(app, "driving_motion_blur", "Driving motion blur", "All graphics modes: the view streaks away from the centre as the player bus gains speed, with the HUD left sharp"),
        slider_row(app, "driving_motion_blur_intensity", "Driving motion blur strength", "", &pct)
            .filter(|_| shown && app.settings.driving_motion_blur),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The tab-axle override is only available for vehicles with three or more physics axles.
pub(crate) fn tag_axle_available(app: &App) -> bool {
    app.player
        .as_ref()
        .and_then(|p| p.vehicle.rigid.as_ref())
        .is_some_and(|rb| {
            rb.wheel_axle
                .iter()
                .copied()
                .max()
                .is_some_and(|last| last >= 2)
        })
}

pub(super) fn world_pages(app: &App) -> Vec<Page> {
    let client = app
        .net
        .lan
        .as_ref()
        .is_some_and(|l| l.role == omsi_net::Role::Client);
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    let mut time: Vec<(String, String)> = Vec::new();
    let mut weather: Vec<(String, String)> = Vec::new();
    let mut climate: Vec<(String, String)> = Vec::new();
    let mut tools: Vec<(String, String)> = Vec::new();
    if !client {
        let t = app.clock.time;
        time.extend(switch_row(
            app,
            "time_sync",
            "Real-time sync",
            "The game follows your device's date and time",
        ));
        if app.real_time_locked() {
            let (d, m) = app.clock.day_month();
            let text = format!(
                "{:04}-{m:02}-{d:02}  {}",
                app.clock.year,
                crate::units::ClockFormat::now().time(t, true)
            );
            time.push((
                row(
                    "Date and time",
                    'i',
                    &text,
                    "Synchronized with the real time",
                    None,
                ),
                "noop".to_string(),
            ));
        } else {
            // the exact time: typed as hours, minutes and seconds
            match app.menus.menu_edit.as_ref() {
                Some(d) => {
                    let mut c: Vec<char> = d.chars().collect();
                    c.resize(6, '_');
                    let typed = format!("{}{}:{}{}:{}{} (24h)", c[0], c[1], c[2], c[3], c[4], c[5]);
                    time.push((
                        row(
                            "Exact time",
                            'E',
                            &typed,
                            "Press Enter to change, Esc to cancel",
                            None,
                        ),
                        "time_edit".to_string(),
                    ));
                }
                None => {
                    let secs = crate::units::ClockFormat::now().time(t, true);
                    time.push((
                        row(
                            "Exact time",
                            'e',
                            &secs,
                            "Change the current time (Press Enter to change)",
                            None,
                        ),
                        "time_edit".to_string(),
                    ));
                }
            }
            time.extend(slider_row(
                app,
                "hour",
                "Hour",
                "Set the hour of the day directly",
                &|v| crate::units::ClockFormat::now().time(v as f64 * 3600.0, false),
            ));
            time.extend(slider_row(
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
                time.push(button(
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
                time.push(button(
                    name,
                    &crate::units::ClockFormat::now().time(secs as f64, false),
                    "Jump to this time of day.",
                    &format!("clock_set {secs}"),
                ));
            }
            // the date: by a day, a week or a month, the time of day kept (the timetable's
            // day, the season and the map's chrono changes follow it as at midnight)
            let (d, m) = app.clock.day_month();
            let date = format!("{:04}-{m:02}-{d:02}", app.clock.year);
            time.push((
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
                time.push(button(
                    name,
                    text,
                    "Move the date.",
                    &format!("clock_shift {secs}"),
                ));
            }
            if let (Some(_), Some(p)) = (app.session.duty.as_ref(), app.player.as_ref()) {
                let d = p.vehicle.host.tt_delay as f64;
                if d.abs() >= 1.0 {
                    let text = format!(
                        "{}{}:{:02}",
                        if d < 0.0 { "-" } else { "+" },
                        (d.abs() / 60.0) as i64,
                        d.abs() as i64 % 60
                    );
                    time.push(button(
                        "On time with the timetable",
                        &text,
                        "Move the clock so that the vehicle is on time",
                        "clock_ontime",
                    ));
                }
            }
            if app.net.lan.is_none() {
                time.extend(slider_row(
                    app,
                    "speed",
                    "Time speed",
                    "How fast the world's clock runs",
                    &|v| format!("x{v}"),
                ));
            }
        }
        weather.extend(switch_row(
            app,
            "metar_sync",
            "METAR sync",
            "The weather follows the real METAR report",
        ));
        if app.net.lan.is_none() {
            weather.extend(switch_row(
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
        weather.push((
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
        weather.push((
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
            weather.push(button(
                "METAR report",
                "Refresh now",
                "Fetch the selected station again without waiting for the next automatic update.",
                "metar_refresh",
            ));
        } else {
            weather.push(button(
                "METAR report",
                "Load once",
                "Load the selected station once without enabling continuous METAR sync.",
                "metar_once",
            ));
        }
        weather.push((
            row(
                "Preset",
                'o',
                &weather_shown(app),
                "A ready-made weather",
                None,
            ),
            "weather".to_string(),
        ));
        if !app.metar_locked() {
            weather.push(button(
                "Custom weather",
                "Edit current",
                "Freeze the weather currently in force and edit it as a custom weather.",
                "weather_custom",
            ));
        }
        // how much of the sky is covered: a slider, as the launcher's panel has it (the five
        // cloud types are the points it runs between)
        weather.extend(slider_row(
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
        weather.extend(slider_row(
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
                (w.precip.first().copied().unwrap_or(0.0).max(0.0) as usize)
                    .min(PRECIP_KINDS.len() - 1)
            })
            .unwrap_or(0);
        weather.push((
            row(
                "Precipitation",
                'o',
                PRECIP_KINDS[kind],
                "Rain or snow.",
                None,
            ),
            "precipkind".to_string(),
        ));
        weather.extend(slider_row(
            app,
            "rain_amt",
            "Precipitation strength",
            "How hard it rains or snows.",
            &pct,
        ));
        weather.extend(slider_row(
            app,
            "wet",
            "Wet roads",
            "How wet the roads are now (they dry in the sun, wet in the rain).",
            &pct,
        ));
        weather.extend(switch_row(
            app,
            "snow_cover",
            "Snow cover",
            "Snow lying on the world and ground.",
        ));
        weather.extend(switch_row(
            app,
            "snow_road",
            "Snow on road",
            "Treat the road surface as snow-covered.",
        ));
        climate.extend(slider_row(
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
        climate.extend(slider_row(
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
        climate.extend(slider_row(
            app,
            "wind_speed",
            "Wind speed",
            "How fast the wind blows; it drives the clouds.",
            &|v| format!("{} m/s", v as i64),
        ));
        climate.extend(slider_row(
            app,
            "wind_dir",
            "Wind direction",
            "The direction of the wind in degrees (0 is north).",
            &|v| format!("{}°", v as i64),
        ));
        // the METAR sync on: only its own rows stay (the weather is the report's)
        if app.metar_locked() {
            weather.retain(|r| {
                matches!(
                    r.1.as_str(),
                    "metar_sync"
                        | "metar_sun_sync"
                        | "metar_src"
                        | "metar_icao_edit"
                        | "metar_refresh"
                )
            });
            climate.clear();
        }
        tools.push(button(
            "Object editor",
            "Open",
            "Place and move objects in the world.",
            "editor",
        ));
    }
    let mut people: Vec<(String, String)> = Vec::new();
    people.extend(slider_row(
        app,
        "traffic",
        "Traffic",
        "How many vehicles drive around the map.",
        &|v| omsi_ui::tr("{n} vehicles").replace("{n}", &(v as i64).to_string()),
    ));
    if !client && app.session.traffic.is_some() {
        people.push(button(
            "Clear AI traffic",
            "Clear",
            "Remove the current AI cars from the road; random traffic will return automatically.",
            "traffic_clear",
        ));
        people.push(button("Set to the time it is now", "Refresh", "Put the timetable buses out again for the time it is now, and the people waiting at the stops anew.", "refresh_now"));
    }
    people.extend(slider_row(
        app,
        "pax",
        "Passengers",
        "How many passengers wait at the stops and ride.",
        &pct,
    ));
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

/// The pages of the settings window `kind` (empty ones left out) and the one shown.
pub(super) fn pages_of(app: &App, kind: &ListKind) -> Option<(Vec<Page>, usize)> {
    let (pages, tab) = match kind {
        ListKind::Options(t) => (options_pages(app), *t),
        ListKind::Vehicle(t) => (vehicle_pages(app), *t),
        ListKind::World(t) => (world_pages(app), *t),
        ListKind::Controls => (vec![("Controls", items(app, kind))], 0),
        ListKind::Keyboard(tab) => (keyboard_pages(app), *tab),
        ListKind::ControllerDevices(_)
        | ListKind::Controller(..)
        | ListKind::ControllerAxis(..)
        | ListKind::ControllerButtonSettings(..) => crate::game_controller_menu::pages(app, kind)?,
        _ => return None,
    };
    let pages: Vec<Page> = pages.into_iter().filter(|p| !p.1.is_empty()).collect();
    let tab = tab.min(pages.len().saturating_sub(1));
    Some((pages, tab))
}

fn shown_in_mode(mode: &str, key: &str) -> bool {
    let mode = crate::settings::graphics_mode(mode);
    match key {
        // (sun shadows are a separate choice in every mode, #2743)
        "ssao" => !matches!(mode, "vanilla" | "enhanced_plus"),
        "detail_textures" | "road_snow" => mode != "vanilla",
        "reflections" => mode != "enhanced_plus",
        // (the road dirt is laid in every picture, Vanilla's too)
        "night_brightness" | "led_glow" | "led_mips" | "mirror_quality" | "cloud_quality"
        | "ground_bump" | "nightmap_glow" | "colour_grade" => {
            matches!(mode, "enhanced" | "enhanced_plus")
        }
        // (the ray-traced picture has its own occlusion)
        "street_light" | "road_glare" => matches!(mode, "enhanced" | "enhanced_plus"),
        // (the traced global illumination needs the ray tracing on)
        "rt_gi" => mode == "enhanced_plus",
        // (OMSI 2's own; the Enhanced sky has a sun of its own)
        "sun_glow" => !matches!(mode, "enhanced" | "enhanced_plus"),
        "ray_tracing" | "light_shadows" | "cloud_shadows" | "light_glow" | "volumetric_fog" => {
            matches!(mode, "enhanced" | "enhanced_plus")
        }
        _ => true,
    }
}

/// Which tab of a window (`kind`: Options, World ...) is the one titled `title` (the first if none is).
pub(crate) fn tab_of(app: &App, kind: ListKind, title: &str) -> usize {
    pages_of(app, &kind)
        .and_then(|(pages, _)| pages.iter().position(|p| p.0 == title))
        .unwrap_or(0)
}

/// The page titles of the settings window last asked for: its kind, whether the VR
/// navigator was offered, when, and the answer (`MenuState::page_titles`).
pub(crate) type TitlesCache = Option<(ListKind, bool, std::time::Instant, (Vec<String>, usize))>;

pub(crate) fn forget_page_titles(app: &App) {
    *app.menus.page_titles.borrow_mut() = None;
}

/// The titles of the pages of an open settings window and the one shown.
///
/// Asked every frame while a window is open, and building the pages is the work of
/// all their rows: the answer is kept for a moment.
pub(crate) fn page_titles(app: &App, kind: &ListKind) -> Option<(Vec<String>, usize)> {
    let vr_nav_available = app.vr_active() && app.player.is_some();
    if let Some(hit) = app
        .menus
        .page_titles
        .borrow()
        .as_ref()
        .filter(|(k, vr, t, _)| {
            k == kind && *vr == vr_nav_available && t.elapsed().as_millis() < 5000
        })
        .map(|(_, _, _, r)| r.clone())
    {
        return Some(hit);
    }
    let (pages, tab) = pages_of(app, kind)?;
    let r = (
        pages.iter().map(|p| p.0.to_string()).collect::<Vec<_>>(),
        tab,
    );
    *app.menus.page_titles.borrow_mut() = Some((
        kind.clone(),
        vr_nav_available,
        std::time::Instant::now(),
        r.clone(),
    ));
    Some(r)
}

#[cfg(test)]
mod tests;

/// The upscaler's rows of the graphics page (after the render scale's): the upscaler, DLSS's
/// or FSR 3's quality and frame generation while one is chosen, FSR 1's quality and
/// sharpening while it is, and DLSS's sharpening while it is.
fn upscaler_rows(app: &App, file: &serde_json::Value) -> Vec<(String, String)> {
    let fsr = app.settings.upscaler == "fsr1";
    let temporal = app.settings.temporal_upscaling().is_some();
    let dlss = app
        .settings
        .temporal_upscaling()
        .is_some_and(|t| t.upscaler == omsi_render::TemporalUpscaler::Dlss);
    let dir = omsi_cfg::upscaler_files::program_dir();
    let offered = !omsi_cfg::upscaler_files::available(&dir).is_empty();
    // (a generator this machine has that runs with the chosen upscaler; Windows' on DirectX 12,
    // which DLSS and FSR 3 take unless Vulkan is chosen)
    let vulkan = cfg!(windows) && app.settings.graphics_api.eq_ignore_ascii_case("vulkan");
    let generation = !vulkan
        && app.settings.temporal_upscaling().is_some_and(|t| {
            omsi_cfg::upscaler_files::wgpu_frame_generation_choices(&dir)
                .into_iter()
                .filter_map(omsi_render::FrameGenerationKind::parse)
                .any(|k| k.takes(t.upscaler))
        });
    let pct = |v: f32| format!("{:.0} %", v * 100.0);
    [
        select_row(file, "upscaler", "Upscaling", omsi_cfg::upscaler_files::menu_help(offered)),
        select_row(file, "upscale_quality", "Upscaling quality", "Native keeps the window's resolution and only smooths the edges; the lower the quality, the smaller the picture is drawn and the higher the frame rate").filter(|_| temporal),
        select_row(file, "frame_generation", "Frame generation", omsi_cfg::upscaler_files::frame_generation_help()).filter(|_| generation),
        select_row(file, "fsr_quality", "FSR quality", &fsr_size(app)).filter(|_| fsr),
        slider_row(app, "fsr_sharpness", "FSR sharpness", "RCAS sharpening strength", &pct).filter(|_| fsr),
        slider_row(app, "dlss_sharpness", "DLSS sharpness", "How much the picture is sharpened after DLSS; 25 % as before", &pct).filter(|_| dlss),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// What FSR 1's quality means now: the size the 3D picture is drawn at, and the window's.
fn fsr_size(app: &App) -> String {
    let sizes = app
        .gfx
        .surface
        .as_ref()
        .zip(app.renderer.as_ref())
        .map(|(sf, r)| {
            (
                (sf.config.width, sf.config.height),
                r.scene_size(sf.config.width, sf.config.height),
            )
        });
    match sizes {
        Some(((ww, wh), (w, h))) => {
            omsi_ui::tr("The 3D picture is drawn at {} and scaled up to {}")
                .replacen("{}", &format!("{w}×{h}"), 1)
                .replacen("{}", &format!("{ww}×{wh}"), 1)
        }
        None => omsi_ui::tr("Internal render resolution").into_owned(),
    }
}

/// Keep all atmospheric controls together after permission and METAR filtering.
fn weather_rows(
    mut weather: Vec<(String, String)>,
    climate: Vec<(String, String)>,
) -> Vec<(String, String)> {
    weather.extend(climate);
    sectioned_rows(
        weather,
        "Live weather",
        &[
            ("weather", "Weather preset and clouds"),
            ("temp", "Temperature and humidity"),
            ("wind_speed", "Wind"),
        ],
    )
}

/// Group the options tabs without changing the settings commands or their order.
fn section_option_rows(title: &str, rows: Vec<(String, String)>) -> Vec<(String, String)> {
    let Some((first, starts)) = omsi_settings_ui::option_sections(title) else {
        return rows;
    };
    sectioned_rows(rows, first, starts)
}

/// Insert display-only headings while preserving every command and its relative order.
fn sectioned_rows(
    rows: Vec<(String, String)>,
    first: &str,
    starts: &[(&str, &str)],
) -> Vec<(String, String)> {
    omsi_settings_ui::sectioned_rows(rows, first, starts, ADJUST)
        .into_iter()
        .flat_map(|(heading, (label, action))| {
            heading
                .into_iter()
                .map(|title| (row(&title, 'i', "", "", None), HEADING.to_string()))
                .chain(std::iter::once((label, action)))
        })
        .collect()
}

#[cfg(test)]
mod pause_weather_tests {
    use super::*;

    #[test]
    fn pause_weather_merges_temperature_humidity_and_wind_without_losing_commands() {
        let weather = vec![button("Preset", "", "", "weather")];
        let climate = ["temp", "humidity", "wind_speed", "wind_dir"]
            .into_iter()
            .map(|id| button(id, "", "", &format!("{id}{ADJUST}")))
            .collect::<Vec<_>>();
        let expected: Vec<_> = weather.iter().chain(&climate).cloned().collect();
        let rows = weather_rows(weather, climate);
        assert_eq!(
            rows.iter()
                .filter(|r| r.1 != HEADING)
                .cloned()
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(rows.iter().filter(|r| r.1 == HEADING).count(), 3);
    }

    #[test]
    fn pause_weather_filtered_climate_adds_no_empty_sections() {
        let rows = weather_rows(vec![button("METAR sync", "", "", "metar_sync")], Vec::new());
        assert_eq!(rows.len(), 2);
        assert!(weather_rows(Vec::new(), Vec::new()).is_empty());
    }

    #[test]
    fn pause_weather_wind_has_traditional_chinese_translation() {
        assert_eq!(
            crate::_rust_i18n_try_translate("zh-tw", "Wind").map(|value| value.into_owned()),
            Some("風".to_string())
        );
    }

    #[test]
    fn interface_theme_settings_have_traditional_chinese_translations() {
        assert_eq!(
            crate::_rust_i18n_try_translate("zh-tw", "Interface theme")
                .map(|value| value.into_owned()),
            Some("介面主題".to_string())
        );
        assert_eq!(
            crate::_rust_i18n_try_translate(
                "zh-tw",
                "The colours used by the game's interface, map and pause menu"
            )
            .map(|value| value.into_owned()),
            Some("遊戲介面、地圖及暫停選單所使用的色彩".to_string())
        );
    }
}

/// The head tracking rows of the camera page: native TrackIR / OpenTrack, a Tobii eye tracker,
/// the sensitivities and the inversions.
fn head_tracking_rows(app: &App, pct: &dyn Fn(f32) -> String) -> Vec<Option<(String, String)>> {
    let s = &app.settings;
    let pick = |key: &str, name: &str, desc: &str| select_row(&settings_file(), key, name, desc);
    vec![
        switch_row(app, "headtrack", "Head tracking (native TrackIR / OpenTrack)", &omsi_ui::tr("Use native TrackIR on Windows, or OpenTrack on UDP port {}")
            .into_owned().replace("{}", &s.head_tracking_port.to_string())),
        // (a Tobii eye tracker read natively: its source, its look at the edges, its smoothing)
        pick("head_tracking_source", "Head tracking with", "Automatic: opentrack while it sends, else a Tobii eye tracker (Windows, with the Tobii Experience installed)").filter(|_| s.head_tracking),
        switch_row(app, "tobii_edges", "Look further at the screen's edges (Tobii)", "A look at the left or right edge of the screen turns the view further that way").filter(|_| s.head_tracking && s.head_tracking_source != "opentrack"),
        slider_row(app, "head_tracking_smoothing", "Smoothing", "Steadies the view against the tracker's trembling; big turns still follow at once (0 %: it only glides between the tracker's poses). For opentrack, choose its Accela filter there", pct).filter(|_| s.head_tracking && s.head_tracking_source != "opentrack"),
        slider_row(app, "head_tracking_dead_zone", "Dead zone", "Head movements smaller than this leave the view where it is, wherever you look", &|v| format!("{v:.2}°")).filter(|_| s.head_tracking && s.head_tracking_source != "opentrack"),
        slider_row(app, "head_tracking_yaw_sens", "TrackIR yaw sensitivity", "Left / right head movement. 100% is 1:1; the low end is deliberately finer.", &|v| format!("{v:.0}%")),
        slider_row(app, "head_tracking_pitch_sens", "TrackIR pitch sensitivity", "Up / down head movement. 100% is 1:1; the low end is deliberately finer.", &|v| format!("{v:.0}%")),
        slider_row(app, "head_tracking_roll_sens", "TrackIR roll sensitivity", "Head tilt. 100% is 1:1; the low end is deliberately finer.", &|v| format!("{v:.0}%")),
        slider_row(app, "head_tracking_x_sens", "TrackIR X sensitivity", "Move your head left / right. 100% is 1:1; the low end is deliberately finer.", &|v| format!("{v:.0}%")),
        slider_row(app, "head_tracking_y_sens", "TrackIR Y sensitivity", "Move your head up / down. 100% is 1:1; the low end is deliberately finer.", &|v| format!("{v:.0}%")),
        slider_row(app, "head_tracking_z_sens", "TrackIR Z sensitivity", "Move your head forward / back. 100% is 1:1; the low end is deliberately finer.", &|v| format!("{v:.0}%")),
        switch_row(app, "head_tracking_invert_yaw", "Invert TrackIR yaw", "Reverse left / right head rotation"),
        switch_row(app, "head_tracking_invert_pitch", "Invert TrackIR pitch", "Reverse up / down head rotation"),
        switch_row(app, "head_tracking_invert_roll", "Invert TrackIR roll", "Reverse head tilt"),
        switch_row(app, "head_tracking_invert_x", "Invert TrackIR X", "Reverse left / right head movement"),
        switch_row(app, "head_tracking_invert_y", "Invert TrackIR Y", "Reverse up / down head movement"),
        switch_row(app, "head_tracking_invert_z", "Invert TrackIR Z", "Reverse forward / back head movement"),
    ]
}

fn hud_safe_area_row(app: &App) -> Option<(String, String)> {
    switch_row(
        app,
        "hud_safe_area",
        "16:9 HUD safe area",
        "Centre the interface in a 16:9 area in very wide windows; off: OMSI 2's edge-to-edge layout",
    )
    .filter(|_| !crate::platform::MOBILE)
}

fn triple_rows(app: &App) -> Vec<Option<(String, String)>> {
    vec![
        switch_row(
            app,
            "triple_hud_center",
            "HUD on centre screen",
            "Keep the navigator, menus and information on the centre screen",
        ),
        switch_row(
            app,
            "triple_span",
            "Span three monitors at startup",
            "Borderless across three equal monitors in one horizontal row; restart required",
        ),
        slider_row(
            app,
            "triple_width_mm",
            "Visible panel width",
            "Width of one screen without its frame",
            &|v| format!("{v:.0} mm"),
        ),
        slider_row(
            app,
            "triple_distance_mm",
            "Eye distance",
            "Eye to the centre screen",
            &|v| format!("{v:.0} mm"),
        ),
        slider_row(
            app,
            "triple_bezel_mm",
            "Frame width at each join",
            "Combined width of both adjacent frames",
            &|v| format!("{v:.0} mm"),
        ),
        slider_row(
            app,
            "triple_left_angle_deg",
            "Left screen angle",
            "Inward angle from a flat row",
            &|v| format!("{v:.0}°"),
        ),
        slider_row(
            app,
            "triple_right_angle_deg",
            "Right screen angle",
            "Inward angle from a flat row",
            &|v| format!("{v:.0}°"),
        ),
        slider_row(
            app,
            "triple_eye_height_mm",
            "Eye above screen centre",
            "Vertical eye offset",
            &|v| format!("{v:.0} mm"),
        ),
    ]
}

fn touch_control_rows(app: &App) -> Vec<(String, String)> {
    if !crate::platform::MOBILE && !app.input.touch.enabled {
        return Vec::new();
    }
    let mut rows: Vec<_> = [
        switch_row(
            app,
            "touch_steer_calm",
            "Calmer screen wheel at speed",
            "The screen wheel and tilt steering turn the bus less the faster it goes",
        ),
        switch_row(
            app,
            "touch_classic_wheel",
            "Older screen wheel",
            "The wheel drawn as before, with the horn as a button beside it",
        ),
        switch_row(
            app,
            "touch_classic_pedals",
            "Older screen pedals",
            "The pedals drawn as before",
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    if app.player.is_some() {
        rows.push(button("Arrange the controls", "Open", "Move the screen controls, change their size, take them off or add the cab panel's buttons", "touch_edit"));
    }
    rows
}

fn touch_camera_rows(app: &App) -> Vec<(String, String)> {
    if !crate::platform::MOBILE && !app.input.touch.enabled {
        return Vec::new();
    }
    [
        switch_row(
            app,
            "touch_camera_drag",
            "Drag to turn the mobile camera",
            "",
        ),
        switch_row(app, "touch_camera_arrows", "Mobile camera arrows", ""),
        switch_row(
            app,
            "touch_camera_return",
            "Return camera when releasing an arrow",
            "",
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}
