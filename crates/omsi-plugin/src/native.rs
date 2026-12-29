//! Full access for the plugins the player trusts, and native plugins.
//!
//! **Asking.** A plugin asks for full access by declaring it: an `.oop` lists the `native`
//! permission, a Lua file has a `--@full_access` line among its first lines (or calls
//! `omsi.plugin.request_full_access()`), and a native library always asks. Nothing else
//! does: a plain plugin stays in the sandbox, and so do the scripts a vehicle or a scenery
//! object brings (they come with content, possibly from another player's game).
//!
//! **Consent.** Only the player gives it, in the game's own window (not a plugin panel) or
//! on the launcher's Plugins page; a plugin can never give it to itself. It is bound to the
//! plugin's code: a [`fingerprint`] (SHA-256) of its entry file and the code beside it, as
//! the native helpers' consent is. "Always allow" is kept in `native-plugins.txt` in the
//! game's user folder (`~/.openomsi`, never the plugins folder, which downloads write into):
//! a line `<plugin> <fingerprint>` per plugin. Changing the plugin's code changes the
//! fingerprint, and the game asks again. A plugin with full access runs outside the sandbox:
//! the full Lua standard library with C modules, no time or memory limit, and the
//! [`crate::api::Perm::Native`] functions (`fs`, `net`, `http`, `system`, the game's
//! internals).
//!
//! **Developers** may set `OMSI_PLUGIN_FULL_ACCESS_DEV` to plugin names (separated by
//! commas) to skip the question for those names while they work on them; the game logs a
//! warning for each.
//!
//! **Native plugins.** A shared library built for the player's system - `<name>.native.dll`,
//! `.so` or `.dylib` in the plugins folder, or `plugin.native.<ext>` in a plugin's own folder
//! - is loaded as a plugin with the C interface below and has full access. It is usually
//! Rust (`crate-type = ["cdylib"]`), but any language with a C interface works. It reaches
//! the whole plugin API by name, as a WebAssembly plugin does, with JSON arguments and
//! results, and it may use its own threads, files and network as any program does.
//!
//! ```c
//! typedef void (*openomsi_out)(void *user, const char *text, size_t len);
//! typedef struct {
//!     uint32_t abi;   /* OPENOMSI_NATIVE_ABI, 1 */
//!     void *ctx;
//!     /* API function `name` with a JSON array of arguments: 0 and the result's JSON
//!        through `out`, or 1 and the error's text. Only from the thread the game calls the
//!        plugin on, while it does. */
//!     int32_t (*call)(void *ctx, const char *name, size_t name_len,
//!                     const char *args, size_t args_len, openomsi_out out, void *user);
//!     /* a line for game.log: 0 debug, 1 info, 2 warn, 3 error */
//!     void (*log)(void *ctx, int32_t level, const char *text, size_t len);
//! } openomsi_host;
//!
//! uint32_t openomsi_native_abi(void);                         /* returns 1 */
//! int32_t  openomsi_native_start(const openomsi_host *host);  /* 0: started */
//! void     openomsi_native_callback(const openomsi_host *host, uint64_t id,
//!                                   const char *args, size_t len);  /* optional */
//! void     openomsi_native_stop(const openomsi_host *host);   /* optional */
//! ```
//!
//! A callback is `{"$cb": id}` in an argument, with an id the plugin chooses; the game calls
//! it back through `openomsi_native_callback(host, id, args)`, `args` a JSON array. Bytes are
//! `{"$b64": "..."}`.

use crate::PluginIo;
use crate::api::runtime::{self, Binding, CallError, PluginState, SharedHub};
use crate::api::{self, Ctx, Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

/// The player's list of plugins with full access, in the game's user folder.
pub const TRUST_FILE: &str = "native-plugins.txt";

/// The environment variable of a developer's own plugins (see the module's documentation).
pub const DEV_ENV: &str = "OMSI_PLUGIN_FULL_ACCESS_DEV";

/// The interface version of a native plugin.
pub const ABI: u32 = 1;

/// The line a Lua plugin declares full access with.
pub const LUA_MARK: &str = "--@full_access";

/// One line of the trust file: a plugin's name (as the launcher names it, lower case) and the
/// fingerprint of the code the player allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trusted {
    pub key: String,
    pub fingerprint: String,
}

