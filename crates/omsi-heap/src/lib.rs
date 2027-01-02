//! What the program's heap holds, by the size of its blocks, and - while traced - which code
//! asked for the blocks that never come back.

mod growth;
mod stacks;
mod watch;

pub use watch::Watch;

use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering::*};

/// The allocator `A`, with what it hands out counted.
pub struct Counted<A>(pub A);

/// Block sizes by powers of two; the last holds all from 1 GB up.
pub const CLASSES: usize = 31;
const THREADS: usize = 256;

#[repr(align(128))]
struct PerThread([AtomicI64; CLASSES]);

static LIVE: [PerThread; THREADS] =
    [const { PerThread([const { AtomicI64::new(0) }; CLASSES]) }; THREADS];
static NEXT_THREAD: AtomicUsize = AtomicUsize::new(0);

/// A block of about every so many bytes is followed; 0: none.
static EVERY: AtomicUsize = AtomicUsize::new(0);
static FOLLOWING: AtomicUsize = AtomicUsize::new(0);
static MINUTE: AtomicU64 = AtomicU64::new(0);

const BUCKETS: usize = 8192;
const WAYS: usize = 8;
const CLAIMED: usize = 1;

#[repr(align(64))]
struct Bucket {
    blocks: [AtomicUsize; WAYS],
    /// The stack (16 bits), the minute (16) and the bytes in KB (32).
    about: [AtomicU64; WAYS],
}

static FOLLOWED: [Bucket; BUCKETS] = [const {
    Bucket {
        blocks: [const { AtomicUsize::new(0) }; WAYS],
        about: [const { AtomicU64::new(0) }; WAYS],
    }
}; BUCKETS];

// (no destructors: the allocator is still called while a thread ends)
thread_local! {
    static THREAD: Cell<usize> = const { Cell::new(usize::MAX) };
    static UNTIL_NEXT: Cell<usize> = const { Cell::new(0) };
    static CHANCE: Cell<u64> = const { Cell::new(0x9E37_79B9_7F4A_7C15) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn class(size: usize) -> usize {
    (size.max(1).ilog2() as usize).min(CLASSES - 1)
}

#[inline]
fn count(size: usize, bytes: i64) {
    let mut thread = THREAD.get();
    if thread == usize::MAX {
        thread = NEXT_THREAD.fetch_add(1, Relaxed).min(THREADS - 1);
        THREAD.set(thread);
    }
    let live = &LIVE[thread].0[class(size)];
    if thread < THREADS - 1 {
        live.store(live.load(Relaxed).wrapping_add(bytes), Relaxed);
    } else {
        live.fetch_add(bytes, Relaxed);
    }
}

fn bucket(block: usize) -> &'static Bucket {
    let mixed = (block as u64 >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    &FOLLOWED[(mixed >> (64 - BUCKETS.ilog2())) as usize]
}

#[inline]
fn handed_out(block: *mut u8, size: usize) {
    if block.is_null() {
        return;
    }
    count(size, size as i64);
    let every = EVERY.load(Relaxed);
    if every != 0 {
        let left = UNTIL_NEXT.get();
        if left > size {
            UNTIL_NEXT.set(left - size);
        } else {
            follow(block as usize, size, every);
        }
    }
}

#[inline]
fn given_back(block: *mut u8, size: usize) {
    count(size, -(size as i64));
    if FOLLOWING.load(Relaxed) != 0 {
        for held in &bucket(block as usize).blocks {
            if held.load(Relaxed) == block as usize {
                held.store(0, Release);
                return;
            }
        }
    }
}

/// Evenly spread over 0 (left out) to 1.
fn chance(seed: usize) -> f64 {
    let mut x = CHANCE.get() ^ (seed as u64 >> 4) | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    CHANCE.set(x);
    ((x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 + 1.0) / (1u64 << 53) as f64
}

#[cold]
#[inline(never)]
fn follow(block: usize, size: usize, every: usize) {
    if BUSY.replace(true) {
        return;
    }
    let first = UNTIL_NEXT.get() == 0;
    let mean = every as f64;
    UNTIL_NEXT.set((-mean * chance(block).ln()) as usize + 1);
    if !first {
        let stack = stacks::here();
        // (it stands for the blocks of its size that chance left out)
        let stands_for = size as f64 / -(-(size as f64) / mean).exp_m1();
        let kb = (stands_for / 1024.0).round().min(u32::MAX as f64) as u64;
        let about = (stack as u64) << 48 | (MINUTE.load(Relaxed) & 0xffff) << 32 | kb;
        let b = bucket(block);
        for (held, what) in b.blocks.iter().zip(&b.about) {
            if held.compare_exchange(0, CLAIMED, Acquire, Relaxed).is_ok() {
                what.store(about, Relaxed);
                held.store(block, Release);
                break;
            }
        }
    }
    BUSY.set(false);
}

// SAFETY: every call goes to `A` with what the caller gave; the counting touches no block.
unsafe impl<A: GlobalAlloc> GlobalAlloc for Counted<A> {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let block = unsafe { self.0.alloc(layout) };
        handed_out(block, layout.size());
        block
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let block = unsafe { self.0.alloc_zeroed(layout) };
        handed_out(block, layout.size());
        block
    }

    #[inline]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        given_back(block, layout.size());
        unsafe { self.0.dealloc(block, layout) }
    }

    #[inline]
    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        given_back(block, layout.size());
        let new = unsafe { self.0.realloc(block, layout, new_size) };
        if new.is_null() {
            count(layout.size(), layout.size() as i64);
        }
        handed_out(new, new_size);
        new
    }
}

