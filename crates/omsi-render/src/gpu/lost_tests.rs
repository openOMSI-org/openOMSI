use super::*;

#[test]
fn a_mapped_buffer_of_a_lost_device_is_no_end_of_the_game() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        return;
    };
    let (device, _queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let (done, ready) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = done.send(r.is_ok());
    });
    wait_gpu(&device, None).unwrap();
    assert_eq!(ready.try_recv(), Ok(true));
    assert!(mapped(buffer.slice(0..8)).is_some());
    device.destroy();
    let _ = poll_gpu(&device, wgpu::PollType::Poll);
    assert!(mapped(buffer.slice(8..16)).is_none());
    unmap(&buffer);
    // (the sun's glow maps its buffer again in the same call)
    let _ = crate::catch(|| buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {}));
    assert!(!crate::catching());
    unmap(&buffer);
    assert!(!crate::catching());
}
