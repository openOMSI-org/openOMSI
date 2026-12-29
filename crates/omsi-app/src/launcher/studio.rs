//! The preview's renderer, made on a thread of its own: its shaders take seconds on a first
//! start, and the bus is read meanwhile.

use super::showroom::Showroom;
use crate::startup::BUILD_STACK;
use omsi_render::{RenderOptions, Renderer};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

/// What textures and meshes are put on the graphics card with.
#[derive(Clone)]
pub(crate) struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub mesh_pages: bool,
}

struct Making {
    options: RenderOptions,
    opened: Receiver<Gpu>,
    done: Receiver<Result<Renderer, String>>,
}

/// A driver that keeps losing the device is not asked for ever.
const MOST_LOSSES: u32 = 2;

#[derive(Default)]
pub(crate) struct Studio {
    renderer: Option<Renderer>,
    gpu: Option<Gpu>,
    making: Option<Making>,
    /// What `renderer`, or `error`, came of.
    options: Option<RenderOptions>,
    error: Option<String>,
    lost: u32,
}

impl Studio {
    /// Bring the renderer on: ask for it, take it once it is made, make another for other
    /// options or a lost device. Meanwhile `showroom` reads its bus.
    pub(crate) fn advance(&mut self, options: RenderOptions, showroom: &mut Showroom) {
        if let Some(why) = self.renderer.as_ref().and_then(|r| r.device_lost()) {
            log::warn!("launcher preview: the graphics device was lost: {why}");
            self.lost += 1;
            self.drop_renderer();
            showroom.renderer_changed();
            if self.lost > MOST_LOSSES {
                (self.options, self.error) = (Some(options), Some(why));
            }
        }
        if self.options.is_some_and(|o| o != options) {
            self.drop_renderer();
        }
        self.take_made(options, showroom);
        if self.renderer.is_none() && self.making.is_none() && self.error.is_none() {
            self.making = Some(make(options));
        }
        if self.renderer.is_none() && self.error.is_none() {
            showroom.read_ahead(self.gpu.as_ref());
        }
    }

    fn take_made(&mut self, options: RenderOptions, showroom: &mut Showroom) {
        let Some(m) = &self.making else { return };
        let wanted = m.options == options;
        if let (true, Ok(gpu)) = (wanted, m.opened.try_recv()) {
            self.gpu = Some(gpu);
        }
        let made = match m.done.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the graphics driver failed".into()),
            Ok(made) => made,
        };
        self.making = None;
        if !wanted {
            return;
        }
        self.options = Some(options);
        match made {
            Ok(r) => {
                log::info!("launcher preview: renderer on {}", r.adapter_name);
                // (a build that failed goes on with another device)
                if self.gpu.as_ref().is_some_and(|g| g.device != r.device) {
                    showroom.renderer_changed();
                }
                self.gpu = None;
                self.renderer = Some(r);
            }
            Err(e) => {
                log::warn!("launcher preview: no renderer: {e}");
                showroom.renderer_changed();
                self.error = Some(e);
            }
        }
    }

    fn drop_renderer(&mut self) {
        (self.renderer, self.gpu, self.options, self.error) = (None, None, None, None);
    }

    pub(crate) fn renderer(&mut self) -> Option<&mut Renderer> {
        self.renderer.as_mut()
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The player asks for the preview again: a failure is no answer for good.
    pub(crate) fn retry(&mut self) {
        if self.error.take().is_some() {
            (self.options, self.lost) = (None, 0);
        }
    }

    /// Let the graphics card's memory go. One still being made is waited for: a game starts next.
    pub(crate) fn close(&mut self) {
        self.drop_renderer();
        if let Some(m) = self.making.take() {
            let _ = m.done.recv();
        }
    }
}

fn make(options: RenderOptions) -> Making {
    let (opened_tx, opened) = channel();
    let (done_tx, done) = channel();
    let spawned = std::thread::Builder::new()
        .name("preview renderer".into())
        .stack_size(BUILD_STACK)
        .spawn(move || {
            crate::startup::as_urgent_as_the_main_thread();
            let made = omsi_render::catch(|| build(options, &opened_tx))
                .unwrap_or_else(|| Err(anyhow::anyhow!("the graphics driver failed")));
            let _ = done_tx.send(made.map_err(|e| format!("{e:#}")));
        });
    if let Err(e) = spawned {
        log::warn!("launcher preview: no thread for the renderer: {e}");
    }
    Making {
        options,
        opened,
        done,
    }
}

fn build(options: RenderOptions, opened: &Sender<Gpu>) -> anyhow::Result<Renderer> {
    let instance = crate::graphics_instance();
    let format = Some(wgpu::TextureFormat::Rgba8UnormSrgb);
    pollster::block_on(async {
        let made = Renderer::open_with(&instance, None, format, options).await?;
        // (OpenGL has one context: the uploads would wait for the shaders)
        if made.adapter_info().backend != wgpu::Backend::Gl {
            let _ = opened.send(Gpu {
                device: made.device().clone(),
                queue: made.queue().clone(),
                mesh_pages: made.mesh_pages(),
            });
        }
        made.finish().await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn studio(options: RenderOptions) -> (Studio, Sender<Result<Renderer, String>>) {
        let (_, opened) = channel();
        let (tx, done) = channel();
        let making = Some(Making {
            options,
            opened,
            done,
        });
        (
            Studio {
                making,
                ..Default::default()
            },
            tx,
        )
    }

    #[test]
    fn a_failure_is_kept_until_the_preview_is_asked_for_again() {
        let options = RenderOptions::default();
        let mut showroom = std::mem::ManuallyDrop::new(Showroom::new());
        let (mut s, tx) = studio(options);
        s.take_made(options, &mut showroom);
        assert!(
            s.making.is_some() && s.error().is_none(),
            "still being made"
        );
        tx.send(Err("no driver".into())).unwrap();
        s.take_made(options, &mut showroom);
        s.advance(options, &mut showroom);
        assert_eq!(s.error(), Some("no driver"));
        assert!(s.making.is_none(), "not tried over and over");
        s.retry();
        assert!(s.error().is_none());
    }

    #[test]
    fn what_was_made_for_other_options_is_let_go() {
        let old = RenderOptions::default();
        let new = RenderOptions { msaa: 1, ..old };
        let mut showroom = std::mem::ManuallyDrop::new(Showroom::new());
        let (mut s, tx) = studio(old);
        tx.send(Err("old".into())).unwrap();
        s.take_made(new, &mut showroom);
        assert!(s.making.is_none() && s.error().is_none() && s.options.is_none());
    }
}
