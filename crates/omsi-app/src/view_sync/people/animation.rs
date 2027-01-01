//! Opt-in restoration of the earlier procedural human poses.
//! Keep the original OMSI animation as the default for compatibility and A/B testing.

use super::*;
use glam::{Affine3A, Vec3};
use omsi_sim::human::carried::{CHAIR_HIPS, footrest};
use omsi_sim::human::{Activity, Pose, PoseInput, SLOTS, carried, rail_for};
use omsi_sim::people::belongings::WHEELCHAIR_SEAT;
use omsi_sim::people::cabin::BusNow;
use omsi_sim::people::{BusId, PoseFacts};

mod floor;

fn is_procedural_mode(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "procedural" | "enhanced" | "1"
    )
}

pub(super) fn enabled() -> bool {
    // Read once per game session (PeopleView::new), not once per process: on Android
    // another game is started in the launcher's existing process.
    let mode = omsi_cfg::flags::OMSI_PAX_ANIMATION
        .live_var()
        .unwrap_or_else(|_| crate::settings::Settings::load().passenger_animation);
    is_procedural_mode(&mode)
}

/// From how far on a move between two pictures is a jump (m) and not somebody's own way: a
/// runner covers more than 0.1 m between two pictures at 30 fps (#5612).
fn least_jump(puppet: bool, speed: f32, dt: f32) -> f32 {
    let least = if puppet { 0.5 } else { 0.1 };
    (2.0 * speed * dt).max(least)
}

