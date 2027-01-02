use super::render::apply_params;
use super::*;

/// A mixer at 48 kHz, mono, and the game's ends of its rings.
fn shared() -> (
    Mixer,
    crate::spsc::Producer<Cmd>,
    crate::spsc::Consumer<Back>,
) {
    let s = Arc::new(Shared::new(48_000, 1, false, false));
    let (cmd_tx, cmd_rx) = crate::spsc::channel(64);
    let (back_tx, back_rx) = crate::spsc::channel(64);
    (Mixer::new(s, cmd_rx, back_tx, FIRST_ROOM), cmd_tx, back_rx)
}

fn shared_with(
    ch: usize,
) -> (
    Mixer,
    crate::spsc::Producer<Cmd>,
    crate::spsc::Consumer<Back>,
) {
    let s = Arc::new(Shared::new(48_000, ch, false, false));
    let (cmd_tx, cmd_rx) = crate::spsc::channel(64);
    let (back_tx, back_rx) = crate::spsc::channel(64);
    (Mixer::new(s, cmd_rx, back_tx, FIRST_ROOM), cmd_tx, back_rx)
}

/// A steady sound `deg` to the right of the view, 5 m away, mixed on `ch` channels with the
/// surround option on or off: how much of the sound each of the six speakers of a 5.1
/// system gets (the share of the whole energy, 0..1).
fn surround_energy(deg: f32, ch: usize, surround: bool) -> [f32; 6] {
    let (mut s, _cmd, _back) = shared_with(ch);
    s.shared.listener.store(&Listener {
        position: Vec3::ZERO,
        forward: Vec3::Y,
        right: Vec3::X,
        surround,
        ..Default::default()
    });
    let r = deg.to_radians();
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![16_384; 4_800],
    });
    let mut v = voice(clip, 1.0);
    v.params.position = Some(Vec3::new(r.sin() * 5.0, r.cos() * 5.0, 0.0));
    s.voices.push(v);
    let frames = 4_000;
    let mut out = vec![0.0f32; frames * ch];
    s.render(&mut out);
    let mut e = [0.0f32; 6];
    for i in 0..frames {
        for (c, x) in e.iter_mut().enumerate().take(ch.min(6)) {
            let y = out[i * ch + c];
            *x += y * y;
        }
    }
    let total: f32 = e.iter().sum::<f32>().max(1e-9);
    e.map(|x| x / total)
}

/// #2037: on a 5.1 device a sound is heard from the speakers it faces - the front right
/// door from the front right speaker, the rear one from the back right - and on two
/// channels, or with the option off, exactly as before.
#[test]
fn a_51_device_places_a_sound_where_it_is() {
    // (a source to the right on two speakers: mostly on the right one - `[sound_stereo]`
    // narrows the picture, as in OMSI 2, so the left is not quite silent)
    let two = surround_energy(30.0, 2, false);
    assert!(two[1] > two[0] && two[1] > 0.5 && two[0] > 0.0, "{two:?}");
    assert!(two[2..].iter().all(|x| *x == 0.0));
    // (the option off on a six-channel device: the same two)
    let off = surround_energy(30.0, 6, false);
    assert_eq!(off[0], two[0], "{off:?}");
    assert!(off[2..].iter().all(|x| *x == 0.0));
    // (on: the front right speaker takes it, the centre goes along a little)
    let front_right = surround_energy(30.0, 6, true);
    assert!(
        front_right[1] > 0.7 && front_right[2] > 0.05 && front_right[2] < front_right[1],
        "{front_right:?}"
    );
    assert!(
        front_right[0] < 0.01 && front_right[4] < 0.01 && front_right[5] < 0.01,
        "{front_right:?}"
    );
    assert_eq!(front_right[3], 0.0, "the sub-woofer gets nothing");
    // (a rear door behind on the right: the back right speaker)
    let back_right = surround_energy(110.0, 6, true);
    assert!(back_right[5] > 0.99, "{back_right:?}");
    assert!(
        back_right[1] < 0.01 && back_right[2] < 0.01,
        "{back_right:?}"
    );
    // (the engine ahead: the centre, the fronts along with it)
    let ahead = surround_energy(0.0, 6, true);
    assert!(
        ahead[2] > 0.5 && ahead[2] > ahead[0] && ahead[2] > ahead[1],
        "{ahead:?}"
    );
    assert!(ahead[4] < 0.01 && ahead[5] < 0.01, "{ahead:?}");
    // (the option on but a two-channel device: still two, as before)
    let two_on = surround_energy(30.0, 2, true);
    assert_eq!(two_on[0], two[0], "{two_on:?}");
}

fn voice(clip: Arc<Clip>, gain: f32) -> Voice {
    let mut v = Voice::new(
        1,
        clip,
        None,
        VoiceParams {
            gain,
            pitch: 1.0,
            looping: true,
            position: None,
            doppler: true,
            range: 10.0,
            lowpass_hz: 0.0,
            important: false,
            indoors: false,
            aboard: 0.0,
            vehicle: None,
        },
        0.0,
    );
    v.cur_gain = gain;
    v
}

