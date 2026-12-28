//! The host's AI vehicles this machine does not have, fetched from it one after the other in the
//! background (`mods::ai_cars` is the host's side). Until one is here, or when it is not to be
//! had, the caller draws a box in its place.

use super::*;

/// A vehicle of the traffic whose missing files take more than this is not fetched.
const MAX_AI_CAR: u64 = 400 << 20;
/// All of a session's together, at most.
const MAX_AI_CARS: u64 = 4 << 30;
/// Different vehicles asked for in one session, at most.
const MAX_ASKED: usize = 256;

enum State {
    Asking,
    Here(PathBuf),
    /// Why, since when, and how many times running.
    Failed(Failure, std::time::Instant, u32),
}

/// What became of the vehicles asked for, by name in lower case, in the session they are of.
#[derive(Default)]
struct Asked {
    session: u64,
    cars: HashMap<String, State>,
    bytes: u64,
}

static ASKED: std::sync::LazyLock<Mutex<Asked>> = std::sync::LazyLock::new(Default::default);
/// One is fetched at a time: the players' own buses go before the traffic.
static ONE: Mutex<()> = Mutex::new(());

fn asked() -> std::sync::MutexGuard<'static, Asked> {
    ASKED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The host's AI vehicle `file`, which this machine does not have: where it is read from once
/// it was fetched. The first call asks the host for it, and a later one again when that failed
/// for a reason that may pass; ask as often as wanted.
pub fn ai_car(file: &str) -> Option<PathBuf> {
    let file = omsi_net::vehicle_path(file)?;
    let (host, session) = crate::mods::upload::host()?;
    let key = omsi_cfg::name_key(&file);
    let mut a = asked();
    if a.session != session {
        *a = Asked {
            session,
            ..Default::default()
        };
    }
    let fails = match a.cars.get(&key) {
        Some(State::Here(p)) => return Some(p.clone()),
        Some(State::Asking) => return None,
        Some(State::Failed(why, at, fails)) if !again(why, at.elapsed(), *fails) => return None,
        Some(State::Failed(_, _, fails)) => *fails,
        None if a.cars.len() >= MAX_ASKED => return None,
        None => 0,
    };
    a.cars.insert(key.clone(), State::Asking);
    drop(a);
    let name = key.clone();
    let spawned = std::thread::Builder::new()
        .name("ai-car".into())
        .spawn(move || {
            let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            // (another session began while this one waited for its turn)
            if asked().session != session {
                return;
            }
            let got = viewer().fetch_ai_car(host, session, &file);
            drop(one);
            let state = match got {
                Ok((path, bytes)) => {
                    log::info!(
                        "LAN: the host's vehicle {file} is here ({:.1} MB fetched)",
                        bytes as f64 / 1e6
                    );
                    asked_in(session, |a| a.bytes += bytes);
                    State::Here(path)
                }
                Err(why) => {
                    log::info!("LAN: the host's vehicle {file} is not to be had from it: {why}");
                    State::Failed(why, std::time::Instant::now(), fails + 1)
                }
            };
            asked_in(session, |a| {
                a.cars.insert(name, state);
            });
        });
    if spawned.is_err() {
        let failed = State::Failed("no thread".into(), std::time::Instant::now(), fails + 1);
        asked_in(session, |a| {
            a.cars.insert(key, failed);
        });
    }
    None
}

/// `with` this session's vehicles, if it is still the one.
fn asked_in(session: u64, with: impl FnOnce(&mut Asked)) {
    let mut a = asked();
    if a.session == session {
        with(&mut a);
    }
}

/// Ask again for a vehicle that failed? A host out of reach or busy, yes, for as long as it
/// takes; one that said no, or is too old to know the question, is asked no more.
fn again(why: &Failure, since: std::time::Duration, fails: u32) -> bool {
    let said_no = matches!(why, Failure::HostSays(_)) && !why.unreached();
    !said_no && may_retry(why, since, fails)
}

