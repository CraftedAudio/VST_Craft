//! The Audio Crew suite: identity, and the theme, artwork and widgets its plugins share.

pub mod mark;
pub mod theme;
pub mod widgets;

use craft_gui::suite::Suite;

pub const SUITE: Suite = Suite {
    name: "Audio Crew",
    // Hosts identify plugins partly by vendor; keep this unchanged so saved projects still load
    vendor: "Audio Crew",
    url: "",
    email: "",
    folder: "Audio Crew",
    clap_prefix: "com.audiocrew",
};

/// Typed percentages, with or without the % sign: "40", "40 %" and "40%" all give 40.0.
pub fn parse_pct(s: &str) -> Option<f32> {
    s.trim().trim_end_matches('%').trim().parse().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn percentages_parse_as_plain_values() {
        for s in ["40", "40 %", "40%", " 40.0 % "] {
            assert_eq!(super::parse_pct(s), Some(40.0), "{s}");
        }
        assert_eq!(super::parse_pct("-12.5 %"), Some(-12.5));
        assert_eq!(super::parse_pct("abc"), None);
    }
}