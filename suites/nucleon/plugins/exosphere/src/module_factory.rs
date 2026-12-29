//! Factory presets for the single modules: starting points for building a chain by hand.
//!
//! They are built in rather than written to disk, and are listed above the user's own presets in
//! the module preset window. Parameters that aren't listed load at their defaults, so a preset
//! always describes the whole module. The first preset of each module is the plain starting point.

use crate::params::ModuleKind;
use craft_gui::presets::{FactoryPreset, PresetFile, StoredValue, Val, Val::*};

const fn preset(name: &'static str, description: &'static str, values: &'static [(&'static str, Val)]) -> FactoryPreset {
    FactoryPreset { folder: "", name, description, values }
}

/// The factory presets of a module. Equalizer 1 and 2 share a set, written for Equalizer 1.
pub fn presets(kind: ModuleKind) -> &'static [FactoryPreset] {
    match kind {
        ModuleKind::Empty => &[],
        ModuleKind::Equalizer1 | ModuleKind::Equalizer2 => EQUALIZER,
        ModuleKind::DynamicEq => DYNAMIC_EQ,
        ModuleKind::Dynamics => DYNAMICS,
        ModuleKind::Harmonics => HARMONICS,
        ModuleKind::StereoWidth => STEREO_WIDTH,
        ModuleKind::Microdynamics => MICRODYNAMICS,
        ModuleKind::Maximizer => MAXIMIZER,
        ModuleKind::BassShaper => BASS_SHAPER,
        ModuleKind::Clarifier => CLARIFIER,
        ModuleKind::LowContrast => LOW_CONTRAST,
        ModuleKind::MixRebalance => MIX_REBALANCE,
        ModuleKind::MatchEq => MATCH_EQ,
        ModuleKind::ResonanceTamer => RESONANCE_TAMER,
        ModuleKind::TonalBalancer => TONAL_BALANCER,
        ModuleKind::SourceEq => SOURCE_EQ,
        ModuleKind::PeakRestore => PEAK_RESTORE,
        ModuleKind::RetroCompressor => RETRO_COMPRESSOR,
        ModuleKind::RetroEq => RETRO_EQ,
        ModuleKind::RetroLimiter => RETRO_LIMITER,
        ModuleKind::RetroTape => RETRO_TAPE,
    }
}

/// A factory preset in the form saved presets have, with the parameter IDs of `kind`.
pub fn to_file(kind: ModuleKind, preset: &FactoryPreset) -> PresetFile {
    let mut file = PresetFile::new(crate::factory::PLUGIN.name, env!("CARGO_PKG_VERSION"), preset.name);
    for (id, value) in preset.values {
        let id = match (kind, id.strip_prefix("eq1_")) {
            (ModuleKind::Equalizer2, Some(rest)) => format!("eq2_{rest}"),
            _ => (*id).to_string(),
        };
        let stored = match value {
            F(v) => StoredValue { value: *v, text: None },
            B(b) => StoredValue { value: *b as u8 as f32, text: None },
            E(name) => StoredValue { value: 0.0, text: Some((*name).into()) },
        };
        file.params.insert(id, stored);
    }
    file
}

static EQUALIZER: &[FactoryPreset] = &[
    preset("Mastering Start", "A rumble cut and four flat bands at useful places, ready to adjust", &[
        ("eq1_on_1_1", B(true)), ("eq1_shape_1_1", E("Low Cut")), ("eq1_freq_1_1", F(25.0)),
        ("eq1_on_2_1", B(true)), ("eq1_shape_2_1", E("Low Shelf Gentle")), ("eq1_freq_2_1", F(90.0)),
        ("eq1_on_3_1", B(true)), ("eq1_freq_3_1", F(300.0)), ("eq1_q_3_1", F(0.8)),
        ("eq1_on_4_1", B(true)), ("eq1_freq_4_1", F(3000.0)), ("eq1_q_4_1", F(0.8)),
        ("eq1_on_5_1", B(true)), ("eq1_shape_5_1", E("High Shelf Gentle")), ("eq1_freq_5_1", F(10000.0)),
    ]),
    preset("Weight and Air", "Broad lifts at both ends with a small dip in the low mids", &[
        ("eq1_on_1_1", B(true)), ("eq1_shape_1_1", E("Low Shelf Gentle")), ("eq1_freq_1_1", F(80.0)), ("eq1_gain_1_1", F(1.2)),
        ("eq1_on_2_1", B(true)), ("eq1_freq_2_1", F(320.0)), ("eq1_gain_2_1", F(-0.8)), ("eq1_q_2_1", F(0.7)),
        ("eq1_on_8_1", B(true)), ("eq1_shape_8_1", E("High Shelf Gentle")), ("eq1_freq_8_1", F(11000.0)), ("eq1_gain_8_1", F(1.6)),
    ]),
    preset("Clear the Mud", "Tightens the lows and takes the box out of a cloudy mix", &[
        ("eq1_on_1_1", B(true)), ("eq1_shape_1_1", E("Low Cut")), ("eq1_freq_1_1", F(30.0)), ("eq1_slope_1_1", E("24 dB/oct")),
        ("eq1_on_2_1", B(true)), ("eq1_shape_2_1", E("Proportional Q")), ("eq1_freq_2_1", F(280.0)), ("eq1_gain_2_1", F(-2.0)), ("eq1_q_2_1", F(0.9)),
        ("eq1_on_4_1", B(true)), ("eq1_freq_4_1", F(2800.0)), ("eq1_gain_4_1", F(0.7)), ("eq1_q_4_1", F(0.7)),
    ]),
    preset("Soften the Top", "Eases harsh upper mids and rolls the brightness back", &[
        ("eq1_on_5_1", B(true)), ("eq1_freq_5_1", F(3800.0)), ("eq1_gain_5_1", F(-1.5)), ("eq1_q_5_1", F(1.0)),
        ("eq1_on_8_1", B(true)), ("eq1_shape_8_1", E("High Shelf Gentle")), ("eq1_freq_8_1", F(8000.0)), ("eq1_gain_8_1", F(-1.5)),
    ]),
    preset("Mid/Side Space", "Mid/Side: presence in the center, air and a low cut on the sides", &[
        ("eq1_mode", E("Mid/Side")), ("eq1_link", B(false)),
        ("eq1_on_4_1", B(true)), ("eq1_freq_4_1", F(2500.0)), ("eq1_gain_4_1", F(0.8)), ("eq1_q_4_1", F(0.7)),
        ("eq1_on_1_2", B(true)), ("eq1_shape_1_2", E("Low Cut")), ("eq1_freq_1_2", F(110.0)),
        ("eq1_on_8_2", B(true)), ("eq1_shape_8_2", E("High Shelf Gentle")), ("eq1_freq_8_2", F(9000.0)), ("eq1_gain_8_2", F(2.0)),
    ]),
    preset("Brighter Attacks", "Transient/Sustain: lifts the snap of the attacks and leaves the sustain alone", &[
        ("eq1_mode", E("Transient/Sustain")), ("eq1_link", B(false)),
        ("eq1_on_4_1", B(true)), ("eq1_freq_4_1", F(4000.0)), ("eq1_gain_4_1", F(2.0)), ("eq1_q_4_1", F(0.7)),
        ("eq1_on_8_1", B(true)), ("eq1_shape_8_1", E("High Shelf Gentle")), ("eq1_freq_8_1", F(9000.0)), ("eq1_gain_8_1", F(1.5)),
        ("eq1_on_2_2", B(true)), ("eq1_freq_2_2", F(260.0)), ("eq1_gain_2_2", F(-1.0)), ("eq1_q_2_2", F(0.8)),
    ]),
    preset("Linear-Phase Cleanup", "Digital mode: a steep rumble cut and narrow, phase-true dips to move onto problems", &[
        ("eq1_digital", B(true)),
        ("eq1_on_1_1", B(true)), ("eq1_shape_1_1", E("Surgical Low Cut")), ("eq1_freq_1_1", F(28.0)),
        ("eq1_on_3_1", B(true)), ("eq1_shape_3_1", E("Surgical Bell")), ("eq1_freq_3_1", F(400.0)), ("eq1_gain_3_1", F(-2.0)), ("eq1_q_3_1", F(4.0)),
        ("eq1_on_6_1", B(true)), ("eq1_shape_6_1", E("Surgical Bell")), ("eq1_freq_6_1", F(3200.0)), ("eq1_gain_6_1", F(-2.0)), ("eq1_q_6_1", F(4.0)),
    ]),
];

