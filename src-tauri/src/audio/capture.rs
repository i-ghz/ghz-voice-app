//! One microphone, open. The callback of macOS does as little as it can: it turns the sound into
//! one channel and leaves it in a small buffer. The recorder empties this buffer in a file.

use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample, StreamError};
use parking_lot::Mutex;

use super::archive::Archive;
use super::devices::Candidate;

/// Two seconds at the highest rate. The recorder comes every 25 ms: past this, it is stuck, and
/// the recording ends with a message rather than with a hole in the middle.
const MOST_WAITING: usize = 192_000 * 2;

/// An open microphone gives samples all the time, also in a silent room. A Bluetooth one can take
/// two seconds to start.
const NOTHING_COMES: Duration = Duration::from_secs(5);

/// The loudness of now, shared with the callbacks without a lock.
#[derive(Clone, Default)]
pub struct Level(Arc<AtomicU32>);

impl Level {
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    /// Goes up at once and comes down slowly.
    fn hear(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let loud = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        let was = self.get();
        let now = if loud > was {
            was * 0.15 + loud * 0.85
        } else {
            was * 0.92
        };
        self.0.store(now.max(0.0).to_bits(), Ordering::Relaxed);
    }
}

/// What the callback and the recorder share.
struct Inbox {
    waiting: Mutex<Vec<f32>>,
    /// False once the recording is over. macOS can go on calling the callback of a closed stream:
    /// without this, its buffer grew without end.
    open: AtomicBool,
    overflowed: AtomicBool,
    /// macOS said that the microphone is not there any more.
    gone: AtomicBool,
}

impl Inbox {
    fn new() -> Self {
        Self {
            waiting: Mutex::new(Vec::new()),
            open: AtomicBool::new(true),
            overflowed: AtomicBool::new(false),
            gone: AtomicBool::new(false),
        }
    }

    /// `mono` is only there to be used again: a callback of the sound should not ask for memory.
    fn receive<S: Copy>(
        &self,
        data: &[S],
        channels: usize,
        convert: fn(S) -> f32,
        level: &Level,
        mono: &mut Vec<f32>,
    ) {
        if !self.open.load(Ordering::Acquire) {
            return;
        }
        one_channel(data, channels, convert, mono);
        level.hear(mono);
        let mut waiting = self.waiting.lock();
        if waiting.len() + mono.len() <= MOST_WAITING {
            waiting.extend_from_slice(mono);
        } else {
            self.overflowed.store(true, Ordering::Release);
        }
    }
}

/// The loudest channel. An average would halve the voice of an interface with one microphone.
fn one_channel<S: Copy>(data: &[S], channels: usize, convert: fn(S) -> f32, mono: &mut Vec<f32>) {
    let channels = channels.max(1);
    let energy = |channel: usize| -> f32 {
        let samples = data.iter().skip(channel).step_by(channels);
        samples.map(|s| convert(*s).powi(2)).sum()
    };
    let loudest = (0..channels)
        .max_by(|a, b| energy(*a).total_cmp(&energy(*b)))
        .unwrap_or(0);
    mono.clear();
    let samples = data.iter().skip(loudest).step_by(channels);
    mono.extend(samples.map(|s| convert(*s)));
}

pub struct Capture {
    pub rate: u32,
    pub archive: Archive,
    /// Why it stopped by itself, for the person. What it heard before is kept.
    pub problem: Option<&'static str>,
    inbox: Arc<Inbox>,
    stream: Option<cpal::Stream>,
    /// When samples came for the last time.
    fed_at: Instant,
}

impl Capture {
    /// Opens the microphone and starts to listen.
    pub fn open(candidate: Candidate, level: &Level) -> Result<Self> {
        let device = &candidate.device;
        let config = device.default_input_config()?;
        let rate = config.sample_rate().0;
        let archive = Archive::new(rate)?;
        let inbox = Arc::new(Inbox::new());
        let stream = match config.sample_format() {
            SampleFormat::F32 => listen::<f32>(device, &config, |s| s, &inbox, level),
            SampleFormat::I16 => listen::<i16>(
                device,
                &config,
                |s| s as f32 / i16::MAX as f32,
                &inbox,
                level,
            ),
            SampleFormat::U16 => listen::<u16>(
                device,
                &config,
                |s| s as f32 / u16::MAX as f32 * 2.0 - 1.0,
                &inbox,
                level,
            ),
            other => Err(anyhow!("sound format {other:?}")),
        }?;
        let mut capture = Self {
            rate,
            archive,
            problem: None,
            inbox,
            stream: Some(stream),
            fed_at: Instant::now(),
        };
        if let Some(Err(error)) = capture.stream.as_ref().map(StreamTrait::play) {
            capture.close();
            return Err(error.into());
        }
        Ok(capture)
    }

