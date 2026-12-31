use super::*;
use wgpu::DeviceType;

#[test]
fn the_gpu_path_is_chosen_only_where_it_pays() {
    // (the measured win: the enhanced animation on a discrete card)
    assert!(gpu_skinning_allowed(
        DeviceType::DiscreteGpu,
        true,
        false,
        false
    ));
    // (the original animation keeps seated bodies still: posing costs 0.33 ms a frame)
    assert!(!gpu_skinning_allowed(
        DeviceType::DiscreteGpu,
        false,
        false,
        false
    ));
    // (integrated graphics showed no gain)
    for chip in [
        DeviceType::IntegratedGpu,
        DeviceType::VirtualGpu,
        DeviceType::Cpu,
        DeviceType::Other,
    ] {
        assert!(
            !gpu_skinning_allowed(chip, true, false, false),
            "{chip:?} must keep the CPU path"
        );
    }
}

#[test]
fn the_flags_force_either_path() {
    // (an A/B on an integrated chip or with the original animation)
    assert!(gpu_skinning_allowed(
        DeviceType::IntegratedGpu,
        false,
        false,
        true
    ));
    assert!(!gpu_skinning_allowed(
        DeviceType::DiscreteGpu,
        true,
        true,
        false
    ));
    // (the CPU flag wins when both are set)
    assert!(!gpu_skinning_allowed(
        DeviceType::DiscreteGpu,
        true,
        true,
        true
    ));
}
