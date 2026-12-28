//! The vehicles of the host's AI traffic for the players who do not have them. What the host's
//! session uses is offered as a player joins (`collect`), but for the files of its OMSI 2 folder,
//! taken to be on every machine: a car somebody had put into that folder themselves drove about
//! unseen by every player without it. So the host notes the vehicle files its traffic is made of
//! (`offer`), and a game that has none by that name asks for it (`AICAR <file>`) and fetches it
//! as it does another player's bus (`vehicles::ai_car`): sealed, for the session's play.
//!
//! Only a vehicle of the host's traffic on this map, in this session, is ever listed, in every paint it has, and never
//! one that is protected or whose author keeps it back (`guard`), and nothing
//! at all unless a server says so (`share_ai_cars = 1`).

use super::*;

/// Whether the vehicles of the AI traffic go to players who do not have them (`share_ai_cars`
/// of a server; a game that hosts a session keeps them).
static SHARE_AI_CARS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn share_ai_cars(on: bool) {
    SHARE_AI_CARS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The list of one vehicle (`FLEETINFO`, `AICAR`), whose files the next `GET`s name, or why not.
pub(super) fn list_vehicle(
    selected: Result<server_fleet::Package, String>,
    active: &mut server_fleet::Package,
    out: &mut impl Write,
) -> std::io::Result<()> {
    let package = match selected {
        Ok(p) => p,
        Err(why) => return writeln!(out, "ERR {why}"),
    };
    let m = identity::VehicleManifest {
        bus: package.0.bus.clone(),
        entries: package.0.entries.clone(),
    };
    *active = package;
    let body = serde_json::to_vec(&m).unwrap_or_default();
    writeln!(out, "OK {}", body.len())?;
    out.write_all(&body)
}

/// The vehicle files of the host's traffic, by name in lower case, and whether each is there
/// only as the player's own bus, given to the AI.
static OFFERED: Mutex<Option<HashMap<String, (PathBuf, bool)>>> = Mutex::new(None);

/// The vehicle file `path` of the host's traffic as the players are told of it, relative to its
/// content root - and one they may ask for from now on. `given`: a player's bus the AI drives.
pub fn told(path: &Path, root: &Path, given: bool) -> String {
    let file = crate::mirror::relative_file(path, root);
    offer(&file, path, given);
    file
}

/// The host's traffic has a vehicle of `file` (relative, as the traffic table names it), read
/// from `path`.
pub(crate) fn offer(file: &str, path: &Path, given: bool) {
    let Some(file) = omsi_net::vehicle_path(file) else {
        return;
    };
    OFFERED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(omsi_cfg::name_key(&file))
        .and_modify(|(_, only)| *only &= given)
        .or_insert_with(|| (path.to_path_buf(), given));
}

/// The host's traffic starts anew (a session, another map): the vehicles of the last one are
/// not asked for any more.
pub fn forget() {
    *OFFERED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Where `file` is read from, if the traffic has it. The player's own bus goes to nobody while
/// they keep it to themselves (`sharing`), whoever drives it.
fn offered(file: &str, sharing: bool) -> Option<PathBuf> {
    OFFERED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(&omsi_cfg::name_key(file))
        .filter(|(_, given)| sharing || !given)
        .map(|(path, _)| path.clone())
}

/// The host's answer to `AICAR <file>`: everything that vehicle needs, in all its paints (each
/// car of a kind has its own). Kept in the room's `cache`.
pub(super) fn package(
    cache: &server_fleet::Cache,
    root: &Path,
    file: &str,
) -> Result<server_fleet::Package, String> {
    if !SHARE_AI_CARS.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("the host does not pass its traffic's vehicles on".into());
    }
    let file = omsi_net::vehicle_path(file).ok_or("invalid vehicle path")?;
    let path = offered(&file, upload::sharing()).ok_or("no such vehicle in the traffic")?;
    // (its own keys: a server's bus may be in its fleet list and in its traffic)
    let key = format!("ai:{}", server_fleet::cache_key(true, &file, ""));
    server_fleet::cached(cache, key, || {
        if refuse_path(&file).is_some() || !server_fleet::trusted_source(root, &path) {
            return Err("refused vehicle path".into());
        }
        let ty = omsi_sim::VehicleType::load(root, &path).map_err(|e| format!("{file}: {e}"))?;
        let (m, sources) = server_fleet::model_manifest(root, &file, &ty)?;
        let list = Manifest {
            map: String::new(),
            bus: m.bus,
            entries: m.entries,
        };
        fleet_not_kept_back(&file, (list, sources))
    })
}

/// The offers are the whole program's: one test of them at a time.
#[cfg(test)]
pub(crate) static OFFERS_IN_TEST: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_the_player_keeps_to_themselves_is_not_offered_when_the_ai_drives_it() {
        let _one = OFFERS_IN_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (file, path) = ("Vehicles/Given_Test/my.bus", Path::new("/x/my.bus"));
        offer(file, path, true);
        assert_eq!(offered(file, false), None);
        assert_eq!(
            offered("vehicles/given_test/MY.bus", true).as_deref(),
            Some(path)
        );
        // (the map's traffic has that bus too: nothing of the player's own)
        offer(file, path, false);
        offer(file, path, true);
        assert_eq!(offered(file, false).as_deref(), Some(path));
        // (nothing outside the content folders has a name)
        offer("/etc/passwd.bus", path, false);
        assert_eq!(offered("/etc/passwd.bus", true), None);
        // (another session, or another map: the last one's vehicles are asked for no more)
        forget();
        assert_eq!(offered(file, true), None);
    }
}
