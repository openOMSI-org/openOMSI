//! Start-up: finding the OMSI 2 installation, the graphics instance, the build, the allocator and the console.

use super::*;

/// CPU seconds this process has used so far (all threads): on Windows from the system,
/// which has no `ps`; elsewhere from `ps`.
#[cfg(windows)]
pub(crate) fn process_cpu_seconds() -> Option<f64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut created, mut exited, mut kernel, mut user) = Default::default();
    // SAFETY: the pseudo handle of this process needs no closing; the four times are ours
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    // (in units of 100 ns)
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64;
    Some((ticks(kernel) + ticks(user)) / 1e7)
}

/// CPU seconds this process has used so far (all threads), from `ps`.
#[cfg(not(windows))]
pub(crate) fn process_cpu_seconds() -> Option<f64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "cputime=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // [[dd-]hh:]mm:ss.ss
    let (days, rest) = match text.trim().split_once('-') {
        Some((d, r)) => (d.parse::<f64>().ok()?, r.to_string()),
        None => (0.0, text.trim().to_string()),
    };
    let secs = rest.split(':').try_fold(0.0, |acc, part| {
        part.parse::<f64>().ok().map(|v| acc * 60.0 + v)
    })?;
    Some(days * 86400.0 + secs)
}

/// The CPU time the calling thread has used (s): what the frame's own work costs, whatever
/// else the machine runs meanwhile - wall-clock stage times grow with every other busy
/// program, a thread's CPU time hardly.
pub(crate) fn thread_cpu_seconds() -> Option<f64> {
    #[cfg(unix)]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `ts` is a valid timespec for the call to fill.
        if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) } == 0 {
            return Some(ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9);
        }
        None
    }
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        unsafe {
            GetThreadTimes(
                GetCurrentThread(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        }
        .ok()?;
        let ticks = |t: windows::Win32::Foundation::FILETIME| {
            ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64
        };
        Some((ticks(kernel) + ticks(user)) / 1e7)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// The instructions the process has retired (macOS): the work done, counted the same however
/// busy the machine is and whichever cores ran it - CPU times grow when other programs push
/// the game's threads onto the efficiency cores.
pub(crate) fn process_instructions() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a rusage_info_v4 for the call to fill, as RUSAGE_INFO_V4 says.
        let r = unsafe {
            libc::proc_pid_rusage(
                std::process::id() as i32,
                libc::RUSAGE_INFO_V4,
                &mut info as *mut _ as *mut libc::rusage_info_t,
            )
        };
        (r == 0).then_some(info.ri_instructions)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

pub(crate) fn shift_held_now(keys: &hashbrown::HashSet<KeyCode>) -> bool {
    keys.contains(&KeyCode::ShiftLeft) || keys.contains(&KeyCode::ShiftRight)
}

/// Does this folder look like an OMSI 2 installation?
pub(crate) fn is_omsi_root(p: &Path) -> bool {
    // a complete installation of the original game (openOMSI's own content folder has the
    // same layout, but it is a mod overlay, not the game)
    omsi_cfg::missing_original_essentials(p).is_empty()
}

/// Say that the game cannot start, where the player sees it: a dialog when there is no
/// terminal to print to (a double click, the launcher), and the log as always.
pub(crate) fn fatal_dialog(title: &str, text: &str) {
    log::error!("{title}: {text}");
    // started from a terminal (the message is right there) or by a test harness
    if std::io::IsTerminal::is_terminal(&std::io::stderr())
        || omsi_cfg::flags::OMSI_BACKGROUND.is_set()
    {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            "display alert \"{}\" message \"{}\" as critical",
            esc(title),
            esc(text)
        );
        let _ = std::process::Command::new("osascript")
            .arg("-e")
            .arg(script)
            .status();
    }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(
                hwnd: *mut core::ffi::c_void,
                text: *const u16,
                caption: *const u16,
                kind: u32,
            ) -> i32;
        }
        let wide = |s: &str| {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let (t, c) = (wide(text), wide(title));
        // MB_OK | MB_ICONERROR
        unsafe {
            MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x10);
        }
    }
}

/// openOMSI's own content folder: the folder of the game binary, laid out like an OMSI 2
/// installation (Vehicles, maps, Sceneryobjects ...). Mods live here; it is searched before
/// the original installation.
/// The `Inputs/keyboard.cfg` the game follows: the newer of `~/.openomsi/Inputs`' and the
/// content folder's once the launcher has saved key bindings, else the original installation's
/// (never written) - or, where that has none, its `keyboard_reset.cfg`, the standard keys OMSI
/// falls back to as well.
pub(crate) fn keyboard_cfg(root: &Path) -> PathBuf {
    omsi_cfg::input_in_use("keyboard.cfg").unwrap_or_else(|| omsi_cfg::original_keyboard_cfg(root))
}

/// The keys (scan codes without a modifier) the player's own `keyboard.cfg` (written by the
/// launcher) binds to something the original's does not bind to them: see `App::own_keys`.
pub(crate) fn own_keys(root: &Path) -> std::collections::HashSet<i32> {
    own_bindings(root, 0)
}

/// The keys held with `modifier` (a chord: `KEY_SHIFT` …) that the file in use binds otherwise than OMSI 2's
/// own assignment ([`crate::stock_keys::STOCK_KEYS`]): the player's own. Told apart from the
/// built-in list, not from the installation's file - a player who edited that file had
/// every change overridden by the game's conveniences (Z / X / C, Shift+number).
pub(crate) fn own_bindings(root: &Path, modifier: i32) -> std::collections::HashSet<i32> {
    own_bindings_in(&keyboard_cfg(root), modifier)
}

fn own_bindings_in(file: &Path, modifier: i32) -> std::collections::HashSet<i32> {
    let Ok(m) = omsi_content::KeyboardCfg::load(file) else {
        return Default::default();
    };
    let stock: std::collections::HashSet<(String, i32, i32)> = crate::stock_keys::STOCK_KEYS
        .iter()
        .map(|(a, k, md)| (a.to_ascii_lowercase(), *k, *md))
        .collect();
    m.vehicles
        .iter()
        .chain(m.game.iter())
        .filter(|b| {
            b.chord() == modifier
                && b.scan_code != 0
                && !stock.contains(&(b.action.to_ascii_lowercase(), b.scan_code, b.modifier))
        })
        .map(|b| b.scan_code)
        .collect()
}

pub(crate) use omsi_cfg::content_dir;

