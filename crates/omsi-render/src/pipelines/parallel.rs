use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) type Job<'a, T> = Box<dyn FnOnce() -> T + Send + 'a>;

pub(crate) const STACK: usize = 32 << 20;

/// The adapter's driver may crash when several threads compile at once (see `crashes_compiling`).
pub(crate) static ONE_AT_A_TIME: crate::AdapterBool = crate::AdapterBool::new(9);

thread_local! {
    static CAUGHT: RefCell<Option<Vec<wgpu::Error>>> = const { RefCell::new(None) };
}

struct Restore(Option<Option<Vec<wgpu::Error>>>);

impl Drop for Restore {
    fn drop(&mut self) {
        if let Some(outer) = self.0.take() {
            CAUGHT.with(|c| c.replace(outer));
        }
    }
}

pub(crate) fn catching<T>(f: impl FnOnce() -> T) -> (T, Vec<wgpu::Error>) {
    let mut restore = Restore(Some(CAUGHT.with(|c| c.replace(Some(Vec::new())))));
    let made = f();
    let outer = restore.0.take().unwrap_or_default();
    let caught = CAUGHT.with(|c| c.replace(outer)).unwrap_or_default();
    (made, caught)
}

/// Mesa 22's RADV crashed on half of the first starts with several compiling threads, and on none
/// with one; Mesa 25's never did.
pub(crate) fn crashes_compiling(info: &wgpu::AdapterInfo) -> bool {
    let major = info
        .driver_info
        .strip_prefix("Mesa ")
        .and_then(|v| v.split('.').next())
        .and_then(|v| v.parse::<u32>().ok());
    info.backend == wgpu::Backend::Vulkan && info.vendor == 0x1002 && major.is_some_and(|m| m < 24)
}

/// The most threads that compile at once (`crate::compile_on_at_most`).
pub(crate) static MOST: AtomicUsize = AtomicUsize::new(USUAL);
const USUAL: usize = 16;

/// Jobs finished since the program started (`crate::pipelines_made`).
pub(crate) static FINISHED: AtomicUsize = AtomicUsize::new(0);
/// Jobs handed in since then.
pub(crate) static QUEUED: AtomicUsize = AtomicUsize::new(0);

/// `FINISHED` and `QUEUED` when the renderer being made began to compile.
static BEGAN: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

pub(crate) fn begin() {
    for (began, now) in BEGAN.iter().zip([&FINISHED, &QUEUED]) {
        began.store(now.load(Ordering::Relaxed), Ordering::Relaxed);
    }
}

/// The jobs finished and handed in since `begin`.
pub(crate) fn since_begin() -> [usize; 2] {
    let [made, queued] = &BEGAN;
    [(&FINISHED, made), (&QUEUED, queued)].map(|(now, began)| {
        let began = began.load(Ordering::Relaxed);
        now.load(Ordering::Relaxed).saturating_sub(began)
    })
}

fn threads() -> usize {
    if crate::gl_backend()
        || ONE_AT_A_TIME.load(Ordering::Relaxed)
        || omsi_cfg::flags::OMSI_SERIAL_PIPELINES.is_set()
    {
        return 1;
    }
    let most = if cfg!(any(target_os = "android", target_os = "ios")) {
        4
    } else {
        MOST.load(Ordering::Relaxed).max(1)
    };
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, most)
}

pub(crate) fn compile_all<'a, T: Send>(device: &wgpu::Device, jobs: Vec<Job<'a, T>>) -> Vec<T> {
    compile_on(threads(), || (), device, jobs)
}

/// Two jobs that compile on `threads()` threads each: at once only where no cap on them is meant
/// for the memory or the driver.
pub(crate) fn compile_both(device: &wgpu::Device, jobs: [Job<'_, ()>; 2]) {
    let capped = cfg!(any(target_os = "android", target_os = "ios"))
        || threads() == 1
        || MOST.load(Ordering::Relaxed) < USUAL;
    compile_on(if capped { 1 } else { 2 }, || (), device, jobs.into());
}

/// `compile_all` beside the running game: on half the cores, and those give way to its frames.
pub(crate) fn compile_later<'a, T: Send>(device: &wgpu::Device, jobs: Vec<Job<'a, T>>) -> Vec<T> {
    // (every later set has a thread of its own, and two may be asked for at once)
    static LATER: Mutex<()> = Mutex::new(());
    let _alone = ONE_AT_A_TIME
        .load(Ordering::Relaxed)
        .then(|| LATER.lock().unwrap_or_else(|e| e.into_inner()));
    let threads = (threads() / 2).clamp(1, 4);
    compile_on(threads, omsi_cfg::par::lower_thread_priority, device, jobs)
}

/// Four scene pipelines in a row share their shader code: started together, three threads only
/// wait for the first to compile it.
fn one_of_each_first(jobs: usize) -> impl Iterator<Item = usize> {
    (0..4).flat_map(move |first| (first..jobs).step_by(4))
}

