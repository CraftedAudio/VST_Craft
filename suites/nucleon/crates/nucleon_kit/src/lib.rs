//! The Nucleon Audio suite: identity, and the widget set and theme its plugins share.

pub mod theme;
pub mod widgets;

use craft_gui::suite::Suite;

pub const SUITE: Suite = Suite {
    name: "Nucleon Audio",
    // Hosts identify plugins partly by vendor; keep this unchanged so saved projects still load
    vendor: "Nucleon Audio",
    url: "",
    email: "",
    folder: "Nucleon Audio",
    clap_prefix: "com.nucleonaudio",
};