/// Where a save goes when the content folder takes none (`~/.openomsi/content`): a game
/// unpacked into Program Files, or a folder Windows' controlled folder access guards, said
/// "Could not save: access is denied (os error 5)" (#1673). The launcher lists the saves
/// there as well.
pub(crate) fn save_fallback_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".openomsi").join("content"))
}

/// Where the last working installation was remembered.
pub(crate) fn root_memo() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".openomsi-root"))
}

/// Find the OMSI 2 installation without being told where it is.
pub(crate) fn find_root() -> Option<PathBuf> {
    let mut first: Vec<PathBuf> = Vec::new();
    if let Some(p) = omsi_cfg::flags::OMSI_ROOT.os().map(PathBuf::from) {
        first.push(p);
    }
    if let Some(memo) = root_memo() {
        if let Ok(text) = std::fs::read_to_string(&memo) {
            first.push(PathBuf::from(text.trim()));
        }
    }
    // the folder the launcher was told about (Setup)
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        if let Ok(t) = std::fs::read_to_string(PathBuf::from(home).join(".openomsi/launcher.json"))
        {
            if let Some(r) = serde_json::from_str::<serde_json::Value>(&t)
                .ok()
                .and_then(|v| v.get("root").and_then(|r| r.as_str()).map(PathBuf::from))
            {
                first.push(r);
            }
        }
    }
    omsi_cfg::find_original_install(&first)
}

/// The game's instance. `setting` (the old "mX Graphics (Experimental)" switch) is kept in
/// the settings file but no longer read: mX is the game's only graphics library, on the
/// interface the settings choose (`graphics_instance`).
pub(crate) fn game_graphics_instance(_setting: bool) -> mx::Instance {
    graphics_instance()
}

/// mX's instance on the first graphics interface of `backend_order` with an adapter that is
/// not a software renderer (one with only a software renderer, or none, when nothing better is
/// there); the dedicated server's draws nothing.
pub(crate) fn graphics_instance() -> mx::Instance {
    if crate::server::SERVER_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        // the dedicated server draws nothing: mX's no-op device takes every call
        return mx::Instance::with_backends(mx::Backends::NOOP);
    }
    // (an interface whose only adapter is a software renderer - DirectX 12's "Microsoft
    // Basic Render Driver" on a chip without a DirectX 12 driver - comes after the others)
    let (mut software, mut last) = (None, None);
    for b in backend_order() {
        let instance = backend_instance(b);
        let adapters = instance.enumerate_adapters();
        if adapters.iter().any(|a| !is_software(&a.info())) {
            log::info!(
                "graphics: mX on {:?} ({})",
                b,
                adapters
                    .iter()
                    .map(|a| a.info().name)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            return instance;
        }
        if adapters.is_empty() {
            log::info!("graphics: no {b:?} adapter here");
            last = Some(instance);
        } else {
            log::info!(
                "graphics: {b:?} has only a software renderer ({})",
                adapters
                    .iter()
                    .map(|a| a.info().name)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            software.get_or_insert(instance);
        }
    }
    software.or(last).unwrap_or_else(mx::Instance::new)
}

/// A graphics interface to try: one of mX's backends, or its OpenGL ES one on ANGLE.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GraphicsApi {
    Native(mx::Backends),
    /// OpenGL ES on ANGLE's Direct3D 11 renderer (Windows only), for a chip whose OpenGL,
    /// Vulkan and DirectX 12 drivers are missing or broken (Intel HD Graphics 2000-4000, AMD
    /// Radeon HD 5000/6000): its DirectX 11 driver draws
    Angle,
}

impl GraphicsApi {
    /// mX's backend it draws on (ANGLE: the OpenGL one)
    fn backends(self) -> mx::Backends {
        match self {
            GraphicsApi::Native(b) => b,
            GraphicsApi::Angle => mx::Backends::GL,
        }
    }
}

// (the logs name a backend as before: `Backends(DX12)`)
impl std::fmt::Debug for GraphicsApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraphicsApi::Native(b) => b.fmt(f),
            GraphicsApi::Angle => f.write_str("ANGLE (DirectX 11)"),
        }
    }
}

/// Is ANGLE there to be tried: on Windows, with Google's `libEGL.dll` and `libGLESv2.dll`
/// next to the game (the package brings them; without them it is left out, with a line in
/// the log once).
fn angle_available() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        if !cfg!(windows) {
            return false;
        }
        let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf))
        else {
            return false;
        };
        let missing: Vec<&str> = ["libEGL.dll", "libGLESv2.dll"]
            .into_iter()
            .filter(|f| !dir.join(f).is_file())
            .collect();
        if !missing.is_empty() {
            log::info!(
                "graphics: ANGLE (DirectX 11) is not tried: no {} next to the game",
                missing.join(" or ")
            );
        }
        missing.is_empty()
    })
}

