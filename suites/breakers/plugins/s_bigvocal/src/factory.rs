//! Factory presets for S-BigVocal. Parameters that aren't listed load at their defaults: filters
//! Off, de-esser and saturation Off, Compress and EQ at 0, Focus Off (amount 50), Mix 100 %,
//! Output 0 dB.
//!
//! Presets never store the Input level: it belongs to the track, set once with the sensitivity
//! light, and stays put while you try presets.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&breakers_kit::SUITE, "S-BigVocal");

/// Track-level and monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass", "input", "meter"];

pub static FACTORY: &[FactoryPreset] = &[
    // Starting points
    FactoryPreset { folder: "Starting Points", name: "Bitchin Vocal", description: "The house sound: a tight low end, the mud dipped out, smooth compression, presence and air, Focus 1 and a little tube warmth", values: &[
        ("lo_cut", F(90.0)), ("mid_dip", F(450.0)), ("deesser", F(35.0)), ("compress", F(45.0)), ("lows", F(1.5)), ("presence", F(3.0)), ("air", F(4.0)),
        ("focus", E("Focus 1")), ("tube", F(25.0)), ("sat_lo_cut", F(150.0)), ("sat_hi_cut", F(6000.0))] },
    FactoryPreset { folder: "Starting Points", name: "Flat", description: "Everything off or at zero: only very loud vocals get a touch of leveling", values: &[] },
    FactoryPreset { folder: "Starting Points", name: "Clean Up Only", description: "LoCut, MidDip and de-esser: removes problems and adds nothing", values: &[
        ("lo_cut", F(80.0)), ("mid_dip", F(400.0)), ("deesser", F(30.0))] },
    // Rock
    FactoryPreset { folder: "Rock", name: "Grunge Lead", description: "Hard compression, Focus 2 for bite and solid-state grit with the fizz and mud filtered off", values: &[
        ("lo_cut", F(110.0)), ("mid_dip", F(600.0)), ("deesser", F(30.0)), ("compress", F(70.0)), ("presence", F(4.0)), ("air", F(2.0)),
        ("focus", E("Focus 2")), ("solid_state", F(45.0)), ("sat_lo_cut", F(250.0)), ("sat_hi_cut", F(5000.0))] },
    FactoryPreset { folder: "Rock", name: "Shouted Chorus", description: "Very aggressive compression holds a shouted vocal in place; a strong Focus 2 keeps the words in front", values: &[
        ("lo_cut", F(120.0)), ("hi_cut", F(14000.0)), ("deesser", F(40.0)), ("compress", F(85.0)), ("presence", F(5.0)), ("air", F(1.0)),
        ("focus", E("Focus 2")), ("focus_amount", F(70.0)), ("solid_state", F(60.0)), ("sat_lo_cut", F(300.0)), ("sat_hi_cut", F(4500.0)), ("output", F(-2.0))] },
    FactoryPreset { folder: "Rock", name: "Garage Rasp", description: "A heavily driven tube blended under the vocal, filtered to a midrange snarl", values: &[
        ("lo_cut", F(100.0)), ("compress", F(60.0)), ("presence", F(2.0)), ("tube", F(70.0)), ("sat_lo_cut", F(300.0)), ("sat_hi_cut", F(3500.0)), ("output", F(-2.0))] },
    FactoryPreset { folder: "Rock", name: "Punk Snarl", description: "Upper mids pushed, Focus 2, hard compression and both saturators, low end trimmed hard", values: &[
        ("lo_cut", F(160.0)), ("mid_dip", F(380.0)), ("deesser", F(25.0)), ("compress", F(75.0)), ("lows", F(-2.0)), ("presence", F(5.0)),
        ("focus", E("Focus 2")), ("tube", F(30.0)), ("solid_state", F(35.0)), ("sat_lo_cut", F(400.0)), ("sat_hi_cut", F(6000.0)), ("output", F(-2.0))] },
    // Pop
    FactoryPreset { folder: "Pop", name: "Radio Pop Lead", description: "Bright, even and forward: firm compression, lots of air and a gentle Focus 1", values: &[
        ("lo_cut", F(100.0)), ("deesser", F(45.0)), ("compress", F(55.0)), ("presence", F(2.5)), ("air", F(6.0)),
        ("focus", E("Focus 1")), ("focus_amount", F(40.0)), ("tube", F(15.0)), ("sat_lo_cut", F(200.0)), ("sat_hi_cut", F(8000.0))] },
    FactoryPreset { folder: "Pop", name: "Breathy Verse", description: "Light leveling, air and body for a close, breathy vocal; the de-esser keeps the air smooth", values: &[
        ("lo_cut", F(70.0)), ("deesser", F(50.0)), ("compress", F(30.0)), ("lows", F(2.0)), ("air", F(7.0))] },
    FactoryPreset { folder: "Pop", name: "Glossy Chorus", description: "Dense compression, presence and air, both Focus and tube adding sheen", values: &[
        ("lo_cut", F(110.0)), ("mid_dip", F(500.0)), ("deesser", F(45.0)), ("compress", F(65.0)), ("presence", F(3.5)), ("air", F(5.0)),
        ("focus", E("Focus 1")), ("tube", F(20.0)), ("sat_lo_cut", F(250.0)), ("sat_hi_cut", F(9000.0))] },
    // Ballad and acoustic
    FactoryPreset { folder: "Ballad & Acoustic", name: "Warm Ballad", description: "Body and warmth: Lows up, gentle compression and a tube with its top rolled off", values: &[
        ("lo_cut", F(60.0)), ("deesser", F(25.0)), ("compress", F(35.0)), ("lows", F(3.0)), ("presence", F(1.0)), ("air", F(2.0)),
        ("tube", F(30.0)), ("sat_hi_cut", F(4000.0))] },
    FactoryPreset { folder: "Ballad & Acoustic", name: "Acoustic Singer", description: "Natural and open: boom and mud cleaned up, light leveling and a little presence", values: &[
        ("lo_cut", F(70.0)), ("mid_dip", F(350.0)), ("deesser", F(20.0)), ("compress", F(30.0)), ("presence", F(2.0)), ("air", F(3.0))] },
    FactoryPreset { folder: "Ballad & Acoustic", name: "Nasal Fix", description: "The MidDip up around 850 Hz takes out a honky, nasal tone; Focus stays off so it doesn't come back", values: &[
        ("lo_cut", F(80.0)), ("mid_dip", F(850.0)), ("deesser", F(30.0)), ("compress", F(40.0)), ("lows", F(1.0)), ("air", F(3.0))] },
    // Hip-hop
    FactoryPreset { folder: "Hip-Hop", name: "Upfront Rap", description: "Dense and dry: strong compression, weight, presence and a firm Focus 1 on every word", values: &[
        ("lo_cut", F(90.0)), ("deesser", F(40.0)), ("compress", F(65.0)), ("lows", F(2.0)), ("presence", F(3.0)),
        ("focus", E("Focus 1")), ("focus_amount", F(60.0)), ("solid_state", F(15.0)), ("sat_lo_cut", F(200.0)), ("sat_hi_cut", F(6000.0))] },
    FactoryPreset { folder: "Hip-Hop", name: "Ad-Lib Grit", description: "Thin, crunchy and compressed: sits ad-libs around the lead", values: &[
        ("lo_cut", F(250.0)), ("hi_cut", F(10000.0)), ("compress", F(70.0)), ("presence", F(3.0)), ("solid_state", F(55.0)), ("sat_lo_cut", F(400.0)), ("sat_hi_cut", F(5000.0)), ("output", F(-1.5))] },
    // Effects
    FactoryPreset { folder: "Effects", name: "Telephone", description: "A narrow band from 500 Hz to 3 kHz with solid-state crunch", values: &[
        ("lo_cut", F(500.0)), ("hi_cut", F(3000.0)), ("compress", F(60.0)), ("solid_state", F(50.0)), ("sat_lo_cut", F(600.0)), ("sat_hi_cut", F(3000.0)), ("output", F(3.0))] },
    FactoryPreset { folder: "Effects", name: "Megaphone", description: "Hard-driven solid state through a very narrow band", values: &[
        ("lo_cut", F(700.0)), ("hi_cut", F(2500.0)), ("compress", F(80.0)), ("presence", F(4.0)), ("solid_state", F(85.0)), ("sat_lo_cut", F(700.0)), ("sat_hi_cut", F(3000.0)), ("output", F(3.0))] },
    FactoryPreset { folder: "Effects", name: "Lo-Fi Radio", description: "A dark, warm tube sound with the lows and highs cut", values: &[
        ("lo_cut", F(300.0)), ("hi_cut", F(4000.0)), ("compress", F(50.0)), ("tube", F(60.0)), ("sat_hi_cut", F(3500.0)), ("output", F(2.0))] },
    FactoryPreset { folder: "Effects", name: "Parallel Smash", description: "Everything flat out, blended half and half with the clean vocal", values: &[
        ("lo_cut", F(100.0)), ("compress", F(100.0)), ("presence", F(4.0)), ("air", F(4.0)), ("focus", E("Focus 2")), ("tube", F(40.0)), ("sat_lo_cut", F(200.0)), ("sat_hi_cut", F(7000.0)), ("mix", F(50.0))] },
    // Backing vocals and voice
    FactoryPreset { folder: "Backing & Voice", name: "Stacked Backs", description: "Less low end, more compression and air: sits backing vocals behind the lead", values: &[
        ("lo_cut", F(150.0)), ("hi_cut", F(14000.0)), ("deesser", F(55.0)), ("compress", F(70.0)), ("lows", F(-3.0)), ("air", F(3.0))] },
    FactoryPreset { folder: "Backing & Voice", name: "Podcast Host", description: "Body, clarity and steady compression for a spoken voice", values: &[
        ("lo_cut", F(80.0)), ("mid_dip", F(320.0)), ("deesser", F(40.0)), ("compress", F(50.0)), ("lows", F(2.0)), ("presence", F(2.0)), ("air", F(1.0))] },
    FactoryPreset { folder: "Backing & Voice", name: "Voice-Over", description: "Dense and close: heavy leveling, weight and presence, Focus 1 for diction", values: &[
        ("lo_cut", F(70.0)), ("deesser", F(45.0)), ("compress", F(70.0)), ("lows", F(3.0)), ("presence", F(2.5)), ("focus", E("Focus 1")), ("focus_amount", F(35.0))] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::SBigVocalParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn the_house_preset_is_there() {
        assert!(FACTORY.iter().any(|f| f.name == "Bitchin Vocal"));
    }
}
