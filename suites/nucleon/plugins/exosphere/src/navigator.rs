//! The Navigator: listens to the track, compares it with a target, and builds a mastering
//! chain that moves the track toward it.
//!
//! Analysis (on a worker thread, from captured input audio) measures the tonal balance in
//! third octaves, the stereo width and microdynamics in four bands, the integrated loudness
//! and the balance between vocals and the rest. The plan then sets up:
//!
//! - **Equalizer 1**: the tonal difference, fitted with up to eight bands;
//! - **Clarifier** and **Tonal Balancer**: adaptive refinement toward the target;
//! - **Microdynamics** and **Stereo Width**: per-band corrections of dynamics and width;
//! - **Mix Rebalance**: the vocal level, when it is off target;
//! - **Maximizer**: the gain that reaches the target loudness at the chosen output level.
//!
//! Intensity scales everything but the loudness.

use nice_plug::prelude::Enum;
use nucleon_dsp::separation::{Separator, SeparatorMode, Stem};
use nucleon_dsp::targets::{genres, normalize, tonal_at, Target, THIRD_OCTAVES};
use serde::{Deserialize, Serialize};

/// Crossovers of the four analysis bands (also used for the planned multiband modules).
pub const BAND_SPLITS: [f32; 3] = [120.0, 1000.0, 6000.0];
pub const INTENSITIES: [&str; 5] = ["Subtle", "Transparent", "Balanced", "Bold", "Transformative"];

/// How strongly each intensity applies the corrections.
pub fn intensity_scale(i: u8) -> f32 {
    [0.35, 0.55, 0.75, 0.95, 1.2][(i as usize).min(4)]
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredTarget {
    pub name: String,
    pub tonal: Vec<f32>,
    pub width_db: [f32; 4],
    pub crest_db: [f32; 4],
    pub loudness: f32,
}

impl StoredTarget {
    pub fn to_target(&self) -> Target {
        let mut tonal = [0.0; 31];
        for (t, v) in tonal.iter_mut().zip(&self.tonal) {
            *t = *v;
        }
        Target { name: self.name.clone(), tonal, width_db: self.width_db, crest_db: self.crest_db, loudness: self.loudness, vocal_balance: None, clarity_tilt: 0.0 }
    }
}

/// Which modules the navigator may use.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NavModules {
    pub equalizer: bool,
    pub clarifier: bool,
    pub tonal: bool,
    pub micro: bool,
    pub width: bool,
    pub rebalance: bool,
    pub maximizer: bool,
}

impl Default for NavModules {
    fn default() -> Self {
        Self { equalizer: true, clarifier: true, tonal: true, micro: true, width: true, rebalance: true, maximizer: true }
    }
}

/// What the analysis measured.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Measured {
    pub tonal: Vec<f32>,
    pub width_db: [f32; 4],
    pub crest_db: [f32; 4],
    pub loudness: f32,
    pub vocal_balance: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NavigatorState {
    pub analyzed: bool,
    pub target: String,
    pub intensity: u8,
    pub loudness: f32,
    pub output_level: f32,
    pub true_peak: bool,
    /// 0 = full scale, 1 = streaming.
    pub destination: u8,
    pub analysis_seconds: f32,
    pub modules: NavModules,
    pub favorites: Vec<String>,
    /// Target list filter: 0 all, 1 genres, 2 custom.
    pub filter: u8,
    pub favorites_only: bool,
    pub measured: Option<Measured>,
    /// The maximizer gain the plan chose (the Loudness slider moves around it).
    pub base_gain: f32,
    /// The vocal balance was already on target.
    pub vocal_ok: bool,
    pub save_default: bool,
}

impl Default for NavigatorState {
    fn default() -> Self {
        Self {
            analyzed: false,
            target: "All-Purpose".into(),
            intensity: 2,
            loudness: -10.0,
            output_level: -1.0,
            true_peak: true,
            destination: 1,
            analysis_seconds: 10.0,
            modules: NavModules::default(),
            favorites: Vec::new(),
            filter: 0,
            favorites_only: false,
            measured: None,
            base_gain: 0.0,
            vocal_ok: false,
            save_default: false,
        }
    }
}

/// Third-octave band levels (normalized like the targets) from an averaged power spectrum
/// on the eqfit grid (dB).
pub fn tonal_from_grid(grid: &[f32]) -> [f32; 31] {
    let mut t = [0.0f32; 31];
    for (i, &f) in THIRD_OCTAVES.iter().enumerate() {
        t[i] = nucleon_dsp::matcheq::curve_at(grid, f as f64);
    }
    // The grid holds power per FFT bin; third-octave band power grows 3 dB per octave
    for (i, &f) in THIRD_OCTAVES.iter().enumerate() {
        t[i] += 10.0 * (f / 1000.0).log10();
    }
    normalize(&mut t);
    t
}

