//! `omsi-steam`: the Steam download from a terminal, before the launcher has its page.
//!
//! ```text
//! omsi-steam login                    sign in with a QR code (the Steam app scans it)
//! omsi-steam list                     OMSI 2 and its DLC on the account
//! omsi-steam download --out <dir>     download what the account owns into <dir>
//! omsi-steam logout                   forget the sign-in
//! ```

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use omsi_steam::{Depot, LoginEvent, OMSI2_APP, Progress, Session, auth};
use qrcodegen::{QrCode, QrCodeEcc};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(about = "OMSI 2 from your own Steam account")]
struct Cli {
    /// Where the sign-in is kept (default ~/.openomsi/steam.json).
    #[arg(long, global = true)]
    account: Option<PathBuf>,
    /// Log on anonymously instead (free depots only; for testing).
    #[arg(long, global = true)]
    anonymous: bool,
    /// The app (default OMSI 2).
    #[arg(long, global = true, default_value_t = OMSI2_APP)]
    app: u32,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Sign in with a QR code.
    Login {
        /// Also write the QR code as an SVG picture here.
        #[arg(long)]
        svg: Option<PathBuf>,
    },
    /// Forget the sign-in.
    Logout,
    /// List the app's depots and DLC, and which the account owns.
    List,
    /// Download the owned depots.
    Download {
        #[arg(long)]
        out: PathBuf,
        /// Only these depots (default: every owned one).
        #[arg(long)]
        depot: Vec<u32>,
        /// The language depots to take (english, german, french, polish, hungarian).
        #[arg(long, default_value = "english")]
        language: String,
        /// Chunks fetched at a time.
        #[arg(long, default_value_t = 8)]
        threads: usize,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let path = cli
        .account
        .clone()
        .unwrap_or_else(auth::default_account_path);
    match &cli.cmd {
        Cmd::Login { svg } => login(&path, svg.as_deref()),
        Cmd::Logout => {
            match std::fs::remove_file(&path) {
                Ok(()) => println!("Signed out ({} removed).", path.display()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => println!("Not signed in."),
                Err(e) => return Err(e.into()),
            }
            Ok(())
        }
        Cmd::List => {
            let mut s = session(&cli, &path)?;
            let depots = s.depots(cli.app)?;
            print_depots(&depots);
            Ok(())
        }
        Cmd::Download {
            out,
            depot,
            language,
            threads,
        } => {
            let mut s = session(&cli, &path)?;
            let all = s.depots(cli.app)?;
            let chosen: Vec<Depot> = if depot.is_empty() {
                omsi_steam::default_selection(&all, language)
            } else {
                all.into_iter()
                    .filter(|d| d.owned && depot.contains(&d.depot_id))
                    .collect()
            };
            if chosen.is_empty() {
                bail!("the account owns none of the depots asked for (see `omsi-steam list`)");
            }
            println!(
                "Getting the keys and the file lists of {} depots...",
                chosen.len()
            );
            let (cdn, jobs) = s.prepare(&chosen)?;
            s.cm.close();
            let files: usize = jobs.iter().map(|j| j.manifest.files.len()).sum();
            let size: u64 = jobs.iter().map(|j| j.manifest.size).sum();
            println!(
                "{files} files, {:.2} GB, into {}",
                size as f64 / 1e9,
                out.display()
            );
            let progress = Progress::default();
            let started = Instant::now();
            let report = std::thread::scope(|sc| {
                let worker = sc.spawn(|| {
                    omsi_steam::download::download(&cdn, &jobs, out, *threads, &progress)
                });
                while !worker.is_finished() {
                    std::thread::sleep(Duration::from_millis(500));
                    let (done, total) = (
                        progress.done.load(Ordering::Relaxed),
                        progress.total.load(Ordering::Relaxed).max(1),
                    );
                    let rate = progress.fetched.load(Ordering::Relaxed) as f64
                        / started.elapsed().as_secs_f64().max(0.1)
                        / 1e6;
                    eprint!(
                        "\r{:5.1}%  {:.2} / {:.2} GB  {:.1} MB/s   ",
                        done as f64 * 100.0 / total as f64,
                        done as f64 / 1e9,
                        total as f64 / 1e9,
                        rate
                    );
                }
                eprintln!();
                worker.join().unwrap()
            })?;
            println!(
                "Done in {:.0} s: {} files, {} chunks fetched ({:.1} MB), {} already there.",
                started.elapsed().as_secs_f64(),
                report.files,
                report.chunks_fetched,
                report.bytes_fetched as f64 / 1e6,
                report.chunks_kept
            );
            Ok(())
        }
    }
}

fn session(cli: &Cli, path: &std::path::Path) -> Result<Session> {
    if cli.anonymous {
        return Session::anonymous();
    }
    let account =
        auth::load_account(path)?.context("not signed in: run `omsi-steam login` first")?;
    match Session::logon(&account) {
        Err(e)
            if e.downcast_ref::<auth::LogonError>()
                .is_some_and(|l| l.expired()) =>
        {
            bail!("{e}: the sign-in has expired, run `omsi-steam login` again")
        }
        r => r,
    }
}

fn login(path: &std::path::Path, svg: Option<&std::path::Path>) -> Result<()> {
    let device = format!("openOMSI on {}", std::env::consts::OS);
    let never = AtomicBool::new(false);
    let mut fail = None;
    let account = omsi_steam::qr_login(&device, &never, |e| match e {
        LoginEvent::Code(url) => {
            if let Err(e) = show_qr(url, svg) {
                fail = Some(e);
            }
        }
        LoginEvent::Scanned => println!("Scanned, waiting for \"Approve\"..."),
        // (of a sign-in with a password, which the terminal does not offer)
        LoginEvent::Guard(_) | LoginEvent::WrongCode => {}
    })
    .context("run `omsi-steam login` again")?;
    if let Some(e) = fail {
        return Err(e);
    }
    // check the token logs on before keeping it
    let s = Session::logon(&account)?;
    let owns = s.owned.apps.contains(&OMSI2_APP);
    s.cm.close();
    auth::save_account(path, &account)?;
    println!("Signed in as {}.", account.account_name);
    if owns {
        println!("OMSI 2 is on this account: `omsi-steam list` shows what can be downloaded.");
    } else {
        println!("This account does not own OMSI 2.");
    }
    Ok(())
}

fn show_qr(url: &str, svg: Option<&std::path::Path>) -> Result<()> {
    let qr = QrCode::encode_text(url, QrCodeEcc::Medium).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let n = qr.size();
    let dark = |x: i32, y: i32| x >= 0 && y >= 0 && x < n && y < n && qr.get_module(x, y);
    // two rows of modules per line, black on white so every terminal theme scans; the
    // screen is cleared first so an old code is never left to be scanned
    let mut s = String::from("\x1b[H\x1b[2J\n");
    for y in (-2..n + 2).step_by(2) {
        s.push_str("\x1b[30;107m");
        for x in -2..n + 2 {
            s.push(match (dark(x, y), dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        s.push_str("\x1b[0m\n");
    }
    s.push_str("\nScan this with the Steam app (Steam Guard, the QR button) and approve.\n");
    print!("{s}");
    if let Some(p) = svg {
        std::fs::write(p, omsi_steam::qr_svg(url)?)?;
    }
    Ok(())
}

fn print_depots(depots: &[Depot]) {
    let mut app = 0;
    for d in depots {
        if d.app_id != app {
            app = d.app_id;
            println!("\n{} ({})", d.app_name, d.app_id);
        }
        let lang = d
            .language
            .as_deref()
            .map(|l| format!(" [{l}]"))
            .unwrap_or_default();
        let dlc = match (&d.dlc_name, d.dlc_app) {
            (Some(n), _) => format!(" DLC: {n}"),
            (None, Some(a)) => format!(" DLC {a}"),
            _ => String::new(),
        };
        let size = if d.size > 0 {
            format!("{:.2} GB", d.size as f64 / 1e9)
        } else {
            "?".into()
        };
        println!(
            "  {} depot {:>7}  {:>9}  {}{}{}",
            if d.owned { "+" } else { "-" },
            d.depot_id,
            size,
            d.name,
            lang,
            dlc
        );
    }
    let owned = depots.iter().filter(|d| d.owned).count();
    let size: u64 = depots.iter().filter(|d| d.owned).map(|d| d.size).sum();
    println!(
        "\n{owned} of {} depots owned, {:.2} GB.",
        depots.len(),
        size as f64 / 1e9
    );
}
