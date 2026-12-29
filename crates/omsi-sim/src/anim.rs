//! `[newanim]` evaluation: turns script variables into per-mesh transforms.
//!
//! All maths happens in the model frame (x right, y forward, z up). `anim_rot` rotates about
//! the local **x** axis of the origin frame, `anim_trans` translates along it (doors use
//! `origin_rot_y -90` to turn that axis up, wheels spin about it directly, a blind slides along
//! it); `origin_*` commands move/rotate that frame, `origin_from_mesh` takes the mesh's stored
//! pivot matrix whose first row is that axis. Angles are used with the sign the file gives
//! them, and the blocks of one mesh are composed in file order (the first listed acts on the
//! mesh first), which with column vectors means the product is built from the right.

use glam::{Mat4, Quat, Vec3};
use omsi_model::{AnimKind, AnimOrigin, Animation, MeshDef};
use omsi_script::VarId;

const WHEEL_HANDOVER_SECONDS: f32 = 0.12;

/// Which physical input supplied the local player's last animation step.
#[derive(Default)]
pub(crate) struct CabWheel {
    source: Option<u64>,
    remaining: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct CabWheelFrame {
    /// Physical position expressed on the model's axle-lock span, in radians.
    axle_equivalent: Option<f32>,
    changed: bool,
    mix: f32,
}

impl CabWheel {
    pub(crate) fn step(
        &mut self,
        wheel: Option<(u64, f32)>,
        lock_deg: f32,
        dt: f32,
    ) -> Option<CabWheelFrame> {
        let wheel = wheel.filter(|&(_, position)| {
            position.is_finite() && lock_deg.is_finite() && lock_deg > 0.0
        });
        let source = wheel.map(|(id, _)| id);
        let changed = self.source != source;
        if changed {
            self.source = source;
            self.remaining = WHEEL_HANDOVER_SECONDS;
        }
        let mix = self.remaining / WHEEL_HANDOVER_SECONDS;
        self.remaining = (self.remaining - dt.max(0.0)).max(0.0);
        (wheel.is_some() || mix > 0.0).then(|| CabWheelFrame {
            axle_equivalent: wheel.map(|(_, p)| p.clamp(-1.0, 1.0) * lock_deg.to_radians()),
            changed,
            mix,
        })
    }
}

/// The shown angle is separate from the model's normal animation state so that
/// switching away from a physical wheel returns to the already-running animation.
#[derive(Debug, Clone, Default)]
struct WheelAnimation {
    shown: Option<f32>,
    from: f32,
}

impl WheelAnimation {
    fn angle(&mut self, a: &Animation, base: f32, wheel: Option<CabWheelFrame>) -> f32 {
        let Some(wheel) = wheel else {
            self.shown = Some(base);
            return base;
        };
        let target = wheel
            .axle_equivalent
            .map_or(base, |p| p * a.factor + a.offset);
        if wheel.changed {
            self.from = self.shown.unwrap_or(target);
        }
        let shown = target + (self.from - target) * wheel.mix;
        self.shown = Some(shown);
        shown
    }
}

/// Runtime state of one animation (smoothed value).
#[derive(Debug, Clone)]
pub struct AnimState {
    pub var: Option<VarId>,
    pub value: f32,
    pub initialized: bool,
    wheel: Option<Box<WheelAnimation>>,
    origin_inv: Mat4,
    last_angle: Option<u32>,
    last_mat: Mat4,
}

/// Precomputed animation chain for one mesh.
#[derive(Debug, Clone)]
pub struct MeshAnimator {
    pub anims: Vec<(Animation, Mat4, AnimState)>,
    pub parent: Option<usize>,
}

/// Convert an o3d pivot matrix (D3D frame, column-vector form) to the model frame.
pub fn pivot_from_mesh(m: &omsi_o3d::Mesh) -> Mat4 {
    let s = Mat4::from_cols_array(&[
        1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]);
    s * m.transform * s
}

pub fn origin_matrix(origins: &[AnimOrigin], pivot: Mat4) -> Mat4 {
    let mut m = Mat4::IDENTITY;
    for o in origins {
        m = match o {
            AnimOrigin::Trans(t) => m * Mat4::from_translation(Vec3::from_array(*t)),
            AnimOrigin::RotX(a) => m * Mat4::from_rotation_x(-a.to_radians()),
            AnimOrigin::RotY(a) => m * Mat4::from_rotation_y(-a.to_radians()),
            AnimOrigin::RotZ(a) => m * Mat4::from_rotation_z(-a.to_radians()),
            // Omsi.exe (0x5ef470) starts again from the pivot, whatever origin came before
            AnimOrigin::FromMesh => pivot,
        };
    }
    m
}

impl MeshAnimator {
    pub fn new(def: &MeshDef, pivot: Mat4, resolve: impl Fn(&str) -> Option<VarId>) -> Self {
        let anims = def
            .animations
            .iter()
            .map(|a| {
                let var = resolve(&a.variable);
                if var.is_none() && !a.variable.is_empty() {
                    log::warn!("animation variable {} not found", a.variable);
                }
                let origin = origin_matrix(&a.origins, pivot);
                (
                    a.clone(),
                    origin,
                    AnimState {
                        var,
                        value: 0.0,
                        initialized: false,
                        wheel: (a.cab_wheel && a.kind == Some(AnimKind::Rot))
                            .then(|| Box::new(WheelAnimation::default())),
                        origin_inv: origin.inverse(),
                        last_angle: None,
                        last_mat: Mat4::IDENTITY,
                    },
                )
            })
            .collect();
        Self {
            anims,
            parent: None,
        }
    }