#[test]
fn a_loop_has_no_gap_where_it_turns() {
    // a 5-frame loop of a constant level at the device rate: every output frame carries it
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![16_384; 5],
    });
    let (mut s, _, _) = shared();
    s.voices.push(voice(clip, 1.0));
    let mut out = vec![0.0f32; 64];
    s.render(&mut out);
    assert!(out.iter().all(|x| (*x - 0.5).abs() < 1e-3), "{out:?}");
}

/// A sound turned down to nothing is not mixed, and goes on where it would have been.
#[test]
fn a_sound_nobody_hears_plays_on() {
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: (0..1_000).map(|i| i * 30).collect(),
    });
    for acoustics in [false, true] {
        let (mut s, _cmd, _back) = shared_with(2);
        s.shared.listener.store(&Listener {
            forward: Vec3::Y,
            right: Vec3::X,
            acoustics,
            headphones: acoustics,
            ..Default::default()
        });
        let mut heard = voice(clip.clone(), 0.5);
        heard.params.position = Some(Vec3::Y);
        let mut unheard = voice(clip.clone(), 0.0);
        unheard.params.position = Some(Vec3::Y);
        let mut once = voice(clip.clone(), 0.0);
        once.params.looping = false;
        s.voices.extend([heard, unheard, once]);
        let mut out = vec![0.0f32; 2 * 700];
        s.render(&mut out);
        assert_eq!(s.voices.len(), 3);
        s.render(&mut out);
        assert_eq!(s.voices.len(), 2, "the one that does not loop has ended");
        assert!((s.voices[0].pos - s.voices[1].pos).abs() < 1e-6);
        s.voices[1].params.gain = 0.5;
        s.render(&mut out);
        assert!(s.voices[1].cur_gain > 0.4, "heard again");
    }
}

/// What a pure tone played off its own rate has beside itself, in dB against the tone.
#[test]
fn a_loop_played_slower_stays_clean() {
    // (a whole number of waves in the loop, so that its seam adds nothing)
    let hz = 5_510.0;
    let clip = Arc::new(Clip {
        sample_rate: 44_100,
        channels: 1,
        samples: (0..44_100)
            .map(|i| ((i as f32 / 44_100.0 * hz * std::f32::consts::TAU).sin() * 16_000.0) as i16)
            .collect(),
    });
    let e = AudioEngine::capture(48_000);
    e.set_listener(Listener {
        acoustics: true,
        ..Default::default()
    });
    e.play(
        clip,
        VoiceParams {
            pitch: 0.7,
            looping: true,
            ..Default::default()
        },
    );
    e.render_capture(24_000);
    let out: Vec<f64> = e
        .render_capture(48_000)
        .iter()
        .step_by(2)
        .map(|x| *x as f64)
        .collect();
    let w = std::f64::consts::TAU * hz as f64 * 0.7 / 48_000.0;
    let part = |f: fn(f64) -> f64| {
        let sum: f64 = out.iter().zip(0..).map(|(x, i)| x * f(w * i as f64)).sum();
        2.0 * sum / out.len() as f64
    };
    let tone = (part(f64::sin).powi(2) + part(f64::cos).powi(2)) / 2.0;
    let all = out.iter().map(|x| x * x).sum::<f64>() / out.len() as f64;
    let beside = 10.0 * ((all - tone) / tone).log10();
    assert!(beside < -38.0, "{beside} dB");
}

#[test]
fn parameters_arrive_with_the_next_block() {
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![16_384; 5],
    });
    let (mut s, mut cmds, _) = shared();
    s.voices.push(voice(clip, 1.0));
    assert!(
        cmds.push(Cmd::Params(
            1,
            VoiceParams {
                gain: 0.0,
                looping: true,
                ..Default::default()
            },
            std::time::Instant::now(),
            7
        ))
        .is_ok()
    );
    let mut out = vec![0.0f32; 4];
    s.render(&mut out);
    assert_eq!(s.voices[0].params.gain, 0.0);
    assert!(cmds.is_empty());
    assert_eq!(s.shared.taken.load(Ordering::Relaxed), 7);
}

#[test]
fn listener_vehicle_keeps_spatial_sound_at_its_original_pitch() {
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![0; 5],
    });
    let mut own = voice(clip.clone(), 1.0);
    let mut passing = voice(clip, 1.0);
    let now = std::time::Instant::now();
    for (distance, elapsed) in [(2.0, 0), (2.2, 20)] {
        let at = now + std::time::Duration::from_millis(elapsed);
        let position = Some(Vec3::new(distance, 0.0, 0.0));
        apply_params(
            &mut own,
            VoiceParams {
                position,
                doppler: false,
                ..Default::default()
            },
            at,
            Vec3::ZERO,
            true,
        );
        apply_params(
            &mut passing,
            VoiceParams {
                position,
                ..Default::default()
            },
            at,
            Vec3::ZERO,
            true,
        );
    }
    assert_eq!(own.doppler.2, 1.0);
    assert!(passing.doppler.2 < 1.0);
}

