//! The player's bus as a thing in space for the plugins: its size (`bus.body`), what a ray
//! meets of it (`bus.raycast`) and what stands round it (`scene.clearance`).

use crate::App;
use glam::DVec3;
use omsi_plugin::{BusBody, BusHit, BusRay};
use omsi_scene::plugin_rays;
use omsi_sim::collision::{Obb, strip};
use omsi_sim::people::Place;

pub(crate) fn body(app: &App, section: usize) -> Option<BusBody> {
    let v = &app.player.as_ref()?.vehicle;
    let (ty, turned) = match section {
        0 => (&v.ty, false),
        n => {
            let t = v.trailers.get(n - 1)?;
            let apart = (t.body_heading() - t.heading + 180.0).rem_euclid(360.0) - 180.0;
            (&t.ty, apart.abs() > 90.0)
        }
    };
    let [w, l, h, x, y, z] = ty.def.crash_box()?;
    let def = &v.ty.def;
    let seat = (def.cameras_driver.get(def.camera_std)).or(def.cameras_driver.first());
    let eye = seat.filter(|_| section == 0);
    Some(BusBody {
        size: [w, l, h],
        middle: [x, y, z],
        turned,
        eye: eye.map(|c| crate::vr_navigator::driver_origin(c).to_array()),
    })
}

pub(crate) fn raycast(app: &mut App, ray: BusRay) -> Option<BusHit> {
    let p = app.player.as_ref()?;
    let ray = plugin_rays::Ray {
        from: ray.from.into(),
        dir: ray.dir.into(),
        max: ray.max,
        section: ray.section,
        inside: ray.inside,
        glass: ray.glass,
    };
    let hit = (app.gfx.plugin_drawn.rays).cast(p.uid, &p.vehicle, &ray)?;
    Some(BusHit {
        distance: hit.distance,
        mesh: hit.mesh,
        normal: hit.normal.to_array(),
    })
}

pub(crate) fn clearance(
    app: &App,
    from: [f64; 3],
    heading: f64,
    reach: f64,
    [width, height]: [f64; 2],
) -> Option<f64> {
    let from = DVec3::from_array(from);
    let strip = strip::ahead(from, heading, reach, width, height);
    let mut found: Vec<Obb> = Vec::new();
    if let Some(p) = app.player.as_ref() {
        let v = &p.vehicle;
        if let Some(w) = &v.collision {
            found = w.obstacles_near(&strip);
            found.retain(|o| o.id < 0 || !v.knocked.contains(&o.id));
        }
        found.extend(&v.peers.boxes);
    }
    if let Some(t) = &app.session.traffic {
        found.extend(t.boxes(from, reach + 30.0));
    }
    if let Some(h) = &app.session.humans {
        let near = (h.sim.people.iter())
            .filter(|h| matches!(h.place, Place::Ground))
            .filter(|h| h.position.distance(from) < reach + width);
        found.extend(near.map(|h| Obb {
            z1: h.position.z + 1.7,
            ..Obb::point(h.position, 0.25)
        }));
    }
    strip::first(&strip, &found)
}