    /// Bind the animations on `name` that found no variable when the vehicle was made to
    /// `id`, a variable only the model names that was created since (#3887).
    pub fn bind_missing(&mut self, name: &str, id: VarId) {
        for (a, _, st) in &mut self.anims {
            if st.var.is_none() && a.variable.trim().eq_ignore_ascii_case(name.trim()) {
                st.var = Some(id);
            }
        }
    }

    pub fn has_animations(&self) -> bool {
        !self.anims.is_empty() || self.parent.is_some()
    }

    /// Where the variables have the mesh, with no smoothing and no state touched.
    pub fn settled(&self, vars: &[f32]) -> Mat4 {
        self.anims
            .iter()
            .fold(Mat4::IDENTITY, |m, (a, origin, st)| {
                let v = st.var.and_then(|v| vars.get(v as usize)).unwrap_or(&0.0);
                animation_transform(a.kind, *origin, st.origin_inv, v * a.factor + a.offset) * m
            })
    }

    /// Advance smoothing and return the mesh-space transform.
    pub fn update(&mut self, dt: f32, vars: &[f32]) -> Mat4 {
        self.update_with_physical_wheel(dt, vars, None)
    }

    pub(crate) fn update_with_physical_wheel(
        &mut self,
        dt: f32,
        vars: &[f32],
        wheel: Option<CabWheelFrame>,
    ) -> Mat4 {
        self.update_shaken(dt, vars, wheel, 0.0)
    }

