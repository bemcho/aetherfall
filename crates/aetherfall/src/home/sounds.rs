//! The two dawn cues, made in code: the pulse and the Count bell (V2 L1437-1438). The recipes
//! and volumes are M18 Task 8's table (A18-4).

use std::{f32::consts::TAU, sync::Arc};

use gt_synth::once;

const PULSE_VOLUME: f32 = 0.6;
const PULSE_SEED: u64 = 41;
const PULSE_SECONDS: f32 = 1.6;
const PULSE_HZ: f32 = 55.0;
const PULSE_OCTAVE_AMPLITUDE: f32 = 0.3;
const PULSE_RISE_SECONDS: f32 = 0.08;
const PULSE_DECAY_SECONDS: f32 = 0.5;
/// Brings the note's peak of 1.119 to the table's 0.5.
const PULSE_GAIN: f32 = 0.4467;

const BELL_VOLUME: f32 = 0.7;
const BELL_SEED: u64 = 42;
const BELL_SECONDS: f32 = 3.2;
const BELL_STRIKE_AT_SECONDS: f32 = 0.4;
const BELL_HZ: f32 = 392.0;
/// Each partial's ratio to `BELL_HZ` and its amplitude.
const BELL_PARTIALS: [(f32, f32); 6] = [
    (0.5, 0.25),
    (1.0, 0.35),
    (1.2, 0.2),
    (1.5, 0.12),
    (2.0, 0.18),
    (2.66, 0.08),
];
const BELL_DECAY_SECONDS: f32 = 1.4;
const BELL_NOISE_SECONDS: f32 = 0.02;
const BELL_NOISE_AMPLITUDE: f32 = 0.1;
/// Keeps the strike, which peaks at 0.966 as the table gives it, under 0.9 of full scale.
const BELL_GAIN: f32 = 0.9;
/// The bell still rings when its clip ends, so it fades out there instead of clicking.
const BELL_FADE_SECONDS: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HomeSound {
    Pulse,
    Bell,
}

impl HomeSound {
    pub(super) const ALL: [Self; 2] = [Self::Pulse, Self::Bell];

    /// The cue as a primed one-shot WAV, the same bytes on every call.
    pub(super) fn clip(self) -> Arc<[u8]> {
        match self {
            Self::Pulse => once(PULSE_SECONDS, PULSE_SEED, |t, _| pulse_sample(t)),
            Self::Bell => once(BELL_SECONDS, BELL_SEED, bell_sample),
        }
    }

    /// The cue's own volume, before its channel and master.
    pub(super) fn volume(self) -> f32 {
        match self {
            Self::Pulse => PULSE_VOLUME,
            Self::Bell => BELL_VOLUME,
        }
    }
}

fn pulse_sample(t: f32) -> f32 {
    let phase = TAU * PULSE_HZ * t;
    let tone = phase.sin() + PULSE_OCTAVE_AMPLITUDE * (2.0 * phase).sin();
    let envelope = if t < PULSE_RISE_SECONDS {
        t / PULSE_RISE_SECONDS
    } else {
        (-(t - PULSE_RISE_SECONDS) / PULSE_DECAY_SECONDS).exp()
    };
    PULSE_GAIN * tone * envelope
}

fn bell_sample(t: f32, noise: f32) -> f32 {
    let age = t - BELL_STRIKE_AT_SECONDS;
    if age < 0.0 {
        return 0.0;
    }
    let partials: f32 = BELL_PARTIALS
        .iter()
        .map(|(ratio, amplitude)| amplitude * (TAU * BELL_HZ * ratio * age).sin())
        .sum();
    let strike = if age < BELL_NOISE_SECONDS {
        BELL_NOISE_AMPLITUDE * noise
    } else {
        0.0
    };
    let fade = ((BELL_SECONDS - t) / BELL_FADE_SECONDS).min(1.0);
    BELL_GAIN * fade * (partials * (-age / BELL_DECAY_SECONDS).exp() + strike)
}

#[cfg(test)]
mod tests {
    use gt_synth::{PRIME_SAMPLES, RATE};

    use super::*;

    const WAV_HEADER_BYTES: usize = 44;
    const LONGEST_SECONDS: f32 = 4.0;
    /// 0.9 of full scale.
    const PEAK_LIMIT: u16 = 29_491;

    fn pcm(clip: &[u8]) -> Vec<i16> {
        clip[WAV_HEADER_BYTES..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect()
    }

    fn peak(samples: &[i16]) -> u16 {
        samples.iter().map(|x| x.unsigned_abs()).max().unwrap()
    }

    /// A cue's samples up to the bell's strike, after the prime.
    fn before_the_strike(sound: HomeSound) -> Vec<i16> {
        let wait = (BELL_STRIKE_AT_SECONDS * RATE as f32) as usize;
        pcm(&sound.clip())[PRIME_SAMPLES..PRIME_SAMPLES + wait].to_vec()
    }

    #[test]
    fn the_pulse_and_the_bell_are_primed_short_and_not_silent() {
        for sound in HomeSound::ALL {
            let samples = pcm(&sound.clip());
            assert_eq!(peak(&samples[..PRIME_SAMPLES]), 0, "{sound:?}");
            assert!(peak(&samples) > 0, "{sound:?}");
            let seconds = samples.len() as f32 / RATE as f32;
            assert!(seconds <= LONGEST_SECONDS, "{sound:?}: {seconds} s");
        }
    }

    #[test]
    fn the_bell_rings_after_the_pulse() {
        assert!(peak(&before_the_strike(HomeSound::Pulse)) > 0);
        assert_eq!(peak(&before_the_strike(HomeSound::Bell)), 0);
    }

    #[test]
    fn no_dawn_clip_clips() {
        for sound in HomeSound::ALL {
            let peak = peak(&pcm(&sound.clip()));
            assert!(peak < PEAK_LIMIT, "{sound:?}: {peak}");
        }
    }

    #[test]
    fn the_pulse_peaks_at_half_of_full_scale() {
        let peak = f32::from(peak(&pcm(&HomeSound::Pulse.clip()))) / f32::from(i16::MAX);
        assert!((peak - 0.5).abs() < 0.01, "{peak}");
    }

    #[test]
    fn every_home_clip_is_the_same_bytes_on_every_call() {
        for sound in HomeSound::ALL {
            assert_eq!(sound.clip(), sound.clip(), "{sound:?}");
        }
    }
}
