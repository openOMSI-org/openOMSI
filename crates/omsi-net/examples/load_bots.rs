//! A load test of a server: `n` players that join it, each with a bus the server has, start
//! at a place on its roads (`x,y`: the server's log names one, "first neighbouring lane pair
//! at (x, y)") and then drive where its AI cars drive (each bot takes one car's place, frame
//! by frame, so they spread over the roads the server simulates). Every 10 s: how many
//! players each bot sees, what the server sends them all (the bytes they receive), how old
//! the others' states are when every eighth bot takes them in (its frames, 33 ms, included),
//! how fast the server's world moves (how far the cars the first bot hears of went against
//! what their speed says; under 100 %, its steps take longer than they last: its clock
//! follows the wall and tells nothing of it), the stops the buses it hears of left (their
//! scripts work the doors), the longest the first bot heard nothing of
//! that world, and the bots' own longest frame (over 33 ms, the ages are partly theirs).
//!   cargo run --release -p omsi-net --example load_bots -- 127.0.0.1:27015 30 600 493655,2979715 "Vehicles/MAN_SD200/MAN_SD80.bus;Vehicles/MAN_SD200/MAN_SD77.bus"
//! A bus given as `path@v1-...` is announced by that fingerprint: the server draws the bus it
//! keeps by that content (one a player sent), as it does for a real player; `path~paint`
//! drives it in that paint (`~`, not `#`: a bus file name may start with `#`); `name=path...`
//! names the bot that drives it (else `bot00`...). The start may say `x,y,z,heading` (degrees): the bots line up
//! one behind the other in that direction, 16 m apart, at that height; a sixth argument
//! `stand` keeps them there instead of following the AI cars, engines off: a state that does
//! not change goes at the idle rate. `running` keeps them there with their engines running, as
//! theirs are who follow the cars: no two frames' states are the same, so they go at the full
//! rate, as the states of a player who drives. `trail:<player>` hides them
//! under the map until that player has driven far enough, then parks them along the way the
//! player drove (25 m from where it began, 16 m apart): on the road, at its height and bends.
use omsi_net::{LanSession, Pose, WorldInfo};
use std::time::{Duration, Instant};

struct Bot {
    lan: LanSession,
    pose: Pose,
    /// The AI car it drives in place of (none yet: it stands where it started).
    car: Option<omsi_net::traffic_table::TrafficId>,
    /// When it sent its states of the last minute, by their stamp.
    sent: std::collections::VecDeque<(u32, Instant)>,
}

