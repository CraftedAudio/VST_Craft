//! Everything a modulation slot can be connected to. Keys are parameter IDs.

use craft_mod::TargetDef;

/// Octaves covered by a frequency parameter (20 Hz to 20 kHz).
const FREQ_OCTAVES: f32 = 9.966;

/// Per-band target keys (without the band suffix), in table order.
pub const BAND_KEYS: [&str; 12] = ["drive", "drivepan", "mix", "fb", "fbfreq", "dyn", "bass", "mid", "treble", "presence", "level", "levelpan"];

macro_rules! band {
    ($n:literal) => {
        [
            TargetDef::new(concat!("drive_", $n), concat!("Band ", $n, " Drive")),
            TargetDef::new(concat!("drivepan_", $n), concat!("Band ", $n, " Drive Pan")),
            TargetDef::new(concat!("mix_", $n), concat!("Band ", $n, " Mix")),
            TargetDef::new(concat!("fb_", $n), concat!("Band ", $n, " Feedback")),
            TargetDef::freq(concat!("fbfreq_", $n), concat!("Band ", $n, " Feedback Frequency"), FREQ_OCTAVES),
            TargetDef::new(concat!("dyn_", $n), concat!("Band ", $n, " Dynamics")),
            TargetDef::new(concat!("bass_", $n), concat!("Band ", $n, " Bass")),
            TargetDef::new(concat!("mid_", $n), concat!("Band ", $n, " Mid")),
            TargetDef::new(concat!("treble_", $n), concat!("Band ", $n, " Treble")),
            TargetDef::new(concat!("presence_", $n), concat!("Band ", $n, " Presence")),
            TargetDef::new(concat!("level_", $n), concat!("Band ", $n, " Level")),
            TargetDef::new(concat!("levelpan_", $n), concat!("Band ", $n, " Level Pan")),
        ]
    };
}

const MAIN: [TargetDef; 5] = [
    TargetDef::new("in_level", "Input Level"),
    TargetDef::new("in_pan", "Input Pan"),
    TargetDef::new("out_level", "Output Level"),
    TargetDef::new("out_pan", "Output Pan"),
    TargetDef::new("mix", "Mix"),
];

const CROSSOVERS: [TargetDef; 5] = [
    TargetDef::freq("xfreq_1", "Crossover 1", FREQ_OCTAVES),
    TargetDef::freq("xfreq_2", "Crossover 2", FREQ_OCTAVES),
    TargetDef::freq("xfreq_3", "Crossover 3", FREQ_OCTAVES),
    TargetDef::freq("xfreq_4", "Crossover 4", FREQ_OCTAVES),
    TargetDef::freq("xfreq_5", "Crossover 5", FREQ_OCTAVES),
];

const N: usize = 5 + 6 * 12 + 5;

const fn build() -> [TargetDef; N] {
    let bands: [[TargetDef; 12]; 6] = [band!("1"), band!("2"), band!("3"), band!("4"), band!("5"), band!("6")];
    let mut out = [TargetDef::new("", ""); N];
    let mut i = 0;
    while i < 5 {
        out[i] = MAIN[i];
        out[t::crossover(i)] = CROSSOVERS[i];
        i += 1;
    }
    let mut b = 0;
    while b < 6 {
        let mut k = 0;
        while k < 12 {
            out[t::band(b, k)] = bands[b][k];
            k += 1;
        }
        b += 1;
    }
    out
}

pub static TARGETS: [TargetDef; N] = build();

/// Indices into [`TARGETS`] (checked by the tests).
pub mod t {
    pub const IN_LEVEL: usize = 0;
    pub const IN_PAN: usize = 1;
    pub const OUT_LEVEL: usize = 2;
    pub const OUT_PAN: usize = 3;
    pub const MIX: usize = 4;

    pub const DRIVE: usize = 0;
    pub const DRIVE_PAN: usize = 1;
    pub const BAND_MIX: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const FEEDBACK_FREQ: usize = 4;
    pub const DYNAMICS: usize = 5;
    pub const BASS: usize = 6;
    pub const MID: usize = 7;
    pub const TREBLE: usize = 8;
    pub const PRESENCE: usize = 9;
    pub const LEVEL: usize = 10;
    pub const LEVEL_PAN: usize = 11;

    /// Band `b` (0-based), setting `k` (one of the constants above).
    pub const fn band(b: usize, k: usize) -> usize {
        5 + b * 12 + k
    }

    /// Crossover `j` (0-based).
    pub const fn crossover(j: usize) -> usize {
        5 + 6 * 12 + j
    }
}

/// The band number (0-based) and base key of a per-band key such as `drive_3`.
pub fn split_band_key(key: &str) -> Option<(&str, usize)> {
    let (base, n) = key.rsplit_once('_')?;
    let n: usize = n.parse().ok()?;
    (n >= 1).then_some((base, n - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nice_plug::prelude::Params;

    #[test]
    fn every_target_is_a_parameter() {
        let params = crate::params::KilnParams::default();
        let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for t in TARGETS.iter() {
            assert!(ids.iter().any(|i| i == t.key), "{} is not a parameter", t.key);
        }
        assert!(TARGETS.len() <= craft_mod::engine::MAX_TARGETS);
    }

    #[test]
    fn index_constants_match_the_keys() {
        let checks = [
            (t::IN_LEVEL, "in_level"),
            (t::MIX, "mix"),
            (t::band(0, t::DRIVE), "drive_1"),
            (t::band(2, t::FEEDBACK_FREQ), "fbfreq_3"),
            (t::band(5, t::LEVEL_PAN), "levelpan_6"),
            (t::crossover(0), "xfreq_1"),
            (t::crossover(4), "xfreq_5"),
        ];
        for (i, key) in checks {
            assert_eq!(TARGETS[i].key, key);
        }
        for b in 0..6 {
            for (k, base) in BAND_KEYS.iter().enumerate() {
                assert_eq!(TARGETS[t::band(b, k)].key, format!("{base}_{}", b + 1));
            }
        }
    }
}