static DYNAMIC_EQ: &[FactoryPreset] = &[
    preset("Four-Zone Control", "Gentle downward cuts on boom, mud, harshness and sibilance: set each Threshold to taste", &[
        ("deq_on_1_1", B(true)), ("deq_shape_1_1", E("Gentle Low Shelf")), ("deq_freq_1_1", F(90.0)), ("deq_gain_1_1", F(-2.0)), ("deq_thr_1_1", F(-18.0)),
        ("deq_on_2_1", B(true)), ("deq_freq_2_1", F(280.0)), ("deq_gain_2_1", F(-2.0)), ("deq_thr_2_1", F(-24.0)),
        ("deq_on_3_1", B(true)), ("deq_freq_3_1", F(3200.0)), ("deq_gain_3_1", F(-2.0)), ("deq_thr_3_1", F(-30.0)),
        ("deq_on_4_1", B(true)), ("deq_freq_4_1", F(7500.0)), ("deq_gain_4_1", F(-2.5)), ("deq_q_4_1", F(1.5)), ("deq_thr_4_1", F(-34.0)), ("deq_attack_4_1", F(3.0)), ("deq_release_4_1", F(70.0)),
    ]),
    preset("Master De-Esser", "Fast cut around 7 kHz, only when sibilance jumps out", &[
        ("deq_on_1_1", B(true)), ("deq_freq_1_1", F(7000.0)), ("deq_gain_1_1", F(-5.0)), ("deq_q_1_1", F(1.8)), ("deq_thr_1_1", F(-32.0)), ("deq_attack_1_1", F(1.5)), ("deq_release_1_1", F(50.0)),
    ]),
    preset("Boom Catcher", "Holds back ringing low notes and leaves quiet bass full", &[
        ("deq_on_1_1", B(true)), ("deq_freq_1_1", F(75.0)), ("deq_gain_1_1", F(-4.0)), ("deq_q_1_1", F(1.2)), ("deq_thr_1_1", F(-18.0)), ("deq_attack_1_1", F(20.0)), ("deq_release_1_1", F(150.0)),
        ("deq_on_2_1", B(true)), ("deq_freq_2_1", F(160.0)), ("deq_gain_2_1", F(-3.0)), ("deq_q_2_1", F(1.4)), ("deq_thr_2_1", F(-22.0)),
    ]),
    preset("Harshness Guard", "Two quick dips in the 2.5-5 kHz region for loud guitars, cymbals and voices", &[
        ("deq_on_1_1", B(true)), ("deq_freq_1_1", F(2600.0)), ("deq_gain_1_1", F(-3.0)), ("deq_q_1_1", F(1.6)), ("deq_thr_1_1", F(-30.0)), ("deq_attack_1_1", F(5.0)), ("deq_release_1_1", F(90.0)),
        ("deq_on_2_1", B(true)), ("deq_freq_2_1", F(4600.0)), ("deq_gain_2_1", F(-3.0)), ("deq_q_2_1", F(1.6)), ("deq_thr_2_1", F(-32.0)), ("deq_attack_2_1", F(4.0)), ("deq_release_2_1", F(80.0)),
    ]),
    preset("Kick Lift", "Upward: adds low-end weight only on the hits", &[
        ("deq_on_1_1", B(true)), ("deq_freq_1_1", F(60.0)), ("deq_gain_1_1", F(2.5)), ("deq_q_1_1", F(1.1)), ("deq_thr_1_1", F(-20.0)), ("deq_up_1_1", B(true)), ("deq_attack_1_1", F(8.0)), ("deq_release_1_1", F(90.0)),
    ]),
    preset("Air on Quiet Parts", "A soft high lift that backs away when the top gets loud", &[
        ("deq_on_1_1", B(true)), ("deq_shape_1_1", E("Gentle High Shelf")), ("deq_freq_1_1", F(9000.0)), ("deq_gain_1_1", F(2.5)), ("deq_thr_1_1", F(-36.0)), ("deq_attack_1_1", F(5.0)), ("deq_release_1_1", F(200.0)),
    ]),
    preset("Side Low Control", "Mid/Side: catches low-end build-up and harsh highs on the sides only", &[
        ("deq_mode", E("Mid/Side")), ("deq_link", B(false)),
        ("deq_on_1_2", B(true)), ("deq_shape_1_2", E("Gentle Low Shelf")), ("deq_freq_1_2", F(160.0)), ("deq_gain_1_2", F(-6.0)), ("deq_thr_1_2", F(-40.0)),
        ("deq_on_2_2", B(true)), ("deq_freq_2_2", F(5000.0)), ("deq_gain_2_2", F(-3.0)), ("deq_thr_2_2", F(-40.0)), ("deq_attack_2_2", F(5.0)),
    ]),
];

