use super::*;

pub(super) fn pack(mut lines: Vec<core::LineInfo>) -> Value {
    let mut known: std::collections::HashMap<Vec<(String, u64, bool)>, usize> = Default::default();
    let (mut patterns, mut runs) = (Vec::new(), Vec::new());
    let trips = lines
        .iter_mut()
        .flat_map(|l| &mut l.tours)
        .flat_map(|t| &mut t.trips);
    for trip in trips {
        let stops = std::mem::take(&mut trip.stops);
        let pattern: Vec<_> = stops
            .iter()
            .map(|s| (s.name.as_str(), s.after, s.passed))
            .collect();
        let key = stops
            .iter()
            .map(|s| (s.name.clone(), s.after.to_bits(), s.passed));
        runs.push(*known.entry(key.collect()).or_insert_with(|| {
            patterns.push(json!(pattern));
            patterns.len() - 1
        }));
    }
    json!({ "lines": lines, "patterns": patterns, "runs": runs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trips_over_the_same_stops_share_one_run() {
        let stop = |after: f64| core::StopInfo {
            name: "A".into(),
            arr: 0.0,
            dep: 0.0,
            after,
            passed: false,
        };
        let trip = |stops| core::TripInfo {
            name: String::new(),
            index: 1,
            line: String::new(),
            from: String::new(),
            terminus: String::new(),
            departure: 0.0,
            arrival: 0.0,
            stops,
            calls: 0,
            km: 0.0,
        };
        let line = core::LineInfo {
            name: String::new(),
            user_allowed: true,
            termini: Vec::new(),
            tours: vec![core::TourInfo {
                prep_previous: true,
                from_yesterday: false,
                id: String::new(),
                number: String::new(),
                ai_group: String::new(),
                first: 0.0,
                last: 0.0,
                days: String::new(),
                runs: true,
                next_run: None,
                trips: vec![
                    trip(vec![stop(0.0), stop(60.0)]),
                    trip(vec![stop(0.0), stop(90.0)]),
                    trip(vec![stop(0.0), stop(60.0)]),
                ],
            }],
        };
        let v = pack(vec![line]);
        assert_eq!(v["runs"], json!([0, 1, 0]));
        assert_eq!(
            v["patterns"][1],
            json!([["A", 0.0, false], ["A", 90.0, false]])
        );
    }
}
