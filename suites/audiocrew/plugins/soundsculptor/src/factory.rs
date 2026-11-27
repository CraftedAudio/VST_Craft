//! Factory presets: parameter values plus the patch (chain, waves, timing, envelopes) each one
//! builds. Parameters that aren't listed load at their defaults.

use crate::params::SculptParams;
use crate::state::PatchHandle;
use audiocrew_dsp::sculpt::patch::{Feel, Kind, LfoMode, Patch, Trigger, LENGTHS};
use audiocrew_dsp::sculpt::presets::{sine, steps, wave_presets};
use audiocrew_dsp::sculpt::wave::{Point, PointKind, Wave};
use craft_gui::presets::{ExtraState, FactoryPreset, PresetFile, StoredValue, Val, Val::*};
use craft_gui::suite::PluginId;
use nice_plug::prelude::*;

pub const PLUGIN: PluginId = PluginId::new(&audiocrew_kit::SUITE, "SoundSculptor");

/// Monitoring states that presets never store or change.
pub const NOT_IN_PRESETS: &[&str] = &["bypass"];

macro_rules! preset {
    ($folder:literal, $name:literal, $desc:literal, [$($id:literal => $v:expr),* $(,)?]) => {
        FactoryPreset { folder: $folder, name: $name, description: $desc, values: &[$(($id, $v)),*] }
    };
}