/// The previous foot-planted / IK pose system, driven by the current people's state (as
/// the frame has it: `PersonFrame::facts`). This changes only how bodies are skinned,
/// never boarding, movement or ticket logic. `st`: the person as drawn (the pose's own
/// state, the ankles for `OMSI_TRACE_PAX`).
pub(super) fn bones(
    p: &PersonFrame,
    ty: &omsi_sim::human::HumanType,
    st: &mut PersonView,
    dt: f32,
    world: &World,
    buses: &HashMap<BusId, &BusNow>,
    all_buses: &[BusNow],
) -> [Affine3A; SLOTS] {
    let (origin, heading, frame) = match p.place {
        Place::Ground => (p.position, p.heading, 0),
        Place::Bus(bus, at) => {
            let frame = match bus {
                BusId::Player => 1,
                BusId::Ai(id) => id.wrapping_add(2),
            };
            (at.as_dvec3(), p.lheading, frame)
        }
    };
    let PoseFacts {
        activity,
        seat,
        reach,
        floor_lift,
        hold,
        seated_level,
        crouch,
        air,
        fall: _,
    } = p.facts;
    // (a wheelchair user sits all the time: on the chair, their feet on its footrest)
    let chair = belongings::in_wheelchair(p);
    let (activity, seat) = match chair {
        true => (Activity::Sit, Some(Vec3::Z * WHEELCHAIR_SEAT)),
        false => (activity, seat),
    };
    let bus = match p.place {
        Place::Bus(id, _) => buses.get(&id).copied(),
        Place::Ground => None,
    };
    // The place jumps within the bus where Omsi.exe puts a passenger straight onto the seat
    // from the aisle's nearest point (0.7 - 1.9 m): drawn as a glide at a walking pace, the
    // feet stepping along under the body, while the pose sits down - the person popped onto
    // the seat before.
    let origin = {
        // (in f64: the ground's places are world coordinates, far too large for an f32)
        // (on the ground as well: where the bus comes and the waiting take their way to the
        // door, their places jump a little; and from the ground into the bus, compared in
        // the world where they were drawn last - the bus stands then)
        // (a jump is the place's own, frame to frame: walking moves it by a few centimetres;
        // across the floor only - its height the floor and the seat's anchor decide, which
        // the pose follows by itself)
        match st.last_place {
            Some((f, last)) if f == frame => {
                let jump = ((last - origin).as_vec3()) * glam::Vec3::new(1.0, 1.0, 0.0);
                let least = least_jump(p.puppet, p.vel.length() as f32, dt);
                if (least..3.0).contains(&jump.length()) {
                    st.glide += jump;
                }
            }
            Some(_) => {
                let drawn = match bus {
                    Some(b) => b.to_local(st.last_world) - origin.as_vec3(),
                    None => (st.last_world - origin).as_vec3(),
                } * glam::Vec3::new(1.0, 1.0, 0.0);
                st.glide = if drawn.length() < 3.0 {
                    drawn
                } else {
                    glam::Vec3::ZERO
                };
            }
            None => st.glide = glam::Vec3::ZERO,
        }
        st.last_place = Some((frame, origin));
        let len = st.glide.length();
        if len > 0.0 {
            st.glide *= ((len - 1.2 * dt) / len).max(0.0);
        }
        st.glide_world = match bus {
            Some(b) => b.world(origin.as_vec3() + st.glide) - b.world(origin.as_vec3()),
            None => st.glide.as_dvec3(),
        };
        st.last_world = p.position + st.glide_world;
        origin + st.glide.as_dvec3()
    };
    // A seated renderer anchor is [passpos] - human [seatheight], not the floor.
    let level = match seated_level {
        Some(lift) => origin.z + lift,
        None => origin.z,
    };
    let sample = |at| floor::sample(world, bus, at, level);
    // (seated: the pelvis where the original seated pose has it - on a bus seat and on a
    // stop's bench alike - in the pose's frame, which stands `floor_lift` higher)
    let seat_pelvis = seat.map(|_| {
        let b = omsi_sim::human::slots_from_omsi(&p.anim.bones(&p.ty.omsi));
        let r = &p.ty.rig;
        let mid = (b[0].transform_point3(r.hip[0]) + b[1].transform_point3(r.hip[1])) * 0.5;
        let mid = match chair {
            true => mid.with_z(WHEELCHAIR_SEAT + CHAIR_HIPS),
            false => mid,
        };
        mid + (r.pelvis - (r.hip[0] + r.hip[1]) * 0.5) - Vec3::Z * floor_lift
    });
    let (busy, pack) = carried::hands(p, st.worn.in_hand(p));
    let rail = match (bus, p.place) {
        (Some(b), Place::Bus(_, at)) if hold > 0.0 => {
            rail_for(&ty.rig, busy, seat_backs(b, at, heading))
        }
        _ => None,
    };
    let input = PoseInput {
        activity,
        rail,
        busy,
        pack,
        phone_walking: !p.puppet,
        reads: carried::things::reading(p.id, ty.manner().child).is_some(),
        // The simulation's renderer still places a seated person at hip - model height.
        // The IK foot floor is hip - physical seat height, which can be higher.
        origin: origin + glam::DVec3::Z * floor_lift as f64,
        heading,
        frame,
        velocity: p.vel,
        seat,
        seat_pelvis,
        footrest: chair.then(footrest),
        reach,
        // (at the cash desk they look at what their hand does)
        look: reach.map(|r| r + Vec3::Z * 0.12),
        hold,
        sway: bus.map_or(glam::Vec2::ZERO, |b| b.sway_facing(heading)),
        floor: Some(&sample),
        crouch,
        air,
        ..PoseInput::default()
    };
    let seed = p.id;
    st.clip_t += dt;
    let clip_t = st.clip_t;
    let pose = st
        .procedural
        .get_or_insert_with(|| Pose::of(seed, ty.manner()));
    pose.advance(&ty.rig, &input, dt);
    let mut posed = pose.bones(&ty.rig);
    super::avatars::clip_pose(p.id, ty, pose, clip_t, &mut posed);
    // Shift the local pose back to the renderer's original anchor; no game logic moves.
    if floor_lift != 0.0 {
        let lift = Affine3A::from_translation(Vec3::Z * floor_lift);
        for bone in &mut posed.bones {
            *bone = lift * *bone;
        }
        posed.ankle = posed.ankle.map(|a| lift.transform_point3(a));
    }
    // OMSI_TRACE_PAX records the deformed ankles rather than the untouched spawn markers.
    st.ankles = posed.ankle;
    // (before the phone or book is put in the hand)
    keep_seated_arms_inside(p, ty, st.glide, all_buses, &mut posed.bones);
    st.worn.look_at(p.id, ty, pose, &posed.bones);
    posed.bones
}