    /// `update_with_physical_wheel` with the cab's steering wheel turned `shake` degrees
    /// further (#3555, `VehicleInstance::cab_wheel_shake`; the way the model turns it for a
    /// steer to the right): shown only, the smoothed value and the scripts' variable are
    /// left as they are.
    pub(crate) fn update_shaken(
        &mut self,
        dt: f32,
        vars: &[f32],
        wheel: Option<CabWheelFrame>,
        shake: f32,
    ) -> Mat4 {
        if self.anims.is_empty() {
            return Mat4::IDENTITY;
        }
        let mut m = Mat4::IDENTITY;
        for (idx, (a, origin, st)) in self.anims.iter_mut().enumerate() {
            let target = st.var.map(|v| vars[v as usize]).unwrap_or(0.0) * a.factor + a.offset;
            // (one NaN of a script would stay in the smoothed value for good)
            if !st.initialized || !st.value.is_finite() {
                st.value = target;
                st.initialized = true;
            } else {
                let mut v = target;
                if a.delay > 0.0 {
                    // `delay` is a rate, not a time: the value closes the gap to its target
                    // at `delay` per second (the SD200's handbrake lever says `delay 10`,
                    // its doors 3 to 4). Read as a time constant it made the handbrake
                    // crawl for ten seconds.
                    let k = (dt * a.delay).min(1.0);
                    v = st.value + (target - st.value) * k;
                }
                if a.max_speed > 0.0 {
                    let max_step = a.max_speed * dt;
                    v = st.value + (v - st.value).clamp(-max_step, max_step);
                }
                st.value = v;
            }
            // The original multiplies its matrices the Direct3D way round (a row vector
            // times the matrix), so a mesh with several [newanim] blocks is transformed by
            // the first one first and the later ones act on the result; written with column
            // vectors that is the reverse product. The SD200's wiper blade proves it: its
            // four blocks are its own two rotations about the arm's tip followed by the
            // arm's own two about the arm's base, and composed the other way round the
            // blade leaves the arm 1.2 m behind. Angles keep the same sign as the origin
            // rotations they are measured in (both are read in the original's left-handed
            // frame, so both change sign here) - with only one of them flipped the wiper
            // sweeps down into the bonnet instead of across the glass.
            let angle = st
                .wheel
                .as_mut()
                .map_or(st.value, |state| state.angle(a, st.value, wheel))
                + if st.wheel.is_some() {
                    shake * a.factor.signum()
                } else {
                    0.0
                };
            let bits = angle.to_bits();
            if st.last_angle != Some(bits) {
                st.last_mat = animation_transform(a.kind, *origin, st.origin_inv, angle);
                st.last_angle = Some(bits);
            }
            if idx == 0 {
                m = st.last_mat;
            } else {
                m = st.last_mat * m;
            }
        }
        m
    }
}

fn animation_transform(kind: Option<AnimKind>, origin: Mat4, origin_inv: Mat4, angle: f32) -> Mat4 {
    let local = match kind {
        Some(AnimKind::Rot) => Mat4::from_quat(Quat::from_rotation_x(-angle.to_radians())),
        Some(AnimKind::Trans) => Mat4::from_translation(Vec3::new(angle, 0.0, 0.0)),
        None => Mat4::IDENTITY,
    };
    origin * local * origin_inv
}

/// `[animparent]`: a mesh hangs on the mesh whose `[mesh_ident]` it names and moves with
/// it (the NL202's changer, ticket printer and IBIS keys ride on the cash desk, which
/// swings with the driver's door). Sets the parent of every mesh, `defs` being the
/// meshes in the order the animators have them. A name nobody carries leaves the mesh
/// on its own, like the original. The parent is looked for among the meshes before this
/// one, the last of them that carries the name (Omsi.exe resolves `[animparent]` as it
/// reads the file, 0x5f1b3x: door variants that reuse their arms' names hung the later
/// variant's leaves on the first variant's arm, #348); one listed only after it is taken
/// as a last resort.
pub fn link_parents(animators: &mut [MeshAnimator], defs: &[&MeshDef]) {
    // `OMSI_NO_ANIMPARENT=1`: every mesh on its own, for an A/B
    if omsi_cfg::flags::OMSI_NO_ANIMPARENT.is_set() {
        return;
    }
    for (i, a) in animators.iter_mut().enumerate() {
        a.parent = defs
            .get(i)
            .and_then(|d| d.anim_parent.as_deref())
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .and_then(|name| {
                let named = |d: &&&MeshDef| {
                    d.mesh_ident
                        .as_deref()
                        .map(|m| m.trim().eq_ignore_ascii_case(name))
                        .unwrap_or(false)
                };
                // (one only listed after it: taken all the same, as before)
                defs[..i.min(defs.len())]
                    .iter()
                    .rposition(|d| named(&d))
                    .or_else(|| defs.iter().position(|d| named(&d)))
            })
            .filter(|p| *p != i);
    }
}

/// Precompute the flat topological `(child, parent)` order for `apply_parent_order`,
/// matching `apply_parents` exactly (including deep/reverse chains and cycle-breaking).
pub fn parent_order(animators: &[MeshAnimator]) -> Vec<(usize, usize)> {
    if animators.iter().all(|a| a.parent.is_none()) {
        return Vec::new();
    }
    let n = animators.len();
    let mut done = vec![false; n];
    let mut chain: Vec<usize> = Vec::new();
    let mut order: Vec<(usize, usize)> = Vec::new();
    for start in 0..n {
        chain.clear();
        let mut k = start;
        while !done[k] {
            if chain.contains(&k) {
                break;
            }
            chain.push(k);
            match animators[k].parent.filter(|p| *p < n) {
                Some(p) => k = p,
                None => break,
            }
        }
        for &c in chain.iter().rev() {
            if done[c] {
                continue;
            }
            if let Some(p) = animators[c].parent.filter(|p| *p < n && done[*p]) {
                order.push((c, p));
            }
            done[c] = true;
        }
    }
    order
}

/// Apply precomputed `(child, parent)` transforms in place with zero allocations.
#[inline]
pub fn apply_parent_order(order: &[(usize, usize)], transforms: &mut [Mat4]) {
    let n = transforms.len();
    for &(c, p) in order {
        if c < n && p < n {
            transforms[c] = transforms[p] * transforms[c];
        }
    }
}

/// Put the parents' movement onto their children: a child's own animation happens in the
/// model frame first, then everything its parent chain does (the original multiplies the
/// child's matrix by the parent's, row-vector style). Parents may be listed after their
/// children and chains may be deep; a loop is cut where it closes.
pub fn apply_parents(animators: &[MeshAnimator], transforms: &mut [Mat4]) {
    let n = transforms.len().min(animators.len());
    let order = parent_order(&animators[..n]);
    apply_parent_order(&order, &mut transforms[..n]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn animator(parent: Option<usize>) -> MeshAnimator {
        MeshAnimator {
            anims: Vec::new(),
            parent,
        }
    }

    #[test]
    fn origin_from_mesh_drops_the_origins_before_it() {
        let pivot = Mat4::from_translation(Vec3::new(-1.1, 5.3, 1.4));
        let before = AnimOrigin::Trans([-1.1, 5.3, 1.4]);
        let after = AnimOrigin::RotY(-90.0);
        let m = origin_matrix(&[before, AnimOrigin::FromMesh, after.clone()], pivot);
        assert!(m.abs_diff_eq(pivot * origin_matrix(&[after], Mat4::IDENTITY), 1e-6));
        let turned = animation_transform(Some(AnimKind::Rot), m, m.inverse(), 180.0);
        let centre = Vec3::new(-1.1, 5.3, 1.4);
        assert!(turned.transform_point3(centre).abs_diff_eq(centre, 1e-5));
    }

    #[test]
    fn parents_compose_down_the_chain() {
        // 2 -> 0 -> 1 (the parent of 0 is listed after it)
        let mut a = vec![animator(Some(1)), animator(None), animator(Some(0))];
        let t0 = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        let t1 = Mat4::from_rotation_z(0.5);
        let t2 = Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0));
        let mut xf = vec![t0, t1, t2];
        apply_parents(&a, &mut xf);
        assert!(xf[1].abs_diff_eq(t1, 1e-6));
        assert!(xf[0].abs_diff_eq(t1 * t0, 1e-6));
        assert!(xf[2].abs_diff_eq(t1 * t0 * t2, 1e-6));
        // a loop is cut instead of hanging
        a[1].parent = Some(2);
        let mut xf = vec![t0, t1, t2];
        apply_parents(&a, &mut xf);
        assert!(xf.iter().all(|m| m.is_finite()));
    }

