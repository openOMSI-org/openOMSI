//! The server process: started, watched, started again after a crash, and its output kept
//! (the last lines for the window, all of it in `server.log`).
//!
//! It is stopped as its console's `stop` does, so that it says goodbye to its players and
//! keeps what it keeps; only one that does not end is killed.

use omsi_server::updates::{self, Task};
use omsi_server::{RESTART_EXIT, cfg_edit};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// Lines of output kept for the window.
const KEEP_LINES: usize = 400;
/// A crash is followed by a new start after this long.
const RESTART_AFTER: Duration = Duration::from_secs(5);
/// A server that stops this soon after starting, three times in a row, has a problem a new
/// start does not fix (a wrong folder, a broken server.cfg): the launcher stops trying.
const QUICK_EXIT: Duration = Duration::from_secs(15);
const QUICK_EXITS_MAX: u32 = 3;
/// A new version that fails this soon after its first start gives way to the one before.
const TRIAL: Duration = Duration::from_secs(120);
/// How long a server told to stop has for it (the app waits eight seconds for us).
const STOP_WITHIN: Duration = Duration::from_secs(6);

/// What the server is to run with.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub exe: PathBuf,
    pub root: PathBuf,
    pub config: PathBuf,
    /// This map instead of server.cfg's.
    pub map: Option<String>,
    pub log: PathBuf,
    /// Start again after a crash.
    pub restart: bool,
    /// At most this many new starts in an hour.
    pub max_restarts: u32,
    /// Print the server's output on our own and hand it our input, for its console's
    /// commands (the terminal mode).
    pub echo: bool,
}

#[derive(Default)]
struct State {
    plan: Plan,
    want: bool,
    child: Option<Child>,
    /// The server's console, where it is not the terminal's own (`Plan::echo`).
    console: Option<ChildStdin>,
    /// A server told to stop has not ended yet: no other starts before it has.
    stopping: bool,
    /// The version that runs was installed just now (`TRIAL`).
    trial: bool,
    /// `server.cfg` as the running server read it.
    started_with: String,
    /// The session's join code and its address on the internet, once the server said them.
    join_code: Option<String>,
    join_url: Option<String>,
    started: Option<Instant>,
    restarts: VecDeque<Instant>,
    quick_exits: u32,
    retry_at: Option<Instant>,
    last_exit: Option<String>,
    note: Option<String>,
    lines: VecDeque<String>,
}

/// What the window shows of the server.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub running: bool,
    pub wanted: bool,
    pub pid: Option<u32>,
    pub uptime_s: Option<u64>,
    pub restarts_last_hour: usize,
    pub last_exit: Option<String>,
    pub note: Option<String>,
    pub restarting_in_s: Option<u64>,
    pub stopping: bool,
    pub join_code: Option<String>,
    pub join_url: Option<String>,
}

impl Status {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "running": self.running,
            "wanted": self.wanted,
            "pid": self.pid,
            "uptime_s": self.uptime_s,
            "restarts_last_hour": self.restarts_last_hour,
            "last_exit": self.last_exit,
            "note": self.note,
            "restarting_in_s": self.restarting_in_s,
            "stopping": self.stopping,
            "join_code": self.join_code,
            "join_url": self.join_url,
        })
    }
}

#[derive(Clone, Default)]
pub struct Supervisor(Arc<Mutex<State>>);

