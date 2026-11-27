//! The patch compiled for the audio thread: waves rendered to tables, everything in fixed-size
//! arrays. Built on the editor's thread (it allocates), handed over whole.

use super::patch::*;
use super::wave::{PointKind, TABLE};

/// One lane, ready to play.
#[derive(Clone)]
pub struct CLane {
    /// The rendered wave ([`TABLE`] values), empty for lanes that don't exist.
    pub table: Vec<f32>,
    /// Changes when the wave changes (lets the engine tell user edits from re-sends).
    pub hash: u64,
    pub smooth: f32,
    pub cells: u32,
    pub swing: f32,
    pub chance: [u8; 64],
    pub chance_on: bool,
    pub env: Env,
    pub neutral: f32,
    /// Reverb Volume: the points (phases) where tails are cleared (hard points at 0).
    pub clears: [f32; 16],
    pub n_clears: usize,
}

impl Default for CLane {
    fn default() -> Self {
        Self { table: Vec::new(), hash: 0, smooth: 0.0, cells: 16, swing: 0.0, chance: [100; 64], chance_on: false, env: Env::default(), neutral: 0.5, clears: [0.0; 16], n_clears: 0 }
    }
}

#[derive(Clone, Default)]
pub struct CBand {
    pub timing: Timing,
    pub lanes: [CLane; 2],
    /// Hash of the band's source (noise or impulse response) name.
    pub source: u64,
}

#[derive(Clone)]
pub struct CModule {
    pub kind: Kind,
    pub bands: [CBand; 3],
    /// Split frequencies (0 = none) and slopes (dB per octave).
    pub split: [f32; 2],
    pub slope: [u8; 2],
    pub solo: Option<u8>,
    pub detectors: [Detector; 3],
    pub solo_sc: bool,
}

impl CModule {
    pub fn has_band(&self, b: usize) -> bool {
        match b {
            0 => self.split[0] > 0.0,
            2 => self.split[1] > 0.0,
            _ => true,
        }
    }
}

pub struct CPalette {
    pub kind: Kind,
    pub band: u8,
    pub lane: u8,
    pub table: Vec<f32>,
}

pub struct Compiled {
    pub version: u64,
    pub chain: [Kind; KINDS],
    pub chain_len: usize,
    /// One per kind, in [`Kind::ALL`] order (only those in the chain have tables).
    pub modules: Vec<CModule>,
    pub palette: Vec<Option<CPalette>>,
    pub midi_switch: bool,
    pub midi_channel: u8,
    pub trigger: TriggerSetup,
    pub audio_trigger: bool,
}

impl Default for Compiled {
    fn default() -> Self {
        compile(&Patch::default())
    }
}

impl Compiled {
    pub fn chain(&self) -> &[Kind] {
        &self.chain[..self.chain_len]
    }

    pub fn module(&self, k: Kind) -> &CModule {
        &self.modules[k.index()]
    }

    pub fn in_chain(&self, k: Kind) -> bool {
        self.chain().contains(&k)
    }
}

/// FNV-1a hash of a string (source names).
pub fn hash_str(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn hash_table(t: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for v in t.iter().step_by(3) {
        h ^= v.to_bits() as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn render(w: &super::wave::Wave) -> Vec<f32> {
    let mut t = vec![0.0; TABLE];
    w.render(&mut t);
    t
}

fn compile_lane(l: &Lane, def: &LaneDef, kind: Kind, lane_index: usize, with_table: bool) -> CLane {
    let mut c = CLane { smooth: l.smooth, cells: l.grid.clamp(1, 64) as u32, swing: l.swing.clamp(0.0, 1.0), env: l.env, neutral: def.neutral, ..CLane::default() };
    if with_table {
        c.table = render(&l.wave);
        c.hash = hash_table(&c.table);
    }
    for (i, &ch) in l.chance.iter().take(64).enumerate() {
        c.chance[i] = ch.min(100);
    }
    c.chance_on = l.chance_active();
    if !kind.has_env() {
        c.env.on = false;
    }
    if !kind.env_follow_duck() {
        c.env.duck = false;
    }
    // Reverb Volume: hard points at zero clear the tail (the last of a run of them)
    if kind == Kind::Reverb && lane_index == 1 {
        let p = &l.wave.points;
        for i in 0..p.len() {
            let here = p[i];
            if here.y > 1e-4 || here.kind != PointKind::Hard {
                continue;
            }
            // Skip when the wave stays at zero up to the next point
            let next_zero = p.get(i + 1).is_some_and(|n| n.y <= 1e-4 && n.kind == PointKind::Hard);
            if next_zero || c.n_clears >= c.clears.len() {
                continue;
            }
            c.clears[c.n_clears] = here.x.min(0.9999);
            c.n_clears += 1;
        }
    }
    c
}

/// Compiles the patch. Only modules in the chain get their waves rendered.
pub fn compile(p: &Patch) -> Compiled {
    let mut chain = [Kind::Time; KINDS];
    let mut n = 0;
    for &k in p.chain.iter().take(KINDS) {
        chain[n] = k;
        n += 1;
    }
    let modules = Kind::ALL
        .iter()
        .map(|&k| {
            let m = p.module(k);
            let active = p.chain.contains(&k);
            let defs = k.lanes();
            let bands = std::array::from_fn(|b| {
                let band = &m.bands[b.min(m.bands.len() - 1)];
                let timing_band = &m.bands[m.timing_band(b).min(m.bands.len() - 1)];
                let mut timing = timing_band.timing;
                if timing.mode == LfoMode::Pitch {
                    timing.trigger = Trigger::Midi;
                }
                let lanes = std::array::from_fn(|i| match (band.lanes.get(i), defs.get(i)) {
                    (Some(l), Some(d)) => compile_lane(l, d, k, i, active && m.has_band(b)),
                    _ => CLane::default(),
                });
                CBand { timing, lanes, source: hash_str(&band.source) }
            });
            CModule {
                kind: k,
                bands,
                split: [m.split_lo.max(0.0), m.split_hi.max(0.0)],
                slope: [SLOPES[m.slope_lo.min(2) as usize], SLOPES[m.slope_hi.min(2) as usize]],
                solo: m.solo.filter(|&s| s < 3 && m.has_band(s as usize)),
                detectors: m.detectors,
                solo_sc: m.solo_sc,
            }
        })
        .collect();
    let palette = p
        .palette
        .iter()
        .take(9)
        .map(|s| s.as_ref().map(|s| CPalette { kind: s.kind, band: s.band.min(2), lane: s.lane.min(1), table: render(&s.wave) }))
        .collect();
    Compiled {
        version: 0,
        chain,
        chain_len: n,
        modules,
        palette,
        midi_switch: p.midi_switch,
        midi_channel: p.midi_channel,
        trigger: p.trigger,
        audio_trigger: p.uses_audio_trigger(),
    }
}
