//! Captured audio: a take on the host's timeline, stored in chunks (stretches of digital silence
//! take no memory), with a map of which blocks have been captured. Also its capture file (a
//! mono 32-bit float WAV), the waveform peaks the editor draws, and the rendered (aligned) audio
//! the audio thread plays.

use std::path::Path;

/// Coverage is tracked in blocks of this many samples.
pub const BLOCK: usize = 1024;
const CHUNK: usize = 1 << 16;

#[derive(Default)]
pub struct Take {
    chunks: Vec<Option<Box<[f32]>>>,
    covered: Vec<bool>,
    pub rate: f32,
}

impl Take {
    pub fn new(rate: f32) -> Self {
        Self { chunks: Vec::new(), covered: Vec::new(), rate }
    }

    pub fn is_empty(&self) -> bool {
        !self.covered.iter().any(|c| *c)
    }

    /// Writes samples at timeline position `pos`. Returns true when anything differed from what
    /// was stored (or the stretch wasn't captured before).
    pub fn write(&mut self, pos: usize, data: &[f32]) -> bool {
        let mut changed = false;
        let end = pos + data.len();
        let blocks = end.div_ceil(BLOCK);
        if self.covered.len() < blocks {
            self.covered.resize(blocks, false);
        }
        for c in &mut self.covered[pos / BLOCK..blocks] {
            if !*c {
                *c = true;
                changed = true;
            }
        }
        for (i, v) in data.iter().enumerate() {
            let t = pos + i;
            let (c, k) = (t / CHUNK, t % CHUNK);
            if c >= self.chunks.len() {
                if *v == 0.0 {
                    continue;
                }
                self.chunks.resize_with(c + 1, || None);
            }
            match &mut self.chunks[c] {
                Some(chunk) => {
                    if (chunk[k] - v).abs() > 1e-6 {
                        changed = true;
                    }
                    chunk[k] = *v;
                }
                None if *v == 0.0 => {}
                slot @ None => {
                    let mut chunk = vec![0.0f32; CHUNK].into_boxed_slice();
                    chunk[k] = *v;
                    *slot = Some(chunk);
                    changed = true;
                }
            }
        }
        changed
    }

    #[inline]
    pub fn get(&self, t: usize) -> f32 {
        match self.chunks.get(t / CHUNK) {
            Some(Some(c)) => c[t % CHUNK],
            _ => 0.0,
        }
    }

    pub fn coverage(&self) -> &[bool] {
        &self.covered
    }

    /// The first and last captured sample (end exclusive).
    pub fn extent(&self) -> Option<(usize, usize)> {
        let first = self.covered.iter().position(|c| *c)?;
        let last = self.covered.iter().rposition(|c| *c)?;
        Some((first * BLOCK, (last + 1) * BLOCK))
    }

    /// Samples `0..end` in one vector.
    pub fn to_vec(&self, end: usize) -> Vec<f32> {
        let mut out = vec![0.0; end];
        for (c, chunk) in self.chunks.iter().enumerate() {
            if let Some(chunk) = chunk {
                let start = c * CHUNK;
                if start >= end {
                    break;
                }
                let n = CHUNK.min(end - start);
                out[start..start + n].copy_from_slice(&chunk[..n]);
            }
        }
        out
    }

    /// Writes the captured stretch to a WAV file; returns the sample it starts at.
    pub fn save(&self, path: &Path) -> Result<usize, String> {
        let (start, end) = self.extent().ok_or("nothing captured")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let spec = hound::WavSpec { channels: 1, sample_rate: self.rate.round() as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
        // Write to a temporary name first, so a crash never leaves half a file under the real one
        let tmp = path.with_extension("wav.part");
        let mut w = hound::WavWriter::create(&tmp, spec).map_err(|e| e.to_string())?;
        for t in start..end {
            w.write_sample(self.get(t)).map_err(|e| e.to_string())?;
        }
        w.finalize().map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
        Ok(start)
    }

    /// Loads a capture file whose first sample sits at `start_s` seconds, converted to `rate`.
    pub fn load(path: &Path, start_s: f64, rate: f32) -> Result<Self, String> {
        let mut r = hound::WavReader::open(path).map_err(|e| e.to_string())?;
        let spec = r.spec();
        let channels = spec.channels.max(1) as usize;
        let raw: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap_or(0.0)).collect(),
            hound::SampleFormat::Int => {
                let scale = 1.0 / (1u64 << (spec.bits_per_sample.max(1) - 1)) as f32;
                r.samples::<i32>().map(|s| s.unwrap_or(0) as f32 * scale).collect()
            }
        };
        let mono: Vec<f32> = raw.chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32).collect();
        let data = resample(&mono, spec.sample_rate as f32, rate);
        let mut take = Take::new(rate);
        let start = (start_s * rate as f64).round().max(0.0) as usize;
        take.write(start, &data);
        Ok(take)
    }
}

