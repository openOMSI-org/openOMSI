//! Opt-in CPU/heap diagnostic for the AI trolleybus switch scan (`ai_traffic::trolley_route`):
//! many switches and many AI trolleybuses at once. No GPU, no game assets.
//!
//! Run with `cargo run --release -p omsi-sim --example trolley_route_bench -- [switches] [cars_per_switch]`
//! (defaults 400 switches, 3 cars each). Every tick (one 10 Hz AI step) each car runs
//! `throw_switches`; `none` is the same loop without the call, so the difference is the cost of the
//! scan. Reported per tick: mean and p99 time, and allocations / bytes. "Frame share" is the tick
//! cost against a 60 fps frame (16.67 ms) if every AI step ran on the frame thread, which is the
//! worst case; it is not a measured frame rate. Heap numbers are live Rust heap bytes, not RSS.
use glam::DVec3;
use omsi_sim::ai_traffic::laws::TrafficLaws;
use omsi_sim::ai_traffic::trolley_route::throw_switches;
use omsi_sim::traffic::{AiState, LaneBuilder, LaneKind, Network};
use omsi_trolley::WireNet;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

struct Counted;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
fn add(n: usize) {
    let now = LIVE.fetch_add(n, Ordering::Relaxed) + n;
    PEAK.fetch_max(now, Ordering::Relaxed);
    CALLS.fetch_add(1, Ordering::Relaxed);
    BYTES.fetch_add(n, Ordering::Relaxed);
}
// SAFETY: every operation forwards the original pointer/layout to System; counters allocate nothing.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            add(l.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, n) };
        if !q.is_null() {
            LIVE.fetch_sub(l.size(), Ordering::Relaxed);
            add(n);
        }
        q
    }
}
#[global_allocator]
static ALLOC: Counted = Counted;

/// `n` Y junctions 100 m apart (north), each: 80 m lane east, then a branch (north-east) or a
/// straight lane; and the wire over them with a switch at every frog.
fn world(n: usize) -> (Network, WireNet) {
    let mut net = Network::default();
    let mut wire = String::from("[trolley_net]\nvoltage 600\n[trolley_section]\nid 1\nlive 1\n");
    for k in 0..n {
        let y = k as f64 * 100.0;
        let mk = |x: f64, h: f64| {
            LaneBuilder::arc(
                DVec3::new(x, y, 0.0),
                h,
                80.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )
        };
        net.lanes.push(mk(0.0, 90.0));
        net.lanes.push(mk(80.0, 45.0));
        net.lanes.push(mk(80.0, 90.0));
        let a = k * 3;
        net.lanes[a].next = vec![a + 1, a + 2];
        net.prev.extend([vec![], vec![a], vec![a]]);
        wire += &format!(
            "[trolley_span]\nsection 1\np 0 {y} 5.5\np 40 {y} 5.5\np 80 {y} 5.5\n\
             [trolley_span]\nsection 1\np 80 {y} 5.5\np 120 {y} 5.5\np 160 {y} 5.5\n\
             [trolley_span]\nsection 1\np 80 {y} 5.5\np 100 {} 5.5\np 120 {} 5.5\n\
             [trolley_switch]\npos 80 {y} 5.5\nmode indicator\ntrigger 8\nsense 10\n",
            y + 20.0,
            y + 40.0
        );
    }
    (net, WireNet::parse(&wire))
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * p) as usize]
}

fn main() {
    const LAWS: TrafficLaws = TrafficLaws {
        let_bus_out: false,
        turn_on_red: false,
        all_way_stop: false,
        default_speed_limit_kmh: 50.0,
        speeding_tolerance_kmh: 0.0,
        speeding_tolerance_percentage: 0.0,
        uncapped: true,
    };

    let mut args = std::env::args().skip(1);
    let n: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(400);
    let per: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(3);
    let (net, wires) = world(n);
    // the cars: `per` on every junction's approach, 10-70 m before the frog, half planning the branch
    let mut cars: Vec<(AiState, DVec3, u64)> = Vec::new();
    for k in 0..n {
        for c in 0..per {
            let s = 10.0 + 60.0 * c as f32 / per.max(1) as f32;
            let mut st = AiState::new(k * 3, s, 1, &LAWS);
            st.planned_next = Some(k * 3 + 1 + (c + k) % 2);
            cars.push((
                st,
                DVec3::new(s as f64, k as f64 * 100.0, 0.0),
                cars.len() as u64,
            ));
        }
    }
    println!(
        "switches={n} cars={} (every car has one switch within 70 m)",
        cars.len()
    );
    for (name, scan) in [
        ("none", false),
        ("scan_only", true),
        ("throw_switches", true),
    ] {
        // `scan_only`: the same cars 5 km away, so every switch is looked at and none is near
        let far = name == "scan_only";
        for _ in 0..50 {
            for (st, p, id) in &cars {
                if scan {
                    let p = if far {
                        *p + DVec3::new(5000.0, 0.0, 0.0)
                    } else {
                        *p
                    };
                    std::hint::black_box(throw_switches(&wires, &net, st, p, *id));
                }
            }
        }
        let (c0, b0) = (CALLS.load(Ordering::Relaxed), BYTES.load(Ordering::Relaxed));
        let live0 = LIVE.load(Ordering::Relaxed);
        PEAK.store(live0, Ordering::Relaxed);
        let ticks = 600;
        let mut times = Vec::with_capacity(ticks);
        for _ in 0..ticks {
            let t = Instant::now();
            for (st, p, id) in &cars {
                if scan {
                    let p = if far {
                        *p + DVec3::new(5000.0, 0.0, 0.0)
                    } else {
                        *p
                    };
                    std::hint::black_box(throw_switches(&wires, &net, st, p, *id));
                }
            }
            wires.end_step();
            wires.step_switch_displays(0.1);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let calls = CALLS.load(Ordering::Relaxed) - c0;
        let bytes = BYTES.load(Ordering::Relaxed) - b0;
        let peak = PEAK.load(Ordering::Relaxed).saturating_sub(live0);
        times.sort_by(f64::total_cmp);
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        println!(
            "{name:15} mean={mean:.3} ms  p99={:.3} ms  max={:.3} ms  frame_share(p99/16.67ms)={:.1}%  \
             allocs/tick={}  bytes/tick={}  peak_heap_above_base={} B",
            pct(&times, 0.99),
            times[times.len() - 1],
            pct(&times, 0.99) / 16.667 * 100.0,
            calls / ticks,
            bytes / ticks,
            peak
        );
    }
}
