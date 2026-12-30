//! A long recording played from its file's own bytes, decoded a second ahead while it plays:
//! a minute of stereo takes 10 MB decoded and 0.6 as it ships, and the ambience plays a dozen
//! at once. One thread reads for all of them.

use crate::stream::StreamBuf;
use crate::wav::{Decoder, stereo_frame};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

/// Frames a recording's buffer holds, and those kept in it.
const RING: usize = 1 << 16;
const AHEAD: usize = 44_100;

/// Read while it plays; dropping it ends the sound.
pub struct Recording {
    pub(crate) buf: Arc<StreamBuf>,
    seconds: Arc<OnceLock<f64>>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.buf.close();
    }
}

impl Recording {
    /// The recording at `path`, opened in the background (see [`Recording::seconds`]).
    pub(crate) fn open(path: &Path) -> Recording {
        static READER: LazyLock<Sender<Job>> = LazyLock::new(|| {
            let (send, jobs) = channel();
            let spawned = std::thread::Builder::new()
                .name("recordings".into())
                .spawn(move || read_all(&jobs));
            if let Err(e) = spawned {
                log::warn!("recordings: no thread to read them: {e}");
            }
            send
        });
        let r = Recording {
            buf: Arc::new(StreamBuf::with_buffering(RING, 0.2, 0.2, 0.6)),
            seconds: Default::default(),
        };
        let job = Job {
            path: path.to_path_buf(),
            buf: r.buf.clone(),
            seconds: r.seconds.clone(),
        };
        if READER.send(job).is_err() {
            r.fail();
        }
        r
    }

    /// Decoded whole, here and now: for a sound track mixed faster or slower than it plays.
    pub(crate) fn whole(path: &Path) -> Recording {
        let clip = crate::mixer::read_clip(path);
        let frames = clip.as_ref().map_or(0, |c| c.frames());
        let r = Recording {
            buf: Arc::new(StreamBuf::with_buffering(frames, 0.0, 0.0, 0.0)),
            seconds: Default::default(),
        };
        match clip.filter(|c| c.frames() > 0) {
            Some(c) => {
                let _ = r.seconds.set(frames as f64 / c.sample_rate as f64);
                let stereo = |f: &[i16]| [f[0], f[f.len() - 1]].map(|s| s as f32 / 32768.0);
                let frames = c.samples.chunks_exact(c.channels as usize).map(stereo);
                r.buf.push(c.sample_rate, frames);
                r.buf.complete();
            }
            None => r.fail(),
        }
        r
    }

    fn fail(&self) {
        let _ = self.seconds.set(0.0);
        self.buf.close();
    }

    /// How long it is, once it is open and ready to play; 0 when it cannot be read.
    pub fn seconds(&self) -> Option<f64> {
        self.seconds.get().copied()
    }

    /// Played to its end, or not to be read.
    pub fn is_over(&self) -> bool {
        self.buf.is_over()
    }
}

struct Job {
    path: PathBuf,
    buf: Arc<StreamBuf>,
    seconds: Arc<OnceLock<f64>>,
}

/// One recording as it is read.
struct Reading {
    decoder: Decoder,
    buf: Arc<StreamBuf>,
    ended: bool,
}

impl Reading {
    fn open(job: &Job) -> anyhow::Result<Reading> {
        let bytes: Arc<[u8]> = crate::mixer::read_sound(&job.path)?.into();
        let seconds = Decoder::new(bytes.clone())?.length()?;
        let mut r = Reading {
            decoder: Decoder::new(bytes)?,
            buf: job.buf.clone(),
            ended: false,
        };
        r.fill();
        let _ = job.seconds.set(seconds);
        Ok(r)
    }

    /// Decode as far ahead as is wanted. False once it is over or nobody plays it any more.
    fn fill(&mut self) -> bool {
        while !self.ended && !self.buf.is_closed() && self.buf.waiting() < AHEAD {
            match self.decoder.next() {
                Ok(Some((rate, channels, samples))) => {
                    let frames = samples.chunks_exact(channels.max(1));
                    self.buf.push(rate, frames.map(stereo_frame));
                }
                Ok(None) => self.ended = true,
                Err(e) => {
                    log::warn!("recording: {e}");
                    self.ended = true;
                }
            }
        }
        if self.ended {
            self.buf.complete();
            if self.buf.is_over() {
                self.buf.close();
            }
        }
        !self.buf.is_closed()
    }
}