/// The graphics interfaces in the order they are tried: Metal on a Mac, an iPhone and an
/// iPad; on Windows DirectX
/// 12 first (the Windows drivers' best-kept path: on Vulkan they reset the device -
/// "the graphics device was lost" - far more often; with `auto` and a discrete AMD Radeon
/// or NVIDIA GeForce Vulkan first, see `vulkan_adapter`), then Vulkan, then OpenGL for a card
/// without either (a GeForce GT 530), then OpenGL ES on ANGLE over DirectX 11 when its DLLs
/// are there; elsewhere Vulkan, then OpenGL. Settings → Graphics API (`graphics_api`) or
/// OMSI_BACKEND=vulkan|dx12|gl|angle puts one first: a driver whose Vulkan misbehaves is
/// got round.
pub(crate) fn backend_order() -> Vec<GraphicsApi> {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        // (OMSI_BACKEND=vulkan on a Mac: mX's Vulkan through MoltenVK, the backend the
        // players on Windows, Linux and Android run, tried here before Metal)
        if cfg!(target_os = "macos") && omsi_cfg::flags::OMSI_BACKEND.var() == Some("vulkan") {
            return vec![
                GraphicsApi::Native(mx::Backends::VULKAN),
                GraphicsApi::Native(mx::Backends::METAL),
            ];
        }
        return vec![GraphicsApi::Native(mx::Backends::METAL)];
    }
    let settings = crate::settings::Settings::load();
    let chosen = omsi_cfg::flags::OMSI_BACKEND
        .var()
        .map(str::to_string)
        .unwrap_or(settings.graphics_api.clone());
    let wanted = if settings.vr_requested() {
        "dx12".to_owned()
    } else if let Some(t) = settings
        .temporal_upscaling()
        .filter(|_| omsi_cfg::flags::OMSI_BACKEND.var().is_none())
    {
        omsi_cfg::upscaler_files::first_api(
            &chosen,
            t.upscaler.as_str(),
            &omsi_cfg::upscaler_files::program_dir(),
        )
        .to_owned()
    } else {
        chosen
    };
    // (mX's OpenGL on Windows is OpenGL ES on ANGLE: `GraphicsApi::Angle`, after the others)
    // (Direct3D 11 after both: mX's bound tier, for a chip whose DirectX 12 and Vulkan drivers
    // are missing or broken; ANGLE, OpenGL ES over the same driver, after it)
    let native = if cfg!(windows) && vulkan_first(&wanted) {
        vec![mx::Backends::VULKAN, mx::Backends::DX12, mx::Backends::DX11]
    } else if cfg!(windows) {
        vec![mx::Backends::DX12, mx::Backends::VULKAN, mx::Backends::DX11]
    } else {
        vec![mx::Backends::VULKAN, mx::Backends::GL]
    };
    let mut all: Vec<GraphicsApi> = native.into_iter().map(GraphicsApi::Native).collect();
    if cfg!(windows) && angle_available() {
        all.push(GraphicsApi::Angle);
    }
    let first = match wanted.trim().to_ascii_lowercase().as_str() {
        "vulkan" => Some(GraphicsApi::Native(mx::Backends::VULKAN)),
        "dx12" | "directx" | "d3d12" if cfg!(windows) => {
            Some(GraphicsApi::Native(mx::Backends::DX12))
        }
        "dx11" | "d3d11" if cfg!(windows) => Some(GraphicsApi::Native(mx::Backends::DX11)),
        "gl" | "opengl" | "gles" | "angle" if cfg!(windows) => all
            .contains(&GraphicsApi::Angle)
            .then_some(GraphicsApi::Angle),
        "gl" | "opengl" | "gles" => Some(GraphicsApi::Native(mx::Backends::GL)),
        _ => None,
    };
    // (the one asked for first, the others after it: a machine without it still starts)
    first
        .into_iter()
        .chain(all.into_iter().filter(|b| Some(*b) != first))
        .collect()
}

static VULKAN_FIRST: std::sync::OnceLock<Option<(u32, u32)>> = std::sync::OnceLock::new();

fn vulkan_first(wanted: &str) -> bool {
    VULKAN_FIRST
        .get_or_init(|| {
            if !auto_api(wanted) {
                return None;
            }
            let dx12 = GraphicsApi::Native(mx::Backends::DX12);
            let adapters: Vec<_> = backend_instance(dx12)
                .enumerate_adapters()
                .iter()
                .map(|a| a.info())
                .map(|i| (i.device_type, i.vendor, i.device))
                .collect();
            let mark = vulkan_lost_path().and_then(|p| std::fs::read_to_string(p).ok());
            let chosen = vulkan_adapter(wanted, mark.as_deref(), &adapters);
            if chosen.is_none()
                && mark.is_some()
                && vulkan_adapter(wanted, None, &adapters).is_some()
            {
                log::info!(
                    "graphics: Auto keeps to DirectX 12, a device was lost on Vulkan here ({})",
                    mark.as_deref().unwrap_or_default().trim()
                );
            }
            chosen
        })
        .is_some()
}

fn auto_api(wanted: &str) -> bool {
    matches!(wanted.trim().to_ascii_lowercase().as_str(), "" | "auto")
}

fn vulkan_adapter(
    wanted: &str,
    lost_mark: Option<&str>,
    adapters: &[(mx::DeviceType, u32, u32)],
) -> Option<(u32, u32)> {
    let (_, vendor, device) = *adapters
        .iter()
        .find(|a| a.0 == mx::DeviceType::DiscreteGpu)?;
    let lost = lost_mark.is_some_and(|m| m.trim() == vulkan_lost_mark(vendor, device));
    // (a discrete NVIDIA card too: since mX reads every resource from its heap (0.3.58) its
    // Direct3D 12 path draws an RTX at about half the frame rate of its Vulkan one at the same
    // spot, #4343, and the devices lost with mX on NVIDIA were lost on Direct3D 12, #4157 and
    // #4166. A device lost on Vulkan sends Auto back to Direct3D 12 here, as for a Radeon.)
    (auto_api(wanted) && matches!(vendor, 0x1002 | 0x10de) && !lost).then_some((vendor, device))
}

fn vulkan_lost_mark(vendor: u32, device: u32) -> String {
    format!("{}|{vendor:04x}-{device:04x}", omsi_platform::VERSION)
}

pub(crate) fn mark_vulkan_lost() {
    let (Some(Some((vendor, device))), Some(p)) = (VULKAN_FIRST.get(), vulkan_lost_path()) else {
        return;
    };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, vulkan_lost_mark(*vendor, *device));
}

fn vulkan_pin_after(
    pin: Option<(u32, u32)>,
    mut made: impl Iterator<Item = Option<GraphicsApi>>,
) -> Option<(u32, u32)> {
    pin.filter(|_| !made.any(|b| b == Some(GraphicsApi::Native(mx::Backends::DX12))))
}

fn vulkan_passed_over(
    pin: Option<(u32, u32)>,
    backend: mx::Backend,
    vendor: u32,
    device: u32,
) -> bool {
    backend == mx::Backend::Vulkan && pin.is_some_and(|p| p != (vendor, device))
}

fn vulkan_lost_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".openomsi").join("vulkan-lost"))
}

/// A renderer in software on the processor (wgpu calls it a CPU adapter: WARP, llvmpipe,
/// SwiftShader).
fn is_software(info: &mx::AdapterInfo) -> bool {
    software_adapter(&info.name, info.device_type)
}

fn software_adapter(name: &str, device_type: mx::DeviceType) -> bool {
    device_type == mx::DeviceType::Cpu
        || name.contains("Microsoft Basic Render Driver")
        || name.contains("llvmpipe")
}

fn backend_instance(api: GraphicsApi) -> mx::Instance {
    if api == GraphicsApi::Angle {
        return omsi_render::angle::instance();
    }
    mx::Instance::with_backends(api.backends())
}

