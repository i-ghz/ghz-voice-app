//! The sound of one recording, in a temporary file without a name: nothing else can open it, and
//! macOS deletes it when the recording is over, even if the app stops. Only the last seconds stay
//! in memory.

use anyhow::{ensure, Result};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

pub struct Archive {
    file: File,
    recent: VecDeque<f32>,
    rate: u32,
    samples: u64,
}

impl Archive {
    pub fn new(rate: u32) -> Result<Self> {
        ensure!(
            (8_000..=192_000).contains(&rate),
            "microphone with a rate of {rate} Hz"
        );
        Ok(Self {
            file: tempfile::tempfile()?,
            recent: VecDeque::with_capacity(rate as usize * 4),
            rate,
            samples: 0,
        })
    }

    pub fn append(&mut self, samples: &[f32]) -> Result<()> {
        ensure!(
            self.samples + samples.len() as u64 <= self.rate as u64 * 310,
            "recording over its limit"
        );
        // Write in small blocks even if the callback backlog briefly grew.
        let mut bytes = [0_u8; 4096];
        for chunk in samples.chunks(1024) {
            for (i, &value) in chunk.iter().enumerate() {
                let value = if value.is_finite() {
                    value.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
                if self.recent.len() == self.rate as usize * 4 {
                    self.recent.pop_front();
                }
                self.recent.push_back(value);
            }
            self.file.write_all(&bytes[..chunk.len() * 4])?;
        }
        self.samples += samples.len() as u64;
        Ok(())
    }

    /// The last four seconds.
    pub fn recent(&self) -> Vec<f32> {
        self.recent.iter().copied().collect()
    }

    /// Everything, once the recording is over.
    pub fn load(&mut self) -> Result<Vec<f32>> {
        self.file.seek(SeekFrom::Start(0))?;
        let mut output = Vec::with_capacity(self.samples as usize);
        let mut bytes = [0_u8; 4096];
        let mut remaining = self.samples as usize * 4;
        while remaining > 0 {
            let size = remaining.min(bytes.len());
            self.file.read_exact(&mut bytes[..size])?;
            output.extend(
                bytes[..size]
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes(b.try_into().unwrap())),
            );
            remaining -= size;
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_is_bounded_and_the_file_keeps_everything() {
        let mut archive = Archive::new(8_000).unwrap();
        let chunk = vec![0.2; 800];
        for _ in 0..100 {
            archive.append(&chunk).unwrap();
        }
        assert_eq!(archive.recent.len(), 32_000);
        archive.append(&[0.7]).unwrap();
        let all = archive.load().unwrap();
        assert_eq!(all.len(), 80_001);
        assert_eq!(all[0], 0.2);
        assert_eq!(all[80_000], 0.7);
    }
}
