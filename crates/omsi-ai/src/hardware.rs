use crate::catalogue::Model;
use serde::Serialize;

const GIB: u64 = 1024 * 1024 * 1024;
/// What the game itself needs beside a model.
const GAME_RAM: u64 = 7 * GIB;
const GAME_RAM_LEAST: u64 = 4 * GIB;
pub const GAME_VRAM: u64 = 3 * GIB;
/// With fewer processor threads than this, a large model answers too late.
const MANY_CORES: u32 = 8;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Machine {
    pub cores: u32,
    pub ram: u64,
    pub free_ram: u64,
    pub gpu: String,
    pub vram: u64,
}

impl Machine {
    /// This computer; the graphics card is known to the caller only.
    pub fn here(gpu: String, vram: u64) -> Machine {
        Machine {
            cores: std::thread::available_parallelism().map_or(1, |n| n.get() as u32),
            ram: omsi_platform::memory::physical_memory().unwrap_or(0),
            free_ram: omsi_platform::memory::available_memory().unwrap_or(0),
            gpu,
            vram,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// The graphics card has room for the model beside the game.
    Gpu,
    /// The processor runs it, with enough memory.
    Cpu,
    Tight,
    TooBig,
    Unknown,
}

/// What a model of `size` bytes takes in memory while it runs.
pub fn needed(size: u64) -> u64 {
    size + size / 8 + GIB / 2
}

/// Where a model of `size` bytes runs; `aside` of them never go to the graphics card.
pub fn fit(size: u64, aside: u64, machine: &Machine, use_gpu: bool) -> Fit {
    let need = needed(size);
    if use_gpu && machine.vram >= needed(size.saturating_sub(aside)) + GAME_VRAM {
        return Fit::Gpu;
    }
    match machine.ram {
        0 => Fit::Unknown,
        ram if ram >= need + GAME_RAM => Fit::Cpu,
        ram if ram >= need + GAME_RAM_LEAST => Fit::Tight,
        _ => Fit::TooBig,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Advice {
    /// The most capable model that runs well beside the game.
    Best,
    /// More capable still, but slower.
    Smartest,
}

/// The language models to recommend for `machine`, the best one first.
pub fn recommended<'a>(
    models: &'a [Model],
    machine: &Machine,
    use_gpu: bool,
) -> Vec<(&'a Model, Advice)> {
    let fits = |m: &Model, wanted| fit(m.size, m.aside, machine, use_gpu) == wanted;
    let most = |able: &dyn Fn(&Model) -> bool| {
        let able = models.iter().filter(|m| able(m));
        able.max_by(|a, b| a.score.total_cmp(&b.score).then(a.size.cmp(&b.size)))
    };
    let tight = || {
        let all = models.iter().filter(|m| fits(m, Fit::Tight));
        all.min_by_key(|m| m.size)
    };
    let best = most(&|m| fits(m, Fit::Gpu))
        .or_else(|| most(&|m| fits(m, Fit::Cpu) && m.tier != "large"))
        .or_else(tight);
    let Some(best) = best else {
        return Vec::new();
    };
    let more = most(&|m| fits(m, Fit::Cpu) && machine.cores >= MANY_CORES);
    let more = more.filter(|m| m.score > best.score);
    std::iter::once((best, Advice::Best))
        .chain(more.map(|m| (m, Advice::Smartest)))
        .collect()
}

/// Threads for a model on the processor: most of them stay with the game.
pub fn threads(chosen: u32, cores: u32) -> u32 {
    let most = cores.saturating_sub(1).max(1);
    if chosen > 0 {
        chosen.min(most)
    } else {
        (cores / 3).clamp(1, 6).min(most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_keeps_its_share() {
        let weak = Machine {
            ram: 8 * GIB,
            ..Machine::default()
        };
        let good = Machine {
            ram: 32 * GIB,
            vram: 8 * GIB,
            ..Machine::default()
        };
        assert_eq!(fit(GIB / 2, 0, &weak, true), Fit::Tight);
        assert_eq!(fit(4 * GIB, 0, &weak, true), Fit::TooBig);
        assert_eq!(fit(2 * GIB, 0, &good, true), Fit::Gpu);
        assert_eq!(fit(2 * GIB, 0, &good, false), Fit::Cpu);
        assert_eq!(fit(GIB, 0, &Machine::default(), true), Fit::Unknown);
        let small = Machine {
            vram: 6 * GIB,
            ..good
        };
        assert_eq!(fit(4 * GIB, 0, &small, true), Fit::Cpu);
        assert_eq!(fit(4 * GIB, 2 * GIB, &small, true), Fit::Gpu);
        assert_eq!((threads(0, 12), threads(0, 2), threads(64, 4)), (4, 1, 3));
        assert_eq!(threads(0, 1), 1);
    }

    #[test]
    fn the_most_capable_model_that_suits_the_computer_is_recommended() {
        let advice = |vram_mb: u64, ram: u64, cores: u32, gpu: bool| -> Vec<&str> {
            let machine = Machine {
                cores,
                ram: ram * GIB,
                vram: vram_mb * 1024 * 1024,
                ..Machine::default()
            };
            let list = recommended(&crate::catalogue::get().models, &machine, gpu);
            assert!(list.iter().skip(1).all(|(_, a)| *a == Advice::Smartest));
            list.iter().map(|(m, _)| &*m.id).collect()
        };
        assert_eq!(advice(12288, 32, 16, true), ["gemma-4-e4b-q4"]);
        assert_eq!(
            advice(6141, 22, 12, true),
            ["gemma-4-e2b-q4", "gemma-4-e4b-q4"]
        );
        assert_eq!(advice(6141, 22, 4, true), ["gemma-4-e2b-q4"]);
        assert_eq!(
            advice(6141, 22, 12, false),
            ["qwen3.5-2b-q5", "gemma-4-e4b-q4"]
        );
        assert_eq!(advice(0, 16, 4, true), ["qwen3.5-2b-q5"]);
        assert_eq!(advice(0, 6, 4, true), ["qwen3.5-0.8b-q4"]);
        assert!(advice(0, 4, 4, true).is_empty() && advice(0, 0, 8, true).is_empty());
    }
}
