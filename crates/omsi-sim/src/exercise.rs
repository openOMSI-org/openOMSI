//! Short driving exercises with a mark: where the bus is put, what is to be done, and how
//! many points it was worth. An exercise is a small text file, so that maps can bring their
//! own:
//!
//! ```text
//! kind = stop            # stop, smooth, corner or bay
//! map = Grundorf         # the map's folder
//! start = 480.1 296.2 204
//! mark = 428.4 241.7 227
//! name = My first stop   # left out: the kind's own name
//! ```
//!
//! `start` is where the bus stands (x, y, heading). `mark` is the point at the kerb where the
//! front door side of the bus's front should be, facing that way; for `corner` the line its
//! front has to cross, and for `bay` where the middle of its rear should be.

use crate::VehicleInstance;
use glam::{DVec2, DVec3};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Stop at the mark, close to the kerb.
    Stop,
    /// Pull away and stop at the mark without a jolt.
    Smooth,
    /// Round a tight corner without touching anything.
    Corner,
    /// Backwards into a bay.
    Bay,
}

/// A place on the ground and a heading (degrees, clockwise from north).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub at: DVec2,
    pub heading: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Exercise {
    /// What its best result is kept by.
    pub id: String,
    pub kind: Kind,
    pub map: String,
    pub name: Option<String>,
    pub start: Place,
    pub mark: Place,
}

/// The exercises the game brings along, all on Grundorf.
const OWN: [(&str, &str); 4] = [
    ("grundorf-stop", include_str!("exercise/stop.txt")),
    ("grundorf-smooth", include_str!("exercise/smooth.txt")),
    ("grundorf-corner", include_str!("exercise/corner.txt")),
    ("grundorf-bay", include_str!("exercise/bay.txt")),
];

/// The pull away of a `smooth` exercise has to reach this (m/s), or creeping would win it.
pub const PACE: f32 = 25.0 / 3.6;
/// Standing this long (s) ends an exercise.
const STANDING: f32 = 1.5;
/// Further than this from the mark (m) a bus that stands has only paused.
const NEAR: f64 = 8.0;

impl Exercise {
    pub fn parse(id: &str, text: &str) -> Option<Exercise> {
        let mut found = Exercise {
            id: id.to_string(),
            kind: Kind::Stop,
            map: String::new(),
            name: None,
            start: Place::default(),
            mark: Place::default(),
        };
        let (mut kind, mut start, mut mark) = (None, None, None);
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim().to_ascii_lowercase().as_str() {
                "kind" => kind = kind_of(value),
                "map" => found.map = value.to_string(),
                "name" => found.name = Some(value.to_string()).filter(|n| !n.is_empty()),
                "start" => start = place(value),
                "mark" => mark = place(value),
                _ => {}
            }
        }
        found.kind = kind?;
        found.start = start?;
        found.mark = mark?;
        Some(found)
    }

    /// The exercises of the map in folder `map`: the game's own, then the text files in
    /// `folders`. A file that names no map belongs to the map whose folder it is in.
    pub fn of_map(map: &str, folders: &[std::path::PathBuf]) -> Vec<Exercise> {
        let own = OWN
            .iter()
            .filter_map(|(id, text)| Exercise::parse(id, text));
        let files = folders.iter().flat_map(|f| in_folder(f));
        own.chain(files)
            .filter(|e| e.map.is_empty() || e.map.eq_ignore_ascii_case(map))
            .collect()
    }
}

