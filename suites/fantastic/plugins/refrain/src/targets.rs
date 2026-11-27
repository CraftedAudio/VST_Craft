//! Everything a modulation slot can be connected to. Keys are parameter IDs.

use craft_mod::TargetDef;

/// Octaves covered by a frequency parameter (20 Hz to 20 kHz).
const FREQ_OCTAVES: f32 = 9.966;

macro_rules! filter {
    ($n:literal) => {
        [
            TargetDef::freq(concat!("ffreq_", $n), concat!("Filter ", $n, " Frequency"), FREQ_OCTAVES),
            TargetDef::new(concat!("fgain_", $n), concat!("Filter ", $n, " Gain")),
            TargetDef::new(concat!("fq_", $n), concat!("Filter ", $n, " Q")),
            TargetDef::new(concat!("fpan_", $n), concat!("Filter ", $n, " Pan")),
        ]
    };
}

macro_rules! tap {
    ($n:literal) => {
        [
            TargetDef::new(concat!("tlevel_", $n), concat!("Tap ", $n, " Level")),
            TargetDef::new(concat!("tfactor_", $n), concat!("Tap ", $n, " Time")),
            TargetDef::new(concat!("tpan_", $n), concat!("Tap ", $n, " Pan")),
        ]
    };
}

const MAIN: [TargetDef; 26] = [
    TargetDef::new("time", "Delay Time"),
    TargetDef::new("offset", "Delay Offset"),
    TargetDef::new("time_pan", "Delay Time Pan"),
    TargetDef::new("freeze", "Freeze"),
    TargetDef::new("feedback", "Feedback"),
    TargetDef::new("fb_pan", "Feedback Pan"),
    TargetDef::new("cross", "Cross Feedback"),
    TargetDef::new("width", "Stereo Width"),
    TargetDef::new("wet", "Wet Level"),
    TargetDef::new("wet_pan", "Wet Pan"),
    TargetDef::new("mix", "Mix"),
    TargetDef::new("drive", "Drive"),
    TargetDef::new("lofi", "Lo-Fi"),
    TargetDef::new("diffuse", "Diffuse"),
    TargetDef::new("dynamics", "Dynamics"),
    // Two octaves across the range, so a snapping XLFO steps it in semitones
    TargetDef::freq("pitch", "Pitch", 2.0),
    TargetDef::new("duck", "Ducking"),
    TargetDef::new("duck_release", "Duck Release"),
    TargetDef::new("wow", "Wow & Flutter"),
    TargetDef::new("age", "Age"),
    TargetDef::new("tap_level", "Main Tap Level"),
    TargetDef::new("tap_pan", "Main Tap Pan"),
    TargetDef::new("in_level", "Input Level"),
    TargetDef::new("in_pan", "Input Pan"),
    TargetDef::new("out_level", "Output Level"),
    TargetDef::new("out_pan", "Output Pan"),
];

const fn build() -> [TargetDef; 26 + 24 + 45] {
    let groups: [[TargetDef; 4]; 6] = [filter!("1"), filter!("2"), filter!("3"), filter!("4"), filter!("5"), filter!("6")];
    let taps: [[TargetDef; 3]; 15] = [
        tap!("1"),
        tap!("2"),
        tap!("3"),
        tap!("4"),
        tap!("5"),
        tap!("6"),
        tap!("7"),
        tap!("8"),
        tap!("9"),
        tap!("10"),
        tap!("11"),
        tap!("12"),
        tap!("13"),
        tap!("14"),
        tap!("15"),
    ];
    let mut out = [TargetDef::new("", ""); 26 + 24 + 45];
    let mut i = 0;
    while i < 26 {
        out[i] = MAIN[i];
        i += 1;
    }
    let mut g = 0;
    while g < 6 {
        let mut k = 0;
        while k < 4 {
            out[26 + g * 4 + k] = groups[g][k];
            k += 1;
        }
        g += 1;
    }
    let mut t = 0;
    while t < 15 {
        let mut k = 0;
        while k < 3 {
            out[50 + t * 3 + k] = taps[t][k];
            k += 1;
        }
        t += 1;
    }
    out
}

pub static TARGETS: [TargetDef; 95] = build();

/// Indices into [`TARGETS`] (checked by the tests).
pub mod t {
    pub const TIME: usize = 0;
    pub const OFFSET: usize = 1;
    pub const TIME_PAN: usize = 2;
    pub const FREEZE: usize = 3;
    pub const FEEDBACK: usize = 4;
    pub const FB_PAN: usize = 5;
    pub const CROSS: usize = 6;
    pub const WIDTH: usize = 7;
    pub const WET: usize = 8;
    pub const WET_PAN: usize = 9;
    pub const MIX: usize = 10;
    pub const DRIVE: usize = 11;
    pub const LOFI: usize = 12;
    pub const DIFFUSE: usize = 13;
    pub const DYNAMICS: usize = 14;
    pub const PITCH: usize = 15;
    pub const DUCK: usize = 16;
    pub const DUCK_RELEASE: usize = 17;
    pub const WOW: usize = 18;
    pub const AGE: usize = 19;
    pub const TAP_LEVEL: usize = 20;
    pub const TAP_PAN: usize = 21;
    pub const IN_LEVEL: usize = 22;
    pub const IN_PAN: usize = 23;
    pub const OUT_LEVEL: usize = 24;
    pub const OUT_PAN: usize = 25;

    /// Filter `i` (0-based): 0 frequency, 1 gain, 2 Q, 3 pan.
    pub const fn filter(i: usize, k: usize) -> usize {
        26 + i * 4 + k
    }

    /// Extra tap `i` (0-based): 0 level, 1 time, 2 pan.
    pub const fn tap(i: usize, k: usize) -> usize {
        50 + i * 3 + k
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nice_plug::prelude::Params;

    #[test]
    fn every_target_is_a_parameter() {
        let params = crate::params::RefrainParams::default();
        let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for t in TARGETS.iter() {
            assert!(ids.iter().any(|i| i == t.key), "{} is not a parameter", t.key);
        }
        assert!(TARGETS.len() <= craft_mod::engine::MAX_TARGETS);
    }

    #[test]
    fn index_constants_match_the_keys() {
        let checks = [
            (t::TIME, "time"),
            (t::FREEZE, "freeze"),
            (t::MIX, "mix"),
            (t::PITCH, "pitch"),
            (t::AGE, "age"),
            (t::TAP_PAN, "tap_pan"),
            (t::OUT_PAN, "out_pan"),
            (t::filter(0, 0), "ffreq_1"),
            (t::filter(5, 3), "fpan_6"),
            (t::tap(0, 0), "tlevel_1"),
            (t::tap(14, 2), "tpan_15"),
        ];
        for (i, key) in checks {
            assert_eq!(TARGETS[i].key, key);
        }
    }
}