/// The lines of a trust file's text. A line without a fingerprint gives nothing: consent is
/// always for one build of a plugin.
pub fn parse_trust(text: &str) -> Vec<Trusted> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter_map(|l| {
            let (key, fp) = l.rsplit_once(char::is_whitespace)?;
            let fp = fp.trim();
            (fp.starts_with("sha256:") && fp.len() == 7 + 64).then(|| Trusted {
                key: crate::status::key(key),
                fingerprint: fp.to_string(),
            })
        })
        .collect()
}

/// The trust file's text for these lines.
pub fn write_trust(list: &[Trusted]) -> String {
    let mut out = String::from(
        "# Plugins with full access to this computer, as the player allowed them in the game or\n\
         # the launcher: the plugin and the fingerprint of its code. A plugin whose code changed\n\
         # asks again. Remove a line to take its access away.\n",
    );
    for t in list {
        out.push_str(&format!("{} {}\n", t.key, t.fingerprint));
    }
    out
}

/// Who may leave the sandbox: the player's saved consent, what they allowed or refused in this
/// session, and a developer's names.
#[derive(Default)]
pub struct FullAccess {
    path: Option<PathBuf>,
    dev: Vec<String>,
    session: Mutex<HashSet<(String, String)>>,
    denied: Mutex<HashSet<String>>,
}

impl FullAccess {
    /// Consent kept in `path` (`~/.openomsi/native-plugins.txt`; None: nothing is kept), and
    /// the developer's names from the environment.
    pub fn new(path: Option<PathBuf>) -> FullAccess {
        let dev = std::env::var(DEV_ENV)
            .map(|v| {
                v.split(',')
                    .map(crate::status::key)
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        FullAccess {
            path,
            dev,
            ..Default::default()
        }
    }

    fn saved(&self) -> Vec<Trusted> {
        self.path
            .as_ref()
            .and_then(|p| {
                (std::fs::metadata(p).ok()?.len() <= 1 << 20).then_some(())?;
                std::fs::read_to_string(p).ok()
            })
            .map(|t| parse_trust(&t))
            .unwrap_or_default()
    }

    /// Whether this build of plugin `key` may have full access, and why: `granted` (the
    /// player allowed it), `dev` (a developer's name), or None.
    pub fn allowed(&self, key: &str, fingerprint: &str) -> Option<&'static str> {
        let key = crate::status::key(key);
        if self
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&(key.clone(), fingerprint.to_string()))
            || self
                .saved()
                .iter()
                .any(|t| t.key == key && t.fingerprint == fingerprint)
        {
            return Some("granted");
        }
        self.dev.contains(&key).then_some("dev")
    }

    pub fn denied(&self, key: &str) -> bool {
        self.denied
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&crate::status::key(key))
    }

    /// The player's answer to the game's question.
    pub fn answer(&self, key: &str, fingerprint: &str, d: Decision) -> Result<(), String> {
        let key = crate::status::key(key);
        match d {
            Decision::Deny => {
                self.denied
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key);
                Ok(())
            }
            Decision::AllowOnce => {
                self.session
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert((key, fingerprint.to_string()));
                Ok(())
            }
            Decision::AlwaysAllow => {
                self.session
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert((key.clone(), fingerprint.to_string()));
                self.remember(&key, fingerprint)
            }
        }
    }

    /// Keep consent for this build in the trust file (its earlier builds' lines go).
    pub fn remember(&self, key: &str, fingerprint: &str) -> Result<(), String> {
        let path = self
            .path
            .as_ref()
            .ok_or("no user folder to keep the consent in")?;
        let key = crate::status::key(key);
        let mut list = self.saved();
        list.retain(|t| t.key != key);
        list.push(Trusted {
            key,
            fingerprint: fingerprint.to_string(),
        });
        save_trust(path, &list)
    }
}