#[test]
fn a_sound_in_the_cab_is_steady_at_speed_at_any_frame_rate() {
    const METRES_A_TICK: f32 = 0.25;
    let e = AudioEngine::capture(48_000);
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![16_384; 48_000],
    });
    let bell = |ticks: u32| {
        let bus = Vec3::new(1_000.0, ticks as f32 * METRES_A_TICK, 0.0);
        VoiceParams {
            looping: true,
            position: Some(bus + Vec3::new(0.3, 0.7, 1.5)),
            range: 0.5,
            doppler: false,
            vehicle: Some(bus),
            ..Default::default()
        }
    };
    let id = e.play(clip, bell(0));
    let mut heard = Vec::new();
    for frame in 1..240u32 {
        // 240 pictures a second of a bus stepped at 60
        if frame % 4 == 0 {
            e.set_params(id, bell(frame / 4));
            heard.extend(e.render_capture(100));
        }
        let drawn = Vec3::new(1_000.0, (frame as f32 / 4.0 - 1.0) * METRES_A_TICK, 0.0);
        e.set_listener(Listener {
            position: drawn + Vec3::new(0.0, 0.0, 1.5),
            vehicle: Some(drawn),
            ..Default::default()
        });
        heard.extend(e.render_capture(100));
    }
    let left = || heard.iter().step_by(2).skip(4_800).copied();
    let (low, high) = (left().fold(f32::MAX, f32::min), left().fold(0.0, f32::max));
    assert!(low > 0.0 && high < low * 1.01, "{low} to {high}");
}

#[test]
fn a_passing_car_sounds_the_same_at_any_frame_rate() {
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![0; 5],
    });
    let shift = |frame_ms: u64| {
        let mut v = voice(clip.clone(), 1.0);
        let start = std::time::Instant::now();
        for ms in (0..1_500).step_by(frame_ms as usize) {
            let position = Some(Vec3::new(5.0 + 0.02 * ms as f32, 0.0, 0.0));
            let params = VoiceParams {
                position,
                ..v.params
            };
            let at = start + std::time::Duration::from_millis(ms);
            apply_params(&mut v, params, at, Vec3::ZERO, true);
        }
        v.doppler.2
    };
    let at_50_fps = shift(20);
    assert!(at_50_fps < 0.95, "{at_50_fps}");
    for frame_ms in [1, 2, 3, 7] {
        let other = shift(frame_ms);
        assert!((other - at_50_fps).abs() < 2e-3, "{frame_ms} ms: {other}");
    }
}

#[test]
fn a_stopped_sound_fades_out_without_a_click() {
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![16_384; 5],
    });
    let (mut s, mut cmds, mut back) = shared();
    s.voices.push(voice(clip, 1.0));
    let mut out = vec![0.0f32; 480];
    s.render(&mut out);
    let mut last = out[479];
    assert!((last - 0.5).abs() < 1e-3);
    assert!(cmds.push(Cmd::Stop(1)).is_ok());
    let late = Cmd::Params(1, s.voices[0].params, std::time::Instant::now(), 1);
    assert!(cmds.push(late).is_ok());
    for _ in 0..10 {
        s.render(&mut out);
        for x in &out {
            assert!((x - last).abs() < 0.01, "a click: {last} to {x}");
            last = *x;
        }
    }
    assert_eq!(last, 0.0);
    assert!(s.voices.is_empty() && matches!(back.pop(), Some(Back::Ended(_))));
}

/// A recording's clock is the sound it mixed, not the wall clock: a fade-in by seconds
/// played comes out the same however slowly the run goes.
#[test]
fn a_recording_goes_by_the_sound_it_mixed() {
    let e = AudioEngine::capture(48_000);
    let t0 = e.clock();
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert_eq!(e.clock(), t0);
    e.render_capture(24_000);
    assert_eq!(e.clock() - t0, std::time::Duration::from_millis(500));
}

/// The stream opened again (as when the system's output device changed) keeps playing;
/// on a machine without an output device there is nothing to follow.
#[test]
fn follows_the_output_device() {
    let e = AudioEngine::new();
    if !e.enabled {
        return;
    }
    let before = e.device.lock().name.clone();
    e.reopen.store(true, Ordering::Relaxed);
    e.device.lock().opened = std::time::Instant::now() - std::time::Duration::from_secs(2);
    e.follow_device();
    let start = std::time::Instant::now();
    while e.device.lock().opening {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(10));
        e.follow_device();
    }
    assert!(e.device.lock().playing);
    assert_eq!(e.device.lock().name, before);
    assert!(!e.reopen.load(Ordering::Relaxed));
}

/// A voice at `d` metres in front of the listener, heard at full gain whatever `d` is.
fn far_voice(clip: Arc<Clip>, d: f32) -> Voice {
    let mut v = voice(clip, 1.0);
    v.params.position = Some(Vec3::new(0.0, 0.0, -d));
    v.params.range = 1.0e6;
    v.params.doppler = false;
    v
}

