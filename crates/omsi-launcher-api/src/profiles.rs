//! The drivers: their personnel files, and who drives the next duty.

use super::*;

pub(super) const COMMANDS: [&str; 7] = [
    "profiles",
    "profile",
    "profile_create",
    "profile_delete",
    "profile_select",
    "driver_details",
    "driver_details_save",
];

pub(super) fn answer(cmd: &str, args: &Value) -> Answer {
    if cmd == "profiles" {
        return profiles();
    }
    let name = arg::<String>(args, "name")?;
    match cmd {
        "profile" => profile(name),
        "profile_create" => profile_create(name, arg::<String>(args, "sex")?),
        "profile_delete" => profile_delete(name),
        "profile_select" => profile_select(name),
        "driver_details" => to_json(core::driver_details(&name).map_err(err)?),
        _ => to_json(
            core::save_driver_details(
                &name,
                &arg::<String>(args, "sex")?,
                &arg::<String>(args, "birth")?,
            )
            .map_err(err)?,
        ),
    }
}

fn profiles() -> Answer {
    to_json(core::list_profiles().map_err(err)?)
}

fn profile(name: String) -> Answer {
    to_json(core::get_profile(&name).map_err(err)?)
}

fn profile_create(name: String, sex: String) -> Answer {
    let _one = CONFIG_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    to_json(core::create_profile(&name, &sex).map_err(err)?)
}

fn profile_delete(name: String) -> Answer {
    core::delete_profile(&name).map_err(err)?;
    Ok(json!(true))
}

/// The driver the next duty is driven by.
fn profile_select(name: String) -> Answer {
    let _one = CONFIG_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = core::load_config();
    c.profile = name;
    core::save_config(&c).map_err(err)?;
    to_json(c)
}