/// Writes the trust file whole (through a new file, so a crash never leaves half of it).
pub fn save_trust(path: &Path, list: &[Trusted]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temp = path.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&temp, write_trust(list))
        .and_then(|_| std::fs::rename(&temp, path))
        .map_err(|e| e.to_string())
}

/// The player's answer (the same three buttons as for a native helper).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    AllowOnce,
    AlwaysAllow,
    Deny,
}

/// What full access is for one plugin.
#[derive(Default)]
pub struct Consent {
    /// The plugin's name in the trust file and on the launcher's page (`foo.lua`, `board/`).
    pub key: String,
    /// The file its code starts in.
    pub entry: PathBuf,
    /// The folder of code its fingerprint covers besides the entry (None: the entry alone).
    pub folder: Option<PathBuf>,
    /// It asked (declared, or `plugin.request_full_access`).
    pub asked: bool,
    /// Its fingerprint, once worked out.
    pub fingerprint: Option<String>,
    /// `""` (not asked), `granted`, `dev`, `asked` (the game's question is open),
    /// `denied`, `refused` (no one to ask), `error`.
    pub status: &'static str,
    /// The question in the game's window, and its answer once there.
    pub pending: Option<Arc<AtomicU8>>,
    /// The plugin is to start again with what it now has.
    pub restart: bool,
}