/// A capture engine mixes on demand, with its own clock.
#[test]
fn a_capture_mixes_voices_on_demand() {
    let e = AudioEngine::capture(48_000);
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![8_192; 4_800],
    });
    e.play(
        clip,
        VoiceParams {
            gain: 1.0,
            looping: true,
            ..Default::default()
        },
    );
    let t0 = e.shared.now();
    let a = e.render_capture(4_800);
    assert_eq!(a.len(), 9_600);
    assert!(
        (e.shared.now() - t0).as_millis() == 100,
        "the clock moves with the sound"
    );
    assert!(a[2000..].iter().all(|x| (*x - 0.25).abs() < 0.01));
    assert!(
        AudioEngine::new_for_test_device_less()
            .render_capture(10)
            .is_empty()
    );
}

/// What the game asks and tells a voice never waits for a block being mixed (the mixer
/// holds the voices a whole block); a voice that ended by itself is gone once mixed, one
/// stopped at once.
#[test]
fn the_game_never_waits_for_the_mixer() {
    let e = AudioEngine::capture(48_000);
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![8_192; 480],
    });
    let short = e.play(clip.clone(), VoiceParams::default());
    let looped = e.play(
        clip.clone(),
        VoiceParams {
            looping: true,
            ..Default::default()
        },
    );
    e.render_capture(4_800);
    assert!(!e.is_playing(short) && e.is_playing(looped) && e.voice_count() == 1);
    // (a block being mixed: the mixer held for half a second)
    let (mixer, (tx, rx)) = (e.mixer.clone(), std::sync::mpsc::channel());
    let mixing = std::thread::spawn(move || {
        mixer.with(|_| {
            tx.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(500));
        })
    });
    rx.recv().unwrap();
    let t = std::time::Instant::now();
    e.set_params(
        looped,
        VoiceParams {
            gain: 0.5,
            looping: true,
            ..Default::default()
        },
    );
    let other = e.play(clip, VoiceParams::default());
    e.set_radio_fx(other, Default::default());
    let asked = (
        e.is_playing(looped),
        e.voice_state(looped).map(|s| s.1),
        e.is_playing(other),
    );
    e.stop(other);
    assert!(
        t.elapsed() < std::time::Duration::from_millis(250),
        "the game waited for the mixer"
    );
    assert_eq!(
        (asked, e.is_playing(other)),
        ((true, Some(1.0), true), false)
    );
    mixing.join().unwrap();
    e.render_capture(480);
    assert_eq!(e.voice_state(looped).map(|s| s.1), Some(0.5));
    assert_eq!(e.mixer.with(|m| m.voices.len()), 1);
}

impl AudioEngine {
    fn new_for_test_device_less() -> AudioEngine {
        AudioEngine::silent()
    }
}

/// A stream with its effects all at 0 plays exactly as one never given any; with the
/// speaker on it does not.
#[test]
fn a_stream_with_no_effects_is_bit_identical() {
    let render = |fx: Option<crate::radio_fx::RadioFxParams>| {
        let e = AudioEngine::capture(48_000);
        let buf = Arc::new(crate::stream::StreamBuf::default());
        buf.push(
            48_000,
            (0..48_000 * 3).map(|i| {
                let t = i as f32 / 48_000.0;
                [
                    (t * 440.0 * std::f32::consts::TAU).sin() * 0.5,
                    (t * 660.0 * std::f32::consts::TAU).sin() * 0.4,
                ]
            }),
        );
        let id = e.play_stream(
            buf,
            VoiceParams {
                gain: 0.8,
                ..Default::default()
            },
        );
        if let Some(p) = fx {
            e.set_radio_fx(id, p);
        }
        e.render_capture(48_000 * 2)
    };
    let plain = render(None);
    assert!(plain.iter().any(|x| x.abs() > 0.1));
    let off = render(Some(Default::default()));
    assert!(
        plain
            .iter()
            .zip(&off)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    let speaker = render(Some(crate::radio_fx::RadioFxParams {
        speaker: 1.0,
        ..Default::default()
    }));
    assert!(
        plain
            .iter()
            .zip(&speaker)
            .any(|(a, b)| (a - b).abs() > 0.01)
    );
}

/// The one-pole low-pass of a voice heard through the bodywork: a 5 kHz tone through
/// 500 Hz comes out some 20 dB down, a 100 Hz one hardly touched.
#[test]
fn the_voice_low_pass_follows_its_corner() {
    let level = |hz: f32| {
        let n = 48_000usize;
        let samples: Vec<i16> = (0..n)
            .map(|i| ((i as f32 / 48_000.0 * hz * std::f32::consts::TAU).sin() * 16_000.0) as i16)
            .collect();
        let clip = Arc::new(Clip {
            sample_rate: 48_000,
            channels: 1,
            samples,
        });
        let (mut s, _, _) = shared();
        let mut v = voice(clip, 1.0);
        v.params.lowpass_hz = 500.0;
        v.params.looping = false;
        s.voices.push(v);
        let mut out = vec![0.0f32; n];
        s.render(&mut out);
        let tail = &out[n / 2..];
        (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt()
            / (16_000.0 / 32_768.0 / 2f32.sqrt())
    };
    let high = 20.0 * level(5_000.0).log10();
    assert!((high + 20.0).abs() < 1.5, "{high} dB");
    assert!(level(100.0) > 0.97);
}

#[test]
fn a_low_pass_switched_on_starts_from_the_sound() {
    let mut v = voice(
        Arc::new(Clip {
            sample_rate: 48_000,
            channels: 1,
            samples: vec![0; 4],
        }),
        1.0,
    );
    v.lp = [0.7, -0.7];
    apply_params(
        &mut v,
        VoiceParams {
            lowpass_hz: 800.0,
            ..Default::default()
        },
        std::time::Instant::now(),
        Vec3::ZERO,
        true,
    );
    assert!(v.lp_fresh);
    apply_params(
        &mut v,
        VoiceParams {
            lowpass_hz: 0.0,
            ..Default::default()
        },
        std::time::Instant::now(),
        Vec3::ZERO,
        true,
    );
    let mut w = voice(
        Arc::new(Clip {
            sample_rate: 48_000,
            channels: 1,
            samples: vec![0; 4],
        }),
        1.0,
    );
    apply_params(
        &mut w,
        VoiceParams {
            lowpass_hz: 0.0,
            ..Default::default()
        },
        std::time::Instant::now(),
        Vec3::ZERO,
        true,
    );
    assert!(!w.lp_fresh);
}

/// The mixer cuts no voice, near or far: `[sound_maxcount]` cuts whole sound packs
/// before they play (`crate::packs`).
#[test]
fn every_voice_is_mixed_however_many_there_are() {
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![64; 100],
    });
    let (mut s, _, _) = shared();
    for k in 0..250 {
        s.voices
            .push(far_voice(clip.clone(), if k < 50 { 900.0 } else { 5.0 }));
    }
    let mut out = vec![0.0f32; 16];
    s.render(&mut out);
    let expect = 250.0 * 64.0 / 32_768.0;
    assert!((out[0] - expect).abs() < 1e-3, "{} vs {expect}", out[0]);
}

