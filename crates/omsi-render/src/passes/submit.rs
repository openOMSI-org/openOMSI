//! The frame's command buffers finished (side by side when there is much to finish) and
//! submitted.

use super::*;

type ShadowResult = std::sync::mpsc::Receiver<std::thread::Result<(wgpu::CommandBuffer, f64)>>;

impl Renderer {
    /// Once the depth work is encoded, the shadow encoder owns everything
    /// it needs. Finish it while the caller records the colour bundles.
    pub(crate) fn finish_shadow_early(
        &self,
        enc: &mut Encoders,
        f: &FrameCtx,
        plan: &DrawPlan,
    ) -> Option<ShadowResult> {
        let pool = self.encoding_pool.as_deref()?;
        if !f.with_overlays
            || f.projection.is_some()
            || plan.main_batches.len() < 500
            || pool.current_num_threads() < 4
            || pool.current_thread_index().is_some()
        {
            return None;
        }
        let info = self.device.adapter_info();
        if info.backend != wgpu::Backend::Vulkan
            && !(info.backend == wgpu::Backend::Dx12
                && info.device_type == wgpu::DeviceType::DiscreteGpu)
        {
            return None;
        }
        let shadow = enc.shadow.take()?;
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let profiling = self.profiling;
        pool.spawn(move || {
            // Propagate an encoder failure through the normal render call.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let start = profiling.then(std::time::Instant::now);
                let commands = shadow.finish();
                (commands, start.map_or(0.0, |t| t.elapsed().as_secs_f64()))
            }));
            let _ = send.send(result);
        });
        Some(receive)
    }

    /// Finish the encoders and submit them: the shadow maps, the prepass, the main pass's
    /// parts, then the picture. `big`: finished on helper threads. `behind`: all of it on the
    /// thread of the frame's end.
    pub(crate) fn finish_and_submit(
        &mut self,
        encoders: Encoders,
        early_shadow: Option<ShadowResult>,
        main_parts: Vec<wgpu::CommandEncoder>,
        big: bool,
        with_overlays: bool,
        use_pool: bool,
        behind: bool,
        clock: &mut StageClock,
        timers: PassTimers,
    ) {
        let frame = FrameEnd {
            encoders,
            early_shadow,
            main_parts,
            big,
            pool: self.encoding_pool.clone().filter(|_| use_pool),
            profiling: self.profiling,
        };
        if behind {
            let (queue, deferred) = (self.queue.clone(), self.take_deferred_commands());
            let times = self.behind_times.clone();
            if self.profiling {
                let last = std::mem::take(&mut *times.lock().unwrap_or_else(|e| e.into_inner()));
                self.count_finish_times(last, with_overlays);
            }
            crate::behind::hand_over(move || {
                let (first, done, finish_times) = frame.finish();
                queue.submit(deferred.into_iter().chain(first).chain(done));
                *times.lock().unwrap_or_else(|e| e.into_inner()) = finish_times;
            });
            clock.stage(self, "finish", "mirror.finish");
        } else {
            let (first, done, finish_times) = frame.finish();
            if self.profiling {
                self.count_finish_times(finish_times, with_overlays);
            }
            clock.stage(self, "finish", "mirror.finish");
            self.queue.submit(
                self.take_deferred_commands()
                    .into_iter()
                    .chain(first)
                    .chain(done),
            );
            clock.stage(self, "submit", "mirror.submit");
        }
        let timed = timers.timed;
        if let (Some(t), false) = (self.gpu_timers[timers.view].as_mut(), timed.is_empty()) {
            t.pending = timed;
            t.unresolved = true;
        }
    }

    fn count_finish_times(&self, finish_times: [f64; 6], with_overlays: bool) {
        // These overlap across helper threads; do not add them to the stage totals.
        let keys = if with_overlays {
            [
                "finish.shadow",
                "finish.prepass",
                "finish.main",
                "finish.wait",
                "finish.wait prepass",
                "finish.parts",
            ]
        } else {
            [
                "mirror.finish.shadow",
                "mirror.finish.prepass",
                "mirror.finish.main",
                "mirror.finish.wait",
                "mirror.finish.wait prepass",
                "mirror.finish.parts",
            ]
        };
        for (key, secs) in keys.into_iter().zip(finish_times) {
            *self.stats.borrow_mut().entry(key).or_default() += secs;
        }
    }
}

/// A frame's encoders, all it takes to finish them on any thread.
struct FrameEnd {
    encoders: Encoders,
    early_shadow: Option<ShadowResult>,
    main_parts: Vec<wgpu::CommandEncoder>,
    big: bool,
    pool: Option<std::sync::Arc<rayon::ThreadPool>>,
    profiling: bool,
}

impl FrameEnd {
    /// The early shadow's commands, the others in submission order, and the seconds they took.
    fn finish(
        self,
    ) -> (
        Option<wgpu::CommandBuffer>,
        Vec<wgpu::CommandBuffer>,
        [f64; 6],
    ) {
        // Keep this vector in submission order, even when some passes are empty.
        // The indices also select the individual finish timers below.
        let jobs = self
            .encoders
            .shadow
            .into_iter()
            .map(|e| (0, e))
            .chain(self.encoders.prepass.into_iter().map(|e| (1, e)))
            .chain(self.main_parts.into_iter().map(|e| (5, e)))
            .chain([(2, self.encoders.picture)]);
        let profiling = self.profiling;
        let caller = std::thread::current().id();
        let start = profiling.then(std::time::Instant::now);
        let finish = |(kind, encoder): (usize, wgpu::CommandEncoder)| {
            let at = profiling.then(std::time::Instant::now);
            let commands = encoder.finish();
            let secs = at.map_or(0.0, |t| t.elapsed().as_secs_f64());
            (
                commands,
                kind,
                secs,
                profiling && std::thread::current().id() == caller,
            )
        };
        let done: Vec<_> = if self.big {
            // The final part draws the cab too. Start there, then restore order.
            let jobs: Vec<_> = jobs
                .rev()
                .map(|job| std::sync::Mutex::new(Some(job)))
                .collect();
            let mut done = run_parts(self.pool.as_deref(), jobs.len(), |k| {
                let job = jobs[k]
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                    .expect("an encoder finished twice");
                finish(job)
            });
            done.reverse();
            done
        } else {
            jobs.map(finish).collect()
        };
        let mut finish_times = [0.0; 6];
        let first = self.early_shadow.map(|receive| {
            let (commands, secs) = receive
                .recv()
                .expect("shadow worker stopped")
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            finish_times[0] = secs;
            commands
        });
        if let Some(start) = start {
            let mut own = 0.0;
            for &(_, kind, secs, on_caller) in &done {
                finish_times[kind] += secs;
                if on_caller {
                    own += secs;
                }
            }
            if self.big {
                finish_times[3] = (start.elapsed().as_secs_f64() - own).max(0.0);
            }
        }
        let done = done.into_iter().map(|(commands, ..)| commands).collect();
        (first, done, finish_times)
    }
}