/// The fingerprint of a plugin's code: SHA-256 over its entry file and, for a plugin with a
/// folder, the folder's code (Lua modules, native libraries, other package files), as the
/// native helpers' consent takes it. `sha256:` and 64 hex digits.
pub fn fingerprint(entry: &Path, folder: Option<&Path>) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let entry = entry.canonicalize().map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    h.update(b"openomsi-full-access-1\0");
    h.update(entry.to_string_lossy().as_bytes());
    h.update(b"\0");
    match folder {
        Some(f) => {
            let g = crate::api::process::ProcessGrant::capture(
                &entry,
                &f.canonicalize().map_err(|e| e.to_string())?,
                &[],
            )?;
            h.update(g.sha256.as_bytes());
            for (name, hash) in &g.files {
                h.update(name.as_bytes());
                h.update(b"=");
                h.update(hash.as_bytes());
                h.update(b"\n");
            }
        }
        None => {
            let bytes = std::fs::read(&entry).map_err(|e| e.to_string())?;
            h.update(Sha256::digest(&bytes));
        }
    }
    let d = h.finalize();
    Ok(format!(
        "sha256:{}",
        d.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}

/// Whether a Lua source declares full access: a `--@full_access` line among its first 30.
pub fn lua_declares(source: &str) -> bool {
    source
        .lines()
        .take(30)
        .any(|l| l.trim().eq_ignore_ascii_case(LUA_MARK))
}

/// Settles full access at a plugin's start: what it asked, what the player said; asks in the
/// game's window when the player has not said yet. `state.native` is the outcome.
pub fn decide(state: &mut PluginState) {
    state.native = false;
    let Some(c) = state.consent.as_mut() else {
        return;
    };
    if !c.asked {
        c.status = "";
        return;
    }
    let fp = match c.fingerprint.clone() {
        Some(f) => f,
        None => match fingerprint(&c.entry, c.folder.as_deref()) {
            Ok(f) => {
                c.fingerprint = Some(f.clone());
                f
            }
            Err(e) => {
                log::warn!("{} full access: its code cannot be checked: {e}", state.tag);
                c.status = "error";
                return;
            }
        },
    };
    let fa = state.hub.full_access.clone();
    if let Some(why) = fa.allowed(&c.key, &fp) {
        c.status = why;
        c.pending = None;
        state.native = true;
        if why == "dev" {
            log::warn!(
                "{} has full access without asking: its name is in {DEV_ENV} (a developer's setting)",
                state.tag
            );
        } else {
            log::info!("{} runs with full access ({fp})", state.tag);
        }
        return;
    }
    if fa.denied(&c.key) {
        c.status = "denied";
        return;
    }
    if c.pending.is_some() {
        c.status = "asked";
        return;
    }
    match state.hub.process_permissions.as_ref() {
        Some(broker) => match broker.ask_full_access(&state.name, &c.entry, &fp) {
            Ok(d) => {
                c.pending = Some(d);
                c.status = "asked";
                log::info!(
                    "{} asks for full access; the game asks the player",
                    state.tag
                );
            }
            Err(e) => {
                log::warn!("{} full access: {e}", state.tag);
                c.status = "refused";
            }
        },
        None => {
            c.status = "refused";
            log::warn!(
                "{} asks for full access; allow it on the launcher's Plugins page or in the game",
                state.tag
            );
        }
    }
}

/// The player answered the game's question: kept, and the plugin marked to start again with
/// full access (true) or told it stays in the sandbox.
pub fn settle(state: &mut PluginState, io: &mut dyn PluginIo) -> bool {
    let Some(c) = state.consent.as_mut() else {
        return false;
    };
    let Some(d) = c.pending.as_ref().map(|d| d.load(Ordering::Acquire)) else {
        return false;
    };
    let decision = match d {
        1 => Decision::AllowOnce,
        2 => Decision::AlwaysAllow,
        3 => Decision::Deny,
        _ => return false,
    };
    c.pending = None;
    let fp = c.fingerprint.clone().unwrap_or_default();
    if let Err(e) = state.hub.full_access.answer(&c.key, &fp, decision) {
        log::warn!("{} full access: {e}", state.tag);
    }
    {
        let mut st = state.hub.status.borrow_mut();
        let now = if decision == Decision::Deny {
            "denied"
        } else {
            "granted"
        };
        st.set_access(&c.key, now, &fp);
        st.write();
    }
    if decision == Decision::Deny {
        c.status = "denied";
        io.message(
            &format!(
                "Plugin {} stays in the sandbox: full access was denied",
                state.name
            ),
            6.0,
        );
        false
    } else {
        c.restart = true;
        io.message(
            &format!("Plugin {} restarts with full access", state.name),
            6.0,
        );
        true
    }
}

/// The consent of a plugin of a plugins folder (vehicle and object scripts get none).
pub fn consent_for(key: &str, entry: &Path, folder: Option<&Path>, asked: bool) -> Option<Consent> {
    if key.starts_with(crate::VEHICLE_PREFIX) || key.starts_with(crate::OBJECT_PREFIX) {
        return None;
    }
    Some(Consent {
        key: crate::status::key(key),
        entry: entry.to_path_buf(),
        folder: folder.map(Path::to_path_buf),
        asked,
        ..Default::default()
    })
}

// ---------------------------------------------------------------- native libraries

/// The native plugins of a plugins folder: `(name, library, own folder, data folder)`.
pub fn find_native(dir: &Path) -> Vec<(String, PathBuf, Option<PathBuf>, PathBuf)> {
    let suffix = format!(".native.{}", std::env::consts::DLL_EXTENSION);
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let fname = p
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if p.is_file() && fname.ends_with(&suffix) {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy())
                .map(|n| n[..n.len() - suffix.len()].to_string())
                .unwrap_or_default();
            let own = dir.join(&name);
            out.push((
                name.clone(),
                p.clone(),
                own.is_dir().then_some(own),
                dir.join(format!("{name}.data")),
            ));
        } else if p.is_dir() && !fname.starts_with('.') && !omsi_cfg::is_plugin_data(&p) {
            let lib = p.join(format!("plugin{suffix}"));
            // (a folder with a `main.lua` is a Lua plugin; the library is its own to load)
            if lib.is_file() && !p.join("main.lua").is_file() {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                out.push((name, lib, Some(p.clone()), p.join("data")));
            }
        }
    }
    out
}

type OutFn = unsafe extern "C" fn(*mut c_void, *const u8, usize);

/// What the game hands a native plugin.
#[repr(C)]
pub struct Host {
    pub abi: u32,
    pub ctx: *mut c_void,
    pub call: unsafe extern "C" fn(
        *mut c_void,
        *const u8,
        usize,
        *const u8,
        usize,
        OutFn,
        *mut c_void,
    ) -> i32,
    pub log: unsafe extern "C" fn(*mut c_void, i32, *const u8, usize),
}

