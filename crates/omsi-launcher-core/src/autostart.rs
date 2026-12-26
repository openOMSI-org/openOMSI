//! `OMSI_AUTOSTART`: a phone starts a duty by itself, once, without a person at the launcher
//! (scripts/bench-mobile.sh).

use crate::{Duty, IN_PROCESS_GAMES, duty_args, log_to_file};
use anyhow::Result;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

/// The game's command line for the duty, the first time it is asked for.
pub(crate) fn take() -> Option<Vec<String>> {
    static TAKEN: AtomicBool = AtomicBool::new(false);
    let json = omsi_cfg::flags::OMSI_AUTOSTART.var()?;
    if !IN_PROCESS_GAMES || TAKEN.swap(true, Ordering::Relaxed) {
        return None;
    }
    match args(json) {
        Ok(args) => {
            log_to_file(&format!("OMSI_AUTOSTART: {}", args.join(" ")));
            Some(args)
        }
        Err(e) => {
            log_to_file(&format!("OMSI_AUTOSTART: {e:#}"));
            None
        }
    }
}

fn args(json: &str) -> Result<Vec<String>> {
    let (duty, extra) = duty(json)?;
    let mut args = duty_args(&duty)?;
    args.extend(extra);
    Ok(args)
}

/// A duty as the launcher sends it, plus `"args"`: more of the game's command line
/// (`["--exit-after", "135"]`).
fn duty(json: &str) -> Result<(Duty, Vec<String>)> {
    let mut v: Value = serde_json::from_str(json)?;
    let extra = match v.as_object_mut().and_then(|o| o.remove("args")) {
        Some(a) => serde_json::from_value(a)?,
        None => Vec::new(),
    };
    Ok((serde_json::from_value(v)?, extra))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_duty_and_its_extra_arguments_come_apart() {
        let (d, extra) = super::duty(
            r#"{"map":"maps/Berlin-Spandau/global.cfg","bus":"Vehicles/MAN_NL_NG/MAN_EN92_main.bus","time":"08:00","traffic":30,"args":["--exit-after","135"]}"#,
        )
        .unwrap();
        assert_eq!(
            (d.map.as_str(), d.time.as_str(), d.traffic),
            ("maps/Berlin-Spandau/global.cfg", "08:00", Some(30))
        );
        assert_eq!(extra, ["--exit-after", "135"]);
        assert!(
            super::duty(r#"{"map":"m","bus":"b","time":"08:00"}"#)
                .unwrap()
                .1
                .is_empty()
        );
        assert!(super::duty(r#"{"map":"m"}"#).is_err());
    }
}
