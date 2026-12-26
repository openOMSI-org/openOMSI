//! The vendors' DLLs temporal upscaling needs beside the game (`omsi_render::temporal`), and
//! whether this machine can use them. They are not part of the game's source: without them the
//! choice is not offered, as a setting that can only ever say "unavailable" helps nobody. On a
//! Mac the upscaler is Apple's MetalFX, which is part of the system and needs no file here. In
//! this crate because the game and the launcher, which know nothing of each other, both ask.

use std::path::{Path, PathBuf};

const DLSS: [&str; 4] = [
    "sl.interposer.dll",
    "sl.common.dll",
    "sl.dlss.dll",
    "nvngx_dlss.dll",
];
const FSR_DX12: [&str; 2] = [
    "amd_fidelityfx_loader_dx12.dll",
    "amd_fidelityfx_upscaler_dx12.dll",
];
const FSR_VULKAN: [&str; 2] = [
    "amd_fidelityfx_loader_vk.dll",
    "amd_fidelityfx_upscaler_vk.dll",
];
/// Our wgpu game's: AMD's loader and FSR 3 frame generation (DirectX 12).
const FRAME_GENERATION: [&str; 2] = [
    "amd_fidelityfx_loader_dx12.dll",
    "amd_fidelityfx_framegeneration_dx12.dll",
];
/// What NVIDIA DLSS frame generation needs beside DLSS's own (from the same Streamline SDK).
pub const DLSS_FRAME_GENERATION: [&str; 4] = [
    "sl.dlss_g.dll",
    "nvngx_dlssg.dll",
    "sl.reflex.dll",
    "sl.pcl.dll",
];
/// Where macOS 13 and newer have MetalFX (the folder is there, its code is in the system's cache).
const METALFX: &str = "/System/Library/Frameworks/MetalFX.framework";
/// Where macOS tells its version.
const SYSTEM_VERSION: &str = "/System/Library/CoreServices/SystemVersion.plist";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Api {
    Dx12,
    Vulkan,
}

pub fn program_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| ".".into())
}

pub fn files(upscaler: &str, api: Api) -> &'static [&'static str] {
    match (upscaler, api) {
        ("dlss", _) => &DLSS,
        ("fsr3" | "fsr4", Api::Dx12) => &FSR_DX12,
        ("fsr3" | "fsr4", Api::Vulkan) => &FSR_VULKAN,
        _ => &[],
    }
}

pub fn missing(dir: &Path, upscaler: &str, api: Api) -> Vec<&'static str> {
    files(upscaler, api)
        .iter()
        .copied()
        .filter(|f| !dir.join(f).is_file())
        .collect()
}

fn present(dir: &Path, upscaler: &str) -> bool {
    [Api::Dx12, Api::Vulkan]
        .into_iter()
        .any(|api| !files(upscaler, api).is_empty() && missing(dir, upscaler, api).is_empty())
}

/// The launcher's preliminary check for DLSS frame generation. The runtime checks
/// the selected adapter and driver when the game starts.
pub fn rtx_candidate(vendor: u32, name: &str) -> bool {
    vendor == 0x10de && name.to_ascii_uppercase().contains("RTX")
}

pub fn rtx_present() -> bool {
    static RTX: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *RTX.get_or_init(|| {
        adapters()
            .iter()
            .any(|(vendor, name)| rtx_candidate(*vendor, name))
    })
}

/// The launcher's preliminary check for FSR 4, by the cards AMD lists: RX 6000 and newer, and the
/// Ryzen AI chips' Radeon 880M, 890M and 8000S. AMD's runtime decides when the game starts, and
/// runs FSR 3 where it cannot.
pub fn fsr4_candidate(vendor: u32, name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let rx = name.split_whitespace().any(|w| w == "RX");
    vendor == 0x1002
        && name.split_whitespace().any(|word| {
            let digits = word.trim_end_matches(|c: char| !c.is_ascii_digit());
            let suffix = &word[digits.len()..];
            digits.parse::<u32>().is_ok_and(|n| {
                (rx && n >= 6000)
                    || (suffix == "S" && (8000..9000).contains(&n))
                    || (suffix == "M" && (880..900).contains(&n))
            })
        })
}

pub fn fsr4_present() -> bool {
    static FSR4: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FSR4.get_or_init(|| {
        adapters()
            .iter()
            .any(|(vendor, name)| fsr4_candidate(*vendor, name))
    })
}

#[cfg(windows)]
fn adapters() -> Vec<(u32, String)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for index in 0..64 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let Ok(info) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let end = info
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.Description.len());
        out.push((
            info.VendorId,
            String::from_utf16_lossy(&info.Description[..end]),
        ));
    }
    out
}

