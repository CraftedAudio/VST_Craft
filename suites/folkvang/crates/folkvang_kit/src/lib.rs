//! The Folkvang Audio suite: identity, and the themes and widget set its plugins share.

pub mod mark;
pub mod theme;
pub mod widgets;

use craft_gui::suite::Suite;

pub const SUITE: Suite = Suite {
    name: "Folkvang Audio",
    // Hosts identify plugins partly by vendor; keep this unchanged so saved projects still load
    vendor: "Folkvang Audio",
    url: "",
    email: "",
    folder: "Folkvang Audio",
    clap_prefix: "com.folkvangaudio",
};
