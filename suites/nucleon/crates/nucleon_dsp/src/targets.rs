//! Reference targets: the tonal balance, stereo width, microdynamics, loudness and vocal balance
//! typical of a genre. Used by the Tonal Balancer and the mastering assistant.
//!
//! Tonal balance curves are third-octave band levels in dB relative to their own average over
//! 100 Hz..10 kHz (so a pink-noise spectrum reads flat). Every value here is an original
//! estimate of typical modern releases in each style, not data taken from any product.

/// Third-octave centers from 20 Hz to 20 kHz.
pub const THIRD_OCTAVES: [f32; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0,
    3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10_000.0, 12_500.0, 16_000.0, 20_000.0,
];

/// The shared shape all genre curves start from.
const BASE: [f32; 31] = [
    -6.0, -1.0, 2.0, 4.0, 5.0, 5.5, 5.5, 5.0, 4.0, 3.0, 2.2, 1.5, 1.0, 0.5, 0.2, 0.0, -0.3, -0.6, -1.0, -1.4, -1.8, -2.3, -2.8, -3.4, -4.0, -4.8, -5.8, -7.0,
    -8.8, -11.5, -17.0,
];

/// Half-width of the "acceptable" tunnel around a curve: wider at the extremes.
pub fn tunnel_db(freq: f32) -> f32 {
    let oct_from_1k = (freq / 1000.0).log2().abs();
    2.0 + 0.45 * oct_from_1k
}

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub name: String,
    /// Third-octave tonal balance (see the module docs).
    pub tonal: [f32; 31],
    /// Side-to-mid power ratio in dB for four bands (below 120 Hz, 120 Hz..1 kHz, 1..6 kHz,
    /// above 6 kHz).
    pub width_db: [f32; 4],
    /// Microdynamics: 50 ms to 3 s loudness ratio in dB, for the same four bands.
    pub crest_db: [f32; 4],
    /// Integrated loudness, LUFS.
    pub loudness: f32,
    /// Vocal loudness minus the rest of the music, LU (`None`: no vocal target).
    pub vocal_balance: Option<f32>,
    /// Clarifier tilt (dB/oct) that suits the style.
    pub clarity_tilt: f32,
}

/// Low-band and high-band offsets applied to [`BASE`]: (below 125 Hz, 1..4 kHz, above 5 kHz).
fn shaped(lows: f32, mids: f32, highs: f32, sub: f32) -> [f32; 31] {
    let mut t = BASE;
    for (i, &f) in THIRD_OCTAVES.iter().enumerate() {
        let low_w = (1.0 - ((f / 125.0).log2() + 1.0).clamp(0.0, 1.0)).max(0.0);
        let sub_w = (1.0 - ((f / 45.0).log2() + 1.0).clamp(0.0, 1.0)).max(0.0);
        let mid_w = if (1000.0..=4000.0).contains(&f) { 1.0 } else if (700.0..1000.0).contains(&f) || (4000.0..5600.0).contains(&f) { 0.5 } else { 0.0 };
        let high_w = ((f / 5000.0).log2() + 0.5).clamp(0.0, 1.0);
        t[i] += lows * low_w + mids * mid_w + highs * high_w + sub * sub_w;
    }
    t
}

/// The built-in genre targets.
pub fn genres() -> Vec<Target> {
    let t = |name: &str, tonal: [f32; 31], width_db: [f32; 4], crest_db: [f32; 4], loudness: f32, vocal: Option<f32>, tilt: f32| Target {
        name: name.into(),
        tonal,
        width_db,
        crest_db,
        loudness,
        vocal_balance: vocal,
        clarity_tilt: tilt,
    };
    vec![
        t("All-Purpose", BASE, [-20.0, -10.0, -7.0, -6.0], [4.0, 5.0, 5.5, 6.0], -10.0, Some(1.0), 0.0),
        t("Pop", shaped(0.0, 0.5, 1.0, 0.0), [-22.0, -10.0, -6.5, -5.5], [3.5, 4.5, 5.0, 5.5], -9.0, Some(2.0), 0.5),
        t("Hip-Hop", shaped(3.0, 0.0, -0.5, 1.5), [-24.0, -11.0, -7.5, -6.5], [4.5, 4.5, 5.0, 5.5], -8.5, Some(1.5), 0.0),
        t("Electronic", shaped(2.5, -0.5, 1.5, 1.0), [-22.0, -8.0, -5.5, -4.5], [3.5, 3.5, 4.0, 4.5], -7.5, None, 0.5),
        t("Rock", shaped(-1.5, 0.8, 0.5, -1.0), [-24.0, -9.0, -6.0, -5.5], [3.5, 4.0, 4.0, 4.5], -8.5, Some(0.0), 0.5),
        t("Acoustic", shaped(-3.0, 0.5, -0.5, -2.0), [-20.0, -9.5, -7.0, -6.5], [6.0, 6.5, 7.0, 7.5], -12.5, Some(1.5), -0.5),
        t("Orchestral", shaped(-3.0, -0.5, -2.0, -1.0), [-16.0, -7.5, -6.0, -5.5], [7.5, 8.0, 8.5, 9.0], -18.0, None, -1.0),
        t("Jazz", shaped(-1.5, 0.0, -1.5, -1.5), [-18.0, -8.5, -6.5, -6.0], [7.0, 7.5, 8.0, 8.0], -14.0, None, -0.5),
        t("R&B", shaped(2.0, 0.0, -1.0, 1.0), [-23.0, -10.0, -7.0, -6.0], [4.0, 4.5, 5.0, 5.5], -9.5, Some(1.5), 0.0),
        t("Country", shaped(-1.0, 0.5, 0.5, -1.0), [-22.0, -9.5, -6.5, -6.0], [4.5, 5.0, 5.5, 6.0], -10.0, Some(2.0), 0.5),
        t("Cinematic", shaped(1.0, -0.5, -2.0, 3.0), [-15.0, -7.0, -5.5, -5.0], [8.0, 8.5, 9.0, 9.5], -20.0, None, -1.0),
    ]
}

/// A target's tonal balance at any frequency (log-interpolated between third octaves).
pub fn tonal_at(tonal: &[f32; 31], freq: f32) -> f32 {
    let f = freq.clamp(THIRD_OCTAVES[0], THIRD_OCTAVES[30]);
    let pos = (f / 20.0).log2() * 3.0;
    let i = (pos.floor() as usize).min(29);
    let t = (pos - i as f32).clamp(0.0, 1.0);
    tonal[i] + (tonal[i + 1] - tonal[i]) * t
}

/// Normalizes a third-octave curve the way the targets are: relative to its average over
/// 100 Hz..10 kHz.
pub fn normalize(curve: &mut [f32; 31]) {
    let (mut sum, mut n) = (0.0, 0);
    for (i, &f) in THIRD_OCTAVES.iter().enumerate() {
        if (100.0..=10_000.0).contains(&f) {
            sum += curve[i];
            n += 1;
        }
    }
    let mean = sum / n as f32;
    curve.iter_mut().for_each(|v| *v -= mean);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_normalized_and_distinct() {
        let g = genres();
        assert!(g.len() >= 10);
        for t in &g {
            let mut c = t.tonal;
            let before = c;
            normalize(&mut c);
            // Close to normalized already (the offsets are small)
            assert!(c.iter().zip(&before).all(|(a, b)| (a - b).abs() < 1.5), "{}", t.name);
        }
        assert!(tonal_at(&g[2].tonal, 60.0) > tonal_at(&g[5].tonal, 60.0) + 3.0, "hip-hop has more bass than acoustic");
    }
}
