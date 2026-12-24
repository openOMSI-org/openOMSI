//! The server process: started, watched, started again after a crash, and its output kept
//! (the last lines for the window, all of it in `server.log`).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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
/// `server.log` is moved to `server.log.1` at a start once it is this big.
const LOG_ROTATE_BYTES: u64 = 10 << 20;

/// What the server is to run with.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub exe: PathBuf,
    pub root: PathBuf,
    pub config: PathBuf,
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
        if st.child.is_none() {
            self.spawn(&mut st);
        }
    }

    pub fn stop(&self) {
        let mut st = self.lock();
        st.want = false;
        st.retry_at = None;
        if let Some(mut c) = st.child.take() {
            let _ = c.kill();
            let _ = c.wait();
            st.started = None;
            push(&mut st, "launcher: server stopped".into());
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
        }
    }

    pub fn lines(&self) -> Vec<String> {
        self.lock().lines.iter().cloned().collect()
    }

    /// The server is gone for good (the terminal mode ends with it).
    pub fn finished(&self) -> bool {
        let st = self.lock();
        !st.want && st.child.is_none()
    }

    fn spawn(&self, st: &mut State) {
        let plan = st.plan.clone();
        rotate(&plan.log);
        let mut cmd = Command::new(&plan.exe);
        cmd.arg(&plan.root)
            .arg(&plan.config)
            .stdin(if plan.echo {
                Stdio::inherit()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match cmd.spawn() {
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
                    let (log, echo) = (plan.log.clone(), plan.echo);
                    std::thread::spawn(move || me.pump(out, &log, echo));
                }
                st.child = Some(child);
                st.started = Some(Instant::now());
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

    fn pump(&self, out: Box<dyn std::io::Read + Send>, log: &Path, echo: bool) {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .ok();
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if echo {
                println!("{line}");
            }
            if let Some(f) = file.as_mut() {
                let _ = writeln!(f, "{line}");
            }
            push(&mut self.lock(), line);
        }
    }

    fn watch(&self) {
        let mut st = self.lock();
        if let Some(child) = st.child.as_mut() {
            match child.try_wait() {
                Ok(Some(code)) => {
                    let ran = st.started.map(|t| t.elapsed()).unwrap_or_default();
                    st.child = None;
                    st.started = None;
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
                    if !st.want {
                        // (stopped from here: nothing more to do)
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
        } else if st.want && st.retry_at.is_some_and(|t| Instant::now() >= t) {
            st.retry_at = None;
            st.restarts.push_back(Instant::now());
            push(&mut st, "launcher: starting the server again".into());
            self.spawn(&mut st);
        }
    }
}

fn push(st: &mut State, line: String) {
    if st.lines.len() >= KEEP_LINES {
        st.lines.pop_front();
    }
    st.lines.push_back(line);
}

fn rotate(log: &Path) {
    if std::fs::metadata(log).is_ok_and(|m| m.len() > LOG_ROTATE_BYTES) {
        let _ = std::fs::rename(log, log.with_extension("log.1"));
    }
}

/// Seconds since 1970, for the window to show as a local time.
fn stamp() -> String {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| format!("@{}", d.as_secs()))
        .unwrap_or_default()
}
