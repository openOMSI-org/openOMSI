//! Which `[maplight]`s are their own fixture's bulb: the lamp's shadow map leaves that fixture
//! out, or the lamp would stand in its own shadow.

use super::*;

/// How far a virtual `[maplight]` can sit from its emitting mesh and still belong to it.
/// Real pole fixtures put the source within a metre of the emitter; a light metres away is
/// another source that must still see the fixture's shadow.
const POLE_LAMP_SOURCE_REACH: f32 = 1.5;

/// Whether a ray from a source further away from its emitter meets the fixture. A source
/// just outside a lamp head looks into open air; one in a cavity inside the fixture meets
/// the cavity wall on its way out.
fn outward_ray_is_clear(mesh: &MeshData, from: glam::Vec3, dir: glam::Vec3) -> bool {
    !mesh.indices.chunks_exact(3).any(|t| {
        let a = mesh.positions[t[0] as usize];
        let e1 = mesh.positions[t[1] as usize] - a;
        let e2 = mesh.positions[t[2] as usize] - a;
        let p = dir.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-6 {
            return false;
        }
        let inv_det = 1.0 / det;
        let tv = from - a;
        let u = tv.dot(p) * inv_det;
        if !(0.0..=1.0).contains(&u) {
            return false;
        }
        let q = tv.cross(e1);
        let v = dir.dot(q) * inv_det;
        if v < 0.0 || u + v > 1.0 {
            return false;
        }
        e2.dot(q) * inv_det > 1e-4
    })
}

/// Legacy pole fixtures can put the virtual `[maplight]` behind the emitting mesh
/// (Spandau's Ufo Big puts it above the pole cap, inside the head; Thüringer Wald's
/// concrete-mast lamps put it just outside a head that encloses its emitter). The source
/// was authored for an unoccluded light map, not as a bulb hidden behind opaque geometry.
/// Require a pole. A directional effect must face away from the source, with that mesh
/// standing between the two: the source may be inside it, or the emitter may be inside
/// it and within reach of a source in open air behind the head. An omnidirectional effect at
/// the source's exact position is the lamp's own bulb wherever the fixture lies
/// (St-Servan's Eclatec Index has it above its head). An unrelated effect elsewhere on
/// the same fixture does not qualify the source.
pub(super) fn embedded_pole_light(ot: &ObjectType, source: glam::Vec3) -> bool {
    ot.sco.crash_mode_pole.is_some()
        && ot
            .meshes
            .iter()
            .zip(&ot.mesh_def_index)
            .any(|(mesh, &def)| {
                let md = &ot.model.meshes[def];
                md.light_enh_2.iter().any(|effect| {
                    if effect.omni {
                        source == glam::Vec3::from(effect.pos)
                    } else {
                        let emitter = glam::Vec3::from(effect.pos);
                        let to_source = source - emitter;
                        to_source.dot(glam::Vec3::from(effect.dir)) < 0.0
                            && (mesh_encloses_light(&mesh.0, source)
                                || (to_source.length() <= POLE_LAMP_SOURCE_REACH
                                    && outward_ray_is_clear(
                                        &mesh.0,
                                        source,
                                        to_source.normalize(),
                                    )
                                    && mesh_encloses_light(&mesh.0, emitter)))
                    }
                })
            })
}

/// The most a street lamp measures across: a bus shelter, whose roof and walls do shadow the
/// lamp in it, is wider (the slimmest installed one 1.4 m).
const SLIM_FIXTURE_ACROSS: f32 = 0.9;
/// The longest arm of a street lamp; a wall or a fence with a light goes on for longer.
const SLIM_FIXTURE_LENGTH: f32 = 6.0;

/// Whether a slim fixture - a street lamp, a bollard, a light strip - stands between its own
/// `[maplight]` and the ground beneath it. Many lamps write the source into their opaque head or
/// just above it without a `[crashmode_pole]` or a matching effect (Thüringer Wald's
/// Str_Lampe_04, the gas lights and the GDR lamps of Spandau): their own shadow was a black disc
/// round the foot, or all of the light (#5511). A post that only draws its line on the ground
/// keeps its shadow.
pub(super) fn slim_fixture_shades_its_foot(ot: &ObjectType, source: glam::Vec3) -> bool {
    let points = || ot.meshes.iter().flat_map(|m| &m.0.positions);
    let low = points().fold(glam::Vec3::MAX, |a, p| a.min(*p));
    let high = points().fold(glam::Vec3::MIN, |a, p| a.max(*p));
    let size = high - low;
    if size.x.min(size.y) > SLIM_FIXTURE_ACROSS || size.x.max(size.y) > SLIM_FIXTURE_LENGTH {
        return false;
    }
    // Rings on the ground round the foot (a head to hang up has its foot at its own height). A
    // post's line takes up to 5 of 48 directions in the installed lamps, a head beside the
    // source from 9.
    const RAYS: usize = 48;
    let height = source.z.max(2.0);
    [1.0, 2.0, 3.0].iter().any(|ring| {
        let shaded = (0..RAYS)
            .filter(|&k| {
                let (y, x) = (k as f32 * std::f32::consts::TAU / RAYS as f32).sin_cos();
                let ray = glam::Vec3::new(x * ring, y * ring, -height).normalize();
                ot.meshes
                    .iter()
                    .any(|m| !outward_ray_is_clear(&m.0, source, ray))
            })
            .count();
        shaded * 8 >= RAYS
    })
}

/// Per `[maplight]`: whether its own fixture is left out of its shadow map (the same for every
/// placement of the type: its meshes are walked once).
pub(crate) fn own_lights(ot: &ObjectType) -> &[bool] {
    ot.embedded_lights.get_or_init(|| {
        ot.sco
            .map_lights
            .iter()
            .map(|ml| {
                let source = glam::Vec3::from(ml.pos);
                // (a petrol station's lamp is written into its canopy, which kept it off the ground)
                ot.sco.is_petrol_station
                    || embedded_pole_light(ot, source)
                    || slim_fixture_shades_its_foot(ot, source)
            })
            .collect()
    })
}

/// Generalized winding number: an enclosed point subtends a full sphere. This works
/// with either winding and duplicated seams, unlike a bounding-box containment test.
pub(super) fn mesh_encloses_light(mesh: &MeshData, source: glam::Vec3) -> bool {
    let source = source.as_dvec3();
    let angle: f64 = mesh
        .indices
        .chunks_exact(3)
        .map(|t| {
            let [a, b, c] =
                [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize].as_dvec3() - source);
            2.0 * a.dot(b.cross(c)).atan2(
                a.length() * b.length() * c.length()
                    + a.dot(b) * c.length()
                    + b.dot(c) * a.length()
                    + c.dot(a) * b.length(),
            )
        })
        .sum();
    angle.abs() > 2.0 * std::f64::consts::PI
}
