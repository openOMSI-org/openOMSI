//! Timetable HUD row construction for the active player duty.

/// OMSI's timetable window: the current trip's stops with their times, the ones served
/// greyed, the next one marked.
pub(super) fn timetable_rows(
    duty: Option<&crate::schedule::PlayerDuty>,
    delay: Option<f64>,
    predicted: Option<&[(i64, f64)]>,
) -> Option<crate::ui::TimetableView> {
    let d = duty?;
    let trip = d.trips.get(d.trip_index)?;
    let hm = |t: f64| crate::units::ClockFormat::now().time(t, false);
    let line = if trip.line.trim().is_empty() {
        d.line.trim()
    } else {
        trip.line.trim()
    };
    let meta = format!(
        "{} {}  -  {} {}/{}",
        omsi_ui::tr("Tour"),
        d.tour.trim(),
        omsi_ui::tr("Trip"),
        d.trip_index + 1,
        d.trips.len()
    );
    // (the first stop is left, the last arrived at; the others both, as the launcher's trips)
    let stops: Vec<(usize, &_)> = trip
        .stops
        .iter()
        .enumerate()
        .filter(|(_, s)| s.stops)
        .collect();
    let (first, last) = (stops.first().map(|s| s.0), stops.last().map(|s| s.0));
    let mut pred_idx = 0usize;
    let rows = stops
        .iter()
        .map(|&(k, s)| crate::ui::TimetableRow {
            name: s.name.trim().to_string(),
            arr: if Some(k) == first {
                String::new()
            } else {
                hm(s.arr)
            },
            dep: if Some(k) == last {
                String::new()
            } else {
                hm(s.dep)
            },
            expected: if k < d.next_stop {
                String::new()
            } else {
                let pred = predicted.and_then(|preds| {
                    let found = preds[pred_idx..]
                        .iter()
                        .position(|p| p.0 == s.object_id)
                        .map(|rel| pred_idx + rel)?;
                    pred_idx = found + 1;
                    Some(preds[found].1)
                });
                match pred {
                    Some(t) => hm(t.rem_euclid(86400.0)),
                    None => hm(
                        (if Some(k) == first { s.dep } else { s.arr } + delay.unwrap_or(0.0))
                            .rem_euclid(86400.0),
                    ),
                }
            },
            state: if k < d.next_stop {
                0
            } else if k == d.next_stop {
                1
            } else {
                2
            },
        })
        .collect();
    // the trip after this one
    let next = d.trips.get(d.trip_index + 1).map(|n| {
        (
            format!(
                "{} {}",
                if n.line.trim().is_empty() {
                    d.line.trim()
                } else {
                    n.line.trim()
                },
                n.terminus.trim()
            ),
            hm(n.departure),
        )
    });
    Some(crate::ui::TimetableView {
        line: line.to_string(),
        terminus: trip.terminus.trim().to_string(),
        meta,
        delay: delay.unwrap_or(0.0),
        rows,
        next,
    })
}