type AbiFn = unsafe extern "C" fn() -> u32;
type StartFn = unsafe extern "C" fn(*const Host) -> i32;
type CallbackFn = unsafe extern "C" fn(*const Host, u64, *const u8, usize);
type StopFn = unsafe extern "C" fn(*const Host);

#[derive(Clone, Copy)]
struct Raw {
    io: *mut (dyn PluginIo + 'static),
    state: *mut PluginState,
}

struct NativeBinding {
    raw: Cell<Option<Raw>>,
    /// The plugin's code is running (a callback that comes meanwhile waits for it).
    inside: Cell<u32>,
    pending: RefCell<VecDeque<(u64, Vec<Value>)>>,
    callback: Option<CallbackFn>,
    host: Cell<*const Host>,
    thread: std::thread::ThreadId,
}

impl NativeBinding {
    /// Runs `f` (a call into the library), then the callbacks that came meanwhile.
    fn run(&self, f: impl FnOnce(*const Host)) {
        let host = self.host.get();
        self.inside.set(self.inside.get() + 1);
        f(host);
        self.inside.set(self.inside.get() - 1);
        if self.inside.get() > 0 {
            return;
        }
        loop {
            let Some((cb, args)) = self.pending.borrow_mut().pop_front() else {
                break;
            };
            let Some(call) = self.callback else { continue };
            let text = json::encode(&Value::List(args));
            self.inside.set(1);
            // SAFETY: the library's export, with the host it was started with
            unsafe { call(host, cb, text.as_ptr(), text.len()) };
            self.inside.set(0);
        }
    }
}

impl Binding for NativeBinding {
    fn invoke(&self, cb: u64, args: Vec<Value>) -> Result<Value, CallError> {
        self.pending.borrow_mut().push_back((cb, args));
        if self.inside.get() == 0 {
            self.run(|_| {});
        }
        Ok(Value::Nil)
    }
}

unsafe extern "C" fn host_call(
    ctx: *mut c_void,
    name: *const u8,
    name_len: usize,
    args: *const u8,
    args_len: usize,
    out: OutFn,
    user: *mut c_void,
) -> i32 {
    // SAFETY: `ctx` is the binding the host struct was made for; it lives as long as the plugin
    let b = unsafe { &*(ctx as *const NativeBinding) };
    let reply = |code: i32, text: &str| {
        // SAFETY: the library's own function and data
        unsafe { out(user, text.as_ptr(), text.len()) };
        code
    };
    if std::thread::current().id() != b.thread {
        return reply(
            1,
            "the plugin API is called from the thread the game calls the plugin on",
        );
    }
    let Some(raw) = b.raw.get() else {
        return reply(1, "the game is not in a call to the plugin");
    };
    // SAFETY: the library hands over its own buffers for the length of the call
    let name = unsafe { std::slice::from_raw_parts(name, name_len) };
    let args = unsafe { std::slice::from_raw_parts(args, args_len) };
    let (Ok(name), Ok(args)) = (std::str::from_utf8(name), std::str::from_utf8(args)) else {
        return reply(1, "the name and the arguments must be UTF-8");
    };
    let args = match json::decode(if args.trim().is_empty() { "[]" } else { args }, true) {
        Ok(Value::List(v)) => v,
        Ok(_) => return reply(1, &format!("{name}: the arguments must be a JSON array")),
        Err(e) => return reply(1, &format!("{name}: the arguments are not JSON: {e}")),
    };
    // SAFETY: set by `NativeHost::with_ctx` for the length of the game's call into the plugin
    let mut ctx =
        unsafe { Ctx::from_raw(raw.io, raw.state, b as &dyn Binding as *const dyn Binding) };
    match api::call(&mut ctx, name, args) {
        Ok(v) => reply(0, &json::encode(&v)),
        Err(e) => reply(1, &e.0),
    }
}

unsafe extern "C" fn host_log(ctx: *mut c_void, level: i32, text: *const u8, len: usize) {
    // SAFETY: as `host_call`
    let b = unsafe { &*(ctx as *const NativeBinding) };
    let text = unsafe { std::slice::from_raw_parts(text, len) };
    let text = String::from_utf8_lossy(text);
    let tag = b
        .raw
        .get()
        .map(|r| unsafe { (*r.state).tag.clone() })
        .unwrap_or_else(|| "[native]".into());
    match level {
        ..=0 => log::debug!("{tag} {text}"),
        1 => log::info!("{tag} {text}"),
        2 => log::warn!("{tag} {text}"),
        _ => log::error!("{tag} {text}"),
    }
}

/// One native plugin.
pub struct NativeHost {
    pub name: String,
    pub path: PathBuf,
    // (dropped in this order: the binding and the host before the library they point into)
    binding: Box<NativeBinding>,
    host: Box<Host>,
    state: Box<PluginState>,
    stop: Option<StopFn>,
    pub disabled: bool,
    _lib: libloading::Library,
}

/// A native library found, before it may load: its state holds what full access is for it.
pub struct WaitingNative {
    pub name: String,
    pub lib: PathBuf,
    pub state: Box<PluginState>,
}

impl WaitingNative {
    /// The library `lib` of plugin `name` (`key` in the trust file), with its question asked
    /// when the player has not answered yet.
    pub fn new(
        name: &str,
        key: &str,
        lib: &Path,
        folder: Option<PathBuf>,
        data_dir: PathBuf,
        hub: SharedHub,
    ) -> WaitingNative {
        let owner = crate::lua::next_owner();
        let mut state = PluginState::new(
            name,
            "Native plugin",
            "native",
            owner,
            hub,
            folder.clone(),
            data_dir,
        );
        state.process_entry = Some(lib.to_path_buf());
        state.consent = consent_for(key, lib, folder.as_deref(), true);
        decide(&mut state);
        WaitingNative {
            name: name.to_string(),
            lib: lib.to_path_buf(),
            state: Box::new(state),
        }
    }

