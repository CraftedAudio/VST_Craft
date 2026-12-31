//! The birchsound suite: identity, and the light theme and widget set its plugins share.

pub mod mark;
pub mod theme;
pub mod widgets;

use craft_gui::suite::Suite;

pub const SUITE: Suite = Suite {
    name: "birchsound",
    // Hosts identify plugins partly by vendor; keep this unchanged so saved projects still load
    vendor: "birchsound",
    url: "",
    email: "",
    folder: "birchsound",
    clap_prefix: "com.birchsound",
};