pub static FACTORY: &[FactoryPreset] = &[
    preset!("", "Init", "An empty chain: pick the first module", []),
    // Sidechain
    preset!("Sidechain", "Classic Pump", "Quarter-note side chain pumping on the whole signal", []),
    preset!("Sidechain", "Bass Only Pump", "Ducks only the lows under 150 Hz, the top keeps its groove", []),
    preset!("Sidechain", "Multiband Pump", "Long ducks in the lows, medium in the mids, short in the highs", []),
    preset!("Sidechain", "Kick Ducker", "Ducks on every kick of the side chain input (audio trigger)", []),
    // Rhythmic
    preset!("Rhythmic", "Trance Gate", "A sixteen-step gate", []),
    preset!("Rhythmic", "Chance Gate", "A gate whose steps only sometimes play, with swing", []),
    preset!("Rhythmic", "Swing Chop", "Eighth-note chops with a heavy swing", []),
    preset!("Rhythmic", "Stutter Edit", "Sixteenth-note repeats", []),
    preset!("Rhythmic", "Half-Time Groove", "Plays the loop at half speed, bar by bar", []),
    preset!("Rhythmic", "Tape Stop", "Winds down to a stop over the bar", []),
    // Motion
    preset!("Motion", "Wobble Bass", "A warm, resonant 24 dB low-pass wobbling in eighths", ["filter_shape" => E("Low-pass"), "filter_flavor" => E("Warm"), "filter_slope" => E("24 dB"), "filter_dist" => F(55.0)]),
    preset!("Motion", "Auto Pan Sweep", "A bar-long pan sweep that widens as it goes", ["pan_law" => E("Balance 3 dB")]),
    preset!("Motion", "Jet Flanger", "A slow, deep flanger", ["flow_type" => E("Flanger"), "flow_stereo" => F(7.0)]),
    preset!("Motion", "Phase Drift", "A twelve-stage phaser drifting over four bars", ["flow_type" => E("Phaser"), "flow_stages" => E("12"), "flow_stereo" => F(12.0)]),
    preset!("Motion", "Width Riser", "From mono to extra wide over four bars", []),
    // Color
    preset!("Color", "Envelope Drive", "Distortion that grows with the input's peaks", ["drive_style" => E("Soft Clip"), "drive_tone" => F(-30.0)]),
    preset!("Color", "Lo-Fi Sampler", "Twelve-ish bits at a low sample rate, darkened", ["crush_treble" => F(60.0), "crush_jitter" => F(20.0)]),
    preset!("Color", "Dusty Vinyl", "Crackle that follows the music, a soft top end", ["noise_trim" => F(-6.0), "filter_shape" => E("Low-pass")]),
    preset!("Color", "Tape Hiss Bed", "Hiss that breathes with the input", ["noise_trim" => F(-12.0), "noise_hp" => F(800.0)]),
    preset!("Color", "Fold Pulse", "A sine wavefolder pulsing in quarters", ["drive_style" => E("Sine Fold"), "drive_push" => F(20.0)]),
    // Pitch & Time
    preset!("Pitch & Time", "Octave Arp", "Steps through unison, fifth, octave and twelfth", ["pitch_mode" => E("Complex")]),
    preset!("Pitch & Time", "Formant Wobble", "A voice whose formants sway while the pitch stays", ["pitch_mode" => E("Vocals")]),
    preset!("Pitch & Time", "Riser FX", "Pitch and filter rise together over four bars into a big space", ["verb_wet" => F(30.0)]),
    preset!("Pitch & Time", "Tape Wow", "Slow, subtle pitch drift of a worn tape", ["time_range" => E("10 ms")]),
    // Mixing
    preset!("Mixing", "Ducked Reverb", "A hall that swells in the gaps between phrases", ["verb_wet" => F(45.0)]),
    preset!("Mixing", "Gated Snare Verb", "A short gated room on the beats", ["verb_wet" => F(50.0), "verb_gated" => B(true), "verb_decay" => F(30.0)]),
    preset!("Mixing", "Dub Throws", "Echoes only on the last beat of the bar", ["echo_wet" => F(70.0), "echo_note" => E("1/8D")]),
    preset!("Mixing", "Glue Comp", "Gentle 2:1 bus compression", ["comp_thr_2" => F(-20.0), "comp_ratio_2" => F(2.0), "comp_attack_2" => F(30.0), "comp_release_2" => F(200.0)]),
    preset!("Mixing", "De-Ess Helper", "Compresses when the 5 to 9 kHz range jumps out", ["comp_thr_2" => F(-30.0), "comp_ratio_2" => F(4.0), "comp_attack_2" => F(1.0), "comp_release_2" => F(80.0)]),
    // Sound Design
    preset!("Sound Design", "Glitch Machine", "Stutters, crushed bits and scattered panning", ["crush_treble" => F(70.0)]),
    preset!("Sound Design", "Underwater", "Muffled, swaying and far away", ["filter_shape" => E("Low-pass"), "verb_wet" => F(40.0)]),
    preset!("Sound Design", "Robot Comb", "An audio-rate flanger for metallic voices", ["flow_type" => E("Flanger")]),
    preset!("Sound Design", "Ring Tremolo", "Volume modulated at audio rate: ring modulator tones", []),
];

fn named(kind: Kind, name: &str) -> Wave {
    wave_presets(kind).into_iter().find(|p| p.name == name).map(|p| (p.build)()).unwrap_or_else(|| panic!("no wave preset {name}"))
}

fn length(name: &str) -> u8 {
    LENGTHS.iter().position(|l| l.1 == name).unwrap_or(7) as u8
}

struct Build(Patch);

impl Build {
    fn new(chain: &[Kind]) -> Self {
        let mut p = Patch::default();
        for &k in chain {
            p.add(k);
        }
        p.selected = chain.first().copied();
        Self(p)
    }

    fn wave(mut self, k: Kind, lane: usize, w: Wave) -> Self {
        for b in &mut self.0.module_mut(k).bands {
            b.lanes[lane].wave = w.clone();
        }
        self
    }

    fn band_wave(mut self, k: Kind, band: usize, lane: usize, w: Wave) -> Self {
        self.0.module_mut(k).bands[band].lanes[lane].wave = w;
        self
    }

    fn len(mut self, k: Kind, name: &str) -> Self {
        for b in &mut self.0.module_mut(k).bands {
            b.timing.length = length(name);
        }
        self
    }