/// More voices than the mixer had room for at first: room is made on the game's side
/// (the mixer never grows a list), and the voices that end come back to the game, which
/// lets go of their clips.
#[test]
fn room_is_made_by_the_game_and_ended_voices_come_back() {
    let e = AudioEngine::capture(48_000);
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![64; 48],
    });
    let ids: Vec<VoiceId> = (0..FIRST_ROOM * 3)
        .map(|_| e.play(clip.clone(), VoiceParams::default()))
        .collect();
    e.render_capture(16);
    let cap = e.mixer.with(|m| (m.voices.len(), m.voices.capacity()));
    assert_eq!(cap.0, FIRST_ROOM * 3);
    assert!(
        cap.1 >= FIRST_ROOM * 3 && e.game.lock().room == cap.1,
        "{cap:?}"
    );
    e.render_capture(480);
    assert!(ids.iter().all(|id| !e.is_playing(*id)) && e.voice_count() == 0);
    assert_eq!(
        Arc::strong_count(&clip),
        1,
        "the ended voices' clips are let go of"
    );
    assert_eq!(e.game.lock().in_mixer, 0);
}

/// Commands beyond the ring's room wait on the game's side and arrive in order.
#[test]
fn commands_beyond_the_ring_arrive_in_order() {
    let e = AudioEngine::capture(48_000);
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![64; 48],
    });
    let id = e.play(
        clip,
        VoiceParams {
            looping: true,
            ..Default::default()
        },
    );
    for k in 0..RING + 100 {
        e.set_params(
            id,
            VoiceParams {
                gain: k as f32,
                looping: true,
                ..Default::default()
            },
        );
    }
    assert!(!e.game.lock().overflow.is_empty());
    assert_eq!(e.voice_state(id).map(|s| s.0.gain), Some(1.0));
    e.render_capture(16);
    assert_eq!(
        e.voice_state(id).map(|s| s.0.gain),
        Some((RING + 99) as f32)
    );
    assert_eq!(
        e.mixer.with(|m| m.voices[0].params.gain),
        (RING + 99) as f32
    );
}

/// The peak of a busy mix (four full voices, twice full scale) at `master`, once the limiter
/// has settled.
fn busy_peak(master: f32) -> f32 {
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![16_384; 5],
    });
    let (mut s, _, _) = shared();
    s.shared.listener.store(&Listener {
        master,
        ..Listener::default()
    });
    for _ in 0..4 {
        s.voices.push(voice(clip.clone(), 1.0));
    }
    let mut out = vec![0.0f32; 4800];
    s.render(&mut out);
    s.render(&mut out);
    out.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

#[test]
fn the_master_volume_turns_a_busy_street_down_too() {
    // (the master was put in before the limiter: a mix past full scale, turned down by it,
    // was turned back up as much as the slider took off, and the slider did nothing)
    let full = busy_peak(1.0);
    let half = busy_peak(0.5);
    let quarter = busy_peak(0.25);
    assert!((half / full - 0.5).abs() < 0.02, "{full} {half}");
    assert!((quarter / full - 0.25).abs() < 0.02, "{full} {quarter}");
    assert_eq!(busy_peak(0.0), 0.0);
}