fn in_folder(folder: &Path) -> Vec<Exercise> {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<Exercise> = dir
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("txt")))
        .filter_map(|p| {
            let text = std::fs::read(&p).ok()?;
            let id = p.file_stem()?.to_string_lossy().into_owned();
            Exercise::parse(&id, &String::from_utf8_lossy(&text))
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn kind_of(word: &str) -> Option<Kind> {
    Some(match word.to_ascii_lowercase().as_str() {
        "stop" => Kind::Stop,
        "smooth" => Kind::Smooth,
        "corner" => Kind::Corner,
        "bay" => Kind::Bay,
        _ => return None,
    })
}

fn place(value: &str) -> Option<Place> {
    let mut n = value.split_whitespace().map(|x| x.parse::<f64>().ok());
    let mut next = || n.next().flatten().filter(|x| x.is_finite());
    Some(Place {
        at: DVec2::new(next()?, next()?),
        heading: next()?,
    })
}

impl Place {
    /// `p` as seen from here: across to the right, and ahead (m).
    fn local(&self, p: DVec2) -> DVec2 {
        let (s, c) = self.heading.to_radians().sin_cos();
        let d = p - self.at;
        DVec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
    }

    pub fn world(&self, across: f64, ahead: f64) -> DVec2 {
        let (s, c) = self.heading.to_radians().sin_cos();
        self.at + DVec2::new(across * c + ahead * s, ahead * c - across * s)
    }
}

/// The lines painted on the road for the mark: each its four corners on the ground.
pub fn painted(e: &Exercise) -> Vec<[DVec2; 4]> {
    let strip = |x0: f64, x1: f64, y0: f64, y1: f64| {
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| e.mark.world(x, y))
    };
    match e.kind {
        // (a line across the lane, from the kerb)
        Kind::Stop | Kind::Smooth | Kind::Corner => vec![strip(-3.2, 0.0, -0.15, 0.15)],
        // (the bay's end and its two sides)
        Kind::Bay => vec![
            strip(-1.75, 1.75, -0.3, 0.0),
            strip(-1.75, -1.6, 0.0, 12.0),
            strip(1.6, 1.75, 0.0, 12.0),
        ],
    }
}

/// How an exercise went.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    /// 0 to 100.
    pub points: u32,
    /// Past (+) or short of the mark, and to its side (m).
    pub ahead: f64,
    pub aside: f64,
    /// How far the bus stands from the mark's heading (degrees).
    pub askew: f64,
    /// The strongest pull away or braking (m/s²).
    pub jolt: f32,
    pub seconds: f32,
    pub hits: u32,
}

/// Where the bus is in a step of an exercise.
struct Pose {
    front_right: DVec2,
    front: DVec2,
    rear: DVec2,
    front_heading: f64,
    rear_heading: f64,
}

fn pose(v: &VehicleInstance) -> Pose {
    const PLAIN: [f32; 6] = [2.5, 12.0, 3.0, 0.0, 0.0, 1.5];
    let at = |pos: DVec3, heading: f64, x: f32, y: f32| {
        let here = Place {
            at: pos.truncate(),
            heading,
        };
        here.world(x as f64, y as f64)
    };
    let bb = v.ty.body_box().unwrap_or(PLAIN);
    let front = bb[4] + bb[1] * 0.5;
    let (rear, rear_heading) = match v.trailers.last() {
        Some(t) => {
            let b = t.ty.body_box().unwrap_or(PLAIN);
            let h = t.body_heading();
            (at(t.position, h, b[3], b[4] - b[1] * 0.5), h)
        }
        None => {
            let y = bb[4] - bb[1] * 0.5;
            (at(v.position, v.heading, bb[3], y), v.heading)
        }
    };
    Pose {
        front_right: at(v.position, v.heading, bb[3] + bb[0] * 0.5, front),
        front: at(v.position, v.heading, bb[3], front),
        rear,
        front_heading: v.heading,
        rear_heading,
    }
}

/// An exercise being driven.
#[derive(Clone, Debug)]
pub struct Run {
    pub exercise: Exercise,
    seconds: f32,
    moved: bool,
    standing: f32,
    fastest: f32,
    /// The speed followed smoothly: what its change is, a passenger feels.
    felt: Option<f32>,
    jolt: f32,
    crashes: u32,
    /// How far ahead of the mark the front was (m).
    was: Option<f64>,
}

impl Run {
    pub fn new(exercise: Exercise, v: &VehicleInstance) -> Run {
        Run {
            exercise,
            seconds: 0.0,
            moved: false,
            standing: 0.0,
            fastest: 0.0,
            felt: None,
            jolt: 0.0,
            crashes: v.crashes,
            was: None,
        }
    }

