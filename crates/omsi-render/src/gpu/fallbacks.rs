//! Building with less on devices that fail a pipeline: the optional pipelines, and the file
//! that remembers per adapter what had to be left out.

use crate::*;

/// The renderer is built without the pipelines that are not needed to draw a picture (the
/// snowfall, the lamps in the fog, the street lamps' shadow maps): a driver whose shader
/// compiler fails on one of them (it answers "out of memory" or an unknown error - phones'
/// drivers do) takes the whole device with it, and every frame after that came out black
/// (see `Renderer::new_on`). Once set, it stays for the rest of the run. OMSI_BASIC_PIPELINES=1
/// asks for it.
pub(crate) static BASIC_PIPELINES: super::auxiliary::AdapterBool =
    super::auxiliary::AdapterBool::new(3);
pub fn basic_pipelines() -> bool {
    BASIC_PIPELINES.load(std::sync::atomic::Ordering::Relaxed)
        || omsi_cfg::flags::OMSI_BASIC_PIPELINES.is_set()
}
pub(crate) static RAINFALL_LEFT_OUT: super::auxiliary::AdapterBool =
    super::auxiliary::AdapterBool::new(4);
/// Whether the rainfall is made: with the basic pipelines too - a phone's as well, which
/// always starts with them and so never saw rain fall - unless the device was lost making
/// it once (`RAINFALL_LEFT_OUT`, remembered for the adapter).
pub(crate) fn rainfall_pipeline() -> bool {
    !basic_pipelines()
        || !(RAINFALL_LEFT_OUT.load(std::sync::atomic::Ordering::Relaxed)
            || omsi_cfg::flags::OMSI_SAFE_MODE.is_set())
}

/// Whether the snowfall is made: with the full set; with the basic set on a phone only, as
/// the rainfall (a phone always starts with the basic set and so never saw snow fall). A
/// computer comes to the basic set after a driver lost the device on one of the optional
/// pipelines - the snowfall among them on DirectX 12 - and keeps without it.
pub(crate) fn snowfall_pipeline() -> bool {
    !basic_pipelines()
        || (cfg!(any(target_os = "android", target_os = "ios")) && rainfall_pipeline())
}

/// One of the pipelines a picture can do without (the snowfall, the lamps in the fog, the
/// street lamps' shadow maps), made in an error scope of its own: where the driver fails on
/// it, that one is left out and the rest of the renderer stands. Caught by the whole
/// build's scope instead, the renderer was made again without all three - one failing on
/// DirectX 12 took the snowfall with it, and the adapter was remembered so for good
/// (`fallback_load`). A device lost on it is not caught here (see `Renderer::new_on`).
pub(crate) fn optional_pipeline<T>(
    device: &wgpu::Device,
    what: &str,
    make: impl FnOnce() -> T,
) -> Option<T> {
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let made = make();
    let errors = pollster::block_on(async {
        [
            validation.pop().await,
            memory.pop().await,
            internal.pop().await,
        ]
    });
    match errors.iter().flatten().next() {
        None => Some(made),
        Some(e) => {
            log::warn!(
                "renderer: {what} left out - the driver failed on it: {}",
                gpu_error_text(e)
            );
            None
        }
    }
}
/// The file that remembers, per graphics adapter, the reduced renderer that worked there
/// (`~/.openomsi/gpu-fallback.cfg`, lines `adapter|msaa|basic@<version>[+norain][+rt]`: the
/// game's version that found the full set failing, see `build_with_fallbacks`, and `+rt` when
/// the ray tracing was on then; older lines have no version).
pub(crate) fn fallback_path() -> Option<std::path::PathBuf> {
    Some(omsi_cfg::folders::user_dir()?.join("gpu-fallback.cfg"))
}

/// One remembered fallback: the adapter, the MSAA and basic pipelines that worked, the version
/// that found them, the rainfall left out, the ray tracing on.
pub(crate) type FallbackLine = (String, u32, bool, String, bool, bool);

pub(crate) fn parse_fallbacks(text: &str) -> Vec<FallbackLine> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.rsplitn(3, '|');
            let last = f.next()?.trim();
            let (basic, version) = last
                .split_once('@')
                .map_or((last == "1", ""), |(b, v)| (b == "1", v));
            let (version, rt) = version
                .strip_suffix("+rt")
                .map_or((version, false), |v| (v, true));
            let (version, no_rain) = version
                .strip_suffix("+norain")
                .map_or((version, false), |v| (v, true));
            let msaa = f.next()?.trim().parse().ok()?;
            Some((
                f.next()?.to_string(),
                msaa,
                basic,
                version.to_string(),
                no_rain,
                rt,
            ))
        })
        .collect()
}