/// The adapters a window's renderer is tried on, in turn: on `instance` if it can, else on
/// the next graphics interface and adapter that can (`instance` then becomes that one's).
/// Laptops with a GeForce GT or GTX beside the processor's graphics listed a Vulkan adapter
/// whose device then could not be opened (an old driver, the switchable graphics), or whose
/// opening took wgpu down: the game and the launcher ended before their window showed
/// anything. Now each adapter that can show the window is tried in turn - the card, then the
/// processor's graphics - on Vulkan, DirectX 12 and OpenGL, and only when none opens is the
/// game given up, saying so. (Where the last try stands is kept: a renderer whose pipelines
/// then fail to build is followed by the next adapter.)
struct Opener {
    window: std::sync::Arc<winit::window::Window>,
    options: omsi_render::RenderOptions,
    failures: Vec<String>,
    // The instance made for the settings' interface first, then every interface in turn -
    // each made only when the ones before it could not draw. Made all at once, a Windows
    // machine drawing on DirectX 12 loaded the Vulkan loader and its layers (Optimus,
    // overlays) and made an OpenGL context for nothing, and when those were dropped right
    // after the renderer was made, the game and the launcher went down ("[Vulkan Loader]
    // vkDestroyFramebuffer: Invalid device", #1058, #1044) or hung (#746).
    // A software renderer (DirectX 12's "Microsoft Basic Render Driver", llvmpipe) only
    // when no graphics chip opens on any interface: an Intel HD 2500 has no DirectX 12
    // driver, DirectX 12 listed that renderer alone, and the game "started" on it at a
    // frame every few seconds instead of on the chip's OpenGL (#770).
    made: Vec<(Option<GraphicsApi>, mx::Instance)>,
    order: std::vec::IntoIter<GraphicsApi>,
    no_surface: Vec<usize>,
    /// The round (graphics chips, then software renderers) and the instance in it.
    software_round: bool,
    k: usize,
    /// The Radeon or GeForce Auto opens Vulkan on: the other Vulkan adapters wait until DirectX 12 was
    /// tried too.
    vulkan_pin: Option<(u32, u32)>,
}

impl Opener {
    fn new(
        instance: &mx::Instance,
        window: &std::sync::Arc<winit::window::Window>,
        options: omsi_render::RenderOptions,
    ) -> Opener {
        Opener {
            window: window.clone(),
            options,
            failures: Vec::new(),
            made: vec![(None, instance.clone())],
            order: backend_order().into_iter(),
            no_surface: Vec::new(),
            software_round: false,
            k: 0,
            vulkan_pin: VULKAN_FIRST.get().copied().flatten(),
        }
    }

    /// The next adapter whose graphics device opens, the device, its name and its instance.
    fn next(&mut self) -> Option<(omsi_render::Opened, String, mx::Instance)> {
        loop {
            if self.k == self.made.len() {
                let pin = vulkan_pin_after(self.vulkan_pin, self.made.iter().map(|m| m.0));
                if pin != self.vulkan_pin {
                    self.vulkan_pin = pin;
                    self.k = 0;
                    continue;
                }
                match self.order.next() {
                    Some(b) => {
                        log::info!("graphics: trying {b:?}");
                        self.made.push((Some(b), backend_instance(b)));
                    }
                    // (a software renderer under mX - WARP, llvmpipe - drew the game at three
                    // or four frames a second: a computer can draw on wgpu instead, see
                    // `hand_over_to_wgpu`, and only a phone or `OMSI_MX_SOFTWARE` goes on)
                    None if !self.software_round && software_allowed() => {
                        self.software_round = true;
                        self.k = 0;
                        continue;
                    }
                    None => return None,
                }
            }
            let (b, inst) = self.made[self.k].clone();
            if self.no_surface.contains(&self.k) {
                self.k += 1;
                continue;
            }
            let surface = match omsi_render::create_surface(&inst, &self.window) {
                Ok(s) => s,
                Err(e) => {
                    self.failures.push(format!(
                        "{}: no surface ({e})",
                        b.map(|b| format!("{b:?}"))
                            .unwrap_or_else(|| "first choice".into())
                    ));
                    self.no_surface.push(self.k);
                    self.k += 1;
                    continue;
                }
            };
            for adapter in Renderer::adapters_for(&inst, &surface) {
                let info = adapter.info();
                if is_software(&info) != self.software_round {
                    continue;
                }
                if vulkan_passed_over(self.vulkan_pin, info.backend, info.vendor, info.device) {
                    continue;
                }
                let what = format!("{} ({:?})", info.name, info.backend);
                if self.failures.iter().any(|f| f.starts_with(&what)) {
                    continue;
                }
                if self.software_round {
                    log::warn!(
                        "graphics: no graphics chip could be opened; trying the software renderer {what} (a few frames a second at best)"
                    );
                }
                match omsi_render::catch(|| {
                    pollster::block_on(Renderer::open_on(
                        adapter,
                        Some(&surface),
                        None,
                        self.options,
                    ))
                }) {
                    // (the same instance is looked at again after a renderer that then failed
                    // to build: its next adapter, the failed one being in `failures`)
                    Some(Ok(o)) => return Some((o, what, inst)),
                    Some(Err(e)) => {
                        log::warn!("graphics: {what} could not be opened: {e:#}");
                        self.failures.push(format!("{what}: {e:#}"));
                    }
                    None => {
                        log::warn!("graphics: {what} failed while being opened");
                        self.failures
                            .push(format!("{what}: failed while being opened"));
                    }
                }
            }
            self.k += 1;
        }
    }

    fn give_up(&self) -> anyhow::Error {
        let why = if self.failures.is_empty() {
            "no graphics chip opened".to_string()
        } else {
            self.failures.join("; ")
        };
        hand_over_to_wgpu(&why);
        anyhow!(
            "no graphics device could be opened ({}); updating the graphics driver usually helps",
            if self.failures.is_empty() {
                "no adapter can show a window".to_string()
            } else {
                self.failures.join("; ")
            }
        )
    }
}

/// A window's renderer on its way: the graphics device is open, and the window can be drawn
/// into with it (a first picture, the launcher's interface) while the ~110 pipelines are
/// built on a worker. They took seconds on the main thread before the first picture - 8 s on
/// DirectX 12, a phone's first start half a minute - and a window shown meanwhile stood
/// blank: white where Windows had made it smaller first, a phone's wallpaper behind it.
pub(crate) struct RendererStart {
    /// What the window is drawn with meanwhile: the device, its queue, the renderer's format.
    pub device: mx::Device,
    pub queue: mx::Queue,
    pub format: mx::TextureFormat,
    building: Option<std::thread::JoinHandle<Option<Result<Renderer>>>>,
    built: Option<Result<Renderer>>,
    what: String,
    opener: Opener,
}

/// The stack of the thread the pipelines are built on: the shader translation recurses
/// deeply on big shaders (the main thread's 1 MB on Windows was not always enough on ANGLE).
const BUILD_STACK: usize = 32 << 20;

