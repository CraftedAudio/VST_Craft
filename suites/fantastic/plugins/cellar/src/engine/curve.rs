//! Decay time per frequency: the room model, Decay Rate, Brightness and the Decay Rate EQ.
//! Used by the engine and by the display, so what you see is what the reverb does.

use super::rooms::{self, Room};
use crate::params::{DecayShape, Style, NUM_DECAY_BANDS};
use craft_dsp::filter::{design_band, BandDesign, Sos};

pub const MIN_T60: f64 = 0.05;
pub const MAX_T60: f64 = 60.0;

/// One Decay Rate EQ band in plain units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecayBand {
    pub shape: DecayShape,
    pub freq: f32,
    /// Decay rate change in octaves (+1 = twice as long).
    pub rate_oct: f32,
    pub q: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveSettings {
    pub space: f32,
    /// Decay Rate as a fraction (1.0 = 100%).
    pub decay_rate: f32,
    /// 0..1
    pub brightness: f32,
    pub style: Style,
    pub bands: [Option<DecayBand>; NUM_DECAY_BANDS],
}

impl Default for CurveSettings {
    fn default() -> Self {
        Self {
            space: 0.5,
            decay_rate: 1.0,
            brightness: 0.5,
            style: Style::Modern,
            bands: [None; NUM_DECAY_BANDS],
        }
    }
}

/// High frequency damping corner for a room, brightness and style.
pub fn damping_hz(room: &Room, brightness: f32, style: Style) -> f64 {
    let style_factor = match style {
        Style::Modern => 1.0,
        Style::Vintage => 0.75,
        Style::Plate => 1.8,
    };
    room.damping_hz as f64 * 2f64.powf((brightness as f64 - 0.5) * 3.0) * style_factor
}

/// A prepared decay curve: evaluate [DecayCurve::t60] at any frequency.
#[derive(Clone, Copy)]
pub struct DecayCurve {
    base: f64,
    damping: f64,
    bands: [Sos; NUM_DECAY_BANDS],
    count: usize,
    sample_rate: f64,
}

impl DecayCurve {
    pub fn new(s: &CurveSettings, sample_rate: f64) -> Self {
        let room = rooms::at(s.space);
        let mut curve = Self {
            base: room.decay as f64 * s.decay_rate as f64,
            damping: damping_hz(&room, s.brightness, s.style),
            bands: [Sos::identity(); NUM_DECAY_BANDS],
            count: 0,
            sample_rate,
        };
        for b in s.bands.iter().flatten() {
            let mut sos = Sos::identity();
            design_band(
                &BandDesign {
                    shape: b.shape.shape(),
                    freq: b.freq as f64,
                    // A gain of 2^oct as a magnitude multiplies the decay time by 2^oct
                    gain_db: 20.0 * 2f64.log10() * b.rate_oct as f64,
                    q: b.q as f64,
                    slope_db: 12.0,
                },
                sample_rate,
                &mut sos,
            );
            curve.bands[curve.count] = sos;
            curve.count += 1;
        }
        curve
    }

    /// The decay time without the Decay Rate EQ.
    pub fn base(&self) -> f64 {
        self.base
    }

    /// The Decay Rate EQ's multiplier at `freq` (1.0 = unchanged).
    pub fn eq_factor(&self, freq: f64) -> f64 {
        let f = freq.min(self.sample_rate * 0.49);
        self.bands[..self.count]
            .iter()
            .map(|b| b.magnitude(f, self.sample_rate))
            .product::<f64>()
            .max(1.0 / 16.0)
    }

    /// RT60 in seconds at `freq`.
    pub fn t60(&self, freq: f64) -> f64 {
        // Rooms absorb highs faster and hold the lows a little longer
        let hf = 1.0 / (1.0 + (freq / self.damping).powi(2)).sqrt();
        let lf = 1.0 + 0.25 / (1.0 + (freq / 250.0).powi(2));
        (self.base * self.eq_factor(freq) * hf * lf).clamp(MIN_T60, MAX_T60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decay_rate_eq_scales_decay_time_locally() {
        let mut s = CurveSettings { brightness: 1.0, ..CurveSettings::default() };
        let flat = DecayCurve::new(&s, 48_000.0);
        s.bands[0] = Some(DecayBand {
            shape: DecayShape::Bell,
            freq: 1000.0,
            rate_oct: 1.0,
            q: 1.0,
        });
        let eq = DecayCurve::new(&s, 48_000.0);
        let r = eq.t60(1000.0) / flat.t60(1000.0);
        assert!((r - 2.0).abs() < 0.02, "{r}");
        assert!((eq.t60(60.0) / flat.t60(60.0) - 1.0).abs() < 0.05);
        // Highs decay faster than mids; lower brightness shortens them further
        assert!(flat.t60(10_000.0) < flat.t60(1000.0));
        let dark = DecayCurve::new(&CurveSettings { brightness: 0.0, ..CurveSettings::default() }, 48_000.0);
        assert!(dark.t60(8000.0) < flat.t60(8000.0) * 0.5);
    }
}