    fn edit(mut self, k: Kind, f: impl FnOnce(&mut audiocrew_dsp::sculpt::patch::Module)) -> Self {
        f(self.0.module_mut(k));
        self
    }

    fn done(mut self) -> Patch {
        self.0.sanitize();
        self.0
    }
}

fn ramp(from: f32, to: f32, curve: f32) -> Wave {
    Wave::from_points(vec![Point::new(0.0, from).with_curve(curve), Point::new(1.0, to)])
}

/// The patch of a factory preset.
pub fn factory_patch(name: &str) -> Option<Patch> {
    use Kind::*;
    Some(match name {
        "Init" => Patch::default(),
        "Classic Pump" => Build::new(&[Volume]).wave(Volume, 0, named(Volume, "Pump")).len(Volume, "1/4").done(),
        "Bass Only Pump" => Build::new(&[Volume])
            .edit(Volume, |m| m.split_lo = 150.0)
            .len(Volume, "1/4")
            .band_wave(Volume, 0, 0, named(Volume, "Deep Pump"))
            .edit(Volume, |m| m.band = 0)
            .done(),
        "Multiband Pump" => Build::new(&[Volume])
            .edit(Volume, |m| {
                m.split_lo = 180.0;
                m.split_hi = 2500.0;
            })
            .len(Volume, "1/4")
            .band_wave(Volume, 0, 0, named(Volume, "Deep Pump"))
            .band_wave(Volume, 1, 0, named(Volume, "Pump"))
            .band_wave(Volume, 2, 0, named(Volume, "Short Pump"))
            .done(),
        "Kick Ducker" => {
            let mut p = Build::new(&[Volume]).wave(Volume, 0, named(Volume, "Short Pump")).len(Volume, "1/8").done();
            for b in &mut p.module_mut(Volume).bands {
                b.timing.trigger = Trigger::Audio;
                b.timing.looping = false;
                b.timing.end = 1.0;
            }
            p.trigger.sidechain = true;
            p.trigger.lo_hz = 30.0;
            p.trigger.hi_hz = 200.0;
            p
        }
        "Trance Gate" => Build::new(&[Volume]).wave(Volume, 0, named(Volume, "Trance 1")).done(),
        "Chance Gate" => Build::new(&[Volume])
            .wave(Volume, 0, named(Volume, "Eighths"))
            .edit(Volume, |m| {
                for b in &mut m.bands {
                    let l = &mut b.lanes[0];
                    l.grid = 16;
                    l.swing = 0.35;
                    l.chance = vec![100, 60, 100, 40, 100, 70, 90, 30, 100, 50, 100, 60, 100, 80, 70, 20];
                }
            })
            .done(),
        "Swing Chop" => Build::new(&[Volume])
            .wave(Volume, 0, named(Volume, "Eighths"))
            .edit(Volume, |m| {
                for b in &mut m.bands {
                    b.lanes[0].grid = 16;
                    b.lanes[0].swing = 0.6;
                }
            })
            .done(),
        "Stutter Edit" => Build::new(&[Time]).wave(Time, 0, named(Time, "1/16 Repeat")).done(),
        "Half-Time Groove" => Build::new(&[Time]).wave(Time, 0, named(Time, "Half Speed")).done(),
        "Tape Stop" => Build::new(&[Time]).wave(Time, 0, named(Time, "Tape Stop")).len(Time, "2 Bars").done(),
        "Wobble Bass" => Build::new(&[Filter])
            .wave(Filter, 0, sine(0.35, 0.8, 8))
            .wave(Filter, 1, Wave::flat(0.55))
            .done(),
        "Auto Pan Sweep" => Build::new(&[Pan, Width]).wave(Pan, 0, sine(0.05, 0.95, 1)).wave(Width, 0, sine(0.45, 0.85, 2)).done(),
        "Jet Flanger" => Build::new(&[Flow]).wave(Flow, 0, sine(0.2, 0.85, 1)).wave(Flow, 1, Wave::flat(0.85)).len(Flow, "4 Bars").done(),
        "Phase Drift" => Build::new(&[Flow]).wave(Flow, 0, sine(0.25, 0.75, 1)).wave(Flow, 1, Wave::flat(0.6)).len(Flow, "4 Bars").done(),
        "Width Riser" => Build::new(&[Width]).wave(Width, 0, ramp(0.0, 0.9, 0.3)).len(Width, "4 Bars").done(),
        "Envelope Drive" => Build::new(&[Drive])
            .wave(Drive, 0, Wave::flat(0.15))
            .edit(Drive, |m| {
                for b in &mut m.bands {
                    b.lanes[0].env.on = true;
                    b.lanes[0].env.amount = 0.3;
                    b.lanes[0].env.release_ms = 120.0;
                }
            })
            .done(),
        "Lo-Fi Sampler" => Build::new(&[Crush]).wave(Crush, 0, Wave::flat(0.6)).wave(Crush, 1, Wave::flat(0.62)).done(),
        "Dusty Vinyl" => Build::new(&[Noise, Filter])
            .edit(Noise, |m| {
                for b in &mut m.bands {
                    b.source = "Vinyl Crackle".into();
                    b.lanes[0].env.amount = 0.35;
                }
            })
            .wave(Filter, 0, Wave::flat(0.78))
            .done(),
        "Tape Hiss Bed" => Build::new(&[Noise]).done(),
        "Fold Pulse" => Build::new(&[Drive]).wave(Drive, 0, named(Drive, "Saw Down")).len(Drive, "1/4").done(),
        "Octave Arp" => Build::new(&[Pitch]).wave(Pitch, 0, named(Pitch, "Arp 0 7 12 19")).done(),
        "Formant Wobble" => Build::new(&[Pitch]).wave(Pitch, 1, sine(0.4, 0.6, 2)).done(),
        "Riser FX" => Build::new(&[Pitch, Filter, Reverb])
            .wave(Pitch, 0, named(Pitch, "Riser"))
            .len(Pitch, "4 Bars")
            .wave(Filter, 0, ramp(0.5, 1.0, 0.3))
            .len(Filter, "4 Bars")
            .wave(Reverb, 0, ramp(0.0, 1.0, 0.4))
            .len(Reverb, "4 Bars")
            .done(),
        "Tape Wow" => Build::new(&[Time]).wave(Time, 0, sine(0.3, 0.9, 1)).len(Time, "1/2").done(),
        "Ducked Reverb" => Build::new(&[Reverb])
            .edit(Reverb, |m| {
                for b in &mut m.bands {
                    b.source = "Vocal Hall".into();
                    let l = &mut b.lanes[1];
                    l.env.on = true;
                    l.env.duck = true;
                    l.env.amount = 0.45;
                    l.env.release_ms = 400.0;
                }
            })
            .done(),
        "Gated Snare Verb" => Build::new(&[Reverb])
            .edit(Reverb, |m| {
                for b in &mut m.bands {
                    b.source = "Drum Room".into();
                }
            })
            .wave(Reverb, 0, steps(&[0.0, 1.0], PointKind::Medium))
            .len(Reverb, "1/2")
            .done(),
        "Dub Throws" => Build::new(&[Echo])
            .wave(Echo, 0, steps(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0], PointKind::Medium))
            .wave(Echo, 1, Wave::flat(0.6))
            .done(),
        "Glue Comp" => Build::new(&[Comp]).done(),
        "De-Ess Helper" => Build::new(&[Comp])
            .edit(Comp, |m| {
                for d in &mut m.detectors {
                    d.free = true;
                    d.lo_hz = 5000.0;
                    d.hi_hz = 9000.0;
                }
            })
            .done(),
        "Glitch Machine" => Build::new(&[Time, Crush, Pan])
            .wave(Time, 0, named(Time, "Roll"))
            .wave(Crush, 0, steps(&[1.0, 0.45, 1.0, 1.0, 0.3, 1.0, 0.6, 1.0], PointKind::Medium))
            .wave(Crush, 1, Wave::flat(1.0))
            .wave(Pan, 0, named(Pan, "Scatter"))
            .done(),
        "Underwater" => Build::new(&[Filter, Flow, Reverb])
            .wave(Filter, 0, sine(0.42, 0.55, 2))
            .wave(Flow, 0, sine(0.1, 0.3, 1))
            .edit(Reverb, |m| {
                for b in &mut m.bands {
                    b.source = "Underwater".into();
                }
            })
            .done(),
        "Robot Comb" => Build::new(&[Flow])
            .edit(Flow, |m| {
                for b in &mut m.bands {
                    b.timing.mode = LfoMode::Hertz;
                    b.timing.hz = 110.0;
                }
            })
            .wave(Flow, 0, sine(0.45, 0.6, 1))
            .wave(Flow, 1, Wave::flat(0.9))
            .done(),
        "Ring Tremolo" => Build::new(&[Volume])
            .edit(Volume, |m| {
                for b in &mut m.bands {
                    b.timing.mode = LfoMode::Hertz;
                    b.timing.hz = 180.0;
                    b.timing.feel = Feel::Straight;
                }
            })
            .wave(Volume, 0, sine(0.0, 1.0, 1))
            .done(),
        _ => return None,
    })
}