/// The pipelines are what the window waits for: built at the main thread's priority. On
/// macOS a new thread's default quality of service had Metal's shader compiler serve it
/// several times slower than the main thread it was built on before (0.7 s became 5-9 s for
/// the game's renderer, with every shader in Metal's cache).
fn as_urgent_as_the_main_thread() {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
        }
        const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
        // SAFETY: plain call on the current thread with valid constants
        unsafe {
            pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
        }
    }
}

/// Whether mX may draw on a software renderer: on a phone (it has nothing else), or with
/// `OMSI_MX_SOFTWARE` (tests and checks on machines without a graphics chip).
fn software_allowed() -> bool {
    cfg!(any(target_os = "android", target_os = "ios"))
        || omsi_cfg::flags::OMSI_MX_SOFTWARE.is_set()
}

/// mX could not draw on this computer (no graphics chip opened on any of its interfaces, or
/// only a software renderer did): the same program again, with the same arguments, on wgpu
/// (`OMSI_MX=off` for that run - the setting stays as the player left it). Returns only when
/// that could not be done (a phone, `OMSI_MX=off` already, the program not found again).
pub(crate) fn hand_over_to_wgpu(why: &str) {
    if cfg!(any(target_os = "android", target_os = "ios"))
        || omsi_cfg::flags::OMSI_MX.var().is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            )
        })
    {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    log::warn!(
        "graphics: mX could not draw on this computer ({why}); the game starts again on wgpu"
    );
    let mut cmd = std::process::Command::new(exe);
    cmd.args(std::env::args_os().skip(1)).env("OMSI_MX", "off");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // (the same process: the launcher keeps the pid it knows)
        let err = cmd.exec();
        log::warn!("graphics: could not start again on wgpu: {err}");
    }
    #[cfg(not(unix))]
    match cmd.spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => log::warn!("graphics: could not start again on wgpu: {e}"),
    }
}

impl RendererStart {
    /// The graphics device for `window`, on `instance` or the next interface and adapter that
    /// can (`instance` then becomes that one's, see `Opener`); its pipelines are
    /// being built from here on.
    pub(crate) fn begin(
        instance: &mut mx::Instance,
        window: &std::sync::Arc<winit::window::Window>,
        options: omsi_render::RenderOptions,
    ) -> Result<RendererStart> {
        let mut opener = Opener::new(instance, window, options);
        let Some((opened, what, inst)) = opener.next() else {
            return Err(opener.give_up());
        };
        *instance = inst;
        let (device, queue, format) = (
            opened.device().clone(),
            opened.queue().clone(),
            opened.format(),
        );
        let mut start = RendererStart {
            device,
            queue,
            format,
            building: None,
            built: None,
            what,
            opener,
        };
        // ANGLE's window takes its sRGB pictures encoded by the renderer (`SrgbEncode`), and
        // its pipelines are compiled on a thread of its own already: built on the spot.
        let angle = opened.adapter_info().backend == mx::Backend::Gl
            && opened.adapter_info().name.contains("ANGLE");
        if angle {
            start.built = Some(
                omsi_render::catch(|| pollster::block_on(opened.finish()))
                    .unwrap_or_else(|| Err(anyhow!("failed while its pipelines were built"))),
            );
            return Ok(start);
        }
        let spawned = std::thread::Builder::new()
            .name("renderer pipelines".into())
            .stack_size(BUILD_STACK)
            .spawn(move || {
                as_urgent_as_the_main_thread();
                omsi_render::catch(|| pollster::block_on(opened.finish()))
            });
        match spawned {
            Ok(h) => start.building = Some(h),
            Err(e) => start.built = Some(Err(anyhow!("no thread for the pipelines: {e}"))),
        }
        Ok(start)
    }

    /// Whether the window can be drawn into before the renderer is there (not on ANGLE).
    pub(crate) fn early(&self) -> bool {
        self.building.is_some()
    }

    /// The pipelines are built (or their build failed): `wait` returns at once.
    pub(crate) fn is_done(&self) -> bool {
        self.building.as_ref().is_none_or(|h| h.is_finished())
    }

    /// The renderer, once its pipelines are built. A build that failed is followed by the
    /// next adapter and interface, as before (on this thread: the
    /// window keeps the picture it has meanwhile); its renderer is then on another device
    /// than `device`.
    pub(crate) fn wait(mut self, instance: &mut mx::Instance) -> Result<Renderer> {
        let mut built = match (self.built.take(), self.building.take()) {
            (Some(b), _) => b,
            (None, Some(h)) => h
                .join()
                .ok()
                .flatten()
                .unwrap_or_else(|| Err(anyhow!("failed while its pipelines were built"))),
            (None, None) => Err(anyhow!("renderer pipelines: not built")),
        };
        loop {
            match built {
                Ok(r) => {
                    if !self.opener.failures.is_empty() {
                        log::warn!(
                            "graphics: drawing on {}; before it {}",
                            self.what,
                            self.opener.failures.join("; ")
                        );
                    }
                    return Ok(r);
                }
                Err(e) => {
                    log::warn!("graphics: {} could not be opened: {e:#}", self.what);
                    self.opener.failures.push(format!("{}: {e:#}", self.what));
                }
            }
            let Some((opened, what, inst)) = self.opener.next() else {
                return Err(self.opener.give_up());
            };
            *instance = inst;
            self.what = what;
            built = omsi_render::catch(|| pollster::block_on(opened.finish()))
                .unwrap_or_else(|| Err(anyhow!("failed while its pipelines were built")));
        }
    }
}

/// A picture of `color` alone into `surface`, shown (no pipeline needed: a clear). False when
/// the window gave no picture to draw into (hidden, covered, being resized); None when the
/// device failed on it. While the pipelines are built on their thread, the device may be lost
/// there (Direct3D 12 removed it): the main thread's next command list on it panicked outside
/// any guard and ended the game, where the build's own failure went on to the next interface.
pub(crate) fn present_clear(
    surface: &mut SurfaceState<'_>,
    device: &mx::Device,
    queue: &mx::Queue,
    window: &winit::window::Window,
    color: mx::Color,
) -> Option<bool> {
    if device.is_lost() {
        return None;
    }
    // (lost between the look and the command list: caught all the same)
    omsi_render::catch(|| present_clear_on(surface, device, queue, window, color))
}