    #[test]
    fn parents_found_by_mesh_ident() {
        let desk = MeshDef {
            mesh_ident: Some("zahltisch".into()),
            ..Default::default()
        };
        let key = MeshDef {
            anim_parent: Some("Zahltisch ".into()),
            ..Default::default()
        };
        let lost = MeshDef {
            anim_parent: Some("nobody".into()),
            ..Default::default()
        };
        let mut a = vec![animator(None), animator(None), animator(None)];
        link_parents(&mut a, &[&key, &desk, &lost]);
        assert_eq!(
            a.iter().map(|a| a.parent).collect::<Vec<_>>(),
            vec![Some(1), None, None]
        );
        // two door variants with the same arm names: each leaf hangs on the arm before it
        let arm_a = MeshDef {
            mesh_ident: Some("arm".into()),
            ..Default::default()
        };
        let leaf_a = MeshDef {
            anim_parent: Some("arm".into()),
            ..Default::default()
        };
        let arm_b = MeshDef {
            mesh_ident: Some("arm".into()),
            ..Default::default()
        };
        let leaf_b = MeshDef {
            anim_parent: Some("arm".into()),
            ..Default::default()
        };
        let mut a = vec![
            animator(None),
            animator(None),
            animator(None),
            animator(None),
        ];
        link_parents(&mut a, &[&arm_a, &leaf_a, &arm_b, &leaf_b]);
        assert_eq!(
            a.iter().map(|a| a.parent).collect::<Vec<_>>(),
            vec![None, Some(0), None, Some(2)]
        );
    }

