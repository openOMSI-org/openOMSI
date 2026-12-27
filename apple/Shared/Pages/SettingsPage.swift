import SwiftUI

/// The Settings page: the game's settings file (`settings.cfg`), every change saved at once,
/// in the tabs and with the choices of the game's launcher (`launcher/pages.rs`). What a
/// system cannot have is left out there (a window size on an iPhone, VR on a Mac, the
/// updater of an App Store build).
struct SettingsPage: View {
    @Environment(LauncherStore.self) private var store
    @State private var tab = "graphics"
    @State private var languages: [(String, String)] = []
    /// The page's width: two columns of cards where there is room for them.
    @State private var width: CGFloat = 1000
    @State private var confirmReset = false

    private var phone: Bool { store.platform == "ios" }
    private var store_build: Bool { store.storeBuild }

    var body: some View {
        PageScroll("Settings", subtitle: "Every change is saved at once; the game reads them when it starts.") {
            UnderlineTabs(items: [("graphics", "Graphics"), ("driving", "Driving"), ("camera", "Camera"), ("sound", "Sound"), ("gameplay", "Gameplay"), ("general", "General")], selection: $tab)
            columns
        }
        .onAppear {
            if languages.isEmpty, let l = try? JSONSerialization.jsonObject(with: Bridge.call("languages")) as? [[String: Any]] {
                languages = l.compactMap { d in (d["code"] as? String).map { ($0, d["name"] as? String ?? $0) } }
            }
        }
    }

    /// Two columns of cards side by side where there is room (as the desktop launcher's
    /// settings grid), one under the other where there is not.
    @ViewBuilder
    private var columns: some View {
        Group {
            if width >= 820 {
                HStack(alignment: .top, spacing: 20) {
                    left.frame(maxWidth: .infinity)
                    right.frame(maxWidth: .infinity)
                }
            } else {
                VStack(spacing: 20) { left; right }
            }
        }
        .frame(maxWidth: .infinity)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .id(tab)
    }

    @ViewBuilder
    private var left: some View {
        switch tab {
        case "graphics": graphics
        case "driving": driving
        case "camera": camera
        case "sound": sound
        case "gameplay": passengers
        default: interface
        }
    }

    @ViewBuilder
    private var right: some View {
        switch tab {
        case "graphics": display
        case "driving": controllers
        case "camera": outside
        case "sound": radio
        case "gameplay": simulation
        default: updates
        }
    }

    private func patch(_ values: [String: Any]) {
        store.act("settings", ["values": values])
    }

    private func openControls() {
        store.page = .controls
        store.phoneTab = "more"
        store.phoneMore = .controls
    }

    private func button(_ label: LocalizedStringKey, _ icon: String, _ action: @escaping () -> Void) -> some View {
        HStack {
            Button(action: action) { Label(label, systemImage: icon) }.buttonStyle(.secondary)
            Spacer()
        }
    }

