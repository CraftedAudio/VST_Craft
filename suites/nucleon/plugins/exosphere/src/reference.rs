//! Reference tracks: loading (WAV, AIFF, MP3, FLAC, AAC), analysis for the displays, and
//! looped playback on the audio thread.
//!
//! Files are decoded on a worker thread. The audio thread only reads the decoded audio while
//! holding a `try_lock` for one block, so it never allocates, frees or waits.

use atomic_float::AtomicF32;
use craft_dsp::loudness::LoudnessAnalyzer;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const MAX_REFERENCES: usize = 10;
const OVERVIEW: usize = 1200;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoopSegment {
    pub name: String,
    pub start: f32,
    pub end: f32,
}

/// A reference track as stored in the session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReferenceInfo {
    pub path: String,
    pub name: String,
    pub loops: Vec<LoopSegment>,
    /// The selected loop, or `None` for the whole track.
    pub selected_loop: Option<usize>,
}

/// Decoded audio plus what the displays need.
pub struct ReferenceAudio {
    pub sample_rate: f32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// (min, max) of the mono sum per overview column.
    pub overview: Vec<(f32, f32)>,
    /// Long-term spectrum on the eqfit grid (dB).
    pub spectrum: Vec<f32>,
    pub loudness: f32,
    pub segments: Vec<LoopSegment>,
}

impl ReferenceAudio {
    pub fn duration(&self) -> f32 {
        self.left.len() as f32 / self.sample_rate
    }
}

/// Decodes a file and analyzes it. Runs on a worker thread.
pub fn load(path: &Path) -> Result<ReferenceAudio, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("Unsupported file: {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("No audio track")?;
    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44_100) as f32;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Unsupported codec: {e}"))?;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let channels = spec.channels.count().max(1);
                let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                for frame in buf.samples().chunks(channels) {
                    left.push(frame[0]);
                    right.push(frame[if channels > 1 { 1 } else { 0 }]);
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if left.is_empty() {
        return Err("The file contains no audio".into());
    }
    Ok(analyze(sample_rate, left, right))
}

/// Overview, spectrum, loudness and automatic loop segments.
pub fn analyze(sample_rate: f32, left: Vec<f32>, right: Vec<f32>) -> ReferenceAudio {
    let n = left.len();
    let col = n.div_ceil(OVERVIEW).max(1);
    let overview = (0..n.div_ceil(col))
        .map(|c| {
            let (mut lo, mut hi) = (0.0f32, 0.0f32);
            for i in c * col..((c + 1) * col).min(n) {
                let m = (left[i] + right[i]) * 0.5;
                lo = lo.min(m);
                hi = hi.max(m);
            }
            (lo, hi)
        })
        .collect();

    let mut lufs = LoudnessAnalyzer::new(sample_rate as f64);
    // Short-term loudness per second, for the segments
    let mut per_second = Vec::new();
    let mut blocks = 0;
    for i in 0..n {
        // A loudness block is 100 ms: keep every tenth short-term value
        if lufs.push(&[left[i], right[i]]) {
            blocks += 1;
            if blocks % 10 == 0 {
                per_second.push(lufs.short_term);
            }
        }
    }

    let spectrum = average_spectrum(&left, &right, sample_rate);
    let segments = find_segments(&per_second, n as f32 / sample_rate);
    ReferenceAudio { sample_rate, left, right, overview, spectrum, loudness: lufs.integrated, segments }
}

/// Long-term average spectrum on the eqfit grid.
pub fn average_spectrum(left: &[f32], right: &[f32], sample_rate: f32) -> Vec<f32> {
    use realfft::RealFftPlanner;
    const SIZE: usize = 8192;
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(SIZE);
    let window: Vec<f32> = (0..SIZE).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / SIZE as f32).cos()).collect();
    let mut input = vec![0.0f32; SIZE];
    let mut out = fft.make_output_vec();
    let mut power = vec![0.0f32; SIZE / 2 + 1];
    let mut frames = 0;
    let mut pos = 0;
    while pos + SIZE <= left.len() {
        for i in 0..SIZE {
            input[i] = (left[pos + i] + right[pos + i]) * 0.5 * window[i];
        }
        if fft.process(&mut input, &mut out).is_ok() {
            for (p, c) in power.iter_mut().zip(&out) {
                *p += c.norm_sqr();
            }
            frames += 1;
        }
        pos += SIZE / 2;
    }
    if frames > 0 {
        power.iter_mut().for_each(|p| *p /= frames as f32);
    }
    craft_dsp::eqfit::power_to_grid(&power, sample_rate as f64, SIZE)
}