    /// One frame; the outcome once the exercise is over.
    pub fn step(&mut self, v: &VehicleInstance, dt: f32) -> Option<Outcome> {
        self.drive(v.physics.speed, dt);
        if !self.moved {
            return None;
        }
        let p = pose(v);
        let hits = v.crashes.saturating_sub(self.crashes);
        self.judge(&p, hits)
    }

    fn drive(&mut self, speed: f32, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        self.moved |= speed.abs() > 0.5;
        if self.moved {
            self.seconds += dt;
        }
        self.fastest = self.fastest.max(speed.abs());
        self.standing = if speed.abs() < 0.05 {
            self.standing + dt
        } else {
            0.0
        };
        let felt = self.felt.unwrap_or(speed);
        let next = felt + (speed - felt) * (dt / 0.35).min(1.0);
        self.jolt = self.jolt.max(((next - felt) / dt).abs());
        self.felt = Some(next);
    }

    fn judge(&mut self, p: &Pose, hits: u32) -> Option<Outcome> {
        let mark = &self.exercise.mark;
        let (at, heading) = match self.exercise.kind {
            Kind::Bay => (p.rear, p.rear_heading),
            Kind::Corner => (p.front, p.front_heading),
            _ => (p.front_right, p.front_heading),
        };
        let here = mark.local(at);
        let askew = (heading - mark.heading + 540.0).rem_euclid(360.0) - 180.0;
        let was = self.was.replace(here.y);
        let over = match self.exercise.kind {
            // (its front over the line, the right way)
            Kind::Corner => {
                was.is_some_and(|w| w < 0.0)
                    && here.y >= 0.0
                    && here.x.abs() < 8.0
                    && askew.abs() < 60.0
            }
            _ => self.standing >= STANDING && here.length() < NEAR,
        };
        let mut out = Outcome {
            points: 0,
            ahead: here.y,
            aside: here.x,
            askew,
            jolt: self.jolt,
            seconds: self.seconds,
            hits,
        };
        out.points = points(self.exercise.kind, &out, self.fastest);
        over.then_some(out)
    }
}

/// The points of an outcome: a hundred less what went wrong, with a little left free.
fn points(kind: Kind, o: &Outcome, fastest: f32) -> u32 {
    let over = |x: f64, free: f64, each: f64| (x.abs() - free).max(0.0) * each;
    let lost = match kind {
        // (half a metre at the mark, a hand's breadth or two at the kerb)
        Kind::Stop => over(o.ahead, 0.5, 15.0) + over(o.aside, 0.3, 60.0) + over(o.askew, 2.0, 3.0),
        Kind::Smooth => {
            let slow = if fastest < PACE { 50.0 } else { 0.0 };
            over(o.jolt as f64, 1.1, 45.0) + over(o.ahead, 1.0, 10.0) + slow
        }
        Kind::Corner => over(o.seconds as f64, 60.0, 0.5),
        Kind::Bay => over(o.ahead, 0.5, 15.0) + over(o.aside, 0.3, 40.0) + over(o.askew, 3.0, 3.0),
    };
    (100.0 - lost - 25.0 * o.hits as f64)
        .clamp(0.0, 100.0)
        .round() as u32
}

/// The best results, as their file has them: a line `id=points` each.
pub fn best_in(text: &str, id: &str) -> Option<u32> {
    let of = |l: &str| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == id).then(|| v.trim().parse().ok()).flatten()
    };
    text.lines().find_map(of)
}

