use super::*;
struct OptEval {
    opt: String,
    vis_diff: Vec<(usize, bool)>,

    sig_meshes: Vec<usize>,
    opt_signals: Option<Vec<Env>>,
}

impl Vehicle {
    pub fn evaluate(&self, base: &Env, light: u8) -> Value {
        let EvalState {
            envs,
            visible,
            signals,
            live_writes,
        } = self.eval_state(base, light);

        // Pre-index which variables actually trigger scripts or material signals so pure [visible]
        // accessories can be probed in microseconds without re-running .osc programs.
        let mut signal_keys: HashSet<&str> = HashSet::new();
        for m in &self.meshes {
            for h in m.hints.values() {
                for k in h
                    .lights
                    .iter()
                    .chain(&h.swaps)
                    .map(|a| a.0.as_str())
                    .chain([h.scale.as_str()])
                {
                    if !k.is_empty() {
                        signal_keys.insert(k);
                    }
                }
            }
        }

        let probe_results: Vec<ProbeOut<'_>> = self
            .catalog
            .vars
            .par_iter()
            .map(|(key, v)| {
                let empty_out = || ProbeOut {
                    var: v,
                    active: false,
                    options: vec![],
                    toggled: vec![],
                    inside: None,
                    spots: vec![],
                };
                let eff_cat = v.category;
                // Hide script-computed internal outputs (written every frame via (S.L.<k>) and
                // never present in any .cti repaint, e.g. O550 vis_eluke_vorne / vis_felge).
                if !v.from_paint && live_writes.contains(key) {
                    return empty_out();
                }

                let mut opts: Vec<String> = v.options.keys().cloned().collect();
                opts.sort_by(|a, b| num(a).total_cmp(&num(b)));
                let cur_val = *base.get(key).unwrap_or(&0.);
                if !opts.iter().any(|o| (num(o) - cur_val).abs() < 1e-4) {
                    opts.push(cur_val.to_string());
                    opts.sort_by(|a, b| num(a).total_cmp(&num(b)));
                }

                let is_script_driver = self.parts.iter().any(|p| {
                    p.program.deps.contains_key(key)
                        || p.program.gates.values().any(|g| g.contains(key))
                });
                let is_signal_key = signal_keys.contains(key.as_str());

                let mut evals: Vec<OptEval> = vec![];
                let mut toggled_set: HashSet<usize> = HashSet::new();
                for opt in &opts {
                    let val = num(opt);
                    let mut vis_diff: Vec<(usize, bool)> = vec![];
                    let mut sig_meshes: Vec<usize> = vec![];
                    let mut opt_signals: Option<Vec<Env>> = None;
                    if !is_script_driver && eff_cat == 3 && !is_signal_key {
                        // Ultra-fast path: evaluate only target meshes with key=val
                        for &mi in &v.targets {
                            let m = &self.meshes[mi];
                            let env = &envs[m.part];
                            let shown = m.visible.is_empty()
                                || m.visible.iter().any(|g| {
                                    g.iter().all(|c| {
                                        let cv = if c.var == *key {
                                            val
                                        } else {
                                            *env.get(&c.var).unwrap_or(&0.)
                                        };
                                        c.neg
                                            != c.hi.map_or((cv - c.lo).abs() < 0.5, |hi| {
                                                cv >= c.lo && cv <= hi
                                            })
                                    })
                                });
                            if shown != visible[mi] && mesh_renderable(m, &signals) {
                                vis_diff.push((mi, shown));
                                toggled_set.insert(mi);
                            }
                        }
                    } else {
                        let mut pbase = base.clone();
                        pbase.insert(key.clone(), val);
                        let pst = self.eval_state(&pbase, light);
                        for (mi, (&bv, &pv)) in visible.iter().zip(&pst.visible).enumerate() {
                            if bv != pv {
                                let m = &self.meshes[mi];
                                let rend = if pv {
                                    mesh_renderable(m, &pst.signals)
                                } else {
                                    mesh_renderable(m, &signals)
                                };
                                if rend {
                                    vis_diff.push((mi, pv));
                                    toggled_set.insert(mi);
                                }
                            }
                        }
                        let (_, sm) = self.rendered_sig_diff(
                            &visible,
                            &signals,
                            &pst.visible,
                            &pst.signals,
                            light,
                            None,
                        );

                        sig_meshes = sm;
                        opt_signals = Some(pst.signals);
                    }
                    evals.push(OptEval {
                        opt: opt.clone(),
                        vis_diff,
                        sig_meshes,
                        opt_signals,
                    });
                }
                let mut toggled: Vec<usize> = toggled_set.into_iter().collect();
                toggled.sort_unstable();

                // Determine interior vs exterior classification using all affected renderable meshes
                let classify_pool: Vec<usize> = if !toggled.is_empty() {
                    toggled
                        .iter()
                        .copied()
                        .filter(|&i| self.meshes[i].area > 1e-6)
                        .collect()
                } else {
                    v.targets
                        .iter()
                        .copied()
                        .filter(|&i| self.meshes[i].area > 1e-6)
                        .collect()
                };

                let inner = self.classify_inside(v, &classify_pool);
                let spots = self.spots(v, key, inner, &evals, &visible, &signals, cur_val);
                let active = !spots.is_empty() || !toggled.is_empty();
                ProbeOut {
                    var: v,
                    active,
                    options: if active { opts } else { vec![] },
                    toggled,
                    inside: Some(inner),
                    spots,
                }
            })
            .collect();

        self.anchors(probe_results, visible, signals)
    }
    fn anchors(
        &self,
        probe_results: Vec<ProbeOut<'_>>,
        visible: Vec<bool>,
        signals: Vec<Env>,
    ) -> Value {
        let mut active_options: HashMap<&String, Vec<String>> = HashMap::new();
        let mut anchors = HashMap::new();
        for ProbeOut {
            var: v,
            active: is_active,
            options: eff_opts,
            toggled,
            inside: computed_inner,
            spots,
        } in probe_results
        {
            if is_active {
                active_options.insert(&v.name, eff_opts);
            }
            if v.targets.is_empty() && toggled.is_empty() && spots.is_empty() {
                continue;
            }
            let base_pool: Vec<usize> = if !toggled.is_empty() {
                if v.name.to_lowercase().contains("doortype_") {
                    let doors: Vec<usize> = toggled
                        .iter()
                        .copied()
                        .filter(|&i| has(&self.meshes[i].file.to_lowercase(), "door|tuer|tür"))
                        .collect();
                    if !doors.is_empty() { doors } else { toggled }
                } else {
                    toggled
                }
            } else {
                v.targets.clone()
            };

            let classify_pool: Vec<usize> = base_pool
                .iter()
                .copied()
                .filter(|&i| self.meshes[i].bounds[0][0] <= self.meshes[i].bounds[1][0])
                .collect();

            let mut ids: Vec<_> = base_pool.iter().copied().filter(|&i| visible[i]).collect();
            if ids.is_empty() {
                ids = base_pool;
            }
            if v.matrix
                && !has(
                    &v.name.to_lowercase(),
                    "pos_left|pos_right|pos_rear|pos_front",
                )
            {
                let disp: Vec<usize> = ids
                    .iter()
                    .copied()
                    .filter(|&i| self.meshes[i].display)
                    .collect();
                if !disp.is_empty() {
                    ids = disp;
                }
                ids.truncate(1);
            }
            ids.retain(|&i| self.meshes[i].bounds[0][0] <= self.meshes[i].bounds[1][0]);
            if ids.is_empty() && spots.is_empty() {
                continue;
            }
            let (p, bb) = if let Some(primary) = spots.first() {
                (primary.p, primary.r#box)
            } else {
                let mut bb = empty();
                for &i in &ids {
                    merge(&mut bb, self.meshes[i].bounds);
                }
                (center(bb), bb)
            };
            let inner = computed_inner.unwrap_or_else(|| {
                self.classify_inside(
                    v,
                    if classify_pool.is_empty() {
                        &ids
                    } else {
                        &classify_pool
                    },
                )
            });
            let spots_json: Vec<Value> = spots
                .iter()
                .map(|s| {
                    json!({
                        "p": s.p,
                        "box": s.r#box,
                        "normal": s.normal,
                        "area": s.area,
                        "ids": s.ids,
                    })
                })
                .collect();
            anchors.insert(
                &v.name,
                json!({
                    "p": p,
                    "box": bb,
                    "inside": inner,
                    "ids": ids,
                    "spots": spots_json,
                    "active": is_active,
                }),
            );
        }
        json!({"visible":visible,"signals":signals,"anchors":anchors,"options":active_options})
    }

    fn spots(
        &self,
        v: &Variable,
        key: &str,
        inner: bool,
        evals: &[OptEval],
        visible: &[bool],
        signals: &[Env],
        cur_val: f64,
    ) -> Vec<DeltaSpot> {
        // Filter diffs to meshes actually rendered in this variable's assigned view
        let in_view = |mi: usize| -> bool {
            let vp = self.meshes[mi].vp;
            !((inner && vp == 1) || (!inner && vp == 2))
        };

        let mut delta_tris: Vec<(usize, &config::CompactTri)> = vec![];
        let mut all_sig_meshes: HashSet<usize> = HashSet::new();
        let cur_eval_idx = evals
            .iter()
            .position(|e| (num(&e.opt) - cur_val).abs() < 1e-4);
        let mut compared = 0usize;
        for ei in 0..evals.len() {
            if Some(ei) == cur_eval_idx {
                continue;
            }
            let ev = &evals[ei];
            for &mi in &ev.sig_meshes {
                if in_view(mi) {
                    all_sig_meshes.insert(mi);
                }
            }
            let mut off_ids = vec![];
            let mut on_ids = vec![];
            for &(mi, pv) in &ev.vis_diff {
                if !in_view(mi) {
                    continue;
                }
                if visible[mi] && !pv {
                    off_ids.push(mi);
                } else if !visible[mi] && pv {
                    on_ids.push(mi);
                }
            }
            if !off_ids.is_empty() || !on_ids.is_empty() {
                let sig_on = ev.opt_signals.as_deref().unwrap_or(signals);
                delta_tris.extend(diff_tris(&self.meshes, &off_ids, signals, &on_ids, sig_on));
                compared += 1;
                if compared >= 4 {
                    break;
                }
            }
        }

        // Matrix display-only variables (e.g. Matrix_Variante, sv_display_color):
        // focus directly on the active front script-display submeshes
        let directional = has(key, "pos_left|pos_right|pos_rear|pos_front");
        if v.matrix && !directional && delta_tris.is_empty() {
            for (mi, m) in self.meshes.iter().enumerate() {
                if m.display && m.part == 0 && visible[mi] {
                    for t in &m.tris {
                        if t.script && tri_visible(m, t, signals) {
                            delta_tris.push((mi, t));
                        }
                    }
                }
            }
        }

        // Signal-swap-only variables on static meshes: focus on the meshes whose signal changed
        if delta_tris.is_empty() && !all_sig_meshes.is_empty() {
            for mi in all_sig_meshes {
                let m = &self.meshes[mi];
                for t in &m.tris {
                    if tri_visible(m, t, signals) {
                        delta_tris.push((mi, t));
                    }
                }
            }
        }

        // Prefer door leaves for door-type variables
        let is_door_var = has(key, "doortype|door_type|_ist_sst|sst_ist|vis_tueren");
        if is_door_var {
            // Door names can also match a whole ceiling and its lights.
            // Prefer the moving leaves when we have their animation.
            let moving: Vec<_> = delta_tris
                .iter()
                .copied()
                .filter(|&(mi, _)| {
                    let m = &self.meshes[mi];
                    !m.motions.is_empty()
                        || (!m.parent.is_empty() && has(&m.parent, "door|tuer|tür|sst"))
                })
                .collect();
            if moving.iter().map(|(_, t)| t.area).sum::<f32>() >= 0.25 {
                delta_tris = moving;
            } else {
                let door_tris: Vec<_> = delta_tris
                    .iter()
                    .copied()
                    .filter(|&(mi, _)| has(&self.meshes[mi].file.to_lowercase(), "door|tuer|tür"))
                    .collect();
                let da: f32 = door_tris.iter().map(|(_, t)| t.area).sum();
                if da >= 0.05 {
                    delta_tris = door_tris;
                }
            }
        }

        // Strip auxiliary opposite-side meshes (e.g. tiny dashboard LED on tow hook,
        // 12m interior ceiling ducting on roof AC, dashboard switch on roof hatches/ext lamps)
        if !delta_tris.is_empty() {
            let total_a: f32 = delta_tris.iter().map(|(_, t)| t.area).sum();
            if !inner {
                let ext_tris: Vec<_> = delta_tris
                    .iter()
                    .copied()
                    .filter(|&(mi, t)| {
                        let m = &self.meshes[mi];
                        t.ext || m.vp == 1 || (m.vp == 0 && !is_int_mesh_path(&m.file))
                    })
                    .collect();
                let ext_a: f32 = ext_tris.iter().map(|(_, t)| t.area).sum();
                if ext_a >= total_a * 0.12 || ext_a >= 0.015 {
                    delta_tris = ext_tris;
                }
            } else {
                let int_tris: Vec<_> = delta_tris
                    .iter()
                    .copied()
                    .filter(|&(mi, t)| {
                        let m = &self.meshes[mi];
                        !t.ext || m.vp == 2 || m.vp == 3 || is_int_mesh_path(&m.file)
                    })
                    .collect();
                let int_a: f32 = int_tris.iter().map(|(_, t)| t.area).sum();
                if int_a >= total_a * 0.12 || int_a >= 0.004 {
                    delta_tris = int_tris;
                }
            }
        }

        if !inner
            && has(
                key,
                "klimaanlage|klima_variante|ac_type|ac_service|roof_ac|aircon",
            )
        {
            focus_roof_equipment(&mut delta_tris, &self.meshes, &self.body_bounds);
        }
        let mut spots = cluster_spots(&delta_tris, is_door_var);
        // For non-directional matrix variables (font/color/brand), prefer the front-most display
        if v.matrix && !directional && spots.len() > 1 {
            spots.sort_by(|a, b| a.p[2].total_cmp(&b.p[2]));
        }
        spots
    }
    fn classify_inside(&self, v: &cti::Variable, pool: &[usize]) -> bool {
        let name = v.name.to_lowercase();
        let has_display = pool.iter().any(|&i| self.meshes[i].display);

        // Layer 0: Hard OMSI [viewpoint] visibility constraint.
        // If 100% of affected meshes are strictly interior-only (vp==2, invisible in exterior view)
        // or strictly exterior-only (vp==1, invisible in interior view), honor that unconditionally.
        let non_empty: Vec<&Mesh> = pool
            .iter()
            .map(|&i| &self.meshes[i])
            .filter(|m| m.area > 1e-6)
            .collect();
        if !non_empty.is_empty() {
            if non_empty.iter().all(|m| m.vp == 2) {
                return true;
            }
            if non_empty.iter().all(|m| m.vp == 1) {
                return false;
            }
        }

        // Layer 1: Unambiguous OMSI semantic guarantees
        if v.matrix
            || has_display
            || has(
                &name,
                "exterior|_ext$|_ext_|extcover|ext_cover|aussen|doortype|door_type|_ist_sst|sst_ist|wheel_cap|wheel_rim|sv_wheels|radkappe|felge|bumper|license_plate|reg_plate|disable_plate|aussenspiegel|spiegel_aussen|klima_variante|klimaanlage|ac_type|ac_service|hoerner|wagennummer|wagen nummer|ext_lamp|dachluk|positionsleucht|schriftzug|stern_heck|stern_front|anhaenger|skikoffer|100kmh|vis_tueren|fog_light|lights_fog|front_lights|side_lights|lights_front|lights_back|mirrors_cover|mirror_type|logos_|logo_front|logo_rear|sv_windows|klappfenster|front_window_split|side_speaker",
            )
        {
            return false;
        }
        if has(
            &name,
            "interior|_int$|_int_|intcover|int_cover|innen|dashboard|dash_|cockpit|cab_mirror|dash_mirror|fahrerspiegel|innenspiegel|cab_type|cab_rollo|wheelchair_pillow|_decke|_seat|sitze|seat_type|seatcover|begleitersitz|gardine|curtain|teppich|carpet|gepaeckablage|fahrerkabine|tacho|pendel|rollo|steering_wheel|hvac_panel|haltestange|railings|display_i_|sv_radio|sv_usb|sv_heater|sv_ads_|door_plastic|doors_toplights|vdo_conf|autokneel|cg_type|twilight_sensor|abbiegeassistent|atron|almex|ibis|kasse|drucker|ticket|kc640|clock|uhr",
        ) {
            return true;
        }

        // Layer 2: Area-weighted, language-independent multi-signal score across all affected meshes
        let mut score = 0.0f32;
        for &i in pool {
            let m = &self.meshes[i];
            let w = m.area.sqrt().clamp(0.18, 3.0);
            let mut ms = 0.0f32;

            // 2a. 3D hull-skin contact & outward/inward triangle face normals
            if m.area > 1e-6 {
                let ext_f = m.ext_shell_area / m.area;
                let int_f = m.int_face_area / m.area;
                if ext_f >= 0.45 && ext_f >= int_f * 0.85 {
                    ms -= 3.5;
                } else if ext_f >= 0.25 && ext_f >= int_f * 0.65 {
                    ms -= 1.8;
                } else if int_f >= 0.45 && ext_f < 0.20 {
                    ms += 3.5;
                } else if ext_f < 0.08 {
                    ms += 1.8;
                }
            }

            // 2b. OMSI [viewpoint] tag (1 = exterior only, 2 = interior only, 3 = interior + close detail)
            match m.vp {
                1 => ms -= 4.0,
                2 => ms += 4.0,
                3 => ms += 2.0,
                _ => {}
            }

            // 2c. OMSI [illumination_interior] tag (-1,-1,-1,-1 = exterior; >=0 = interior cabin light)
            if let Some(ext_il) = m.ext_illum {
                let self_lit_inside = m.area > 1e-6
                    && (m.ext_shell_area / m.area) < 0.10
                    && (m.int_face_area / m.area) > 0.40;
                if ext_il && !self_lit_inside {
                    ms -= 2.5;
                } else if !ext_il {
                    ms += 2.5;
                }
            }

            // 2d. Mesh file path hints (avoiding ambiguous substrings like dash_mirror / Fahrertuer / doorslight)
            let s = m.file.to_lowercase();
            let int_path = has(
                &s,
                "/int/|\\int\\|_int.|_int_|interier|innen|cockpit|chocpit|palubka|kabina|cab/|fahrer|seat|sitz|ibis|ticket|salon|dashboard|dash13|rail|kasse|gardine|teppich|ablage|rollo|roleta|lenkrad|tacho|strop|zahltisch|button|tlacitka|kontrolky|panel_|dash_mirror|cab_mirror|fahrerspiegel|innenspiegel|doorslight",
            );
            let ext_path = !int_path
                && (has(
                    &s,
                    "/ext/|\\ext\\|_ext.|_ext_|exterier|aussen|wagenkasten|stossstange|radkappe|felge|enjo_|/kola/|wiper|regplate|registration_plate|plakette|piktogramm|scheinwerfer|aussenlamp|mirror|spiegel|bumper|dachluk|klima|cng|badge|logo|lights_front|lights_back|lightsfront",
                ));
            if ext_path {
                ms -= 2.0;
            } else if int_path {
                ms += 2.0;
            }

            score += ms * w;
        }

        // 2e. CTI section header tie-breaker
        let sec = v.section.to_lowercase();
        if has(&sec, "exterior|exterier|aussen") {
            score -= 1.5;
        } else if has(&sec, "interior|interier|innen|dashboard|cabin|cockpit") {
            score += 1.5;
        }

        score > 0.0
    }
}
