//! Factory presets for PowerDown. Parameters that aren't listed load at their defaults.

use craft_gui::presets::{FactoryPreset, Val::*};
use craft_gui::suite::PluginId;

pub const PLUGIN: PluginId = PluginId::new(&audiocrew_kit::SUITE, "PowerDown");

/// Pitch and Backspin are performance controls: presets don't move them.
pub const NOT_IN_PRESETS: &[&str] = &["pitch", "spin"];

macro_rules! preset {
    ($folder:literal, $name:literal, $desc:literal, [$($id:literal => $v:expr),* $(,)?]) => {
        FactoryPreset { folder: $folder, name: $name, description: $desc, values: &[$(($id, $v)),*] }
    };
}

pub static FACTORY: &[FactoryPreset] = &[
    preset!("", "Default", "Classic mode, a quarter-note stop and an instant start", []),
    // Tape Stops
    preset!("Tape Stops", "Quarter Note Stop", "The standard tape stop over one beat", ["stop_len" => E("1/4")]),
    preset!("Tape Stops", "One Bar Power Down", "A long, slow power-down over a whole bar", ["stop_len" => E("1 Bar"), "shape" => F(30.0)]),
    preset!("Tape Stops", "Vinyl Brake", "A turntable brake: holds speed, then drops hard", ["stop_len" => E("1/8"), "shape" => F(-60.0), "low_cut" => F(30.0)]),
    preset!("Tape Stops", "Two Bar Wind Down", "Slowly winds down over two bars, warm and dark", ["stop_len" => E("2 Bars"), "shape" => F(45.0), "tape" => F(50.0)]),
    preset!("Tape Stops", "Tape Start", "Instant stop on the button, winds back up over a bar when released", ["stop_len" => E("Instant"), "start_len" => E("1 Bar")]),
    preset!("Tape Stops", "Stop and Restart", "Stops over a beat and starts again over a beat", ["stop_len" => E("1/4"), "start_len" => E("1/4")]),
    // Modern
    preset!("Modern", "Vocal Drop", "Pitch falls, the lyrics stay on the beat", ["mode" => E("Modern"), "segment" => E("Auto"), "stop_len" => E("1/2")]),
    preset!("Modern", "Beat Repitch", "Sixteenth segments keep a drum loop in time while it drops", ["mode" => E("Modern"), "segment" => E("1/16"), "stop_len" => E("1 Bar")]),
    preset!("Modern", "Master Dive", "A rhythmic dive for the whole mix, with the lows kept clean", ["mode" => E("Modern"), "segment" => E("1/8"), "stop_len" => E("2 Bars"), "low_cut" => F(40.0)]),
    preset!("Modern", "Locked Detune", "Lock on: set Pitch for a static repitch that stays in time", ["mode" => E("Modern"), "segment" => E("Auto"), "lock" => B(true)]),
    // Loop
    preset!("Loop", "Stutter Eighths", "Click the knob at 100 % for eighth-note stutters", ["mode" => E("Loop"), "loop" => E("1/8")]),
    preset!("Loop", "Spiral Sixteenths", "Sixteenth slices that spiral down as Pitch drops", ["mode" => E("Loop"), "loop" => E("1/16"), "stop_len" => E("1 Bar")]),
    preset!("Loop", "Triplet Glitch", "Triplet slices for broken fills", ["mode" => E("Loop"), "loop" => E("1/16 T"), "stop_len" => E("1/2")]),
    preset!("Loop", "Free Loop Melt", "Free slices that drift and melt as they slow", ["mode" => E("Loop"), "loop" => E("1/4"), "loop_free" => B(true), "stop_len" => E("1 Bar"), "tape" => F(40.0)]),
    // Backspin
    preset!("Backspin", "DJ Rewind", "A fast rewind: hold Backspin, release to drop back in", ["spin_len" => E("1/16"), "spin_speed" => F(3.0)]),
    preset!("Backspin", "Slow Rewind", "A slow, heavy pull back", ["spin_len" => E("1/4"), "spin_speed" => F(1.5), "shape" => F(30.0)]),
    preset!("Backspin", "Rewind Thin Out", "Rewind with a rising low cut", ["spin_len" => E("1/8"), "spin_speed" => F(2.5), "low_cut" => F(60.0)]),
    // Character
    preset!("Character", "Warm Tape Machine", "Tape darkening, wow and saturation on every stop", ["tape" => F(70.0), "stop_len" => E("1/2")]),
    preset!("Character", "Clean Dive", "A stop that clears the low end as it falls", ["low_cut" => F(70.0), "stop_len" => E("1/2 D")]),
    preset!("Character", "Parallel Drop", "Half wet: the original keeps going under the stop", ["mix" => F(50.0), "stop_len" => E("1 Bar")]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = crate::params::PowerParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }
}