/// A noise at `at` heard for a second with the listener `l`: each channel's energy, and that
/// of its treble.
fn spaced(l: Listener, at: Vec3, hidden: f32, echo: bool) -> ([f32; 2], f32) {
    let e = AudioEngine::capture(48_000);
    e.set_listener(l);
    let mut x = 1u32;
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: (0..24_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 16) as i16 / 4
            })
            .collect(),
    });
    if echo {
        let mut tail = vec![0i16; 48_000];
        tail[0] = 32_000;
        for (i, s) in tail.iter_mut().enumerate().skip(1_000) {
            *s = if i % 97 == 0 { 9_000 } else { 0 };
        }
        let place = Arc::new(Clip {
            sample_rate: 48_000,
            channels: 1,
            samples: tail,
        });
        e.set_echo(place.clone(), place);
    }
    e.play(
        clip,
        VoiceParams {
            gain: 0.5,
            looping: !echo,
            position: Some(at),
            range: 10.0,
            ..Default::default()
        },
    );
    e.look_around(|_, _| (hidden, None));
    // (the first half second lets the building's filter settle, and the noise end)
    e.render_capture(30_000);
    let out = e.render_capture(18_000);
    let energy = |c: usize| out.iter().skip(c).step_by(2).map(|x| x * x).sum::<f32>();
    let treble = out
        .windows(3)
        .step_by(2)
        .map(|w| (w[2] - w[0]).powi(2))
        .sum::<f32>();
    ([energy(0), energy(1)], treble / energy(0).max(1e-9))
}

#[test]
fn headphones_place_a_sound_and_the_switch_off_changes_nothing() {
    let at = Vec3::new(9.0, 0.0, 0.0);
    let ([l0, r0], _) = spaced(Listener::default(), at, 1.0, false);
    assert!(r0 / l0 < 4.0, "OMSI's pan: 5 dB");
    let phones = Listener {
        headphones: true,
        ..Default::default()
    };
    let ([l, r], _) = spaced(phones, at, 1.0, false);
    assert!(r / l > 10.0, "{l} {r}");
    assert!(
        (0.3..4.0).contains(&((l + r) / (l0 + r0))),
        "as loud: {l} {r}, {l0} {r0}"
    );
}

#[test]
fn a_building_dulls_and_quiets_and_a_tunnel_rings() {
    let on = Listener {
        acoustics: true,
        ..Default::default()
    };
    let at = Vec3::new(0.0, 40.0, 0.0);
    let ([seen, _], bright) = spaced(on, at, 0.0, false);
    let ([hidden, _], dull) = spaced(on, at, 1.0, false);
    assert!(hidden < seen * 0.1 && hidden > 0.0, "{hidden} {seen}");
    assert!(dull < bright * 0.5, "{dull} {bright}");
    let tunnel = Listener {
        echo: [1.0, 0.0],
        ..on
    };
    let ([after, _], _) = spaced(tunnel, at, 0.0, true);
    let ([nothing, _], _) = spaced(on, at, 0.0, true);
    assert!(after > 1e-3 && nothing < 1e-6, "{after} {nothing}");
}

#[test]
fn a_stereo_recording_keeps_its_width_on_headphones() {
    let e = AudioEngine::capture(48_000);
    e.set_listener(Listener {
        headphones: true,
        ..Default::default()
    });
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 2,
        samples: (0..48_000)
            .flat_map(|i| {
                let x = ((i as f32 * 0.1).sin() * 8_000.0) as i16;
                [x, -x]
            })
            .collect(),
    });
    e.play(
        clip,
        VoiceParams {
            looping: true,
            position: Some(Vec3::new(0.0, 2.0, 0.0)),
            ..Default::default()
        },
    );
    let out = e.render_capture(24_000);
    let side: f32 = out.chunks_exact(2).map(|s| (s[0] - s[1]).abs()).sum();
    assert!(side / 24_000.0 > 0.1, "{side}");
}

/// Half a second of noise at `at`, only its two channels' difference: the energy and the share
/// of the treble while it plays, and the energy from 0.05 s after its end.
fn aboard(l: Listener, at: Vec3, aboard: f32) -> [f32; 3] {
    let e = AudioEngine::capture(48_000);
    e.set_listener(l);
    let mut x = 1u32;
    let samples = (0..24_000).flat_map(|_| {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let s = (x >> 16) as i16 / 4;
        [s, if l.headphones { -s } else { s }]
    });
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 2,
        samples: samples.collect(),
    });
    e.play(
        clip,
        VoiceParams {
            position: Some(at),
            range: 10.0,
            aboard,
            ..Default::default()
        },
    );
    let out = e.render_capture(24_000);
    e.render_capture(2_400);
    let after = e.render_capture(12_000);
    let energy = |x: &[f32]| x.iter().map(|x| x * x).sum::<f32>();
    let treble: f32 = out.windows(3).map(|w| (w[2] - w[0]).powi(2)).sum();
    [energy(&out), treble / energy(&out), energy(&after)]
}

