use serde_json::json;

use super::history::Weather;
use super::{Apply, Limit, Situation, Step, Tuner, Why, effective_mode, num, step, text};

const HIGH_RES: u64 = 3_500_000;
const HOPELESS: f32 = 0.5;

/// The settings that cost most in that situation.
fn tied(key: &str, at: &Situation) -> bool {
    let wet = matches!(at.weather, Weather::Rain | Weather::Snow);
    match key {
        "rain_quality" => wet,
        "puddles" => at.weather == Weather::Rain,
        "volumetric_fog" => at.night || at.weather != Weather::Clear,
        "light_glow" | "light_shadows" | "street_light" => at.night,
        "cloud_shadows" | "cloud_quality" => !at.night,
        _ => false,
    }
}

/// The light a picture should keep: off only where nothing else gets near the target.
fn below_floor(st: &Step) -> bool {
    (matches!(st.key, "ssao" | "shadows") && st.to == json!(false))
        || (st.key == "render_scale" && st.to == json!("0.67"))
}

fn core_light(st: &Step) -> bool {
    matches!(st.key, "ssao" | "shadows" | "street_light")
        || (st.key == "light_shadows" && st.to == json!("off"))
        || (st.key == "shadow_size" && st.to == json!(1024))
}

impl Tuner {
    fn hopeless(&self) -> bool {
        self.first
            .is_some_and(|r| r.fps < HOPELESS * self.target as f32)
    }

    /// A step kept without a measure: for a slow situation other than this one, or one that
    /// failed on this PC (the renderer already draws without it).
    pub(super) fn unmeasured(&self, why: &Option<Why>) -> bool {
        match why {
            Some(Why::Slow { at, .. }) => self
                .now
                .is_some_and(|n| n.weather != at.weather || n.night != at.night),
            Some(Why::MsaaFailed(_)) => true,
            _ => false,
        }
    }

    fn fixes_incident(&self, st: &Step) -> Option<Why> {
        if let Some(n) = self.insight.msaa_failed
            && st.key == "msaa"
            && num(&self.settings, "msaa", 4.0) as u32 >= n
            && st.to.as_u64().is_some_and(|m| (m as u32) < n)
        {
            return Some(Why::MsaaFailed(n));
        }
        (self.insight.unstable && st.key == "ray_tracing").then_some(Why::Unstable)
    }

    fn slow_for(&self, st: &Step) -> Option<Why> {
        if core_light(st) {
            return None;
        }
        self.insight
            .slow
            .iter()
            .find(|(at, _)| tied(st.key, at))
            .map(|&(at, fps)| Why::Slow { at, fps })
    }

    /// The candidates in the order they are tried: what failed here, what the slow situations
    /// cost, fewer pixels before less light; the floor left out unless the PC is far off.
    pub(super) fn plan(&self, mut steps: Vec<Step>, limit: Limit) -> Vec<(Step, Option<Why>)> {
        let rain_slow = self
            .insight
            .slow
            .iter()
            .any(|(at, _)| at.weather == Weather::Rain);
        if rain_slow
            && effective_mode(&self.settings) != "vanilla"
            && text(&self.settings, "puddles", "high") == "high"
        {
            steps.push(step("puddles", json!("low"), Apply::Now));
        }
        let hopeless = self.hopeless();
        let big =
            self.insight.pixels >= HIGH_RES && self.insight.limit.unwrap_or(limit) == Limit::Gpu;
        let mut ranked: Vec<(u8, Step, Option<Why>)> = steps
            .into_iter()
            .filter(|st| hopeless || !below_floor(st))
            .filter(|st| !self.raises_failed_msaa(st))
            .map(|st| {
                if let Some(why) = self.fixes_incident(&st) {
                    return (0, st, Some(why));
                }
                if let Some(why) = self.slow_for(&st) {
                    return (1, st, Some(why));
                }
                let rank = if big && st.key == "render_scale" {
                    2
                } else if core_light(&st) {
                    4
                } else {
                    3
                };
                (rank, st, None)
            })
            .collect();
        ranked.sort_by_key(|r| r.0);
        ranked.into_iter().map(|(_, st, why)| (st, why)).collect()
    }

    fn raises_failed_msaa(&self, st: &Step) -> bool {
        st.key == "msaa"
            && self
                .insight
                .msaa_failed
                .is_some_and(|n| st.to.as_u64().is_some_and(|m| m as u32 >= n))
    }

    /// Heavier steps, without an MSAA level that failed here (nothing is raised at all while
    /// a situation was slow, see `decide`).
    pub(super) fn raisable(&self, steps: Vec<Step>) -> Vec<(Step, Option<Why>)> {
        steps
            .into_iter()
            .filter(|st| !self.raises_failed_msaa(st))
            .map(|st| (st, None))
            .collect()
    }
}
