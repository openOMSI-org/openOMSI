//! What a trip driven is worth: its report's marks (0 to 100), the overall mark and the grade.
//! OMSI's own ratings (`career`) go into the personnel file and to the plugins as before; they
//! tell a trip badly - one jolt cost as much on 1 km as on 30, a stop 181 s late as much as one
//! never served, and one grumpy passenger out of one made 0 %.

/// What is counted while driving, over the session. A trip's own is the difference between its
/// end and its start (`since`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tally {
    /// Metres driven with passengers aboard: only they feel a jolt.
    pub ridden_metres: f64,
    pub hard_braking: i32,
    pub hard_acceleration: i32,
    pub hard_cornering: i32,
    /// The jolts weighed by how hard they were (1 at the limit, 2 at twice it).
    pub roughness: f64,
    pub collisions: i32,
    /// The collisions weighed by speed (1 from 5 m/s).
    pub collision_weight: f64,
    pub hurt: i32,
    pub door_seconds: f64,
    pub stepped_in: i32,
    pub content: i32,
    /// Riders the driving upset.
    pub upset: i32,
    pub tickets_asked: i32,
    pub ticket_points: i32,
    pub metres: f64,
    pub fuel_litres: f64,
    pub energy_kwh: f64,
    /// What costs fuel (`eco`): hard starts, late brakings, and idling past a minute.
    pub eager_starts: i32,
    pub late_braking: i32,
    pub idle_seconds: f64,
}

impl Tally {
    pub fn since(&self, start: &Tally) -> Tally {
        Tally {
            ridden_metres: self.ridden_metres - start.ridden_metres,
            hard_braking: self.hard_braking - start.hard_braking,
            hard_acceleration: self.hard_acceleration - start.hard_acceleration,
            hard_cornering: self.hard_cornering - start.hard_cornering,
            roughness: self.roughness - start.roughness,
            collisions: self.collisions - start.collisions,
            collision_weight: self.collision_weight - start.collision_weight,
            hurt: self.hurt - start.hurt,
            door_seconds: self.door_seconds - start.door_seconds,
            stepped_in: self.stepped_in - start.stepped_in,
            content: self.content - start.content,
            upset: self.upset - start.upset,
            tickets_asked: self.tickets_asked - start.tickets_asked,
            ticket_points: self.ticket_points - start.ticket_points,
            metres: self.metres - start.metres,
            fuel_litres: self.fuel_litres - start.fuel_litres,
            energy_kwh: self.energy_kwh - start.energy_kwh,
            eager_starts: self.eager_starts - start.eager_starts,
            late_braking: self.late_braking - start.late_braking,
            idle_seconds: self.idle_seconds - start.idle_seconds,
        }
    }

    /// The fuel and the energy used, each with its average over a distance worth one.
    pub fn consumption(&self) -> Vec<(&'static str, String)> {
        let km = self.metres / 1000.0;
        let mut out = Vec::new();
        if self.fuel_litres >= 0.05 {
            let mut text = format!("{:.1} l", self.fuel_litres);
            if km >= 0.5 {
                text += &format!(" ({:.0} l/100 km)", self.fuel_litres / km * 100.0);
            }
            out.push(("fuel used", text));
        }
        if self.energy_kwh >= 0.05 {
            let mut text = format!("{:.1} kWh", self.energy_kwh);
            if km >= 0.5 {
                text += &format!(" ({:.2} kWh/km)", self.energy_kwh / km);
            }
            out.push(("energy used", text));
        }
        out
    }

    pub fn jolts(&self) -> i32 {
        self.hard_braking + self.hard_acceleration + self.hard_cornering
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Punctuality,
    Smoothness,
    Safety,
    Passengers,
    Tickets,
}

impl Part {
    pub const ALL: [Part; 5] = [
        Part::Punctuality,
        Part::Smoothness,
        Part::Safety,
        Part::Passengers,
        Part::Tickets,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Part::Punctuality => "Punctuality",
            Part::Smoothness => "Smooth driving",
            Part::Safety => "Safety",
            Part::Passengers => "Passengers",
            Part::Tickets => "Tickets",
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Part::Punctuality => "Next time: keep an eye on the departure times",
            Part::Smoothness => "Next time: brake earlier and take the bends more gently",
            Part::Safety => "Next time: keep more distance and close the doors before you go",
            Part::Passengers => {
                "Next time: look after the heating, the saloon lights and a gentle ride"
            }
            Part::Tickets => "Next time: give the right ticket and the right change",
        }
    }

