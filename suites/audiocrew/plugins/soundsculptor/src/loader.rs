//! The loader: builds what the audio thread asks for (big buffers, noises, impulse responses)
//! on a background thread, and the user's own noise and reverb files.
//!
//! User files live in `Documents/Audio Crew/SoundSculptor/User Noises` and `User Reverbs`, one
//! level of subfolders deep. A source is a built-in name, or `user:` and the file's path
//! relative to its folder (presets store only that path).

use crate::params::SculptParams;
use audiocrew_dsp::sculpt::compile::hash_str;
use audiocrew_dsp::sculpt::engine::noise_tag;
use audiocrew_dsp::sculpt::fx::echo::EchoBuffers;
use audiocrew_dsp::sculpt::fx::noise::NoiseBuf;
use audiocrew_dsp::sculpt::fx::reverb::{self, ir_tag, ReverbIr, ReverbUnit};
use audiocrew_dsp::sculpt::fx::time::TimeBuffers;
use audiocrew_dsp::sculpt::patch::{Kind, Patch};
use audiocrew_dsp::sculpt::shared::{req, Display, Resources};
use audiocrew_dsp::sculpt::{irgen, noisegen};
use craft_dsp::convolution::ConvolverIr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, RwLock};

pub const DEFAULT_NOISE: &str = "Tape Hiss";
pub const DEFAULT_REVERB: &str = "Concert Hall";
pub const USER_PREFIX: &str = "user:";

/// A stereo impulse response, shared between cache and users.
type StereoIr = Arc<[Vec<f32>; 2]>;

pub enum Task {
    /// Requests (bits of [`req`]).
    Load(u32),
}

/// Everything the loader needs.
pub struct Loader {
    pub params: Arc<SculptParams>,
    pub patch: Arc<RwLock<Patch>>,
    pub res: Arc<Resources>,
    pub display: Arc<Display>,
    /// Responses before Decay/Size/Gated, by source and sample rate.
    cache: Mutex<HashMap<(String, u32), StereoIr>>,
}

impl Loader {
    pub fn new(params: Arc<SculptParams>, patch: Arc<RwLock<Patch>>, res: Arc<Resources>, display: Arc<Display>) -> Self {
        Self { params, patch, res, display, cache: Mutex::new(HashMap::new()) }
    }

    pub fn run(&self, task: Task) {
        let Task::Load(bits) = task;
        self.res.collect_garbage();
        let sr = self.display.sample_rate.load(Ordering::Relaxed);
        if bits & req::TIME != 0 {
            let b = Box::new(TimeBuffers::new(sr));
            if let Ok(mut s) = self.res.time.lock() {
                *s = Some(b);
            }
        }
        if bits & req::ECHO != 0 {
            let b = Box::new(EchoBuffers::new(sr));
            if let Ok(mut s) = self.res.echo.lock() {
                *s = Some(b);
            }
        }
        for band in 0..3 {
            if bits & (req::NOISE << band) != 0 {
                let source = self.source(Kind::Noise, band);
                let tag = noise_tag(hash_str(&source), sr);
                let data = load_noise(&source, sr).unwrap_or_else(|| (noisegen::generate(DEFAULT_NOISE, sr).unwrap_or_default(), sr));
                let buf = Box::new(NoiseBuf { data: data.0, sr: data.1, tag });
                if let Ok(mut s) = self.res.noise[band].lock() {
                    *s = Some(buf);
                }
            }
            if bits & (req::UNIT << band) != 0 {
                let u = Box::new(ReverbUnit::new(sr));
                if let Ok(mut s) = self.res.unit[band].lock() {
                    *s = Some(u);
                }
            }
            if bits & (req::IR << band) != 0 {
                let source = self.source(Kind::Reverb, band);
                let set = self.params.reverb_settings();
                let tag = ir_tag(hash_str(&source), &set, sr);
                let base = self.base_ir(&source, sr);
                let layout = reverb::layout(sr);
                let shaped = irgen::shape(&base, set.decay, set.size, set.gated, sr, layout.max_len());
                let ir = Box::new(ReverbIr { ir: [Some(Box::new(ConvolverIr::new(&shaped[0], &layout))), Some(Box::new(ConvolverIr::new(&shaped[1], &layout)))], tag });
                if let Ok(mut s) = self.res.ir[band].lock() {
                    *s = Some(ir);
                }
            }
        }
        self.res.pending.fetch_and(!bits, Ordering::Relaxed);
    }

    /// The source of a band ("" means the module's default).
    fn source(&self, kind: Kind, band: usize) -> String {
        self.patch.read().ok().map(|p| p.module(kind).bands[band].source.clone()).unwrap_or_default()
    }

    fn base_ir(&self, source: &str, sr: f32) -> StereoIr {
        let key = (source.to_string(), sr as u32);
        if let Some(ir) = self.cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
            return ir;
        }
        let ir = Arc::new(load_ir(source, sr).unwrap_or_else(|| irgen::generate(DEFAULT_REVERB, sr).unwrap_or_default()));
        if let Ok(mut c) = self.cache.lock() {
            if c.len() > 16 {
                c.clear();
            }
            c.insert(key, ir.clone());
        }
        ir
    }
}