/// Splits a track into up to five loop segments where its loudness changes most.
fn find_segments(per_second: &[f32], duration: f32) -> Vec<LoopSegment> {
    let names = ["A", "B", "C", "D", "E"];
    let n = per_second.len();
    if n < 20 {
        return vec![LoopSegment { name: "A".into(), start: 0.0, end: duration }];
    }
    // Novelty: difference of the 4 s averages before and after each second
    let avg = |a: usize, b: usize| per_second[a..b].iter().sum::<f32>() / (b - a).max(1) as f32;
    let mut novelty: Vec<(usize, f32)> = (4..n - 4).map(|i| (i, (avg(i, i + 4) - avg(i - 4, i)).abs())).collect();
    novelty.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut cuts: Vec<usize> = Vec::new();
    for (i, _) in novelty {
        if cuts.iter().all(|&c| (c as i64 - i as i64).abs() >= 8) {
            cuts.push(i);
        }
        if cuts.len() == names.len() - 1 {
            break;
        }
    }
    cuts.sort_unstable();
    let mut bounds = vec![0.0];
    bounds.extend(cuts.iter().map(|&c| c as f32));
    bounds.push(duration);
    bounds
        .windows(2)
        .enumerate()
        .map(|(k, w)| LoopSegment { name: names[k].into(), start: w[0], end: w[1] })
        .collect()
}

/// Playback of the selected reference on the audio thread.
pub struct Player {
    /// The selected track. The audio thread only borrows it (under 	ry_lock); the editor swaps it.
    pub audio: Mutex<Option<Arc<ReferenceAudio>>>,
    /// Read position in source samples (f64 bits).
    pos: AtomicU64,
    pub loop_start: AtomicF32,
    pub loop_end: AtomicF32,
    pub gain_db: AtomicF32,
    /// Jump to the loop start on the next block.
    pub restart: AtomicBool,
    /// Current position in seconds (for the display).
    pub position_s: AtomicF32,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            audio: craft_dsp::sync::ready_mutex(None),
            pos: AtomicU64::new(0),
            loop_start: AtomicF32::new(0.0),
            loop_end: AtomicF32::new(0.0),
            gain_db: AtomicF32::new(0.0),
            restart: AtomicBool::new(true),
            position_s: AtomicF32::new(0.0),
        }
    }
}

impl Player {
    /// Replaces the output block with the reference. Returns false (leaving the block alone)
    /// when nothing is loaded or the audio is being swapped.
    pub fn render(&self, l: &mut [f32], r: &mut [f32], session_rate: f32) -> bool {
        let Ok(guard) = self.audio.try_lock() else { return false };
        let Some(a) = guard.as_ref() else { return false };
        let len = a.left.len();
        if len < 4 {
            return false;
        }
        let step = a.sample_rate as f64 / session_rate as f64;
        let start = (self.loop_start.load(Ordering::Relaxed).max(0.0) as f64 * a.sample_rate as f64).min(len as f64 - 2.0);
        let mut end = self.loop_end.load(Ordering::Relaxed) as f64 * a.sample_rate as f64;
        if end <= start + 1.0 || end > len as f64 - 2.0 {
            end = len as f64 - 2.0;
        }
        let mut pos = f64::from_bits(self.pos.load(Ordering::Relaxed));
        if self.restart.swap(false, Ordering::Relaxed) || pos < start || pos >= end {
            pos = start;
        }
        let g = 10f32.powf(self.gain_db.load(Ordering::Relaxed) / 20.0);
        let cubic = |v: &[f32], p: f64| {
            let i = p.floor() as usize;
            let t = (p - i as f64) as f32;
            let at = |k: isize| v[(i as isize + k).clamp(0, len as isize - 1) as usize];
            let (y0, y1, y2, y3) = (at(-1), at(0), at(1), at(2));
            let a0 = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
            let a1 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let a2 = -0.5 * y0 + 0.5 * y2;
            ((a0 * t + a1) * t + a2) * t + y1
        };
        for i in 0..l.len() {
            l[i] = cubic(&a.left, pos) * g;
            r[i] = cubic(&a.right, pos) * g;
            pos += step;
            if pos >= end {
                pos = start;
            }
        }
        self.pos.store(pos.to_bits(), Ordering::Relaxed);
        self.position_s.store((pos / a.sample_rate as f64) as f32, Ordering::Relaxed);
        true
    }
}

/// Loads a file on a worker thread; the result lands in `slot`.
pub fn load_async(path: std::path::PathBuf, slot: Arc<Mutex<Option<Result<(std::path::PathBuf, ReferenceAudio), String>>>>) {
    std::thread::spawn(move || {
        let result = load(&path).map(|a| (path.clone(), a));
        if let Ok(mut s) = slot.lock() {
            *s = Some(result);
        }
    });
}