static DYNAMICS: &[FactoryPreset] = &[
    preset("Bus Glue", "One band, low ratio and a slow attack: lower the threshold for 1-2 dB of reduction", &[
        ("dyn_detect", E("RMS")), ("dyn_adaptive", B(true)), ("dyn_autogain", B(true)),
        ("dyn_dfilter", E("High-Pass")), ("dyn_dfreq", F(90.0)),
        ("dyn_cthr_1_1", F(-18.0)), ("dyn_cratio_1_1", F(1.6)), ("dyn_catt_1_1", F(30.0)), ("dyn_crel_1_1", F(200.0)), ("dyn_cknee_1_1", F(8.0)),
    ]),
    preset("Three-Band Balance", "Even control of lows, mids and highs, each with fitting timing", &[
        ("dyn_bands", F(3.0)), ("dyn_x1", F(140.0)), ("dyn_x2", F(3000.0)), ("dyn_detect", E("RMS")), ("dyn_adaptive", B(true)), ("dyn_autogain", B(true)),
        ("dyn_cthr_1_1", F(-20.0)), ("dyn_cratio_1_1", F(2.0)), ("dyn_catt_1_1", F(35.0)), ("dyn_crel_1_1", F(220.0)),
        ("dyn_cthr_2_1", F(-22.0)), ("dyn_cratio_2_1", F(1.6)), ("dyn_catt_2_1", F(20.0)), ("dyn_crel_2_1", F(160.0)),
        ("dyn_cthr_3_1", F(-30.0)), ("dyn_cratio_3_1", F(1.6)), ("dyn_catt_3_1", F(8.0)), ("dyn_crel_3_1", F(90.0)),
    ]),
    preset("Four-Band Density", "Firmer multiband compression, blended with the dry signal for a dense, open sound", &[
        ("dyn_bands", F(4.0)), ("dyn_x1", F(110.0)), ("dyn_x2", F(800.0)), ("dyn_x3", F(5500.0)), ("dyn_adaptive", B(true)), ("dyn_autogain", B(true)),
        ("dyn_cthr_1_1", F(-22.0)), ("dyn_cratio_1_1", F(3.0)), ("dyn_catt_1_1", F(25.0)), ("dyn_crel_1_1", F(200.0)), ("dyn_parallel_1_1", F(40.0)),
        ("dyn_cthr_2_1", F(-24.0)), ("dyn_cratio_2_1", F(2.5)), ("dyn_catt_2_1", F(15.0)), ("dyn_crel_2_1", F(150.0)), ("dyn_parallel_2_1", F(40.0)),
        ("dyn_cthr_3_1", F(-28.0)), ("dyn_cratio_3_1", F(2.5)), ("dyn_catt_3_1", F(10.0)), ("dyn_crel_3_1", F(110.0)), ("dyn_parallel_3_1", F(40.0)),
        ("dyn_cthr_4_1", F(-34.0)), ("dyn_cratio_4_1", F(2.0)), ("dyn_catt_4_1", F(5.0)), ("dyn_crel_4_1", F(80.0)), ("dyn_parallel_4_1", F(40.0)),
    ]),
    preset("Steady the Bass", "Compresses only below 130 Hz, for a low end that jumps from note to note", &[
        ("dyn_bands", F(2.0)), ("dyn_x1", F(130.0)), ("dyn_detect", E("RMS")), ("dyn_autogain", B(true)), ("dyn_on_2_1", B(false)),
        ("dyn_cthr_1_1", F(-22.0)), ("dyn_cratio_1_1", F(3.0)), ("dyn_catt_1_1", F(30.0)), ("dyn_crel_1_1", F(180.0)),
    ]),
    preset("Raise the Details", "Upward compression: brings up quiet passages and leaves the peaks alone", &[
        ("dyn_detect", E("RMS")), ("dyn_cthr_1_1", F(-18.0)), ("dyn_cratio_1_1", F(0.75)), ("dyn_catt_1_1", F(40.0)), ("dyn_crel_1_1", F(300.0)), ("dyn_cknee_1_1", F(12.0)),
    ]),
    preset("Peak Catcher", "Just the limiter stage with look-ahead, taking stray peaks off before the rest of the chain", &[
        ("dyn_lookahead", F(2.0)), ("dyn_lthr_1_1", F(-8.0)), ("dyn_lratio_1_1", F(8.0)), ("dyn_latt_1_1", F(0.5)), ("dyn_lrel_1_1", F(60.0)), ("dyn_lknee_1_1", F(3.0)),
    ]),
    preset("Steady Center, Open Sides", "Mid/Side: compresses the center and leaves the sides moving", &[
        ("dyn_mode", E("Mid/Side")), ("dyn_link", B(false)), ("dyn_detect", E("RMS")), ("dyn_adaptive", B(true)), ("dyn_autogain", B(true)),
        ("dyn_cthr_1_1", F(-20.0)), ("dyn_cratio_1_1", F(2.0)), ("dyn_catt_1_1", F(25.0)), ("dyn_crel_1_1", F(180.0)),
    ]),
];

static HARMONICS: &[FactoryPreset] = &[
    preset("Gentle Warmth", "One band of even harmonics: barely heard, missed when it's off", &[
        ("exc_char_1_1", E("Warm")), ("exc_amount_1_1", F(18.0)),
    ]),
    preset("Four-Band Polish", "A fitting color for each range: warm lows, tube mids, tape presence and a little air", &[
        ("exc_bands", F(4.0)), ("exc_x1", F(150.0)), ("exc_x2", F(1500.0)), ("exc_x3", F(7000.0)),
        ("exc_char_1_1", E("Warm")), ("exc_amount_1_1", F(15.0)),
        ("exc_char_2_1", E("Triode")), ("exc_amount_2_1", F(18.0)),
        ("exc_char_3_1", E("Tape")), ("exc_amount_3_1", F(12.0)),
        ("exc_char_4_1", E("Tube")), ("exc_amount_4_1", F(12.0)),
    ]),
    preset("Bass on Small Speakers", "Harmonics from the low end only, so the bass is heard on phones and laptops", &[
        ("exc_bands", F(2.0)), ("exc_x1", F(160.0)), ("exc_char_1_1", E("Dual Triode")), ("exc_amount_1_1", F(40.0)), ("exc_mix_1_1", F(70.0)),
    ]),
    preset("Open the Top", "Adds sparkle above 6 kHz, with a shelf to keep it smooth", &[
        ("exc_bands", F(2.0)), ("exc_x1", F(6000.0)), ("exc_char_2_1", E("Tube")), ("exc_amount_2_1", F(30.0)), ("exc_mix_2_1", F(60.0)), ("exc_postfreq", F(14000.0)), ("exc_postgain", F(-2.0)),
    ]),
    preset("Tape Density", "Fuller mids and a rounded top", &[
        ("exc_char_1_1", E("Tape")), ("exc_amount_1_1", F(28.0)), ("exc_mix_1_1", F(70.0)), ("exc_postfreq", F(9000.0)), ("exc_postgain", F(-1.5)),
    ]),
    preset("Transistor Bite", "Forward, gritty midrange for rock and hard drums", &[
        ("exc_bands", F(3.0)), ("exc_x1", F(250.0)), ("exc_x2", F(5000.0)), ("exc_char_2_1", E("Analog")), ("exc_amount_2_1", F(35.0)), ("exc_mix_2_1", F(50.0)),
    ]),
    preset("Warm Sustain", "Transient/Sustain: colors what rings on and keeps the attacks clean", &[
        ("exc_mode", E("Transient/Sustain")), ("exc_link", B(false)), ("exc_char_1_2", E("Dual Triode")), ("exc_amount_1_2", F(35.0)),
    ]),
];

