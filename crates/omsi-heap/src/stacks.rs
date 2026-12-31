//! The call stacks blocks were asked for from, each kept once.

use std::backtrace::Backtrace;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, PoisonError};

const DEPTH: usize = 40;
const MOST: usize = 8000;
const TOLD: usize = 14;

struct Stack {
    frames: Vec<usize>,
    names: Backtrace,
}

#[derive(Default)]
struct Stacks {
    all: Vec<Stack>,
    by_frames: HashMap<Vec<usize>, u16>,
}

static STACKS: Mutex<Option<Stacks>> = Mutex::new(None);

fn stacks() -> MutexGuard<'static, Option<Stacks>> {
    STACKS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn forget() {
    *stacks() = None;
}

/// The number of the calling stack; `u16::MAX` once there are too many.
pub(crate) fn here() -> u16 {
    let mut frames = [std::ptr::null_mut(); DEPTH];
    let n = capture(&mut frames);
    let frames: Vec<usize> = frames[..n].iter().map(|f| *f as usize).collect();
    let mut guard = stacks();
    let s = guard.get_or_insert_default();
    if let Some(&n) = s.by_frames.get(&frames) {
        return n;
    }
    if s.all.len() >= MOST {
        return u16::MAX;
    }
    let n = s.all.len() as u16;
    s.by_frames.insert(frames.clone(), n);
    s.all.push(Stack {
        frames,
        names: Backtrace::force_capture(),
    });
    n
}

/// The functions of stack `n`, the innermost first; with them, on Windows, where they are in
/// the program (its symbols are a file of its own).
pub(crate) fn name(n: u16) -> String {
    let guard = stacks();
    let Some(s) = guard.as_ref().and_then(|s| s.all.get(n as usize)) else {
        return "many different places".into();
    };
    // (dots: the logs take `::b` for an address and strike it out)
    let names = own_names(&s.names.to_string())
        .join(" < ")
        .replace("::", ".");
    let places: Vec<String> = (s.frames.iter().take(DEPTH))
        .filter_map(|f| place(*f as *mut c_void))
        .collect();
    match (names.is_empty(), places.is_empty()) {
        (false, true) => names,
        (true, false) => places.join(" < "),
        (false, false) => format!("{names} [{}]", places.join(" ")),
        (true, true) => "unknown".into(),
    }
}

fn own_names(text: &str) -> Vec<&str> {
    const MACHINERY: &[&str] = &[
        "std::",
        "core::",
        "alloc::",
        "hashbrown::",
        "allocator_api2::",
        "omsi_heap::",
        "unknown>",
        "__",
        "start_thread",
        "clone",
    ];
    text.lines()
        .filter_map(|l| {
            let (n, name) = l.trim_start().split_once(": ")?;
            n.parse::<u32>().ok()?;
            let name = name.trim();
            Some(name.rsplit_once("::h").map_or(
                name,
                |(own, hash)| {
                    if hash.len() == 16 { own } else { name }
                },
            ))
        })
        .filter(|name| {
            let plain = name.trim_start_matches(['<', '&']);
            plain.contains("omsi_heap::tests")
                || !(plain.contains(" as alloc::")
                    || MACHINERY.iter().any(|m| plain.starts_with(m)))
        })
        .take(TOLD)
        .collect()
}

#[cfg(windows)]
fn capture(frames: &mut [*mut c_void]) -> usize {
    unsafe extern "system" {
        fn RtlCaptureStackBackTrace(
            skip: u32,
            most: u32,
            frames: *mut *mut c_void,
            hash: *mut u32,
        ) -> u16;
    }
    // SAFETY: room for as many frames as told
    unsafe {
        RtlCaptureStackBackTrace(
            0,
            frames.len() as u32,
            frames.as_mut_ptr(),
            std::ptr::null_mut(),
        ) as usize
    }
}

#[cfg(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos"))]
fn capture(frames: &mut [*mut c_void]) -> usize {
    unsafe extern "C" {
        fn backtrace(frames: *mut *mut c_void, most: i32) -> i32;
    }
    // SAFETY: room for as many frames as told
    unsafe { backtrace(frames.as_mut_ptr(), frames.len() as i32).max(0) as usize }
}

#[cfg(not(any(
    windows,
    all(target_os = "linux", target_env = "gnu"),
    target_os = "macos"
)))]
fn capture(_frames: &mut [*mut c_void]) -> usize {
    0
}

/// `openomsi.exe+0x1f2a`: the file's name only, never its folder.
#[cfg(windows)]
fn place(address: *mut c_void) -> Option<String> {
    const FROM_ADDRESS: u32 = 4;
    const UNCHANGED: u32 = 2;
    unsafe extern "system" {
        fn GetModuleHandleExW(flags: u32, address: *const c_void, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, path: *mut u16, most: u32) -> u32;
    }
    let mut module = std::ptr::null_mut();
    let mut path = [0u16; 512];
    // SAFETY: the address is only looked up; the path has the room told
    let n = unsafe {
        if GetModuleHandleExW(FROM_ADDRESS | UNCHANGED, address, &mut module) == 0 {
            return None;
        }
        GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) as usize
    };
    let path = String::from_utf16_lossy(&path[..n.min(path.len())]);
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    let offset = (address as usize).wrapping_sub(module as usize);
    Some(format!("{name}+{offset:#x}"))
}

#[cfg(not(windows))]
fn place(_address: *mut c_void) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_programs_own_functions_are_told() {
        let text = "   0: std::backtrace::Backtrace::force_capture\n   1: omsi_heap::follow::h0123456789abcdef\n             at /x/lib.rs:10\n   2: <alloc::vec::Vec<T> as core::clone::Clone>::clone\n   3: omsi_net::vars::Sender::tick::h0123456789abcdef\n   4: <unknown>\n   5: <u32 as alloc::vec::spec_from_elem::SpecFromElem>::from_elem\n   6: openomsi_game::run\n   7: clone3\n";
        assert_eq!(
            super::own_names(text),
            ["omsi_net::vars::Sender::tick", "openomsi_game::run"]
        );
    }
}
