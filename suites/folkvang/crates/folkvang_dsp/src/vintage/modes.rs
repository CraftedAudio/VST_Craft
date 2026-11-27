//! The reverb modes: each one is a network type plus the settings that give it its character.

/// Which structure a mode runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Eight lines in a loop, each with two in-loop allpasses: echoes start sparse and build to a
    /// dense tail, like the classic hardware halls and plates. `twist` mixes opposite points of
    /// the ring for a faster build-up.
    Ring { twist: f32 },
    /// Eight lines mixed through a Hadamard matrix: dense from the start, smooth and even.
    Dense,
    /// A gated tapped line (no feedback): truncated, gated or reverse shapes.
    Nonlinear,
}

/// How the delay lines move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// LFO-swept delay taps: chorusing (gentle pitch movement).
    Chorus,
    /// Delay lengths re-randomized by crossfading between taps: no pitch movement.
    Random,
    /// Worn-tape wow and flutter (random drift plus faster flutter).
    Chaotic,
    /// Several LFOs per line at unrelated rates: a wide, even ensemble.
    Ensemble,
}

/// Early reflections in front of (and feeding) the tail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Early {
    None,
    /// A few loud discrete reflections.
    Discrete,
    /// Many reflections whose times slowly wander.
    Wandering,
    /// A dense room-simulator pattern.
    Dense,
}

#[derive(Debug, Clone, Copy)]
pub struct ModeDef {
    pub name: &'static str,
    /// Preset folder / family shown in the mode menu.
    pub family: &'static str,
    /// One-line description for tooltips.
    pub tip: &'static str,
    pub kind: Kind,
    /// Line-length scale at Size 0 % and 100 %.
    pub size_range: (f32, f32),
    /// Input diffuser stages (0..6) and the allpass gain at Early Diffusion 100 %.
    pub early_stages: usize,
    pub early_max: f32,
    /// In-loop allpass gain at Late Diffusion 100 %.
    pub late_max: f32,
    pub motion: Motion,
    /// Modulation depth at Mod Depth 100 %, in ms.
    pub mod_ms: f32,
    /// Multiplier on Mod Rate.
    pub rate_mult: f32,
    /// Onset window at Attack 100 % (ms, at the mode's middle size). 0 = Attack does something else.
    pub onset_ms: f32,
    pub early: Early,
    /// Early reflection level in the output, and how much of them feeds the tail.
    pub er_level: f32,
    pub er_feed: f32,
    /// The mode's own high frequency damping, added to High Shelf (dB, <= 0).
    pub hf_db: f32,
    /// Brightness of what enters the tail: a high shelf above 3 kHz (dB).
    pub tilt_db: f32,
    /// Fixed-point word length inside the loop regardless of Color (0 = none).
    pub bits: u32,
    /// Tape-style saturation inside the loop (0..1).
    pub saturation: f32,
    /// Extra aperture (presence) boost in the 1970s and 1980s colors, dB.
    pub aperture_db: f32,
    /// Output level trim.
    pub gain: f32,
}

const BASE: ModeDef = ModeDef {
    name: "",
    family: "",
    tip: "",
    kind: Kind::Dense,
    size_range: (0.3, 1.3),
    early_stages: 4,
    early_max: 0.72,
    late_max: 0.62,
    motion: Motion::Chorus,
    mod_ms: 1.0,
    rate_mult: 1.0,
    onset_ms: 120.0,
    early: Early::None,
    er_level: 0.0,
    er_feed: 0.0,
    hf_db: 0.0,
    tilt_db: 0.0,
    bits: 0,
    saturation: 0.0,
    aperture_db: 0.0,
    gain: 1.0,
};

const CONCERT_HALL: ModeDef = ModeDef {
    name: "Concert Hall", gain: 2.3,
    family: "Halls",
    tip: "Late-70s / early-80s hall: a huge image whose echoes build from sparse to dense, with lush chorusing",
    kind: Kind::Ring { twist: 0.16 },
    size_range: (0.35, 1.6),
    late_max: 0.62,
    mod_ms: 1.6,
    onset_ms: 180.0,
    hf_db: -3.0,
    ..BASE
};

const PLATE: ModeDef = ModeDef {
    name: "Plate", gain: 2.3,
    family: "Plates",
    tip: "Early-80s plate: highly diffuse, bright and dense, with chorusing",
    kind: Kind::Ring { twist: 0.62 },
    size_range: (0.22, 0.95),
    early_stages: 6,
    early_max: 0.75,
    late_max: 0.7,
    mod_ms: 0.9,
    onset_ms: 60.0,
    tilt_db: 1.5,
    ..BASE
};