#[test]
fn the_buss_own_engine_is_heard_behind_with_its_width() {
    let l = Listener {
        headphones: true,
        ..Default::default()
    };
    let at = Vec3::new(0.0, 9.0, 0.0);
    let [ahead, bright, _] = aboard(l, at, 1.0);
    let [behind, dull, _] = aboard(l, -at, 1.0);
    assert!(dull < bright * 0.8, "{dull} {bright}");
    assert!(behind > ahead * 0.1, "{behind} {ahead}");
    let (a, b) = (aboard(l, at, 0.0), aboard(l, -at, 0.0));
    assert!((a[1] / b[1] - 1.0).abs() < 0.01, "{a:?} {b:?}");
}

#[test]
fn the_bus_rings_inside_only() {
    let l = Listener {
        acoustics: true,
        ..Default::default()
    };
    let at = Vec3::new(0.0, -9.0, 0.0);
    let ([loud, _, after], [_, _, outside]) = (aboard(l, at, 1.0), aboard(l, at, 0.0));
    assert!(after > loud * 1e-5 && after < loud * 0.01, "{after} {loud}");
    assert!(outside < after * 1e-3, "{outside} {after}");
}

/// Each channel's loudness frame by frame from a click 9 m ahead on, the walls already heard.
fn click(l: Listener, hidden: Option<Vec3>) -> [Vec<f32>; 2] {
    let e = AudioEngine::capture(48_000);
    e.set_listener(l);
    let mut samples = vec![0i16; 48_000];
    samples[24_000..24_010].fill(20_000);
    e.play(
        Arc::new(Clip {
            sample_rate: 48_000,
            channels: 1,
            samples,
        }),
        VoiceParams {
            position: Some(Vec3::new(0.0, 9.0, 0.0)),
            range: 10.0,
            ..Default::default()
        },
    );
    e.look_around(|_, _| (hidden.is_some() as u8 as f32, hidden));
    for _ in 0..50 {
        e.render_capture(480);
    }
    let out = e.render_capture(12_000);
    [0, 1].map(|c| out.iter().skip(c).step_by(2).map(|x| x.abs()).collect())
}

#[test]
fn a_wall_throws_a_sound_back_from_its_side_as_late_as_it_is_far() {
    let mut walls = [0.0; WALLS];
    walls[3] = 17.15;
    let l = Listener {
        acoustics: true,
        headphones: true,
        walls,
        ..Default::default()
    };
    let [left, right] = click(l, None);
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, x| m.max(*x));
    // (34.3 m there and back: 0.1 s)
    let back = |x: &[f32]| peak(&x[4_700..5_100]);
    let direct = peak(&right[..1_000]);
    assert!(back(&right) > direct * 0.02 && back(&right) < direct * 0.5);
    assert!(back(&right) > back(&left) * 2.0, "from the right");
    assert!(
        peak(&right[2_000..4_600]) < back(&right) * 0.05,
        "not before"
    );
    walls[3] = 0.0;
    let [_, none] = click(Listener { walls, ..l }, None);
    assert!(back(&none) < 1e-5, "{}", back(&none));
}

#[test]
fn a_hidden_sound_comes_round_the_corner() {
    let l = Listener {
        acoustics: true,
        headphones: true,
        ..Default::default()
    };
    let energy = |x: &Vec<f32>| x.iter().map(|x| x * x).sum::<f32>();
    let [left, right] = click(l, Some(Vec3::new(0.0, 5.0, 0.0)));
    assert!((energy(&left) / energy(&right) - 1.0).abs() < 0.1, "ahead");
    let [left, right] = click(l, Some(Vec3::new(5.0, 0.0, 0.0)));
    assert!(energy(&right) > energy(&left) * 2.0, "from the right");
}

/// Both channels, the ends of a loop and those of a sound played once.
#[test]
fn a_clip_is_read_the_same_by_every_way() {
    let x = |i: usize| ((i * 7919) % 30_011) as i16;
    let clip = |channels: u16| Clip {
        sample_rate: 48_000,
        channels,
        samples: (0..12 * channels as usize).map(x).collect(),
    };
    for (channels, looping) in [(1, true), (2, true), (3, true), (1, false), (2, false)] {
        let (c, n) = (clip(channels), channels as usize);
        for i in 0..12usize {
            let four = |side: usize| {
                [i as isize - 1, i as isize, i as isize + 1, i as isize + 2].map(|k| {
                    let k = if looping {
                        k.rem_euclid(12)
                    } else {
                        k.clamp(0, 11)
                    };
                    x(k as usize * n + side) as f32 / 32_768.0
                })
            };
            let (l, r) = render::clip_at(&c, 12, i, 0.3, looping);
            let (wl, wr) = (four(0), four(1.min(n - 1)));
            assert!((l - render::cubic(wl, 0.3)).abs() < 1e-5, "{channels} {i}");
            assert!((r - render::cubic(wr, 0.3)).abs() < 1e-5, "{channels} {i}");
        }
    }
}