/// Where somebody standing at `at` in the bus, facing `heading`, can hold on to the backs of
/// the seats around them (their frame): the wrist over the two upper corners of each.
fn seat_backs(bus: &BusNow, at: Vec3, heading: f64) -> impl Iterator<Item = Vec3> + '_ {
    let turn = |deg: f32| {
        let (s, c) = deg.to_radians().sin_cos();
        (Vec3::new(s, c, 0.0), Vec3::new(c, -s, 0.0))
    };
    let (fwd, right) = turn(heading as f32);
    let seats = bus.cabin.seats.iter().filter(|s| s.seated);
    seats
        .filter(move |s| (s.pos - at).truncate().length_squared() < 1.2 * 1.2)
        .filter(move |s| (0.2..0.9).contains(&(s.pos.z - at.z)))
        .flat_map(move |s| {
            let (ahead, side) = turn(s.rot);
            [-1.0, 1.0].map(move |k| {
                // (the backrest a hand's breadth behind the hips, its top half a metre up)
                let v = s.pos - ahead * 0.2 + side * (0.19 * k) + Vec3::Z * 0.52 - at;
                Vec3::new(v.dot(right), v.dot(fwd), v.z)
            })
        })
}

/// How far an arm's bones stay from the outside of the bus (m): the wall and the sleeve.
const ARM_FROM_SIDE: f32 = 0.10;

/// A passenger's arms kept inside the bus they sit in (`hold_arms_inside`), in both animation
/// styles. `buses`: the frame's own list, as the map of them is empty in the original style.
pub(super) fn keep_seated_arms_inside(
    p: &PersonFrame,
    ty: &omsi_sim::human::HumanType,
    glide: Vec3,
    buses: &[BusNow],
    bones: &mut [Affine3A; SLOTS],
) {
    let (Place::Bus(id, at), omsi_sim::human::Activity::Sit) = (p.place, p.facts.activity) else {
        return;
    };
    let Some(bus) = buses.iter().find(|b| b.id == id) else {
        return;
    };
    // (the section they sit in: a trailer has a box of its own)
    let (half, centre) = bus
        .trailers
        .iter()
        .rev()
        .find(|t| omsi_sim::people::cabin::behind(t, at.y) > 0.5)
        .map_or((bus.half.x, bus.centre.x), |t| {
            (t.half.x, t.centre.x + t.offset.x as f64)
        });
    let x = at.x + glide.x - centre as f32;
    let wall = x.signum();
    let (sin, cos) = (p.lheading.to_radians() as f32).sin_cos();
    let out = Vec3::new(cos, sin, 0.0) * wall;
    omsi_sim::human::hold_arms_inside(bones, &ty.rig, out, half as f32 - ARM_FROM_SIDE - x.abs());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rider_does_not_glide_from_the_pavement_after_a_gap_in_the_pictures() {
        let mut st = PersonView {
            last_place: Some((0, DVec3::new(2.5, 4.0, 0.0))),
            since_posed_secs: 1.0 / 60.0,
            ..Default::default()
        };
        st.pose_step();
        assert!(st.last_place.is_some(), "a normal step keeps the glide");
        st.since_posed_secs = 0.5;
        st.pose_step();
        assert!(st.last_place.is_none(), "they have already boarded");
    }

    #[test]
    fn a_runner_is_no_jump_at_any_frame_rate_but_a_seat_is() {
        for fps in [15.0, 30.0, 60.0, 144.0] {
            let dt = 1.0 / fps;
            assert!(3.6 * dt < least_jump(false, 3.6, dt), "{fps}");
            assert!(least_jump(false, 1.1, dt) < 0.7, "{fps}");
        }
    }

    #[test]
    fn enhanced_pose_requires_explicit_opt_in() {
        assert!(!is_procedural_mode(""));
        assert!(!is_procedural_mode("original"));
        assert!(!is_procedural_mode("0"));
        assert!(is_procedural_mode("procedural"));
        assert!(is_procedural_mode("enhanced"));
        assert!(is_procedural_mode("ENHANCED"));
        assert!(is_procedural_mode("1"));
    }
}