/// Measures a captured excerpt.
pub fn analyze(left: &[f32], right: &[f32], sample_rate: f32) -> Measured {
    let n = left.len().min(right.len());
    if n < sample_rate as usize {
        return Measured { tonal: vec![0.0; 31], ..Default::default() };
    }
    let grid = crate::reference::average_spectrum(&left[..n], &right[..n], sample_rate);
    let tonal = tonal_from_grid(&grid).to_vec();

    // Width and microdynamics per band, from band-split mid and side
    let mut split = nucleon_dsp::crossover::Crossover::new(sample_rate);
    split.set(&nucleon_dsp::crossover::CrossoverSettings {
        kind: nucleon_dsp::crossover::CrossoverType::Hybrid,
        bands: 4,
        freqs: BAND_SPLITS,
        q: 1.0,
    });
    let mut bufs = nucleon_dsp::crossover::band_buffers();
    let block = nucleon_dsp::util::MAX_BLOCK;
    let (mut mid_p, mut side_p) = ([0.0f64; 4], [0.0f64; 4]);
    let short = (0.05 * sample_rate) as usize;
    let mut short_acc = [0.0f64; 4];
    let mut short_n = 0usize;
    let mut short_levels: [Vec<f32>; 4] = Default::default();
    let mut pos = 0;
    while pos + block <= n {
        split.split(&left[pos..pos + block], &right[pos..pos + block], &mut bufs);
        for i in 0..block {
            for b in 0..4 {
                let (l, r) = (bufs[b][0][i] as f64, bufs[b][1][i] as f64);
                let m = (l + r) * 0.5;
                let s = (l - r) * 0.5;
                mid_p[b] += m * m;
                side_p[b] += s * s;
                short_acc[b] += m * m + s * s;
            }
            short_n += 1;
            if short_n == short {
                for b in 0..4 {
                    short_levels[b].push((10.0 * (short_acc[b] / short as f64 + 1e-20).log10()) as f32);
                    short_acc[b] = 0.0;
                }
                short_n = 0;
            }
        }
        pos += block;
    }
    let mut width_db = [0.0f32; 4];
    let mut crest_db = [0.0f32; 4];
    for b in 0..4 {
        width_db[b] = (10.0 * ((side_p[b] + 1e-20) / (mid_p[b] + 1e-20)).log10()).clamp(-40.0, 10.0) as f32;
        let lv = &mut short_levels[b];
        if lv.len() > 10 {
            let mean_power = lv.iter().map(|d| 10f32.powf(d / 10.0)).sum::<f32>() / lv.len() as f32;
            let long = 10.0 * (mean_power + 1e-20).log10();
            lv.sort_by(f32::total_cmp);
            let p95 = lv[(lv.len() * 95 / 100).min(lv.len() - 1)];
            crest_db[b] = (p95 - long).clamp(0.0, 20.0);
        }
    }

    let mut lufs = craft_dsp::loudness::LoudnessAnalyzer::new(sample_rate as f64);
    for i in 0..n {
        lufs.push(&[left[i], right[i]]);
    }

    // Vocal balance: loudness of the separated vocal against the rest
    let mut sep = Separator::new(sample_rate);
    sep.set(&SeparatorMode::Split(Stem::Vocals));
    let (mut vl, mut vr, mut rl, mut rr) = (vec![0.0f32; block], vec![0.0f32; block], vec![0.0f32; block], vec![0.0f32; block]);
    let mut vox = craft_dsp::loudness::LoudnessAnalyzer::new(sample_rate as f64);
    let mut rest = craft_dsp::loudness::LoudnessAnalyzer::new(sample_rate as f64);
    let mut pos = 0;
    while pos + block <= n {
        vl.copy_from_slice(&left[pos..pos + block]);
        vr.copy_from_slice(&right[pos..pos + block]);
        sep.process_split(&mut vl, &mut vr, &mut rl, &mut rr);
        for i in 0..block {
            vox.push(&[vl[i], vr[i]]);
            rest.push(&[rl[i], rr[i]]);
        }
        pos += block;
    }
    // Vocals are only "found" if they carry a fair share of the mix
    let vocal_balance = (vox.integrated > -60.0 && vox.integrated > rest.integrated - 18.0).then(|| vox.integrated - rest.integrated);

    Measured { tonal, width_db, crest_db, loudness: lufs.integrated, vocal_balance }
}

