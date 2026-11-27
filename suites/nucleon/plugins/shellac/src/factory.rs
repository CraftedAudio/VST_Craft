//! Factory presets for Shellac. Parameters that aren't listed load at their defaults (1970,
//! 33 RPM, 30 % dust, everything else off or at zero).

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&nucleon_kit::SUITE, "Shellac");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "spindown"];

pub static FACTORY: &[FactoryPreset] = &[
    // Starting points
    FactoryPreset { folder: "Starting Points", name: "Fresh Pressing", description: "A clean modern record: the 2000 player, a few specks of dust", values: &[
        ("decade", E("2000")), ("dust", F(10.0))] },
    FactoryPreset { folder: "Starting Points", name: "Home Stereo", description: "A well-kept 1970s album on a good home system, with a little life in the quiet parts", values: &[
        ("decade", E("1970")), ("dust", F(25.0)), ("wear", F(10.0)), ("mechanical", F(-24.0)), ("electrical", F(-30.0))] },
    FactoryPreset { folder: "Starting Points", name: "Quiet Room Tone", description: "No crackle, just rumble and hum so intros and fades never sound digitally silent", values: &[
        ("decade", E("2000")), ("dust", F(0.0)), ("mechanical", F(-14.0)), ("electrical", F(-22.0))] },
    // Character
    FactoryPreset { folder: "Character", name: "Dusty Crate", description: "A record that's been in a box in the basement: plenty of dust, some wear, a scratch or two", values: &[
        ("decade", E("1970")), ("dust", F(65.0)), ("scratch", F(20.0)), ("wear", F(30.0)), ("mechanical", F(-20.0)), ("electrical", F(-28.0))] },
    FactoryPreset { folder: "Character", name: "Thrift Store Find", description: "Played to death: heavy wear, loud crackle, several scratches and a slight warp", values: &[
        ("decade", E("1960")), ("dust", F(85.0)), ("dust_gain", F(3.0)), ("scratch", F(50.0)), ("scratch_gain", F(2.0)), ("wear", F(60.0)), ("warp", F(15.0)), ("mechanical", F(-16.0))] },
    FactoryPreset { folder: "Character", name: "Worn Groove", description: "Wear alone: drive the input for more groove distortion and a duller top", values: &[
        ("decade", E("1970")), ("dust", F(15.0)), ("wear", F(75.0)), ("input", F(4.0)), ("output", F(-3.0))] },
    FactoryPreset { folder: "Character", name: "Shellac 78", description: "A pre-war 78 on a gramophone: thin and muffled, summed to mono, fast crackle, worn", values: &[
        ("decade", E("1930")), ("mono", B(true)), ("rpm", E("78")), ("dust", F(80.0)), ("dust_gain", F(2.0)), ("scratch", F(35.0)), ("wear", F(45.0)), ("mechanical", F(-12.0)), ("electrical", F(-26.0))] },
    FactoryPreset { folder: "Character", name: "Jukebox 45", description: "A fifties single at 45 in mono: forward mids, steady crackle", values: &[
        ("decade", E("1950")), ("mono", B(true)), ("rpm", E("45")), ("dust", F(55.0)), ("scratch", F(15.0)), ("wear", F(25.0)), ("mechanical", F(-22.0))] },
    FactoryPreset { folder: "Character", name: "Sixties Stereo", description: "Early stereo, band limited, a light layer of dust", values: &[
        ("decade", E("1960")), ("dust", F(40.0)), ("wear", F(20.0)), ("electrical", F(-30.0))] },
    // Sampling
    FactoryPreset { folder: "Sampling", name: "Crate Digger Sampler", description: "The record through a vintage 12-bit sampler: gritty top, crackle and all", values: &[
        ("decade", E("1970")), ("lofi", B(true)), ("dust", F(45.0)), ("wear", F(20.0))] },
    FactoryPreset { folder: "Sampling", name: "Boom Bap Chop", description: "Eighties player into the sampler with extra dust for a dusty drum break", values: &[
        ("decade", E("1980")), ("lofi", B(true)), ("dust", F(60.0)), ("dust_gain", F(2.0)), ("scratch", F(10.0)), ("wear", F(15.0)), ("mono", B(true))] },
    FactoryPreset { folder: "Sampling", name: "Lo-Fi Study Beats", description: "Warm, slightly wobbly and crackly: a gentle bowl warp under the sampler", values: &[
        ("decade", E("1970")), ("lofi", B(true)), ("dust", F(50.0)), ("warp", F(18.0)), ("warp_model", E("Bowl")), ("wear", F(25.0)), ("mechanical", F(-22.0))] },
    // Warp
    FactoryPreset { folder: "Warp", name: "Summer in the Car", description: "Left in the sun: a slow wobble once a rotation", values: &[
        ("decade", E("1970")), ("dust", F(30.0)), ("warp", F(35.0)), ("warp_model", E("Bowl"))] },
    FactoryPreset { folder: "Warp", name: "Potato Chip", description: "A saddle warp: two dips in every rotation", values: &[
        ("decade", E("1970")), ("dust", F(30.0)), ("warp", F(40.0)), ("warp_model", E("Saddle"))] },
    FactoryPreset { folder: "Warp", name: "Bent Edge", description: "One corner bent up: a quick pitch swoop once a rotation", values: &[
        ("decade", E("1960")), ("dust", F(35.0)), ("warp", F(55.0)), ("warp_model", E("Edge"))] },
    FactoryPreset { folder: "Warp", name: "Seasick", description: "Over the top on purpose: a deep ripple warp at 45 RPM", values: &[
        ("decade", E("1970")), ("rpm", E("45")), ("dust", F(30.0)), ("warp", F(90.0)), ("warp_model", E("Ripple"))] },
    FactoryPreset { folder: "Warp", name: "Dimpled", description: "A small dent the needle hits once a rotation", values: &[
        ("decade", E("1980")), ("dust", F(20.0)), ("warp", F(70.0)), ("warp_model", E("Dimple"))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::ShellacParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