/// The bytes in use, by the size of their blocks (`2^n` bytes up to twice that).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live(pub [i64; CLASSES]);

pub fn live() -> Live {
    let mut all = [0i64; CLASSES];
    for thread in &LIVE {
        for (sum, n) in all.iter_mut().zip(&thread.0) {
            *sum = sum.wrapping_add(n.load(Relaxed));
        }
    }
    Live(all)
}

impl Live {
    pub fn total(&self) -> u64 {
        self.0.iter().sum::<i64>().max(0) as u64
    }

    /// The block sizes that grew most since `before`: `64 KB +310 MB, 4 MB +25 MB`.
    pub fn grown_since(&self, before: &Live) -> String {
        let mut by: Vec<(usize, i64)> = (0..CLASSES)
            .map(|n| (n, (self.0[n] - before.0[n]) / 1_000_000))
            .filter(|(_, mb)| *mb > 0)
            .collect();
        by.sort_by_key(|(_, mb)| -mb);
        let size = |n: usize| match n {
            0..10 => format!("{} B", 1 << n),
            10..20 => format!("{} KB", 1 << (n - 10)),
            _ => format!("{} MB", 1 << (n - 20)),
        };
        let by: Vec<String> = (by.iter().take(4))
            .map(|(n, mb)| format!("{} +{mb} MB", size(*n)))
            .collect();
        if by.is_empty() {
            "none".into()
        } else {
            by.join(", ")
        }
    }
}

/// What one place in the code asked for and still holds.
pub struct Held {
    pub bytes: u64,
    pub blocks: usize,
    pub stack: String,
}

/// Follow a block of about every `every` bytes from now on. Costs time until [`stop`].
pub fn trace(every: usize) {
    stop();
    FOLLOWING.store(1, SeqCst);
    EVERY.store(every.max(1), SeqCst);
}

pub fn tracing() -> bool {
    EVERY.load(Relaxed) != 0
}

/// No more blocks are followed; what was noted stays for [`held`]. First of all in a panic
/// hook: the standard library allocates while it holds the lock of its stack traces, and a
/// block followed there would wait for that lock for ever.
pub fn pause() {
    EVERY.store(0, SeqCst);
}