    #[test]
    fn animator_cache_and_parent_order_match_direct_eval() {
        let def = MeshDef {
            animations: vec![
                Animation {
                    kind: Some(AnimKind::Rot),
                    variable: "door".into(),
                    factor: 90.0,
                    offset: 10.0,
                    origins: vec![AnimOrigin::Trans([1.0, 2.0, 0.5]), AnimOrigin::RotY(-90.0)],
                    ..Default::default()
                },
                Animation {
                    kind: Some(AnimKind::Trans),
                    variable: "slide".into(),
                    factor: 0.5,
                    offset: 0.1,
                    origins: vec![AnimOrigin::Trans([0.0, -1.0, 0.0])],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut anim = MeshAnimator::new(&def, Mat4::IDENTITY, |name| match name {
            "door" => Some(0),
            "slide" => Some(1),
            _ => None,
        });
        let expected = |door: f32, slide: f32| {
            let o0 = origin_matrix(&def.animations[0].origins, Mat4::IDENTITY);
            let o1 = origin_matrix(&def.animations[1].origins, Mat4::IDENTITY);
            let a0 = door * 90.0 + 10.0;
            let a1 = slide * 0.5 + 0.1;
            let m0 = animation_transform(Some(AnimKind::Rot), o0, o0.inverse(), a0);
            let m1 = animation_transform(Some(AnimKind::Trans), o1, o1.inverse(), a1);
            m1 * m0
        };
        // First eval populates cache, second hits cache with identical inputs, third updates.
        for (door, slide) in [
            (0.0, 0.0),
            (0.0, 0.0),
            (0.75, 0.4),
            (0.75, 0.4),
            (1.0, -0.2),
        ] {
            let got = anim.update(1.0 / 60.0, &[door, slide]);
            let want = expected(door, slide);
            assert!(
                got.abs_diff_eq(want, 1e-5),
                "mismatch for ({door}, {slide})"
            );
        }
        // Precomputed parent_order matches apply_parents across chains and cycles.
        let chain = vec![
            animator(Some(3)),
            animator(Some(0)),
            animator(None),
            animator(Some(2)),
        ];
        let base = vec![
            Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0)),
            Mat4::from_rotation_z(0.3),
            Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0)),
            Mat4::from_rotation_x(-0.4),
        ];
        let mut via_apply = base.clone();
        apply_parents(&chain, &mut via_apply);
        let order = parent_order(&chain);
        let mut via_order = base;
        apply_parent_order(&order, &mut via_order);
        for (a, b) in via_apply.iter().zip(via_order.iter()) {
            assert!(a.abs_diff_eq(*b, 1e-6));
        }
    }
}
