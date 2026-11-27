//! The FantasticPlugins suite: identity, and anything shared only by its plugins.
//!
//! FantasticPlugins uses the standard widget set and theme from `craft_gui`.

use craft_gui::suite::Suite;

pub const SUITE: Suite = Suite {
    name: "FantasticPlugins",
    // Hosts identify plugins partly by vendor; keep this unchanged so saved projects still load
    vendor: "FantasticPlugins",
    url: "",
    email: "",
    folder: "FantasticPlugins",
    clap_prefix: "com.fantasticplugins",
};