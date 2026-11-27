//! Vocal ranges, and detecting the range and the key of a performance.

use crate::notes::Scale;

/// The pitch range the detector and shifter are set up for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VocalRange {
    Soprano,
    #[default]
    AltoTenor,
    BaritoneBass,
    Instrument,
    BassInstrument,
}

impl VocalRange {
    pub const ALL: [VocalRange; 5] = [VocalRange::Soprano, VocalRange::AltoTenor, VocalRange::BaritoneBass, VocalRange::Instrument, VocalRange::BassInstrument];

    /// Lowest and highest pitch (Hz).
    pub fn hz(self) -> (f32, f32) {
        match self {
            VocalRange::Soprano => (100.0, 1200.0),
            VocalRange::AltoTenor => (85.0, 800.0),
            VocalRange::BaritoneBass => (53.0, 600.0),
            VocalRange::Instrument => (52.0, 2000.0),
            VocalRange::BassInstrument => (24.5, 400.0),
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Listens for a few seconds and picks the range that fits what it heard.
pub struct RangeDetector {
    /// Seconds of input left to listen to; None when idle.
    left_s: Option<f32>,
    /// Voiced pitches heard (Hz), bounded.
    heard: Vec<f32>,
}

/// How long the range detector listens (seconds of input).
pub const RANGE_LISTEN_S: f32 = 5.0;
const MAX_READINGS: usize = 4096;

impl Default for RangeDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl RangeDetector {
    pub fn new() -> Self {
        Self { left_s: None, heard: Vec::with_capacity(MAX_READINGS) }
    }

    pub fn start(&mut self) {
        self.left_s = Some(RANGE_LISTEN_S);
        self.heard.clear();
    }

    pub fn cancel(&mut self) {
        self.left_s = None;
    }

    pub fn listening(&self) -> bool {
        self.left_s.is_some()
    }

    /// 0..1 of the listening time done.
    pub fn progress(&self) -> f32 {
        self.left_s.map_or(0.0, |l| 1.0 - l / RANGE_LISTEN_S)
    }

    /// Feeds `dt` seconds of input with the pitch found (Hz). Returns the result once the
    /// listening time is up: the range, or None if nothing pitched was heard.
    pub fn push(&mut self, hz: Option<f32>, dt: f32) -> Option<Option<VocalRange>> {
        let left = self.left_s.as_mut()?;
        if let Some(f) = hz {
            if self.heard.len() < MAX_READINGS {
                self.heard.push(f);
            }
        }
        *left -= dt;
        if *left > 0.0 {
            return None;
        }
        self.left_s = None;
        Some(Self::choose(&mut self.heard))
    }

    /// The range for a set of pitches: the 10th to 90th percentile has to fit.
    pub fn choose(heard: &mut [f32]) -> Option<VocalRange> {
        if heard.len() < 20 {
            return None;
        }
        // (unstable: no allocation, this runs on the audio thread)
        heard.sort_unstable_by(f32::total_cmp);
        let lo = heard[heard.len() / 10];
        let hi = heard[heard.len() * 9 / 10];
        // Voices rarely go below 60 Hz; bass instruments live there
        Some(if lo < 60.0 && hi <= 400.0 {
            VocalRange::BassInstrument
        } else if hi > 1150.0 || lo < 60.0 {
            VocalRange::Instrument
        } else if lo < 82.0 || (hi < 330.0 && lo < 100.0) {
            VocalRange::BaritoneBass
        } else if hi > 700.0 || lo > 250.0 {
            VocalRange::Soprano
        } else {
            VocalRange::AltoTenor
        })
    }
}

/// Key profiles: how strongly each scale degree belongs to a major or minor key.
const MAJOR_PROFILE: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR_PROFILE: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

/// How long the key detector listens to pitched singing (seconds).
pub const KEY_LISTEN_S: f32 = 12.0;

/// Listens to the sung notes and finds the major or minor key they fit best: how long each
/// pitch class was held, correlated with the key profiles on all twelve keys.
pub struct KeyDetector {
    voiced_s: Option<f32>,
    weight: [f32; 12],
}

impl Default for KeyDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyDetector {
    pub fn new() -> Self {
        Self { voiced_s: None, weight: [0.0; 12] }
    }

    pub fn start(&mut self) {
        self.voiced_s = Some(0.0);
        self.weight = [0.0; 12];
    }

    pub fn cancel(&mut self) {
        self.voiced_s = None;
    }

    pub fn listening(&self) -> bool {
        self.voiced_s.is_some()
    }

    pub fn progress(&self) -> f32 {
        self.voiced_s.map_or(0.0, |v| (v / KEY_LISTEN_S).min(1.0))
    }

    /// Feeds `dt` seconds: the note center being sung (MIDI) and whether it's steady (not
    /// sliding). Returns the key and scale once enough has been heard.
    pub fn push(&mut self, center: Option<f32>, steady: bool, dt: f32) -> Option<(u8, Scale)> {
        let heard = self.voiced_s.as_mut()?;
        if let Some(c) = center {
            let pc = (c.round() as i32).rem_euclid(12) as usize;
            // Notes near their center count fully; between notes, less
            let off = (c - c.round()).abs();
            self.weight[pc] += dt * (1.0 - off).max(0.0) * if steady { 1.0 } else { 0.3 };
            *heard += dt;
        }
        if *heard < KEY_LISTEN_S {
            return None;
        }
        self.voiced_s = None;
        Some(Self::best_key(&self.weight))
    }

    /// The key and scale (major or minor) whose profile correlates best with `weight`.
    pub fn best_key(weight: &[f32; 12]) -> (u8, Scale) {
        let corr = |profile: &[f32; 12], key: usize| {
            let mx = weight.iter().sum::<f32>() / 12.0;
            let my = profile.iter().sum::<f32>() / 12.0;
            let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
            for i in 0..12 {
                let x = weight[(key + i) % 12] - mx;
                let y = profile[i] - my;
                sxy += x * y;
                sxx += x * x;
                syy += y * y;
            }
            sxy / (sxx * syy).sqrt().max(1e-12)
        };
        let mut best = (0u8, Scale::Major, f32::MIN);
        for key in 0..12 {
            for (profile, scale) in [(&MAJOR_PROFILE, Scale::Major), (&MINOR_PROFILE, Scale::Minor)] {
                let c = corr(profile, key);
                if c > best.2 {
                    best = (key as u8, scale, c);
                }
            }
        }
        (best.0, best.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_fit_what_was_sung() {
        let mut tenor: Vec<f32> = (0..200).map(|i| 130.0 + i as f32 * 1.5).collect();
        assert_eq!(RangeDetector::choose(&mut tenor), Some(VocalRange::AltoTenor));
        let mut soprano: Vec<f32> = (0..200).map(|i| 260.0 + i as f32 * 3.0).collect();
        assert_eq!(RangeDetector::choose(&mut soprano), Some(VocalRange::Soprano));
        let mut bass: Vec<f32> = (0..200).map(|i| 70.0 + i as f32).collect();
        assert_eq!(RangeDetector::choose(&mut bass), Some(VocalRange::BaritoneBass));
        let mut bass_gtr: Vec<f32> = (0..200).map(|i| 35.0 + i as f32 * 0.8).collect();
        assert_eq!(RangeDetector::choose(&mut bass_gtr), Some(VocalRange::BassInstrument));
        let mut lead: Vec<f32> = (0..200).map(|i| 200.0 + i as f32 * 8.0).collect();
        assert_eq!(RangeDetector::choose(&mut lead), Some(VocalRange::Instrument));
        assert_eq!(RangeDetector::choose(&mut [200.0; 5]), None);
    }

    #[test]
    fn the_range_detector_listens_for_five_seconds() {
        let mut d = RangeDetector::new();
        d.start();
        let mut result = None;
        for _ in 0..1000 {
            if let Some(r) = d.push(Some(220.0), 0.01) {
                result = Some(r);
                break;
            }
        }
        assert_eq!(result, Some(Some(VocalRange::AltoTenor)));
        assert!(!d.listening());
    }

    #[test]
    fn keys_from_held_notes() {
        // A melody in E minor: E F# G A B C D, with E, G and B held longest
        let mut w = [0.0f32; 12];
        for (pc, t) in [(4, 5.0), (6, 1.5), (7, 3.5), (9, 2.0), (11, 4.0), (0, 1.5), (2, 1.5)] {
            w[pc] = t;
        }
        assert_eq!(KeyDetector::best_key(&w), (4, Scale::Minor));
        // G major: the same notes leaning on G, B, D
        let mut g = [0.0f32; 12];
        for (pc, t) in [(7, 5.0), (11, 3.5), (2, 4.0), (0, 2.0), (9, 2.0), (4, 1.5), (6, 1.5)] {
            g[pc] = t;
        }
        assert_eq!(KeyDetector::best_key(&g), (7, Scale::Major));
    }
}
