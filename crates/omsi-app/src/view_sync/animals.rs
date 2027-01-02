//! The animals around the eye: what they are told of the traffic and the people.

use super::*;
use omsi_animals::pets::Stroller;
use omsi_animals::{Air, Danger};
use omsi_scene::animals::{Animals, Around};

/// How far from the eye vehicles and people matter to the animals (m).
const REACH: f64 = 130.0;

pub(crate) struct Street<'a> {
    pub(crate) world: &'a World,
    pub(crate) net: Option<&'a omsi_sim::traffic::Network>,
    pub(crate) people: Option<&'a Humans>,
    pub(crate) weather: &'a omsi_content::weather::Weather,
    /// The sun's height (degrees) and the day of the year.
    pub(crate) sun_and_day: (f32, i32),
    pub(crate) eye: DVec3,
    /// The player walks: the animals see them.
    pub(crate) on_foot: bool,
}

pub(crate) fn step(
    animals: &mut Animals,
    dt: f32,
    settings: &crate::settings::Settings,
    s: &Street,
    vehicles: &[&VehicleInstance],
    renderer: Option<&Renderer>,
    scene: &mut Scene,
) {
    let Some(renderer) = renderer else { return };
    let Some(dt) = animals.due(dt) else { return };
    let near = |p: DVec3| (p - s.eye).length_squared() < REACH * REACH;
    let people = || s.people.iter().flat_map(|h| &h.people);
    if (settings.pigeons || settings.street_pets)
        && let Some(dangers) = animals.look(dt)
    {
        dangers.extend(
            vehicles
                .iter()
                .filter(|v| near(v.position))
                .map(|v| vehicle(v)),
        );
        let spot = |at, radius| Danger {
            from: at,
            to: at,
            radius,
        };
        let close = people().filter(|p| near(p.position));
        dangers.extend(close.map(|p| spot(p.position, 0.9)));
        if s.on_foot {
            dangers.push(spot(s.eye, 2.8));
        }
    }
    let mut strollers: Vec<Stroller> = Vec::new();
    if settings.street_pets {
        let walking = |p: &&omsi_sim::people::model::Person| {
            near(p.position) && matches!(p.state, omsi_sim::people::model::State::Strolling(_))
        };
        strollers.extend(people().filter(walking).map(|p| Stroller {
            id: p.id,
            at: p.position,
            heading: p.heading.to_radians(),
            vel: p.vel,
        }));
    }
    let around = Around {
        world: s.world,
        net: s.net,
        eye: s.eye,
        air: Air {
            temp: s.weather.temp.0,
            sun: s.sun_and_day.0,
            falling: omsi_weather::conditions::precip_of(s.weather).1,
            urban: 0.0,
        },
        pigeons: settings.pigeons,
        strollers: settings.street_pets.then_some(&strollers[..]),
        sky: settings.bird_flocks.then_some(s.sun_and_day.1),
    };
    animals.step(dt, &around, renderer, scene);
}

/// The ground a vehicle takes, and that before it which it is about to take.
fn vehicle(v: &VehicleInstance) -> Danger {
    let [wide, long, _, _, middle, _] =
        v.ty.def
            .bounding_box
            .unwrap_or([2.0, 4.5, 1.5, 0.0, 0.0, 0.75]);
    let heading = v.body_heading().to_radians();
    let ahead = DVec3::new(heading.sin(), heading.cos(), 0.0);
    let half = f64::from((long - wide).max(0.0)) * 0.5;
    let centre = v.position + ahead * f64::from(middle);
    let speed = crate::lights::vehicle_velocity(v).as_dvec3();
    let (mut from, mut to) = (centre - ahead * half, centre + ahead * half);
    if speed.dot(ahead) >= 0.0 {
        to += speed * 1.1;
    } else {
        from += speed * 1.1;
    }
    let room = if speed.length() > 0.5 { 1.5 } else { 0.4 };
    Danger {
        from,
        to,
        radius: f64::from(wide) * 0.5 + room,
    }
}
