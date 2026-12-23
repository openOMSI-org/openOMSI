use super::{next_deadline, present_target, snap_to_beat};
use std::time::{Duration, Instant};

#[test]
fn alternating_render_times_keep_even_presents_and_frame_starts() {
    let ms = Duration::from_millis;
    let period = ms(16);
    let start = Instant::now();
    let mut boundary = None;
    let mut previous = None;
    for i in 0..12 {
        let frame = start + period * i;
        let submitted = frame + ms(5);
        let ready = frame + if i % 2 == 0 { ms(12) } else { ms(9) };
        let at = present_target(previous, boundary, submitted, period, |timeout| {
            assert_eq!(timeout, ms(10));
            Some(ready)
        });
        if i >= 2 {
            assert_eq!(at, frame + ms(12));
        }
        // The time spent waiting before present comes out of the same period.
        let next = next_deadline(boundary, frame, at + ms(1), period);
        assert_eq!(next, frame + period);
        previous = Some(at);
        boundary = Some((next, period));
    }
}

#[test]
fn an_early_present_can_only_spend_spare_time() {
    let ms = Duration::from_millis;
    let t = Instant::now();
    let p = ms(16);
    let boundary = Some((t + p, p));
    let target = |last, ready| {
        present_target(Some(t + ms(last)), boundary, t + ms(18), p, |_| {
            Some(t + ms(ready))
        })
    };
    assert_eq!(target(9, 19), t + ms(22)); // at most 3 ms, even after a slow frame
    assert_eq!(target(16, 30), t + ms(31)); // leave time for present
    assert_eq!(target(16, 32), t + ms(32)); // no time left
    assert_eq!(target(5, 25), t + ms(25)); // already late
    let ready = t + ms(20);
    let skip = |_| panic!("no GPU wait due");
    assert_eq!(
        present_target(Some(t + ms(6)), boundary, ready, ms(20), skip),
        ready
    );
    assert_eq!(present_target(None, boundary, ready, p, skip), ready);
    assert_eq!(present_target(Some(t + ms(6)), None, ready, p, skip), ready);
    assert_eq!(
        present_target(Some(t), boundary, t + ms(31), p, skip),
        t + ms(31)
    );
    let timeout = present_target(Some(t), Some((t, ms(50))), ready, ms(50), |budget| {
        assert_eq!(budget, ms(16));
        None
    });
    assert_eq!(timeout, ready);
}

/// A deadline goes to the screen's nearest refresh, before or after the last one seen.
#[test]
fn deadlines_keep_to_the_screens_beat() {
    let us = |x: u64| Duration::from_micros(x);
    let at = Instant::now() + us(100_000);
    let beat = us(8_333);
    assert_eq!(snap_to_beat(at + us(16_000), at, beat), at + us(16_666));
    assert_eq!(snap_to_beat(at + us(13_000), at, beat), at + us(16_666));
    assert_eq!(snap_to_beat(at + us(11_000), at, beat), at + us(8_333));
    assert_eq!(snap_to_beat(at - us(9_000), at, beat), at - us(8_333));
    assert_eq!(snap_to_beat(at + us(5), at, Duration::ZERO), at + us(5));
}

/// Frames of uneven length keep to deadlines a period apart; a little late is made up,
/// a long frame starts the count anew; a new limit starts from the frame's start.
#[test]
fn deadlines_keep_one_clock() {
    let ms = |x: u64| Duration::from_millis(x);
    let (t0, p) = (Instant::now(), ms(10));
    let d1 = next_deadline(None, t0, t0 + ms(3), p);
    assert_eq!(d1, t0 + ms(10));
    // a frame of 7 ms or of 2 ms: the next deadline is still 10 ms on
    assert_eq!(next_deadline(Some((d1, p)), d1, d1 + ms(7), p), t0 + ms(20));
    assert_eq!(next_deadline(Some((d1, p)), d1, d1 + ms(2), p), t0 + ms(20));
    // 2 ms late: kept (the next frame makes it up)
    assert_eq!(
        next_deadline(Some((d1, p)), d1, d1 + ms(12), p),
        t0 + ms(20)
    );
    // 5 ms late: a new count from now
    assert_eq!(
        next_deadline(Some((d1, p)), d1, d1 + ms(15), p),
        d1 + ms(15)
    );
    // another limit
    assert_eq!(
        next_deadline(Some((d1, p)), d1, d1 + ms(1), ms(20)),
        d1 + ms(20)
    );
}