static STEREO_WIDTH: &[FactoryPreset] = &[
    preset("Mono Lows, Wider Highs", "Centers the bass, keeps the mids and opens the top", &[
        ("img_bands", F(3.0)), ("img_x1", F(130.0)), ("img_x2", F(4000.0)), ("img_antiphase", B(true)),
        ("img_width_1_1", F(-100.0)), ("img_width_2_1", F(5.0)), ("img_width_3_1", F(20.0)),
    ]),
    preset("Bass to Center", "Everything below 120 Hz in mono, the rest untouched", &[
        ("img_bands", F(2.0)), ("img_x1", F(120.0)), ("img_width_1_1", F(-100.0)),
    ]),
    preset("Bass to Center, Nothing Lost", "Mono lows, with the low side signal folded into the center", &[
        ("img_bands", F(2.0)), ("img_x1", F(120.0)), ("img_width_1_1", F(-100.0)), ("img_rec", B(true)),
    ]),
    preset("Gradual Spread", "Four bands that get wider from bottom to top", &[
        ("img_bands", F(4.0)), ("img_x1", F(120.0)), ("img_x2", F(800.0)), ("img_x3", F(5000.0)), ("img_antiphase", B(true)),
        ("img_width_1_1", F(-80.0)), ("img_width_2_1", F(0.0)), ("img_width_3_1", F(15.0)), ("img_width_4_1", F(30.0)),
    ]),
    preset("Width from Mono", "Gives a narrow or mono mix some space; the mono sum stays the same", &[
        ("img_bands", F(2.0)), ("img_x1", F(200.0)), ("img_width_1_1", F(-100.0)), ("img_stz", B(true)), ("img_stzmode", E("II")), ("img_stzamt", F(35.0)),
    ]),
    preset("Focus the Image", "Pulls in a mix that is too wide or weak in mono", &[
        ("img_bands", F(2.0)), ("img_x1", F(200.0)), ("img_width_1_1", F(-80.0)), ("img_width_2_1", F(-25.0)),
    ]),
    preset("Wide Ambience", "Transient/Sustain: attacks stay centered while the sustain spreads", &[
        ("img_mode", E("Transient/Sustain")), ("img_link", B(false)), ("img_bands", F(2.0)), ("img_x1", F(200.0)), ("img_antiphase", B(true)),
        ("img_width_1_1", F(-80.0)), ("img_width_2_1", F(-10.0)), ("img_width_1_2", F(-80.0)), ("img_width_2_2", F(30.0)),
    ]),
];

static MICRODYNAMICS: &[FactoryPreset] = &[
    preset("Light Punch", "One band of gentle attack emphasis", &[("imp_impact_1_1", F(20.0))]),
    preset("Four-Band Punch", "Longer events in the lows, shorter in the highs, all slightly livelier", &[
        ("imp_bands", F(4.0)), ("imp_x1", F(130.0)), ("imp_x2", F(1200.0)), ("imp_x3", F(6000.0)),
        ("imp_impact_1_1", F(25.0)), ("imp_env_1_1", F(150.0)), ("imp_impact_2_1", F(18.0)), ("imp_env_2_1", F(90.0)),
        ("imp_impact_3_1", F(18.0)), ("imp_env_3_1", F(50.0)), ("imp_impact_4_1", F(10.0)), ("imp_env_4_1", F(30.0)),
    ]),
    preset("Wake Up the Drums", "Strong attacks in the lows and upper mids for a flat, over-compressed mix", &[
        ("imp_bands", F(3.0)), ("imp_x1", F(180.0)), ("imp_x2", F(2000.0)), ("imp_impact_1_1", F(45.0)), ("imp_env_1_1", F(120.0)),
        ("imp_impact_2_1", F(15.0)), ("imp_impact_3_1", F(35.0)), ("imp_env_3_1", F(40.0)),
    ]),
    preset("Micro Glue", "Negative impact: rounds the attacks and binds the mix together", &[("imp_impact_1_1", F(-22.0)), ("imp_env_1_1", F(120.0)), ("imp_slink", B(true))]),
    preset("Smooth the Top", "Softens spiky cymbals and consonants above 5 kHz", &[
        ("imp_bands", F(2.0)), ("imp_x1", F(5000.0)), ("imp_impact_2_1", F(-35.0)), ("imp_env_2_1", F(35.0)),
    ]),
    preset("In Time", "Synced to the host tempo: eighth-note lows, sixteenth-note mids and highs", &[
        ("imp_sync", B(true)), ("imp_bands", F(3.0)), ("imp_x1", F(150.0)), ("imp_x2", F(4000.0)),
        ("imp_impact_1_1", F(30.0)), ("imp_note_1_1", E("1/8")), ("imp_impact_2_1", F(20.0)), ("imp_note_2_1", E("1/16")), ("imp_impact_3_1", F(15.0)), ("imp_note_3_1", E("1/16")),
    ]),
];