#[cfg(not(windows))]
fn adapters() -> Vec<(u32, String)> {
    Vec::new()
}

/// Apple's MetalFX temporal scaler: a Mac with Apple silicon on macOS 13 or newer. A candidate,
/// until the game tries to start the scaler.
pub fn metalfx_present() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64")) && Path::new(METALFX).is_dir()
}

pub fn available(dir: &Path) -> Vec<&'static str> {
    offered(dir, cfg!(windows), metalfx_present(), fsr4_present())
}

fn offered(dir: &Path, windows: bool, metalfx: bool, fsr4: bool) -> Vec<&'static str> {
    let files = ["dlss", "fsr4", "fsr3"]
        .into_iter()
        .filter(|u| windows && present(dir, u) && (fsr4 || *u != "fsr4"));
    files.chain(metalfx.then_some("metalfx")).collect()
}

/// The upscalers that need no file beside the game: what a launcher that has not found the
/// game yet can still offer.
pub fn of_the_system() -> Vec<&'static str> {
    metalfx_present().then_some("metalfx").into_iter().collect()
}

/// An upscaler's name as a menu shows it.
pub fn label(upscaler: &str) -> &'static str {
    match upscaler {
        "dlss" => "NVIDIA DLSS (experimental)",
        "metalfx" => "Apple MetalFX (experimental)",
        "fsr4" => "AMD FSR 4 (experimental)",
        _ => "AMD FSR 3 (experimental)",
    }
}

/// Whether AMD FSR 3 frame generation can run from `dir` (Windows, DirectX 12).
pub fn frame_generation_available(dir: &Path) -> bool {
    cfg!(windows) && FRAME_GENERATION.iter().all(|f| dir.join(f).is_file())
}

/// Whether NVIDIA DLSS frame generation can run from `dir`: DLSS's DLLs, frame generation's,
/// and an RTX card (Windows, DirectX 12; NVIDIA's runtime still checks for an RTX 40 or 50).
pub fn dlss_frame_generation_available(dir: &Path) -> bool {
    dlss_frame_generation_files(dir) && rtx_present()
}

fn dlss_frame_generation_files(dir: &Path) -> bool {
    cfg!(windows)
        && DLSS
            .iter()
            .chain(&DLSS_FRAME_GENERATION)
            .all(|f| dir.join(f).is_file())
}

pub fn quality_word(s: &str) -> &'static str {
    match s.trim().to_ascii_lowercase().as_str() {
        "native" => "native",
        "balanced" => "balanced",
        "performance" => "performance",
        "ultra_performance" => "ultra_performance",
        _ => "quality",
    }
}

/// Leave Auto to the game's Radeon selection and lost-device check when both backends
/// have FSR. Frame generation uses the DirectX 12 swap chain.
pub fn startup_api(chosen: &str, upscaler: &str, generation: bool, dir: &Path) -> &'static str {
    if !generation
        && matches!(upscaler, "fsr3" | "fsr4")
        && (chosen.trim().is_empty() || chosen.trim().eq_ignore_ascii_case("auto"))
        && missing(dir, upscaler, Api::Dx12).is_empty()
        && missing(dir, upscaler, Api::Vulkan).is_empty()
    {
        "auto"
    } else {
        first_api(chosen, upscaler, dir)
    }
}

/// The graphics interface to ask for first with DLSS or FSR: Vulkan where that is the choice
/// and the upscaler's DLLs for it are in `dir`, else DirectX 12.
pub fn first_api(chosen: &str, upscaler: &str, dir: &Path) -> &'static str {
    let vulkan = missing(dir, upscaler, Api::Vulkan).is_empty();
    if vulkan
        && (chosen.trim().eq_ignore_ascii_case("vulkan")
            || !missing(dir, upscaler, Api::Dx12).is_empty())
    {
        "vulkan"
    } else {
        "dx12"
    }
}

/// The Upscaling row's help text, as the in-game menu shows it: what the temporal upscalers this
/// machine has do. A Mac's only one is Apple's own, and Metal its only graphics interface.
pub fn menu_help(offered: bool) -> &'static str {
    if !offered {
        "Standard Catmull-Rom or AMD FSR 1; changes show at once"
    } else if cfg!(target_os = "macos") {
        "Standard Catmull-Rom or AMD FSR 1 change at once; Apple MetalFX takes the place of the anti-aliasing and the render scale, from the next start"
    } else {
        "Standard Catmull-Rom or AMD FSR 1 change at once; NVIDIA DLSS or AMD FSR 3 / 4 take the place of the anti-aliasing and the render scale, on DirectX 12 or Vulkan, from the next start. FSR 4 looks better, FSR 3 is faster"
    }
}

