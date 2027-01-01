//! `openomsi-server`: the dedicated server, a program of its own. No renderer, scene, wgpu
//! or audio. It simulates the world (traffic, timetable, people) by default;
//! `--free-roam` runs a restricted LAN relay with no world, for testing.
//! (`--experimental-simulation` and `--experimental-free-roam` are still read.)
use anyhow::{Context, Result, bail};
use omsi_server::{runtime, startup};
use std::io::Write;
use std::path::PathBuf;

#[global_allocator]
static ALLOCATOR: omsi_heap::Counted<std::alloc::System> = omsi_heap::Counted(std::alloc::System);

struct ConsoleLogger;
static LOGGER: ConsoleLogger = ConsoleLogger;

impl log::Log for ConsoleLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Info
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            // (the players' internet addresses cut to their network, as in the game's log)
            omsi_lan::logmask::with_record(record, |r| {
                // (a launcher that is gone reads no more: `eprintln` would end the server here,
                // before it said goodbye to the players)
                let line = omsi_server::log_line(r.level(), r.args());
                let _ = writeln!(std::io::stderr(), "{line}");
            });
        }
    }
    fn flush(&self) {}
}

fn main() -> Result<()> {
    // Dedicated hosts have no game window to print the normal log to.
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        omsi_heap::pause();
        default_hook(info);
    }));
    let mut args = std::env::args().skip(1);
    let build = omsi_server::VERSION;
    if let Some(flag) = args.next() {
        if flag == "--version" && args.next().is_none() {
            println!("{build}");
            return Ok(());
        }
        if flag == "--self-test" && args.next().is_none() {
            let exe = std::env::current_exe().context("locating headless executable")?;
            anyhow::ensure!(exe.is_file(), "headless executable is not readable");
            println!("headless {build}: self-test passed");
            return Ok(());
        }
        args = std::env::args().skip(1);
    }
    let Some(root) = args.next() else {
        bail!(
            "Usage: openomsi-server <OMSI2-root> <server.cfg> [--server-map MAP] [--free-roam] [--ticks N]\n(a missing server.cfg is written with its defaults)"
        );
    };
    let config = args.next().context("missing server.cfg path")?;
    let mut free_roam = false;
    let mut simulation_asked = false;
    let mut max_ticks = None;
    let mut map = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--free-roam" | "--experimental-free-roam" if !free_roam => free_roam = true,
            "--experimental-simulation" if !simulation_asked => simulation_asked = true,
            "--server-map" if map.is_none() => {
                map = Some(args.next().context("--server-map requires a map")?);
            }
            "--ticks" if max_ticks.is_none() => {
                let ticks: u64 = args
                    .next()
                    .context("--ticks requires a positive integer")?
                    .parse()?;
                anyhow::ensure!((1..=60_000).contains(&ticks), "--ticks must be 1..=60000");
                max_ticks = Some(ticks);
            }
            _ => bail!("unsupported or repeated option {flag}"),
        }
    }
    if free_roam && simulation_asked {
        bail!("--free-roam and --experimental-simulation exclude each other");
    }
    let simulation = !free_roam;
    let root = PathBuf::from(root);
    // openOMSI plays on the original game's content, as the game itself does: no server on
    // anything but a complete installation of OMSI 2 (every player needs the same base)
    let missing = omsi_cfg::missing_original_essentials(&root);
    if !missing.is_empty() {
        bail!(
            "The original OMSI 2 was not found in {}.\nopenomsi-server needs a complete installation of the original game (any version): the folder with Omsi.exe, maps and Vehicles in it.\nMissing: {}",
            root.display(),
            missing.join(", ")
        );
    }
    // (as the game does: other traffic and passengers at each start, OMSI_SEED=n repeats one)
    let seed = omsi_cfg::flags::OMSI_SEED
        .var()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or_else(|| {
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64);
            (t ^ (u64::from(std::process::id()) << 32)) % 1_000_000_000
        });
    omsi_script::set_session_seed(seed);
    log::info!("random seed {seed} (OMSI_SEED={seed} repeats it)");
    let config = PathBuf::from(config);
    if let Some(dir) = config.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    // The graphical server registers its installed content roots before it
    // loads global.cfg. Without this, maps with no [entrypoints] list cannot
    // discover entrypoint .sco definitions via find_in_roots(), and other
    // scenery/vehicle references may be missed by the CPU map index.
    // Match the legacy graphical server's content search order:
    // user content, mounted content archives, then the OMSI installation.
    // The map and its .sco entrypoint objects may live in an overlay.
    if let Some(content) = omsi_cfg::content_dir() {
        match omsi_cfg::ensure_content_layout(&content) {
            Ok(()) => {
                for r in omsi_cfg::mount_mod_dirs(&content) {
                    log::info!("mod folder: {}", r.display());
                }
                omsi_cfg::add_content_root(content.clone());
            }
            Err(error) => log::warn!("content folder {}: {error}", content.display()),
        }
    }
    omsi_cfg::vfs::mount_env_zips();
    if let Some(content) = omsi_cfg::content_dir() {
        omsi_cfg::vfs::mount_dir_zips(&content.join("Archives"));
    }
    omsi_cfg::add_content_root(root.clone());
    // Validate operator restrictions before initializing any administration,
    // global upload policy, gateway or console reader.
    let (parsed, _) =
        omsi_server::mod_policy::load(&config, omsi_server::population::MAX_EXPERIMENTAL_TRAFFIC)?;
    if simulation {
        runtime::allow_simulated_roam(&parsed)?;
    } else {
        runtime::allow_free_roam(&parsed)?;
    }
    let plan = startup::prepare(
        &config,
        &root,
        map,
        omsi_server::population::MAX_EXPERIMENTAL_TRAFFIC,
        omsi_server::VERSION,
        &|root, map| omsi_map::airports::nearest_airport(&root.to_string_lossy(), map),
    )?;
    if simulation {
        runtime::simulated_roam(&root, &plan, max_ticks)?;
    } else {
        runtime::free_roam(&root, &plan, max_ticks)?;
    }
    if omsi_server::console::new_start_requested() {
        std::process::exit(omsi_server::RESTART_EXIT);
    }
    Ok(())
}
