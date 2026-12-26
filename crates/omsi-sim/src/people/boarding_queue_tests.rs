//! The people of a full stop at the doors of a standing bus: nobody waits for somebody who
//! waits for them.
use super::access_signals::{AccessSignals, CompleteSystem, LiftAt, SystemPlace};
use super::pax_stops::brt_tests::setup;
use super::*;
use crate::world_data::WorldData;

const DT: f64 = 1.0 / 30.0;

/// The stock MAN's doorways (a front door of two leaves, a middle exit), its lift at the
/// front one, and `places` standing places down the aisle.
fn man(tag: &str, places: usize, leaves: usize) -> Arc<Cabin> {
    let dir = std::env::temp_dir().join(format!("omsi-queue-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut paths = String::new();
    for (x, y) in [
        (1.226, 5.189),
        (0.244, 4.982),
        (1.226, 4.496),
        (0.180, 4.348),
        (0.0, 3.584),
        (0.0, 1.750),
        (0.0, 0.007),
        (1.222, 0.007),
        (0.0, -0.691),
        (1.222, -0.691),
        (0.0, -1.874),
        (0.0, -4.616),
    ] {
        paths += &format!("[pathpnt]\n{x}\n{y}\n0.4\n");
    }
    for (a, b) in [
        (0, 1),
        (1, 3),
        (2, 3),
        (3, 4),
        (4, 5),
        (5, 6),
        (6, 7),
        (6, 8),
        (8, 9),
        (8, 10),
        (10, 11),
    ] {
        paths += &format!("[pathlink]\n{a}\n{b}\n");
    }
    std::fs::write(dir.join("paths.cfg"), paths).unwrap();
    let mut cabin = String::from(if leaves == 2 {
        "[entry]\n0\n[entry]\n2\n{noticketsale}\n[exit]\n7\n[exit]\n9\n"
    } else {
        // (one door for everybody, in and out)
        "[entry]\n2\n[exit]\n2\n"
    });
    cabin += "[stamper]\n4\n0.4\n3.4\n1.7\n[ticket_sale]\n1\n-0.1\n5.1\n1.5\n";
    for k in 0..places {
        let (x, y) = (
            if k % 2 == 0 { -0.7 } else { 0.7 },
            -4.5 + (k / 2) as f32 * 0.55,
        );
        cabin += &format!("[passpos]\n{x}\n{y}\n0.4\n0\n0\n");
    }
    std::fs::write(dir.join("cabin.cfg"), cabin).unwrap();
    let def = omsi_vehicle::Vehicle {
        path: dir.join("man.bus"),
        passenger_cabin: Some("cabin.cfg".into()),
        paths: Some("paths.cfg".into()),
        bounding_box: Some([2.472, 11.663, 2.491, 0.0, 0.001, 1.622]),
        ..Default::default()
    };
    let mut cabin = Cabin::load_train(&[(&def, Vec3::ZERO, f32::INFINITY, false)]).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let signals = AccessSignals {
        strong: vec!["the stock ramplift.osc"],
        complete: Some(CompleteSystem::StockLift),
        lift_place: SystemPlace {
            at: Some(Vec3::new(1.0, 4.824, 0.4)),
            platform_mesh: Some("hublift_2".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    cabin.apply_access_signals(signals, None, false, "man.bus");
    Arc::new(cabin)
}

/// The driver's side of it: when the doors open, and the lift goes out for whoever waits.
#[derive(Clone, Copy)]
struct Driver {
    leaves: [bool; 2],
    /// A front door of one leaf, and the player's own bus (with tickets sold and stamped).
    single: bool,
    player: bool,
    /// So many riders get off here, the first of them in a wheelchair or not.
    off: usize,
    chair_off: bool,
    opens: f64,
    /// Seconds after the bus stands that the lift lies on the ground; none: never.
    lift: Option<f64>,
    /// A ramp in its place.
    ramp: bool,
}

/// `carry` wait about the stop, their places drawn from `seed`; how many seconds until the
/// last was in, and who was left outside after `limit` s: (number, task, state, block).
fn board(
    tag: &str,
    seed: u64,
    carry: &[Carry],
    d: Driver,
    limit: f64,
) -> (f64, Vec<String>, Vec<usize>) {
    let (mut h, mut bus) = setup(tag, None);
    let leaves = 2 - d.single as usize;
    bus.cabin = man(tag, 24, leaves);
    if d.ramp {
        Arc::get_mut(&mut bus.cabin).unwrap().ramp_mode = RampMode::Ramp;
    }
    if d.player {
        bus.id = BusId::Player;
        h.boarding = "auto".into();
        h.tickets = Some(Arc::new(omsi_content::tickets::TicketPack {
            tickets: vec![omsi_content::tickets::Ticket {
                name: "Single".into(),
                age_max: 200,
                value: 2.7,
                probability: 1.0,
                ..Default::default()
            }],
            stamper_prop: 0.4,
            ticketbuy_prop: 0.3,
            ..Default::default()
        }));
    }
    bus.half = DVec2::new(1.236, 5.83);
    bus.entry_open = vec![false; leaves];
    bus.exit_open = vec![false; bus.cabin.exits.len()];
    bus.ramp_ready = false;
    bus.lift_at = Some(LiftAt::Up);
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut rnd = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    let ty = h.people[0].ty.clone();
    h.people.clear();
    {
        let s = h.stops.get_mut(&42).unwrap();
        s.pos = DVec3::new(3.5, 3.0, 0.0);
        s.gather = DVec3::new(2.7, 4.0, 0.0);
        s.side = 0;
        for _ in carry {
            // (nobody waits inside somebody else)
            let at = loop {
                let at = DVec3::new(2.4 + rnd() * 2.6, -3.0 + rnd() * 11.0, 0.0);
                if s.spots.iter().all(|o| (o.pos - at).length() > 0.7) {
                    break at;
                }
            };
            s.spots.push(WaitSpot {
                pos: at,
                face: 270.0,
                height: 0.0,
            });
            s.taken.push(true);
        }
    }
    let world = WorldData::default();
    for (k, c) in carry.iter().enumerate() {
        let at = h.stops[&42].spots[k].pos;
        let mut p = super::ticket_hook_tests::boarding(&ty, k as u32 + 1, Task::Nothing);
        p.carry = *c;
        p.position = at;
        if let State::Pax(x) = &mut p.state {
            (x.pos, x.stop, x.spot, x.bus) = (at, Some(42), Some(k), None);
            x.dest = None;
            (x.inside, x.seat) = (None, None);
        }
        h.people.push(p);
        h.set_task(k, Task::WaitingForBus, &[], &HashMap::new(), &world);
    }
    let ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
    if let Some(n) = bus.next_stop.as_mut() {
        n.pos = h.stops[&42].pos;
    }
    h.seats.insert(bus.id, vec![false; bus.cabin.seats.len()]);
    for k in 0..d.off {
        let n = carry.len() + k;
        let at = bus.cabin.seats[2 * k].pos.as_dvec3();
        let mut p = super::ticket_hook_tests::boarding(&ty, n as u32 + 1, Task::Nothing);
        if d.chair_off && k == 0 {
            p.carry = Carry::Wheelchair;
        }
        p.position = at;
        p.place = Place::Bus(bus.id, at.as_vec3());
        if let State::Pax(x) = &mut p.state {
            (x.pos, x.stop, x.bus, x.inside) = (at, None, Some(bus.id), Some(bus.id));
            (x.seat, x.dest, x.ticket) = (Some(2 * k), Some("Platform".into()), TICKET_NONE);
            if d.chair_off && k == 0 {
                x.access_phase = access::AccessPhase::Riding;
                x.access_door_point = bus.cabin.accessible_door_point(None);
            }
        }
        h.seats.get_mut(&bus.id).unwrap()[2 * k] = true;
        h.people.push(p);
        h.set_task(
            n,
            Task::InBusToExit,
            std::slice::from_ref(&bus),
            &ix,
            &world,
        );
    }
    let (mut t, mut order, mut rolling) = (0.0, Vec::new(), Vec::new());
    let mut inside = HashMap::<(usize, usize), f64>::new();
    while t < limit {
        t += DT;
        for k in 0..leaves {
            bus.entry_open[k] = d.leaves[k] && t >= d.opens;
        }
        bus.exit_open.fill(t >= d.opens);
        // (the lift goes to the end the crossing on it is headed for, and lies where the
        // next one needs it)
        let phase = |want: access::AccessPhase| {
            h.people.iter().any(|p| match &p.state {
                State::Pax(x) => x.access_phase == want,
                _ => false,
            })
        };
        let up = phase(access::AccessPhase::CrossingBoard)
            || phase(access::AccessPhase::WaitingRampAlight)
            || h.people.iter().any(|p| match &p.state {
                // (not yet out on the platform)
                State::Pax(x) => {
                    x.access_phase == access::AccessPhase::CrossingAlight
                        && !x.access_via.is_empty()
                }
                _ => false,
            });
        let down = !up;
        bus.lift_at = Some(match d.lift {
            Some(s) if t >= s && up => LiftAt::Up,
            Some(s) if t >= s => LiftAt::Down,
            _ => LiftAt::Moving,
        });
        bus.ramp_ready = if d.ramp {
            d.lift.is_some_and(|s| t >= s)
        } else {
            down
        };
        let buses = std::slice::from_ref(&bus);
        let at = h.register_buses(buses, DT as f32);
        h.pax_frame(
            DT as f32,
            &world,
            buses,
            &ix,
            &at,
            None,
            &mut false,
            &mut Vec::new(),
        );
        h.time += DT;
        for k in rolling.drain(..) {
            let p = h.pax(k).unwrap();
            let back = p.task == Task::WalkingToBusstop;
            assert!(!back, "{tag}: {k} turns round at {t:.1} s, {}", p.pos);
        }
        // (they pass one another on the way to their place in the row before the door, no more)
        let row: Vec<_> = (0..carry.len())
            .filter(|k| h.people[*k].carry == Carry::Wheelchair)
            .filter_map(|k| Some((k, h.pax(k)?)))
            .filter(|(_, x)| x.access_phase == access::AccessPhase::WaitingRampBoard)
            .collect();
        let mut close = HashMap::new();
        for (k, (a, p)) in row.iter().enumerate() {
            for (b, q) in &row[k + 1..] {
                if (p.pos - q.pos).length() < 0.8 {
                    let s = inside.get(&(*a, *b)).unwrap_or(&0.0) + DT;
                    assert!(
                        s < 8.0,
                        "{tag}: {a} and {b} stand in one another at {}",
                        p.pos
                    );
                    close.insert((*a, *b), s);
                }
            }
        }
        inside = close;
        rolling.extend((0..carry.len()).filter(|k| h.pax(*k).is_some_and(|x| x.access_turn)));
        for k in 0..carry.len() + d.off {
            // (in, or off and away)
            let done = match h.pax(k) {
                Some(x) => x.inside.is_some() == (k < carry.len()),
                None => true,
            };
            if done && !order.contains(&k) {
                order.push(k);
            }
        }
        if order.len() == carry.len() + d.off {
            break;
        }
    }
    let left = (0..carry.len() + d.off)
        .filter(|k| !order.contains(k))
        .map(|k| {
            let p = h.pax(k).unwrap();
            format!(
                "{k} {:?} {:?} st {} block {} door {:?} at {:.1},{:.1}",
                h.people[k].carry, p.task, p.st, p.block, p.door, p.pos.x, p.pos.y
            )
        })
        .collect();
    (t, left, order)
}

/// Every way round of `cases`, a few stops each: all are in, or off, in good time.
fn all_through(name: &str, chairs: usize, bags: bool, d: Driver) {
    for seed in 1..=5u64 {
        let mut carry = vec![Carry::None; 14];
        if bags {
            (carry[1], carry[6], carry[9], carry[12]) =
                (Carry::Pram, Carry::Suitcase, Carry::Rollator, Carry::Pram);
        }
        for c in 0..chairs {
            carry[(seed as usize * 5 + c * 3) % 14] = Carry::Wheelchair;
        }
        let tag = format!("{}-{seed}", name.replace([' ', ',', ':'], "-"));
        let (t, left, _) = board(&tag, seed, &carry, d, 120.0);
        assert!(left.is_empty(), "{name}, stop {seed}: left {left:#?}");
        let good = d.opens.max(d.lift.unwrap_or(0.0)) + 50.0;
        assert!(t < good, "{name}, stop {seed}: {t:.0} s");
    }
}

const STOCK: Driver = Driver {
    leaves: [true, true],
    single: false,
    player: false,
    off: 0,
    chair_off: false,
    opens: 2.0,
    lift: Some(12.0),
    ramp: false,
};
const ONE_DOOR: Driver = Driver {
    single: true,
    ..STOCK
};

#[test]
fn everybody_gets_in_whoever_is_among_them() {
    for (kind, d) in [("stock", STOCK), ("one door", ONE_DOOR)] {
        for player in [false, true] {
            let d = Driver { player, ..d };
            for chairs in 0..=2 {
                all_through(&format!("{kind} {player} {chairs}"), chairs, false, d);
            }
            all_through(&format!("{kind} {player} bags"), 1, true, d);
        }
        let early = Driver {
            lift: Some(1.0),
            ..d
        };
        all_through(&format!("{kind} lift early"), 1, false, early);
        // (they give up at the shut doors, and come back once they open)
        let late = Driver { opens: 40.0, ..d };
        all_through(&format!("{kind} late doors"), 0, false, late);
    }
}

#[test]
fn who_gets_off_and_who_gets_in_let_each_other_through() {
    for (kind, d) in [("stock", STOCK), ("one door", ONE_DOOR)] {
        let d = Driver { off: 6, ..d };
        all_through(&format!("{kind} off"), 1, false, d);
        let d = Driver {
            chair_off: true,
            ..d
        };
        all_through(&format!("{kind} chair off"), 0, false, d);
        all_through(&format!("{kind} chair off and on"), 1, false, d);
    }
}

/// The ramp or lift that never comes keeps nobody but the wheelchair user outside.
#[test]
fn a_lift_that_stays_in_holds_up_nobody_else() {
    let d = Driver {
        lift: None,
        ..ONE_DOOR
    };
    let mut carry = vec![Carry::None; 14];
    carry[5] = Carry::Wheelchair;
    let (_, left, order) = board("no-lift", 1, &carry, d, 40.0);
    assert_eq!((left.len(), order.len()), (1, 13), "{left:#?}");
    assert!(!order.contains(&5));
}

/// The wheelchair users filed for the frame are those among everybody, and everybody is
/// looked at once the people are not the ones filed.
#[test]
fn the_wheelchair_users_filed_are_all_of_them() {
    let (mut h, _) = setup("chairs-filed", None);
    let ty = h.people[0].ty.clone();
    h.people = (1..=9)
        .map(|id| super::ticket_hook_tests::boarding(&ty, id, Task::WalkingToBus))
        .collect();
    for k in [2, 5] {
        h.people[k].carry = Carry::Wheelchair;
    }
    let found = |h: &PeopleSim| h.wheelchair_users().map(|(k, _)| k).collect::<Vec<_>>();
    assert_eq!(found(&h), [2, 5]);
    h.scratch.file_blockers(&h.people);
    assert_eq!(h.scratch.chairs(9), Some(&[2, 5][..]));
    assert_eq!(found(&h), [2, 5]);
    h.people.swap_remove(2);
    assert_eq!(found(&h), [5]);
    h.scratch.drop_blockers();
    assert_eq!(h.scratch.chairs(8), None);
}

/// A lift out at the floor, or lowered a step short of the ground, lets no wheelchair on: the
/// one door stays free for everybody else meanwhile.
#[test]
fn a_lift_nobody_can_roll_onto_keeps_no_door() {
    let (mut h, mut bus) = setup("lift-up", None);
    bus.cabin = man("lift-up", 4, 1);
    bus.entry_open = vec![true];
    h.people[0].carry = Carry::Wheelchair;
    let door = bus.cabin.entries[0].inside.as_dvec3();
    let at = DVec3::new(door.x + 2.1, door.y, 0.0);
    let p = h.pax_mut(0).unwrap();
    (p.pos, p.task, p.st) = (at, Task::WalkingToBus, 2);
    p.access_phase = access::AccessPhase::WaitingRampBoard;
    for (lift, kept) in [
        (LiftAt::Moving, false),
        (LiftAt::Up, false),
        (LiftAt::Stepped, false),
        (LiftAt::Down, true),
    ] {
        bus.lift_at = Some(lift);
        h.wheelchair_turn(0, &bus);
        assert_eq!(h.door_kept(&bus).is_some(), kept, "{lift:?}");
    }
}

/// The lift comes down a second before they would have given up on it: they have time to roll
/// onto it, and do not turn round on the platform.
#[test]
fn nobody_gives_up_on_a_lift_that_is_down() {
    let (mut h, mut bus) = setup("lift-just-in-time", None);
    bus.cabin = man("lift-just-in-time", 4, 1);
    bus.entry_open = vec![true];
    bus.lift_at = Some(LiftAt::Moving);
    h.people[0].carry = Carry::Wheelchair;
    let door = bus.cabin.entries[0].inside.as_dvec3();
    let at = DVec3::new(door.x + 2.1, door.y, 0.0);
    let since = 101.0 - access::RAMP_WAIT_GIVE_UP;
    let p = h.pax_mut(0).unwrap();
    (p.pos, p.task, p.st) = (at, Task::WalkingToBus, 1);
    p.access_phase = access::AccessPhase::WaitingRampBoard;
    p.access_since = Some(since);
    h.time = 100.0;
    h.wheelchair_turn(0, &bus);
    assert_eq!(
        h.pax(0).unwrap().access_since,
        Some(since),
        "still on its way"
    );
    bus.lift_at = Some(LiftAt::Down);
    h.wheelchair_turn(0, &bus);
    let ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
    let world = WorldData::default();
    let mut gives_up = |time: f64| {
        h.time = time;
        h.wheelchair_turn(0, &bus);
        h.access_board_give_up(0, &bus, std::slice::from_ref(&bus), &ix, &world)
    };
    assert!(!gives_up(103.0));
    // (whoever cannot get there does not keep the bus for good)
    assert!(gives_up(101.0 + access::RAMP_WAIT_GIVE_UP));
}

/// The same at a stop full of them, by the lift and by the ramp: whoever's turn it is rolls on.
#[test]
fn nobody_turns_round_on_the_platform_or_ramp() {
    for ramp in [false, true] {
        for tenth in (430..=460).step_by(3) {
            let d = Driver {
                player: true,
                lift: Some(tenth as f64 / 10.0),
                ramp,
                ..STOCK
            };
            for seed in 1..=3 {
                let tag = format!("just-in-time-{ramp}-{tenth}-{seed}");
                board(&tag, seed, &[Carry::Wheelchair; 10], d, 60.0);
            }
        }
    }
}

/// Two at one door, shoulder to shoulder: the nearer one waits for nobody, the other for
/// them, whichever of the two came first.
#[test]
fn the_nearest_to_the_door_goes_first() {
    let (mut h, mut bus) = setup("nearest", None);
    bus.cabin = man("nearest", 4, 1);
    let ty = h.people[0].ty.clone();
    h.people.clear();
    let door = bus.cabin.entries[0].inside.as_dvec3();
    for (near, far) in [(0, 1), (1, 0)] {
        h.people.clear();
        for k in 0..2 {
            let mut p = super::ticket_hook_tests::boarding(&ty, k + 1, Task::WalkingToBus);
            let out = if k == near { 1.0 } else { 1.3 };
            let at = DVec3::new(door.x + out, door.y + k as f64 * 0.4, 0.0);
            p.position = at;
            p.heading = 270.0;
            if let State::Pax(x) = &mut p.state {
                (x.pos, x.yaw, x.st) = (at, 270f64.to_radians(), 1);
                (x.bus, x.stop, x.door) = (Some(bus.id), Some(42), Some(0));
            }
            h.people.push(p);
        }
        let ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
        let block = |k: u32| {
            h.pax_blockers(k as usize, std::slice::from_ref(&bus), &ix)
                .0
        };
        assert_eq!(block(near), 0, "{near} is nearer");
        assert_eq!(block(far), 3, "{far} comes after");
    }
}