    /// What became of the question: `granted`, `dev`, `asked`, `denied`, `refused`, `error`.
    pub fn status(&self) -> &'static str {
        self.state.consent.as_ref().map_or("", |c| c.status)
    }

    /// Looks for the player's answer: true when the library may load now.
    pub fn poll(&mut self, io: &mut dyn PluginIo) -> bool {
        settle(&mut self.state, io);
        if self.state.consent.as_ref().is_some_and(|c| c.restart) {
            decide(&mut self.state);
        }
        self.state.native
    }
}

impl NativeHost {
    /// Loads the library and starts it: only once the player allowed it (`w.state.native`).
    pub fn start(w: WaitingNative, io: &mut dyn PluginIo) -> Result<NativeHost, String> {
        let WaitingNative {
            name,
            lib: lib_path,
            mut state,
        } = w;
        let lib_path = lib_path.as_path();
        let name = name.as_str();
        if !state.native {
            return Err(format!(
                "a native plugin loads only with full access, which the player gives in the game or on the launcher's Plugins page ({})",
                state.consent.as_ref().map_or("", |c| c.status)
            ));
        }
        if let Some(c) = state.consent.as_mut() {
            c.restart = false;
        }
        // SAFETY: loading a library runs its initialisers: the player trusted this plugin
        let lib = unsafe { libloading::Library::new(lib_path) }
            .map_err(|e| format!("{}: {e}", lib_path.display()))?;
        // SAFETY: the exports' types are the interface's
        let (abi, start, callback, stop) = unsafe {
            let abi = lib
                .get::<AbiFn>(b"openomsi_native_abi\0")
                .map(|f| *f)
                .map_err(|_| "no openomsi_native_abi: not a native openOMSI plugin".to_string())?;
            let start = lib
                .get::<StartFn>(b"openomsi_native_start\0")
                .map(|f| *f)
                .map_err(|_| "no openomsi_native_start".to_string())?;
            let callback = lib
                .get::<CallbackFn>(b"openomsi_native_callback\0")
                .map(|f| *f)
                .ok();
            let stop = lib
                .get::<StopFn>(b"openomsi_native_stop\0")
                .map(|f| *f)
                .ok();
            (abi, start, callback, stop)
        };
        // SAFETY: as above
        let v = unsafe { abi() };
        if v != ABI {
            return Err(format!("made for native interface {v}, the game has {ABI}"));
        }
        let binding = Box::new(NativeBinding {
            raw: Cell::new(None),
            inside: Cell::new(0),
            pending: RefCell::new(VecDeque::new()),
            callback,
            host: Cell::new(std::ptr::null()),
            thread: std::thread::current().id(),
        });
        let host = Box::new(Host {
            abi: ABI,
            ctx: &*binding as *const NativeBinding as *mut c_void,
            call: host_call,
            log: host_log,
        });
        binding.host.set(&*host);
        let mut p = NativeHost {
            name: name.to_string(),
            path: lib_path.to_path_buf(),
            binding,
            host,
            state,
            stop,
            disabled: false,
            _lib: lib,
        };
        let r = p.with_ctx(io, |ctx, b| {
            let mut code = 0;
            // SAFETY: the library's export with its host
            b.run(|h| code = unsafe { start(h) });
            if code != 0 {
                return Err(CallError::new(format!(
                    "openomsi_native_start returned {code}"
                )));
            }
            runtime::start(ctx)
        });
        if let Err(e) = r {
            log::warn!("{} {}", p.state.tag, e.msg);
            io.message(
                &format!(
                    "Native plugin {} failed: {}",
                    p.name,
                    e.msg.lines().next().unwrap_or("")
                ),
                8.0,
            );
            p.with_ctx(io, |ctx, _| runtime::finish(ctx));
            return Err(format!("{} did not start", p.name));
        }
        Ok(p)
    }

