//! Analog character: saturation with different harmonic signatures.

use crate::params::CharacterMode;
use craft_dsp::dsp::DcBlocker;
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};

/// Saturation for one channel, running at the (possibly oversampled) processing rate.
pub struct Saturator {
    mode: CharacterMode,
    drive: f32,
    dc: DcBlocker,
    emphasis: Sos,
    deemphasis: Sos,
    pre_state: [BiquadState; MAX_SECTIONS],
    post_state: [BiquadState; MAX_SECTIONS],
    rate: f32,
}

impl Default for Saturator {
    fn default() -> Self {
        Self {
            mode: CharacterMode::Off,
            drive: 1.0,
            dc: DcBlocker::default(),
            emphasis: Sos::identity(),
            deemphasis: Sos::identity(),
            pre_state: Default::default(),
            post_state: Default::default(),
            rate: 0.0,
        }
    }
}

fn shelf(gain_db: f64, sample_rate: f32) -> Sos {
    let mut sos = Sos::identity();
    design_band(
        &BandDesign {
            shape: Shape::HighShelf,
            freq: 3500.0,
            gain_db,
            q: 1.0,
            slope_db: 6.0,
        },
        sample_rate as f64,
        &mut sos,
    );
    sos
}

impl Saturator {
    /// `drive_db` is how hard the circuit is driven (0 dB = gentle).
    pub fn configure(&mut self, mode: CharacterMode, drive_db: f32, rate: f32) {
        if mode != self.mode {
            self.reset();
        }
        self.mode = mode;
        self.drive = 10f32.powf(drive_db / 20.0);
        if mode == CharacterMode::Bright && rate != self.rate {
            self.emphasis = shelf(9.0, rate);
            self.deemphasis = shelf(-9.0, rate);
            self.rate = rate;
        }
    }

    pub fn reset(&mut self) {
        self.dc.reset();
        self.pre_state = Default::default();
        self.post_state = Default::default();
    }

    pub fn is_active(&self) -> bool {
        self.mode != CharacterMode::Off
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let d = self.drive;
        match self.mode {
            CharacterMode::Off => x,
            CharacterMode::Tube => {
                // Asymmetric soft clipping: mostly even harmonics
                const BIAS: f32 = 0.25;
                let y = ((d * x + BIAS).tanh() - BIAS.tanh()) / d;
                self.dc.process(y)
            }
            CharacterMode::Diode => {
                // Harder, symmetric clipping: odd harmonics
                let v = d * x;
                v / (1.0 + v.abs().powf(2.5)).powf(0.4) / d
            }
            CharacterMode::Bright => {
                // Saturate a high-boosted signal, then undo the boost: highs saturate first
                let e = self.emphasis.process(&mut self.pre_state, x as f64) as f32;
                let s = (d * e).tanh() / d;
                self.deemphasis.process(&mut self.post_state, s as f64) as f32
            }
        }
    }
}