fn present_clear_on(
    surface: &mut SurfaceState<'_>,
    device: &mx::Device,
    queue: &mx::Queue,
    window: &winit::window::Window,
    color: mx::Color,
) -> bool {
    let frame = match surface.acquire() {
        mx::CurrentSurfaceTexture::Success(f) | mx::CurrentSurfaceTexture::Suboptimal(f) => f,
        mx::CurrentSurfaceTexture::Outdated | mx::CurrentSurfaceTexture::Lost => {
            let size = crate::platform::surface_size(window);
            surface.resize_on(device, size.width, size.height);
            return false;
        }
        _ => return false,
    };
    let view = frame
        .texture
        .create_view(&Default::default())
        .expect("mX: a texture view");
    let mut enc = device.create_command_encoder(Some("first picture"));
    drop(enc.begin_render_pass(&mx::RenderPassDescriptor {
        label: Some("first picture"),
        color_attachments: &[Some(mx::RenderPassColorAttachment {
            view: &view,
            resolve_target: None,
            ops: mx::Operations {
                load: mx::LoadOp::Clear(color),
                store: mx::StoreOp::Store,
            },
        })],
        ..Default::default()
    }));
    queue.submit([enc.finish()]);
    window.pre_present_notify();
    frame.present();
    true
}

/// Tell the player why the game cannot go on, also where there is no window yet (a message
/// box on Windows, the desktop's own message dialog on Linux; the log and the terminal
/// everywhere).
pub(crate) fn fatal_message(text: &str) {
    log::error!("{text}");
    eprintln!("openOMSI: {text}");
    #[cfg(target_os = "linux")]
    linux_message(text);
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::PCWSTR;
        let wide = |s: &str| {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let (t, c) = (wide(text), wide("openOMSI"));
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(t.as_ptr()),
                PCWSTR(c.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

/// Linux: the message in a dialog of the desktop (zenity on GNOME and SteamOS, kdialog on
/// KDE, xmessage as the last resort) - started from a file manager or Steam nobody sees the
/// terminal (#2458: a Steam Deck without WebKitGTK just did nothing). Not without a desktop,
/// nor in a background run.
#[cfg(target_os = "linux")]
fn linux_message(text: &str) {
    let desktop =
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some();
    if !desktop || std::env::var_os("OMSI_BACKGROUND").is_some_and(|v| !v.is_empty() && v != "0") {
        return;
    }
    let tries: [(&str, Vec<&str>); 3] = [
        (
            "zenity",
            vec![
                "--error",
                "--title=openOMSI",
                "--width=520",
                "--no-markup",
                "--text",
                text,
            ],
        ),
        ("kdialog", vec!["--title", "openOMSI", "--error", text]),
        ("xmessage", vec!["-center", text]),
    ];
    for (program, args) in tries {
        // (the first one that is there; it returns when the player closed it)
        if std::process::Command::new(program)
            .args(&args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok()
        {
            return;
        }
    }
}

/// The commit this binary was built from, so a log or a screenshot says which version is
/// running, and the release version (both stamped by omsi-platform's `build.rs`).
pub use omsi_platform::{BUILD, VERSION};

/// A window of `w` x `h` points made to fit the screen it opens on, and placed in its
/// middle: 1600 x 900 points at 125 % are 2000 x 1125 pixels, wider than a 1920 screen, and
/// the window opened partly off it (#771). Where the system tells no screen (Wayland), the
/// size as asked and no place.
/// The game runs inside gamescope (a Steam Deck's Gaming Mode, a Steam Machine): one
/// window, shown over the whole screen.
pub(crate) fn under_gamescope() -> bool {
    std::env::var_os("GAMESCOPE_WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_CURRENT_DESKTOP")
            .is_ok_and(|d| d.to_ascii_lowercase().contains("gamescope"))
}

/// The screen the game opens on: the one the launcher stands on (`OMSI_SCREEN_AT`, the
/// launcher's middle), else the main one (#1959: it always opened on the main screen).
pub(crate) fn home_monitor(
    event_loop: &winit::event_loop::ActiveEventLoop,
) -> Option<winit::monitor::MonitorHandle> {
    let at = omsi_cfg::flags::OMSI_SCREEN_AT.var().and_then(|v| {
        let (x, y) = v.split_once(',')?;
        Some((x.trim().parse::<i32>().ok()?, y.trim().parse::<i32>().ok()?))
    });
    at.and_then(|(x, y)| {
        event_loop.available_monitors().find(|m| {
            let (p, s) = (m.position(), m.size());
            x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
        })
    })
    .or_else(|| event_loop.primary_monitor())
    .or_else(|| event_loop.available_monitors().next())
}

pub(crate) fn fit_window(
    event_loop: &winit::event_loop::ActiveEventLoop,
    w: f64,
    h: f64,
) -> (
    winit::dpi::LogicalSize<f64>,
    Option<winit::dpi::PhysicalPosition<i32>>,
) {
    let Some(m) = home_monitor(event_loop) else {
        return (winit::dpi::LogicalSize::new(w, h), None);
    };
    let (screen, scale) = (m.size(), m.scale_factor().max(0.5));
    let ((lw, lh), (x, y)) = fit_rect((w, h), (screen.width as f64, screen.height as f64), scale);
    let at = winit::dpi::PhysicalPosition::new(m.position().x + x, m.position().y + y);
    (winit::dpi::LogicalSize::new(lw, lh), Some(at))
}

/// `want` points fitted into a screen of `screen` pixels at `scale` (the size kept to 90 %
/// of its width and 85 % of its height - a title bar and a task bar take some - with the
/// shape kept), and where it starts for the screen's middle (pixels).
pub(crate) fn fit_rect(
    want: (f64, f64),
    screen: (f64, f64),
    scale: f64,
) -> ((f64, f64), (i32, i32)) {
    let (sw, sh) = (screen.0 / scale, screen.1 / scale);
    let k = (sw * 0.9 / want.0).min(sh * 0.85 / want.1).min(1.0);
    let (w, h) = ((want.0 * k).round(), (want.1 * k).round());
    let x = ((screen.0 - w * scale) * 0.5).max(0.0) as i32;
    // (a little above the middle: the title bar sits over the window's top)
    let y = ((screen.1 - h * scale) * 0.4).max(0.0) as i32;
    ((w, h), (x, y))
}

/// The application icon for the window (Windows and Linux; macOS takes the bundle's).
pub(crate) fn window_icon() -> Option<winit::window::Icon> {
    static PNG: &[u8] = include_bytes!("../../../assets/icons/app/openomsi-256.png");
    let img = image::load_from_memory(PNG).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    winit::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

/// What a session's settings and arguments ask for of its look and of the world's loading,
/// worked out once at its start (`make_app`; the launcher's showroom from the settings
/// alone) and carried in its `Args` to what draws the sky, opens the renderer and opens the
/// world (`World::settings`). (A field, not statics: a second drive in the same process
/// starts from its own.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SessionSettings {
    /// Enhanced+ (ray tracing) asked for by `--enhanced-plus` or OMSI_ENHANCED_PLUS=1
    /// whatever the settings say (see `Settings::render_options`).
    pub(crate) enhanced_plus: bool,
    /// Enhanced graphics, and the Vanilla graphics (see `scene::host::GraphicsKind`).
    pub(crate) enhanced: bool,
    pub(crate) classic: bool,
    /// The `clouds` setting: clouds in the sky (off: a clear sky whatever the weather says).
    pub(crate) clouds: bool,
    /// The scenery's own sounds' volume, the mirrors' picture size and the rain's quality
    /// (see `scene::host::SceneSettings`).
    pub(crate) sound_scenery: f32,
    pub(crate) mirror_size: u32,
    pub(crate) rain_quality: u8,
}

impl Default for SessionSettings {
    fn default() -> SessionSettings {
        SessionSettings {
            enhanced_plus: false,
            enhanced: false,
            classic: false,
            clouds: true,
            sound_scenery: 1.0,
            mirror_size: 256,
            rain_quality: 2,
        }
    }
}

impl SessionSettings {
    /// A game session's: the settings, the arguments and the switches.
    pub(crate) fn for_session(
        settings: &crate::settings::Settings,
        args: &crate::Args,
    ) -> SessionSettings {
        let plus = args.enhanced_plus || omsi_cfg::flags::OMSI_ENHANCED_PLUS.is_set();
        let enhanced =
            settings.enhanced || args.enhanced || plus || omsi_cfg::flags::OMSI_ENHANCED.is_set();
        omsi_scene::road_snow::choose(settings.road_snow);
        SessionSettings {
            enhanced_plus: plus,
            enhanced,
            classic: omsi_scene::road_snow::picture_classic(settings.classic() && !enhanced),
            clouds: SessionSettings::clouds_of(settings),
            sound_scenery: settings.vol_scenery,
            mirror_size: settings.mirror_size,
            rain_quality: crate::rain::quality_of(&settings.rain_quality),
        }
    }

    /// The launcher's showroom: drawn the way the game will be, from the settings.
    pub(crate) fn for_showroom(settings: &crate::settings::Settings) -> SessionSettings {
        SessionSettings {
            enhanced_plus: false,
            enhanced: settings.enhanced || omsi_cfg::flags::OMSI_ENHANCED.is_set(),
            classic: settings.classic(),
            clouds: SessionSettings::clouds_of(settings),
            // (the world's: as a world opens without the game)
            ..SessionSettings::default()
        }
    }

    fn clouds_of(settings: &crate::settings::Settings) -> bool {
        settings.clouds && !omsi_cfg::flags::OMSI_NO_CLOUDS.is_set()
    }

    /// The renderer's options: the settings', with ray tracing when Enhanced+ is asked for
    /// whatever they say.
    pub(crate) fn render_options(
        &self,
        settings: &crate::settings::Settings,
    ) -> omsi_render::RenderOptions {
        let o = settings.render_options();
        omsi_render::RenderOptions {
            ray_tracing: o.ray_tracing || self.enhanced_plus,
            no_enhanced: o.no_enhanced && !self.enhanced,
            ..o
        }
    }

    /// The world's settings from these (see `scene::host::SceneSettings`).
    pub(crate) fn apply_to(&self, world: &crate::scene::World) {
        world.settings.set_sound_scenery(self.sound_scenery);
        world.settings.set_mirror_size(self.mirror_size);
        world.settings.set_rain_quality(self.rain_quality);
    }

    /// The scene's graphics kind (Vanilla before Enhanced, as the showroom may ask both).
    pub(crate) fn graphics(&self) -> crate::scene::host::GraphicsKind {
        use crate::scene::host::GraphicsKind;
        if self.classic {
            GraphicsKind::Classic
        } else if self.enhanced {
            GraphicsKind::Enhanced
        } else {
            GraphicsKind::VanillaPlus
        }
    }
}

/// The game's settings a world reads as it opens (see `scene::host::OpenSettings`), from the
/// settings file at that moment.
pub(crate) fn install_scene_settings() {
    crate::scene::host::install_open_settings(|| crate::scene::host::OpenSettings {
        max_parked: crate::settings::Settings::load().ai_max_parked as i64,
    });
}

/// macOS's allocator keeps freed large blocks for reuse, and they count as the game's
/// memory: after loading and unloading tiles it held more than half a gigabyte of them, and
/// `malloc_zone_pressure_relief` does not give them back. `MallocLargeCache=0` (read when
/// the process starts) returns them at once, so the game starts itself again with it, in
/// the same process (exec keeps the pid the launcher knows). `OMSI_KEEP_ALLOCATOR=1` skips it.
#[cfg(target_os = "macos")]
pub(crate) fn restart_with_allocator_settings() {
    use std::os::unix::process::CommandExt;
    if std::env::var_os("MallocLargeCache").is_some()
        || omsi_cfg::flags::OMSI_KEEP_ALLOCATOR.is_set()
    {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let err = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env("MallocLargeCache", "0")
        .exec();
    // only comes back when the exec failed: go on as we are
    eprintln!("could not restart with MallocLargeCache=0: {err}");
}

/// A Windows GUI program has no console; when it was started from one (cmd, PowerShell)
/// the log and --help still belong there, unless its output was sent to a file or a pipe
/// (`openomsi.exe ... > game.log 2>&1`): attached, the log went to the console instead and
/// the file stayed empty.
#[cfg(windows)]
pub(crate) fn attach_parent_console() {
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(which: u32) -> isize;
        fn GetFileType(file: isize) -> u32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const FILE_TYPE_DISK: u32 = 1;
    const FILE_TYPE_PIPE: u32 = 3;
    // AttachConsole fails harmlessly when there is no parent console (a double click, the
    // launcher, whose redirected log file stays the output)
    // SAFETY: plain Win32 calls on this process's own standard handle
    unsafe {
        let err = GetStdHandle(STD_ERROR_HANDLE);
        if err != 0 && err != -1 && matches!(GetFileType(err), FILE_TYPE_DISK | FILE_TYPE_PIPE) {
            return;
        }
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(test)]
mod own_key_tests {
    /// OMSI's own file as it comes has no key of the player's own.
    #[test]
    fn the_stock_file_has_none_of_the_players() {
        let root = std::path::Path::new("../../../OMSI 2 Original");
        if !root.join("Inputs/keyboard.cfg").exists() {
            return;
        }
        let stock = omsi_cfg::original_keyboard_cfg(root);
        assert!(super::own_bindings_in(&stock, 0).is_empty());
        assert!(super::own_bindings_in(&stock, omsi_content::input::KEY_SHIFT).is_empty());
    }
}

#[cfg(test)]
mod window_tests {
    use super::software_adapter;

    /// The software renderers come after every graphics chip (#770).
    #[test]
    fn software_renderers_are_told_from_chips() {
        use mx::DeviceType::*;
        assert!(software_adapter("Microsoft Basic Render Driver", Cpu));
        assert!(software_adapter("Microsoft Basic Render Driver", Other));
        assert!(software_adapter("llvmpipe (LLVM 15.0.7, 256 bits)", Cpu));
        assert!(!software_adapter(
            "Intel(R) HD Graphics 2500",
            IntegratedGpu
        ));
        assert!(!software_adapter(
            "NVIDIA GeForce RTX 3050 Laptop GPU",
            DiscreteGpu
        ));
    }

    #[test]
    fn auto_opens_vulkan_only_on_a_discrete_amd_radeon_or_nvidia_geforce() {
        use mx::DeviceType::{DiscreteGpu, IntegratedGpu};
        let amd = (DiscreteGpu, 0x1002, 0x744c);
        let apu = (IntegratedGpu, 0x1002, 0x164e);
        let nvidia = (DiscreteGpu, 0x10de, 0x2684);
        let intel_arc = (DiscreteGpu, 0x8086, 0x56a0);
        let intel_igpu = (IntegratedGpu, 0x8086, 0x9a49);
        let pick = |wanted, mark: Option<&str>, a: &[_]| super::vulkan_adapter(wanted, mark, a);
        assert_eq!(pick("auto", None, &[apu, amd]), Some((0x1002, 0x744c)));
        assert_eq!(pick("", None, &[amd]), Some((0x1002, 0x744c)));
        assert_eq!(pick("auto", None, &[apu]), None);
        // (an RTX on Vulkan: DirectX 12 drew it at half the frame rate, #4343; a laptop's
        // integrated chip beside it does not count)
        assert_eq!(
            pick("auto", None, &[intel_igpu, nvidia]),
            Some((0x10de, 0x2684))
        );
        assert_eq!(pick("auto", None, &[nvidia, amd]), Some((0x10de, 0x2684)));
        assert_eq!(pick("dx12", None, &[nvidia]), None);
        assert_eq!(
            pick(
                "auto",
                Some(&super::vulkan_lost_mark(0x10de, 0x2684)),
                &[nvidia]
            ),
            None
        );
        assert_eq!(pick("auto", None, &[intel_arc]), None);
        assert_eq!(pick("auto", None, &[intel_igpu]), None);
        assert_eq!(pick("vulkan", None, &[amd]), None);
        assert_eq!(pick("dx12", None, &[amd]), None);
        let mark = super::vulkan_lost_mark(0x1002, 0x744c);
        assert_eq!(pick("auto", Some(&mark), &[amd]), None);
        assert_eq!(
            pick("auto", Some("0.0.1|1002-744c"), &[amd]),
            Some((0x1002, 0x744c))
        );
        assert_eq!(
            pick(
                "auto",
                Some(&super::vulkan_lost_mark(0x1002, 0x73bf)),
                &[amd]
            ),
            Some((0x1002, 0x744c))
        );
    }

    #[test]
    fn the_other_vulkan_adapters_are_tried_once_directx_12_could_not_draw() {
        use super::{GraphicsApi, vulkan_passed_over, vulkan_pin_after};
        use mx::Backend::{Dx12, Vulkan};
        let (radeon, apu) = ((0x1002, 0x744c), (0x1002, 0x164e));
        let [vulkan, dx12, gl] = [mx::Backends::VULKAN, mx::Backends::DX12, mx::Backends::GL]
            .map(|b| Some(GraphicsApi::Native(b)));
        let skipped =
            |pin, backend, (vendor, device)| vulkan_passed_over(pin, backend, vendor, device);
        let pin = vulkan_pin_after(Some(radeon), [None, vulkan].into_iter());
        assert_eq!(pin, Some(radeon));
        assert!(!skipped(pin, Vulkan, radeon));
        assert!(skipped(pin, Vulkan, apu));
        assert!(!skipped(pin, Dx12, apu));
        let pin = vulkan_pin_after(pin, [None, vulkan, dx12].into_iter());
        assert_eq!(pin, None);
        assert!(!skipped(pin, Vulkan, apu));
        assert_eq!(
            vulkan_pin_after(None, [None, vulkan, dx12, gl].into_iter()),
            None
        );
        assert!(!skipped(None, Vulkan, apu));
    }

    #[test]
    fn the_window_fits_a_small_screen_and_sits_in_its_middle() {
        // 1920 x 1200 at 125 %: 1600 x 900 points would be 2000 px wide
        let ((w, h), (x, y)) = super::fit_rect((1600.0, 900.0), (1920.0, 1200.0), 1.25);
        assert!(
            w * 1.25 <= 1920.0 * 0.9 + 1.0 && h * 1.25 <= 1200.0 * 0.85 + 1.0,
            "{w} x {h}"
        );
        assert!(((w / h) - 16.0 / 9.0).abs() < 0.01);
        assert!((x as f64 - (1920.0 - w * 1.25) / 2.0).abs() <= 1.0);
        assert!(y > 0);
        // a big screen keeps the size asked for
        let ((w, h), _) = super::fit_rect((1600.0, 900.0), (3840.0, 2160.0), 1.5);
        assert_eq!((w, h), (1600.0, 900.0));
    }
}

#[cfg(all(test, windows))]
mod cpu_time_tests {
    /// OMSI_PROFILE's CPU time is read on Windows, which has no `ps` (whose whole seconds
    /// elsewhere would not show 200 ms).
    #[test]
    fn the_process_cpu_time_is_read_and_grows() {
        let before = super::process_cpu_seconds().expect("CPU time");
        let t = std::time::Instant::now();
        let mut x = 0u64;
        while t.elapsed().as_millis() < 200 {
            x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
        }
        let after = super::process_cpu_seconds().expect("CPU time");
        assert!(after > before, "{before} -> {after}");
    }
}
