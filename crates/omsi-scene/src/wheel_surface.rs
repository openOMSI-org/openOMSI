//! What each wheel of the player's bus rolls on, told to its scripts as Omsi.exe does
//! (`Axle_SurfaceID_<axle>_L/_R`: the `[surface]` id of the road's or the ground's texture
//! under the wheel, see `World::surface_under`), to the body's dirt (`host.offroad`) and to
//! the tyre's grip (whether the texture gets wet or holds puddles, `surface_flags`).

/// How much a wheel on a `[surface]` throws up of the ground (0 a road): dirt (mud when
/// wet) the whole, grass 0.6, gravel 0.4 - the ids 3, 4 and 5.
pub fn offroad_of(surface: u8) -> f32 {
    match surface {
        3 => 1.0,
        4 => 0.6,
        5 => 0.4,
        _ => 0.0,
    }
}

/// Set the bus's `Axle_SurfaceID_` variables for this frame.
pub fn tell_scripts(w: &crate::World, v: &mut omsi_sim::VehicleInstance) {
    let Some(rb) = v.rigid.as_ref() else { return };
    let rot = v.body_rotation();
    let found: Vec<(String, u8, u8)> = rb
        .wheels
        .iter()
        .enumerate()
        .map(|(k, wh)| {
            let hub = v.position + rot.transform_vector3(wh.attach).as_dvec3();
            let contact = glam::DVec3::new(
                hub.x,
                hub.y,
                if wh.ground_seen {
                    wh.ground_z
                } else {
                    hub.z - wh.radius as f64
                },
            );
            let axle = rb.wheel_axle.get(k).copied().unwrap_or(0);
            let side = if wh.attach.x < 0.0 { "L" } else { "R" };
            // (OMSI's surface byte: the scripts get its low five bits, as in OMSI; the
            // water flags above them are the tyre's)
            let byte = w.surface_under(contact).unwrap_or(0);
            (
                format!("Axle_SurfaceID_{axle}_{side}"),
                byte & 0x1f,
                byte & 0x60,
            )
        })
        .collect();
    if !found.is_empty() {
        v.host.offroad =
            found.iter().map(|(_, id, _)| offroad_of(*id)).sum::<f32>() / found.len() as f32;
    }
    if let Some(rb) = v.rigid.as_mut() {
        for (wh, (_, _, flags)) in rb.wheels.iter_mut().zip(&found) {
            wh.surface_flags = *flags;
        }
    }
    for (name, id, _) in found {
        v.set_var(&name, id as f32);
    }
    // and a rear section that runs as a body of its own: its tyres and its axles' variables,
    // numbered on from the front's, as Omsi.exe gives each section's wheels their own
    let rear: Vec<(String, u8)> = match v.rear_section_body_mut() {
        Some((body, first_axle)) => {
            let (position, orientation, cog) = (body.position, body.orientation, body.cog);
            let axles = body.wheel_axle.clone();
            body.wheels
                .iter_mut()
                .enumerate()
                .map(|(k, wh)| {
                    let hub = position + orientation.mul_vec3(wh.attach - cog).as_dvec3();
                    let contact = glam::DVec3::new(
                        hub.x,
                        hub.y,
                        if wh.ground_seen {
                            wh.ground_z
                        } else {
                            hub.z - wh.radius as f64
                        },
                    );
                    let byte = w.surface_under(contact).unwrap_or(0);
                    wh.surface_flags = byte & 0x60;
                    let axle = first_axle + axles.get(k).copied().unwrap_or(0);
                    let side = if wh.attach.x < 0.0 { "L" } else { "R" };
                    (format!("Axle_SurfaceID_{axle}_{side}"), byte & 0x1f)
                })
                .collect()
        }
        None => Vec::new(),
    };
    for (name, id) in rear {
        v.set_var(&name, id as f32);
    }
}

#[cfg(test)]
mod tests {
    /// Only the ground off the road soils the bus: dirt most, gravel least.
    #[test]
    fn the_ground_off_the_road_soils_the_bus() {
        assert_eq!([0, 1, 2, 6].map(super::offroad_of), [0.0; 4]);
        assert!(
            super::offroad_of(3) > super::offroad_of(4)
                && super::offroad_of(4) > super::offroad_of(5)
                && super::offroad_of(5) > 0.0
        );
    }
}