static MAXIMIZER: &[FactoryPreset] = &[
    preset("Streaming Master", "Clean limiting at -1 dB true peak. Learn Input Gain aims for -14 LUFS", &[
        ("max_mode", E("Adaptive II")), ("max_gain", F(3.0)), ("max_ceiling", F(-1.0)), ("max_target", F(-14.0)),
    ]),
    preset("Loud and Open", "Four-band limiting for level without pumping. Learn Input Gain aims for -10 LUFS", &[
        ("max_mode", E("Multiband")), ("max_gain", F(6.0)), ("max_ceiling", F(-1.0)), ("max_target", F(-10.0)),
    ]),
    preset("Club Loud", "Soft clipping into an aggressive limiter. Learn Input Gain aims for -8 LUFS", &[
        ("max_mode", E("Adaptive III")), ("max_style3", E("Balanced")), ("max_gain", F(8.0)), ("max_ceiling", F(-0.5)), ("max_target", F(-8.0)),
        ("max_clip", B(true)), ("max_clipamt", F(50.0)), ("max_clipmode", E("Moderate")), ("max_te", B(true)), ("max_teamt", F(25.0)),
    ]),
    preset("Keep the Drums", "Attacks are brought forward before limiting, so the hits survive", &[
        ("max_mode", E("Spectral")), ("max_style4", E("Transient")), ("max_gain", F(5.0)), ("max_ceiling", F(-1.0)), ("max_target", F(-11.0)),
        ("max_te", B(true)), ("max_teamt", F(45.0)), ("max_char", F(3.5)),
    ]),
    preset("Dynamic Master", "Catches only the highest peaks of acoustic, jazz or classical music", &[
        ("max_mode", E("Adaptive I")), ("max_gain", F(1.0)), ("max_ceiling", F(-1.0)), ("max_char", F(5.0)), ("max_target", F(-18.0)),
    ]),
    preset("Dense and Close", "Lifts the quiet parts first, then limits only a little", &[
        ("max_mode", E("Spectral")), ("max_style4", E("Modern")), ("max_upward", F(4.0)), ("max_gain", F(3.0)), ("max_ceiling", F(-1.0)), ("max_target", F(-12.0)),
    ]),
    preset("Wide Limiting", "Lets each side limit more on its own, to keep a wide mix wide", &[
        ("max_mode", E("Adaptive II")), ("max_gain", F(5.0)), ("max_ceiling", F(-1.0)), ("max_target", F(-11.0)), ("max_indlink", B(false)), ("max_indt", F(60.0)), ("max_inds", F(25.0)),
    ]),
    preset("Mix Bus Safety", "Low latency, no added gain: just stops overs while you mix", &[("max_mode", E("Low Latency")), ("max_ceiling", F(-1.0))]),
];

static BASS_SHAPER: &[FactoryPreset] = &[
    preset("Balanced Low End", "A little punch and steadiness; set Balance with the green zone of the meter", &[
        ("bass_punch", F(1.0)), ("bass_suson", B(true)), ("bass_susthr", F(-24.0)), ("bass_susamt", F(20.0)),
    ]),
    preset("Kick Forward", "Attack emphasis so the kick stands clear of the bass line", &[("bass_cutoff", F(110.0)), ("bass_punch", F(4.0))]),
    preset("Long and Heavy", "Raises the tails of bass notes and kicks for a deep, sustained bottom", &[
        ("bass_cutoff", F(100.0)), ("bass_suson", B(true)), ("bass_susthr", F(-20.0)), ("bass_susamt", F(50.0)), ("bass_peakon", B(true)), ("bass_peakthr", F(-6.0)),
    ]),
    preset("Heard Everywhere", "Dirty sustain adds harmonics that carry the bass on small speakers", &[
        ("bass_cutoff", F(130.0)), ("bass_suson", B(true)), ("bass_susthr", F(-12.0)), ("bass_susamt", F(40.0)), ("bass_suschar", F(40.0)),
    ]),
    preset("Hold the Peaks", "Limits low-end peaks so the Maximizer has more room", &[("bass_cutoff", F(150.0)), ("bass_peakon", B(true)), ("bass_peakthr", F(-9.0)), ("bass_peakchar", F(80.0))]),
    preset("Tame Heavy Bass", "Takes an oversized low end down and softens its hits", &[
        ("bass_cutoff", F(120.0)), ("bass_balance", F(-2.0)), ("bass_punch", F(-1.5)), ("bass_peakon", B(true)), ("bass_peakthr", F(-9.0)),
    ]),
];

static CLARIFIER: &[FactoryPreset] = &[
    preset("Light Clarity", "Small, smooth moves over the whole range", &[("clr_amount_1", F(25.0))]),
    preset("Unmask the Mids", "Works from 400 Hz to 5 kHz, where voices and guitars compete", &[("clr_lo", F(400.0)), ("clr_hi", F(5000.0)), ("clr_amount_1", F(45.0))]),
    preset("Bring Out Air", "Lifts buried detail above 5 kHz with a brighter target", &[("clr_lo", F(5000.0)), ("clr_amount_1", F(40.0)), ("clr_tilt_1", F(1.0))]),
    preset("Dark and Smooth", "Evens out the spectrum toward a warmer balance", &[("clr_amount_1", F(35.0)), ("clr_tilt_1", F(-1.5)), ("clr_attack_1", F(60.0)), ("clr_release_1", F(500.0))]),
    preset("Fast Detail", "Follows the music closely, for busy and percussive mixes", &[("clr_amount_1", F(40.0)), ("clr_attack_1", F(8.0)), ("clr_release_1", F(90.0))]),
    preset("Clear Center", "Mid/Side: clarifies the center strongly and the sides a little", &[
        ("clr_mode", E("Mid/Side")), ("clr_link", B(false)), ("clr_amount_1", F(45.0)), ("clr_amount_2", F(15.0)),
    ]),
];

static LOW_CONTRAST: &[FactoryPreset] = &[
    preset("Tighten", "A cleaner, better separated low end", &[("lef_contrast_1", F(30.0))]),
    preset("Punchy Club Lows", "Strong contrast that clears space around every kick", &[("lef_hi", F(200.0)), ("lef_contrast_1", F(60.0)), ("lef_gain_1", F(1.0))]),
    preset("Smooth Definition", "Slower contrast for sustained bass, strings and pads", &[("lef_mode_1", E("Smooth")), ("lef_contrast_1", F(35.0))]),
    preset("Clean Low Mids", "Works from 120 to 300 Hz, against mud and boxiness", &[("lef_lo", F(120.0)), ("lef_contrast_1", F(50.0))]),
    preset("Blend the Lows", "Negative contrast: melts kick and bass into one body", &[("lef_mode_1", E("Smooth")), ("lef_contrast_1", F(-35.0))]),
    preset("Clean Side Lows", "Mid/Side: light on the center, firm on the sides", &[
        ("lef_mode", E("Mid/Side")), ("lef_link", B(false)), ("lef_contrast_1", F(20.0)), ("lef_contrast_2", F(70.0)),
    ]),
];

