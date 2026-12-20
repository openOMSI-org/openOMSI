//! Linux: how WebKitGTK draws the launcher's page.
//!
//! Without its DMA-BUF renderer WebKitGTK copies every changed frame through the CPU, and the
//! route preview, a WebGL map dragged under the mouse, falls well below the display's rate
//! (#4724). With it the page draws nothing on a number of drivers and compositors (#2713: an
//! empty launcher window on Zorin OS; NVIDIA's driver, where the Tauri fork turns it off).
//! So DMA-BUF is tried first, and a page that has drawn nothing `FIRST_FRAME_WAIT` after the
//! start has the launcher start again without it, then with accelerated compositing off as
//! well (`OPENOMSI_WEBVIEW_SAFE`), then give up. That DMA-BUF drew nothing is remembered (the
//! file `webview-no-dmabuf` in the launcher's data folder, with the launcher's version), so on
//! that machine only the first start waits; a new version tries DMA-BUF once more. A
//! `WEBKIT_DISABLE_DMABUF_RENDERER` the player set is left as it is.

use std::sync::atomic::{AtomicBool, Ordering};

const DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
/// Set on the launcher started again after DMA-BUF drew nothing: its first frame records that.
/// Read once at the start and taken out of the environment, so the game and a launcher started
/// later (an update) do not inherit it.
const DMABUF_FAILED_ENV: &str = "OPENOMSI_WEBVIEW_DMABUF_FAILED";
/// The `WEBKIT_DISABLE_DMABUF_RENDERER` the launcher itself set: a launcher started later with
/// the same value (an update, the game starting it again) inherited it, and decides afresh.
const SET_BY_US_ENV: &str = "OPENOMSI_WEBKIT_DMABUF_SET";
/// In the launcher's data folder: the version whose page DMA-BUF left empty here.
const MARKER: &str = "webview-no-dmabuf";

/// How long the page has to draw its first frame. The game waits 10 s for the launcher to fail
/// (`omsi-guard`'s `start_app_launcher`), so a launcher that gives up before then still has the
/// game offer its own menu.
const FIRST_FRAME_WAIT: std::time::Duration = std::time::Duration::from_secs(7);

/// DMA-BUF is on because the launcher chose it (not the player): a page that draws nothing
/// tries without it first.
static DMABUF_OURS: AtomicBool = AtomicBool::new(false);
/// This launcher was started again because DMA-BUF drew nothing (`DMABUF_FAILED_ENV`).
static DMABUF_FAILED: AtomicBool = AtomicBool::new(false);

/// How the page is drawn, as `choose` decides.
#[derive(Debug, PartialEq)]
enum Renderer {
    /// the player set `WEBKIT_DISABLE_DMABUF_RENDERER`: as they set it
    Player,
    DmaBuf,
    SharedMemory,
}

/// `player`: the `WEBKIT_DISABLE_DMABUF_RENDERER` the player set; `marker`: the version whose
/// page DMA-BUF left empty on this machine; `version`: this launcher's.
fn choose(player: Option<&str>, marker: Option<&str>, version: &str) -> Renderer {
    if player.is_some() {
        return Renderer::Player;
    }
    match marker {
        Some(v) if v.trim() == version => Renderer::SharedMemory,
        _ => Renderer::DmaBuf,
    }
}

/// What a page that has drawn nothing tries next.
#[derive(Debug, PartialEq)]
enum Retry {
    WithoutDmabuf,
    /// accelerated compositing off as well (`OPENOMSI_WEBVIEW_SAFE`)
    Safe,
    GiveUp,
}

fn next(safe: bool, dmabuf_ours: bool) -> Retry {
    if safe {
        Retry::GiveUp
    } else if dmabuf_ours {
        Retry::WithoutDmabuf
    } else {
        Retry::Safe
    }
}

/// The `WEBKIT_DISABLE_DMABUF_RENDERER` the player set: none when it is the value an earlier
/// launcher set itself (`SET_BY_US_ENV`).
fn player_choice<'a>(value: Option<&'a str>, set_by_us: Option<&str>) -> Option<&'a str> {
    value.filter(|v| Some(*v) != set_by_us)
}

fn marker() -> std::path::PathBuf {
    omsi_launcher_lib::data_dir().join(MARKER)
}

/// Early in `main`, after the data folder is moved to its place and before any other thread
/// exists: the renderer WebKitGTK draws the page with.
pub(crate) fn defaults() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let safe = crate::env_on("OPENOMSI_WEBVIEW_SAFE");
    let failed = crate::env_on(DMABUF_FAILED_ENV);
    DMABUF_FAILED.store(failed, Ordering::Relaxed);
    let current = std::env::var(DMABUF).ok();
    let set_by_us = std::env::var(SET_BY_US_ENV).ok();
    let player = player_choice(current.as_deref(), set_by_us.as_deref());
    let remembered = std::fs::read_to_string(marker()).ok();
    let choice = if (safe || failed) && player.is_none() {
        Renderer::SharedMemory
    } else {
        choose(player, remembered.as_deref(), omsi_platform::VERSION)
    };
    let value = match choice {
        Renderer::Player => None,
        // ("0", not unset: the Tauri fork turns it off on NVIDIA's driver when it is unset)
        Renderer::DmaBuf => Some("0"),
        Renderer::SharedMemory => Some("1"),
    };
    // SAFETY: called early in main, before any other thread exists
    unsafe { std::env::remove_var(DMABUF_FAILED_ENV) };
    if let Some(v) = value {
        unsafe {
            std::env::set_var(DMABUF, v);
            std::env::set_var(SET_BY_US_ENV, v);
        }
    }
    if safe && std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none() {
        unsafe { std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1") };
    }
    DMABUF_OURS.store(choice == Renderer::DmaBuf, Ordering::Relaxed);
}

