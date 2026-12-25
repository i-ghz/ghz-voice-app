//! From the rate of a microphone to the one Whisper wants, and to a WAV file for a service.

use anyhow::{anyhow, Result};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

/// What Whisper reads, on this Mac or in a service.
pub const RATE: u32 = 16_000;

pub fn resample(input: Vec<f32>, from_rate: u32) -> Result<Vec<f32>> {
    if from_rate == RATE {
        return Ok(input);
    }

    let params = SincInterpolationParameters {
        sinc_len: 64, // enough for a voice
        f_cutoff: 0.91,
        interpolation: SincInterpolationType::Linear,
        oversampling_factor: 64,
        window: WindowFunction::BlackmanHarris2,
    };

    let ratio = RATE as f64 / from_rate as f64;
    let mut resampler = SincFixedIn::<f32>::new(ratio, 2.0, params, input.len(), 1)
        .map_err(|error| anyhow!("resampler init: {error}"))?;
    let output = resampler
        .process(&[input], None)
        .map_err(|error| anyhow!("resample: {error}"))?;

    Ok(output.into_iter().next().unwrap_or_default())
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
            let out = resample(tone.collect(), rate).unwrap();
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
    fn the_wav_is_mono_16_bits_and_never_out_of_bounds() {
        let file = wav(&[0.0, 0.5, 9.0, f32::NAN]).unwrap();
        let mut read = hound::WavReader::new(std::io::Cursor::new(file)).unwrap();
        assert_eq!((read.spec().channels, read.spec().sample_rate), (1, RATE));
        let samples: Vec<i16> = read.samples().map(Result::unwrap).collect();
        assert_eq!(samples, [0, 16383, i16::MAX, 0]);
    }
}