pub fn stop() {
    EVERY.store(0, SeqCst);
    FOLLOWING.store(0, SeqCst);
    for b in &FOLLOWED {
        b.blocks.iter().for_each(|h| h.store(0, Relaxed));
    }
    quietly(stacks::forget);
}

/// The clock of [`held`]: blocks are as old as the calls since they were asked for.
pub fn minute_passed() {
    MINUTE.fetch_add(1, Relaxed);
}

/// The followed blocks asked for at least `minutes` ago, by the code that did, the most bytes
/// first (an estimate: each stands for those that were not followed). Slow: it looks up names.
pub fn held(minutes: u16, most: usize) -> Vec<Held> {
    let now = MINUTE.load(Relaxed) as u16;
    let mut by = std::collections::HashMap::<u16, (u64, usize)>::new();
    for b in &FOLLOWED {
        for (held, about) in b.blocks.iter().zip(&b.about) {
            let about = (held.load(Acquire) > CLAIMED).then(|| about.load(Relaxed));
            if let Some(about) = about
                && now.wrapping_sub((about >> 32) as u16) >= minutes
            {
                let e = by.entry((about >> 48) as u16).or_default();
                e.0 += (about & 0xffff_ffff) << 10;
                e.1 += 1;
            }
        }
    }
    let mut by: Vec<_> = by.into_iter().collect();
    by.sort_by_key(|(_, (bytes, _))| std::cmp::Reverse(*bytes));
    by.truncate(most);
    quietly(|| {
        by.iter()
            .map(|&(stack, (bytes, blocks))| Held {
                bytes,
                blocks,
                stack: stacks::name(stack),
            })
            .collect()
    })
}

/// `f` with none of its own blocks followed: it may hold the lock a followed block needs.
fn quietly<R>(f: impl FnOnce() -> R) -> R {
    let before = BUSY.replace(true);
    let r = f();
    BUSY.set(before);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[global_allocator]
    static ALLOCATOR: Counted<std::alloc::System> = Counted(std::alloc::System);

    #[inline(never)]
    fn a_leak_of_the_test(kept: &mut Vec<Vec<u8>>) {
        kept.push(vec![1; 40_000]);
    }

    // One test: the counts are the process's own.
    #[test]
    fn what_stays_is_counted_and_told_with_the_code_that_asked_for_it() {
        let before = live();
        let mut kept = Vec::new();
        trace(100_000);
        for n in 0..2000 {
            a_leak_of_the_test(&mut kept);
            std::hint::black_box(vec![n as u8; 200_000]);
        }
        assert!(held(1, 5).is_empty(), "nothing is a minute old");
        minute_passed();
        let now = live();
        let found = held(1, 5);
        let grown = now.total() - before.total();
        assert!((80_000_000..84_000_000).contains(&grown), "{grown}");
        assert!(now.grown_since(&before).starts_with("32 KB +"), "{now:?}");
        let most = &found[0];
        assert!(
            (60_000_000..100_000_000).contains(&most.bytes),
            "{} in {}",
            most.bytes,
            most.blocks
        );
        if cfg!(all(target_os = "linux", target_env = "gnu")) {
            assert!(most.stack.contains("a_leak_of_the_test"), "{}", most.stack);
        }
        drop(kept);
        assert!(held(1, 5).iter().all(|h| h.bytes < 5_000_000));
        let before = live();
        let mut grows = Vec::new();
        for n in 0..3_000_000u64 {
            grows.push(n);
        }
        std::thread::spawn(move || drop(grows)).join().unwrap();
        let left = live().total().abs_diff(before.total());
        stop();
        assert!(held(0, 5).is_empty());
        assert!(left < 1_000_000, "freed on another thread too: {left}");
        // (every block: without the pause the capture waits for itself)
        trace(1);
        std::hint::black_box(vec![0u8; 4_000_000]); // (what was left until the next one)
        pause();
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        assert!(!trace.is_empty());
        stop();
    }
}