impl Viewer {
    /// Vehicle `file` from the host, kept and mounted: where it is read from, and the bytes it
    /// took.
    fn fetch_ai_car(
        &self,
        host: std::net::SocketAddr,
        session: u64,
        file: &str,
    ) -> Result<(PathBuf, u64), Failure> {
        if !is_open() && !open() {
            return Err("no store".into());
        }
        let left = MAX_AI_CARS.saturating_sub(asked().bytes);
        // (the host may have to read all of it first, and somebody else's before it)
        let on = failure::connect(host, session, std::time::Duration::from_secs(120))?;
        let request = format!("AICAR {}", crate::mods::server_fleet::hex_text(file));
        let (fp, bytes) = self.fetch_listed(
            on,
            &request,
            file,
            MAX_AI_CAR.min(left),
            |_| Ok(()),
            |_, _| {},
        )?;
        let path = bus_file(&fp).ok_or("fetched, but not to be mounted")?;
        Ok((path, bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::ai_cars;
    use crate::mods::failure::says;
    use std::sync::Arc;

    fn write(root: &Path, files: &[(&str, &str)]) {
        for (rel, text) in files {
            let p = rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
    }

    /// The whole way: a car in the host's own OMSI 2 folder, which the joining player lacks, is
    /// asked for, fetched, mounted and loads; one the traffic does not have, or whose author
    /// keeps it back, is not given.
    #[test]
    fn a_car_only_the_host_has_is_fetched_and_loads() {
        let _turn = crate::mods::vehicles::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("openomsi-aicar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        crate::mods::vehicles::open_for_test(&root.join("store"));
        // (new files each time: what an earlier run left in the game's store is not fetched)
        let new = omsi_net::hostkey::HostKey::generate().unwrap().session();
        let car = format!("[friendlyname]\nMaker\nCar\n{new}\n\n[model]\nmodel\\model.cfg\n");
        let car = car.as_str();
        write(
            &root,
            &[
                ("Vehicles/Only_Host/car.bus", car),
                ("Vehicles/Only_Host/model/model.cfg", "[LOD]\n0\n"),
                ("Vehicles/Marked/car.bus", car),
                ("Vehicles/Marked/model/model.cfg", "[LOD]\n0\n"),
                ("Vehicles/Marked/noshare.txt", ""),
                ("Vehicles/Private/car.bus", car),
                ("Vehicles/Private/model/model.cfg", "[LOD]\n0\n"),
            ],
        );
        let file = |name: &str| {
            (
                format!("Vehicles/{name}/car.bus"),
                root.join("Vehicles").join(name).join("car.bus"),
            )
        };
        let offers = &ai_cars::OFFERS_IN_TEST;
        let _one = offers.lock().unwrap_or_else(|e| e.into_inner());
        for name in ["Only_Host", "Marked"] {
            let (rel, path) = file(name);
            ai_cars::offer(&rel, &path, false);
        }
        let key = Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
        let session = key.session();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let host = listener.local_addr().unwrap();
        let source = crate::mods::ModSource {
            root: root.clone(),
            ..Default::default()
        };
        let server = crate::mods::server::serve(listener, key, &source).unwrap();
        let v = Viewer::default();
        let get = |rel: &str| v.fetch_ai_car(host, session, rel);
        // (off until the server says so)
        let no = get("Vehicles/Only_Host/car.bus").unwrap_err();
        assert!(matches!(no, Failure::HostSays(_)), "{no}");
        ai_cars::share_ai_cars(true);
        let (path, bytes) = get("vehicles\\only_host\\CAR.bus").expect("the host gives it");
        assert!(bytes > 0 && !path.starts_with(&root), "{}", path.display());
        let ty = omsi_sim::VehicleType::load_ai(&root, &path).expect("it loads from its mount");
        assert_eq!(ty.def.path, path);
        // (once more: everything of it is here)
        assert_eq!(get("Vehicles/Only_Host/car.bus").unwrap().1, 0);
        for rel in [
            "Vehicles/Private/car.bus",
            "Vehicles/Marked/car.bus",
            "Vehicles/../car.bus",
        ] {
            let why = get(rel).expect_err(rel);
            assert!(
                !again(&why, std::time::Duration::from_secs(3600), 1),
                "{rel}: {why}"
            );
        }
        drop(server);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_host_out_of_reach_is_asked_again_and_one_that_says_no_is_not() {
        let long = std::time::Duration::from_secs(3600);
        let says = |w: &str| Failure::HostSays(w.into());
        assert!(again(&Failure::Unreachable("x".into()), long, 50));
        assert!(again(&says(says::BUSY), long, 50));
        assert!(!again(&says(says::BUSY), std::time::Duration::ZERO, 1));
        assert!(!again(&says(says::WHAT), long, 1), "an older host");
        assert!(!again(&says("no such vehicle in the traffic"), long, 1));
        assert!(again(&Failure::Other("bad list".into()), long, 1));
        assert!(!again(&Failure::Other("bad list".into()), long, GIVE_UP));
    }
}
