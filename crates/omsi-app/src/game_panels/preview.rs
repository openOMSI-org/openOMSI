//! Pictures of the game's panels as the game draws them (with `plugin_ui`'s cards), for a
//! look by eye: they need a graphics adapter and are left out unless asked for -
//! `cargo test -p omsi-app --lib game_panels::preview -- --ignored`, written beside
//! `OMSI_UI_PREVIEW` (its folder) or into `target/`.

use super::*;
use crate::plugin_ui::{draw_card, layout_typing, place};
use omsi_ui::{Atlas, Fonts, Gpu};

/// Draw `panels` (with the hit to show under the mouse) into a picture over a stand-in for
/// the road, and write it to `name`.
fn picture(name: &str, panels: &[(Panel, Option<&str>)]) {
    let (w, h, k) = (1600u32, 900u32, 1.0f32);
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("device");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut gpu = Gpu::new(&device, format, 1, 1024);
    let fonts = Fonts::new();
    let mut atlas = Atlas::new(1024);
    atlas.begin_frame();
    let screen = glam::Vec2::new(w as f32 / k, h as f32 / k);
    let mut images = Default::default();
    for (i, (p, hot)) in panels.iter().enumerate() {
        let laid = layout_typing(p, &fonts, 1.0, None);
        let at = place(p, laid.w, laid.h, screen);
        let hot = hot.and_then(|id| {
            laid.hits
                .iter()
                .position(|h| h.element.as_deref() == Some(id))
        });
        draw_card(
            &mut gpu,
            &device,
            &queue,
            &mut atlas,
            &fonts,
            &view,
            (w, h),
            k,
            &laid,
            at,
            hot,
            i == 0,
            &mut images,
        );
    }
    let dir = omsi_cfg::flags::OMSI_UI_PREVIEW
        .live_var()
        .ok()
        .and_then(|p| {
            std::path::PathBuf::from(p)
                .parent()
                .map(|d| d.to_path_buf())
        })
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let out = dir.join(name);
    // read back, laid over sky, houses and the street
    let stride = (w * 4).div_ceil(256) * 256;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (stride * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).ok();
    let data = buf.slice(..).get_mapped_range();
    let mut img = image::RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let t = y as f32 / h as f32;
            let bg: [f32; 3] = if t < 0.45 {
                [120.0 + 80.0 * t, 165.0 + 60.0 * t, 225.0]
            } else if t < 0.7 {
                [160.0, 140.0, 128.0]
            } else {
                [70.0, 72.0, 76.0]
            };
            let i = (y * stride + x * 4) as usize;
            let a = data[i + 3] as f32 / 255.0;
            let px = |c: usize| (data[i + c] as f32 + bg[c] * (1.0 - a)).min(255.0) as u8;
            img.put_pixel(x, y, image::Rgba([px(0), px(1), px(2), 255]));
        }
    }
    img.save(&out).unwrap();
    println!("wrote {}", out.display());
}

#[test]
#[ignore]
fn preview() {
    let state = quick_menu::TileState {
        off: vec!["map"],
        lit: vec!["arrows", "duty", "ai"],
        police: None,
    };
    picture(
        "game-panels-quick.png",
        &[(
            quick_menu::QuickMenu {
                focus: 7,
                ..Default::default()
            }
            .panel_of(&state, Palette::OPENOMSI),
            Some("refuel"),
        )],
    );
    let page2 = quick_menu::QuickMenu {
        page: 1,
        focus: 2,
        ..Default::default()
    };
    picture(
        "game-panels-quick-2.png",
        &[(
            page2.panel_of(
                &quick_menu::TileState {
                    off: vec!["skipstop", "endduty", "players", "admin", "tobus"],
                    lit: vec![],
                    police: None,
                },
                Palette::OPENOMSI,
            ),
            None,
        )],
    );
    let form = dest_form::DestForm {
        route: "137".into(),
        lines: ["Sonderfahrt".into(), "Betriebshof".into()],
        ..Default::default()
    };
    picture(
        "game-panels-dest.png",
        &[(form.panel(Palette::OPENOMSI), Some("select"))],
    );
    let values = view_editor::ViewValues {
        seat: [0.05, -0.12, 0.03],
        pitch: -4.0,
        yaw: 6.5,
        fov: Some(62.0),
        mirrors: vec![[2.5, -1.0], [-3.0, 0.5]],
    };
    picture(
        "game-panels-view.png",
        &[(
            view_editor::ViewEditor::default().panel_of(&values, Palette::OPENOMSI),
            None,
        )],
    );
    picture(
        "game-panels-move.png",
        &[(
            move_here::panel(glam::DVec3::new(-1948.9, -174.7, 8.8), Palette::OPENOMSI),
            Some("yes"),
        )],
    );
}

