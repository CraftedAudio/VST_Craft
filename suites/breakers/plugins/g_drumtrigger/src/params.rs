//! G-DrumTrigger parameters. Parameter IDs are stored in projects: never change one after
//! release.
//!
//! Any instance's window edits every channel in the session, so almost everything lives in the
//! saved channel state rather than in host parameters. The host parameters are the ones worth
//! automating on a track: Input, Mix, Output and Bypass (each instance's own).

use crate::model::Channel;
use nice_plug::prelude::*;
use std::sync::{Arc, RwLock};

#[derive(Params)]
pub struct GDrumTriggerParams {
    /// Input level (dB): what the detector and the dry signal see.
    #[id = "input"]
    pub input: FloatParam,
    /// 0 = only the original (gated if the gate is on), 100 = only the triggered samples.
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "channel"]
    pub channel: Arc<RwLock<Channel>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

fn gain_db(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -24.0, max: 24.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
}

impl Default for GDrumTriggerParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            input: gain_db("Input"),
            mix: FloatParam::new("Mix", 100.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.1)
                .with_unit(" %"),
            output: gain_db("Output"),
            bypass: BoolParam::new("Bypass", false),
            channel: Arc::new(RwLock::new(Channel::default())),
        }
    }
}
