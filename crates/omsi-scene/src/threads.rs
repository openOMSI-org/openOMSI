//! Where the game's work runs besides the frame itself. The frame waits for the AI scripts
//! and the culling on rayon's shared pool; everything that may take tens of milliseconds and
//! is not needed this frame (preparing tiles, compressing textures, reading the timetable's
//! next vehicles) runs on pools of its own at a lower priority. On the shared pool such a job
//! held up the frame's parallel work until it was done (a worker that picks up a long job
//! cannot come back for the frame's), and at the same priority it took the cores the frame's
//! workers were waiting for - the 40-60 ms frames that came every few seconds while driving.

pub use omsi_cfg::par::lower_thread_priority;

/// The pool for background jobs that are not tiles: texture compression (the upgrades of
/// textures first uploaded plain) and the timetable's fleet read ahead. A quarter of the
/// cores, at least one, at a lower priority (see `lower_thread_priority`).
pub fn background_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let n = (std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            / 4)
        .max(1);
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .thread_name(|i| format!("background {i}"))
            .start_handler(|_| lower_thread_priority())
            .build()
            .expect("background pool")
    })
}

/// Let go of `v` on a background thread: a tile's ground and the meshes of its object types
/// take milliseconds to free.
pub fn drop_later<T: Send + 'static>(v: T) {
    background_pool().spawn(move || drop(v));
}

/// For what is not seen or heard until it is read. Apart from the shared background pool,
/// which may be busy with textures for seconds.
pub fn reading_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        rayon::ThreadPoolBuilder::new()
            .num_threads((cores / 4).clamp(1, 4))
            .thread_name(|i| format!("view reading {i}"))
            .start_handler(|_| omsi_cfg::par::lower_thread_priority())
            .build()
            .expect("reading pool")
    })
}