/// `Documents/Audio Crew/SoundSculptor/<name>`.
pub fn user_dir(name: &str) -> Option<PathBuf> {
    craft_gui::presets::plugin_dir(crate::factory::PLUGIN).map(|d| d.join(name))
}

pub fn noise_dir() -> Option<PathBuf> {
    user_dir("User Noises")
}

pub fn reverb_dir() -> Option<PathBuf> {
    user_dir("User Reverbs")
}

/// The user's files: (subfolder or "", [(name, source)]), one level of subfolders deep.
pub fn list_user(dir: Option<PathBuf>, exts: &[&str]) -> Vec<(String, Vec<(String, String)>)> {
    let Some(dir) = dir else { return Vec::new() };
    let mut out = Vec::new();
    let files = |d: &Path, rel: &str| -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_file())
            .filter(|e| e.path().extension().and_then(|x| x.to_str()).is_some_and(|x| exts.iter().any(|y| x.eq_ignore_ascii_case(y))))
            .map(|e| {
                let name = e.path().file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                let file = e.file_name().to_string_lossy().to_string();
                let rel_path = if rel.is_empty() { file } else { format!("{rel}/{file}") };
                (name, format!("{USER_PREFIX}{rel_path}"))
            })
            .take(10_000)
            .collect();
        v.sort();
        v
    };
    let top = files(&dir, "");
    if !top.is_empty() {
        out.push((String::new(), top));
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subs.sort();
    for s in subs {
        let name = s.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let f = files(&s, &name);
        if !f.is_empty() {
            out.push((name, f));
        }
    }
    out
}

/// The display name of a source.
pub fn source_name(source: &str, default: &str) -> String {
    if source.is_empty() {
        return default.to_string();
    }
    match source.strip_prefix(USER_PREFIX) {
        Some(rel) => Path::new(rel).file_stem().and_then(|s| s.to_str()).unwrap_or(rel).to_string(),
        None => source.to_string(),
    }
}

/// Whether a user source's file is missing.
pub fn missing(source: &str, dir: Option<PathBuf>) -> bool {
    match (source.strip_prefix(USER_PREFIX), dir) {
        (Some(rel), Some(d)) => !d.join(rel).is_file(),
        (Some(_), None) => true,
        _ => false,
    }
}

/// Reads a WAV file as stereo f32 at its own rate. At most `max_s` seconds.
pub fn read_wav(path: &Path, max_s: f32) -> Option<([Vec<f32>; 2], f32)> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 200 * 1024 * 1024 {
        return None;
    }
    let mut r = hound::WavReader::open(path).ok()?;
    let spec = r.spec();
    let ch = spec.channels.max(1) as usize;
    let max = (max_s * spec.sample_rate as f32) as usize * ch;
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().take(max).filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample.max(1) - 1)) as f32;
            r.samples::<i32>().take(max).filter_map(Result::ok).map(|v| v as f32 * scale).collect()
        }
    };
    let frames = samples.len() / ch;
    if frames < 4 {
        return None;
    }
    let mut out = [Vec::with_capacity(frames), Vec::with_capacity(frames)];
    for f in 0..frames {
        let l = samples[f * ch];
        let r = if ch > 1 { samples[f * ch + 1] } else { l };
        out[0].push(l);
        out[1].push(r);
    }
    Some((out, spec.sample_rate as f32))
}

fn resample(x: &[f32], from: f32, to: f32) -> Vec<f32> {
    if (from - to).abs() < 0.5 {
        return x.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let n = (x.len() as f64 / ratio) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * ratio;
            let k = p as usize;
            let f = (p - k as f64) as f32;
            let a = x.get(k).copied().unwrap_or(0.0);
            let b = x.get(k + 1).copied().unwrap_or(0.0);
            a + (b - a) * f
        })
        .collect()
}

/// A noise: built in, or the user's file (played at its own rate).
pub fn load_noise(source: &str, sr: f32) -> Option<([Vec<f32>; 2], f32)> {
    let name = if source.is_empty() { DEFAULT_NOISE } else { source };
    match name.strip_prefix(USER_PREFIX) {
        Some(rel) => read_wav(&noise_dir()?.join(rel), 120.0),
        None => noisegen::generate(name, sr).map(|d| (d, sr)),
    }
}

/// An impulse response at the project's rate: built in, or the user's file.
pub fn load_ir(source: &str, sr: f32) -> Option<[Vec<f32>; 2]> {
    let name = if source.is_empty() { DEFAULT_REVERB } else { source };
    match name.strip_prefix(USER_PREFIX) {
        Some(rel) => {
            let (mut ir, rate) = read_wav(&reverb_dir()?.join(rel), reverb::MAX_SECONDS)?;
            for c in &mut ir {
                *c = resample(c, rate, sr);
            }
            // Leading silence would only add delay
            let start = ir[0].iter().zip(&ir[1]).position(|(a, b)| a.abs().max(b.abs()) > 1e-4).unwrap_or(0);
            for c in &mut ir {
                c.drain(..start.min(c.len()));
            }
            irgen::normalize(&mut ir);
            Some(ir)
        }
        None => irgen::generate(name, sr),
    }
}

/// Opens a folder in the file manager, creating it first.
pub fn open_folder(dir: Option<PathBuf>) {
    if let Some(d) = dir {
        let _ = std::fs::create_dir_all(&d);
        craft_gui::presets::open_folder(&d);
    }
}