/// Analyzes the loudest stretch (up to eight seconds) of a reference file for a custom target.
pub fn target_from_reference(name: &str, left: &[f32], right: &[f32], sample_rate: f32) -> StoredTarget {
    let n = left.len().min(right.len());
    let win = ((8.0 * sample_rate) as usize).min(n);
    // Find the loudest window by mean power over one-second steps
    let step = sample_rate as usize;
    let mut best = (0usize, f64::MIN);
    let mut start = 0;
    while start + win <= n {
        let p: f64 = (start..start + win).step_by(16).map(|i| (left[i] as f64).powi(2) + (right[i] as f64).powi(2)).sum();
        if p > best.1 {
            best = (start, p);
        }
        start += step;
    }
    let (a, b) = (best.0, best.0 + win);
    let m = analyze(&left[a..b], &right[a..b], sample_rate);
    StoredTarget { name: name.into(), tonal: m.tonal, width_db: m.width_db, crest_db: m.crest_db, loudness: m.loudness }
}

/// A target by name: a genre or a custom one.
pub fn find_target(name: &str, custom: &[StoredTarget]) -> Target {
    if let Some(c) = custom.iter().find(|c| c.name == name) {
        return c.to_target();
    }
    let all = genres();
    all.iter().find(|t| t.name == name).cloned().unwrap_or_else(|| all[0].clone())
}

/// The parameters a plan sets: (parameter ID, plain value), and the chain.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub chain: Vec<crate::params::ModuleKind>,
    pub values: Vec<(String, f32)>,
    pub enums: Vec<(String, String)>,
    pub base_gain: f32,
    pub vocal_ok: bool,
}

impl Plan {
    fn set(&mut self, id: &str, v: f32) {
        self.values.push((id.into(), v));
    }

    fn set_bool(&mut self, id: &str, v: bool) {
        self.values.push((id.into(), if v { 1.0 } else { 0.0 }));
    }

    fn set_enum(&mut self, id: &str, name: &str) {
        self.enums.push((id.into(), name.into()));
    }
}