    fn weight(self) -> f64 {
        match self {
            Part::Punctuality => 35.0,
            Part::Smoothness => 25.0,
            Part::Safety => 20.0,
            Part::Passengers | Part::Tickets => 10.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    OffCourse = 1,
    Bumpy,
    OnTrack,
    FirstClass,
}

impl Grade {
    pub fn of(score: f64) -> Grade {
        match score.round() {
            s if s >= 92.0 => Grade::FirstClass,
            s if s >= 70.0 => Grade::OnTrack,
            s if s >= 50.0 => Grade::Bumpy,
            _ => Grade::OffCourse,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Grade::FirstClass => "First class",
            Grade::OnTrack => "Right on track",
            Grade::Bumpy => "Bumpy ride",
            Grade::OffCourse => "Off course",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Score {
    /// Each part's mark; none where the trip had nothing to judge it by.
    pub parts: [(Part, Option<f64>); 5],
    pub total: f64,
    pub grade: Grade,
}

impl Score {
    /// `stops`: the mean of the stops' marks (`stop_mark`, 0 for one not served), and the share
    /// of them served. `tally`: none for a trip the bus was not driven on.
    pub fn of(stops: Option<(f64, f64)>, tally: Option<&Tally>) -> Score {
        let parts = Part::ALL.map(|p| {
            let mark = match p {
                Part::Punctuality => stops.map(|s| s.0),
                Part::Smoothness => tally.and_then(smoothness),
                Part::Safety => tally.map(safety),
                Part::Passengers => tally.and_then(passengers),
                Part::Tickets => tally.and_then(tickets),
            };
            (p, mark.map(|m| m.clamp(0.0, 100.0)))
        });
        let rated = || parts.iter().filter_map(|(p, m)| m.map(|m| (p.weight(), m)));
        let weight: f64 = rated().map(|(w, _)| w).sum();
        let mean = if weight > 0.0 {
            rated().map(|(w, m)| w * m).sum::<f64>() / weight
        } else {
            0.0
        };
        // Good marks elsewhere do not make up for somebody hurt or half the line left out.
        let served = stops.map_or(1.0, |s| s.1);
        let cap = if served < 0.5 {
            49.0
        } else if tally.is_some_and(|t| t.hurt > 0) || served < 0.75 {
            69.0
        } else if tally.is_some_and(|t| t.collisions > 0) {
            87.0
        } else {
            100.0
        };
        let total = mean.min(cap);
        Score {
            parts,
            total,
            grade: Grade::of(total),
        }
    }

    /// The weakest part, when it is worth a word.
    pub fn weakest(&self) -> Option<Part> {
        self.parts
            .iter()
            .filter_map(|(p, m)| m.map(|m| (*p, m)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, m)| *m < 80.0)
            .map(|(p, _)| p)
    }
}

/// A stop served `late` s after its arrival and left `early` s before its departure (each 0 when
/// it was not): full marks within what counts as on time, none ten minutes late or five early.
pub fn stop_mark(late: f64, early: f64) -> f64 {
    let fall = |by: f64, free: f64, none: f64| ((by - free) / (none - free)).clamp(0.0, 1.0);
    let late = fall(late, crate::career::LATE_ARRIVAL, 600.0);
    let early = fall(early, -crate::career::EARLY_DEPARTURE, 300.0);
    100.0 * (1.0 - late.max(early))
}

/// By the jolts per kilometre driven with passengers: 1 leaves 64, 2 leave 41. A trip under a
/// kilometre is judged as one.
fn smoothness(t: &Tally) -> Option<f64> {
    (t.ridden_metres > 0.0)
        .then(|| 100.0 * (-0.45 * t.roughness / (t.ridden_metres / 1000.0).max(1.0)).exp())
}

fn safety(t: &Tally) -> f64 {
    let crashes = 15.0 * t.collisions as f64 + 35.0 * t.collision_weight;
    100.0 - crashes - 60.0 * t.hurt as f64 - (2.0 * t.door_seconds).min(30.0)
}

/// Two content passengers are added, so that one grumble in a nearly empty bus is not 0.
fn passengers(t: &Tally) -> Option<f64> {
    let n = t.stepped_in.max(t.upset);
    (n > 0).then(|| {
        let share = |good: i32| (good + 2) as f64 / (n + 2) as f64;
        100.0 * share(t.content.min(n)) * share(n - t.upset)
    })
}

/// Two points a ticket; one well sold ticket is added for the same reason.
fn tickets(t: &Tally) -> Option<f64> {
    (t.tickets_asked > 0)
        .then(|| 100.0 * (t.ticket_points + 2) as f64 / (2 * t.tickets_asked + 2) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean() -> Tally {
        Tally {
            ridden_metres: 8000.0,
            stepped_in: 20,
            content: 20,
            tickets_asked: 5,
            ticket_points: 10,
            ..Default::default()
        }
    }

    fn mark(s: &Score, part: Part) -> Option<f64> {
        s.parts.iter().find(|p| p.0 == part).unwrap().1
    }

    #[test]
    fn a_clean_trip_is_first_class_and_has_no_advice() {
        let s = Score::of(Some((100.0, 1.0)), Some(&clean()));
        assert_eq!((s.total, s.grade), (100.0, Grade::FirstClass));
        assert_eq!(s.weakest(), None);
    }

    #[test]
    fn a_stop_loses_marks_by_degrees() {
        assert_eq!(stop_mark(0.0, 0.0), 100.0);
        assert_eq!(stop_mark(180.0, 0.0), 100.0);
        assert!((stop_mark(390.0, 0.0) - 50.0).abs() < 1e-9);
        assert_eq!(stop_mark(3600.0, 0.0), 0.0);
        assert_eq!(stop_mark(0.0, 120.0), 100.0);
        assert!((stop_mark(0.0, 210.0) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn the_same_jolts_weigh_less_on_a_longer_trip() {
        let on = |km: f64| {
            let t = Tally {
                ridden_metres: km * 1000.0,
                roughness: 3.0,
                ..clean()
            };
            mark(&Score::of(None, Some(&t)), Part::Smoothness).unwrap()
        };
        assert!(
            on(2.0) < 55.0 && on(12.0) > 88.0,
            "{} {}",
            on(2.0),
            on(12.0)
        );
        assert_eq!(on(0.1), on(1.0), "a trip round the corner is no disaster");
    }

    #[test]
    fn what_was_not_there_is_not_judged() {
        let empty = Tally::default();
        let s = Score::of(Some((90.0, 1.0)), Some(&empty));
        for part in [Part::Smoothness, Part::Passengers, Part::Tickets] {
            assert_eq!(mark(&s, part), None);
        }
        assert!((s.total - (90.0 * 35.0 + 100.0 * 20.0) / 55.0).abs() < 1e-9);
        let nothing = Score::of(None, None);
        assert_eq!((nothing.total, nothing.weakest()), (0.0, None));
    }

    #[test]
    fn one_grumble_in_an_empty_bus_is_not_a_disaster() {
        let one = Tally {
            stepped_in: 1,
            content: 0,
            ..clean()
        };
        let all = Tally {
            content: 0,
            ..clean()
        };
        let of = |t: &Tally| mark(&Score::of(None, Some(t)), Part::Passengers).unwrap();
        assert!(of(&one) > 60.0 && of(&all) < 10.0);
    }

    #[test]
    fn grave_faults_cap_the_grade() {
        let hurt = Tally { hurt: 1, ..clean() };
        assert!(Score::of(Some((100.0, 1.0)), Some(&hurt)).grade <= Grade::Bumpy);
        let bump = Tally {
            collisions: 1,
            ..clean()
        };
        assert_eq!(
            Score::of(Some((100.0, 1.0)), Some(&bump)).grade,
            Grade::OnTrack
        );
        assert_eq!(
            Score::of(Some((20.0, 0.2)), Some(&clean())).grade,
            Grade::OffCourse,
            "eight stops of ten driven past"
        );
        assert_eq!(
            Score::of(Some((70.0, 0.7)), Some(&clean())).grade,
            Grade::Bumpy
        );
    }

    #[test]
    fn the_grade_is_the_rounded_marks() {
        for (score, grade) in [
            (91.6, Grade::FirstClass),
            (91.4, Grade::OnTrack),
            (69.4, Grade::Bumpy),
            (49.4, Grade::OffCourse),
        ] {
            assert_eq!(Grade::of(score), grade);
        }
    }
}
