//! A small SDK for native openOMSI plugins: the C interface of `omsi_plugin::native` as
//! safe Rust. Copy this file into a plugin, or use it as the model of a bigger one.
//!
//! ```ignore
//! mod sdk;
//! sdk::native_plugin!(|| {
//!     sdk::on("stop_arrive", |args| sdk::log(&format!("at {}", args[0])));
//!     sdk::every(1.0, || { let _ = sdk::call("message", serde_json::json!(["tick", 1])); });
//! });
//! ```

use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

pub type OutFn = unsafe extern "C" fn(*mut c_void, *const u8, usize);

/// What the game hands the plugin (`omsi_plugin::native::Host`).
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

pub const ABI: u32 = 1;

static HOST: AtomicPtr<Host> = AtomicPtr::new(std::ptr::null_mut());

type Callback = Box<dyn FnMut(Vec<Value>)>;

thread_local! {
    static CALLBACKS: RefCell<HashMap<u64, Callback>> = RefCell::new(HashMap::new());
    static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

#[doc(hidden)]
pub fn set_host(h: *const Host) {
    HOST.store(h as *mut Host, Ordering::Release);
}

unsafe extern "C" fn collect(user: *mut c_void, text: *const u8, len: usize) {
    // SAFETY: `user` is the String `call` passed, `text` the game's buffer for this call
    let out = unsafe { &mut *(user as *mut String) };
    let bytes = unsafe { std::slice::from_raw_parts(text, len) };
    out.push_str(&String::from_utf8_lossy(bytes));
}

/// Calls API function `name` (`"var"`, `"ui.set"`, `"http.fetch"`) with a JSON array of
/// arguments. Only from the game's calls into the plugin (its callbacks), on their thread.
pub fn call(name: &str, args: Value) -> Result<Value, String> {
    let h = HOST.load(Ordering::Acquire);
    if h.is_null() {
        return Err("the plugin is not started".into());
    }
    let args = if args.is_array() { args } else { json!([args]) };
    let text = args.to_string();
    let mut out = String::new();
    // SAFETY: the host the game started the plugin with; it outlives the plugin
    let code = unsafe {
        let h = &*h;
        (h.call)(
            h.ctx,
            name.as_ptr(),
            name.len(),
            text.as_ptr(),
            text.len(),
            collect,
            &mut out as *mut String as *mut c_void,
        )
    };
    if code == 0 {
        serde_json::from_str(&out).map_err(|e| e.to_string())
    } else {
        Err(out)
    }
}

/// A line in game.log (0 debug, 1 info, 2 warn, 3 error).
pub fn log_at(level: i32, text: &str) {
    let h = HOST.load(Ordering::Acquire);
    if !h.is_null() {
        // SAFETY: as `call`
        unsafe { ((*h).log)((*h).ctx, level, text.as_ptr(), text.len()) };
    }
}

pub fn log(text: &str) {
    log_at(1, text);
}

/// A function the game may call back: `{"$cb": id}` for an argument.
pub fn callback(f: impl FnMut(Vec<Value>) + 'static) -> Value {
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    CALLBACKS.with(|c| c.borrow_mut().insert(id, Box::new(f)));
    json!({ "$cb": id })
}

/// `omsi.on(event, f)`.
pub fn on(event: &str, f: impl FnMut(Vec<Value>) + 'static) {
    let _ = call("on", json!([event, callback(f)]));
}

/// `omsi.every(seconds, f)`.
pub fn every(seconds: f64, mut f: impl FnMut() + 'static) {
    let _ = call("every", json!([seconds, callback(move |_| f())]));
}

/// `omsi.after(seconds, f)`.
pub fn after(seconds: f64, f: impl FnOnce() + 'static) {
    let mut f = Some(f);
    let _ = call(
        "after",
        json!([
            seconds,
            callback(move |_| {
                if let Some(f) = f.take() {
                    f()
                }
            })
        ]),
    );
}

#[doc(hidden)]
pub fn dispatch(id: u64, args: &[u8]) {
    let args: Vec<Value> = serde_json::from_slice(args).unwrap_or_default();
    // (taken out while it runs: it may register more callbacks)
    let f = CALLBACKS.with(|c| c.borrow_mut().remove(&id));
    if let Some(mut f) = f {
        f(args);
        CALLBACKS.with(|c| {
            c.borrow_mut().entry(id).or_insert(f);
        });
    }
}

#[doc(hidden)]
pub fn reset() {
    CALLBACKS.with(|c| c.borrow_mut().clear());
    HOST.store(std::ptr::null_mut(), Ordering::Release);
}

/// The exports the game looks for, around the plugin's start function.
#[macro_export]
macro_rules! native_plugin {
    ($start:expr) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn openomsi_native_abi() -> u32 {
            $crate::sdk::ABI
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn openomsi_native_start(host: *const $crate::sdk::Host) -> i32 {
            $crate::sdk::set_host(host);
            let start: fn() = $start;
            match std::panic::catch_unwind(start) {
                Ok(()) => 0,
                Err(_) => 1,
            }
        }
        /// # Safety
        /// The game calls it with its host and a buffer of `len` bytes.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn openomsi_native_callback(
            host: *const $crate::sdk::Host,
            id: u64,
            args: *const u8,
            len: usize,
        ) {
            $crate::sdk::set_host(host);
            // SAFETY: the game's buffer for this call
            let args = unsafe { std::slice::from_raw_parts(args, len) };
            let _ = std::panic::catch_unwind(|| $crate::sdk::dispatch(id, args));
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn openomsi_native_stop(_host: *const $crate::sdk::Host) {
            $crate::sdk::reset();
        }
    };
}
