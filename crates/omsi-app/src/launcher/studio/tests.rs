use super::*;

type Ends = (Sender<Gpu>, Sender<Result<Renderer, String>>);

fn studio(options: RenderOptions) -> (Studio, Ends) {
    let (gpu, opened) = channel();
    let (tx, done) = channel();
    let making = Some(Making {
        options,
        opened,
        done,
        until: Instant::now() + HUNG_AFTER,
        made: 0,
        count: || 0,
    });
    (
        Studio {
            making,
            ..Default::default()
        },
        (gpu, tx),
    )
}

#[test]
fn a_failure_is_kept_until_the_preview_is_asked_for_again() {
    let options = RenderOptions::default();
    let mut showroom = std::mem::ManuallyDrop::new(Showroom::new());
    let (mut s, (_gpu, tx)) = studio(options);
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
    let (mut s, (gpu, tx)) = studio(old);
    gpu.send(no_gpu()).unwrap();
    s.take_made(old, &mut showroom);
    assert!(s.gpu.is_some());
    s.take_made(new, &mut showroom);
    assert!(s.gpu.is_none(), "nothing more is read for the old device");
    tx.send(Err("old".into())).unwrap();
    s.take_made(new, &mut showroom);
    assert!(s.making.is_none() && s.error().is_none() && s.options.is_none());
}

#[test]
fn a_driver_that_does_not_answer_ends_the_wait() {
    let options = RenderOptions::default();
    let mut showroom = std::mem::ManuallyDrop::new(Showroom::new());
    let (mut s, _ends) = studio(options);
    s.making.as_mut().unwrap().until = Instant::now();
    s.advance(options, &mut showroom);
    assert!(s.error().is_some() && s.making.is_some());
    s.close();
}

#[test]
fn a_driver_that_still_compiles_is_not_taken_for_hung() {
    let options = RenderOptions::default();
    let mut showroom = std::mem::ManuallyDrop::new(Showroom::new());
    let (mut s, _ends) = studio(options);
    let m = s.making.as_mut().unwrap();
    (m.until, m.count) = (Instant::now(), || 1);
    s.take_made(options, &mut showroom);
    assert!(s.error().is_none());
    s.making.as_mut().unwrap().until = Instant::now();
    s.take_made(options, &mut showroom);
    assert!(s.error().is_some(), "nothing more was made");
}

#[test]
fn a_driver_hung_on_other_options_ends_the_wait_too() {
    let old = RenderOptions::default();
    let new = RenderOptions { msaa: 1, ..old };
    let mut showroom = std::mem::ManuallyDrop::new(Showroom::new());
    let (mut s, (_gpu, tx)) = studio(old);
    s.making.as_mut().unwrap().until = Instant::now();
    s.advance(new, &mut showroom);
    assert!(s.error().is_some() && s.making.is_some());
    tx.send(Err("old".into())).unwrap();
    s.take_made(new, &mut showroom);
    assert!(
        s.error().is_none() && s.making.is_none(),
        "the new one is made"
    );
}

fn no_gpu() -> Gpu {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    Gpu {
        device,
        queue,
        mesh_pages: false,
    }
}

#[test]
fn only_a_preview_left_out_for_its_driver_is_said_so() {
    let (mut s, _ends) = studio(RenderOptions::default());
    s.error = Some("no driver".into());
    assert!(!s.left_out());
    s.error = Some(LEFT_OUT.into());
    assert!(s.left_out());
    s.retry();
    assert!(!s.left_out());
}