#[test]
#[ignore]
fn police_line_preview() {
    use quick_menu::{PoliceLine, QuickMenu, TileState};
    for (name, page, police) in [
        ("none", 0, None),
        ("call", 0, Some(PoliceLine::Call)),
        ("call-bus-page", 2, Some(PoliceLine::Call)),
        ("coming", 0, Some(PoliceLine::Coming)),
    ] {
        let state = TileState {
            off: vec![],
            lit: vec!["duty", "ai"],
            police,
        };
        let q = QuickMenu {
            page,
            police: true,
            ..Default::default()
        };
        picture(
            &format!("game-panels-police-{name}.png"),
            &[(q.panel_of(&state, Palette::OPENOMSI), None)],
        );
    }
}

#[test]
#[ignore]
fn overlay_offer_preview() {
    omsi_ui::i18n::set_lookup(|lang, text| {
        crate::_rust_i18n_try_translate(lang, text).map(|value| value.into_owned())
    });
    for lang in ["en", "fr", "de"] {
        omsi_ui::i18n::set_language(lang);
        picture(
            &format!("game-panels-overlay-offer-{lang}.png"),
            &[(
                overlay_offer::panel(24.0, Palette::OPENOMSI),
                Some("set_up"),
            )],
        );
        picture(
            &format!("game-panels-online-rules-{lang}.png"),
            &[(online_rules::panel(24.0, Palette::OPENOMSI), Some("accept"))],
        );
    }
    omsi_ui::i18n::set_language("en");
}

/// The question of the AI driver's button, in English and with longer words.
#[test]
#[ignore]
fn hand_over_preview() {
    omsi_ui::i18n::set_lookup(|lang, text| {
        crate::_rust_i18n_try_translate(lang, text).map(|value| value.into_owned())
    });
    for lang in ["en", "pt", "nl"] {
        omsi_ui::i18n::set_language(lang);
        let card = hand_over::panel(hand_over::Offer::Trip, Palette::OPENOMSI);
        picture(
            &format!("game-panels-ai-{lang}.png"),
            &[(card, Some("autopilot"))],
        );
    }
    omsi_ui::i18n::set_language("en");
}

#[test]
#[ignore]
fn multiplayer_preview() {
    let _language = omsi_ui::i18n::LanguageGuard::capture();
    omsi_ui::i18n::set_lookup(|lang, text| {
        crate::_rust_i18n_try_translate(lang, text).map(|value| value.into_owned())
    });
    omsi_ui::i18n::set_language("en");
    let form = multiplayer::Multiplayer {
        target: "OMSI-EXAMPLE-ROOM-CODE".into(),
        said: None,
    };
    for (name, pal) in [
        ("dark", omsi_ui::theme::palette(false)),
        ("light", Palette::LIGHT),
    ] {
        omsi_ui::theme::with_palette(pal, || {
            picture(
                &format!("multiplayer-single-{name}.png"),
                &[(form.panel_of(false, None, None, None, pal), Some("paste"))],
            );
            picture(
                &format!("multiplayer-host-settings-{name}.png"),
                &[(
                    form.panel_of(false, None, Some(omsi_net::Role::Host), None, pal),
                    None,
                )],
            );
            picture(
                &format!("multiplayer-{name}.png"),
                &[(
                    form.panel_of(false, None, Some(omsi_net::Role::Client), None, pal),
                    Some("paste"),
                )],
            );
            picture(
                &format!("multiplayer-confirm-{name}.png"),
                &[(
                    form.panel_of(
                        false,
                        Some(("maps/Grundorf/global.cfg", true)),
                        Some(omsi_net::Role::Client),
                        None,
                        pal,
                    ),
                    Some("confirm"),
                )],
            );
            picture(
                &format!("multiplayer-host-{name}.png"),
                &[(
                    form.panel_of(
                        false,
                        Some(("maps/Grundorf/global.cfg", false)),
                        Some(omsi_net::Role::Host),
                        None,
                        pal,
                    ),
                    Some("back"),
                )],
            );
            picture(
                &format!("multiplayer-vehicle-warning-{name}.png"),
                &[(
                    form.panel_of(
                        false,
                        Some(("maps/Grundorf/global.cfg", false)),
                        Some(omsi_net::Role::Client),
                        Some(false),
                        pal,
                    ),
                    Some("back"),
                )],
            );
        });
    }
}