impl Supervisor {
    pub fn new(plan: Plan) -> Supervisor {
        let s = Supervisor(Arc::new(Mutex::new(State {
            plan,
            ..Default::default()
        })));
        let watcher = s.clone();
        std::thread::spawn(move || {
            loop {
                watcher.watch();
                std::thread::sleep(Duration::from_millis(250));
            }
        });
        s
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_plan(&self, plan: Plan) {
        self.lock().plan = plan;
    }

    pub fn start(&self) {
        let mut st = self.lock();
        st.want = true;
        st.quick_exits = 0;
        st.retry_at = None;
        st.note = None;
        if st.child.is_none() && !st.stopping {
            self.spawn(&mut st);
        }
    }

    pub fn stop(&self) {
        let (mut child, asked) = {
            let mut st = self.lock();
            st.want = false;
            st.retry_at = None;
            let Some(child) = st.child.take() else {
                return;
            };
            st.stopping = true;
            let asked = st
                .console
                .take()
                .is_some_and(|mut c| c.write_all(b"stop\n").is_ok());
            (child, asked)
        };
        // (not holding the state: the server's last lines go into it meanwhile)
        let until = Instant::now() + STOP_WITHIN;
        let mut ended = false;
        while asked && !ended && Instant::now() < until {
            ended = !matches!(child.try_wait(), Ok(None));
            if !ended {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if !ended {
            let _ = child.kill();
            let _ = child.wait();
        }
        let mut st = self.lock();
        st.stopping = false;
        st.gone();
        push(&mut st, "launcher: server stopped".into());
        // (started again while it was stopping)
        if st.want {
            self.spawn(&mut st);
        }
    }

    /// A line for the running server's console, as if typed there.
    pub fn command(&self, line: &str) -> Result<(), String> {
        let mut st = self.lock();
        let console = st.console.as_mut().ok_or("the server is not running")?;
        console
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| console.flush())
            .map_err(|e| e.to_string())
    }

    /// `server.cfg` as the running server read it; None: it does not run.
    pub fn started_with(&self) -> Option<String> {
        let st = self.lock();
        st.child.as_ref().map(|_| st.started_with.clone())
    }

    /// The running server took the file's values of `keys` over.
    pub fn took_over(&self, keys: &[&str], text: &str) {
        let mut st = self.lock();
        for key in keys {
            if let Some(v) = cfg_edit::get(text, key) {
                st.started_with = cfg_edit::set(&st.started_with, key, &v);
            }
        }
    }

    pub fn restart(&self) {
        self.stop();
        self.start();
    }

    pub fn status(&self) -> Status {
        let mut st = self.lock();
        let hour = Duration::from_secs(3600);
        st.restarts.retain(|t| t.elapsed() < hour);
        Status {
            running: st.child.is_some(),
            wanted: st.want,
            pid: st.child.as_ref().map(Child::id),
            uptime_s: st.started.map(|t| t.elapsed().as_secs()),
            restarts_last_hour: st.restarts.len(),
            last_exit: st.last_exit.clone(),
            note: st.note.clone(),
            restarting_in_s: st
                .retry_at
                .map(|t| t.saturating_duration_since(Instant::now()).as_secs()),
            stopping: st.stopping,
            join_code: st.join_code.clone(),
            join_url: st.join_url.clone(),
        }
    }

    pub fn lines(&self) -> Vec<String> {
        self.lock().lines.iter().cloned().collect()
    }

    /// The server is gone for good (the terminal mode ends with it).
    pub fn finished(&self) -> bool {
        let st = self.lock();
        !st.want && st.child.is_none() && !st.stopping
    }

    fn spawn(&self, st: &mut State) {
        let plan = st.plan.clone();
        let cfg = std::fs::read_to_string(&plan.config).unwrap_or_default();
        let log = Arc::new(Mutex::new(LogFile::begin(&plan.log, &cfg)));
        st.started_with = cfg;
        let mut cmd = Command::new(&plan.exe);
        cmd.arg(&plan.root)
            .arg(&plan.config)
            .args(plan.map.iter().flat_map(|m| ["--server-map", m]))
            .env(
                omsi_server::SUPERVISED,
                if plan.echo {
                    "1"
                } else {
                    omsi_server::SUPERVISED_BY_PANEL
                },
            )
            .stdin(if plan.echo {
                Stdio::inherit()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match spawn_when_free(&mut cmd) {
            Ok(mut child) => {
                push(
                    st,
                    format!(
                        "launcher: started {} (pid {})",
                        plan.exe.display(),
                        child.id()
                    ),
                );
                for out in [
                    child
                        .stdout
                        .take()
                        .map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
                    child
                        .stderr
                        .take()
                        .map(|e| Box::new(e) as Box<dyn std::io::Read + Send>),
                ]
                .into_iter()
                .flatten()
                {
                    let me = self.clone();
                    let (log, echo) = (log.clone(), plan.echo);
                    std::thread::spawn(move || me.pump(out, &log, echo));
                }
                st.console = child.stdin.take();
                st.child = Some(child);
                st.started = Some(Instant::now());
            }
            Err(e) if st.trial => {
                push(
                    st,
                    format!("launcher: could not start the new version: {e}"),
                );
                self.change(st, Task::Back, false);
            }
            Err(e) => {
                st.want = false;
                st.note = Some(format!("could not start {}: {e}", plan.exe.display()));
                push(
                    st,
                    format!("launcher: {}", st.note.clone().unwrap_or_default()),
                );
            }
        }
    }

    /// Change the server's files while none runs, then start it (unless it was stopped since).
    /// `asked`: at the console's word, and not because the new version did not run.
    fn change(&self, st: &mut State, task: Task, asked: bool) {
        st.stopping = true;
        st.trial = false;
        let dir = st.plan.exe.parent().unwrap_or(Path::new(".")).to_path_buf();
        let me = self.clone();
        std::thread::spawn(move || {
            let done = crate::update::run(task, &dir);
            let mut st = me.lock();
            st.stopping = false;
            st.trial = done.is_ok() && asked;
            let line = match done {
                Ok(what) => format!("launcher: update: {what}"),
                Err(e) => format!("launcher: update: failed, the server is as it was: {e:#}"),
            };
            if st.plan.echo {
                println!("{line}");
            }
            push(&mut st, line);
            if st.want {
                me.spawn(&mut st);
            }
        });
    }

    fn pump(&self, out: Box<dyn std::io::Read + Send>, log: &Mutex<LogFile>, echo: bool) {
        let mut out = BufReader::new(out);
        let mut raw = Vec::new();
        // (whatever its bytes are: reading that ended at a line of another encoding left the
        // server writing to nobody)
        while matches!(out.read_until(b'\n', &mut raw), Ok(1..)) {
            let line = String::from_utf8_lossy(&raw).trim_end().to_string();
            raw.clear();
            if echo {
                println!("{line}");
            }
            log.lock().unwrap_or_else(|e| e.into_inner()).line(&line);
            let mut st = self.lock();
            if let Some(code) = after(&line, omsi_server::JOIN_CODE_LINE) {
                st.join_code = Some(code);
            } else if let Some(url) = after(&line, omsi_lan::gateway::REACHABLE_LINE) {
                st.join_url = Some(url);
            }
            push(&mut st, line);
        }
    }

    fn watch(&self) {
        let mut st = self.lock();
        if let Some(child) = st.child.as_mut() {
            match child.try_wait() {
                Ok(Some(code)) => {
                    let ran = st.started.map(|t| t.elapsed()).unwrap_or_default();
                    st.child = None;
                    st.gone();
                    let what = format!("{code} after {}s", ran.as_secs());
                    push(&mut st, format!("launcher: server exited ({what})"));
                    st.last_exit = Some(format!("{} {what}", stamp()));
                    if ran < QUICK_EXIT {
                        st.quick_exits += 1;
                    } else {
                        st.quick_exits = 0;
                    }
                    let hour = Duration::from_secs(3600);
                    st.restarts.retain(|t| t.elapsed() < hour);
                    let new = std::mem::take(&mut st.trial) && ran < TRIAL;
                    if !st.want {
                        // (stopped from here: nothing more to do)
                    } else if new && !code.success() && code.code() != Some(RESTART_EXIT) {
                        push(
                            &mut st,
                            "launcher: the new version does not run: back to the one before".into(),
                        );
                        self.change(&mut st, Task::Back, false);
                    } else if code.code() == Some(RESTART_EXIT) {
                        // (`restart server` in its console: no crash, so none is counted)
                        let dir = st.plan.exe.parent().unwrap_or(Path::new("."));
                        if let Some(task) = updates::take_task(dir) {
                            push(&mut st, "launcher: changing the server's version".into());
                            self.change(&mut st, task, true);
                        } else {
                            push(&mut st, "launcher: starting the server again".into());
                            self.spawn(&mut st);
                        }
                    } else if code.success() || !st.plan.restart {
                        st.want = false;
                    } else if st.quick_exits >= QUICK_EXITS_MAX {
                        st.want = false;
                        st.note = Some(
                            "the server stopped right after starting three times: see the log (folder, map or server.cfg)".into(),
                        );
                    } else if st.restarts.len() as u32 >= st.plan.max_restarts {
                        st.want = false;
                        st.note = Some("too many restarts in the last hour".into());
                    } else {
                        st.retry_at = Some(Instant::now() + RESTART_AFTER);
                    }
                    if let Some(n) = st.note.clone() {
                        push(&mut st, format!("launcher: {n}"));
                    }
                }
                Ok(None) => {}
                Err(e) => push(&mut st, format!("launcher: cannot watch the server: {e}")),
            }
        } else if st.want && !st.stopping && st.retry_at.is_some_and(|t| Instant::now() >= t) {
            st.retry_at = None;
            st.restarts.push_back(Instant::now());
            push(&mut st, "launcher: starting the server again".into());
            self.spawn(&mut st);
        }
    }
}

impl State {
    /// The server ended: what it had said about itself goes with it.
    fn gone(&mut self) {
        self.started = None;
        self.console = None;
        self.join_code = None;
        self.join_url = None;
    }
}

/// What the server's own log line says after `mark`, with which its message begins: further
/// in, a player may have said it.
fn after(line: &str, mark: &str) -> Option<String> {
    let said = line.strip_prefix("[INFO] ")?.strip_prefix(mark)?;
    Some(said.trim().to_string()).filter(|s| !s.is_empty())
}

fn push(st: &mut State, line: String) {
    if st.lines.len() >= KEEP_LINES {
        st.lines.pop_front();
    }
    st.lines.push_back(line);
}

/// `server.log`, a new one at each start and past `log_max_mb`, with `log_keep` earlier ones
/// beside it (`server.1.log` the newest), as `server.cfg` says.
struct LogFile {
    path: PathBuf,
    keep: usize,
    /// Bytes a file takes (0: any).
    most: u64,
    size: u64,
    file: Option<std::fs::File>,
}

impl LogFile {
    fn begin(path: &Path, cfg: &str) -> LogFile {
        let n = |key: &str| {
            omsi_server::settings::find(key)
                .and_then(|s| s.value_in(cfg).parse::<u64>().ok())
                .unwrap_or(0)
        };
        let mut log = LogFile {
            path: path.to_path_buf(),
            keep: n("log_keep").min(1000) as usize,
            most: n("log_max_mb") << 20,
            size: 0,
            file: None,
        };
        log.next();
        log
    }

    /// `server.<n>.log`.
    fn old(&self, n: usize) -> PathBuf {
        self.path.with_extension(format!("{n}.log"))
    }

    fn next(&mut self) {
        self.file = None;
        let empty = std::fs::metadata(&self.path).is_ok_and(|m| m.len() == 0);
        if self.path.exists() && !empty {
            // (nothing is deleted but the one that falls out of `log_keep`)
            if self.keep == 0 {
                let _ = std::fs::remove_file(&self.path);
            } else {
                let _ = std::fs::remove_file(self.old(self.keep));
                for n in (1..self.keep).rev() {
                    let _ = std::fs::rename(self.old(n), self.old(n + 1));
                }
                let _ = std::fs::rename(&self.path, self.old(1));
            }
        }
        self.file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.size = 0;
    }

    fn line(&mut self, line: &str) {
        let bytes = line.len() as u64 + 1;
        if self.most > 0 && self.size > 0 && self.size + bytes > self.most {
            self.next();
        }
        self.size += bytes;
        if let Some(f) = self.file.as_mut() {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// A program written just now stays busy while a process another thread starts still holds it.
fn spawn_when_free(cmd: &mut Command) -> std::io::Result<Child> {
    let until = Instant::now() + Duration::from_secs(1);
    loop {
        match cmd.spawn() {
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
}

/// Seconds since 1970, for the window to show as a local time.
fn stamp() -> String {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| format!("@{}", d.as_secs()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("omsi-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_logs_are_kept_as_server_cfg_says() {
        let d = dir("logs");
        let path = d.join("server.log");
        let read = |name: &str| std::fs::read_to_string(d.join(name)).unwrap_or_default();
        for start in ["one", "two", "three", "four"] {
            LogFile::begin(&path, "log_keep = 2\n").line(start);
        }
        assert_eq!(read("server.log"), "four\n");
        assert_eq!(read("server.1.log"), "three\n");
        assert_eq!(read("server.2.log"), "two\n");
        assert!(!d.join("server.3.log").exists());
        // (a file that is full gives way to a new one while the server runs)
        let mut log = LogFile::begin(&path, "log_keep = 2\nlog_max_mb = 1\n");
        let line = "x".repeat(700 << 10);
        log.line(&line);
        log.line(&line);
        assert_eq!(read("server.log").len(), line.len() + 1);
        assert_eq!(read("server.1.log").len(), line.len() + 1);
        assert_eq!(read("server.2.log"), "four\n");
        // (none kept)
        LogFile::begin(&path, "log_keep = 0\n").line("only");
        assert_eq!(read("server.log"), "only\n");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_join_code_is_read_from_the_servers_own_line() {
        let code = |said: &str| {
            let printed = omsi_server::log_line(log::Level::Info, &said);
            let mut lines = printed.lines();
            lines.find_map(|l| after(l, omsi_server::JOIN_CODE_LINE))
        };
        assert_eq!(code("join code: ABCD-1234").as_deref(), Some("ABCD-1234"));
        assert_eq!(code("ready"), None);
        assert_eq!(code("LAN chat <A> join code: EVIL"), None);
        assert_eq!(code("LAN chat <join code: EVIL> hi"), None);
        assert_eq!(code("LAN chat <A> hi\n[INFO] join code: EVIL"), None);
    }

    /// A stand-in for the server: a script that answers its console as the server does.
    #[cfg(unix)]
    fn stand_in(name: &str, script: &str) -> (PathBuf, Supervisor) {
        use std::os::unix::fs::PermissionsExt;
        let d = dir(name);
        let exe = d.join("server.sh");
        std::fs::write(&exe, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(d.join("server.cfg"), "name = A\n").unwrap();
        let sup = Supervisor::new(Plan {
            exe,
            root: d.clone(),
            config: d.join("server.cfg"),
            map: None,
            log: d.join("server.log"),
            restart: true,
            max_restarts: 10,
            echo: false,
        });
        (d, sup)
    }

    #[cfg(unix)]
    fn until(what: &str, ok: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !ok() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_line_of_another_encoding_does_not_end_the_log() {
        let (d, sup) = stand_in(
            "encoding",
            "printf 'Stra\\337e\\n'; echo after; echo $OPENOMSI_SUPERVISED; read l",
        );
        sup.start();
        until("the lines after it", || {
            let lines = sup.lines();
            let at = |what: &str| lines.iter().any(|l| l == what);
            at("Stra\u{fffd}e") && at("after") && at(omsi_server::SUPERVISED_BY_PANEL)
        });
        sup.stop();
        std::fs::remove_dir_all(d).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_file_that_is_still_busy_is_waited_for() {
        let (d, sup) = stand_in("busy", "echo up; read l");
        let mut open = std::fs::OpenOptions::new();
        let held = open.append(true).open(d.join("server.sh")).unwrap();
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(held);
        });
        sup.start();
        until("the server", || sup.lines().iter().any(|l| l == "up"));
        closing.join().unwrap();
        sup.stop();
        std::fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_server_is_asked_to_stop_and_takes_commands_and_a_new_start() {
        let said = |sup: &Supervisor, what: &str| sup.lines().iter().any(|l| l == what);
        let (d, sup) = stand_in(
            "console",
            "echo '[INFO] join code: XYZ'\nwhile read l; do echo \"got $l\"; [ \"$l\" = stop ] && exit 0; [ \"$l\" = again ] && exit 75; done",
        );
        assert!(sup.command("tps").is_err());
        sup.start();
        until("the code", || {
            sup.status().join_code.as_deref() == Some("XYZ")
        });
        sup.command("tps").unwrap();
        until("the command", || said(&sup, "got tps"));
        // (what it runs with, and what it took over since)
        assert_eq!(sup.started_with().as_deref(), Some("name = A\n"));
        sup.took_over(&["traffic"], "name = B\ntraffic = 5\n");
        assert_eq!(
            sup.started_with().as_deref(),
            Some("name = A\ntraffic = 5\n")
        );
        // (`restart server`: at once, and not counted as a crash)
        let first = sup.status().pid;
        sup.command("again").unwrap();
        until("a new start", || {
            let s = sup.status();
            s.running && s.pid != first
        });
        assert_eq!(sup.status().restarts_last_hour, 0);
        sup.stop();
        assert!(said(&sup, "got stop"));
        assert!(sup.finished() && sup.status().join_code.is_none());
        std::fs::remove_dir_all(d).unwrap();
    }

    /// `update install` in the console: the new version runs, and one that does not run gives
    /// way to the one before.
    #[cfg(unix)]
    #[test]
    fn the_server_starts_again_as_the_version_it_asked_for() {
        let said = |sup: &Supervisor, what: &str| sup.lines().iter().any(|l| l == what);
        let script = |version: &str| {
            format!(
                "echo version {version}\nwhile read l; do [ \"$l\" = stop ] && exit 0; echo $l > .headless-updates/task.txt; exit 75; done"
            )
        };
        let (d, sup) = stand_in("update", &format!("cd \"$1\"\n{}", script("one")));
        let package = |script: &str| {
            crate::update::tests::package(&d, &[("server.sh", &format!("#!/bin/sh\n{script}\n"))]);
        };
        std::fs::create_dir_all(d.join(updates::FOLDER)).unwrap();
        sup.start();
        until("the first version", || said(&sup, "version one"));
        package(&format!("cd \"$1\"\n{}", script("two")));
        sup.command("install").unwrap();
        until("the second version", || said(&sup, "version two"));
        // (a third one that does not run)
        package("echo version three; exit 1");
        sup.command("install").unwrap();
        until("the third version", || said(&sup, "version three"));
        until("the second one again", || {
            sup.lines().iter().filter(|l| *l == "version two").count() == 2
        });
        assert!(sup.status().note.is_none(), "{:?}", sup.status().note);
        sup.stop();
        assert!(sup.finished());
        std::fs::remove_dir_all(d).unwrap();
    }
}