/// The page drew its first frame: when it is the launcher started again without DMA-BUF,
/// that DMA-BUF drew nothing here is remembered.
pub(crate) fn first_frame() {
    if !DMABUF_FAILED.load(Ordering::Relaxed) {
        return;
    }
    let file = marker();
    match std::fs::write(&file, omsi_platform::VERSION) {
        Ok(()) => omsi_launcher_lib::log_to_file(&format!(
            "webview: drawn without DMA-BUF; the next starts begin so ({} records it)",
            file.display()
        )),
        Err(e) => omsi_launcher_lib::log_to_file(&format!(
            "webview: drawn without DMA-BUF; {} cannot be written: {e}",
            file.display()
        )),
    }
}

/// Linux: a window whose page never draws stays an empty frame (#2713). `FIRST_FRAME_WAIT`
/// after the start without the page's first frame, the launcher starts once more as `next`
/// says and ends; when nothing is left to try, it ends as a web view that failed, and the
/// game offers its own menu instead of a window that never fills.
pub(crate) fn watch_first_frame() {
    if !cfg!(target_os = "linux") || crate::selftest() {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(FIRST_FRAME_WAIT);
        if crate::PAGE_READY.load(Ordering::Relaxed) {
            return;
        }
        let secs = FIRST_FRAME_WAIT.as_secs();
        let failed = omsi_launcher_lib::launcher_exit::WEBVIEW_FAILED;
        let (env, how): (&[(&str, &str)], &str) = match next(
            crate::env_on("OPENOMSI_WEBVIEW_SAFE"),
            DMABUF_OURS.load(Ordering::Relaxed),
        ) {
            Retry::GiveUp => crate::webview_failed(
                failed,
                &format!(
                    "its page drew nothing in {secs} s, with accelerated compositing off as well"
                ),
            ),
            Retry::WithoutDmabuf => (&[(DMABUF_FAILED_ENV, "1")], "without the DMA-BUF renderer"),
            // (one started again after DMA-BUF drew nothing passes that on, to be recorded)
            Retry::Safe if DMABUF_FAILED.load(Ordering::Relaxed) => (
                &[("OPENOMSI_WEBVIEW_SAFE", "1"), (DMABUF_FAILED_ENV, "1")],
                "with accelerated compositing off",
            ),
            Retry::Safe => (
                &[("OPENOMSI_WEBVIEW_SAFE", "1")],
                "with accelerated compositing off",
            ),
        };
        omsi_launcher_lib::log_to_file(&format!(
            "webview: the page drew nothing in {secs} s; starting once more {how}"
        ));
        let again = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(std::env::args_os().skip(1))
                .envs(env.iter().copied())
                .env(crate::RETRY_ENV, "1")
                .spawn()
        });
        match again {
            Ok(_) => std::process::exit(0),
            Err(e) => crate::webview_failed(
                failed,
                &format!("its page drew nothing in {secs} s, and it could not start again: {e}"),
            ),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dma_buf_is_tried_unless_it_drew_nothing_with_this_version() {
        assert_eq!(choose(None, None, "0.3.62"), Renderer::DmaBuf);
        assert_eq!(
            choose(None, Some("0.3.62\n"), "0.3.62"),
            Renderer::SharedMemory
        );
        // a new version tries it once more
        assert_eq!(choose(None, Some("0.3.61"), "0.3.62"), Renderer::DmaBuf);
        // what the player set stays, either way
        for set in ["0", "1"] {
            assert_eq!(choose(Some(set), None, "0.3.62"), Renderer::Player);
            assert_eq!(
                choose(Some(set), Some("0.3.62"), "0.3.62"),
                Renderer::Player
            );
        }
    }

    #[test]
    fn a_value_the_launcher_set_itself_is_no_players_choice() {
        // inherited from an earlier launcher (an update): decided afresh
        assert_eq!(player_choice(Some("1"), Some("1")), None);
        assert_eq!(player_choice(Some("0"), Some("0")), None);
        // set by the player, also over one the launcher had set
        assert_eq!(player_choice(Some("1"), None), Some("1"));
        assert_eq!(player_choice(Some("1"), Some("0")), Some("1"));
        assert_eq!(player_choice(None, Some("1")), None);
    }

    #[test]
    fn an_empty_page_steps_down_to_shared_memory_then_safe_then_gives_up() {
        // the first start, with the DMA-BUF the launcher chose
        assert_eq!(next(false, true), Retry::WithoutDmabuf);
        // started again without it (or the player chose the renderer)
        assert_eq!(next(false, false), Retry::Safe);
        // with accelerated compositing off as well
        assert_eq!(next(true, false), Retry::GiveUp);
        assert_eq!(next(true, true), Retry::GiveUp);
    }
}