/// The same file with `points` for `id`, when they beat what it has.
pub fn with_best(text: &str, id: &str, points: u32) -> Option<String> {
    if best_in(text, id).is_some_and(|b| b >= points) {
        return None;
    }
    let others = |l: &&str| l.split_once('=').is_some_and(|(k, _)| k.trim() != id);
    let mut out: String = (text.lines().filter(others))
        .map(|l| format!("{l}\n"))
        .collect();
    out.push_str(&format!("{id}={points}\n"));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop() -> Exercise {
        Exercise::parse("t", "kind=stop\nmap=X\nstart=0 0 0\nmark=2 50 0").unwrap()
    }

    fn run(e: Exercise) -> Run {
        Run {
            exercise: e,
            seconds: 0.0,
            moved: false,
            standing: 0.0,
            fastest: 0.0,
            felt: None,
            jolt: 0.0,
            crashes: 0,
            was: None,
        }
    }

    fn front_at(x: f64, y: f64, heading: f64) -> Pose {
        let p = DVec2::new(x, y);
        Pose {
            front_right: p,
            front: p,
            rear: p,
            front_heading: heading,
            rear_heading: heading,
        }
    }

    #[test]
    fn the_games_own_exercises_read() {
        let all = Exercise::of_map("grundorf", &[]);
        assert_eq!(all.len(), OWN.len());
        assert!(Exercise::of_map("Berlin-Spandau", &[]).is_empty());
        for e in all {
            assert!(!painted(&e).is_empty());
            assert!(e.start.at.distance(e.mark.at) > 20.0, "{}", e.id);
        }
    }

    #[test]
    fn a_file_without_its_places_is_none() {
        assert!(Exercise::parse("t", "kind=stop\nstart=0 0 0").is_none());
        assert!(Exercise::parse("t", "kind=stop\nstart=0 0\nmark=1 2 3").is_none());
        assert!(Exercise::parse("t", "kind=fly\nstart=0 0 0\nmark=1 2 3").is_none());
    }

    #[test]
    fn a_stop_right_at_the_mark_is_full_marks() {
        let mut r = run(stop());
        r.drive(5.0, 0.02);
        assert_eq!(r.judge(&front_at(1.8, 30.0, 0.0), 0), None);
        for _ in 0..100 {
            r.drive(0.0, 0.02);
        }
        // (paused on the way, far from the mark)
        assert_eq!(r.judge(&front_at(1.8, 30.0, 0.0), 0), None);
        assert_eq!(r.judge(&front_at(1.8, 50.2, 0.5), 0).unwrap().points, 100);
        let far = r.judge(&front_at(0.8, 48.0, 0.5), 0).unwrap();
        assert!(far.points < 60, "{far:?}");
        let hit = r.judge(&front_at(1.8, 50.2, 0.5), 1).unwrap();
        assert_eq!((hit.points, hit.hits), (75, 1));
    }

    #[test]
    fn a_hard_stop_costs_a_smooth_exercise_its_points() {
        let drive = |brake: f32| {
            let mut r = run(Exercise {
                kind: Kind::Smooth,
                ..stop()
            });
            let mut v = 0.0f32;
            while v < 8.0 {
                v += 0.8 * 0.02;
                r.drive(v, 0.02);
            }
            while v > 0.0 {
                v = (v - brake * 0.02).max(0.0);
                r.drive(v, 0.02);
            }
            for _ in 0..100 {
                r.drive(0.0, 0.02);
            }
            r.judge(&front_at(2.0, 50.0, 0.0), 0).unwrap().points
        };
        assert_eq!(drive(0.9), 100);
        assert!(drive(3.0) < 40);
    }

    #[test]
    fn a_corner_ends_as_the_front_crosses_the_line() {
        let mut r = run(Exercise {
            kind: Kind::Corner,
            ..stop()
        });
        r.drive(5.0, 0.02);
        assert_eq!(r.judge(&front_at(0.0, 49.0, 0.0), 0), None);
        assert!(r.judge(&front_at(0.0, 50.1, 0.0), 0).is_some());
        // (over it the wrong way round)
        r.was = None;
        assert_eq!(r.judge(&front_at(0.0, 49.0, 180.0), 0), None);
        assert_eq!(r.judge(&front_at(0.0, 50.1, 180.0), 0), None);
    }

    #[test]
    fn only_a_better_result_is_kept() {
        let one = with_best("", "a", 40).unwrap();
        let two = with_best(&one, "b", 70).unwrap();
        assert_eq!(
            (best_in(&two, "a"), best_in(&two, "b")),
            (Some(40), Some(70))
        );
        assert_eq!(with_best(&two, "a", 40), None);
        assert_eq!(best_in(&with_best(&two, "a", 41).unwrap(), "a"), Some(41));
    }
}