    private func note(_ text: LocalizedStringKey) -> some View {
        Text(text).font(.inter(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
    }

    // --- graphics --------------------------------------------------------------------------

    private var graphics: some View {
        let mode = store.setting("graphics")?.string ?? "vanilla_plus"
        let classic = mode == "vanilla"
        let enhanced = mode.hasPrefix("enhanced")
        // (Real-Time Ray Tracing is a switch of Enhanced; a file of the days of Enhanced+ names it as a mode)
        let traced = enhanced && (mode == "enhanced_plus" || store.flag("ray_tracing", false))
        // (the upscalers this machine has beside the two that are always there: Apple MetalFX
        // on a Mac; one at work takes the place of the anti-aliasing and the render scale)
        let temporal = Choices.temporal(store.setting("temporal_upscalers"))
        let temporalOn = temporal.contains { $0.0 == store.setting("upscaler")?.string } && !store.flag("triple_screen")
        let generators = Choices.temporal(store.setting("frame_generation_choices"))
        let generationOn = temporalOn && generators.contains { $0.0 == store.setting("upscaler")?.string }
        return Card("Graphics") {
            SettingSelect(label: "Graphics", key: "graphics", options: Choices.graphics)
            if enhanced {
                SettingToggle(label: "Real-Time Ray Tracing", key: "ray_tracing", fallback: false)
            }
            if traced {
                SettingToggle(label: "Ray-traced global illumination (experimental)", key: "rt_gi", help: "With Real-Time Ray Tracing: the light the surfaces round a point send back to it - a sunlit road brightening a wall, a red bus tinting the pavement, the light through the windows filling the saloon; traced at half size and gathered over a few frames, so it can lag or shimmer in motion")
            }
            AutoSetupBlock()
            PresetRow(mode: mode)
            OptimiseBlock()
            if !temporalOn {
                SettingSelect(label: "Anti-aliasing", key: "msaa", options: Choices.msaa, heavy: { $0 == "8" && !traced })
            }
            SettingSelect(label: "Upscaling", key: "upscaler", options: Choices.upscaler + temporal, help: temporal.isEmpty ? nil : "Standard Catmull-Rom or AMD FSR 1 change at once; Apple MetalFX takes the place of the anti-aliasing and the render scale, from the next start")
            if temporalOn {
                SettingSelect(label: "Upscaling quality", key: "upscale_quality", options: Choices.upscaleQuality, help: "Native keeps the window's resolution and only smooths the edges; the lower the quality, the smaller the picture is drawn and the higher the frame rate", fallback: "quality")
            }
            if generationOn {
                SettingSelect(label: "Frame generation", key: "frame_generation", options: [("off", "Off")] + generators, help: "Shows a generated frame between every two drawn ones: smoother motion for a little more input lag. Needs Apple MetalFX upscaling and works best from 30 drawn frames a second; with V-sync the game draws half the display's rate", fallback: "off")
            }
            if store.setting("upscaler")?.string == "fsr1" {
                SettingSelect(label: "FSR quality", key: "fsr_quality", options: [("ultra", "Ultra Quality (77%)"), ("quality", "Quality (67%)"), ("balanced", "Balanced (59%)"), ("performance", "Performance (50%)"), ("auto", "Automatic (keeps the frame rate)"), ("custom", "Use render scale")])
                SettingSlider(label: "FSR sharpness", key: "fsr_sharpness", range: 0 ... 1, step: 0.05, fallback: 0.8) { "\(Int($0 * 100))%" }
            }
            if !temporalOn {
                SettingSelect(label: "Render scale", key: "render_scale", options: Choices.renderScale)
            }
            SettingSelect(label: "Anisotropic", key: "anisotropy", options: Choices.anisotropy)
            SettingToggle(label: "Sun shadows", key: "shadows", fallback: true, help: "All graphics modes: the sun's shadows, drawn or ray-traced; independent of the quality preset")
            if !classic {
                SettingSelect(label: "Shadow map", key: "shadow_size", options: Choices.shadowSize)
                if !traced {
                    SettingToggle(label: "Ambient occlusion", key: "ssao", fallback: true)
                    if store.flag("ssao", true) {
                        SettingToggle(label: "Lightweight ambient occlusion (SSAO)", key: "ssao_cheap", fallback: false, help: "Takes effect when the game starts the next time")
                    }
                }
                SettingSelect(label: "Shadows cast by", key: "shadow_casters", options: [("all", "Every solid mesh"), ("omsi", "[shadow] meshes, as OMSI")])
                if store.flag("shadows", true) {
                    SettingSelect(label: "Shadow distance", key: "shadow_distance", options: [("normal", "Normal"), ("far", "Far"), ("farthest", "Farthest")], help: "How far cars, trees and smaller things cast shadows: Normal 140 m, Far and Farthest up to 700 m (coarser there, and a little slower)", fallback: "normal")
                }
                SettingToggle(label: "Detail texturing up close", key: "detail_textures", fallback: true)
            }
            SettingSlider(label: "Brightness", key: "brightness", range: 0 ... 2, step: 0.05, fallback: 1) { String(format: "%.0f %%", $0 * 100) }
            if enhanced {
                SettingToggle(label: "Ground bump from texture", key: "ground_bump", fallback: false)
                SettingSlider(label: "Night brightness", key: "night_brightness", range: 0 ... 3, step: 0.25, fallback: 0) { $0 < 0.01 ? off : String(format: "+%.2f", $0) }
                SettingSlider(label: "Nightmap glow", key: "nightmap_glow", range: 0 ... 4, step: 0.25, fallback: 0) { $0 < 0.01 ? off : String(format: "%.2f", $0) }
                SettingSlider(label: "LED glow", key: "led_glow", range: 0 ... 15, step: 1, fallback: 6) { $0 < 0.5 ? off : "\(Int($0))" }
                SettingSlider(label: "LED mip strength", key: "led_mips", range: 0 ... 4, step: 0.05, fallback: 1.3) { $0 < 0.005 ? off : String(format: "%.2f", $0) }
            }
            SettingToggle(label: "OMSI's shadow meshes (under vehicles)", key: "shadow_blobs", fallback: true)
            if !traced { SettingSlider(label: "Reflective objects reflect", key: "reflections", range: 0 ... 1, step: 0.05, fallback: 1) { $0 < 0.005 ? off : pct($0) } }
            if enhanced {
                SettingSlider(label: "Road glare", key: "road_glare", range: 0 ... 2, step: 0.05, fallback: 1, help: "Enhanced: highlights of the sun, the headlights and the street lamps on roads and ground; 100% keeps the original appearance.") { pct($0) }
            }
            SettingSlider(label: "Traffic headlight brightness", key: "traffic_headlights", range: 0 ... 2, step: 0.05, fallback: 1, help: "All graphics modes: other vehicles' white headlamp glow and beam illumination on the road; does not change the player bus or street lamps.") { pct($0) }
            SettingToggle(label: "Clouds", key: "clouds", fallback: true)
            if enhanced && store.flag("clouds", true) {
                SettingSelect(label: "Cloud quality", key: "cloud_quality", options: Choices.cloudQuality)
            }
            SettingSelect(label: "Rain quality", key: "rain_quality", options: Choices.rainQuality)
            if enhanced && !traced {
                SettingSelect(label: "Street light", key: "street_light", options: Choices.lightMode)
            }
            if enhanced {
                SettingSelect(label: "Light has shadows", key: "light_shadows", options: Choices.lightShadows)
                SettingToggle(label: "Cloud shadows and light shafts", key: "cloud_shadows", fallback: true)
                SettingToggle(label: "Glow of lights", key: "light_glow", fallback: true)
                SettingToggle(label: "Volumetric fog", key: "volumetric_fog", fallback: true)
            }
            SettingSelect(label: "Vehicle smoke", key: "vehicle_smoke", options: [("all", "All vehicles"), ("player", "Player only"), ("off", "Off")], help: "Controls the vehicles' smoke particles, not scenery effects or glowing particles.")
            if (store.setting("reflections")?.double ?? 1) > 0.005 {
                SettingSelect(label: enhanced ? "Real-Time Reflections" : "Puddles", key: "puddles", options: Choices.puddles)
            }
            SettingToggle(label: "Lights on in a downpour", key: "rain_lights", fallback: true, help: "By day in a heavy rain some of the houses' windows are lit, as it gets dark enough to switch the light on")
            SettingToggle(label: "Frosted windows", key: "window_frost", fallback: false, help: "In freezing weather the bus's panes grow a white film where the rain drops would be; a warm cabin and the defroster clear it again")
            SettingToggle(label: "Windy trees", key: "windy_trees", fallback: true)
            SettingToggle(label: "Twinkling stars", key: "stars_twinkle", fallback: true, help: "On clear dark nights the stars twinkle and now and then a shooting star crosses the sky (Enhanced graphics)")
            if !enhanced {
                SettingToggle(label: "Sun glow", key: "sun_glow", fallback: true, help: "Vanilla and Vanilla+: the glow and the star round the sun while it is in sight, as in OMSI 2")
            }
            SettingToggle(label: "Detailed trees", key: "detailed_trees", fallback: true, help: "Close up, the trees' leaf pictures no longer show as streaks seen from the side, and their crowns get shade; costs a little graphics time")
            SettingToggle(label: "Road dirt on the vehicles", key: "procedural_dirt", fallback: true, help: "The vehicles gather road dirt where it lands - spray behind the wheels and on the lower sides on wet roads, film on the back, dust when dry, slush in winter - and the rain washes it; off: the bus's own dirt, as in OMSI 2")
            if !classic {
                SettingToggle(label: "Built-up snow on roads and roofs", key: "road_snow", fallback: false, help: "While it snows, snow builds up on the roads and on the vehicles' roofs, with ruts and tyre tracks, and thaws again; off: the weather's own snow on road, as in OMSI 2")
            }
        }
    }

    private var display: some View {
        let enhanced = (store.setting("graphics")?.string ?? "vanilla_plus").hasPrefix("enhanced")
        let mirrors = store.setting("mirror_size")?.string ?? "256"
        return Card("Display") {
            if !phone {
                SettingToggle(label: "Fullscreen", key: "fullscreen")
                SettingSelect(label: "Window size", key: "resolution", options: [("auto", "Automatic"), ("1280x720", "1280 x 720"), ("1280x800", "1280 x 800 (Steam Deck)"), ("1366x768", "1366 x 768"), ("1600x900", "1600 x 900"), ("1920x1080", "1920 x 1080"), ("1920x1200", "1920 x 1200"), ("2560x1440", "2560 x 1440"), ("3440x1440", "3440 x 1440 (21:9)"), ("3840x2160", "3840 x 2160"), ("5120x1440", "5120 x 1440 (32:9)")])
                SettingToggle(label: "16:9 HUD safe area", key: "hud_safe_area", help: "Centre the interface in a 16:9 area in very wide windows; off: OMSI 2's interface, anchored to the window edges")
                SettingToggle(label: "V-sync", key: "vsync", fallback: true)
            }
            SettingToggle(label: "Simulation on its own thread", key: "sim_thread")
            SettingSelect(label: "Minimum frame rate", key: "min_fps", options: Choices.minFps)
            SettingSelect(label: "Frame limit", key: "max_fps", options: phone ? [("0", "Screen refresh rate"), ("30", "30 fps"), ("45", "45 fps"), ("60", "60 fps"), ("120", "120 fps (ProMotion)")] : Choices.maxFps)
            if enhanced {
                SectionTitle("Colour grading").padding(.top, 8)
                SettingSlider(label: "Colour grading", key: "colour_grade", range: 0 ... 1, step: 0.05, fallback: 1) { pct($0) }
                SettingSlider(label: "Colour saturation", key: "colour_saturation", range: 0 ... 2, step: 0.05, fallback: 1) { pct($0) }
                SettingSlider(label: "Colour contrast", key: "colour_contrast", range: 0.5 ... 1.5, step: 0.05, fallback: 1) { pct($0) }
                SettingSlider(label: "Tone mapping", key: "tone_mapping", range: 0 ... 3, step: 1, fallback: 0) { ["Default", "Natural", "AgX", "PBR Neutral"][max(0, min(3, Int($0.rounded())))] }
            }
            SectionTitle("World & memory").padding(.top, 8)
            SettingSelect(label: "View distance", key: "view_distance", options: Choices.viewDistance, heavy: { (Double($0) ?? 0) >= 2000 })
            SettingSelect(label: "Object distance", key: "max_obj_dist", options: Choices.objectDistance, heavy: { (Double($0) ?? 0) >= 1500 })
            SettingSelect(label: "Small objects", key: "min_obj_size", options: Choices.smallObjects)
            SettingSelect(label: "Object complexity", key: "object_complexity", options: Choices.objectComplexity, help: "Fewer decorative objects for slower PCs, as in OMSI 2: leaves out what the map and the objects mark as less important. Roads, stops and signals always stay. From the next start", fallback: "3")
            SettingSelect(label: "Mirrors", key: "mirror_size", options: Choices.mirrorSize)
            SettingSelect(label: "Bus mirror refresh", key: "mirror_refresh", options: Choices.mirrorRefresh, fallback: "full", heavy: { $0 == "every" && mirrors != "0" })
            if phone {
                SettingSelect(label: "Light mode for slower phones", key: "light_mode", options: Choices.lightMode, fallback: "auto")
            }
            if enhanced {
                SettingSelect(label: "Mirror quality", key: "mirror_quality", options: Choices.mirrorQuality)
            }
            SettingToggle(label: "Mirror panels every frame", key: "mirror_hud_every_frame")
            SettingToggle(label: "Mirror panels with the indicators", key: "mirror_hud_blinkers", help: "The mirror panels in the cab (Ctrl+M) appear only while an indicator flashes: the left one shows the left mirror, the right one the right mirror, the hazard lights all of them")
            SettingToggle(label: "Shadows in the mirrors", key: "mirror_shadows")
            SettingToggle(label: "Smoke and spray in the mirrors", key: "mirror_particles")
            SettingSelect(label: "Video memory", key: "video_memory", options: [("0", "Automatic"), ("1000", "1 GB"), ("1500", "1.5 GB"), ("2000", "2 GB"), ("3000", "3 GB"), ("4000", "4 GB"), ("6000", "6 GB"), ("8000", "8 GB"), ("12000", "12 GB"), ("16000", "16 GB")], help: "Everything the game keeps on the graphics card: textures, models and the picture itself. Automatic is nine tenths of the card.")
            SettingToggle(label: "Lower texture quality to save video memory", key: "texture_vram_saver", fallback: false, help: "On: when the graphics card runs short of memory, textures are made blurrier to make room. Turning it on can avoid running out of video memory on small graphics cards, at the cost of blurry textures. Off: textures near you always keep their full quality; only those far away are made smaller when the card is full.")
            SettingToggle(label: "Compress textures on loading", key: "texture_compression", fallback: true)
            SettingToggle(label: "GPU texture compression (BC/ASTC/ETC2)", key: "gpu_texture_compression", fallback: true)
            SectionTitle("Profiles").padding(.top, 8)
            GraphicsProfiles()
        }
    }

    // --- driving ---------------------------------------------------------------------------

    private var driving: some View {
        Card("Keyboard & mouse") {
            if phone {
                SectionTitle("Touch controls")
                SettingSelect(label: "Door buttons", key: "touch_door_mode", options: [("standard", "Standard (physical doors)"), ("direct", "Direct OMSI triggers")])
                SettingSlider(label: "Pedal length", key: "touch_pedal_length", range: 0.8 ... 1.6, step: 0.05, fallback: 1, round: 0.01) { pct($0) }
                SettingSlider(label: "Pedal rest zone (a finger at the foot presses nothing)", key: "touch_pedal_deadzone", range: 0 ... 0.4, step: 0.01, fallback: 0.15, round: 0.01) { pct($0) }
                SettingToggle(label: "Older screen wheel", key: "touch_classic_wheel")
                SettingToggle(label: "Older screen pedals", key: "touch_classic_pedals")
                SettingToggle(label: "Hide the touch controls while a gamepad is used", key: "touch_hide_with_pad", fallback: true)
                SectionTitle("Keyboard & mouse").padding(.top, 8)
            }
            SettingSelect(label: "Driving keys", key: "drive_keys", options: [("omsi", "Custom controls (Controls page)"), ("simple", "W A S D + arrows"), ("wasd", "W A S D only"), ("arrows", "Arrow keys only")], fallback: "simple")
            SettingToggle(label: "Steering linearity (keys at OMSI's steady pace)", key: "steering_linear")
            SettingToggle(label: "Old Steering (the wheel stays, turn it back yourself)", key: "old_steering")
            SettingToggle(label: "Dynamic steering (slower keys at speed, OMSI's redSteerSpd)", key: "red_steer_spd")
            if !phone {
                SettingSlider(label: "Mouse steering sensitivity (O)", key: "mouse_sens", range: 0.1 ... 3, step: 0.05, fallback: 1, round: 0.01) { omsiPct($0) }
                SettingSlider(label: "Mouse pedal strength", key: "mouse_pedal_strength", range: 0.5 ... 2, step: 0.05, fallback: 1, round: 0.01) { omsiPct($0) }
                SettingToggle(label: "Smooth mouse steering (off: the wheel follows the cursor at once, as in OMSI)", key: "mouse_smooth", fallback: true)
                SettingToggle(label: "The mouse works the pedals", key: "mouse_pedals", fallback: true, help: "Up the throttle, down the brake, as in OMSI; off: the mouse only steers, the pedals stay on the keys")
                SettingToggle(label: "Hold the cursor while the mouse steers (off: the system's crosshair, kept inside the window whose edges are the lock; Windows, Linux)", key: "mouse_hold", fallback: true)
                SettingToggle(label: "A right click ends the mouse steering (as in OMSI)", key: "mouse_right_off")
            }
            SettingToggle(label: "Indicators cancel themselves (as the bus's script does)", key: "blinker_cancel", fallback: true)
            SettingToggle(label: "The keyboard brake stays on until the throttle (as in OMSI)", key: "brake_hold", fallback: true)
            SettingSlider(label: "Pedal keys speed (100 % = OMSI)", key: "key_pedal_speed", range: 0.25 ... 2, step: 0.05, fallback: 1, round: 0.01) { omsiPct($0) }
            SettingToggle(label: "Automatic clutch (manual gearboxes)", key: "auto_clutch", fallback: true)
            SettingToggle(label: "Automated manual gearbox (shifts a manual gearbox for you by the engine speed)", key: "auto_shift")
            button("Change the keys", "keyboard", openControls)
        }
    }

    private var controllers: some View {
        Card("Game controllers") {
            if !phone { button("Set up a wheel or pedals", "gamecontroller", openControls) }
            SectionTitle("Wheel and pedals")
            SettingSlider(label: "Wheel rotation", key: "wheel_range", range: 180 ... 1800, step: 30, fallback: 900, round: 1) { deg($0) }
            if !phone {
                SettingSlider(label: "Full lock at", key: "wheel_lock", range: 0 ... 1800, step: 30, fallback: 0, round: 1, zeroBelow: 45) { $0 == 1 ? "1:1" : $0 < 45 ? "OMSI" : deg($0) }
                SettingSlider(label: "Cab wheel rotation", key: "cab_wheel_rotation", range: 0 ... 1800, step: 30, fallback: 0, round: 1, zeroBelow: 90) { $0 < 90 ? String(localized: "Automatic") : deg($0) }
                SettingSlider(label: "Throttle pedal strength", key: "pedal_throttle", range: 0.5 ... 2, step: 0.05, fallback: 1, round: 0.01) { pedal($0) }
                SettingSlider(label: "Brake pedal strength", key: "pedal_brake", range: 0.5 ... 2, step: 0.05, fallback: 1, round: 0.01) { pedal($0) }
            }
            SettingToggle(label: "H-pattern shifter: return to neutral when the gear is released", key: "momentary_gears")
            if !phone {
                SettingToggle(label: "Arrow keys switch the cameras with a wheel too (no glance)", key: "arrows_switch_cams", fallback: false)
                if !store.flag("arrows_switch_cams") {
                    SettingToggle(label: "The arrows' view stays", key: "arrow_look_stays", fallback: true, help: "With a wheel and the arrows turning the head (Arrows switch the cameras off): the view stays where they leave it, as with the mouse, instead of coming back to the road")
                }
                SettingToggle(label: "Keep driving in the background", key: "ctrl_background")
            }
            SectionTitle("Gamepad").padding(.top, 8)
            SettingSelect(label: "Gamepad type", key: "pad_type", options: [("auto", "Automatic"), ("xbox", "Xbox"), ("ps4", "PlayStation 4"), ("ps5", "PlayStation 5")])
            SettingToggle(label: "Default gamepad buttons (indicators, doors, views, gears, menu, pause)", key: "pad_buttons", fallback: true)
            SettingSlider(label: "Stick steering speed", key: "pad_steer_speed", range: 0.8 ... 5, step: 0.1, fallback: 2, round: 0.1) { String(format: "%.1f s", $0) }
            SettingSlider(label: "Stick steering smoothing", key: "pad_steer_smooth", range: 0 ... 300, step: 10, fallback: 120, round: 1) { offMs($0) }
            SettingSlider(label: "Stick dead zone", key: "pad_deadzone", range: 0 ... 0.4, step: 0.01, fallback: 0.08, round: 0.01) { String(format: "%.0f %%", $0 * 100) }
            SettingToggle(label: "Stick steers like a wheel (a wheel seen as a gamepad)", key: "pad_steer_linear")
            SectionTitle("Force feedback").padding(.top, 8)
            SettingToggle(label: "Force feedback and vibration", key: "ff_enabled", fallback: true)
            SettingToggle(label: "Invert force feedback by default", key: "ff_invert")
            if !phone { note("Wheels with a saved direction use their own setting under Controls → Game controllers.") }
            SettingSlider(label: "Road texture vibration", key: "ff_road_vib", range: 0 ... 4, step: 0.05, fallback: 1) { vibration($0) }
            SettingSlider(label: "Impact vibration", key: "ff_impact_vib", range: 0 ... 4, step: 0.05, fallback: 1) { vibration($0) }
            SettingSlider(label: "Engine vibration", key: "ff_engine_vib", range: 0 ... 4, step: 0.05, fallback: 1) { vibration($0) }
            SettingSlider(label: "Vibration fade-out", key: "ff_fade", range: 0 ... 1.5, step: 0.05, fallback: 0.28, round: 0.01) { $0 < 0.01 ? off : "\(Int(($0 * 1000).rounded())) ms" }
            button("Reset wheel settings", "arrow.counterclockwise") {
                patch(["wheel_range": 900, "wheel_lock": 0, "cab_wheel_rotation": 0, "ff_invert": false, "ff_enabled": true, "ff_road_vib": 1, "ff_impact_vib": 1, "ff_engine_vib": 1, "ff_fade": 0.28])
            }
        }
    }

    // --- camera ----------------------------------------------------------------------------

    private var camera: some View {
        let fovKey = !phone && store.flag("triple_screen") ? "triple_fov_deg" : "fov"
        return Card("Driver's view") {
            SectionTitle("Seat position")
            SettingSlider(label: "Seat forward / back", key: "seat_y", range: -0.6 ... 0.6, step: 0.01, fallback: 0, round: 0.01) { signed($0 * 100, " cm") }
            SettingSlider(label: "Seat up / down", key: "seat_z", range: -0.6 ... 0.6, step: 0.01, fallback: 0, round: 0.01) { signed($0 * 100, " cm") }
            SettingSlider(label: "Seat right / left", key: "seat_x", range: -0.6 ... 0.6, step: 0.01, fallback: 0, round: 0.01) { signed($0 * 100, " cm") }
            SettingSlider(label: "Head pitch", key: "seat_pitch_deg", range: -45 ... 45, step: 1, fallback: 0, round: 1) { signed($0, "°") }
            button("Reset the seat position", "arrow.counterclockwise") { patch(["seat_x": 0, "seat_y": 0, "seat_z": 0, "seat_pitch_deg": 0]) }
            SettingSlider(label: "Field of view", key: fovKey, range: 0 ... 120, step: 1, fallback: 0, round: 1, zeroBelow: 20) { $0 < 20 ? String(localized: "Default") : deg($0) }
                .id(fovKey)
            SettingSlider(label: "Mouse look sensitivity", key: "look_sens", range: 0.1 ... 2, step: 0.05, fallback: 1, round: 0.01) { omsiPct($0) }
            SettingToggle(label: "Right stick turns the view", key: "right_stick_look", fallback: true)
            SettingSlider(label: "Smooth the mouse look", key: "look_smoothing_ms", range: 0 ... 200, step: 10, fallback: 0, round: 1) { offMs($0) }
            SectionTitle("A head at rest").padding(.top, 8)
            SettingSlider(label: "Head sway at a standstill", key: "head_idle", range: 0 ... 1, step: 0.05, fallback: 0, round: 0.01) { $0 <= 0 ? off : pct($0) }
            SettingSlider(label: "Sway pace", key: "head_idle_pace", range: 0.5 ... 2, step: 0.05, fallback: 1, round: 0.01) { pct($0) }
            SettingToggle(label: "Driver's view turns with the steering", key: "steer_look")
            SettingSlider(label: "Steering view angle", key: "steer_look_angle", range: 0 ... 60, step: 1, fallback: 30) { deg($0) }
            SettingSlider(label: "Steering view response", key: "steer_look_response", range: 0.05 ... 1, step: 0.05, fallback: 0.25) { String(format: "%.0f ms", $0 * 1000) }
            SettingToggle(label: "Head moves with the bus", key: "head_movement", fallback: true)
            SettingToggle(label: "Camera glides between viewpoints", key: "driverview_smooth", fallback: true)
            SettingToggle(label: "Driver's hands in the cab view", key: "hands_in_cab")
            SettingToggle(label: "Driver's body in the cab view", key: "body_in_cab", help: "Shows the driver's body below you in the driver's view, only the head hidden; the interior mirror then shows him without his head")
            SettingSlider(label: "Cab wheel shake", key: "cab_wheel_shake", range: 0 ... 2, step: 0.1, fallback: 0, round: 0.01, help: "How much the steering wheel in the cab shakes with the road's jolts and the bus's own shaking - what a force feedback wheel would let you feel, for steering with the mouse, the keys or a wheel without a motor") { $0 <= 0 ? off : pct($0) }
            SettingToggle(label: "Driver sits as in OMSI 2", key: "driver_like_omsi")
            if !phone {
                SettingToggle(label: "Right mouse button turns the view, Shift+right zooms (off: right zooms as in OMSI, the wheel button turns)", key: "alt_view", fallback: true)
            }
            SettingSelect(label: "Mirror panels on the screen", key: "mirror_hud", options: [("0", "Off"), ("2", "Left mirror"), ("1", "Right mirror"), ("3", "Left and right"), ("7", "Left, right and front")])
            if !phone {
                SettingToggle(label: "Precision mouse zoom (FOV curve instead of the linear way)", key: "precision_zoom")
                SettingSlider(label: "Zoom on a key", key: "zoom_hold_amount", range: 0.2 ... 0.8, step: 0.05, fallback: 0.5) { String(format: "%.2f", 1 / max($0, 0.15)).replacingOccurrences(of: #"\.?0+$"#, with: "", options: .regularExpression) + "x" }
                SettingToggle(label: "Zoom key stays", key: "zoom_hold_latch", help: "One press zooms in, the next zooms out; off: only while the key is held")
            }
            SettingToggle(label: "Draw other players' buses in less detail when far away", key: "others_detail", help: "Multiplayer: beyond 120 m, and whenever the frame rate is under 20, other players' buses keep their body but lose the driver figures and destination displays nobody reads from there; they come back in full over 26 fps")
            if !phone {
                SettingToggle(label: "Flashlight follows the cursor", key: "flashlight_cursor", help: "With the cursor free (on foot, or in the cab while the mouse does not steer) the flashlight lights where it points; otherwise straight ahead")
            }
        }
    }

    private static let trackAxes = ["yaw", "pitch", "roll", "x", "y", "z"]

    private func trackSlider(_ axis: String, _ label: LocalizedStringKey) -> some View {
        SettingSlider(label: label, key: "head_tracking_\(axis)_sens", range: 0 ... 100, step: 1, fallback: 100, round: 1) { $0 <= 0 ? off : "\(Int($0))%" }
    }

    private var outside: some View {
        Card("Outside views") {
            SettingToggle(label: "Camera collisions (outside view)", key: "camera_collision", fallback: true)
            SettingToggle(label: "Driver at the wheel (outside views)", key: "driver", fallback: true)
            DriverCharacterRow()
            if !phone {
                SectionTitle("Head tracking").padding(.top, 8)
                SettingToggle(label: "Head tracking (native TrackIR / OpenTrack)", key: "head_tracking")
                if store.flag("head_tracking") {
                    SettingSelect(label: "Head tracking with", key: "head_tracking_source", options: [("auto", "Automatic"), ("opentrack", "opentrack (UDP)")], fallback: "auto")
                    SettingSelect(label: "UDP port", key: "head_tracking_port", options: ["4242", "4243", "4244", "4245", "5000", "5005", "5550", "5555"].map { ($0, $0) }, help: "The port opentrack's \"UDP over network\" output sends to; change it when another program needs 4242", fallback: "4242")
                }
                SectionTitle("Rotation").padding(.top, 8)
                trackSlider("yaw", "Yaw sensitivity (left / right)")
                trackSlider("pitch", "Pitch sensitivity (up / down)")
                trackSlider("roll", "Roll sensitivity")
                SettingToggle(label: "Invert yaw", key: "head_tracking_invert_yaw")
                SettingToggle(label: "Invert pitch", key: "head_tracking_invert_pitch")
                SettingToggle(label: "Invert roll", key: "head_tracking_invert_roll")
                SectionTitle("Position").padding(.top, 8)
                trackSlider("x", "X sensitivity (left / right)")
                trackSlider("y", "Y sensitivity (up / down)")
                trackSlider("z", "Z sensitivity (forward / back)")
                SettingToggle(label: "Invert X", key: "head_tracking_invert_x")
                SettingToggle(label: "Invert Y", key: "head_tracking_invert_y")
                SettingToggle(label: "Invert Z", key: "head_tracking_invert_z")
                button("Reset head-tracking axes", "arrow.counterclockwise") {
                    var v: [String: Any] = [:]
                    for a in Self.trackAxes {
                        v["head_tracking_\(a)_sens"] = 15
                        v["head_tracking_invert_\(a)"] = false
                    }
                    patch(v)
                }
                SectionTitle("Two or three screens").padding(.top, 8)
                let layout = store.setting("triple_layout")?.string ?? "three"
                SettingToggle(label: "Two or three screens", key: "triple_screen", help: "A projection of its own for each screen; OpenXR takes priority")
                if store.flag("triple_screen") {
                    SettingSelect(label: "Screens in the row", key: "triple_layout", options: [("three", "Three screens"), ("left", "Main screen and left screen"), ("right", "Main screen and right screen")], help: "Which screens stand beside the main one", fallback: "three")
                }
                SettingToggle(label: "Span the monitors at startup", key: "triple_span", fallback: true)
                SettingToggle(label: "HUD on centre screen", key: "triple_hud_center", fallback: true)
                if store.flag("triple_screen") {
                    if layout == "left" || layout == "right" {
                        note("Two equal screens side by side. OpenXR takes priority.")
                    } else {
                        note("Three equal screens in a horizontal row. OpenXR takes priority.")
                    }
                    SettingSlider(label: "Visible width of one panel", key: "triple_width_mm", range: 200 ... 2000, step: 10, fallback: 600) { mm($0) }
                    SettingSlider(label: "Eye to centre screen", key: "triple_distance_mm", range: 200 ... 3000, step: 10, fallback: 650, also: ["triple_fov_deg": 0]) { mm($0) }
                    SettingSlider(label: "Both frames at each join", key: "triple_bezel_mm", range: 0 ... 100, step: 1, fallback: 0) { mm($0) }
                    if layout != "right" {
                        SettingSlider(label: "Left screen inward angle", key: "triple_left_angle_deg", range: 0 ... 90, step: 1, fallback: 45) { deg($0) }
                    }
                    if layout != "left" {
                        SettingSlider(label: "Right screen inward angle", key: "triple_right_angle_deg", range: 0 ... 90, step: 1, fallback: 45) { deg($0) }
                    }
                    SettingSlider(label: "Eye above screen centre", key: "triple_eye_height_mm", range: -500 ... 500, step: 1, fallback: 0) { mm($0) }
                }
            }
        }
    }

    // --- sound -----------------------------------------------------------------------------

    private func volume(_ label: LocalizedStringKey, _ key: String, _ fallback: Double, max: Double = 1) -> some View {
        SettingSlider(label: label, key: key, range: 0 ... max, step: 0.01, fallback: fallback, round: 0.01) { pct($0) }
    }

    private var sound: some View {
        Card("Volume") {
            volume("Volume", "volume", 0.6)
            volume("Announcements", "vol_announce", 1)
            volume("Own bus", "vol_own_bus", 1)
            volume("Radio", "vol_radio", 1)
            volume("Wet road noise", "vol_wet_road", 1)
            volume("Passengers", "vol_passengers", 1)
            volume("Traffic", "vol_ai", 1)
            volume("Surroundings", "vol_scenery", 1)
            volume("Traction", "vol_traction", 1)
            SettingToggle(label: "3D sound for headphones", key: "audio_headphones", help: "On headphones each sound comes from where it is, behind you too. On loudspeakers: off. No effect with 5.1 or 7.1 output")
            SettingToggle(label: "Buildings and echoes", key: "audio_acoustics", help: "Buildings hide the sounds behind them, far sounds are duller, and tunnels and streets echo")
            if !phone {
                SettingToggle(label: "5.1 sound (five speakers)", key: "audio_surround", help: "On a 5.1 system each sound comes from the speakers where it is: a door from the side it opens on, the engine from behind the cab. Two speakers only: off")
            }
            SettingToggle(label: "Doppler effect", key: "doppler", fallback: true)
            SettingToggle(label: "Ambience (places, weather, nature, town)", key: "ambient", fallback: true)
            volume("Ambience volume", "vol_ambient", 0.8)
            SettingSelect(label: "Passenger voices", key: "pax_voices", options: [("all", "Greetings and tickets"), ("tickets", "Only the ticket asked for"), ("off", "Silent")])
            SectionTitle("Voice chat in multiplayer").padding(.top, 8)
            SettingToggle(label: "Voice chat", key: "voice_enabled", help: "Hold a talk key to speak: Nearby (V) is heard by players close to you, Radio (B) by everybody in the session. The keys are in Controls. The system asks for the microphone the first time. Nothing is recorded or stored; the microphone is used only while a talk key is held (or always, in the open mode).")
            if store.flag("voice_enabled") {
                SettingSelect(label: "Microphone", key: "voice_mode", options: [("ptt", "Push to talk"), ("open", "Open microphone (nearby)")], fallback: "ptt")
                SettingSlider(label: "Microphone gain", key: "voice_mic_gain", range: 0 ... 4, step: 0.1, fallback: 1, round: 0.1) { pct($0) }
                if store.setting("voice_mode")?.string == "open" {
                    SettingSlider(label: "Open microphone: speech threshold", key: "voice_threshold_db", range: -80 ... -10, step: 1, fallback: -45, round: 1) { String(format: "%.0f dB", $0) }
                }
                volume("Voices: volume", "voice_volume", 1, max: 2)
                volume("Voices: nearby players", "voice_volume_nearby", 1, max: 2)
                volume("Voices: radio", "voice_volume_radio", 1, max: 2)
                SettingSlider(label: "Nearby voice range when you host", key: "voice_range", range: 10 ... 300, step: 5, fallback: 75, round: 1) { String(format: "%.0f m", $0) }
                SettingToggle(label: "Show who is talking", key: "voice_talker_list", fallback: true)
                SettingToggle(label: "Everybody else's voice chat off", key: "voice_all_off", help: "Single players are muted in the pause menu, under Players.")
            }
        }
    }

    private var radio: some View {
        Card("Radio stations") {
            SettingToggle(label: "MileZero integration", key: "milezero", help: "The MileZero radio over the navigator: what plays, a play button (paused until you press it), song requests; the stream quality follows your connection")
            if store.flag("milezero") {
                volume("MileZero volume", "milezero_volume", 0.8)
            }
            SectionTitle("Not your thing? Play your own stations").padding(.top, 8)
            volume("Radio: small speaker", "radio_speaker", 0)
            volume("Radio: FM hiss", "radio_hiss", 0)
            volume("Radio: signal dropouts", "radio_dropouts", 0)
            note("A radio's station button n plays the n-th station, a cassette player the first; Shift+R steps through them. An address is an MP3, AAC or Ogg stream or an .m3u/.pls playlist.")
            RadioStations()
        }
    }

    // --- gameplay --------------------------------------------------------------------------

    private var passengers: some View {
        Card("Passengers") {
            SettingSelect(label: "Boarding", key: "boarding", options: [("auto", "Pay and take the ticket"), ("pay", "The driver sells the ticket"), ("walk", "Just walk in")])
            SettingToggle(label: "Rear door boarding", key: "rear_door_boarding", help: "Passengers get in at the rear and middle doors too: each walks to the nearest door on their side of the bus and asks for it, instead of queueing at the front. Open that door as usual (its key, all doors, or the door release)")
            SettingSelect(label: "Entry doors", key: "pax_entry_doors", options: [("as_bus", "As the bus says"), ("first", "Front door only"), ("first_two", "First two doors"), ("last", "Rear door only")], fallback: "as_bus")
            SettingToggle(label: "Passengers wait for open doors", key: "pax_board_when_stopped")
            if store.flag("pax_board_when_stopped") {
                SettingToggle(label: "Passengers set off once the bus stands still", key: "pax_board_at_standstill", help: "With Passengers wait for open doors: they walk up as soon as the bus has stopped, while you open the doors, instead of waiting until a door is open")
            }
            SettingToggle(label: "Pay without a ticket", key: "pax_no_ticket")
            SettingSlider(label: "Accepted lateness", key: "pax_late_tolerance_min", range: 0 ... 30, step: 1, fallback: 5) { "\(Int($0)) min" }
            SettingSlider(label: "Validators reject a valid ticket", key: "pax_stamp_reject_percent", range: 0 ... 10, step: 0.5, fallback: 0, help: "The chance that a passenger has to scan a valid ticket again; a second rejection is rarer, and then they show it to the driver") { $0 > 0 ? String(format: "%g %%", $0) : String(localized: "Never") }
            SettingSelect(label: "Stops fill up in free drive", key: "pax_free_drive", options: [("auto", "Auto"), ("on", "Always"), ("off", "Only for due trips")], fallback: "auto")
            SettingSelect(label: "Standing passengers", key: "standing_chance", options: [("0", "Never"), ("5", "5%"), ("10", "10%"), ("25", "25%"), ("50", "50%"), ("100", "Always")], fallback: "5")
            SettingSelect(label: "Passenger animations", key: "passenger_animation", options: [("original", "Original OMSI"), ("enhanced", "Natural (procedural)")])
            SettingSelect(label: "Character models", key: "character_models", options: [("original", "Original"), ("improved", "High quality (improved)"), ("mixed", "Mixed (original and high quality)")], help: "High quality draws the people with the Microsoft Rocketbox avatars and their living faces, on this computer only: servers and other players keep their own. They are downloaded once (about 250 MB).")
            SettingToggle(label: "Passengers pay the exact fare", key: "exact_fare", fallback: false)
            SettingToggle(label: "The change can run out", key: "cash_till", help: "The driver starts with a till of coins and small notes: what passengers pay goes in, the change comes out. Refill it in the game menu under Vehicle, standing still")
            SettingToggle(label: "Passengers get up near their stop", key: "pax_stand_near_stop", help: "On a long leg nobody rings and stands up more than 500 m before their stop. Off, they can do so anywhere along the way")
            SettingToggle(label: "Passengers react to bad driving", key: "pax_bad_driving", fallback: true)
            SettingToggle(label: "Passenger connections between lines", key: "passenger_connections", help: "Optional onward trips in single player only; disabled in multiplayer")
            if store.flag("passenger_connections") {
                SettingSlider(label: "Connection chance", key: "passenger_transfer_percent", range: 0 ... 100, step: 5, fallback: 20) { "\(Int($0))%" }
            }
            SettingToggle(label: "Passengers add weight to the bus", key: "passenger_mass", fallback: true, help: "Each rider's weight, from their .hum file, is added to the bus where they sit or stand: a full bus pulls away, brakes and climbs as the heavier vehicle it is; off, the bus weighs what its file says")
            if store.flag("passenger_mass", true) {
                SettingSlider(label: "Passenger weight", key: "passenger_weight_kg", range: 40 ... 120, step: 5, fallback: 75, help: "For passengers whose file gives no weight; default 75 kg") { "\(Int($0)) kg" }
            }
            SettingToggle(label: "Passengers signal approaching buses", key: "passenger_hailing", help: "Optional visual hailing; only effective with supported natural animations")
            SettingToggle(label: "Passengers react to full buses", key: "passenger_full_bus_reaction", help: "Optional visual acknowledgement when an approaching compatible bus is at passenger capacity")
            SettingToggle(label: "Short rides stand by a door", key: "pax_short_rides_stand", help: "Passengers with no set stop who ride only a few kilometres take a free standing place near an exit rather than a seat")
            SettingToggle(label: "IBIS stop follows the duty", key: "ibis_auto_stop")
            SettingToggle(label: "Arrival announcements at the stop", key: "auto_announce", help: "On depot files that keep two recordings per stop (the Chinese maps), the arrival one is played as the bus reaches the stop: the IBIS's next stop key, pressed as the driver would")
            if store.flag("auto_announce") {
                SettingToggle(label: "…the arrival recording at the stop", key: "announce_arrival", fallback: true, help: "The \"… arrived\" half of each stop, pressed as the bus stands at it; off leaves the stops to their scripts")
                SettingToggle(label: "…the departure recording when pulling out", key: "announce_departure", fallback: true, help: "The \"next stop is …\" half, which the bus's own scripts play; off stops the game making up for a script that does not step its counter")
                SettingToggle(label: "…the next stop on the way in", key: "announce_approach", help: "A city that announces before the stop rather than when pulling out: the next stop's recording is played a distance before it, once a stop")
                if store.flag("announce_approach") {
                    SettingSlider(label: "Approach distance", key: "announce_approach_m", range: 20 ... 500, step: 10, fallback: 120, help: "How far before the stop the approach announcement plays; two stops closer together than twice this announce halfway between them") { "\(Int($0)) m" }
                }
            }
            SettingSlider(label: "How many passengers", key: "pax_density", range: 0 ... 2, step: 0.1, fallback: 1, round: 0.01) { pct($0) }
            SettingToggle(label: "Ability to get up (Ctrl+Shift+G)", key: "get_up")
            SettingToggle(label: "Start with a full tank", key: "full_tank", fallback: true)
            SettingToggle(label: "Trip summary", key: "trip_summary", fallback: true)
            SectionTitle("Traffic").padding(.top, 8)
            SettingSelect(label: "Random traffic", key: "ai_unsched_factor", options: Choices.traffic, fallback: "100")
            SectionTitle("Traffic by time of day").padding(.top, 8)
            note("Multiplies the map traffic curve, with linear transitions between these times. 100% keeps the map unchanged.")
            SettingSlider(label: "Traffic at 00:00", key: "ai_traffic_00", range: 0 ... 300, step: 5, fallback: 100) { "\(Int($0))%" }
            SettingSlider(label: "Traffic at 06:00", key: "ai_traffic_06", range: 0 ... 300, step: 5, fallback: 100) { "\(Int($0))%" }
            SettingSlider(label: "Traffic at 09:00", key: "ai_traffic_09", range: 0 ... 300, step: 5, fallback: 100) { "\(Int($0))%" }
            SettingSlider(label: "Traffic at 15:00", key: "ai_traffic_15", range: 0 ... 300, step: 5, fallback: 100) { "\(Int($0))%" }
            SettingSlider(label: "Traffic at 18:00", key: "ai_traffic_18", range: 0 ... 300, step: 5, fallback: 100) { "\(Int($0))%" }
            SettingSlider(label: "AI reaction time", key: "ai_reaction", range: 25 ... 200, step: 5, fallback: 100) { $0 <= 0 ? off : "\(Int($0))%" }
            SettingSlider(label: "AI horn patience", key: "ai_honk_factor", range: 25 ... 400, step: 5, fallback: 100, help: "How long AI drivers wait before honking at a vehicle that just stands in front of them, and between later honks; 100% is the original timing") { $0 <= 0 ? off : "\(Int($0))%" }
            SettingSelect(label: "Timetable vehicles", key: "ai_max_scheduled", options: [("0", "All"), ("10", "At most 10"), ("25", "At most 25"), ("50", "At most 50")])
            SettingSelect(label: "Parked cars", key: "ai_max_parked", options: [("-1", "None"), ("0", "Every space"), ("35", "At most 35"), ("100", "At most 100"), ("250", "At most 250")], fallback: "0")
            SettingSelect(label: "People at once", key: "ai_max_humans", options: [("50", "50"), ("100", "100"), ("200", "200"), ("400", "400"), ("720", "720"), ("1000", "1000")], fallback: "200")
            SettingToggle(label: "Timetable buses ahead of time wait only at timed stops", key: "ai_wait_timed_stops_only")
            SettingToggle(label: "Timetable buses ahead of time never wait on their way", key: "ai_never_wait_early")
            SettingToggle(label: "Bus drivers differ in how long they queue for a stop", key: "ai_queue_styles", help: "Each driver waits as long as their patience in a queue for a busy stop, then opens the doors where the bus stands; a late bus waits less")
            SettingToggle(label: "AI cars overtake a slow bus", key: "ai_overtake_buses", help: "On a road with one lane each way, a car behind a slow bus goes past it when the other side is free for long enough. Off: it waits until the bus stops")
            SettingToggle(label: "AI bus drivers greet you", key: "ai_greet", help: "Drivers of timetable buses coming the other way raise a hand to you as you meet; not every driver does")
            SettingToggle(label: "Quiet and busy days", key: "ai_varied_days", help: "Weekends and holidays are quieter, and on Fridays the afternoon rush comes earlier. Each start of the game draws a quieter or a busier day, and rain or snow brings fewer cars and more people at the stops. Traffic never goes above the density you chose. Off: as in OMSI 2")
            SettingToggle(label: "AI drives through cars parked in its lane", key: "ai_drive_through_parked", help: "As in OMSI 2: for maps with cars left standing in the middle of the road where there is no way round. Off, the AI stops behind such a car and goes round it")
            SettingSlider(label: "Cars double-parked with their hazards on", key: "ai_double_parking", range: 0 ... 100, step: 5, fallback: 0, help: "Now and then a car stops in the kerb lane for a while; honk behind it and it moves on, or up a little") { $0 > 0 ? String(format: "%.0f %%", $0) : off }
            SettingSlider(label: "AI driver recklessness", key: "ai_recklessness", range: 0 ... 100, step: 5, fallback: 0, help: "Off preserves ordinary AI driving; higher values make some drivers speed, run late lights, omit indicators, weave gently within their lane, or fail to yield to a bus leaving a stop. Takes effect the next time traffic is loaded") { $0 > 0 ? String(format: "%.0f %%", $0) : off }
        }
    }

    private var simulation: some View {
        Card("Simulation") {
            SettingSelect(label: "Maintenance", key: "maintenance", options: Choices.maintenance)
            SettingSelect(label: "Autosave", key: "autosave", options: [("off", "Off"), ("1", "Every minute"), ("3", "Every 3 minutes"), ("5", "Every 5 minutes"), ("10", "Every 10 minutes"), ("stop", "When the bus stops")], help: "Saves the drive while you play, to continue it from the launcher. Leaving the game always saves it. Not in multiplayer", fallback: "5")
            SettingToggle(label: "Collisions with vehicles", key: "collision_vehicles", fallback: true)
            SettingToggle(label: "Collisions with objects (walls, poles)", key: "collision_objects", fallback: true)
            SettingToggle(label: "Collisions with people", key: "collision_pedestrians", fallback: true)
            SettingToggle(label: "Realistic damage", key: "realistic_damage", fallback: true)
            SettingToggle(label: "Start at the real time", key: "use_real_time")
            SettingToggle(label: "Start on today's date", key: "use_real_date")
            if store.flag("use_real_date") {
                SettingToggle(label: "Keep today's year, even outside the map's years", key: "use_real_year")
            }
            SettingToggle(label: "Sync the clock with the real time (locks the time)", key: "time_sync")
            SettingToggle(label: "Sync the weather with METAR (locks the weather)", key: "metar_sync")
            SettingToggle(label: "Sync sunrise and sunset with METAR", key: "metar_sun_sync")
            SettingSelect(label: "Time speed (not in multiplayer or with the real-time sync)", key: "time_speed", options: [("1", "Real time"), ("2", "x2"), ("4", "x4"), ("8", "x8"), ("15", "x15"), ("30", "x30")])
        }
    }

    // --- general ---------------------------------------------------------------------------

    private var interface: some View {
        Card("Interface & online") {
            SettingSelect(label: "Units", key: "units", options: [("metric", "Metric (km/h, km, °C)"), ("uk", "British (mph, miles, yards, °C)"), ("us", "American (mph, miles, feet, °F)")], fallback: "metric")
            SettingSelect(label: "Time format", key: "time_format", options: [("24h", "24-hour"), ("12h", "12-hour (AM/PM)")], fallback: "24h")
            if !languages.isEmpty {
                SettingSelect(label: "Language", key: "language", options: languages)
            }
            if !phone {
                SettingToggle(label: "Translate the remaining texts automatically (offline, downloads 620 MB once)", key: "machine_translation")
                SettingToggle(label: "The launcher rests while a game runs (gives the graphics card to the game)", key: "launcher_rest", fallback: true)
                SettingToggle(label: "Discord Rich Presence", key: "discord_status", fallback: false, help: "Shows the launcher or your map, bus, line and multiplayer status in Discord.")
                if store.flag("discord_status") {
                    SettingToggle(label: "Discord: the map", key: "discord_map", fallback: true)
                    SettingToggle(label: "Discord: the bus", key: "discord_bus", fallback: true)
                    SettingToggle(label: "Discord: the line and tour", key: "discord_line", fallback: true)
                    SettingToggle(label: "Discord: the next stop and the delay", key: "discord_stop", fallback: true)
                    SettingToggle(label: "Discord: multiplayer and the number of players", key: "discord_players", fallback: true)
                    SettingToggle(label: "Discord: buttons to the website and the community", key: "discord_buttons", fallback: true)
                }
            }
            SettingToggle(label: "Disable plugins", key: "disable_plugins", fallback: true, help: "Starts the next game without Lua or legacy OMSI plugins, including vehicle plugins. Plugin features will be unavailable. Normal bus scripts still run.")
            SettingSlider(label: "Game interface size", key: "ui_scale", range: 0.5 ... 2, step: 0.05, fallback: 1, round: 0.01) { pct($0) }
            SettingToggle(label: "Interface grows with the window", key: "ui_scale_window", fallback: true)
            SettingSlider(label: "Interface opacity", key: "ui_opacity", range: 0.2 ... 1, step: 0.05, fallback: 0.85, round: 0.01) { pct($0) }
            if !phone { SettingToggle(label: "Name of the button under the mouse", key: "tooltips", fallback: true) }
            SettingToggle(label: "Frame rate in the corner", key: "show_fps")
            SettingSelect(label: "Performance details", key: "perf_overlay", options: [("off", "Off"), ("compact", "Compact"), ("detailed", "Detailed")])
            if !phone { SettingSelect(label: "Style of the on-screen panels", key: "hud_style", options: [("glass", "Thin glass"), ("classic", "Classic")], help: "Thin glass: small see-through panels that step back while you drive. Classic: the former, larger panels", fallback: "glass") }
            SettingSelect(label: "Information bar content", key: "info_bar_detail", options: [("simple", "Simple"), ("detailed", "Detailed")], help: "Simple: line, destination, time and delay. Detailed: a second row with passengers, fuel, temperatures and distance", fallback: "detailed")
            SettingToggle(label: "Notes in the top-left corner", key: "notes", fallback: true)
            SettingToggle(label: "Notes: why the bus does not move", key: "notes_driving", fallback: true)
            SettingToggle(label: "Notes: the bus's own messages", key: "notes_script", fallback: true)
            SettingToggle(label: "Notes: the end of a trip", key: "notes_trip", fallback: true)
            SettingToggle(label: "Notes: tickets and change", key: "notes_tickets", fallback: true)
            SettingToggle(label: "Notes: work out the change", key: "notes_change", fallback: true, help: "Show the change due in the notes; off: only the ticket asked for and the money paid")
            SettingToggle(label: "Chat in online games", key: "chat", fallback: true)
            SettingSlider(label: "Chat size", key: "chat_size", range: 0.5 ... 3, step: 0.1, fallback: 1, round: 0.1) { pct($0) }
            SettingToggle(label: "Other players' names above their buses", key: "name_tags", fallback: true)
            SettingSelect(label: "Photo mode", key: "photo_mode", options: [("simple", "Simple"), ("advanced", "Advanced (for photographers)")], help: "Simple: the lens, the look and the frame. Advanced: a camera body - sensor size, P/A/S/M exposure with ISO and metering, white balance in kelvin, tilt-shift, histogram, focus peaking, bracketing and 16-bit PNG.")
            SectionTitle("Navigator").padding(.top, 8)
            SettingToggle(label: "Navigator (Shift+N: map, schedule, off)", key: "navigator", fallback: true)
            SettingToggle(label: "Dynamic route arrows", key: "nav_dynamic_arrows")
            SettingToggle(label: "Map-placed route arrows", key: "nav_map_arrows")
            SettingToggle(label: "AI vehicles on the map", key: "nav_ai", fallback: true)
            if store.flag("nav_ai", true) {
                SettingToggle(label: "Cars on the map too", key: "nav_ai_cars", fallback: true)
                SettingToggle(label: "Every timetable bus of the map", key: "nav_ai_all", fallback: true)
            }
            SettingToggle(label: "Map surface under the roads", key: "nav_surface", fallback: true)
            SettingToggle(label: "Light map", key: "nav_light")
            SettingToggle(label: "Classic 2D navigator (lightweight)", key: "nav_classic_2d")
            SettingToggle(label: "Bus badge instead of the arrow", key: "nav_badge", help: "On the Minimap and the city map your bus is a badge with its plate, or its line when it has none, and so are the other players with their names")
            SettingToggle(label: "3D buildings on the map", key: "nav_3d", fallback: true)
            SettingToggle(label: "Navigator as a widget (drag it anywhere, size it at its corner)", key: "nav_widget", fallback: true)
            SettingSlider(label: "Navigator size", key: "nav_size", range: 0.6 ... 2, step: 0.05, fallback: 1) { String(format: "%.0f %%", $0 * 100) }
            CornerRow(fallback: phone ? "top-center" : "bottom-left", phone: phone)
        }
    }

    @ViewBuilder
    private var updates: some View {
        Card(store_build ? "Online" : "Updates") {
            if !store_build {
                SettingToggle(label: "Look for updates when the launcher starts", key: "update_check", fallback: true)
                SettingSelect(label: "Update channel", key: "update_channel", options: [("stable", "Stable"), ("beta", "Beta (for testers)")], help: "Beta: every new version as soon as it is built, before it is tested. Back on Stable, the beta you have stays until a newer stable version comes out.")
                SettingToggle(label: "Install updates without asking", key: "update_auto")
                SettingToggle(label: "Tell me about a new version during a session", key: "update_notify", fallback: true)
            }
            SettingToggle(label: "Count me in the website's \"playing now\" (anonymous)", key: "presence", fallback: true)
            SettingToggle(label: "Send servers an identifier for bans", key: "hardware_id", fallback: true, help: "Made from this computer's ID, different for each server owner, so servers cannot match you with each other. Some servers turn away players without it.")
            #if os(macOS)
            SettingToggle(label: "Streamer mode", key: "streamer_mode", help: "Hosting a multiplayer game, your address is told to nobody: others join with a short code that you can show on your stream. Applies from the next game you host")
            #endif
            SettingToggle(label: "Others can move their own bus", key: "lan_player_teleport", help: "In a LAN game you host, the other players can put their own bus elsewhere with the map or a start point. Off, only you move vehicles")
            SettingToggle(label: "Collisions with other players", key: "player_collisions", help: "Multiplayer: your bus and those of players who also turned this on can crash into each other, with the usual damage. Nobody can hit you in the first 10 seconds after you appear.")
            SettingToggle(label: "Share my bus with other players", key: "share_my_bus", fallback: true, help: "Players on the server see your bus as it is: its files go to the server, which passes them on. A bus with protected (payware) models, or whose author put a noshare file in its folder, is never sent")
            HStack {
                Text("openOMSI \(store.version) (\(store.build))").font(.inter(12)).foregroundStyle(Theme.muted)
                Spacer()
                Button("Privacy") { Platform.openURL("https://openomsi.org/privacy/") }.buttonStyle(.ghost)
            }
            SectionTitle("Reset").padding(.top, 8)
            HStack {
                Button { confirmReset = true } label: { Label("Reset all settings...", systemImage: "arrow.counterclockwise") }
                    .buttonStyle(.destructive)
                    .confirm("Reset every setting?", isPresented: $confirmReset) {
                        Button("Reset", role: .destructive, action: resetAll)
                    } message: {
                        Text("Graphics, sound, controllers and game settings go back to how they came. The language, the drivers, the key bindings and the game folder stay.")
                    }
                Spacer()
            }
            SectionTitle("Support").padding(.top, 8)
            HStack {
                Button("Export diagnostics") {
                    if let path = (try? JSONSerialization.jsonObject(with: Bridge.call("act", ["do": "diagnostics"]), options: [.fragmentsAllowed])) as? String {
                        store.say(tr("Support package saved: {path}", ["path": path]), error: false)
                        Platform.reveal(path)
                    }
                }
                .buttonStyle(.secondary)
                Spacer()
            }
        }
    }

    private func resetAll() {
        do {
            guard var defaults = try JSONSerialization.jsonObject(with: Bridge.api("settings_defaults")) as? [String: Any] else { return }
            if let l = store.setting("language") { defaults["language"] = l.any }
            store.act("settings", ["values": defaults, "replace": true])
            store.act("save_settings")
            store.say(String(localized: "Every setting is back to how it came."), error: false)
        } catch {
            store.say(error.localizedDescription, error: true)
        }
    }
}

private var off: String { String(localized: "Off") }
private func pct(_ v: Double) -> String { String(format: "%.0f%%", v * 100) }
private func omsiPct(_ v: Double) -> String { abs(v - 1) < 0.01 ? "OMSI" : pct(v) }
private func offMs(_ v: Double) -> String { v <= 0 ? off : String(format: "%.0f ms", v) }
private func deg(_ v: Double) -> String { String(format: "%.0f°", v) }
private func mm(_ v: Double) -> String { String(format: "%.0f mm", v) }
private func signed(_ n: Double, _ unit: String) -> String {
    let r = Int(n.rounded())
    return "\(r >= 0 ? "+" : "")\(r)\(unit)"
}
private func pedal(_ v: Double) -> String {
    if abs(v - 1) < 0.01 { return String(localized: "Normal") }
    return (v < 1 ? String(localized: "Softer") : String(localized: "Stronger")) + String(format: " x%.2f", v)
}
private func vibration(_ v: Double) -> String { v < 0.01 ? off : abs(v - 1) < 0.01 ? String(localized: "Normal") : pct(v) }

enum Choices {
    static let minFps = [("0", "Off"), ("30", "30 fps"), ("45", "45 fps"), ("50", "50 fps"), ("60", "60 fps")]
    static let maxFps = [("0", "Screen refresh rate"), ("30", "30 fps"), ("45", "45 fps"), ("60", "60 fps"), ("120", "120 fps"), ("144", "144 fps"), ("1000", "Unlimited")]
    static let graphics = [("vanilla", "Vanilla (as OMSI 2)"), ("vanilla_plus", "Vanilla+"), ("enhanced", "Enhanced")]
    static let upscaler = [("default", "Standard (Catmull-Rom)"), ("fsr1", "AMD FSR 1 (experimental)")]
    static let anisotropy = [("1", "Off"), ("2", "2x"), ("4", "4x"), ("8", "8x"), ("16", "16x")]
    static let lightShadows = [("off", "Off"), ("street", "Street lamps and vehicles"), ("all", "Every light")]
    static let puddles = [("high", "High"), ("low", "Low"), ("off", "Off")]
    static let mirrorQuality = [("standard", "Standard"), ("enhanced", "As the picture (Enhanced)")]
    static let traffic = [("25", "25%"), ("50", "50%"), ("75", "75%"), ("100", "100%"), ("150", "150%"), ("200", "200%")]
    static let maintenance = [("0", "Infinite (no wear)"), ("1", "Very bad"), ("2", "Bad"), ("3", "Normal"), ("4", "Good")]
    static let msaa = [("1", "Off"), ("2", "2x MSAA"), ("4", "4x MSAA"), ("8", "8x MSAA")]
    #if os(macOS)
    private static let supersampling = [("2", "200%"), ("1.5", "150%")]
    #else
    private static let supersampling: [(String, String)] = []
    #endif
    static let renderScale = [("auto", "Auto")] + supersampling + [("1", "100%"), ("0.85", "85%"), ("0.75", "75%"), ("0.67", "67%"), ("0.5", "50%")]
    static let upscaleQuality = [("native", "Native"), ("quality", "Quality"), ("balanced", "Balanced"), ("performance", "Performance"), ("ultra_performance", "Ultra performance")]

    /// The temporal upscalers the launcher's core found (`temporal_upscalers`), as the menu names them.
    static func temporal(_ found: JSON?) -> [(String, String)] {
        guard case .array(let names)? = found else { return [] }
        return names.compactMap(\.string).compactMap { name in
            switch name {
            case "metalfx": return (name, "Apple MetalFX (experimental)")
            case "fsr4": return (name, "AMD FSR 4 (experimental)")
            case "fsr3": return (name, "AMD FSR 3 (experimental)")
            case "dlss": return (name, "NVIDIA DLSS (experimental)")
            default: return nil
            }
        }
    }
    static let everyTemporal = temporal(.array([.string("metalfx"), .string("fsr4"), .string("fsr3"), .string("dlss")]))
    static let shadowSize = [("256", "256"), ("512", "512"), ("1024", "1024"), ("2048", "2048"), ("4096", "4096")]
    static let cloudQuality = [("high", "High"), ("low", "Low")]
    static let rainQuality = [("high", "High"), ("medium", "Medium"), ("low", "Low")]
    static let viewDistance = [("auto", "Default (1200 m)"), ("300", "300 m"), ("600", "600 m"), ("900", "900 m"), ("1200", "1200 m"), ("1500", "1500 m"), ("2000", "2000 m"), ("2500", "2500 m")]
    static let objectDistance = [("auto", "Automatic"), ("300", "300 m"), ("500", "500 m"), ("750", "750 m"), ("900", "900 m"), ("1500", "1500 m"), ("3000", "3000 m")]
    static let objectComplexity = [("3", "All"), ("2", "Normal"), ("1", "Fewer (faster)"), ("0", "Few (fastest)")]
    static let smallObjects = [("0.005", "All"), ("0.013", "Normal"), ("0.02", "Fewer (faster)"), ("0.03", "Few (fastest)")]
    static let mirrorSize = [("0", "Off"), ("128", "Low (128)"), ("256", "Normal (256)"), ("512", "High (512)"), ("1024", "Very high (1024)")]
    static let lightMode = [("auto", "Auto"), ("on", "On"), ("off", "Off")]
    static let mirrorRefresh = [("off", "None (frozen picture)"), ("eco", "Economical"), ("full", "Full"), ("every", "Every frame (smoothest)")]

    static let rows: [String: (label: String, options: [(String, String)])] = [
        "max_fps": ("Frame limit", maxFps), "min_fps": ("Minimum frame rate", minFps), "msaa": ("Anti-aliasing", msaa), "render_scale": ("Render scale", renderScale), "shadow_size": ("Shadow map", shadowSize),
        "cloud_quality": ("Cloud quality", cloudQuality), "rain_quality": ("Rain quality", rainQuality), "view_distance": ("View distance", viewDistance),
        "max_obj_dist": ("Object distance", objectDistance), "min_obj_size": ("Small objects", smallObjects), "object_complexity": ("Object complexity", objectComplexity), "mirror_size": ("Mirrors", mirrorSize),
        "mirror_refresh": ("Bus mirror refresh", mirrorRefresh), "ssao": ("Ambient occlusion", []), "shadows": ("Sun shadows", []),
        "light_mode": ("Light mode for slower phones", lightMode), "sim_thread": ("Simulation on its own thread", []),
        "graphics": ("Graphics", graphics),
        "upscaler": ("Upscaling", upscaler + everyTemporal),
        "upscale_quality": ("Upscaling quality", upscaleQuality),
        "anisotropy": ("Anisotropic", anisotropy),
        "light_shadows": ("Light has shadows", lightShadows),
        "street_light": ("Street light", lightMode),
        "mirror_quality": ("Mirror quality", mirrorQuality),
        "ai_unsched_factor": ("Random traffic", traffic),
        "maintenance": ("Maintenance", maintenance),
        "puddles": ("Puddles", puddles),
        "auto_lighten": ("Lighten the picture when the card is slow", []), "mouse_steering": ("Steering with the mouse", []),
        "pax_need_sign": ("Passengers board by the destination sign only", []),
        "ai_max_humans": ("People at once", []),
        "ai_double_parking": ("Cars double-parked with their hazards on", []),
        "ai_overtake_buses": ("AI cars overtake a slow bus", []),
        "ai_queue_styles": ("Bus drivers differ in how long they queue for a stop", []),
        "ai_recklessness": ("AI driver recklessness", []),
        "auto_announce": ("Arrival announcements at the stop", []),
        "auto_shift": ("Automated manual gearbox (shifts a manual gearbox for you by the engine speed)", []),
        "blinker_cancel": ("Indicators cancel themselves (as the bus's script does)", []),
        "brake_hold": ("The keyboard brake stays on until the throttle (as in OMSI)", []),
        "cloud_shadows": ("Cloud shadows and light shafts", []),
        "clouds": ("Clouds", []),
        "detail_textures": ("Detail texturing up close", []),
        "detailed_trees": ("Detailed trees", []),
        "exact_fare": ("Passengers pay the exact fare", []),
        "ff_enabled": ("Force feedback and vibration", []),
        "frame_generation": ("Frame generation", [("off", "Off")] + everyTemporal),
        "full_tank": ("Start with a full tank", []),
        "ibis_auto_stop": ("IBIS stop follows the duty", []),
        "light_glow": ("Glow of lights", []),
        "mouse_hold": ("Hold the cursor while the mouse steers (off: the system's crosshair, kept inside the window whose edges are the lock; Windows, Linux)", []),
        "mouse_pedals": ("The mouse works the pedals", []),
        "mouse_smooth": ("Smooth mouse steering (off: the wheel follows the cursor at once, as in OMSI)", []),
        "nav_dynamic_arrows": ("Dynamic route arrows", []),
        "old_steering": ("Old Steering (the wheel stays, turn it back yourself)", []),
        "pad_buttons": ("Default gamepad buttons (indicators, doors, views, gears, menu, pause)", []),
        "pad_steer_linear": ("Stick steers like a wheel (a wheel seen as a gamepad)", []),
        "passenger_connections": ("Passenger connections between lines", []),
        "passenger_mass": ("Passengers add weight to the bus", []),
        "pax_bad_driving": ("Passengers react to bad driving", []),
        "pax_late_tolerance_min": ("Accepted lateness", []),
        "ray_tracing": ("Real-Time Ray Tracing", []),
        "realistic_damage": ("Realistic damage", []),
        "red_steer_spd": ("Dynamic steering (slower keys at speed, OMSI's redSteerSpd)", []),
        "reflections": ("Reflective objects reflect", []),
        "right_stick_look": ("Right stick turns the view", []),
        "road_glare": ("Road glare", []),
        "steer_look": ("Driver's view turns with the steering", []),
        "steering_linear": ("Steering linearity (keys at OMSI's steady pace)", []),
        "traffic_headlights": ("Traffic headlight brightness", []),
        "volumetric_fog": ("Volumetric fog", []),
        "ai_varied_days": ("Quiet and busy days", []),
        "vsync": ("V-sync", []),
        "windy_trees": ("Windy trees", []),
    ]
}

struct CornerRow: View {
    @Environment(LauncherStore.self) private var store
    var fallback: String
    var phone = false

    var body: some View {
        let cur = store.setting("navigator_corner")?.string ?? fallback
        LabeledRow("Corner") {
            HStack {
                Spacer(minLength: 0)
                Grid(horizontalSpacing: 6, verticalSpacing: 6) {
                    if phone {
                        GridRow { corner("top-left", "Top left", cur); corner("top-center", "Centre", cur); corner("top-right", "Top right", cur) }
                        GridRow { corner("bottom-left", "Bottom left", cur); Color.clear; corner("bottom-right", "Bottom right", cur) }
                    } else {
                        GridRow { corner("top-left", "Top left", cur); corner("top-right", "Top right", cur) }
                        GridRow { corner("bottom-left", "Bottom left", cur); corner("bottom-right", "Bottom right", cur) }
                    }
                }
                .padding(5)
                .frame(width: phone ? 150 : 110, height: 64)
                .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
            }
        }
    }

    private func corner(_ value: String, _ label: LocalizedStringKey, _ cur: String) -> some View {
        Button { store.set("navigator_corner", value) } label: {
            RoundedRectangle(cornerRadius: 3, style: .continuous).fill(cur == value ? Theme.accent : Theme.surface3)
        }
        .buttonStyle(.padPlain)
        .accessibilityLabel(Text(label))
        .accessibilityAddTraits(cur == value ? .isSelected : [])
        .help(Text(label))
    }
}

/// The quality presets, Low to Ultra (`graphics_presets`; each sets the graphics mode too): the one
/// the settings match now, else "Custom".
struct PresetRow: View {
    @Environment(LauncherStore.self) private var store
    var mode: String
    @State private var presets: [(String, [String: JSON])] = []
    @State private var loadedFor = ""

    var body: some View {
        LabeledRow("Quality preset") {
            SelectField(options: presets.map { (value: $0.0, label: $0.0) } + [(value: "custom", label: String(localized: "Custom"))], selection: current, onChange: { name in
                if let p = presets.first(where: { $0.0 == name }) {
                    store.act("settings", ["values": p.1.mapValues(\.any)])
                }
            })
        }
        .onAppear(perform: load)
        .onChange(of: mode) { _, _ in load() }
    }

    private var current: String {
        presets.first { p in p.1.allSatisfy { k, v in matches(store.setting(k), v) } }?.0 ?? "custom"
    }

    private func matches(_ a: JSON?, _ b: JSON) -> Bool {
        guard let a else { return false }
        if a == b { return true }
        if let x = a.double, let y = b.double { return abs(x - y) < 1e-6 }
        return a.string == b.string
    }

    private func load() {
        guard loadedFor != mode else { return }
        loadedFor = mode
        struct P: Decodable { var name: String; var values: [String: JSON] }
        presets = ((try? Bridge.get([P].self, "graphics_presets", ["mode": mode])) ?? []).map { ($0.name, $0.values) }
    }
}

/// The graphics settings saved under a name, loaded again in one go.
struct GraphicsProfiles: View {
    @Environment(LauncherStore.self) private var store
    @State private var names: [String] = []
    @State private var selected = ""
    @State private var name = ""
    @State private var confirmDelete = false

    var body: some View {
        VStack(spacing: 8) {
            LabeledRow("Saved profile") {
                SelectField(options: names.isEmpty ? [(value: "", label: String(localized: "No saved profiles"))] : names.map { (value: $0, label: $0) }, selection: selected, onChange: { selected = $0; name = $0 })
            }
            HStack {
                Button { store.act("graphics_profile_load", ["name": selected]) } label: { Label("Load", systemImage: "square.and.arrow.down") }
                    .buttonStyle(.launcher(.plain, wide: true)).disabled(selected.isEmpty)
                Button { confirmDelete = true } label: { Label("Delete", systemImage: "trash") }
                    .buttonStyle(.launcher(.danger, wide: true)).disabled(selected.isEmpty)
            }
            HStack {
                InputField(prompt: "Profile name", text: $name)
                Button { store.act("graphics_profile_save", ["name": name]); reload() } label: { Label("Save", systemImage: "square.and.arrow.down.on.square") }
                    .buttonStyle(.primary).disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .onAppear(perform: reload)
        .confirm("Delete", isPresented: $confirmDelete) {
            Button("Delete", role: .destructive) { store.act("graphics_profile_delete", ["name": selected]); reload() }
        } message: {
            Text(verbatim: selected)
        }
    }

    private func reload() {
        names = ((try? Bridge.get([String: JSON].self, "graphics_profiles")) ?? [:]).keys.sorted()
        if !names.contains(selected) { selected = names.first ?? "" }
    }
}
