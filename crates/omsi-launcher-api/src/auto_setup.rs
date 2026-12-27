use crate::{Answer, Platform, SETTINGS_WRITE, arg, cannot_start, err, game_command, last_json};
use omsi_launcher_lib as core;
use omsi_launcher_lib::auto_setup::{self as setup, Look, Wishes};
use serde_json::{Value, json};
use std::time::Duration;

pub(super) fn answer(what: &str, args: &Value, p: &dyn Platform) -> Answer {
    match what {
        "status" => Ok(setup::status()),
        "probe" => probe(
            p,
            arg::<Option<Value>>(args, "screen")?.unwrap_or(Value::Null),
        ),
        "plans" => plans(arg(args, "wishes")?),
        "apply" => apply(arg(args, "wishes")?),
        "undo" => undo(),
        other => Err(format!("unknown command auto_setup_{other}")),
    }
}

/// Measures this computer: in the game program, whose graphics driver may hang or crash
/// without taking the launcher along, or in this process where there is no such program.
fn probe(p: &dyn Platform, screen: Value) -> Answer {
    let mut found = match p.probe() {
        Some(found) => found?,
        None => probe_in_game_program()?,
    };
    if found.get("screen").is_none_or(Value::is_null) {
        found["screen"] = screen;
    }
    setup::save_computer(&found).map_err(err)?;
    Ok(setup::status())
}

const PROBE_MOST: Duration = Duration::from_secs(30);

fn probe_in_game_program() -> Answer {
    use std::process::Stdio;
    let mut cmd = game_command("--probe")?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| cannot_start(&cmd, &e))?;
    let end = std::time::Instant::now() + PROBE_MOST;
    while child.try_wait().map_err(err)?.is_none() {
        if std::time::Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The computer could not be measured.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().map_err(err)?;
    last_json(&out.stdout).ok_or_else(|| "The computer could not be measured.".into())
}

/// What each look would give on this computer, for the page to show beside the choices.
fn plans(wishes: Wishes) -> Answer {
    let computer = setup::computer().unwrap_or_default();
    let settings = core::get_settings().map_err(err)?;
    let plan = |look| {
        let wishes = Wishes {
            look,
            ..wishes.clone()
        };
        setup::plan(&computer, &wishes, &settings)
    };
    Ok(json!({
        "beautiful": plan(Look::Beautiful),
        "balanced": plan(Look::Balanced),
        "smooth": plan(Look::Smooth),
    }))
}

fn apply(wishes: Wishes) -> Answer {
    let _one = SETTINGS_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    setup::apply(&wishes).map_err(err)
}

fn undo() -> Answer {
    let _one = SETTINGS_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    setup::undo().map_err(err)
}
