//! The host parameters' values, as the engine reads them each block.

use super::fx::basic::{PanSet, VolumeSet, WidthSet};
use super::fx::comp::CompSet;
use super::fx::crush::CrushSet;
use super::fx::drive::DriveSet;
use super::fx::echo::EchoSet;
use super::fx::filter::FilterSet;
use super::fx::flow::FlowSet;
use super::fx::noise::NoiseSet;
use super::fx::pitch::PitchSet;
use super::fx::reverb::ReverbSet;
use super::fx::time::TimeSet;
use super::patch::KINDS;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Controls {
    /// 0..1, scales every band's mix.
    pub master_mix: f32,
    pub bypass: bool,
    pub on: [bool; KINDS],
    /// Per module and band, 0..1.
    pub mix: [[f32; 3]; KINDS],
    /// Per module, band and lane: the control's offset of the wave (-1..1).
    pub shift: [[[f32; 2]; 3]; KINDS],
    /// Per module, band and lane: the palette wave loaded by automation (0 = none).
    pub wave: [[[u8; 2]; 3]; KINDS],
    pub time: TimeSet,
    pub pitch: PitchSet,
    pub drive: DriveSet,
    pub noise: NoiseSet,
    pub reverb: ReverbSet,
    pub filter: FilterSet,
    pub flow: FlowSet,
    pub crush: CrushSet,
    pub volume: VolumeSet,
    pub pan: PanSet,
    pub width: WidthSet,
    pub echo: EchoSet,
    pub comp: [CompSet; 3],
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            master_mix: 1.0,
            bypass: false,
            on: [true; KINDS],
            mix: [[1.0; 3]; KINDS],
            shift: [[[0.0; 2]; 3]; KINDS],
            wave: [[[0; 2]; 3]; KINDS],
            time: TimeSet::default(),
            pitch: PitchSet::default(),
            drive: DriveSet::default(),
            noise: NoiseSet::default(),
            reverb: ReverbSet::default(),
            filter: FilterSet::default(),
            flow: FlowSet::default(),
            crush: CrushSet::default(),
            volume: VolumeSet::default(),
            pan: PanSet::default(),
            width: WidthSet::default(),
            echo: EchoSet::default(),
            comp: [CompSet::default(); 3],
        }
    }
}
