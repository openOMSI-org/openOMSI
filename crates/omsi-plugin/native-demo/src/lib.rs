//! A native openOMSI plugin in Rust: full access, the whole plugin API by name, and the
//! machine's own files, threads and network as any program has them.
//!
//! Build it with `cargo build -p omsi-native-demo-plugin --release`, copy the library to the
//! plugins folder as `NativeDemo.native.dll` (`.so`, `.dylib`), and start the game: it asks the
//! player whether the plugin may load (or allow it on the launcher's Plugins page).

pub mod sdk;

use serde_json::json;
use std::cell::Cell;

thread_local! {
    static FRAMES: Cell<u32> = const { Cell::new(0) };
}

native_plugin!(|| {
    sdk::log("native demo started");
    // what a sandboxed plugin cannot do: read the system, run a command, use std directly
    let os = sdk::call("system.info", json!([]))
        .ok()
        .and_then(|v| v["os"].as_str().map(str::to_string))
        .unwrap_or_default();
    sdk::on("frame", move |_| {
        let _ = sdk::call("set_str", json!(["native_os", os.clone()]));
        let _ = sdk::call("set_var", json!(["native_pid", std::process::id()]));
        let n = FRAMES.with(|f| {
            f.set(f.get() + 1);
            f.get()
        });
        let _ = sdk::call("set_var", json!(["native_frames", n]));
    });
});
