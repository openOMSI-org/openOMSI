//! Coupling and uncoupling a trailer by hand.

use super::*;

impl App {
    /// Couple a standing vehicle to the back of the one driven: its front coupling within
    /// 2.5 m of the train's rear coupling, facing the same way.
    pub(crate) fn couple(&mut self) {
        let (Some(w), Some(r), Some(scene), Some(p)) = (
            self.world.clone(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
            self.player.as_mut(),
        ) else {
            return;
        };
        let (lead_ty, lead_reversed, lead_xf, lead_heading) = match p.vehicle.trailers.last() {
            Some(t) => (&t.ty, t.reversed, t.world_transform(), t.heading),
            None => (
                &p.vehicle.ty,
                false,
                p.vehicle.world_transform(),
                p.vehicle.heading,
            ),
        };
        let lead_is_rail = lead_ty.def.is_rail();
        let lead_declared = omsi_sim::vehicle::has_declared_coupling(&lead_ty.def, lead_reversed);
        if lead_is_rail && !lead_declared {
            self.service_msg = Some(("This vehicle has no coupling at its back".into(), 4.0));
            return;
        }
        let found = self
            .session
            .placed
            .iter()
            .enumerate()
            .filter_map(|(idx, q)| {
                if q.vehicle.ty.def.is_rail() != lead_is_rail {
                    return None;
                }
                let car_declared =
                    omsi_sim::vehicle::has_declared_coupling(&q.vehicle.ty.def, true);
                if lead_is_rail && !car_declared {
                    return None;
                }
                let use_virtual = !lead_is_rail && (!lead_declared || !car_declared);
                if use_virtual && !q.vehicle.trailers.is_empty() {
                    return None;
                }
                let (back_local, front_local) = if use_virtual {
                    omsi_sim::vehicle::virtual_coupling_points(
                        lead_ty,
                        lead_reversed,
                        &q.vehicle.ty,
                        false,
                    )
                } else {
                    omsi_sim::vehicle::coupling_points(lead_ty, lead_reversed, &q.vehicle.ty, false)
                };
                let rear = lead_xf.transform_point3(back_local);
                let front = q.vehicle.world_transform().transform_point3(front_local);
                let dist = (front - rear).truncate().length();
                let dh =
                    ((q.vehicle.heading - lead_heading + 540.0).rem_euclid(360.0) - 180.0).abs();
                (dist < omsi_sim::vehicle::VIRTUAL_COUPLE_DIST
                    && dh < omsi_sim::vehicle::VIRTUAL_COUPLE_ANGLE)
                    .then_some((idx, use_virtual, dist))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((k, use_virtual, _)) = found else {
            self.service_msg = Some((
                "Nothing to couple: back up to a trailer's coupling (within 2.5 m, in line)".into(),
                4.0,
            ));
            return;
        };
        let mut q = self.session.placed.remove(k);
        let (q_pos, q_heading) = (q.vehicle.position, q.vehicle.heading);
        let ty = q.vehicle.ty.clone();
        if let Some(mut tv) = q.trolley_view.take() {
            tv.release(r, scene);
        }
        if let (Some(a), Some(mut ss)) = (self.sound.audio.as_ref(), q.sounds) {
            ss.stop_all(a);
        }
        w.release_vehicle(r, scene, q.render);
        for tr in q.trailer_renders {
            w.release_vehicle(r, scene, tr);
        }
        if use_virtual {
            p.vehicle.attach_virtual_trailer(ty.clone());
            if let Some(t) = p.vehicle.trailers.last_mut() {
                t.set_pose(q_pos, q_heading);
            }
        } else {
            p.vehicle.attach_trailer_ex(ty.clone(), false);
        }
        crate::traffic::load_part_fonts(&w.fonts, &mut p.vehicle);
        let mirrors = p.vehicle.mirror_base(p.vehicle.trailers.len() - 1);
        p.trailer_renders
            .push(w.add_vehicle_part(r, scene, &ty, None, &p.render, mirrors));
        p.hand_coupled += 1;
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill(
                "Coupled: {vehicle}",
                &[(
                    "{vehicle}",
                    &format!("{} {}", ty.def.manufacturer, ty.def.type_name),
                )],
            ),
            3.0,
        ));
    }

    /// Uncouple the last part coupled by hand: it stays where it is, a vehicle of its own.
    pub(crate) fn uncouple(&mut self) {
        let (Some(w), Some(r), Some(scene)) = (
            self.world.clone(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
        ) else {
            return;
        };
        let Some(p) = self.player.as_mut() else {
            return;
        };
        if p.hand_coupled == 0 {
            self.service_msg = Some((
                "Nothing coupled by hand (an articulated bus's rear section stays)".into(),
                4.0,
            ));
            return;
        }
        let Some(t) = p.vehicle.detach_last_trailer() else {
            return;
        };
        if let Some(tr) = p.trailer_renders.pop() {
            w.release_vehicle(r, scene, tr);
        }
        p.hand_coupled -= 1;
        let one = Args {
            bus: Some(t.ty.def.path.to_string_lossy().to_string()),
            spawn: Some(format!(
                "{},{},{},{}",
                t.position.x, t.position.y, t.heading, t.position.z
            )),
            situation_vars: Vec::new(),
            situation_strvars: Vec::new(),
            situation_cars: Vec::new(),
            situation_odometer_km: None,
            situation_others: Vec::new(),
            line: None,
            tour: None,
            trip: None,
            autostart: false,
            paint: None,
            keep_fuel: true,
            ..self.args.clone()
        };
        match spawn_player(&one, &w, r, scene) {
            Ok(Some(q)) => {
                self.session.placed.push(q);
                self.service_msg = Some(("Uncoupled".into(), 3.0));
            }
            Ok(None) => {}
            Err(e) => log::warn!("uncoupled part: {e:#}"),
        }
    }
}