    pub fn state(&self) -> &PluginState {
        &self.state
    }

    fn with_ctx<R>(
        &mut self,
        io: &mut dyn PluginIo,
        f: impl FnOnce(&mut Ctx<'_>, &NativeBinding) -> R,
    ) -> R {
        let io_ptr: *mut (dyn PluginIo + '_) = io;
        // SAFETY: the lifetime is erased only for the length of this call (as `WasmHost`)
        let io_ptr = unsafe {
            std::mem::transmute::<*mut (dyn PluginIo + '_), *mut (dyn PluginIo + 'static)>(io_ptr)
        };
        let raw = Raw {
            io: io_ptr,
            state: &mut *self.state,
        };
        let b: &NativeBinding = &self.binding;
        let before = b.raw.replace(Some(raw));
        // SAFETY: both live while `self` and `io` are borrowed here
        let mut ctx =
            unsafe { Ctx::from_raw(raw.io, raw.state, b as &dyn Binding as *const dyn Binding) };
        let r = f(&mut ctx, b);
        b.raw.set(before);
        r
    }

    pub fn frame(&mut self, io: &mut dyn PluginIo) {
        if self.disabled {
            return;
        }
        self.with_ctx(io, |ctx, _| runtime::frame(ctx));
        self.disabled = self.state.disabled;
    }

    pub fn hears(&self, event: &str) -> bool {
        !self.disabled && self.state.listens(event)
    }

    pub fn emit(&mut self, io: &mut dyn PluginIo, event: &str, args: Vec<Value>) {
        if self.disabled {
            return;
        }
        self.with_ctx(io, |ctx, _| runtime::emit_now(ctx, event, args));
        self.disabled = self.state.disabled;
    }

    /// The `stop` event, then the library's `openomsi_native_stop`.
    pub fn stop(&mut self, io: &mut dyn PluginIo) {
        let stop = self.stop;
        self.with_ctx(io, |ctx, b| {
            runtime::stop(ctx);
            if let Some(stop) = stop {
                // SAFETY: the library's export with its host
                b.run(|h| unsafe { stop(h) });
            }
        });
    }
}

impl Drop for NativeHost {
    fn drop(&mut self) {
        // (the host points into the binding; neither is used once the library is going)
        self.binding.host.set(std::ptr::null());
        let _ = &self.host;
    }
}