/// The extra state (patch) of a factory preset, by name.
pub fn factory_state(name: &str) -> Option<serde_json::Value> {
    factory_patch(name).and_then(|p| serde_json::to_value(p).ok())
}

/// Debug builds only: a factory preset (`FP_PRESET`), a selected module (`FP_SELECT`, its key)
/// and parameters by ID (`FP_PARAMS`, "id=value;id=value") at startup, for screenshots.
pub fn debug_startup(params: &SculptParams, handle: &PatchHandle) {
    if let Ok(name) = std::env::var("FP_PRESET") {
        if let Some(f) = FACTORY.iter().find(|f| f.name == name) {
            let mut preset = PresetFile::new("SoundSculptor", "", f.name);
            for (id, v) in f.values {
                let stored = match v {
                    Val::F(x) => StoredValue { value: *x, text: None },
                    Val::B(b) => StoredValue { value: *b as u8 as f32, text: None },
                    Val::E(e) => StoredValue { value: 0.0, text: Some((*e).into()) },
                };
                preset.params.insert((*id).into(), stored);
            }
            craft_gui::presets::apply_at_startup(params, &preset, NOT_IN_PRESETS);
            handle.restore(factory_state(f.name).as_ref());
        }
    }
    if let Ok(key) = std::env::var("FP_SELECT") {
        if let Some(k) = Kind::from_key(key.trim()) {
            let mut p = handle.snapshot();
            p.add(k);
            handle.set(p);
        }
    }
    if let Ok(list) = std::env::var("FP_PARAMS") {
        let map: std::collections::HashMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
        for (id, value) in list.split(';').filter_map(|kv| kv.split_once('=')) {
            if let Some(p) = map.get(id.trim()) {
                // SAFETY: nothing else uses the parameters while the plugin is being constructed
                unsafe {
                    if let Some(n) = p.string_to_normalized_value(value.trim()) {
                        p._internal_set_normalized_value(n);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_presets_are_valid() {
        let params = SculptParams::default();
        craft_gui::presets::validate_factory(&params, FACTORY).unwrap();
    }

    #[test]
    fn every_preset_has_a_patch_that_compiles() {
        for f in FACTORY {
            let p = factory_patch(f.name).unwrap_or_else(|| panic!("{} has no patch", f.name));
            if f.name != "Init" {
                assert!(!p.chain.is_empty(), "{}", f.name);
            }
            let v = factory_state(f.name).unwrap();
            let back: Patch = serde_json::from_value(v).unwrap();
            assert_eq!(back, p, "{} doesn't round-trip", f.name);
            let _ = audiocrew_dsp::sculpt::compile(&p);
        }
    }
}
