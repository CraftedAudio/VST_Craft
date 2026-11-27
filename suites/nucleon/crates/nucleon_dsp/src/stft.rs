//! Short-time Fourier transform processing: analysis, a per-frame callback that changes the
//! spectra, and overlap-add resynthesis.
//!
//! Frames are `n` samples long and hop by `n / 4`. Analysis and synthesis both use a square-root
//! periodic Hann window, so with the spectra left alone the output is exactly the input, delayed
//! by `n` samples. All buffers are allocated up front: processing never allocates.

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f32::consts::PI;
use std::sync::Arc;

pub struct Stft {
    n: usize,
    hop: usize,
    channels: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    scale: f32,
    input: Vec<Vec<f32>>,
    acc: Vec<Vec<f32>>,
    out: Vec<Vec<f32>>,
    in_pos: usize,
    count: usize,
    frame: Vec<f32>,
    spectra: Vec<Vec<Complex32>>,
    scratch_fwd: Vec<Complex32>,
    scratch_inv: Vec<Complex32>,
}

impl Stft {
    /// `n` must be a power of two of at least 64.
    pub fn new(n: usize, channels: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 64);
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(n);
        let inv = planner.plan_fft_inverse(n);
        let window: Vec<f32> = (0..n).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos()).sqrt()).collect();
        let hop = n / 4;
        let channels = channels.max(1);
        Self {
            n,
            hop,
            channels,
            scratch_fwd: fwd.make_scratch_vec(),
            scratch_inv: inv.make_scratch_vec(),
            fwd,
            inv,
            window,
            // The inverse FFT is unnormalized (1/n), and four overlapping Hann windows sum to 2
            scale: 1.0 / (n as f32 * 2.0),
            input: vec![vec![0.0; n]; channels],
            acc: vec![vec![0.0; n]; channels],
            out: vec![vec![0.0; hop]; channels],
            in_pos: 0,
            count: 0,
            frame: vec![0.0; n],
            spectra: vec![vec![Complex32::default(); n / 2 + 1]; channels],
        }
    }

    /// The frame size for a sample rate: `base` at 44.1/48 kHz, doubled per doubling of the rate.
    pub fn size_for(base: usize, sample_rate: f32) -> usize {
        let factor = (sample_rate / 48_000.0).max(0.5);
        let n = (base as f32 * factor).round() as usize;
        n.next_power_of_two().max(64)
    }

    pub fn n(&self) -> usize {
        self.n
    }

    pub fn hop(&self) -> usize {
        self.hop
    }

    pub fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Delay from input to output in samples.
    pub fn latency(&self) -> usize {
        self.n
    }

    pub fn bin_hz(&self, sample_rate: f32) -> f32 {
        sample_rate / self.n as f32
    }

    pub fn reset(&mut self) {
        for c in 0..self.channels {
            self.input[c].fill(0.0);
            self.acc[c].fill(0.0);
            self.out[c].fill(0.0);
        }
        self.in_pos = 0;
        self.count = 0;
    }

    /// Processes a block in place (`io` holds one slice per channel, all the same length).
    /// `frame` is called once per hop with the spectra of all channels, to modify in place.
    pub fn process<F: FnMut(&mut [Vec<Complex32>])>(&mut self, io: &mut [&mut [f32]], mut frame: F) {
        let len = io.first().map_or(0, |c| c.len());
        let chans = io.len().min(self.channels);
        for i in 0..len {
            for (c, ch) in io.iter_mut().enumerate().take(chans) {
                let x = ch[i];
                ch[i] = self.out[c][self.count];
                self.input[c][self.in_pos] = x;
            }
            self.in_pos = (self.in_pos + 1) % self.n;
            self.count += 1;
            if self.count == self.hop {
                self.count = 0;
                self.run_frame(chans, &mut frame);
            }
        }
    }

    fn run_frame<F: FnMut(&mut [Vec<Complex32>])>(&mut self, chans: usize, frame: &mut F) {
        let n = self.n;
        for c in 0..chans {
            // Oldest sample first: the write position is the oldest entry of the ring
            for i in 0..n {
                self.frame[i] = self.input[c][(self.in_pos + i) % n] * self.window[i];
            }
            let _ = self.fwd.process_with_scratch(&mut self.frame, &mut self.spectra[c], &mut self.scratch_fwd);
        }
        frame(&mut self.spectra[..chans]);
        for c in 0..chans {
            let spec = &mut self.spectra[c];
            spec[0].im = 0.0;
            spec[n / 2].im = 0.0;
            let _ = self.inv.process_with_scratch(spec, &mut self.frame, &mut self.scratch_inv);
            let acc = &mut self.acc[c];
            for i in 0..n {
                acc[i] += self.frame[i] * self.window[i] * self.scale;
            }
            self.out[c].copy_from_slice(&acc[..self.hop]);
            acc.copy_within(self.hop.., 0);
            acc[n - self.hop..].fill(0.0);
        }
    }
}

/// Power of a bin.
#[inline]
pub fn power(c: Complex32) -> f32 {
    c.re * c.re + c.im * c.im
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_with_latency_n() {
        let mut s = Stft::new(256, 2);
        let total = 4000;
        let input: Vec<f32> = (0..total).map(|i| ((i * 7919) % 1000) as f32 / 500.0 - 1.0).collect();
        let mut l = input.clone();
        let mut r: Vec<f32> = input.iter().map(|v| -v).collect();
        // Odd block sizes on purpose
        let mut start = 0;
        while start < total {
            let end = (start + 37).min(total);
            let (a, b) = (&mut l[start..end], &mut r[start..end]);
            s.process(&mut [a, b], |_| {});
            start = end;
        }
        let lat = s.latency();
        for i in lat + 300..total {
            assert!((l[i] - input[i - lat]).abs() < 1e-4, "{i}: {} vs {}", l[i], input[i - lat]);
            assert!((r[i] + input[i - lat]).abs() < 1e-4);
        }
    }

    #[test]
    fn zeroing_bins_removes_a_tone() {
        let sr = 48_000.0;
        let mut s = Stft::new(1024, 1);
        let bin_hz = s.bin_hz(sr);
        let n = 20_000;
        let mut x: Vec<f32> = (0..n).map(|i| (2.0 * PI * 3000.0 * i as f32 / sr).sin()).collect();
        s.process(&mut [&mut x[..]], |spec| {
            for (k, b) in spec[0].iter_mut().enumerate() {
                if (k as f32 * bin_hz - 3000.0).abs() < 400.0 {
                    *b = Complex32::default();
                }
            }
        });
        let tail = &x[n - 4000..];
        let rms = (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt();
        assert!(rms < 0.01, "{rms}");
    }
}
