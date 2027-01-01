//! A run's frame times summed up: their rate, percentiles, slow frames and how even they
//! were (OMSI_PROFILE's exit summary and the benchmark recording's lines).

use serde_json::{Value, json};

/// The frame times kept at most (about two hours at 144 fps).
pub const MAX_FRAMES: usize = 1 << 20;

/// Nearest rank: the smallest value that `p` of them do not exceed.
pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((p * sorted.len() as f64).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1)]
}

/// How even the frames were, in the order they came: the mean change from one frame to the
/// next, the spread, the frames over twice the median, and the lowest and the highest frame
/// count of the whole seconds (what the fps counter shows, one window after the other: a
/// counter that jumps between 60 and 150 while nothing moves is uneven frames, which the
/// average and even the percentiles hide).
fn evenness(ms: &[f64], median: f64) -> Value {
    if ms.is_empty() {
        return json!({ "jitter_ms": 0.0, "stdev_ms": 0.0, "frames_over_2x_median": 0, "slowest_second_fps": 0, "fastest_second_fps": 0 });
    }
    let n = ms.len() as f64;
    let jitter = ms.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (n - 1.0).max(1.0);
    let mean = ms.iter().sum::<f64>() / n;
    let stdev = (ms.iter().map(|t| (t - mean).powi(2)).sum::<f64>() / n).sqrt();
    let spikes = ms.iter().filter(|&&t| t > 2.0 * median).count();
    // (whole seconds only: the last, partial one would read low; a hair under 1000 ms counts,
    // f32 frame times of 10 ms summed a hundred times are not quite 1000)
    let (mut seconds, mut acc, mut count) = (Vec::new(), 0.0, 0u32);
    for &t in ms {
        acc += t;
        count += 1;
        if acc >= 1000.0 - 1e-3 {
            seconds.push(count);
            acc = 0.0;
            count = 0;
        }
    }
    json!({
        "jitter_ms": jitter, "stdev_ms": stdev, "frames_over_2x_median": spikes,
        "slowest_second_fps": seconds.iter().min().copied().unwrap_or(0),
        "fastest_second_fps": seconds.iter().max().copied().unwrap_or(0),
    })
}

/// The frames after the warm-up: their number, time, rate, percentiles, slow frames and how
/// even they were.
pub fn frame_summary(frame_times: &[f32]) -> Value {
    let in_order: Vec<f64> = frame_times.iter().map(|&t| t as f64 * 1000.0).collect();
    let mut ms = in_order.clone();
    ms.sort_by(f64::total_cmp);
    let seconds = ms.iter().sum::<f64>() / 1000.0;
    let over = |limit: f64| ms.iter().filter(|&&t| t > limit).count();
    json!({
        "frames": ms.len(), "measured_seconds": seconds,
        "average_fps": if seconds > 0.0 { ms.len() as f64 / seconds } else { 0.0 },
        "p50_ms": percentile(&ms, 0.5), "p95_ms": percentile(&ms, 0.95), "p99_ms": percentile(&ms, 0.99),
        "p99_9_ms": percentile(&ms, 0.999),
        "worst_frame_ms": ms.last().copied().unwrap_or(0.0),
        "frames_over_16_7_ms": over(16.7), "frames_over_33_3_ms": over(33.3),
        "frames_over_50_ms": over(50.0), "frames_over_100_ms": over(100.0),
        "frames_over_250_ms": over(250.0),
        "frame_limit_reached": frame_times.len() >= MAX_FRAMES,
        "evenness": evenness(&in_order, percentile(&ms, 0.5)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_percentiles_and_slow_frames() {
        let s = frame_summary(&[0.010, 0.020, 0.040, 0.060, 0.120]);
        let ms = |k: &str| s[k].as_f64().unwrap();
        assert!((ms("p50_ms") - 40.0).abs() < 1e-3);
        assert!((ms("p95_ms") - 120.0).abs() < 1e-3 && (ms("p99_ms") - 120.0).abs() < 1e-3);
        assert_eq!(
            [
                "frames_over_16_7_ms",
                "frames_over_33_3_ms",
                "frames_over_50_ms",
                "frames_over_100_ms"
            ]
            .map(|k| s[k].as_u64().unwrap()),
            [4, 3, 2, 1]
        );
        // (the frame rate is the frames over their time, not an average of rates)
        assert!((ms("average_fps") - 20.0).abs() < 1e-3);
        assert_eq!(frame_summary(&[])["average_fps"], 0.0);
    }

    #[test]
    fn one_freeze_in_a_thousand_frames_shows_beyond_p99() {
        let mut times = vec![0.010; 998];
        times.extend([0.300, 0.400]);
        let s = frame_summary(&times);
        let ms = |k: &str| s[k].as_f64().unwrap();
        assert!((ms("p99_ms") - 10.0).abs() < 1e-3);
        assert!((ms("p99_9_ms") - 300.0).abs() < 1e-3);
        assert_eq!(s["frames_over_250_ms"], 2);
    }

    #[test]
    fn evenness_tells_a_sawtooth_from_an_even_frame() {
        // (the same average, 10 ms: one even, one a heavy frame every fifth)
        let even = frame_summary(&[0.010; 500]);
        let saw: Vec<f32> = (0..500)
            .map(|i| if i % 5 == 0 { 0.030 } else { 0.005 })
            .collect();
        let saw = frame_summary(&saw);
        let e = |s: &Value, k: &str| s["evenness"][k].as_f64().unwrap();
        assert!(e(&even, "jitter_ms") < 1e-6 && e(&even, "stdev_ms") < 1e-6);
        assert_eq!(e(&even, "frames_over_2x_median"), 0.0);
        assert!(
            (e(&saw, "jitter_ms") - 10.0).abs() < 0.1,
            "{}",
            e(&saw, "jitter_ms")
        );
        assert_eq!(e(&saw, "frames_over_2x_median"), 100.0);
        assert_eq!(
            (
                e(&even, "slowest_second_fps"),
                e(&even, "fastest_second_fps")
            ),
            (100.0, 100.0)
        );
    }
}
