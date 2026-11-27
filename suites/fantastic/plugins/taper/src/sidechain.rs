//! Side chain filtering and alternative trigger sources.

use crate::params::{ScBandParams, ScPlacement, NUM_SC_BANDS};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Sos, MAX_SECTIONS};
use nice_plug::prelude::*;

/// The design a side chain band currently has.
pub fn band_design(p: &ScBandParams) -> BandDesign {
    BandDesign {
        shape: p.shape.value().shape(),
        freq: p.freq.value() as f64,
        gain_db: p.gain.value() as f64,
        q: p.q.value() as f64,
        slope_db: p.slope.value() as f64,
    }
}

/// Up to six EQ bands on the trigger signal, each on stereo, mid or side.
pub struct SideChainEq {
    sos: [Sos; NUM_SC_BANDS],
    states: [[[BiquadState; MAX_SECTIONS]; 2]; NUM_SC_BANDS],
    placement: [ScPlacement; NUM_SC_BANDS],
    active: [bool; NUM_SC_BANDS],
    last: [Option<BandDesign>; NUM_SC_BANDS],
    any_mid_side: bool,
}

impl Default for SideChainEq {
    fn default() -> Self {
        Self {
            sos: [Sos::identity(); NUM_SC_BANDS],
            states: [[[BiquadState::default(); MAX_SECTIONS]; 2]; NUM_SC_BANDS],
            placement: [ScPlacement::Stereo; NUM_SC_BANDS],
            active: [false; NUM_SC_BANDS],
            last: [None; NUM_SC_BANDS],
            any_mid_side: false,
        }
    }
}

impl SideChainEq {
    pub fn reset(&mut self) {
        for band in &mut self.states {
            for ch in band.iter_mut() {
                ch.iter_mut().for_each(BiquadState::reset);
            }
        }
    }

    pub fn update(&mut self, bands: &[ScBandParams; NUM_SC_BANDS], sample_rate: f64) {
        self.any_mid_side = false;
        for (i, p) in bands.iter().enumerate() {
            let on = p.used.value() && p.enabled.value();
            if !on {
                self.active[i] = false;
                self.last[i] = None;
                continue;
            }
            let d = band_design(p);
            if self.last[i] != Some(d) {
                let topology = self.last[i].is_none_or(|l| l.shape != d.shape || l.slope_db != d.slope_db);
                design_band(&d, sample_rate, &mut self.sos[i]);
                if topology {
                    self.states[i]
                        .iter_mut()
                        .for_each(|s| s.iter_mut().for_each(BiquadState::reset));
                }
                self.last[i] = Some(d);
            }
            self.active[i] = true;
            self.placement[i] = p.placement.value();
            self.any_mid_side |= self.placement[i] != ScPlacement::Stereo;
        }
    }

    #[inline]
    pub fn process(&mut self, mut x: [f32; 2], stereo: bool) -> [f32; 2] {
        let channels = if stereo { 2 } else { 1 };
        for i in 0..NUM_SC_BANDS {
            if self.active[i] && (self.placement[i] == ScPlacement::Stereo || !stereo) {
                for (c, v) in x.iter_mut().enumerate().take(channels) {
                    *v = self.sos[i].process(&mut self.states[i][c], *v as f64) as f32;
                }
            }
        }
        if stereo && self.any_mid_side {
            let mut ms = [(x[0] + x[1]) * 0.5, (x[0] - x[1]) * 0.5];
            for i in 0..NUM_SC_BANDS {
                let c = match self.placement[i] {
                    ScPlacement::Mid => 0,
                    ScPlacement::Side => 1,
                    ScPlacement::Stereo => continue,
                };
                if self.active[i] {
                    ms[c] = self.sos[i].process(&mut self.states[i][c], ms[c] as f64) as f32;
                }
            }
            x = [ms[0] + ms[1], ms[0] - ms[1]];
        }
        x
    }
}

/// A 0 dBFS pulse train locked to the host tempo.
#[derive(Default)]
pub struct PulseGenerator {
    beats: f64,
}

impl PulseGenerator {
    /// Re-syncs to the host position at the start of a block (if the host is playing).
    pub fn sync(&mut self, transport: &Transport) {
        if transport.playing {
            if let Some(b) = transport.pos_beats() {
                self.beats = b;
            }
        }
    }

    /// Advances one sample and returns 1.0 while the pulse is high.
    #[inline]
    pub fn next(&mut self, beats_per_sample: f64, period_beats: f64, length: f64) -> f32 {
        let phase = (self.beats / period_beats).rem_euclid(1.0);
        self.beats += beats_per_sample;
        if phase < length {
            1.0
        } else {
            0.0
        }
    }
}