static MIX_REBALANCE: &[FactoryPreset] = &[
    preset("Vocal Up", "The lead vocal 1.5 dB louder", &[("reb_gain", F(1.5))]),
    preset("Vocal Back", "Sets a loud vocal 1.5 dB back into the mix", &[("reb_gain", F(-1.5))]),
    preset("Drums Up", "Drums 1.5 dB louder, for more drive", &[("reb_focus", E("Drums")), ("reb_gain", F(1.5))]),
    preset("Drums Back", "Drums 2 dB down, when they take over the mix", &[("reb_focus", E("Drums")), ("reb_gain", F(-2.0))]),
    preset("Bass Up", "The bass 1.5 dB louder without raising the kick", &[("reb_focus", E("Bass")), ("reb_gain", F(1.5))]),
    preset("Bass Back", "The bass 2 dB down without thinning the kick", &[("reb_focus", E("Bass")), ("reb_gain", F(-2.0))]),
    preset("Toward Instrumental", "Vocal as far down as it goes: some of it will still be heard", &[("reb_gain", F(-12.0))]),
];

static MATCH_EQ: &[FactoryPreset] = &[
    preset("Broad Match", "The overall tone only. Capture a Reference and Apply To first", &[("mtc_amount_1", F(45.0)), ("mtc_smooth_1", F(60.0))]),
    preset("Close Match", "Follows the reference in more detail, for songs from one session", &[("mtc_amount_1", F(75.0)), ("mtc_smooth_1", F(25.0))]),
    preset("Mids Only", "Matches 150 Hz to 6 kHz and leaves your low end and air alone", &[("mtc_amount_1", F(50.0)), ("mtc_smooth_1", F(50.0)), ("mtc_lowcut_1", F(150.0)), ("mtc_highcut_1", F(6000.0))]),
    preset("Low End Only", "Matches just the weight below 250 Hz", &[("mtc_amount_1", F(50.0)), ("mtc_smooth_1", F(50.0)), ("mtc_highcut_1", F(250.0))]),
    preset("Brightness Only", "Matches just the range above 3 kHz", &[("mtc_amount_1", F(50.0)), ("mtc_smooth_1", F(60.0)), ("mtc_lowcut_1", F(3000.0))]),
    preset("Center and Sides", "Mid/Side: matches the center and, more lightly, the sides. Capture in this mode", &[
        ("mtc_mode", E("Mid/Side")), ("mtc_link", B(false)), ("mtc_amount_1", F(50.0)), ("mtc_smooth_1", F(55.0)), ("mtc_amount_2", F(35.0)), ("mtc_smooth_2", F(70.0)),
    ]),
];

static RESONANCE_TAMER: &[FactoryPreset] = &[
    preset("Gentle Smoothing", "Light control above 150 Hz that suits most mixes", &[("spc_lo", F(150.0)), ("spc_intensity_1", E("Low")), ("spc_amount_1", F(40.0))]),
    preset("De-Harsh", "Firm reduction from 2 to 9 kHz for piercing guitars, synths and cymbals", &[
        ("spc_lo", F(2000.0)), ("spc_hi", F(9000.0)), ("spc_amount_1", F(65.0)), ("spc_attack_1", F(5.0)), ("spc_release_1", F(80.0)),
    ]),
    preset("De-Ess", "Fast, narrow work from 5 to 12 kHz", &[
        ("spc_lo", F(5000.0)), ("spc_hi", F(12000.0)), ("spc_intensity_1", E("High")), ("spc_amount_1", F(60.0)), ("spc_attack_1", F(1.5)), ("spc_release_1", F(40.0)),
    ]),
    preset("Room Ring", "Slow control from 100 to 800 Hz for boxy rooms and ringing notes", &[
        ("spc_lo", F(100.0)), ("spc_hi", F(800.0)), ("spc_amount_1", F(60.0)), ("spc_attack_1", F(30.0)), ("spc_release_1", F(300.0)),
    ]),
    preset("Keep It Bright", "Tames the mids and mostly leaves the highs", &[("spc_lo", F(300.0)), ("spc_amount_1", F(55.0)), ("spc_tone_1", F(50.0))]),
    preset("Smooth Sides", "Mid/Side: works on the sides and barely on the center", &[
        ("spc_mode", E("Mid/Side")), ("spc_link", B(false)), ("spc_lo", F(1000.0)), ("spc_intensity_1", E("Low")), ("spc_amount_1", F(20.0)), ("spc_amount_2", F(60.0)),
    ]),
];

static TONAL_BALANCER: &[FactoryPreset] = &[
    preset("All-Purpose Start", "A modest pull toward a balanced target: choose your genre as the Target", &[("stb_amount_1", F(40.0)), ("stb_smooth_1", F(60.0))]),
    preset("Only Cut", "Trims what sticks out and never boosts", &[("stb_mode_1", E("Cut")), ("stb_amount_1", F(45.0))]),
    preset("Steady Low End", "Balances the lows and leaves mids and highs as they are", &[("stb_amount_1", F(55.0)), ("stb_mid_1", F(0.0)), ("stb_high_1", F(0.0))]),
    preset("Steady Top End", "Balances the highs and catches bright transients", &[("stb_amount_1", F(50.0)), ("stb_low_1", F(0.0)), ("stb_mid_1", F(25.0)), ("stb_tame_1", B(true))]),
    preset("Slow and Broad", "A few wide corrections that move with the song, not the beat", &[("stb_amount_1", F(45.0)), ("stb_speed_1", F(15.0)), ("stb_smooth_1", F(85.0)), ("stb_sens_1", F(40.0))]),
    preset("Fix a Rough Demo", "Quick, detailed and strong, for recordings far from balanced", &[
        ("stb_amount_1", F(60.0)), ("stb_speed_1", F(55.0)), ("stb_smooth_1", F(45.0)), ("stb_sens_1", F(65.0)), ("stb_tame_1", B(true)),
    ]),
    preset("Album Consistency", "Slow pull toward the Navigator's own target: set one there from a reference song first", &[
        ("stb_target", E("Navigator")), ("stb_amount_1", F(45.0)), ("stb_speed_1", F(25.0)), ("stb_smooth_1", F(65.0)),
    ]),
];