/// The ages of the others' states at every eighth bot, since the last call.
fn take_ages(
    bots: &[Bot],
    counted: &mut std::collections::HashMap<(usize, u32), u32>,
    ages: &mut Vec<u128>,
) {
    for i in (0..bots.len()).step_by(8) {
        for p in bots[i].lan.peers() {
            let Some(theirs) = bots.iter().find(|b| b.pose.name == p.pose.name) else {
                continue;
            };
            let newest = counted.entry((i, p.pose.id)).or_insert(0);
            for (at, state) in p.history.iter().filter(|(_, s)| s.sent_ms > *newest) {
                let sent = theirs
                    .sent
                    .iter()
                    .rev()
                    .find(|(ms, _)| *ms == state.sent_ms);
                if let Some((_, sent)) = sent {
                    ages.push(at.saturating_duration_since(*sent).as_millis());
                }
            }
            *newest = p
                .history
                .back()
                .map_or(*newest, |(_, s)| s.sent_ms.max(*newest));
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let addr = args.next().unwrap_or_else(|| "127.0.0.1:27015".into());
    let n: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(10);
    let secs: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(300);
    let start_at: Vec<f64> = args
        .next()
        .unwrap_or_default()
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let (x0, y0) = (
        start_at.first().copied().unwrap_or(0.0),
        start_at.get(1).copied().unwrap_or(0.0),
    );
    let (z0, heading) = (
        start_at.get(2).copied().unwrap_or(0.0),
        start_at.get(3).copied(),
    );
    let buses: Vec<String> = args
        .next()
        .unwrap_or_else(|| "Vehicles/MAN_SD200/MAN_SD80.bus".into())
        .split(';')
        .map(str::to_string)
        .collect();
    let mode = args.next().unwrap_or_default();
    let leader = mode.strip_prefix("trail:").map(str::to_string);
    let stand = mode == "stand" || mode == "running" || leader.is_some();
    let running = mode != "stand" && leader.is_none();
    // (x, y, z, heading, how far along) of the way the leader drove
    let mut trail: Vec<(f64, f64, f64, f32, f64)> = Vec::new();
    let mut parked = false;
    let need = 25.0 + 16.0 * n.max(1).saturating_sub(1) as f64 + 8.0;
    let addrs: Vec<std::net::SocketAddr> = std::net::ToSocketAddrs::to_socket_addrs(&addr)
        .expect("address")
        .collect();
    let mut bots: Vec<Bot> = Vec::new();
    let (start, dt) = (Instant::now(), 1.0 / 30.0);
    // (the newest state counted of a player a bot hears, and the ages since the last report)
    let mut counted: std::collections::HashMap<(usize, u32), u32> = Default::default();
    let mut ages: Vec<u128> = Vec::new();
    // (how far the cars went, and how far their speed says they go in that time; each as
    // the first bot last heard it changed: x, y, speed, and when)
    let (mut way, mut due) = (0.0, 0.0);
    let mut cars = std::collections::HashMap::new();
    // (the stops the first bot heard a bus leave, and the buses boarding now: by their scripts)
    let mut at_stop = std::collections::HashMap::new();
    let (mut left, mut boarding) = (0, 0);
    let (mut heard, mut silence, mut slowest) = (None::<Instant>, Duration::ZERO, Duration::ZERO);
    let (mut last, mut last_bytes, mut joined) = (
        Instant::now(),
        0u64,
        Instant::now() - Duration::from_secs(9),
    );
    while start.elapsed() < Duration::from_secs(secs) {
        let step = Instant::now();
        // one more every 2 s (thirty at once would be no players' way of coming)
        if bots.len() < n && joined.elapsed() >= Duration::from_secs(2) {
            let i = bots.len();
            // (`name=` before a bus names the bot that drives it - what it tests, say)
            let given = &buses[i % buses.len()];
            let (name, given) = match given
                .split_once('=')
                .filter(|(n, _)| !n.is_empty() && !n.contains(['/', '\\']))
            {
                Some((n, b)) => (n.to_string(), b.to_string()),
                None => (format!("bot{i:02}"), given.clone()),
            };
            let lan = LanSession::join_addr(addrs.clone(), None, &name, WorldInfo::default())
                .expect("join");
            // (a few metres apart, as buses at a stop)
            let (spec, paint) = given
                .rsplit_once('~')
                .map(|(b, p)| (b.to_string(), p.to_string()))
                .unwrap_or_else(|| (given.clone(), String::new()));
            let (bus, content) = spec
                .split_once('@')
                .map(|(b, f)| (b.to_string(), f.to_string()))
                .unwrap_or_else(|| (spec.clone(), String::new()));
            // (in a row along `heading`, the first a little ahead of the start: a player
            // who starts there is not inside one of them)
            let (x, y, h) = match heading {
                Some(h) => {
                    let (s, c) = h.to_radians().sin_cos();
                    let d = 25.0 + 16.0 * i as f64;
                    (x0 + s * d, y0 + c * d, h as f32)
                }
                None => (x0 + 15.0 * i as f64, y0, 0.0),
            };
            // (under the map until there is a way to park them on)
            let z = if leader.is_some() { -1000.0 } else { z0 };
            let pose = Pose {
                name,
                bus,
                content,
                paint,
                length: 12.0,
                width: 2.5,
                height: 3.0,
                x,
                y,
                z,
                heading: h,
                flags: omsi_net::FLAG_VEHICLE,
                ..Default::default()
            };
            bots.push(Bot {
                lan,
                pose,
                car: None,
                sent: Default::default(),
            });
            joined = Instant::now();
            if bots.len() == n {
                println!(
                    "{:>4} s: all {n} bots joined {addr}",
                    start.elapsed().as_secs()
                );
            }
        }
        if let (Some(name), false) = (&leader, parked) {
            let seen = bots.first().and_then(|b| {
                b.lan
                    .peers()
                    .find(|p| p.pose.name == *name)
                    .map(|p| (p.pose.x, p.pose.y, p.pose.z, p.pose.heading))
            });
            if let Some((x, y, z, h)) = seen {
                match trail.last().copied() {
                    None => trail.push((x, y, z, h, 0.0)),
                    Some(t) => {
                        let d = ((x - t.0).powi(2) + (y - t.1).powi(2)).sqrt();
                        if d >= 1.0 {
                            trail.push((x, y, z, h, t.4 + d));
                        }
                    }
                }
            }
            if bots.len() == n && trail.last().is_some_and(|t| t.4 >= need) {
                for (i, b) in bots.iter_mut().enumerate() {
                    let d = 25.0 + 16.0 * i as f64;
                    let k = trail
                        .iter()
                        .position(|t| t.4 >= d)
                        .unwrap_or(trail.len() - 1)
                        .max(1);
                    let (a, c) = (trail[k - 1], trail[k]);
                    let f = if c.4 > a.4 {
                        ((d - a.4) / (c.4 - a.4)).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    (b.pose.x, b.pose.y, b.pose.z, b.pose.heading) = (
                        a.0 + (c.0 - a.0) * f,
                        a.1 + (c.1 - a.1) * f,
                        a.2 + (c.2 - a.2) * f,
                        c.3,
                    );
                }
                parked = true;
                println!(
                    "{:>4} s: parked along {need:.0} m of {name}'s way",
                    start.elapsed().as_secs()
                );
            }
        }
        for (i, b) in bots.iter_mut().enumerate() {
            // (the world frames are the people's: only drained here, and timed)
            for (at, _) in b.lan.take_world() {
                if i == 0 {
                    silence = silence.max(at.saturating_duration_since(heard.unwrap_or(at)));
                    heard = Some(at);
                }
            }
            if i == 0 {
                let table = b.lan.traffic_client();
                boarding = 0;
                for id in table.ids() {
                    let Some(p) = table.newest(id) else { continue };
                    boarding += (p.at_station == 1) as u32;
                    if at_stop.insert(id, p.at_station) == Some(1) && p.at_station != 1 {
                        left += 1;
                    }
                    let now = (p.pos[0], p.pos[1], p.speed.abs());
                    let (was, at) = *cars.entry(id).or_insert((now, step));
                    if was == now {
                        continue;
                    }
                    let secs = step.duration_since(at).as_secs_f64();
                    let moved = (now.0 - was.0).hypot(now.1 - was.1);
                    // (not across a stand, nor a car put somewhere else)
                    if secs < 1.5 && moved < 30.0 {
                        way += moved;
                        due += (was.2 + now.2) / 2.0 * secs;
                    }
                    cars.insert(id, (now, step));
                }
            }
            if !stand {
                let table = b.lan.traffic_client();
                let mut ids: Vec<_> = table.ids().collect();
                ids.sort();
                // the i-th car it hears of, so that the bots spread
                let id = b
                    .car
                    .filter(|c| table.get(*c).is_some())
                    .or_else(|| ids.get(i % ids.len().max(1)).copied());
                match id.and_then(|id| table.newest(id).map(|p| (id, p))) {
                    Some((id, p)) => {
                        b.car = Some(id);
                        (
                            b.pose.x,
                            b.pose.y,
                            b.pose.z,
                            b.pose.heading,
                            b.pose.speed_kmh,
                        ) = (
                            p.pos[0],
                            p.pos[1],
                            p.pos[2],
                            p.heading as f32,
                            (p.speed * 3.6) as f32,
                        );
                    }
                    None => b.car = None,
                }
            }
            if running {
                b.pose.rpm = if b.pose.rpm == 600.0 { 610.0 } else { 600.0 };
            }
            b.lan.tick(dt as f32, &b.pose);
            b.sent.push_back((b.lan.stamp_ms().max(1), Instant::now()));
            if b.sent.len() > 1800 {
                b.sent.pop_front();
            }
        }
        take_ages(&bots, &mut counted, &mut ages);
        if last.elapsed() >= Duration::from_secs(10) && leader.is_some() && !parked {
            println!(
                "{:>4} s: {:.0} m of {need:.0} m driven",
                start.elapsed().as_secs(),
                trail.last().map(|t| t.4).unwrap_or(0.0)
            );
        }
        if last.elapsed() >= Duration::from_secs(10) {
            let bytes: u64 = bots.iter().map(|b| b.lan.received).sum();
            let seen: Vec<usize> = bots
                .iter()
                .map(|b| b.lan.peers().filter(|p| p.has_info).count())
                .collect();
            let driving = bots.iter().filter(|b| b.car.is_some()).count();
            println!(
                "{:>4} s: {driving}/{n} driving, they see {}..{} players, the server sends them {:.0} kB/s",
                start.elapsed().as_secs(),
                seen.iter().min().unwrap_or(&0),
                seen.iter().max().unwrap_or(&0),
                (bytes - last_bytes) as f64 / 1024.0 / last.elapsed().as_secs_f64()
            );
            ages.sort_unstable();
            if let Some(worst) = ages.last() {
                println!(
                    "        {} states come {} ms old (half), {} ms (99 %), {worst} ms at worst",
                    ages.len(),
                    ages[ages.len() / 2],
                    ages[ages.len() * 99 / 100],
                );
            }
            ages.clear();
            if due > 20.0 {
                println!(
                    "        the server's world moves at {:.0} % of real time",
                    way / due * 100.0
                );
            }
            (way, due) = (0.0, 0.0);
            println!("        the buses it hears of left {left} stops, {boarding} are boarding");
            left = 0;
            println!(
                "        the server's longest silence {} ms, the bots' longest frame {} ms",
                silence.as_millis(),
                slowest.as_millis()
            );
            (silence, slowest) = (Duration::ZERO, Duration::ZERO);
            (last, last_bytes) = (Instant::now(), bytes);
        }
        slowest = slowest.max(step.elapsed());
        std::thread::sleep(Duration::from_secs_f64(dt).saturating_sub(step.elapsed()));
    }
    for b in &bots {
        b.lan.leave();
    }
}
