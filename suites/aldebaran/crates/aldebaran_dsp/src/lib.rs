//! DSP for Aldebaran Audio plugins. The vocal tuning engine is shared with other suites and
//! lives in `craft_tune`; it is re-exported here so the plugins keep their paths
//! (`aldebaran_dsp::tuner`, `aldebaran_dsp::notes`, ...).

pub use craft_tune::*;