/// The acoustics and the headphones switched while an engine runs beside a wall: no step in the
/// sound, and nothing left of what played before they were last on.
#[test]
fn switching_the_acoustics_does_not_click() {
    let l = |acoustics, headphones| Listener {
        acoustics,
        headphones,
        echo: [0.6, 0.6],
        walls: [8.0; WALLS],
        ..Default::default()
    };
    let tone = Arc::new(Clip {
        sample_rate: 44_100,
        channels: 1,
        samples: (0..44_100)
            .map(|i| {
                ((i as f32 / 44_100.0 * 200.0 * std::f32::consts::TAU).sin() * 16_000.0) as i16
            })
            .collect(),
    });
    let place = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: (0..48_000)
            .map(|i| {
                if i == 0 {
                    32_000
                } else {
                    (i * 7919 % 4_001) as i16
                }
            })
            .collect(),
    });
    let step = |out: &[f32]| {
        let bend = |w: &[f32]| (w[4] - 2.0 * w[2] + w[0]).abs();
        out.windows(5).map(bend).fold(0.0f32, f32::max)
    };
    let e = AudioEngine::capture(48_000);
    e.set_echo(place.clone(), place);
    e.look_around(|_, _| (0.0, None));
    e.set_listener(l(true, true));
    let engine = e.play(
        tone,
        VoiceParams {
            gain: 0.3,
            looping: true,
            position: Some(Vec3::new(6.0, 3.0, 0.0)),
            ..Default::default()
        },
    );
    let ways = [
        (false, false),
        (true, false),
        (false, false),
        (true, true),
        (false, true),
    ];
    for (acoustics, headphones) in ways.into_iter().chain([(true, true)]) {
        e.render_capture(48_000);
        let steady = step(&e.render_capture(24_000));
        e.set_listener(l(acoustics, headphones));
        let turned = step(&e.render_capture(24_000));
        let after = step(&e.render_capture(24_000));
        assert!(
            turned < steady.max(after) * 1.5,
            "to {acoustics} {headphones}: {turned}, else {steady} and {after}"
        );
    }
    e.set_listener(l(false, false));
    e.render_capture(4_800);
    e.stop(engine);
    e.render_capture(4_800);
    e.set_listener(l(true, true));
    let after = e.render_capture(48_000);
    assert!(after.iter().all(|x| x.abs() < 1e-4), "an old echo");
}

/// `cargo test --release -p omsi-audio -- --ignored --nocapture what_the_acoustics_cost`
#[test]
#[ignore]
fn what_the_acoustics_cost() {
    let ways = [(false, false), (false, true), (true, false), (true, true)];
    for (rate, (headphones, acoustics)) in [48_000, 96_000, 192_000]
        .into_iter()
        .flat_map(|r| ways.map(|w| (r, w)))
    {
        let e = AudioEngine::capture(rate);
        let noise = |n: usize| {
            Arc::new(Clip {
                sample_rate: 48_000,
                channels: 1,
                samples: (0..n).map(|i| (i * 7919 % 30_011) as i16).collect(),
            })
        };
        e.set_echo(noise(120_000), noise(76_000));
        for k in 0..80 {
            e.play(
                noise(9_000 + k),
                VoiceParams {
                    looping: true,
                    gain: 0.2,
                    position: Some(Vec3::new(k as f32 - 40.0, 12.0, 0.0)),
                    ..Default::default()
                },
            );
        }
        let mut blocks = Vec::new();
        for b in 0..940 {
            e.set_listener(Listener {
                position: Vec3::new(0.0, b as f32 * 0.02, 0.0),
                headphones,
                acoustics,
                echo: [0.6, 0.6],
                walls: std::array::from_fn(|k| if k % 3 == 0 { 8.0 } else { 0.0 }),
                ..Default::default()
            });
            e.look_around(|_, _| (0.3, Some(Vec3::new(9.0, 9.0, 0.0))));
            let t = std::time::Instant::now();
            e.render_capture(512 * rate as usize / 48_000);
            let t = t.elapsed().as_secs_f64();
            if b > 0 {
                blocks.push(t);
            }
        }
        blocks.sort_by(f64::total_cmp);
        let at = |share: f64| blocks[(blocks.len() as f64 * share) as usize] * 1e3;
        println!(
            "{rate} Hz, headphones {headphones}, acoustics {acoustics}: a 10.67 ms block takes {:.2} ms (99 of 100: {:.2}, worst {:.2})",
            at(0.5),
            at(0.99),
            at(0.9999)
        );
    }
}

/// A tunnel's reverb is the street's: the radio in the cab stays dry (#5451).
#[test]
fn the_radio_in_the_cab_does_not_echo_in_a_tunnel() {
    let tail = |indoors: bool| {
        let clip = Arc::new(Clip {
            sample_rate: 48_000,
            channels: 1,
            samples: vec![16_384; 4_800],
        });
        let (mut s, _cmd, _back) = shared();
        s.shared.listener.store(&Listener {
            reverb_time: 2.0,
            reverb_mix: 0.8,
            ..Default::default()
        });
        let mut v = voice(clip, 1.0);
        v.params.looping = false;
        v.params.indoors = indoors;
        s.voices.push(v);
        let mut out = vec![0.0f32; 24_000];
        s.render(&mut out);
        out[9_600..].iter().map(|x| x * x).sum::<f32>()
    };
    assert!(tail(false) > 0.01, "{}", tail(false));
    assert_eq!(tail(true), 0.0);
}