fn compile_on<'a, T: Send>(
    threads: usize,
    worker_start: fn(),
    device: &wgpu::Device,
    jobs: Vec<Job<'a, T>>,
) -> Vec<T> {
    let run = |job: Job<'a, T>| {
        let out = job();
        FINISHED.fetch_add(1, Ordering::Relaxed);
        out
    };
    let n = jobs.len();
    QUEUED.fetch_add(n, Ordering::Relaxed);
    let threads = threads.min(n);
    if threads <= 1 {
        return jobs.into_iter().map(run).collect();
    }
    let scoped = CAUGHT.with(|c| c.borrow().is_some());
    let jobs: Vec<Mutex<Option<Job<'a, T>>>> =
        jobs.into_iter().map(|j| Mutex::new(Some(j))).collect();
    let made: Vec<Mutex<Option<T>>> = (0..n).map(|_| Mutex::new(None)).collect();
    let order: Vec<usize> = one_of_each_first(n).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        while let Some(&k) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
            let job = jobs[k].lock().unwrap_or_else(|e| e.into_inner()).take();
            let Some(job) = job else { continue };
            let out = run(job);
            *made[k].lock().unwrap_or_else(|e| e.into_inner()) = Some(out);
        }
    };
    let caught: Vec<wgpu::Error> = std::thread::scope(|s| {
        let context = crate::auxiliary_context();
        let workers: Vec<_> = (1..threads)
            .filter_map(|i| {
                let context = context.clone();
                let work = &work;
                std::thread::Builder::new()
                    .name(format!("renderer pipelines {i}"))
                    .stack_size(STACK)
                    .spawn_scoped(s, move || {
                        worker_start();
                        crate::with_auxiliary_context(context, || {
                            let scopes = scoped.then(|| {
                                [
                                    wgpu::ErrorFilter::Internal,
                                    wgpu::ErrorFilter::OutOfMemory,
                                    wgpu::ErrorFilter::Validation,
                                ]
                                .map(|f| device.push_error_scope(f))
                            });
                            // (a job may compile on threads of its own: theirs are caught too)
                            let ((), nested) = if scoped {
                                catching(work)
                            } else {
                                (work(), Vec::new())
                            };
                            scopes.map_or_else(Vec::new, |[internal, memory, validation]| {
                                let own = pollster::block_on(async {
                                    [
                                        validation.pop().await,
                                        memory.pop().await,
                                        internal.pop().await,
                                    ]
                                });
                                own.into_iter().flatten().chain(nested).collect()
                            })
                        })
                    })
                    .ok()
            })
            .collect();
        work();
        let mut caught = Vec::new();
        for w in workers {
            match w.join() {
                Ok(errors) => caught.extend(errors),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        caught
    });
    if scoped && !caught.is_empty() {
        CAUGHT.with(|c| c.borrow_mut().get_or_insert_with(Vec::new).extend(caught));
    }
    made.into_iter()
        .map(|m| {
            m.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .expect("every pipeline job ran")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noop_device() -> wgpu::Device {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let instance = wgpu::Instance::new(descriptor);
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .unwrap();
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .unwrap()
            .0
    }

    #[test]
    fn only_an_old_radv_compiles_one_at_a_time() {
        let device = noop_device();
        let mut info = device.adapter_info();
        info.backend = wgpu::Backend::Vulkan;
        info.vendor = 0x1002;
        for (driver, one) in [
            ("Mesa 22.3.6", true),
            ("Mesa 25.0.7-2~bpo12+1", false),
            ("26.10.1 (LLPC)", false),
            ("", false),
        ] {
            info.driver_info = driver.to_string();
            assert_eq!(crashes_compiling(&info), one, "{driver}");
        }
        info.driver_info = "Mesa 22.3.6".to_string();
        info.vendor = 0x8086;
        assert!(!crashes_compiling(&info));
    }

    #[test]
    fn results_keep_the_order_of_the_jobs() {
        let device = noop_device();
        let jobs: Vec<Job<usize>> = (0..97usize)
            .map(|i| -> Job<usize> {
                Box::new(move || {
                    std::thread::sleep(std::time::Duration::from_micros(
                        ((i * 37) % 11) as u64 * 100,
                    ));
                    i * 3
                })
            })
            .collect();
        let before = FINISHED.load(Ordering::Relaxed);
        assert_eq!(
            compile_all(&device, jobs),
            (0..97).map(|i| i * 3).collect::<Vec<_>>()
        );
        assert!(FINISHED.load(Ordering::Relaxed) >= before + 97);
    }

    #[test]
    fn threads_start_on_different_shader_code() {
        for n in [0, 1, 7, 64, 203] {
            let order: Vec<usize> = one_of_each_first(n).collect();
            let mut all = order.clone();
            all.sort_unstable();
            assert_eq!(all, (0..n).collect::<Vec<_>>());
            let codes: std::collections::HashSet<usize> =
                order[..n.div_ceil(4)].iter().map(|k| k / 4).collect();
            assert_eq!(codes.len(), n.div_ceil(4), "{n} jobs");
        }
    }

    #[test]
    fn every_failed_job_reaches_the_callers_scopes() {
        let device = noop_device();
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let device_ref = &device;
        let jobs: Vec<Job<()>> = (0..24)
            .map(|_| -> Job<()> {
                Box::new(move || {
                    let _ = device_ref.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("broken"),
                        source: wgpu::ShaderSource::Wgsl("fn broken( {".into()),
                    });
                })
            })
            .collect();
        let escaped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = escaped.clone();
        device.on_uncaptured_error(std::sync::Arc::new(move |_| {
            flag.store(true, Ordering::Relaxed)
        }));
        let (_, caught) = catching(|| compile_all(&device, jobs));
        let own = pollster::block_on(validation.pop());
        assert!(own.is_some() || !caught.is_empty());
        assert!(
            caught
                .iter()
                .all(|e| matches!(e, wgpu::Error::Validation { .. }))
        );
        assert!(
            !escaped.load(Ordering::Relaxed),
            "an error went past the scopes"
        );
    }
}