/// The `frame_generation` setting's word: `metalfx` (Apple MetalFX); `fsr3` and `dlss2x` to
/// `dlss4x` too, the Windows words of #3763, so that a Mac build saving the settings file does
/// not turn a Windows choice into `off` (where the game cannot run one, it simply does not);
/// anything else `off`.
pub fn frame_generation_word(s: &str) -> &'static str {
    match s.trim().to_ascii_lowercase().as_str() {
        "metalfx" => "metalfx",
        "fsr3" => "fsr3",
        "dlss" | "dlss2x" => "dlss2x",
        "dlss3x" => "dlss3x",
        "dlss4x" => "dlss4x",
        _ => "off",
    }
}

/// macOS's major version, out of its `SystemVersion.plist`.
fn macos_major(plist: &str) -> Option<u32> {
    let version = plist
        .split("<key>ProductVersion</key>")
        .nth(1)?
        .split("<string>")
        .nth(1)?
        .split("</string>")
        .next()?;
    version.trim().split('.').next()?.parse().ok()
}

/// Apple's MetalFX frame interpolator: MetalFX on macOS 26 or newer. A candidate, as
/// `metalfx_present` is: the interpolator itself is asked when the game starts it.
pub fn metalfx_frames_present() -> bool {
    static PRESENT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PRESENT.get_or_init(|| {
        metalfx_present()
            && std::fs::read_to_string(SYSTEM_VERSION)
                .ok()
                .and_then(|p| macos_major(&p))
                .is_some_and(|v| v >= 26)
    })
}

/// The frame generation the wgpu game can run, as its menus offer it: `fsr3` and `dlss2x`..`dlss4x`
/// from the vendors' DLLs in `dir` on Windows, `metalfx` on a Mac (part of macOS, no file).
pub fn wgpu_frame_generation_choices(dir: &Path) -> Vec<&'static str> {
    choices(
        frame_generation_available(dir),
        dlss_frame_generation_available(dir),
        metalfx_frames_present(),
    )
}

/// The frame generation this machine can run through the integrated renderer.
pub fn frame_generation_choices() -> Vec<&'static str> {
    wgpu_frame_generation_choices(&program_dir())
}

fn choices(amd: bool, nvidia: bool, metalfx: bool) -> Vec<&'static str> {
    let mut out = Vec::new();
    if amd {
        out.push("fsr3");
    }
    if nvidia {
        out.extend(["dlss2x", "dlss3x", "dlss4x"]);
    }
    if metalfx {
        out.push("metalfx");
    }
    out
}

/// The frame generation choices of a menu, from `frame_generation_choices`.
pub fn frame_generation_menu(choices: &[&str]) -> Vec<(&'static str, &'static str)> {
    let mut menu = vec![("off", "Off")];
    if choices.contains(&"metalfx") {
        menu.push(("metalfx", label("metalfx")));
    }
    for (word, name) in [
        ("dlss2x", "NVIDIA DLSS 2x (experimental)"),
        ("dlss3x", "NVIDIA DLSS 3x (experimental)"),
        ("dlss4x", "NVIDIA DLSS 4x (experimental)"),
        ("fsr3", "AMD FSR 3 (experimental)"),
    ] {
        if choices.contains(&word) {
            menu.push((word, name));
        }
    }
    menu
}

/// The Frame generation row's help text, as the in-game menu shows it.
pub fn frame_generation_help() -> &'static str {
    if cfg!(windows) {
        "AMD FSR 3 requires DLSS or FSR 3 / 4 upscaling; NVIDIA DLSS frame generation requires DLSS upscaling. Both require DirectX 12 and the vendor runtime; supported cards and multipliers are checked by that runtime"
    } else {
        "Shows a generated frame between every two drawn ones: smoother motion for a little more input lag. Needs Apple MetalFX upscaling and works best from 30 drawn frames a second; with V-sync the game draws half the display's rate"
    }
}

