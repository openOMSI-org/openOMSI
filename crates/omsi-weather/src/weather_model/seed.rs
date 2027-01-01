pub fn parse_seed(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("default") || s.eq_ignore_ascii_case("auto") {
        return Some(0);
    }
    if s.eq_ignore_ascii_case("random") {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        let mixed = nanos ^ (nanos >> 32) ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9);
        let seed = (mixed as u32) ^ 0xA5A5_5A5A;
        return Some(if seed == 0 { 1 } else { seed });
    }
    s.parse::<u32>().ok()
}

pub(super) fn model_year_seed(year: i32, seed_offset: u32) -> u32 {
    let base = (year.rem_euclid(100_000) as u32).wrapping_mul(2_654_435_761);
    if seed_offset == 0 {
        base
    } else {
        base ^ seed_offset
            .wrapping_mul(0x9E37_79B9)
            .wrapping_add(0x85EB_CA6B)
    }
}

pub(super) fn elapsed_seconds(from_year: i32, from: (i32, f64), to: &omsi_sim::SimClock) -> f64 {
    let day_diff = if to.year == from_year {
        (to.day_of_year - from.0) as f64
    } else if to.year.checked_sub(from_year) == Some(1) {
        (omsi_sim::clock::days_in_year(from_year) - from.0 + to.day_of_year) as f64
    } else if from_year.checked_sub(to.year) == Some(1) {
        -(omsi_sim::clock::days_in_year(to.year) - to.day_of_year + from.0) as f64
    } else {
        return f64::INFINITY;
    };
    day_diff * 86_400.0 + (to.time - from.1)
}