/// The game's version, for the remembered fallbacks.
pub(crate) fn game_version() -> &'static str {
    option_env!("OPENOMSI_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// The reduced renderer (MSAA, basic pipelines) that worked on adapter `name` before, and
/// whether it was found by this version of the game with the ray tracing as `rt` says: the
/// ray tracing's pipelines take more textures (#4329), and a fallback found with it on kept
/// 4x MSAA off once it was switched off again.
pub(crate) fn fallback_load(name: &str, rt: bool) -> Option<(u32, bool, bool)> {
    if auxiliary_context().is_some() {
        return None;
    }
    let text = std::fs::read_to_string(fallback_path()?).ok()?;
    let e = parse_fallbacks(&text).into_iter().find(|e| e.0 == name)?;
    if e.4 && e.3 == game_version() {
        RAINFALL_LEFT_OUT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    Some((e.1, e.2, e.3 == game_version() && e.5 == rt))
}

/// [`fallback_store`], but the preview (`RenderOptions::studio`) leaves what the game found.
pub(crate) fn fallback_note(name: &str, what: Option<(u32, bool)>, options: &crate::RenderOptions) {
    if !options.studio || fallback_load(name, options.ray_tracing).is_none() {
        fallback_store(name, what, options.ray_tracing);
    }
}

/// Remember (`Some`) or forget (`None`) the reduced renderer for adapter `name`, found with the
/// ray tracing on or off (`rt`).
pub(crate) fn fallback_store(name: &str, what: Option<(u32, bool)>, rt: bool) {
    if auxiliary_context().is_some() {
        return;
    }
    let Some(path) = fallback_path() else { return };
    let mut all = std::fs::read_to_string(&path)
        .map(|t| parse_fallbacks(&t))
        .unwrap_or_default();
    all.retain(|e| e.0 != name);
    if let Some((m, b)) = what {
        let no_rain = b
            && (RAINFALL_LEFT_OUT.load(std::sync::atomic::Ordering::Relaxed)
                || omsi_cfg::flags::OMSI_SAFE_MODE.is_set());
        all.push((
            name.to_string(),
            m,
            b,
            game_version().to_string(),
            no_rain,
            rt,
        ));
    }
    let text: String = all
        .iter()
        .map(|(n, m, b, v, r, rt)| {
            if v.is_empty() {
                format!("{n}|{m}|{}\n", *b as u8)
            } else {
                format!(
                    "{n}|{m}|{}@{v}{}{}\n",
                    *b as u8,
                    if *r { "+norain" } else { "" },
                    if *rt { "+rt" } else { "" }
                )
            }
        })
        .collect();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(path, text);
}

#[cfg(test)]
pub(crate) mod fallback_tests {
    #[test]
    fn a_remembered_fallback_is_read_back() {
        let e = super::parse_fallbacks(
            "Adreno (TM) 830 (Gl)|1|1\nNVIDIA | odd (Vulkan)|4|0\nRadeon (Dx12)|4|1@0.2.27\nApple M1 (Metal)|1|1@0.3.35+norain\nbroken\n",
        );
        assert_eq!(
            e,
            vec![
                (
                    "Adreno (TM) 830 (Gl)".to_string(),
                    1,
                    true,
                    String::new(),
                    false,
                    false
                ),
                (
                    "NVIDIA | odd (Vulkan)".to_string(),
                    4,
                    false,
                    String::new(),
                    false,
                    false
                ),
                (
                    "Radeon (Dx12)".to_string(),
                    4,
                    true,
                    "0.2.27".to_string(),
                    false,
                    false
                ),
                (
                    "Apple M1 (Metal)".to_string(),
                    1,
                    true,
                    "0.3.35".to_string(),
                    true,
                    false
                ),
            ]
        );
        // (a multisampling fallback carries the version that found it too)
        assert_eq!(
            super::parse_fallbacks("NVIDIA GeForce RTX 3060 (Vulkan)|1|0@0.3.1\n"),
            vec![(
                "NVIDIA GeForce RTX 3060 (Vulkan)".to_string(),
                1,
                false,
                "0.3.1".to_string(),
                false,
                false
            )]
        );
        // (found with the ray tracing on, with or without the rainfall)
        assert_eq!(
            super::parse_fallbacks("RTX (Vulkan)|1|0@0.3.60+rt\nRTX (Dx12)|1|1@0.3.60+norain+rt\n"),
            vec![
                (
                    "RTX (Vulkan)".to_string(),
                    1,
                    false,
                    "0.3.60".to_string(),
                    false,
                    true
                ),
                (
                    "RTX (Dx12)".to_string(),
                    1,
                    true,
                    "0.3.60".to_string(),
                    true,
                    true
                ),
            ]
        );
    }
}
