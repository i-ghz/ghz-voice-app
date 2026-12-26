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
    /// Always as loud: a fan, not somebody who talks.
    pub is_steady: bool,
}

pub const FRAME_MS: usize = 20;
/// Above it, a sound is never cut. A voice far from its microphone can stay below: see `limit`.
const SPEECH_FRAME_RMS: f32 = 0.0035;
/// Kept around the voice. A first or a last consonant is much weaker than its vowel.
const TRIM_PAD_MS: usize = 300;

/// The loudness of each frame of 20 ms.
pub fn frames(samples: &[f32], sample_rate: u32) -> Vec<f32> {
    let size = (sample_rate as usize * FRAME_MS / 1000).max(1);
    let loudness = |frame: &[f32]| {
        let square = frame.iter().map(|s| s * s).sum::<f32>();
        (square / frame.len() as f32).sqrt()
    };
    samples.chunks(size).map(loudness).collect()
}

/// How loud the pauses and the voice are: the tenth and the ninety-fifth of a hundred frames, for
/// a click to change nothing.
fn quiet_and_loud(frames: &[f32]) -> (f32, f32) {
    let mut sorted = frames.to_vec();
    sorted.sort_by(f32::total_cmp);
    let at = |hundredth: usize| sorted.get(sorted.len() * hundredth / 100).copied();
    (at(10).unwrap_or(0.0), at(95).unwrap_or(0.0))
}

/// From which loudness a frame is a voice. In a quiet recording the limit goes down with the
/// voice, but it stays above the noise of the room.
pub fn limit(frames: &[f32]) -> f32 {
    let (quiet, loud) = quiet_and_loud(frames);
    (loud * 0.1)
        .max(quiet * 2.5)
        .clamp(0.0004, SPEECH_FRAME_RMS)
}

/// A short answer in a long noise is less than the five hundredths that `quiet_and_loud` leaves out.
/// A word stays well above the noise for 100 ms, a click does not.
fn has_a_word(frames: &[f32], quiet: f32) -> bool {
    const WORD_MS: usize = 100;
    frames
        .windows(WORD_MS / FRAME_MS)
        .any(|word| word.iter().all(|rms| *rms > quiet * 2.0))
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
            is_steady: false,
        };
    }

    let frame_size = ((sample_rate as usize * FRAME_MS) / 1000).max(1);
    let pad_samples = ((sample_rate as usize * TRIM_PAD_MS) / 1000).max(1);
    let frames = frames(samples, sample_rate);
    let limit = limit(&frames);
    let (quiet, loud) = quiet_and_loud(&frames);
    let mut voiced_frames = 0_usize;
    let mut first_voiced: Option<usize> = None;
    let mut last_voiced: Option<usize> = None;

    for (at, _) in frames.iter().enumerate().filter(|(_, rms)| **rms >= limit) {
        voiced_frames += 1;
        first_voiced.get_or_insert(at * frame_size);
        last_voiced = Some(((at + 1) * frame_size).min(samples.len()));
    }

    let peak = samples.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
    let total_sq: f32 = samples.iter().map(|s| s * s).sum();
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
        is_steady: loud < quiet * 1.4 && !has_a_word(&frames, quiet),
    }
}

pub fn has_enough_voice(activity: &VoiceActivity) -> bool {
    if activity.duration_ms < 250 || activity.is_steady {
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
        assert_eq!(activity.trim_start, 1600);
        assert_eq!(activity.trim_end, 14400);
        let normalized = normalize_for_stt(&audio, &activity);
        assert!(normalized[6400] > 0.2);
        assert_eq!(normalized[0], 0.0);
    }

    /// Syllables of 200 ms, with 100 ms between them.
    fn voice(loudness: f32, seconds: usize) -> Vec<f32> {
        let is_syllable = |i: usize| i % 4800 < 3200;
        (0..16_000 * seconds)
            .map(|i| if is_syllable(i) { loudness } else { 0.0 })
            .collect()
    }

    #[test]
    fn a_weak_first_word_is_kept_when_the_whole_voice_is_weak() {
        let weak = [voice(0.001, 1), voice(0.006, 3)].concat();
        assert_eq!(analyze_voice_activity(&weak, 16_000).trim_start, 0);
        // Next to a strong voice, it is the noise of the room.
        let strong = [voice(0.001, 1), voice(0.1, 3)].concat();
        assert_eq!(analyze_voice_activity(&strong, 16_000).trim_start, 11_200);
    }

    fn fan(loudness: f32, seconds: usize) -> Vec<f32> {
        let mut seed = 1_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 32768.0 - 1.0
        };
        (0..16_000 * seconds).map(|_| next() * loudness).collect()
    }

    #[test]
    fn a_short_answer_after_a_long_noise_is_a_voice() {
        // Ten seconds of a weak noise, with a sound near the end.
        let is_voice = |ms: usize, loudness: f32| {
            let mut sound = fan(0.001, 10);
            let answer = &mut sound[144_000..][..16 * ms];
            answer.iter_mut().for_each(|s| *s += loudness);
            has_enough_voice(&analyze_voice_activity(&sound, 16_000))
        };
        assert!(is_voice(460, 0.1), "yes");
        assert!(is_voice(460, 0.002), "yes, from far away");
        assert!(is_voice(200, 0.1), "ok");
        assert!(!is_voice(40, 0.5), "a click");
        assert!(!is_voice(0, 0.0));
        let long = analyze_voice_activity(&fan(0.001, 300), 16_000);
        assert!(!has_enough_voice(&long), "five minutes of noise");
    }

    #[test]
    fn a_fan_is_not_a_voice_even_when_it_is_loud() {
        let noise = |loudness| fan(loudness, 3);
        for loudness in [0.0008, 0.01, 0.3] {
            let activity = analyze_voice_activity(&noise(loudness), 16_000);
            assert!(!has_enough_voice(&activity), "{loudness}");
        }
        let quiet = analyze_voice_activity(&noise(0.0008), 16_000);
        assert_eq!(quiet.voiced_ms, 0);
        // Somebody talks next to it.
        let mut both = noise(0.02);
        both.iter_mut()
            .zip(voice(0.1, 3))
            .for_each(|(n, v)| *n += v);
        assert!(has_enough_voice(&analyze_voice_activity(&both, 16_000)));
    }
}