/// Builds the plan for a measurement, a target and the navigator settings.
pub fn plan(m: &Measured, target: &Target, s: &NavigatorState) -> Plan {
    use crate::params::ModuleKind as K;
    let k = intensity_scale(s.intensity);
    let mut p = Plan::default();
    let mods = s.modules;

    if mods.rebalance {
        if let (Some(have), Some(want)) = (m.vocal_balance, target.vocal_balance) {
            let diff = (want - have).clamp(-6.0, 6.0);
            if diff.abs() >= 1.0 {
                p.chain.push(K::MixRebalance);
                p.set_bool("reb_on", true);
                p.set_enum("reb_focus", "Vocals");
                p.set("reb_gain", diff * k.min(1.0));
            } else {
                p.vocal_ok = true;
            }
        }
    }

    if mods.equalizer && m.tonal.len() == 31 {
        p.chain.push(K::Equalizer1);
        p.set_bool("eq1_on", true);
        p.set_bool("eq1_digital", false);
        p.set("eq1_amount", 100.0);
        // The difference on the fitting grid, limited and scaled
        let grid: Vec<f32> = craft_dsp::eqfit::grid()
            .iter()
            .map(|&f| {
                let mt: [f32; 31] = std::array::from_fn(|i| m.tonal[i]);
                ((tonal_at(&target.tonal, f as f32) - tonal_at(&mt, f as f32)) * 0.8 * k).clamp(-6.0, 6.0)
            })
            .collect();
        let smoothed = craft_dsp::eqfit::smooth(&grid, 1.0 / 2.0);
        let fits = craft_dsp::eqfit::fit(&smoothed, 8);
        let bands = fits.last().cloned().unwrap_or_default();
        for b in 0..8 {
            let on = b < bands.len();
            for lane in 1..=2 {
                p.set_bool(&format!("eq1_on_{}_{lane}", b + 1), on && lane == 1);
            }
            if let Some(d) = bands.get(b) {
                let shape = match d.shape {
                    craft_dsp::filter::Shape::LowShelf => "Low Shelf",
                    craft_dsp::filter::Shape::HighShelf => "High Shelf",
                    _ => "Bell",
                };
                p.set_enum(&format!("eq1_shape_{}_1", b + 1), shape);
                p.set(&format!("eq1_freq_{}_1", b + 1), (d.freq as f32).clamp(20.0, 20_000.0));
                p.set(&format!("eq1_gain_{}_1", b + 1), (d.gain_db as f32).clamp(-12.0, 12.0));
                let q = if matches!(d.shape, craft_dsp::filter::Shape::Bell) { d.q as f32 } else { 0.71 };
                p.set(&format!("eq1_q_{}_1", b + 1), q.clamp(0.3, 8.0));
            }
        }
        p.set_enum("eq1_mode", "Stereo");
    }

    if mods.clarifier {
        p.chain.push(K::Clarifier);
        p.set_bool("clr_on", true);
        p.set("clr_amount_1", (35.0 * k).clamp(0.0, 100.0));
        p.set("clr_tilt_1", target.clarity_tilt);
        p.set_enum("clr_mode", "Stereo");
    }

    if mods.tonal {
        p.chain.push(K::TonalBalancer);
        p.set_bool("stb_on", true);
        // Genre targets are built in; anything else is passed on as the navigator's own target
        let name = if crate::modules::TargetParam::variants().contains(&target.name.as_str()) { target.name.clone() } else { "Navigator".into() };
        p.set_enum("stb_target", &name);
        p.set("stb_amount_1", (45.0 * k).clamp(0.0, 100.0));
        p.set_enum("stb_mode_1", "Shape");
        p.set_enum("stb_mode", "Stereo");
    }

    if mods.micro {
        p.chain.push(K::Microdynamics);
        p.set_bool("imp_on", true);
        p.set("imp_bands", 4.0);
        for (i, f) in BAND_SPLITS.iter().enumerate() {
            p.set(&format!("imp_x{}", i + 1), *f);
        }
        p.set_enum("imp_xtype", "Hybrid");
        p.set("imp_amount", 100.0);
        p.set_bool("imp_autogain", true);
        for b in 0..4 {
            let diff = target.crest_db[b] - m.crest_db[b];
            p.set(&format!("imp_impact_{}_1", b + 1), (diff * 14.0 * k).clamp(-60.0, 60.0));
        }
        p.set_enum("imp_mode", "Stereo");
    }

    if mods.width {
        p.chain.push(K::StereoWidth);
        p.set_bool("img_on", true);
        p.set("img_bands", 4.0);
        for (i, f) in BAND_SPLITS.iter().enumerate() {
            p.set(&format!("img_x{}", i + 1), *f);
        }
        p.set_enum("img_xtype", "Hybrid");
        p.set("img_amount", 100.0);
        let mut narrowing = false;
        for b in 0..4 {
            let diff = target.width_db[b] - m.width_db[b];
            let mut w = (diff * 6.0 * k).clamp(-50.0, 60.0);
            // A narrow low end stays narrow
            if b == 0 && m.width_db[0] < -25.0 && w > 0.0 {
                w = 0.0;
            }
            narrowing |= w < -15.0;
            p.set(&format!("img_width_{}_1", b + 1), w);
        }
        p.set_bool("img_rec", narrowing);
        p.set_bool("img_stz", false);
        p.set_enum("img_mode", "Stereo");
    }

    if mods.maximizer {
        p.chain.push(K::Maximizer);
        p.set_bool("max_on", true);
        p.set_enum("max_mode", if s.intensity >= 4 { "Multiband" } else { "Adaptive II" });
        let ceiling = if s.destination == 0 { -0.1 } else { s.output_level.min(-0.1) };
        p.set("max_ceiling", ceiling);
        p.set_bool("max_tp", s.destination == 1 || s.true_peak);
        // Every dB past the ceiling turns into about 0.7 dB of loudness once limited
        let headroom = target_loudness(s, target) - m.loudness;
        let gain = (headroom / 0.75).clamp(0.0, 24.0);
        p.base_gain = gain;
        p.set("max_gain", gain);
        p.set("max_char", [4.0, 3.5, 3.0, 2.5, 2.0][(s.intensity as usize).min(4)]);
        p.set_bool("max_clip", s.intensity >= 3);
        p.set("max_clipamt", 30.0 * k);
        p.set("max_upward", if s.intensity >= 3 { 2.0 * k } else { 0.0 });
    }
    p
}

/// The loudness the plan aims for.
pub fn target_loudness(s: &NavigatorState, target: &Target) -> f32 {
    if s.loudness.is_finite() && s.loudness < 0.0 {
        s.loudness
    } else {
        target.loudness
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_reads_width_and_loudness() {
        let sr = 48_000.0;
        let n = 48_000 * 4;
        let mut rng = nucleon_dsp::util::Rng::new(1);
        let (mut l, mut r) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for i in 0..n {
            let mono = 0.2 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin();
            let side = 0.05 * rng.bipolar();
            l.push(mono + side);
            r.push(mono - side);
        }
        let m = analyze(&l, &r, sr);
        assert_eq!(m.tonal.len(), 31);
        // The highs are all side (noise), the 220 Hz band mostly mid
        assert!(m.width_db[3] > m.width_db[1], "{:?}", m.width_db);
        assert!(m.loudness < -5.0 && m.loudness > -30.0, "{}", m.loudness);
    }

    #[test]
    fn plan_builds_a_chain() {
        let m = Measured { tonal: vec![0.0; 31], width_db: [-20.0, -12.0, -9.0, -8.0], crest_db: [5.0; 4], loudness: -18.0, vocal_balance: Some(-2.0) };
        let t = genres()[1].clone();
        let p = plan(&m, &t, &NavigatorState::default());
        assert!(p.chain.contains(&crate::params::ModuleKind::Maximizer));
        assert!(p.base_gain > 5.0, "{}", p.base_gain);
        assert!(p.values.iter().any(|(id, _)| id == "reb_gain"));
    }
}
