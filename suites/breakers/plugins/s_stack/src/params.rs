//! S-Stack parameters. Parameter IDs are stored in projects: never change one after release.
//!
//! Almost everything S-Stack does is edited across tracks (any instance's window edits every
//! track in the session), so it lives in the saved state rather than in host parameters: each
//! instance saves its own track and a copy of the global settings. Bypass is the only parameter.

use crate::model::{Globals, TrackState};
use nice_plug::prelude::*;
use std::sync::{Arc, RwLock};

#[derive(Params)]
pub struct SStackParams {
    /// This track only: passes its input through (capturing goes on).
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[persist = "track"]
    pub track: Arc<RwLock<TrackState>>,
    #[persist = "globals"]
    pub globals: Arc<RwLock<Globals>>,

    /// The editor window's size in this instance, saved with the project.
    #[persist = "editor-size"]
    pub window: craft_gui::window::Remembered,
}

impl Default for SStackParams {
    fn default() -> Self {
        Self {
            window: Default::default(),
            bypass: BoolParam::new("Bypass", false),
            track: Arc::new(RwLock::new(TrackState::default())),
            globals: Arc::new(RwLock::new(Globals::default())),
        }
    }
}
