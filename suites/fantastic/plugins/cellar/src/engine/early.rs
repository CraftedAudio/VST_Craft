//! Predelay, input diffusion and early reflections.

/// A delay line with a fractional, gliding read position (linear interpolation).
pub struct FracDelay {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
    delay: f32,
    glide: f32,
}

impl FracDelay {
    pub fn new(max_samples: usize, glide_samples: f32) -> Self {
        let cap = (max_samples + 4).next_power_of_two();
        Self {
            buf: vec![0.0; cap],
            mask: cap - 1,
            pos: 0,
            delay: 0.0,
            glide: 1.0 / glide_samples.max(1.0),
        }
    }

    pub fn reset(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
    }

    pub fn write(&mut self, x: f32) {
        self.pos = self.pos.wrapping_add(1);
        self.buf[self.pos & self.mask] = x;
    }

    /// Reads `delay` samples back (0 = the sample just written).
    #[inline]
    pub fn read(&self, delay: f32) -> f32 {
        let delay = delay.clamp(0.0, (self.mask - 2) as f32);
        let whole = delay.floor();
        let t = delay - whole;
        let i = self.pos.wrapping_sub(whole as usize);
        let a = self.buf[i & self.mask];
        let b = self.buf[i.wrapping_sub(1) & self.mask];
        a + (b - a) * t
    }

    /// Writes `x` and returns the output at a delay that glides towards `target`.
    #[inline]
    pub fn process(&mut self, x: f32, target: f32) -> f32 {
        self.write(x);
        self.delay += (target - self.delay) * self.glide;
        self.read(self.delay)
    }
}

/// Schroeder allpass with a fixed length.
struct Allpass {
    buf: Vec<f32>,
    pos: usize,
}

impl Allpass {
    #[inline]
    fn process(&mut self, x: f32, g: f32) -> f32 {
        let d = self.buf[self.pos];
        let v = x - g * d;
        self.buf[self.pos] = v;
        self.pos = (self.pos + 1) % self.buf.len();
        d + g * v
    }
}

/// Four allpasses in series smear transients into a dense wash before the delay network.
pub struct Diffuser {
    stages: Vec<Allpass>,
}

impl Diffuser {
    /// `offset` varies the lengths so the two channels decorrelate.
    pub fn new(sample_rate: f32, offset: f32) -> Self {
        let stages = [4.77f32, 3.59, 12.73, 9.31]
            .iter()
            .map(|ms| Allpass {
                buf: vec![0.0; ((ms + offset) / 1000.0 * sample_rate).max(1.0) as usize],
                pos: 0,
            })
            .collect();
        Self { stages }
    }

    pub fn reset(&mut self) {
        for s in &mut self.stages {
            s.buf.iter_mut().for_each(|v| *v = 0.0);
        }
    }

    #[inline]
    pub fn process(&mut self, mut x: f32, g: f32) -> f32 {
        for s in &mut self.stages {
            x = s.process(x, g);
        }
        x
    }
}

/// Reflection pattern: (time as a fraction of the span, gain, from the opposite channel).
const PATTERN: [(f32, f32, bool); 12] = [
    (0.043, 0.90, false),
    (0.097, -0.78, true),
    (0.152, 0.70, false),
    (0.211, 0.62, true),
    (0.274, -0.55, false),
    (0.338, 0.50, false),
    (0.401, -0.44, true),
    (0.487, 0.38, false),
    (0.566, 0.33, true),
    (0.671, -0.28, false),
    (0.802, 0.23, true),
    (1.000, 0.18, false),
];

pub struct EarlyReflections {
    delay: [FracDelay; 2],
    span: f32,
    target_span: f32,
    glide: f32,
    lp: [f32; 2],
    lp_coef: f32,
}

impl EarlyReflections {
    pub fn new(sample_rate: f32) -> Self {
        let max = (0.2 * sample_rate) as usize;
        Self {
            delay: [FracDelay::new(max, 1.0), FracDelay::new(max, 1.0)],
            span: 0.02 * sample_rate,
            target_span: 0.02 * sample_rate,
            glide: 1.0 / (0.2 * sample_rate),
            lp: [0.0; 2],
            lp_coef: 0.5,
        }
    }

    pub fn reset(&mut self) {
        self.delay.iter_mut().for_each(FracDelay::reset);
        self.lp = [0.0; 2];
    }

    /// `span` is the time of the last reflection in samples; `lp_coef` the one-pole lowpass
    /// coefficient that darkens them.
    pub fn set(&mut self, span: f32, lp_coef: f32) {
        self.target_span = span;
        self.lp_coef = lp_coef;
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.span += (self.target_span - self.span) * self.glide;
        self.delay[0].write(x[0]);
        self.delay[1].write(x[1]);
        let mut out = [0.0f32; 2];
        for (c, o) in out.iter_mut().enumerate() {
            for (k, &(t, g, cross)) in PATTERN.iter().enumerate() {
                // The channels use slightly different times
                let time = t * self.span * if c == 0 { 1.0 } else { 1.0 + 0.031 * (k % 3) as f32 };
                let src = if cross { 1 - c } else { c };
                *o += g * self.delay[src].read(time);
            }
            self.lp[c] += (*o - self.lp[c]) * self.lp_coef;
            *o = self.lp[c] * 0.35;
        }
        out
    }
}
