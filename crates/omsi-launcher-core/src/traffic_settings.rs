use serde_json::{Value, json};

pub(crate) fn defaults(v: &mut Value) {
    // an early timetable bus waits only at the stops the timetable times (off: at every
    // stop, as in OMSI; #1773)
    v["ai_wait_timed_stops_only"] = json!(false);
    // nor at those: an early bus waits only at its layover and its last stop (#4557)
    v["ai_never_wait_early"] = json!(false);
    v["ai_queue_styles"] = json!(false); // drivers' own patience at a full stop (#4680)
    v["ai_double_parking"] = json!(0.0); // cars stopping with their hazards on (#2372)
    v["ai_recklessness"] = json!(0.0); // optional AI driver violations (#3722)
}
