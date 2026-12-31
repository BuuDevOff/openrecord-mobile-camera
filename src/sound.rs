//! The sound of the phone, kept a short while: it comes in bursts, by a clock
//! that is not quite OpenRecord's.

use std::collections::VecDeque;

/// What OpenRecord is given: one channel.
pub const RATE: u32 = 48_000;

/// How much is kept ahead, in milliseconds.
const AHEAD: f64 = 80.0;
/// Past this much, the oldest is thrown away.
const TOO_MUCH: f64 = 300.0;

#[derive(Debug, Default)]
pub struct Sound {
    samples: VecDeque<f32>,
    rate: u32,
    /// Where between two samples the next one is read.
    between: f64,
    playing: bool,
    /// How much is kept, smoothed, in milliseconds.
    level: f64,
}

impl Sound {
    fn ms(&self) -> f64 {
        self.samples.len() as f64 * 1000.0 / f64::from(self.rate.max(1))
    }

    fn keep(&mut self, ms: f64) {
        let keep = (ms * f64::from(self.rate) / 1000.0) as usize;
        let extra = self.samples.len().saturating_sub(keep);
        self.samples.drain(..extra);
        self.level = ms;
    }

    /// Forget everything: the phone left, or turned its sound off.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// 16-bit samples that came from the phone, `rate` a second.
    pub fn push(&mut self, data: &[u8], rate: u32) {
        if !(8_000..=192_000).contains(&rate) {
            return;
        }
        if rate != self.rate {
            self.clear();
            self.rate = rate;
        }
        let samples = data.as_chunks::<2>().0.iter();
        self.samples
            .extend(samples.map(|two| f32::from(i16::from_le_bytes(*two)) / 32_768.0));
        if self.ms() > TOO_MUCH {
            self.keep(AHEAD);
        }
    }

    /// The next `ms` milliseconds at [`RATE`], or nothing for silence.
    pub fn pull(&mut self, ms: u32) -> Option<Vec<f32>> {
        let kept = self.ms();
        if !self.playing {
            if self.samples.is_empty() || kept < AHEAD {
                return None;
            }
            self.playing = true;
            self.level = kept;
        }
        // The two clocks drift apart: read very slightly faster or slower,
        // too little to be heard.
        self.level += (kept - self.level) * 0.05;
        let away = (self.level - AHEAD) / AHEAD;
        let drift = if away.abs() < 0.3 {
            0.0
        } else {
            (away * 0.01).clamp(-0.005, 0.005)
        };
        let step = f64::from(self.rate) / f64::from(RATE) * (1.0 + drift);
        let count = (RATE * ms / 1000) as usize;
        let mut out = Vec::with_capacity(count);
        while out.len() < count {
            let (Some(&one), Some(&next)) = (self.samples.front(), self.samples.get(1)) else {
                // Run dry: silence, and wait for some to be kept again.
                self.playing = false;
                self.samples.clear();
                out.resize(count, 0.0);
                break;
            };
            out.push(one + (next - one) * self.between as f32);
            self.between += step;
            let whole = self.between.floor();
            self.between -= whole;
            let passed = (whole as usize).min(self.samples.len());
            self.samples.drain(..passed);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, from: usize, count: usize) -> Vec<u8> {
        let at = |n: usize| (n as f64 * 440.0 * std::f64::consts::TAU / f64::from(rate)).sin();
        (from..from + count)
            .flat_map(|n| ((at(n) * 16_000.0) as i16).to_le_bytes())
            .collect()
    }

    #[test]
    fn sound_starts_once_enough_is_kept_and_comes_out_whole() {
        let mut sound = Sound::default();
        assert_eq!(sound.pull(20), None);
        sound.push(&tone(RATE, 0, 960), RATE);
        assert_eq!(sound.pull(20), None, "20 ms are not enough");
        sound.push(&tone(RATE, 960, 3840), RATE);
        let out = sound.pull(20).unwrap();
        assert_eq!(out.len(), 960);
        let wanted = tone(RATE, 0, 960);
        for (got, two) in out.iter().zip(wanted.as_chunks::<2>().0) {
            let wanted = f32::from(i16::from_le_bytes(*two)) / 32_768.0;
            assert!((got - wanted).abs() < 1e-4);
        }
    }

    #[test]
    fn a_clock_too_fast_or_too_slow_never_runs_dry_nor_piles_up() {
        for per_block in [957, 963] {
            let mut sound = Sound::default();
            sound.push(&tone(RATE, 0, 4_800), RATE);
            let mut from = 4_800;
            for block in 0..6_000 {
                assert!(sound.pull(20).is_some(), "{per_block}: dry at {block}");
                sound.push(&tone(RATE, from, per_block), RATE);
                from += per_block;
                assert!(sound.ms() < 200.0 && sound.ms() > 20.0, "{}", sound.ms());
            }
        }
    }

    #[test]
    fn another_rate_keeps_the_pitch_and_a_burst_is_cut() {
        let mut sound = Sound::default();
        sound.push(&tone(44_100, 0, 8_820), 44_100);
        let out = sound.pull(100).unwrap();
        let rises = out.windows(2).filter(|two| two[0] < 0.0 && two[1] >= 0.0);
        assert!((43..=45).contains(&rises.count()));
        sound.push(&tone(44_100, 0, 44_100), 44_100);
        assert!(sound.ms() <= AHEAD);
        while sound
            .pull(20)
            .is_some_and(|out| out.iter().any(|s| *s != 0.0))
        {}
        assert_eq!(sound.pull(20), None);
    }
}