static SOURCE_EQ: &[FactoryPreset] = &[
    preset("Four-Source Start", "Flat nodes at useful places on every source, ready to adjust", &[
        ("stm_on_2_1", B(true)), ("stm_freq_2_1", F(300.0)), ("stm_on_3_1", B(true)), ("stm_freq_3_1", F(3000.0)),
        ("stm_on_1_2", B(true)), ("stm_shape_1_2", E("Low Shelf")), ("stm_freq_1_2", F(90.0)), ("stm_on_2_2", B(true)), ("stm_freq_2_2", F(700.0)),
        ("stm_on_1_3", B(true)), ("stm_freq_1_3", F(70.0)), ("stm_on_3_3", B(true)), ("stm_freq_3_3", F(4500.0)),
        ("stm_on_2_4", B(true)), ("stm_freq_2_4", F(400.0)), ("stm_on_4_4", B(true)), ("stm_shape_4_4", E("High Shelf")), ("stm_freq_4_4", F(8000.0)),
    ]),
    preset("Vocal Presence", "Clears and lifts the voice, and makes room for it in the instruments", &[
        ("stm_on_2_1", B(true)), ("stm_freq_2_1", F(280.0)), ("stm_gain_2_1", F(-1.5)), ("stm_on_3_1", B(true)), ("stm_freq_3_1", F(3200.0)), ("stm_gain_3_1", F(2.0)),
        ("stm_on_3_4", B(true)), ("stm_freq_3_4", F(3000.0)), ("stm_gain_3_4", F(-1.0)),
    ]),
    preset("Soften the Vocal", "Takes the edge off a bright voice without dulling the mix", &[
        ("stm_on_3_1", B(true)), ("stm_freq_3_1", F(3500.0)), ("stm_gain_3_1", F(-1.5)), ("stm_on_4_1", B(true)), ("stm_shape_4_1", E("High Shelf")), ("stm_freq_4_1", F(7000.0)), ("stm_gain_4_1", F(-2.0)),
    ]),
    preset("Kick and Snare", "More weight and crack in the drums alone", &[
        ("stm_on_1_3", B(true)), ("stm_freq_1_3", F(65.0)), ("stm_gain_1_3", F(2.0)), ("stm_q_1_3", F(1.0)), ("stm_on_2_3", B(true)), ("stm_freq_2_3", F(400.0)), ("stm_gain_2_3", F(-1.5)),
        ("stm_on_3_3", B(true)), ("stm_freq_3_3", F(4500.0)), ("stm_gain_3_3", F(2.0)),
    ]),
    preset("Tame the Cymbals", "Lowers the top of the drums and leaves the vocal's air", &[("stm_on_4_3", B(true)), ("stm_shape_4_3", E("High Shelf")), ("stm_freq_4_3", F(7000.0)), ("stm_gain_4_3", F(-3.0))]),
    preset("Defined Bass", "Growl and note definition for the bass, a little less boom", &[
        ("stm_on_1_2", B(true)), ("stm_freq_1_2", F(120.0)), ("stm_gain_1_2", F(-1.0)), ("stm_on_2_2", B(true)), ("stm_freq_2_2", F(700.0)), ("stm_gain_2_2", F(3.0)),
    ]),
];

static PEAK_RESTORE: &[FactoryPreset] = &[
    preset("Restore a Loud Master", "For sources limited near 0 dB; room is left for the peaks. Use Learn Threshold to fine-tune", &[("unl_thr", F(-1.0)), ("unl_input", F(-3.0))]),
    preset("Light Recovery", "Half of what was lost, for lightly limited mixes", &[("unl_thr", F(-1.0)), ("unl_amount", F(50.0)), ("unl_input", F(-2.0))]),
    preset("Limited at -3 dB", "For mixes that arrive with a limiter set lower", &[("unl_thr", F(-3.0))]),
    preset("Limited at -6 dB", "For mixes turned down after limiting", &[("unl_thr", F(-6.0))]),
    preset("Extra Snap", "Exaggerates the restored attacks", &[("unl_thr", F(-1.5)), ("unl_amount", F(160.0)), ("unl_input", F(-4.0))]),
];

static RETRO_COMPRESSOR: &[FactoryPreset] = &[
    preset("Classic Glue", "2:1 with a slow attack: aim for 1-3 dB of reduction", &[
        ("vcm_thr_1", F(-16.0)), ("vcm_ratio_1", F(2.0)), ("vcm_attack_1", F(30.0)), ("vcm_release_1", F(250.0)), ("vcm_autogain_1", B(true)), ("vcm_hpon", B(true)), ("vcm_hpfreq", F(80.0)),
    ]),
    preset("Punchy Bus", "Sharp character that lets the attack through and recovers in time", &[
        ("vcm_char_1", E("Sharp")), ("vcm_thr_1", F(-18.0)), ("vcm_ratio_1", F(4.0)), ("vcm_attack_1", F(30.0)), ("vcm_release_1", F(120.0)), ("vcm_autogain_1", B(true)), ("vcm_hpon", B(true)), ("vcm_hpfreq", F(110.0)),
    ]),
    preset("Slow Leveler", "Smooth, unhurried control of verse-to-chorus level", &[
        ("vcm_char_1", E("Smooth")), ("vcm_thr_1", F(-20.0)), ("vcm_ratio_1", F(1.5)), ("vcm_attack_1", F(80.0)), ("vcm_release_1", F(1200.0)), ("vcm_autogain_1", B(true)),
    ]),
    preset("React to Harshness", "The detector hears more upper mids, so harsh moments are held back", &[
        ("vcm_thr_1", F(-16.0)), ("vcm_ratio_1", F(2.5)), ("vcm_attack_1", F(5.0)), ("vcm_release_1", F(120.0)), ("vcm_autogain_1", B(true)),
        ("vcm_hpon", B(true)), ("vcm_hpfreq", F(200.0)), ("vcm_bellon", B(true)), ("vcm_bellfreq", F(3500.0)), ("vcm_bellgain", F(9.0)),
    ]),
    preset("Pumping Room", "Fast, heavy and audible: an effect more than a tool", &[
        ("vcm_char_1", E("Sharp")), ("vcm_thr_1", F(-22.0)), ("vcm_ratio_1", F(6.0)), ("vcm_attack_1", F(10.0)), ("vcm_release_1", F(90.0)), ("vcm_autogain_1", B(true)),
    ]),
    preset("Glue the Center", "Mid/Side: holds the center together and leaves the sides free", &[
        ("vcm_mode", E("Mid/Side")), ("vcm_link", B(false)), ("vcm_thr_1", F(-18.0)), ("vcm_ratio_1", F(2.0)), ("vcm_attack_1", F(25.0)), ("vcm_release_1", F(200.0)), ("vcm_autogain_1", B(true)),
    ]),
];

