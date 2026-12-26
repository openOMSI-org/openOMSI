//! The sun's glow of Vanilla and Vanilla+ (OMSI 2's *Sun glow*): the two sprites of the
//! sun's own lamp, which the renderer draws as far as the sun is in sight.

use glam::{DVec3, Vec3};
use omsi_render::Corona;
use omsi_sim::Daylight;

/// `Corona::flags` of the sun's glow: drawn over everything, after the cab, as strong as
/// the sun is in sight (Vanilla and Vanilla+ only, see the renderer's `sun_glow`).
pub const SUN_GLOW: u8 = 32;

/// The sun's glow (OMSI 2's *Sun glow*, options.cfg `[sunglow]`), as Omsi.exe draws it: a
/// lamp of its own (`THimmel.RenderSonnenEffekt`, 0x5d9968), set up in `THimmel.Create`
/// (0x5d8749) as an omnidirectional light turned to the viewer with effect bits 3 - its
/// glow (licht.bmp) and its star (light_effect1.bmp), no halo in fog - and drawn without
/// the depth test 10 m from the eye towards the sun. Its size is 1.5 and its strength 15
/// times the daylight with the sun's share (weather +0xac) and the sun's own share (+0xcc,
/// which the cloud picture's cover at the sun takes down, 0x754e44); its colour envir.cfg's
/// light A. It is drawn only while the sun stands above -0.02 rad, no `ovc` deck hides it
/// and nothing stands between the eye and it (0x6f0e44): the renderer finds that out, and
/// the clouds' cover, with an occlusion query (its `sun_glow`), and scales both sprites by
/// it. Its lamp has no fading time: it shows and goes at once.
pub fn sun_glow(daylight: &Daylight, eye: DVec3) -> Vec<Corona> {
    let alt = daylight.altitude_deg.to_radians();
    let ovc = omsi_sim::daylight::sky_weather().clouds == Some(true);
    let k = daylight.sky_light.clamp(0.0, 1.0) * daylight.sun_share.clamp(0.0, 1.0);
    let dir = daylight.sun_dir.normalize_or_zero();
    if ovc || alt <= -0.02 || k <= 0.0 || dir == Vec3::ZERO {
        return Vec::new();
    }
    let size = 1.5 * k;
    let color = daylight
        .light_a
        .to_array()
        .map(|c| crate::vehicle_materials::srgb_to_linear(c.clamp(0.0, 1.0)));
    // (the lamp's sprites as `world::push_lamp_sprites` lays out any lamp's: the glow half
    // its size either side, the star 2.5 times that, growing with the strength)
    let glow = Corona {
        position: eye + dir.as_dvec3() * 10.0,
        size: size * 0.5,
        color,
        brightness: 15.0 * k,
        direction: Vec3::ZERO,
        cone_cos: -1.0,
        rotating: 2,
        z_offset: 0.0,
        flags: SUN_GLOW,
        texture: crate::lights::glow_texture_id(),
        ..Default::default()
    };
    let star = Corona {
        size: size * 1.25,
        flags: SUN_GLOW | 8,
        texture: crate::lights::star_texture_id(),
        ..glow
    };
    vec![glow, star]
}