const CHAMBER: ModeDef = ModeDef {
    name: "Chamber", gain: 1.5,
    family: "Chambers",
    tip: "Transparent, dense and highly diffuse; less colored than Plate or Room",
    kind: Kind::Dense,
    size_range: (0.2, 1.1),
    early_stages: 5,
    late_max: 0.68,
    mod_ms: 0.5,
    onset_ms: 90.0,
    hf_db: -2.0,
    ..BASE
};

const SCATTER: ModeDef = ModeDef {
    name: "Scatter Space", gain: 2.9,
    family: "Spaces",
    tip: "Deep, wide and very diffuse with a slow attack. Delay times wander instead of chorusing, so there's no pitch wobble",
    kind: Kind::Dense,
    size_range: (0.6, 3.0),
    early_stages: 6,
    early_max: 0.75,
    late_max: 0.7,
    motion: Motion::Random,
    mod_ms: 3.0,
    onset_ms: 420.0,
    hf_db: -2.0,
    ..BASE
};

/// Every mode, in menu (and parameter) order. Never reorder or remove: projects store the index.
pub const MODES: [ModeDef; 22] = [
    CONCERT_HALL,
    ModeDef {
        name: "Bright Hall", gain: 1.9,
        tip: "Like Concert Hall with a brighter initial sound and deeper modulation",
        mod_ms: 2.6,
        hf_db: 0.0,
        tilt_db: 3.0,
        ..CONCERT_HALL
    },
    PLATE,
    ModeDef {
        name: "Room", gain: 1.55,
        family: "Rooms",
        tip: "Early-80s room: medium diffusion, darker, chorused",
        kind: Kind::Dense,
        size_range: (0.15, 0.9),
        late_max: 0.5,
        mod_ms: 0.7,
        onset_ms: 80.0,
        hf_db: -6.0,
        tilt_db: -1.0,
        ..BASE
    },
    CHAMBER,
    SCATTER,
    ModeDef {
        name: "Swirl Space", gain: 2.75,
        tip: "Scatter Space with chorused modulation: deep, wide and swirling",
        motion: Motion::Chorus,
        mod_ms: 2.5,
        ..SCATTER
    },
    ModeDef {
        name: "Ambience", gain: 0.8,
        family: "Ambience",
        tip: "Wandering early reflections plus a short tail; felt more than heard. Attack sets the early/late balance",
        kind: Kind::Dense,
        size_range: (0.12, 0.8),
        late_max: 0.6,
        mod_ms: 0.4,
        onset_ms: 0.0,
        early: Early::Wandering,
        er_level: 1.0,
        er_feed: 0.5,
        hf_db: -2.0,
        ..BASE
    },
    ModeDef {
        name: "Cloister", gain: 1.1,
        family: "Halls",
        tip: "70s studio-hardware style: discrete early reflections, a fast-building dense tail, detuned modulation and reduced bit depth",
        kind: Kind::Dense,
        size_range: (0.3, 1.4),
        early_stages: 3,
        late_max: 0.7,
        mod_ms: 1.2,
        rate_mult: 1.3,
        onset_ms: 40.0,
        early: Early::Discrete,
        er_level: 0.6,
        er_feed: 0.6,
        hf_db: -3.0,
        bits: 12,
        ..BASE
    },
    ModeDef {
        name: "Grit Hall", gain: 2.35,
        tip: "Concert Hall through early-80s fixed-point converters: warm and gritty",
        bits: 12,
        saturation: 0.3,
        hf_db: -4.0,
        ..CONCERT_HALL
    },
    ModeDef {
        name: "Grit Plate", gain: 2.3,
        tip: "A plate with fixed-point artifacts: dense and wide with a metallic sheen",
        bits: 12,
        saturation: 0.25,
        ..PLATE
    },
    ModeDef {
        name: "Silk Plate", gain: 2.5,
        tip: "Smooth decay, lush chorus and no metallic ring; the most transparent mode",
        kind: Kind::Ring { twist: 0.7 },
        late_max: 0.66,
        mod_ms: 2.0,
        hf_db: -1.0,
        tilt_db: 0.0,
        ..PLATE
    },
    ModeDef {
        name: "Silk Room", gain: 1.65,
        family: "Rooms",
        tip: "Transparent late-80s room or hall with low coloration",
        kind: Kind::Dense,
        size_range: (0.25, 1.6),
        early_stages: 5,
        late_max: 0.64,
        mod_ms: 1.0,
        onset_ms: 100.0,
        hf_db: -1.0,
        ..BASE
    },
    ModeDef {
        name: "Silk Space", gain: 1.95,
        tip: "Wandering room/hall from tiny to huge, with a tighter attack and a smoother decay",
        size_range: (0.15, 2.8),
        late_max: 0.66,
        mod_ms: 2.0,
        onset_ms: 120.0,
        ..SCATTER
    },
    ModeDef {
        name: "Nonlinear", gain: 1.45,
        family: "Nonlinear",
        tip: "Gated, reverse and nonlinear shapes. Size sets the length; Attack morphs truncated, gated and reverse",
        kind: Kind::Nonlinear,
        size_range: (0.03, 1.2),
        early_stages: 5,
        late_max: 0.6,
        mod_ms: 0.0,
        onset_ms: 0.0,
        ..BASE
    },
    ModeDef {
        name: "Warp Hall", gain: 2.3,
        family: "Halls",
        tip: "Concert Hall with tape-style wow and flutter and light saturation",
        motion: Motion::Chaotic,
        mod_ms: 2.5,
        saturation: 0.35,
        ..CONCERT_HALL
    },
    ModeDef {
        name: "Warp Chamber", gain: 1.6,
        tip: "Smooth and dimensionless, with wow, flutter and light tape saturation. Works on anything",
        early_stages: 6,
        motion: Motion::Chaotic,
        mod_ms: 2.0,
        saturation: 0.3,
        ..CHAMBER
    },
    ModeDef {
        name: "Warp Clear", gain: 1.65,
        family: "Chambers",
        tip: "Chaotic modulation on a near-colorless network: the source stays itself, the space is added",
        kind: Kind::Dense,
        size_range: (0.25, 1.5),
        early_stages: 5,
        late_max: 0.66,
        motion: Motion::Chaotic,
        mod_ms: 2.5,
        onset_ms: 120.0,
        ..BASE
    },
    ModeDef {
        name: "Cathedral", gain: 3.5,
        family: "Halls",
        tip: "Big but clear: long open decays, ensemble modulation and a natural high frequency rolloff",
        kind: Kind::Ring { twist: 0.3 },
        size_range: (0.6, 2.6),
        early_stages: 5,
        late_max: 0.66,
        motion: Motion::Ensemble,
        mod_ms: 2.0,
        onset_ms: 260.0,
        hf_db: -5.0,
        ..BASE
    },
    ModeDef {
        name: "Grand Room", gain: 1.05,
        family: "Rooms",
        tip: "80s room-simulator style, dense and open: from drum room to cathedral",
        kind: Kind::Dense,
        size_range: (0.1, 2.6),
        late_max: 0.66,
        mod_ms: 0.8,
        onset_ms: 70.0,
        early: Early::Dense,
        er_level: 0.5,
        er_feed: 0.8,
        hf_db: -2.0,
        ..BASE
    },
    ModeDef {
        name: "Classic Chamber", gain: 1.45,
        tip: "A late-70s chamber reworked: smoother modulation, short decays possible, less metallic, with a fixed aperture filter",
        size_range: (0.18, 1.1),
        mod_ms: 0.6,
        rate_mult: 0.6,
        aperture_db: 2.5,
        ..CHAMBER
    },
    ModeDef {
        name: "Classic Hall", gain: 2.25,
        tip: "A revised Concert Hall: less metallic, better decay control, even modulation, aperture filter in the 70s and 80s colors",
        kind: Kind::Ring { twist: 0.35 },
        mod_ms: 1.2,
        rate_mult: 0.8,
        hf_db: -2.0,
        aperture_db: 2.5,
        ..CONCERT_HALL
    },
];