/// Linear-interpolation sample rate conversion (only used when a project moves to another rate).
fn resample(x: &[f32], from: f32, to: f32) -> Vec<f32> {
    if (from - to).abs() < 0.5 || x.is_empty() {
        return x.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let n = (x.len() as f64 / ratio).floor() as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * ratio;
            let k = p.floor() as usize;
            let f = (p - k as f64) as f32;
            let a = x[k.min(x.len() - 1)];
            let b = x[(k + 1).min(x.len() - 1)];
            a + (b - a) * f
        })
        .collect()
}

/// Waveform peaks for drawing: min and max per 128 samples, and per 4096.
pub struct Peaks {
    pub start: usize,
    pub len: usize,
    fine: Vec<(f32, f32)>,
    coarse: Vec<(f32, f32)>,
}

const FINE: usize = 128;
const COARSE: usize = 4096;

impl Peaks {
    /// Peaks of `data`, whose first sample sits at timeline sample `start`.
    pub fn new(data: &[f32], start: usize) -> Self {
        let mm = |c: &[f32]| c.iter().fold((0.0f32, 0.0f32), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        let fine: Vec<(f32, f32)> = data.chunks(FINE).map(mm).collect();
        let coarse = fine.chunks(COARSE / FINE).map(|c| c.iter().fold((0.0f32, 0.0f32), |(lo, hi), v| (lo.min(v.0), hi.max(v.1)))).collect();
        Self { start, len: data.len(), fine, coarse }
    }

    /// Min and max over timeline samples `a..b`.
    pub fn range(&self, a: f64, b: f64) -> (f32, f32) {
        let a = (a - self.start as f64).max(0.0);
        let b = (b - self.start as f64).min(self.len as f64);
        if b <= a {
            return (0.0, 0.0);
        }
        let (list, step) = if b - a >= (2 * COARSE) as f64 { (&self.coarse, COARSE) } else { (&self.fine, FINE) };
        let (i0, i1) = ((a / step as f64) as usize, ((b / step as f64).ceil() as usize).max((a / step as f64) as usize + 1));
        list[i0.min(list.len())..i1.min(list.len())].iter().fold((0.0f32, 0.0f32), |(lo, hi), v| (lo.min(v.0), hi.max(v.1)))
    }
}

/// An aligned take ready to play: samples from `start`, and which blocks of the timeline were
/// captured (elsewhere the track's own input plays).
pub struct Rendered {
    pub start: usize,
    pub data: Vec<f32>,
    pub covered: Vec<bool>,
}

impl Rendered {
    #[inline]
    pub fn sample(&self, t: usize) -> Option<f32> {
        if !self.covered.get(t / BLOCK).copied().unwrap_or(false) {
            return None;
        }
        Some(t.checked_sub(self.start).and_then(|i| self.data.get(i)).copied().unwrap_or(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_and_reports_changes() {
        let mut t = Take::new(48_000.0);
        assert!(t.is_empty());
        let data: Vec<f32> = (0..3000).map(|i| (i as f32 * 0.01).sin()).collect();
        assert!(t.write(2048, &data));
        assert!(!t.write(2048, &data), "the same audio again is no change");
        assert!(t.coverage()[3] && !t.coverage()[0]);
        assert_eq!(t.extent(), Some((2048, 5120)));
        assert_eq!(t.get(2050), data[2]);
        // Silence far away takes no memory
        assert!(t.write(10_000_000, &[0.0; 2048]));
        assert_eq!(t.chunks.iter().filter(|c| c.is_some()).count(), 1);
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("s_stack_test_{}", std::process::id()));
        let path = dir.join("take.wav");
        let mut t = Take::new(48_000.0);
        let data: Vec<f32> = (0..4096).map(|i| (i as f32 * 0.02).sin() * 0.5).collect();
        t.write(4096, &data);
        let start = t.save(&path).unwrap();
        assert_eq!(start, 4096);
        let back = Take::load(&path, start as f64 / 48_000.0, 48_000.0).unwrap();
        assert!((back.get(4096 + 100) - data[100]).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(dir);
    }
}
