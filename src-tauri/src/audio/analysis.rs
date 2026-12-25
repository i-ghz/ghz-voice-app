//! Is there a voice in a recording, where, and how loud.

#[derive(Debug, Clone)]
pub struct VoiceActivity {
    pub duration_ms: u64,
    pub rms: f32,
    pub peak: f32,
    /// How long there was a sound, silences left out.
    pub voiced_ms: u64,
    /// Where the first sound starts and the last one ends, in samples.
    pub trim_start: usize,
    pub trim_end: usize,
}

pub fn analyze_voice_activity(samples: &[f32], sample_rate: u32) -> VoiceActivity {
    if samples.is_empty() || sample_rate == 0 {
        return VoiceActivity {
            duration_ms: 0,
            rms: 0.0,
            peak: 0.0,
            voiced_ms: 0,
            trim_start: 0,
            trim_end: 0,
        };
    }

    const FRAME_MS: usize = 20;
    const SPEECH_FRAME_RMS: f32 = 0.0035;
    const TRIM_PAD_MS: usize = 120;

    let frame_size = ((sample_rate as usize * FRAME_MS) / 1000).max(1);
    let pad_samples = ((sample_rate as usize * TRIM_PAD_MS) / 1000).max(1);
    let mut total_sq = 0.0_f32;
    let mut peak = 0.0_f32;
    let mut voiced_frames = 0_usize;
    let mut first_voiced: Option<usize> = None;
    let mut last_voiced: Option<usize> = None;

    for (frame_idx, frame) in samples.chunks(frame_size).enumerate() {
        let mut frame_sq = 0.0_f32;
        for &sample in frame {
            let abs = sample.abs();
            peak = peak.max(abs);
            frame_sq += sample * sample;
        }
        total_sq += frame_sq;
        let frame_rms = (frame_sq / frame.len() as f32).sqrt();
        if frame_rms >= SPEECH_FRAME_RMS {
            voiced_frames += 1;
            let start = frame_idx * frame_size;
            first_voiced.get_or_insert(start);
            last_voiced = Some((start + frame.len()).min(samples.len()));
        }
    }

    let duration_ms = (samples.len() as u64 * 1000) / sample_rate as u64;
    let rms = (total_sq / samples.len() as f32).sqrt();
    let voiced_ms = voiced_frames as u64 * FRAME_MS as u64;
    let trim_start = first_voiced
        .map(|idx| idx.saturating_sub(pad_samples))
        .unwrap_or(0);
    let trim_end = last_voiced
        .map(|idx| (idx + pad_samples).min(samples.len()))
        .unwrap_or(samples.len());

    VoiceActivity {
        duration_ms,
        rms,
        peak,
        voiced_ms,
        trim_start,
        trim_end,
    }
}

pub fn has_enough_voice(activity: &VoiceActivity) -> bool {
    if activity.duration_ms < 250 {
        return false;
    }
    // Only block near-digital silence. Real microphones can be very quiet
    // depending on gain/interface/channel routing; Whisper hallucinations are
    // handled after it by `text::silence`.
    if activity.rms < 0.0002 && activity.peak < 0.0015 {
        return false;
    }
    true
}

pub fn trim_to_voice(samples: &[f32], activity: &VoiceActivity) -> Vec<f32> {
    if activity.trim_start >= activity.trim_end || activity.trim_end > samples.len() {
        return samples.to_vec();
    }
    samples[activity.trim_start..activity.trim_end].to_vec()
}

pub fn normalize_for_stt(samples: &[f32], activity: &VoiceActivity) -> Vec<f32> {
    if samples.is_empty() || activity.peak < 0.0001 {
        return samples.to_vec();
    }

    const TARGET_PEAK: f32 = 0.22;
    const MAX_GAIN: f32 = 24.0;
    let gain = (TARGET_PEAK / activity.peak).clamp(1.0, MAX_GAIN);
    if gain <= 1.05 {
        return samples.to_vec();
    }

    samples
        .iter()
        .map(|sample| (sample * gain).clamp(-1.0, 1.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silence_and_invalid_rate_do_not_trigger_voice() {
        assert!(!has_enough_voice(&analyze_voice_activity(&[], 16000)));
        assert!(!has_enough_voice(&analyze_voice_activity(&[0.5; 1600], 0)));
        assert!(!has_enough_voice(&analyze_voice_activity(
            &[0.0; 16000],
            16000
        )));
    }
    #[test]
    fn speech_is_trimmed_with_padding_and_quiet_audio_normalized() {
        let mut audio = vec![0.0; 16000];
        audio[6400..9600].fill(0.01);
        let activity = analyze_voice_activity(&audio, 16000);
        assert!(has_enough_voice(&activity));
        assert_eq!(activity.trim_start, 4480);
        assert_eq!(activity.trim_end, 11520);
        let normalized = normalize_for_stt(&audio, &activity);
        assert!(normalized[6400] > 0.2);
        assert_eq!(normalized[0], 0.0);
    }
}
