//! From the rate of a microphone to the one Whisper wants, and to a WAV file for a service.

use anyhow::{anyhow, ensure, Result};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

/// What Whisper reads, on this Mac or in a service.
pub const RATE: u32 = 16_000;

/// How many samples are converted together.
const BLOCK: usize = 1024;

/// Changes the rate of a sound while it comes.
pub struct Converter {
    /// `None`: the microphone already has the right rate.
    resampler: Option<SincFixedIn<f32>>,
    from_rate: u32,
    /// Less than one block.
    waiting: Vec<f32>,
}

impl Converter {
    pub fn new(from_rate: u32) -> Result<Self> {
        ensure!(
            (8_000..=192_000).contains(&from_rate),
            "microphone with a rate of {from_rate} Hz"
        );
        let params = SincInterpolationParameters {
            sinc_len: 64, // enough for a voice
            f_cutoff: 0.91,
            interpolation: SincInterpolationType::Linear,
            oversampling_factor: 64,
            window: WindowFunction::BlackmanHarris2,
        };
        let ratio = RATE as f64 / from_rate as f64;
        let resampler = (from_rate != RATE)
            .then(|| SincFixedIn::new(ratio, 2.0, params, BLOCK, 1))
            .transpose()
            .map_err(|error| anyhow!("resampler init: {error}"))?;
        Ok(Self {
            resampler,
            from_rate,
            waiting: Vec::with_capacity(BLOCK),
        })
    }

    /// Adds what `input` becomes to `output`. A part can stay here until the next time.
    pub fn push(&mut self, mut input: &[f32], output: &mut Vec<f32>) -> Result<()> {
        let Some(resampler) = &mut self.resampler else {
            output.extend_from_slice(input);
            return Ok(());
        };
        while self.waiting.len() + input.len() >= BLOCK {
            let (now, later) = input.split_at(BLOCK - self.waiting.len());
            self.waiting.extend_from_slice(now);
            input = later;
            let converted = resampler.process(&[&self.waiting], None);
            self.waiting.clear();
            output.extend(
                converted
                    .map_err(|error| anyhow!("resample: {error}"))?
                    .remove(0),
            );
        }
        self.waiting.extend_from_slice(input);
        Ok(())
    }

    /// Gives what was still waiting, once the sound is over.
    pub fn finish(&mut self, output: &mut Vec<f32>) -> Result<()> {
        if self.waiting.is_empty() {
            return Ok(());
        }
        // A silence completes the block, and is taken away.
        let missing = vec![0.0; BLOCK - self.waiting.len()];
        self.push(&missing, output)?;
        let added = missing.len() * RATE as usize / self.from_rate as usize;
        output.truncate(output.len() - added);
        Ok(())
    }
}

/// A whole sound at once.
pub fn resample(input: &[f32], from_rate: u32) -> Result<Vec<f32>> {
    let mut converter = Converter::new(from_rate)?;
    let mut output = Vec::new();
    converter.push(input, &mut output)?;
    converter.finish(&mut output)?;
    Ok(output)
}

pub fn wav(samples: &[f32]) -> Result<Vec<u8>> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };

    let mut cursor = std::io::Cursor::new(Vec::<u8>::new());
    {
        let mut writer =
            hound::WavWriter::new(&mut cursor, spec).map_err(|e| anyhow!("wav writer: {e}"))?;
        for &sample in samples {
            let clamped = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let int_sample = (clamped * i16::MAX as f32) as i16;
            writer
                .write_sample(int_sample)
                .map_err(|e| anyhow!("wav write: {e}"))?;
        }
        writer
            .finalize()
            .map_err(|e| anyhow!("wav finalize: {e}"))?;
    }
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_stays_a_second_at_any_rate() {
        for rate in [16_000, 44_100, 48_000] {
            let tone = (0..rate)
                .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5);
            let out = resample(&tone.collect::<Vec<_>>(), rate).unwrap();
            assert!(
                (15_800..=16_200).contains(&out.len()),
                "{rate}: {}",
                out.len()
            );
            let peak = out.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
            assert!((0.45..=0.55).contains(&peak), "{rate}: {peak}");
        }
    }

    #[test]
    fn a_sound_that_comes_in_pieces_is_the_same_sound() {
        let sound: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.03).sin() * 0.5).collect();
        let whole = resample(&sound, 48_000).unwrap();
        let mut converter = Converter::new(48_000).unwrap();
        let mut pieces = Vec::new();
        for piece in sound.chunks(333) {
            converter.push(piece, &mut pieces).unwrap();
        }
        converter.finish(&mut pieces).unwrap();
        assert_eq!(pieces, whole);
    }

    #[test]
    fn the_wav_is_mono_16_bits_and_never_out_of_bounds() {
        let file = wav(&[0.0, 0.5, 9.0, f32::NAN]).unwrap();
        let mut read = hound::WavReader::new(std::io::Cursor::new(file)).unwrap();
        assert_eq!((read.spec().channels, read.spec().sample_rate), (1, RATE));
        let samples: Vec<i16> = read.samples().map(Result::unwrap).collect();
        assert_eq!(samples, [0, 16383, i16::MAX, 0]);
    }
}
