//! The sound of one recording, in memory only, at the rate of the speech models: five minutes take
//! 19 MB. Nothing is written on the disk, so a full disk does not stop a dictation.

use anyhow::Result;

use super::convert::{Converter, RATE};

/// A little more than the longest recording.
const MOST: usize = RATE as usize * 310;

pub struct Archive {
    converter: Converter,
    samples: Vec<f32>,
}

impl Archive {
    /// `rate`: the one of this microphone.
    pub fn new(rate: u32) -> Result<Self> {
        Ok(Self {
            converter: Converter::new(rate)?,
            samples: Vec::new(),
        })
    }

    /// `before`: what another microphone heard until now. Both were open at its end: what this one
    /// also heard is not there twice.
    pub fn goes_after(&mut self, before: &[f32]) {
        let alone = before.len().saturating_sub(self.samples.len());
        self.samples.splice(..0, before[..alone].iter().copied());
    }

    /// At the rate of the microphone.
    pub fn append(&mut self, heard: &mut [f32]) -> Result<()> {
        for sample in heard.iter_mut() {
            *sample = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        self.converter.push(heard, &mut self.samples)?;
        self.samples.truncate(MOST);
        Ok(())
    }

    /// Once the recording is over: the last samples are not a whole block.
    pub fn finish(&mut self) -> Result<()> {
        self.converter.finish(&mut self.samples)
    }

    /// Everything, at `RATE`.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// The end, `ms` long.
    pub fn last(&self, ms: usize) -> &[f32] {
        let from = self.samples.len().saturating_sub(RATE as usize / 1000 * ms);
        &self.samples[from..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_microphone_goes_on_where_the_first_stopped() {
        let mut first = Archive::new(RATE).unwrap();
        first.append(&mut [0.2; 1600]).unwrap();
        let mut second = Archive::new(48_000).unwrap();
        second.goes_after(first.samples());
        second.append(&mut vec![0.7; 48_000]).unwrap();
        second.finish().unwrap();
        let length = second.samples().len();
        assert!((17_500..18_000).contains(&length), "{length}");
        assert_eq!(second.samples()[1599], 0.2);
        assert_eq!(second.last(100).len(), 1600);
    }

    #[test]
    fn what_two_microphones_heard_together_is_there_once() {
        let mut late = Archive::new(RATE).unwrap();
        late.append(&mut [0.7; 100]).unwrap();
        late.goes_after(&[0.2; 1600]);
        assert_eq!(late.samples().len(), 1600);
        assert_eq!(late.samples()[1499..1501], [0.2, 0.7]);
        // It heard more than the other one.
        late.goes_after(&[0.2; 50]);
        assert_eq!(late.samples().len(), 1600);
    }

    #[test]
    fn a_sample_is_always_a_number_and_the_memory_is_bounded() {
        let mut archive = Archive::new(RATE).unwrap();
        archive.append(&mut [f32::NAN, 9.0]).unwrap();
        assert_eq!(archive.samples(), [0.0, 1.0]);
        archive.append(&mut vec![0.1; MOST]).unwrap();
        assert_eq!(archive.samples().len(), MOST);
    }
}