/// Mode indices used by the plugin and its tests.
pub mod index {
    pub const CONCERT_HALL: usize = 0;
    pub const PLATE: usize = 2;
    pub const AMBIENCE: usize = 7;
    pub const NONLINEAR: usize = 14;
}

/// The menu groups, in order, with the modes each holds.
pub const FAMILIES: [(&str, &[usize]); 7] = [
    ("Halls", &[0, 1, 8, 9, 15, 18, 21]),
    ("Plates", &[2, 10, 11]),
    ("Rooms", &[3, 12, 19]),
    ("Chambers", &[4, 16, 17, 20]),
    ("Spaces", &[5, 6, 13]),
    ("Ambience", &[7]),
    ("Nonlinear", &[14]),
];

/// The line-length scale for a Size setting (0..1).
pub fn size_scale(mode: &ModeDef, size: f32) -> f32 {
    let (lo, hi) = mode.size_range;
    lo * (hi / lo).powf(size.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_cover_every_mode_once() {
        let mut seen = [0; MODES.len()];
        for (family, list) in FAMILIES {
            for &i in list {
                assert_eq!(MODES[i].family, family, "{}", MODES[i].name);
                seen[i] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n == 1), "{seen:?}");
        assert_eq!(MODES[index::NONLINEAR].kind, Kind::Nonlinear);
        assert_eq!(MODES[index::AMBIENCE].early, Early::Wandering);
        assert_eq!(MODES[index::PLATE].name, "Plate");
    }

    #[test]
    fn names_are_unique() {
        for (i, a) in MODES.iter().enumerate() {
            for b in &MODES[i + 1..] {
                assert_ne!(a.name, b.name);
            }
        }
    }
}
