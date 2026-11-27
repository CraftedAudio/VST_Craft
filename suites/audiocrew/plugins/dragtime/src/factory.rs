//! Factory presets for DragTime. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&audiocrew_kit::SUITE, "DragTime");

/// Power is a performance control: presets don't switch it.
pub const NOT_IN_PRESETS: &[&str] = &["power"];

macro_rules! preset {
    ($folder:literal, $name:literal, $desc:literal, [$($id:literal => $v:expr),* $(,)?]) => {
        FactoryPreset { folder: $folder, name: $name, description: $desc, values: &[$(($id, $v)),*] }
    };
}

pub static FACTORY: &[FactoryPreset] = &[
    preset!("", "Default", "One bar at half speed, Fast fades, 4.4 ms of Sustain smoothing", []),
    // Slowdowns
    preset!("Slowdowns", "Classic Half Speed", "The one-bar half-speed groove", ["loop" => E("1 Bar"), "mode" => E("2x")]),
    preset!("Slowdowns", "Long Tape Slowdown", "Four bars at half speed with tape wow and darkening", ["loop" => E("4 Bars"), "mode" => E("2x"), "tape" => F(60.0), "smooth" => F(25.0)]),
    preset!("Slowdowns", "Quarter Speed Atmosphere", "Two bars at a quarter speed, washed out", ["loop" => E("2 Bars"), "mode" => E("4x"), "smooth" => F(60.0), "tape" => F(30.0)]),
    preset!("Slowdowns", "Third Speed Groove", "Half-bar loops at a third of the speed", ["loop" => E("1/2"), "mode" => E("3x")]),
    preset!("Slowdowns", "Ultra Slow Drone", "Eight bars at an eighth of the speed: a slowly evolving drone", ["loop" => E("8 Bars"), "mode" => E("8x"), "smooth" => F(70.0), "tape" => F(40.0)]),
    // Grooves
    preset!("Grooves", "Triplet Shuffle", "1.5x on quarter notes turns straight beats into a shuffle", ["loop" => E("1/4"), "mode" => E("1.5x"), "smooth" => F(-15.0)]),
    preset!("Grooves", "Swung Eighths", "1.5x on eighth notes for a lazy swing", ["loop" => E("1/8"), "mode" => E("1.5x"), "smooth" => F(-12.0)]),
    preset!("Grooves", "Beat Juggle", "Quarter-note loops rearrange the groove", ["loop" => E("1/4"), "mode" => E("2x"), "smooth" => F(-14.0)]),
    preset!("Grooves", "Punchy Drum Half-Time", "Perc smoothing keeps every transient at the loop points", ["loop" => E("1 Bar"), "smooth" => F(-18.0)]),
    // Pitch
    preset!("Pitch", "Octave Down Thickener", "Short loops pitch down an octave, blended in", ["loop" => E("1/16"), "mode" => E("2x"), "mix" => F(45.0)]),
    preset!("Pitch", "Fifth Below Harmony", "1.5x on short loops adds a fifth below", ["loop" => E("1/16"), "mode" => E("1.5x"), "mix" => F(50.0)]),
    preset!("Pitch", "Sub Octave Bass", "Only the lows, an octave down, under the original", ["loop" => E("1/8 T"), "band_hi" => F(250.0), "mix" => F(50.0)]),
    // Bands
    preset!("Bands", "Bass Only Half-Time", "Slows the bass, the rest keeps its pace", ["band_hi" => F(200.0)]),
    preset!("Bands", "Highs Only Half-Time", "Slows the hats and air, the body stays", ["band_lo" => F(3000.0)]),
    preset!("Bands", "Mid Pocket", "Slows only the midrange", ["band_lo" => F(300.0), "band_hi" => F(3000.0)]),
    // Transitions
    preset!("Transitions", "Build-up Fade In", "Fades in over four bars, out over one", ["fade_in" => E("4 Bars"), "fade_out" => E("1 Bar")]),
    preset!("Transitions", "Bar-Quantized Punch", "Power switches on the next bar, so punch-ins land on the grid", ["quantize" => E("Bar"), "fade_in" => E("Fast"), "fade_out" => E("Fast")]),
    preset!("Transitions", "Swell Wash", "Long swells at every loop: soft and dreamy", ["smooth" => F(75.0), "loop" => E("1/2")]),
    preset!("Transitions", "FX Flutter", "Flutters between dry and slowed at every loop", ["smooth" => F(-80.0), "loop" => E("1/4")]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::DragParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
