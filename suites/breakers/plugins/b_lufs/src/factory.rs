//! Factory presets for B-LUFS. Parameters that aren't listed load at their defaults (EBU method,
//! BS.1770 weighting, Target -24, Short Term Max -18 and Min -31, True Peak Max -2, which meets
//! both the EBU and ATSC recommendations for most programs).
//!
//! The targets and limits come from the published delivery recommendations each preset is named
//! after.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "B-LUFS");

/// Measurement controls and the automation warning, which presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["measure", "follow", "warning"];

pub static FACTORY: &[FactoryPreset] = &[
    FactoryPreset { folder: "Utility", name: "Default", description: "Target -24 with a 1 LU margin: meets both EBU and ATSC recommendations for most programs", values: &[] },
    // Broadcast
    FactoryPreset { folder: "Broadcast", name: "EBU R128 18 LU", description: "EBU R 128: -23 LUFS, -1 dBTP, Momentary on the 18 LU scale", values: &[
        ("method", E("EBU")), ("target", F(-23.0)), ("st_max", F(-18.0)), ("st_min", F(-31.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LUFS 18 dB"))] },
    FactoryPreset { folder: "Broadcast", name: "EBU R128 9 LU", description: "EBU R 128 with the Momentary bar on the finer 9 LU scale", values: &[
        ("method", E("EBU")), ("target", F(-23.0)), ("st_max", F(-18.0)), ("st_min", F(-31.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LUFS 9 dB"))] },
    FactoryPreset { folder: "Broadcast", name: "EBU R128 Relative", description: "EBU R 128 with the Momentary bar in LU relative to the target (0 LU = -23 LUFS)", values: &[
        ("method", E("EBU")), ("target", F(-23.0)), ("st_max", F(-18.0)), ("st_min", F(-31.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LU 18 dB"))] },
    FactoryPreset { folder: "Broadcast", name: "ATSC A/85", description: "ATSC A/85: -24 LKFS (gated program loudness), -2 dBTP", values: &[
        ("method", E("EBU")), ("target", F(-24.0)), ("st_max", F(-19.0)), ("st_min", F(-32.0)), ("tp_max", F(-2.0)), ("mom_scale", E("LKFS"))] },
    FactoryPreset { folder: "Broadcast", name: "ATSC A/85 Dialog", description: "ATSC A/85 anchored on dialog: -24 LKFS measured only while dialog is detected", values: &[
        ("method", E("DIAL")), ("short_time", E("10 sec")), ("target", F(-24.0)), ("st_max", F(-19.0)), ("st_min", F(-32.0)), ("tp_max", F(-2.0)), ("mom_scale", E("LKFS"))] },
    FactoryPreset { folder: "Broadcast", name: "ARIB TR-B32", description: "Japanese broadcast: -24 LKFS, -1 dBTP", values: &[
        ("method", E("EBU")), ("target", F(-24.0)), ("st_max", F(-19.0)), ("st_min", F(-32.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LKFS"))] },
    FactoryPreset { folder: "Broadcast", name: "OP-59", description: "Australian free-to-air television: -24 LKFS, -2 dBTP", values: &[
        ("method", E("EBU")), ("target", F(-24.0)), ("st_max", F(-19.0)), ("st_min", F(-32.0)), ("tp_max", F(-2.0)), ("mom_scale", E("LKFS"))] },
    FactoryPreset { folder: "Broadcast", name: "Commercial Spot", description: "A short spot held tightly to -23 LUFS: Short Term Max 3 LU above the target", values: &[
        ("method", E("EBU")), ("target", F(-23.0)), ("st_max", F(-20.0)), ("st_min", F(-29.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LU 9 dB"))] },
    // Streaming and music
    FactoryPreset { folder: "Streaming", name: "Music Streaming -14", description: "Music for streaming services that normalize to -14 LUFS, -1 dBTP", values: &[
        ("method", E("EBU")), ("target", F(-14.0)), ("st_max", F(-11.0)), ("st_min", F(-91.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LU 9 dB"))] },
    FactoryPreset { folder: "Streaming", name: "Podcast -16", description: "Podcasts and spoken shows: -16 LUFS, -1 dBTP", values: &[
        ("method", E("EBU")), ("target", F(-16.0)), ("st_max", F(-12.0)), ("st_min", F(-26.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LU 9 dB"))] },
    FactoryPreset { folder: "Streaming", name: "Drama Dialog -27", description: "Streaming drama measured on its dialog: -27 LUFS dialog-gated, -2 dBTP", values: &[
        ("method", E("DIAL")), ("short_time", E("10 sec")), ("target", F(-27.0)), ("st_max", F(-20.0)), ("st_min", F(-37.0)), ("tp_max", F(-2.0)), ("mom_scale", E("LU 18 dB"))] },
    FactoryPreset { folder: "Streaming", name: "Spoken Word -18", description: "Narration and audiobooks: -18 LUFS, -3 dBTP", values: &[
        ("method", E("LM1")), ("short_time", E("3 sec")), ("target", F(-18.0)), ("st_max", F(-14.0)), ("st_min", F(-24.0)), ("tp_max", F(-3.0)), ("mom_scale", E("LU 9 dB"))] },
    // Cinema
    FactoryPreset { folder: "Cinema", name: "Trailer Leq(M) 85", description: "Cinema trailers: M-weighted Leq at 85 dB over the whole trailer", values: &[
        ("method", E("LM1")), ("weighting", E("Leq(M)")), ("short_time", E("30 sec")), ("target", F(-24.0)), ("st_max", F(-11.0)), ("st_min", F(-91.0)), ("tp_max", F(-1.0))] },
    FactoryPreset { folder: "Cinema", name: "Commercial Leq(M) 82", description: "Cinema commercials: M-weighted Leq at 82 dB", values: &[
        ("method", E("LM1")), ("weighting", E("Leq(M)")), ("short_time", E("30 sec")), ("target", F(-27.0)), ("st_max", F(-11.0)), ("st_min", F(-91.0)), ("tp_max", F(-1.0))] },
    // Games
    FactoryPreset { folder: "Games", name: "Console Game -24", description: "Games played on a television: -24 LUFS, -1 dBTP", values: &[
        ("method", E("EBU")), ("target", F(-24.0)), ("st_max", F(-18.0)), ("st_min", F(-34.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LU 18 dB"))] },
    FactoryPreset { folder: "Games", name: "Handheld Game -18", description: "Handheld and mobile games: -18 LUFS, filtered like a small speaker (HPF 150 Hz, LPF 15 kHz)", values: &[
        ("method", E("EBU")), ("target", F(-18.0)), ("st_max", F(-13.0)), ("st_min", F(-28.0)), ("tp_max", F(-1.0)), ("mom_scale", E("LU 18 dB")),
        ("hpf_on", B(true)), ("hpf_freq", F(150.0)), ("lpf_on", B(true)), ("lpf_freq", F(15_000.0))] },
    // Measurement
    FactoryPreset { folder: "Measurement", name: "Leq(A)", description: "A-weighted equivalent level over the whole program, no limits", values: &[
        ("method", E("LM1")), ("weighting", E("Leq(A)")), ("short_time", E("1 sec")), ("target", F(-34.0)), ("st_max", F(-11.0)), ("st_min", F(-91.0)), ("tp_max", F(0.0))] },
    FactoryPreset { folder: "Measurement", name: "Leq(C)", description: "C-weighted equivalent level over the whole program, no limits", values: &[
        ("method", E("LM1")), ("weighting", E("Leq(C)")), ("short_time", E("1 sec")), ("target", F(-34.0)), ("st_max", F(-11.0)), ("st_min", F(-91.0)), ("tp_max", F(0.0))] },
    FactoryPreset { folder: "Measurement", name: "Unweighted RMS", description: "Plain RMS level (a full-scale sine reads 0 dBFS), no limits", values: &[
        ("method", E("LM1")), ("weighting", E("None")), ("short_time", E("1 sec")), ("target", F(-34.0)), ("st_max", F(-11.0)), ("st_min", F(-91.0)), ("tp_max", F(0.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::BLUFSParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
