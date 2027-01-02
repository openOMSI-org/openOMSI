use serde::Serialize;

const GIB: u64 = 1024 * 1024 * 1024;
/// What the game itself needs beside a model.
const GAME_RAM: u64 = 7 * GIB;
const GAME_RAM_LEAST: u64 = 4 * GIB;
pub const GAME_VRAM: u64 = 3 * GIB;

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

pub fn fit(size: u64, machine: &Machine, use_gpu: bool) -> Fit {
    let need = needed(size);
    if use_gpu && machine.vram >= need + GAME_VRAM {
        return Fit::Gpu;
    }
    match machine.ram {
        0 => Fit::Unknown,
        ram if ram >= need + GAME_RAM => Fit::Cpu,
        ram if ram >= need + GAME_RAM_LEAST => Fit::Tight,
        _ => Fit::TooBig,
    }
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
        assert_eq!(fit(GIB / 2, &weak, true), Fit::Tight);
        assert_eq!(fit(4 * GIB, &weak, true), Fit::TooBig);
        assert_eq!(fit(2 * GIB, &good, true), Fit::Gpu);
        assert_eq!(fit(2 * GIB, &good, false), Fit::Cpu);
        assert_eq!(fit(GIB, &Machine::default(), true), Fit::Unknown);
        assert_eq!((threads(0, 12), threads(0, 2), threads(64, 4)), (4, 1, 3));
        assert_eq!(threads(0, 1), 1);
    }
}
