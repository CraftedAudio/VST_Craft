//! The Aldebaran Audio suite: identity, and the widget set and theme its plugins share.

pub mod canvas;
pub mod draw;
pub mod keybus;
pub mod mark;
pub mod theme;
pub mod widgets;

use craft_gui::suite::Suite;

pub const SUITE: Suite = Suite {
    name: "Aldebaran Audio",
    // Hosts identify plugins partly by vendor; keep this unchanged so saved projects still load
    vendor: "Aldebaran Audio",
    url: "",
    email: "",
    folder: "Aldebaran Audio",
    clap_prefix: "com.aldebaranaudio",
};