fn read_all(jobs: &Receiver<Job>) {
    let mut playing: Vec<Reading> = Vec::new();
    loop {
        let job = if playing.is_empty() {
            jobs.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            jobs.recv_timeout(Duration::from_millis(100))
        };
        let mut new: VecDeque<Job> = match job {
            Ok(job) => [job].into(),
            Err(RecvTimeoutError::Timeout) => VecDeque::new(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        new.extend(jobs.try_iter());
        // (those that play come first: opening one waits for the disk)
        loop {
            playing.retain_mut(Reading::fill);
            let Some(job) = new.pop_front() else { break };
            if job.buf.is_closed() {
                continue;
            }
            match Reading::open(&job) {
                Ok(r) => playing.push(r),
                Err(e) => {
                    log::warn!("{}: {e}", job.path.display());
                    let _ = job.seconds.set(0.0);
                    job.buf.close();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rising ramp, mono, as a WAV file.
    fn ramp(name: &str, frames: usize) -> PathBuf {
        wav(name, 1, (0..frames).map(|i| (i / 4) as i16))
    }

    fn wav(name: &str, channels: u16, samples: impl Iterator<Item = i16>) -> PathBuf {
        let data: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
        let mut b = b"RIFF".to_vec();
        b.extend((36 + data.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0");
        b.extend(channels.to_le_bytes());
        b.extend(22_050u32.to_le_bytes());
        b.extend((44_100 * channels as u32).to_le_bytes());
        b.extend((2 * channels).to_le_bytes());
        b.extend(b"\x10\0data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        let path = std::env::temp_dir().join(format!("{name}-{}.wav", std::process::id()));
        std::fs::write(&path, b).unwrap();
        path
    }

    fn within(what: &str, mut done: impl FnMut() -> bool) {
        let t = std::time::Instant::now();
        while !done() {
            assert!(t.elapsed().as_secs() < 20, "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_recording_is_heard_whole_and_only_a_second_or_so_is_held() {
        for frames in [3 * 22_050, 1000] {
            let path = ramp(&format!("recording-{frames}"), frames);
            let r = Recording::open(&path);
            within("opened", || r.seconds().is_some());
            let long = frames as f64 / 22_050.0;
            assert!((r.seconds().unwrap() - long).abs() < 0.01);
            let mut tap = r.buf.take_tap().unwrap();
            let mut heard = 0;
            within("played to its end", || {
                assert!(r.buf.waiting() < RING);
                tap.sync(&r.buf);
                while let Some([_, a, ..]) = tap.around() {
                    let want = (heard / 4) as f32 / 32768.0;
                    assert!((a[0] - want).abs() < 1e-4 && a[0] == a[1], "frame {heard}");
                    tap.advance();
                    heard += 1;
                }
                tap.publish(&r.buf);
                r.is_over()
            });
            assert_eq!(heard, frames - 1);
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn another_format_of_the_name_is_found_and_six_channels_are_mixed_as_in_a_clip() {
        let frame = [1000, 2000, 3000, 9000, 4000, 5000];
        let path = wav("recording-six", 6, frame.repeat(2000).into_iter());
        let clip = crate::mixer::read_clip(&path.with_extension("ogg")).unwrap();
        let r = Recording::open(&path.with_extension("ogg"));
        within("opened", || r.seconds().is_some());
        assert!(r.seconds() > Some(0.0));
        let mut tap = r.buf.take_tap().unwrap();
        tap.sync(&r.buf);
        let [_, first, ..] = tap.around().unwrap();
        for (heard, want) in first.iter().zip(&clip.samples) {
            assert!((heard * 32768.0 - *want as f32).abs() < 1.0, "{first:?}");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn whole_for_a_sound_track_and_over_at_once_when_unreadable() {
        let path = ramp("recording-whole", 3 * 22_050);
        let r = Recording::whole(&path);
        assert_eq!((r.seconds(), r.buf.waiting()), (Some(3.0), 3 * 22_050));
        let _ = std::fs::remove_file(&path);
        for r in [Recording::whole(&path), Recording::open(&path)] {
            within("given up", || r.seconds() == Some(0.0) && r.is_over());
        }
    }
}