/// The upscalers that can run from the game's folder, as a menu lists them.
pub fn menu_choices() -> impl Iterator<Item = (&'static str, &'static str)> {
    available(&program_dir()).into_iter().map(|u| (u, label(u)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_upscaler_keeps_vulkan_with_its_dlls() {
        let dir = std::env::temp_dir().join(format!("omsi-upscaling-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(first_api("vulkan", "fsr3", &dir), "dx12");
        for f in files("fsr3", Api::Vulkan) {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(first_api("Vulkan", "fsr3", &dir), "vulkan");
        // (only the Vulkan DLLs here: DirectX 12 could not run it)
        assert_eq!(first_api("auto", "fsr3", &dir), "vulkan");
        for f in files("fsr3", Api::Dx12) {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(first_api("auto", "fsr3", &dir), "dx12");
        assert_eq!(first_api("vulkan", "dlss", &dir), "dx12");
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("omsi-upscaler-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_upscaler_needs_all_of_its_files() {
        let dir = scratch("all");
        assert_eq!(missing(&dir, "fsr3", Api::Dx12), FSR_DX12);
        assert!(offered(&dir, true, false, false).is_empty());
        std::fs::write(dir.join(FSR_DX12[0]), b"").unwrap();
        assert_eq!(missing(&dir, "fsr3", Api::Dx12), [FSR_DX12[1]]);
        assert!(offered(&dir, true, false, false).is_empty());
        std::fs::write(dir.join(FSR_DX12[1]), b"").unwrap();
        assert!(missing(&dir, "fsr3", Api::Dx12).is_empty());
        assert_eq!(missing(&dir, "fsr3", Api::Vulkan), FSR_VULKAN);
        assert_eq!(offered(&dir, true, false, false), ["fsr3"]);
        assert!(
            offered(&dir, false, false, false).is_empty(),
            "Windows only"
        );
        assert_eq!(missing(&dir, "dlss", Api::Vulkan), DLSS);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fsr3_on_vulkan_alone() {
        let dir = scratch("vk");
        for f in FSR_VULKAN {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(offered(&dir, true, false, false), ["fsr3"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fsr4_is_offered_beside_fsr3_on_the_cards_that_run_it() {
        let dir = scratch("fsr4");
        assert!(offered(&dir, true, false, true).is_empty(), "no DLL");
        for f in FSR_DX12 {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(offered(&dir, true, false, true), ["fsr4", "fsr3"]);
        assert!(offered(&dir, false, false, true).is_empty(), "Windows only");
        assert_eq!(startup_api("auto", "fsr4", false, &dir), "dx12");
        for file in FSR_VULKAN {
            std::fs::write(dir.join(file), []).unwrap();
        }
        for word in ["fsr3", "fsr4"] {
            assert_eq!(startup_api(" Auto ", word, false, &dir), "auto");
            assert_eq!(startup_api("auto", word, true, &dir), "dx12");
            assert_eq!(startup_api("vulkan", word, false, &dir), "vulkan");
            assert_eq!(startup_api("dx12", word, false, &dir), "dx12");
        }
        assert_eq!(startup_api("auto", "dlss", false, &dir), "dx12");
        assert_eq!(label("fsr4"), "AMD FSR 4 (experimental)");
        let _ = std::fs::remove_dir_all(&dir);
        for name in [
            "AMD Radeon RX 7900 XT",
            "AMD Radeon RX 6500 XT",
            "AMD Radeon RX 6800M",
            "AMD Radeon RX 7700S",
            "AMD Radeon RX 9060 XT",
            "AMD Radeon(TM) 890M Graphics",
            "AMD Radeon(TM) 8060S Graphics",
        ] {
            assert!(fsr4_candidate(0x1002, name), "{name}");
        }
        for name in [
            "AMD Radeon RX 5700 XT",
            "Radeon RX 580 Series",
            "AMD Radeon HD 7970",
            "AMD Radeon(TM) Graphics",
            "AMD Radeon 780M Graphics",
        ] {
            assert!(!fsr4_candidate(0x1002, name), "{name}");
        }
        assert!(!fsr4_candidate(0x10de, "NVIDIA GeForce RTX 5080"));
    }

    #[test]
    fn retired_upscaler_dlls_do_not_expose_unsupported_choices() {
        let dir = scratch("retired");
        for file in ["libxess.dll", "libxess_fg.dll", "libxell.dll"] {
            std::fs::write(dir.join(file), b"").unwrap();
        }
        assert!(offered(&dir, true, false, false).is_empty());
        assert_eq!(frame_generation_word("xess"), "off");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dlss_is_offered_with_its_runtime_on_windows() {
        let dir = scratch("rtx");
        for f in DLSS.iter().chain(&FSR_DX12) {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(offered(&dir, true, false, false), ["dlss", "fsr3"]);
        assert!(offered(&dir, false, false, false).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MetalFX is part of macOS: it is offered without a file beside the game, and never on
    /// another system, whatever lies in the folder.
    #[test]
    fn metalfx_needs_no_files_and_only_a_mac_has_it() {
        let dir = scratch("metalfx");
        assert_eq!(offered(&dir, false, true, false), ["metalfx"]);
        assert!(offered(&dir, false, false, false).is_empty());
        for f in DLSS.iter().chain(&FSR_DX12) {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(offered(&dir, true, false, false), ["dlss", "fsr3"]);
        assert_eq!(
            offered(&dir, false, true, false),
            ["metalfx"],
            "the DLLs are of no use on a Mac"
        );
        assert!(files("metalfx", Api::Dx12).is_empty() && files("metalfx", Api::Vulkan).is_empty());
        assert_eq!(
            metalfx_present(),
            cfg!(all(target_os = "macos", target_arch = "aarch64")) && Path::new(METALFX).is_dir()
        );
        assert_eq!(
            (label("dlss"), label("fsr3"), label("metalfx")),
            (
                "NVIDIA DLSS (experimental)",
                "AMD FSR 3 (experimental)",
                "Apple MetalFX (experimental)"
            )
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dlss_frame_generation_needs_its_files() {
        let dir = scratch("dlssg");
        for f in DLSS {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert!(!dlss_frame_generation_files(&dir), "DLSS alone");
        for f in DLSS_FRAME_GENERATION {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(dlss_frame_generation_files(&dir), cfg!(windows));
        assert!(!frame_generation_available(&dir), "no AMD DLL");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rtx_name_is_not_enough_without_nvidias_vendor() {
        assert!(rtx_candidate(0x10de, "NVIDIA GeForce RTX 4060"));
        assert!(rtx_candidate(0x10de, "NVIDIA GeForce RTX 2080 Ti"));
        assert!(rtx_candidate(0x10de, "NVIDIA RTX A4000"));
        assert!(!rtx_candidate(0x10de, "NVIDIA GeForce GTX 1080"));
        assert!(!rtx_candidate(0x10de, "NVIDIA"));
        assert!(!rtx_candidate(0x1002, "NVIDIA GeForce RTX 4060"));
        assert!(!rtx_candidate(0x8086, "Intel Arc A770"));
        assert!(!rtx_candidate(0, "Microsoft Basic Render Driver"));
    }

    #[test]
    fn frame_generation_words_and_choices() {
        assert_eq!(frame_generation_word(" MetalFX "), "metalfx");
        for word in ["off", "", "on", "dlss8x"] {
            assert_eq!(frame_generation_word(word), "off");
        }
        // (the Windows words of #3763 are kept, not turned into `off` by a Mac build)
        assert_eq!(
            [
                frame_generation_word("FSR3"),
                frame_generation_word("dlss"),
                frame_generation_word("dlss4x")
            ],
            ["fsr3", "dlss2x", "dlss4x"]
        );
        assert_eq!(
            choices(true, true, false),
            ["fsr3", "dlss2x", "dlss3x", "dlss4x"]
        );
        assert_eq!(choices(false, false, true), ["metalfx"]);
        assert!(choices(false, false, false).is_empty());
        assert_eq!(frame_generation_menu(&[]), [("off", "Off")]);
        assert_eq!(frame_generation_menu(&["fsr3"]).len(), 2);
        assert_eq!(
            frame_generation_menu(&["metalfx"]),
            [("off", "Off"), ("metalfx", "Apple MetalFX (experimental)")]
        );
        // (never where MetalFX itself is not: Windows, Linux, a Mac with an Intel chip)
        assert!(!metalfx_frames_present() || metalfx_present());
        let none = std::path::Path::new("");
        assert_eq!(
            wgpu_frame_generation_choices(none).contains(&"metalfx"),
            metalfx_frames_present()
        );
        assert_eq!(frame_generation_word("xess"), "off");
        assert!(
            !frame_generation_menu(&["xess"])
                .iter()
                .any(|(word, _)| *word == "xess")
        );
    }

    #[test]
    fn frame_generation_needs_macos_26() {
        let plist = |v: &str| {
            format!(
                "<dict>\n\t<key>ProductName</key>\n\t<string>macOS</string>\n\t<key>ProductVersion</key>\n\t<string>{v}</string>\n</dict>"
            )
        };
        assert_eq!(macos_major(&plist("15.6.1")), Some(15));
        assert_eq!(macos_major(&plist("26.0")), Some(26));
        assert_eq!(macos_major(&plist("27.2.1")), Some(27));
        assert_eq!(macos_major("<dict/>"), None);
        assert_eq!(macos_major(&plist("")), None);
    }
}