    /// Moves what was heard since the last time to the file. A microphone that cannot go on,
    /// because it was unplugged or because the disk is full, is closed here.
    pub fn save(&mut self) {
        if self.problem.is_some() {
            return;
        }
        let waiting = std::mem::take(&mut *self.inbox.waiting.lock());
        if !waiting.is_empty() {
            self.fed_at = Instant::now();
        }
        self.problem = if let Err(error) = self.archive.append(&waiting) {
            crate::log::note(format!("recording: {error}"));
            let kind = error.downcast_ref().map(std::io::Error::kind);
            Some(if kind == Some(ErrorKind::StorageFull) {
                "The disk is full."
            } else {
                "The recording could not be written on the disk."
            })
        } else if self.inbox.overflowed.load(Ordering::Acquire) {
            Some("The Mac was too busy to record.")
        } else if self.inbox.gone.load(Ordering::Acquire) || self.fed_at.elapsed() > NOTHING_COMES {
            Some("The microphone stopped.")
        } else {
            None
        };
        if let Some(problem) = self.problem {
            crate::log::note(problem);
            self.close();
        }
    }

    /// Stops to listen. What was heard is kept.
    pub fn close(&mut self) {
        self.inbox.open.store(false, Ordering::Release);
        if let Some(stream) = self.stream.take() {
            let _ = stream.pause();
        }
    }
}

/// However a recording ends, its microphone is closed.
impl Drop for Capture {
    fn drop(&mut self) {
        self.close();
    }
}

fn listen<S: SizedSample + 'static>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    convert: fn(S) -> f32,
    inbox: &Arc<Inbox>,
    level: &Level,
) -> Result<cpal::Stream> {
    let channels = config.channels() as usize;
    let (inbox, level) = (inbox.clone(), level.clone());
    let told = inbox.clone();
    let mut mono = Vec::with_capacity(4096);
    Ok(device.build_input_stream(
        &config.config(),
        move |data: &[S], _: &_| inbox.receive(data, channels, convert, &level, &mut mono),
        // Unplugging a microphone calls this for each past recording too: they are closed.
        move |error| match error {
            _ if !told.open.load(Ordering::Acquire) => {}
            StreamError::DeviceNotAvailable => told.gone.store(true, Ordering::Release),
            error => crate::log::note(format!("microphone: {error}")),
        },
        None,
    )?)
}

#[cfg(test)]
impl Capture {
    /// What a microphone would give, without one: `samples`, then nothing more.
    pub fn pretend(rate: u32, samples: &[f32]) -> Self {
        let inbox = Inbox::new();
        inbox.waiting.lock().extend_from_slice(samples);
        Self {
            rate,
            archive: Archive::new(rate).unwrap(),
            problem: None,
            inbox: Arc::new(inbox),
            stream: None,
            fed_at: Instant::now(),
        }
    }

    pub fn unplug(&self) {
        self.inbox.gone.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loudest_channel_is_kept() {
        let kept = |data: &[f32], channels| {
            let mut mono = vec![9.0];
            one_channel(data, channels, |s| s, &mut mono);
            mono
        };
        let stereo = [0.0, 0.5, 0.01, -0.5, 0.0, 0.25];
        assert_eq!(kept(&stereo, 2), [0.5, -0.5, 0.25]);
        assert_eq!(kept(&[0.1, 0.2], 1), [0.1, 0.2]);
        assert!(kept(&[], 2).is_empty());
    }

    #[test]
    fn a_closed_microphone_keeps_nothing_and_a_full_buffer_says_so() {
        let (inbox, level) = (Inbox::new(), Level::default());
        let hear = |samples: usize| {
            let data = vec![0.5_f32; samples];
            inbox.receive(&data, 1, |s| s, &level, &mut Vec::new());
            inbox.waiting.lock().len()
        };
        assert_eq!(hear(100), 100);
        assert!(level.get() > 0.4);

        assert_eq!(hear(MOST_WAITING), 100);
        assert!(inbox.overflowed.load(Ordering::Acquire));

        inbox.open.store(false, Ordering::Release);
        assert_eq!(hear(100), 100);
    }

    #[test]
    fn a_microphone_that_stops_is_closed_and_keeps_what_it_heard() {
        let mut unplugged = Capture::pretend(16_000, &[0.5; 800]);
        unplugged.unplug();
        let mut mute = Capture::pretend(16_000, &[0.5; 800]);
        mute.save();
        assert_eq!(mute.problem, None);
        mute.fed_at = Instant::now().checked_sub(NOTHING_COMES * 2).unwrap();
        for capture in [&mut unplugged, &mut mute] {
            capture.save();
            assert_eq!(capture.problem, Some("The microphone stopped."));
            assert!(!capture.inbox.open.load(Ordering::Acquire));
            assert_eq!(capture.archive.load().unwrap().len(), 800);
        }
    }
}
