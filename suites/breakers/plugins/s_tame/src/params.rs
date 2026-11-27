//! S-Tame parameters. Parameter IDs are stored in projects and presets: never change one after
//! release.

use nice_plug::prelude::*;

fn gain(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -18.0, max: 18.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

fn amount(name: String, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 100.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
}

/// One band's controls; the IDs carry the band's prefix (`boxy_`, `harsh_`, `ess_`).
#[derive(Params)]
pub struct BandParams {
    /// 0 never attenuates; 100 is the lowest threshold.
    #[id = "thresh"]
    pub threshold: FloatParam,
    /// 0-100 across the band's range.
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "listen"]
    pub listen: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
}

impl BandParams {
    fn new(name: &str, threshold: f32) -> Self {
        Self {
            threshold: amount(format!("{name} Threshold"), threshold),
            freq: amount(format!("{name} Frequency"), 50.0),
            listen: BoolParam::new(format!("{name} Listen"), false),
            bypass: BoolParam::new(format!("{name} Bypass"), false),
        }
    }
}

#[derive(Params)]
pub struct STameParams {
    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[nested(id_prefix = "boxy", group = "De-Box")]
    pub boxy: BandParams,
    #[nested(id_prefix = "harsh", group = "De-Harsh")]
    pub harsh: BandParams,
    #[nested(id_prefix = "ess", group = "De-Ess")]
    pub ess: BandParams,
    #[id = "bypass"]
    pub bypass: BoolParam,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl STameParams {
    pub fn bands(&self) -> [&BandParams; 3] {
        [&self.boxy, &self.harsh, &self.ess]
    }
}

impl Default for STameParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input: gain("Input"),
            output: gain("Output"),
            boxy: BandParams::new("De-Box", 0.0),
            harsh: BandParams::new("De-Harsh", 0.0),
            ess: BandParams::new("De-Ess", 0.0),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
