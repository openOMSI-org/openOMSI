//! Graphics: the game's graphics settings (`s.*`, applied at once where the game can, the
//! rest at the next start), the renderer's debug switches (`r.*`) and the device the game
//! pretends to be (`device.*`, `window`).

use omsi_ui::kit::Ui;
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Rect, Weight};

use super::{Ctx, LINE, PX, buttons, heading, status, var_control, var_rows};

const QUALITY: [(&str, &str); 9] = [
    ("s.graphics", "Preset"),
    ("s.enhanced", "Enhanced graphics"),
    ("s.render_scale", "Render scale"),
    ("s.upscaler", "Upscaler"),
    ("s.upscale_quality", "Upscale quality"),
    ("s.frame_generation", "Frame generation"),
    ("s.max_fps", "Frame limit"),
    ("s.vsync", "Vertical sync"),
    ("s.graphics_api", "Graphics API (next start)"),
];

const DETAIL: [(&str, &str); 10] = [
    ("s.msaa", "MSAA"),
    ("s.post_aa", "Post AA"),
    ("s.anisotropy", "Anisotropic filtering"),
    ("s.texture_compression", "Texture compression"),
    ("s.detail_textures", "Detail textures"),
    ("s.ground_bump", "Ground bump"),
    ("s.max_obj_dist", "Object distance"),
    ("s.min_obj_size", "Smallest object"),
    ("s.others_detail", "Others' detail"),
    ("s.vehicle_smoke", "Vehicle smoke"),
];

const LIGHT: [(&str, &str); 12] = [
    ("s.shadows", "Shadows"),
    ("s.shadow_size", "Shadow map size"),
    ("s.shadow_blobs", "Shadow blobs"),
    ("s.lamp_shadows", "Lamp shadows"),
    ("s.ssao", "Ambient occlusion"),
    ("s.clouds", "Clouds"),
    ("s.brightness", "Brightness"),
    ("s.night_brightness", "Night brightness"),
    ("s.led_glow", "LED glow"),
    ("s.nightmap_glow", "Night map glow"),
    ("s.road_glare", "Road glare"),
    ("s.traffic_headlights", "Traffic headlights"),
];

const VIEW: [(&str, &str); 5] = [
    ("s.fov", "Field of view"),
    ("s.mirror_size", "Mirror size"),
    ("s.mirror_refresh", "Mirror refresh"),
    ("s.driving_motion_blur", "Motion blur"),
    ("s.driving_motion_blur_intensity", "Motion blur strength"),
];

pub fn settings(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let vars = &mut *c.vars;
    let run = &mut c.run;
    ui.scroll_area("gfx-list", r, &mut |ui, a| {
        let a = Rect::new(a.x, a.y, a.w - 10.0, a.h);
        let mut y = a.y;
        match buttons(ui, "gfx-b", a, &mut y, &["Save settings", "All settings"]) {
            Some(0) => run.push("settings save".into()),
            Some(_) => run.push("open settings".into()),
            None => {}
        }
        for (title, list) in [
            ("Quality", &QUALITY[..]),
            ("Detail", &DETAIL[..]),
            ("Light", &LIGHT[..]),
            ("View", &VIEW[..]),
        ] {
            heading(ui, a, &mut y, title);
            var_rows(ui, vars, list, a, &mut y);
            y += 4.0;
        }
        y - a.y + 8.0
    });
}

/// What the renderer shows: one term of the picture alone, without shadows, both sides.
pub fn render(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    heading(ui, r, &mut y, "Show");
    let quick = [
        ("Everything", "final"),
        ("No textures", "lighting"),
        ("Colours only", "albedo"),
        ("PBR", "pbr"),
        ("Normals", "normal"),
        ("Shadow", "shadow"),
        ("Depth", "depth"),
    ];
    let labels: Vec<&str> = quick.iter().map(|q| q.0).collect();
    if let Some(k) = buttons(ui, "rd-q", r, &mut y, &labels) {
        c.run.push(format!("r.view {}", quick[k].1));
    }
    var_control(ui, c.vars, "r.view", "Term", Rect::new(r.x, y, r.w, 26.0));
    y += 32.0;
    let help = crate::render_flags::VIEWS
        .iter()
        .find(|v| Some(v.0) == c.vars.get("r.view"))
        .map_or("", |v| v.2);
    ui.text_in(
        help,
        Rect::new(r.x, y, r.w, LINE),
        PX,
        Weight::Regular,
        th().text_dim,
        Align::Left,
    );
    y += LINE + 4.0;
    heading(ui, r, &mut y, "Switch off");
    var_rows(
        ui,
        c.vars,
        &[
            ("r.no_shadows", "No shadow maps"),
            ("r.no_cull", "Draw both sides"),
            ("s.ssao", "Ambient occlusion"),
            ("s.clouds", "Clouds"),
            ("s.detail_textures", "Detail textures"),
            ("s.enhanced", "Enhanced graphics"),
        ],
        r,
        &mut y,
    );
    y += 4.0;
    heading(ui, r, &mut y, "Measure");
    var_rows(
        ui,
        c.vars,
        &[("perf.gpu_timers", "Time GPU passes (next start)")],
        r,
        &mut y,
    );
    status(ui, c.world, "Graphics", r, &mut y);
}

/// The device the game pretends to be: touch controls, the window's size, the screen's
/// scale.
pub fn device(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    heading(ui, r, &mut y, "Device");
    var_rows(
        ui,
        c.vars,
        &[
            ("device.profile", "Pretend to be"),
            ("device.touch", "Touch controls"),
            ("s.ui_scale", "Interface scale"),
            ("dev.ui_scale", "Developer tools scale"),
        ],
        r,
        &mut y,
    );
    y += 4.0;
    heading(ui, r, &mut y, "Window");
    let sizes = [
        ("1280x720", "1280x720"),
        ("1920x1080", "1920x1080"),
        ("2560x1440", "2560x1440"),
        ("Phone", "844x390"),
        ("Phone tall", "390x844"),
        ("Tablet", "1180x820"),
        ("Ultrawide", "2560x1080"),
    ];
    let labels: Vec<&str> = sizes.iter().map(|s| s.0).collect();
    if let Some(k) = buttons(ui, "dev-w", r, &mut y, &labels) {
        c.run.push(format!("window {}", sizes[k].1));
    }
    var_rows(
        ui,
        c.vars,
        &[("window", "Size (points)"), ("s.fullscreen", "Full screen")],
        r,
        &mut y,
    );
    y += 4.0;
    heading(ui, r, &mut y, "Now");
    status(ui, c.world, "Device", r, &mut y);
}