static RETRO_EQ: &[FactoryPreset] = &[
    preset("Smile", "Gentle low and high boosts, the classic first move", &[("veq_lowf_1", E("60 Hz")), ("veq_lowboost_1", F(2.0)), ("veq_hbf_1", E("12 kHz")), ("veq_hb_1", F(2.0)), ("veq_hbw_1", F(7.0))]),
    preset("Boost and Cut", "Low boost and attenuation together: deep weight with a clean dip above it", &[("veq_lowf_1", E("60 Hz")), ("veq_lowboost_1", F(4.0)), ("veq_lowcut_1", F(3.0))]),
    preset("Silky Top", "A wide 16 kHz lift", &[("veq_hbf_1", E("16 kHz")), ("veq_hb_1", F(3.5)), ("veq_hbw_1", F(8.0))]),
    preset("Dark and Round", "Rolls off the top and fills the lows", &[("veq_lowf_1", E("100 Hz")), ("veq_lowboost_1", F(1.5)), ("veq_hcf_1", E("10 kHz")), ("veq_hc_1", F(2.5))]),
    preset("Forward Mids", "Low-mid body, a dip at 700 Hz and presence at 3 kHz", &[
        ("veq_lmf_1", E("200 Hz")), ("veq_lm_1", F(1.5)), ("veq_mf_1", E("700 Hz")), ("veq_mcut_1", F(2.0)), ("veq_hmf_1", E("3 kHz")), ("veq_hm_1", F(2.0)),
    ]),
    preset("Wide Shine", "Mid/Side: weight in the center, high boost on the sides", &[
        ("veq_mode", E("Mid/Side")), ("veq_link", B(false)), ("veq_lowf_1", E("60 Hz")), ("veq_lowboost_1", F(2.0)), ("veq_hbf_2", E("12 kHz")), ("veq_hb_2", F(3.0)), ("veq_hbw_2", F(7.0)),
    ]),
];

static RETRO_LIMITER: &[FactoryPreset] = &[
    preset("Analog Finish", "Thick, moderate limiting: lower the threshold for more", &[("vlm_mode", E("Analog")), ("vlm_thr", F(-3.0)), ("vlm_ceiling", F(-1.0))]),
    preset("Tube Finish", "Slow, full-sounding limiting for warm masters", &[("vlm_mode", E("Tube")), ("vlm_thr", F(-3.0)), ("vlm_ceiling", F(-1.0)), ("vlm_char", F(6.5))]),
    preset("Ready to Deliver", "Tube color with a precise true-peak ceiling, as the last module", &[("vlm_mode", E("Modern")), ("vlm_thr", F(-4.0)), ("vlm_ceiling", F(-1.0)), ("vlm_tp", B(true))]),
    preset("Fast and Forward", "Quick recovery for energy and density", &[("vlm_mode", E("Analog")), ("vlm_thr", F(-6.0)), ("vlm_ceiling", F(-1.5)), ("vlm_char", F(2.0))]),
    preset("Color Before the Maximizer", "A light touch with headroom left over: tone here, loudness later", &[("vlm_mode", E("Tube")), ("vlm_thr", F(-1.5)), ("vlm_ceiling", F(-3.0)), ("vlm_char", F(5.0))]),
];

static RETRO_TAPE: &[FactoryPreset] = &[
    preset("Mastering Deck", "15 ips at a moderate level: slight rounding and warmth", &[("vtp_drive", F(1.0)), ("vtp_harm", F(25.0))]),
    preset("Clean 30 ips", "Fast tape: open highs and tight lows", &[("vtp_speed", E("30 ips")), ("vtp_drive", F(0.0)), ("vtp_harm", F(15.0)), ("vtp_lowemph", F(2.0))]),
    preset("Fat 7.5 ips", "Slow tape: a big low bump and a soft top", &[("vtp_speed", E("7.5 ips")), ("vtp_drive", F(2.0)), ("vtp_harm", F(35.0)), ("vtp_lowemph", F(4.0))]),
    preset("Hot Level", "Driven hard, for dense, squeezed peaks", &[("vtp_drive", F(7.0)), ("vtp_harm", F(45.0)), ("vtp_bias", F(15.0))]),
    preset("Smooth the Highs", "The hot top end saturates first, easing brittle cymbals and synths", &[("vtp_drive", F(3.0)), ("vtp_bias", F(-40.0)), ("vtp_highemph", F(3.0))]),
    preset("Bright Tape", "Extra high emphasis keeps the sparkle under the warmth", &[("vtp_speed", E("30 ips")), ("vtp_drive", F(3.0)), ("vtp_harm", F(25.0)), ("vtp_highemph", F(5.5))]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::common::prefix;
    use crate::factory::NOT_IN_PRESETS;

    #[test]
    fn values_are_valid_and_stay_in_their_module() {
        let params = crate::params::ExosphereParams::default();
        for kind in ModuleKind::ALL {
            let set = presets(kind);
            assert!(set.len() >= 5, "{}", kind.name());
            craft_gui::presets::validate_factory(&params, set).unwrap();
            let pre = format!("{}_", prefix(kind));
            for f in set {
                assert!(!f.description.is_empty() && set.iter().filter(|o| o.name == f.name).count() == 1, "{}", f.name);
                for id in to_file(kind, f).params.keys() {
                    assert!(id.starts_with(&pre) && !NOT_IN_PRESETS.contains(&id.as_str()), "{} / {}: {id}", kind.name(), f.name);
                }
            }
        }
    }

    /// Settings for the second channel need a split mode the module offers, with the link off
    /// (a linked channel B is overwritten by A).
    #[test]
    fn split_channel_presets_are_unlinked() {
        let params = crate::params::ExosphereParams::default();
        for kind in ModuleKind::ALL {
            for f in presets(kind) {
                let mode = f.values.iter().find_map(|(id, v)| match v {
                    E(name) if id.ends_with("_mode") && params.lanes(kind).is_some() => Some(*name),
                    _ => None,
                });
                let unlinked = f.values.iter().any(|(id, v)| id.ends_with("_link") && matches!(v, B(false)));
                assert_eq!(mode.is_some(), unlinked && params.lanes(kind).is_some(), "{} / {}", kind.name(), f.name);
                if let Some(mode) = mode {
                    assert!(kind.modes().iter().any(|m| m.name() == mode), "{} / {}: {mode}", kind.name(), f.name);
                } else if params.lanes(kind).is_some() {
                    assert!(!f.values.iter().any(|(id, _)| id.ends_with("_2")), "{} / {}", kind.name(), f.name);
                }
            }
        }
    }
}
