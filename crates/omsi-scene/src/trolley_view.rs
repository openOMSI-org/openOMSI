//! Trolleybus gear on screen: the overhead wires of a map, a bus's poles and ropes, and the
//! arcs where its current breaks (sparks, the flash they throw on the wire and the roof).
//! What they do comes from `omsi_trolley`; this only draws it.

use crate::arc_fx::ArcFx;
use glam::{DVec3, Mat4, Vec2, Vec3};
use omsi_geometry::MeshData;
use omsi_render::{AlphaMode, Corona, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::VehicleInstance;
use omsi_trolley::{PoleMode, Spark, WireNet};
use std::sync::Arc;

/// Radius of a contact wire as it is drawn (m; the real one is 6 to 7 mm).
const WIRE_RADIUS: f32 = 0.0085;
/// Wires of a chunk lie in one 160 m cell.
const CHUNK: f64 = 160.0;

/// A tube of `radius` along `pts`, appended to `m` (the points are local).
fn tube(m: &mut MeshData, pts: &[Vec3], radius: f32, sides: usize) {
    if pts.len() < 2 {
        return;
    }
    let base = m.positions.len() as u32;
    let first = m.indices.len() as u32;
    for (i, p) in pts.iter().enumerate() {
        let t = if i + 1 < pts.len() {
            (pts[i + 1] - *p).normalize_or(Vec3::Y)
        } else {
            (*p - pts[i - 1]).normalize_or(Vec3::Y)
        };
        let up = if t.z.abs() > 0.95 { Vec3::X } else { Vec3::Z };
        let a = t.cross(up).normalize_or(Vec3::X);
        let b = t.cross(a).normalize_or(Vec3::Z);
        for s in 0..sides {
            let ang = s as f32 / sides as f32 * std::f32::consts::TAU;
            let n = a * ang.cos() + b * ang.sin();
            m.positions.push(*p + n * radius);
            m.normals.push(n);
            m.uvs.push(Vec2::new(i as f32, s as f32 / sides as f32));
        }
    }
    for i in 0..pts.len() as u32 - 1 {
        for s in 0..sides as u32 {
            let (a, b) = (
                base + i * sides as u32 + s,
                base + i * sides as u32 + (s + 1) % sides as u32,
            );
            let (c, d) = (a + sides as u32, b + sides as u32);
            m.indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    let count = m.indices.len() as u32 - first;
    match m.ranges.last_mut() {
        Some(r) if r.0 + r.1 == first && r.2 == 0 => r.1 += count,
        _ => m.ranges.push((first, count, 0)),
    }
}

fn new_mesh() -> MeshData {
    MeshData {
        one_sided: false,
        ..Default::default()
    }
}

/// A switch as it is drawn: the frog's body and the tongue that lies along the way it is set
/// to, and a lamp beside it (green straight, amber to the branch).
struct FrogDraw {
    tongue: usize,
    pos: DVec3,
    straight: Vec3,
    branch: Vec3,
    branch_set: bool,
}

/// What shows one pole of the player's bus.
struct PoleDraw {
    boom: usize,
    rope: usize,
}

pub struct TrolleyView {
    net: Arc<WireNet>,
    chunk_count: usize,
    frogs: Vec<FrogDraw>,
    poles: Vec<PoleDraw>,
    arc_fx: ArcFx,
    /// What this view put in the scene itself (frogs, insulators, poles and ropes): taken out
    /// again by `release`. The wires lie in the scene once for all the buses of a map.
    owned: Vec<usize>,
    meshes: Vec<MeshId>,
    mats: Vec<MaterialId>,
    /// Sparks the view has taken from the bus's rig since it began (for logs and tests).
    pub sparks_seen: u32,
}

fn show_default_switches(splines: bool, debug: bool) -> bool {
    splines || debug
}

impl TrolleyView {
    pub fn new(renderer: &Renderer, scene: &mut Scene, net: Arc<WireNet>) -> TrolleyView {
        let mat_wire = renderer.add_material(
            scene,
            None,
            AlphaMode::Opaque,
            [0.2, 0.17, 0.15, 1.0],
            false,
        );
        let mut cells: hashbrown::HashMap<(i32, i32), Vec<usize>> = hashbrown::HashMap::new();
        for (i, s) in net.spans.iter().enumerate() {
            let mid = s.pts[s.pts.len() / 2];
            cells
                .entry((
                    (mid.x / CHUNK).floor() as i32,
                    (mid.y / CHUNK).floor() as i32,
                ))
                .or_default()
                .push(i);
        }
        let mut chunk_count = 0usize;
        // (the wires are the map's, not the bus's: drawn by the first bus of the map, left in the
        // scene for the others and for after it has gone)
        let key = Arc::as_ptr(&net) as usize;
        let drawn = scene.trolley_wire_drawn.contains(&key);
        if !drawn && !net.drawn_by_map {
            scene.trolley_wire_drawn.push(key);
        }
        let mut owned: Vec<usize> = Vec::new();
        let mut meshes: Vec<MeshId> = Vec::new();
        for (_, spans) in cells.into_iter().filter(|_| !net.drawn_by_map && !drawn) {
            let centre = net.spans[spans[0]].pts[0];
            let mut m = new_mesh();
            for si in spans {
                let s = &net.spans[si];
                for side in 0..2u8 {
                    let h = s.spacing * 0.5 * if side == 0 { 1.0 } else { -1.0 };
                    let pts: Vec<Vec3> = s
                        .pts
                        .iter()
                        .zip(&s.mit)
                        .map(|(p, mt)| (*p + *mt * h as f64 - centre).as_vec3())
                        .collect();
                    tube(&mut m, &pts, WIRE_RADIUS, 5);
                }
            }
            if m.indices.is_empty() {
                continue;
            }
            renderer.begin_object(scene);
            let mesh = renderer.add_mesh(scene, &m);
            let instance =
                renderer.add_instance(scene, mesh, centre, Mat4::IDENTITY, vec![mat_wire]);
            scene.instances[instance].casts_shadow = false;
            chunk_count += 1;
        }
        // the frogs and the insulators
        let mut frogs = Vec::new();
        let mat_body =
            renderer.add_material(scene, None, AlphaMode::Opaque, [0.1, 0.1, 0.11, 1.0], false);
        let mat_tongue = renderer.add_material(
            scene,
            None,
            AlphaMode::Opaque,
            [0.75, 0.55, 0.12, 1.0],
            false,
        );
        let mat_ins = renderer.add_material(
            scene,
            None,
            AlphaMode::Opaque,
            [0.62, 0.6, 0.55, 1.0],
            false,
        );
        let mark_frogs = show_default_switches(
            net.drawn_by_map,
            omsi_cfg::flags::OMSI_DEBUG_TROLLEY.is_set(),
        );
        for sw in net.switches.iter().filter(|_| mark_frogs) {
            let node = &net.nodes[sw.node as usize];
            let toe = net.end_dir(sw.toe);
            let (straight, branch) = (net.end_dir(sw.straight), net.end_dir(sw.branch));
            let f = -toe;
            let mut body = new_mesh();
            for side in [-0.3f32, 0.3] {
                let r = Vec3::new(f.y as f32, -f.x as f32, 0.0) * side;
                let a = r - f.as_vec3() * 0.3;
                let b = r + f.as_vec3() * 0.3;
                tube(&mut body, &[a, b], 0.045, 8);
                // the hanger of the box
                tube(
                    &mut body,
                    &[(a + b) * 0.5, (a + b) * 0.5 + Vec3::Z * 0.35],
                    0.012,
                    4,
                );
            }
            tube(
                &mut body,
                &[
                    Vec3::new(f.y as f32, -f.x as f32, 0.0) * -0.3 + Vec3::Z * 0.35,
                    Vec3::new(f.y as f32, -f.x as f32, 0.0) * 0.3 + Vec3::Z * 0.35,
                ],
                0.03,
                6,
            );
            renderer.begin_object(scene);
            let bm = renderer.add_mesh(scene, &body);
            meshes.push(bm);
            owned.push(renderer.add_instance(scene, bm, node.pos, Mat4::IDENTITY, vec![mat_body]));
            let mut tg = new_mesh();
            tube(&mut tg, &[Vec3::ZERO, Vec3::Y * 1.8], 0.022, 6);
            renderer.begin_object(scene);
            let tm = renderer.add_mesh(scene, &tg);
            meshes.push(tm);
            let tongue = renderer.add_instance(
                scene,
                tm,
                node.pos + DVec3::Z * 0.2,
                Mat4::IDENTITY,
                vec![mat_tongue],
            );
            owned.push(tongue);
            frogs.push(FrogDraw {
                tongue,
                pos: node.pos,
                straight: straight.as_vec3(),
                branch: branch.as_vec3(),
                branch_set: !net.switch_branch(frogs.len()),
            });
        }
        for node in net
            .nodes
            .iter()
            .filter(|n| n.insulator > 0.0 && n.switch.is_none())
        {
            let Some(&(si, e)) = node.ends.first() else {
                continue;
            };
            let dir = net.end_dir((si, e));
            let spacing = net.spans[si as usize].spacing;
            let mut m = new_mesh();
            for side in [-0.5f32, 0.5] {
                let r = Vec3::new(dir.y as f32, -dir.x as f32, 0.0) * spacing * side;
                let half = (node.insulator * 0.5).max(0.25);
                tube(
                    &mut m,
                    &[r - dir.as_vec3() * half, r + dir.as_vec3() * half],
                    0.028,
                    6,
                );
            }
            renderer.begin_object(scene);
            let im = renderer.add_mesh(scene, &m);
            meshes.push(im);
            owned.push(renderer.add_instance(scene, im, node.pos, Mat4::IDENTITY, vec![mat_ins]));
        }
        let mut mats = vec![mat_body, mat_tongue, mat_ins];
        if chunk_count == 0 {
            mats.push(mat_wire);
        }
        log::info!(
            "trolley wires: {} spans in {} chunks, {} frogs",
            net.spans.len(),
            chunk_count,
            frogs.len()
        );
        TrolleyView {
            net,
            chunk_count,
            frogs,
            poles: Vec::new(),
            arc_fx: ArcFx::default(),
            owned,
            meshes,
            mats,
            sparks_seen: 0,
        }
    }

    /// The bus is gone: its poles, ropes, frogs and insulators leave the scene (the wires of
    /// the map stay: they are the map's).
    pub fn release(&mut self, renderer: &Renderer, scene: &mut Scene) {
        for i in self.owned.drain(..) {
            renderer.remove_instance(scene, i);
        }
        for m in self.meshes.drain(..) {
            renderer.free_mesh(scene, m);
        }
        for m in self.mats.drain(..) {
            renderer.free_material(scene, m);
        }
        self.poles.clear();
        self.frogs.clear();
        self.arc_fx.clear_particles();
    }

    pub fn net(&self) -> &Arc<WireNet> {
        &self.net
    }

    fn build_poles(&mut self, renderer: &Renderer, scene: &mut Scene, vehicle: &VehicleInstance) {
        let Some(g) = vehicle.trolley.as_deref() else {
            return;
        };
        let mat_pole = renderer.add_material(
            scene,
            None,
            AlphaMode::Opaque,
            [0.16, 0.17, 0.18, 1.0],
            false,
        );
        let mut rope = new_mesh();
        tube(&mut rope, &[Vec3::ZERO, Vec3::Y], 0.007, 4);
        renderer.begin_object(scene);
        let unit_rope = renderer.add_mesh(scene, &rope);
        self.meshes.push(unit_rope);
        self.mats.push(mat_pole);
        for p in &g.rig.poles {
            let l = p.def.length;
            let mut m = new_mesh();
            tube(&mut m, &[Vec3::ZERO, Vec3::Y * 0.4], 0.055, 8);
            tube(&mut m, &[Vec3::Y * 0.4, Vec3::Y * l], 0.04, 8);
            // the shoe and its head
            tube(
                &mut m,
                &[Vec3::Y * (l - 0.05), Vec3::Y * (l + 0.16)],
                0.05,
                6,
            );
            renderer.begin_object(scene);
            let mesh = renderer.add_mesh(scene, &m);
            self.meshes.push(mesh);
            let draw = p.def.visible;
            let [r, g, b] = p.def.rope_color;
            let mat_rope =
                renderer.add_material(scene, None, AlphaMode::Opaque, [r, g, b, 1.0], false);
            self.mats.push(mat_rope);
            let boom =
                renderer.add_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat_pole]);
            let ropei = renderer.add_instance(
                scene,
                unit_rope,
                DVec3::ZERO,
                Mat4::IDENTITY,
                vec![mat_rope],
            );
            scene.instances[boom].visible = draw;
            scene.instances[ropei].visible = draw && p.def.rope;
            scene.instances[boom].casts_shadow = true;
            self.owned.extend([boom, ropei]);
            self.poles.push(PoleDraw { boom, rope: ropei });
        }
    }

    /// Per frame: the poles and ropes of the bus where they are now, and the arcs it has
    /// struck since the last frame.
    pub fn update(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        dt: f32,
        vehicle: &mut VehicleInstance,
    ) {
        if self.poles.is_empty() && vehicle.trolley.is_some() {
            self.build_poles(renderer, scene, vehicle);
        }
        // the tongues lie along the way the frogs are set to
        for (i, f) in self.frogs.iter_mut().enumerate() {
            let branch = self.net.switch_branch(i);
            if branch != f.branch_set {
                f.branch_set = branch;
                let d = if branch { f.branch } else { f.straight };
                let y = Vec3::new(d.x, d.y, -0.04).normalize();
                let x = y.cross(Vec3::Z).normalize_or(Vec3::X);
                let z = x.cross(y);
                renderer.set_transform(
                    scene,
                    f.tongue,
                    f.pos + DVec3::Z * 0.2,
                    Mat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), glam::Vec4::W),
                );
            }
        }
        let (pos, rot, bbox) = vehicle.trolley_frame();
        let rear = bbox.map_or(-5.5, |b| b[4] - b[1].abs() * 0.5);
        let legacy = vehicle
            .trolley
            .as_deref()
            .is_some_and(|g| g.rig.def.legacy.is_some());
        let sparks = {
            let Some(g) = vehicle.trolley.as_deref_mut() else {
                return;
            };
            for (k, p) in g.rig.poles.iter().enumerate() {
                let Some(d) = self.poles.get(k) else { continue };
                if !p.def.visible {
                    continue;
                }
                // (a bus whose model has folded poles of its own shows them while ours are down)
                let shown = !(legacy && p.mode == PoleMode::Down);
                // (a plain trolleybus's own raised pole mesh is turned by the pole's angles: the
                // drawn boom is for the buses that have none)
                if scene.instances[d.boom].visible != (shown && !legacy)
                    || scene.instances[d.rope].visible != (shown && p.def.rope)
                {
                    scene.invalidate_mirror_visibility();
                }
                scene.instances[d.boom].visible = shown && !legacy;
                scene.instances[d.rope].visible = shown && p.def.rope;
                let base = pos + rot.transform_point3(p.def.base).as_dvec3();
                let tip_local = Vec3::new(
                    p.psi.sin() as f32 * p.theta.cos() as f32,
                    -(p.psi.cos() as f32) * p.theta.cos() as f32,
                    p.theta.sin() as f32,
                ) * p.def.length;
                let dir_w = rot.transform_vector3(tip_local.normalize_or(Vec3::NEG_Y));
                let y = dir_w;
                let mut z = Vec3::Z - y * y.z;
                if z.length() < 0.05 {
                    z = rot.transform_vector3(Vec3::Y);
                }
                let z = z.normalize_or(Vec3::Z);
                let x = y.cross(z).normalize_or(Vec3::X);
                let m = Mat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), glam::Vec4::W);
                renderer.set_transform(scene, d.boom, base, m);
                // the rope from the tip down to the handle at the back
                let tip_w = base + (dir_w * p.def.length).as_dvec3();
                let back = || Vec3::new(p.def.base.x.signum() * 0.45, rear + 0.1, 0.9);
                let fixed = p.def.rope_pos.unwrap_or_else(back);
                let handle = pos + rot.transform_point3(fixed).as_dvec3();
                let v = (handle - tip_w).as_vec3();
                let len = v.length().max(0.05);
                let ry = v / len;
                let rz = {
                    let t = Vec3::Z - ry * ry.z;
                    if t.length() < 0.05 {
                        Vec3::X
                    } else {
                        t.normalize()
                    }
                };
                let rx = ry.cross(rz).normalize_or(Vec3::X);
                let rm = Mat4::from_cols(
                    (rx).extend(0.0),
                    (ry * len).extend(0.0),
                    rz.extend(0.0),
                    glam::Vec4::W,
                );
                renderer.set_transform(scene, d.rope, tip_w, rm);
            }
            g.rig.take_sparks()
        };
        for s in sparks {
            self.add_spark(s);
        }
        self.arc_fx.advance(dt);
    }

    fn add_spark(&mut self, s: Spark) {
        self.sparks_seen += 1;
        if omsi_cfg::flags::OMSI_DEBUG_TROLLEY.is_set() {
            log::info!(
                "trolley spark {:?}: {:.0} J, {:.0} A at ({:.1}, {:.1}, {:.2})",
                s.kind,
                s.energy,
                s.amps,
                s.pos.x,
                s.pos.y,
                s.pos.z
            );
        }
        self.arc_fx.add(s);
    }

    /// The arcs' glare and light, into this frame's lists (after the lamps were collected).
    pub fn push_effects(&self, scene: &mut Scene, vehicle: &VehicleInstance) {
        let (particles, flashes) = self.arc_fx.counts();
        if omsi_cfg::flags::OMSI_DEBUG_TROLLEY.is_set() && (particles != 0 || flashes != 0) {
            log::info!("trolley effects: {} sparks, {} flashes", particles, flashes);
        }
        // the frogs' lamps: green with the tongue straight, amber to the branch
        for f in &self.frogs {
            let (color, d) = if f.branch_set {
                ([1.0, 0.65, 0.1], f.branch)
            } else {
                ([0.2, 1.0, 0.3], f.straight)
            };
            let _ = d;
            scene.coronas.push(Corona {
                position: f.pos + DVec3::new(0.0, 0.0, 0.75),
                size: 0.18,
                color,
                brightness: 1.2,
                direction: Vec3::ZERO,
                cone_cos: -1.0,
                ..Default::default()
            });
        }
        self.arc_fx.push_particles(scene, true);
        // an open contact carrying current burns: a flickering glow at the shoe
        if let Some(g) = vehicle.trolley.as_deref() {
            if g.rig.arc > 0.0 {
                for p in g
                    .rig
                    .poles
                    .iter()
                    .filter(|p| p.mode == PoleMode::OnWire && !p.closed)
                {
                    let flick = 0.6 + 0.4 * ((self.arc_fx.rng() >> 5) as f32 % 1.0);
                    scene.coronas.push(Corona {
                        position: p.tip,
                        size: 0.08 + 0.1 * g.rig.arc,
                        color: [0.8, 0.88, 1.0],
                        brightness: 2.5 * flick,
                        direction: Vec3::ZERO,
                        cone_cos: -1.0,
                        ..Default::default()
                    });
                }
            }
        }
    }

    /// Chunks of wire and their centres, for tests.
    pub fn chunk_count(&self) -> usize {
        self.chunk_count
    }

    pub fn pole_instances(&self) -> Vec<usize> {
        self.poles.iter().map(|p| p.boom).collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spline_switch_visuals_stay_visible_without_debug() {
        assert!(super::show_default_switches(true, false));
        assert!(super::show_default_switches(true, true));
        assert!(super::show_default_switches(false, true));
        assert!(!super::show_default_switches(false, false));
    }
}
