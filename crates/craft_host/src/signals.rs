//! Deterministic test signals for the offline host. These are deliberately simple and
//! reproducible: the same command twice produces the same input.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalKind {
    Sine,
    Sweep,
    Impulse,
    Noise,
    Silence,
}

impl SignalKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "sine" => Some(Self::Sine),
            "sweep" => Some(Self::Sweep),
            "impulse" => Some(Self::Impulse),
            "noise" => Some(Self::Noise),
            "silence" => Some(Self::Silence),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Sine => "sine",
            Self::Sweep => "sweep",
            Self::Impulse => "impulse",
            Self::Noise => "noise",
            Self::Silence => "silence",
        }
    }
}

pub struct SignalRequest {
    pub kind: SignalKind,
    pub sample_rate: f32,
    pub channels: usize,
    pub frames: usize,
    pub amplitude: f32,
    pub frequency: f64,
    pub sweep_from: f64,
    pub sweep_to: f64,
    pub seed: u64,
}

fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x
}

fn noise_sample(state: &mut u64) -> f32 {
    let value = xorshift64(state).wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
    (value as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) as f32
}

/// Generate `frames` samples on `channels` channels. The impulse sits at sample 0; its response
/// index is therefore the measured latency directly.
pub fn generate(request: &SignalRequest) -> Result<Vec<Vec<f32>>, String> {
    if request.channels == 0 {
        return Ok(Vec::new());
    }
    let sample_rate = request.sample_rate as f64;
    let mut channels: Vec<Vec<f32>> = if request.kind == SignalKind::Silence {
        vec![vec![0.0; request.frames]; request.channels]
    } else {
        (0..request.channels)
            .map(|_| Vec::with_capacity(request.frames))
            .collect()
    };
    if request.kind == SignalKind::Silence {
        return Ok(channels);
    }

    match request.kind {
        SignalKind::Sine => {
            let omega = std::f64::consts::TAU * request.frequency / sample_rate;
            for channel in &mut channels {
                for frame in 0..request.frames {
                    channel.push((omega * frame as f64).sin() as f32 * request.amplitude);
                }
            }
        }
        SignalKind::Impulse => {
            for channel in &mut channels {
                channel.resize(request.frames, 0.0);
                channel[0] = request.amplitude;
            }
        }
        SignalKind::Sweep => {
            let duration = request.frames as f64 / sample_rate;
            let ratio = request.sweep_to / request.sweep_from;
            let log_ratio = ratio.ln();
            for channel in &mut channels {
                for frame in 0..request.frames {
                    let time = frame as f64 / sample_rate;
                    let phase = std::f64::consts::TAU * request.sweep_from * duration / log_ratio
                        * ((log_ratio * time / duration).exp() - 1.0);
                    channel.push(phase.sin() as f32 * request.amplitude);
                }
            }
        }
        SignalKind::Noise => {
            for (channel_index, channel) in channels.iter_mut().enumerate() {
                let mut state =
                    request.seed ^ 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(channel_index as u64 + 1);
                if state == 0 {
                    state = 0x9E37_79B9_7F4A_7C15;
                }
                for _ in 0..request.frames {
                    channel.push(noise_sample(&mut state) * request.amplitude);
                }
            }
        }
        SignalKind::Silence => unreachable!(),
    }

    Ok(channels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: SignalKind, frames: usize) -> SignalRequest {
        SignalRequest {
            kind,
            sample_rate: 48_000.0,
            channels: 2,
            frames,
            amplitude: 0.5,
            frequency: 1000.0,
            sweep_from: 20.0,
            sweep_to: 20_000.0,
            seed: 1,
        }
    }

    #[test]
    fn impulse_is_one_sample_at_zero() {
        let channels = generate(&request(SignalKind::Impulse, 16)).unwrap();
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0][0], 0.5);
        assert!(channels[0][1..].iter().all(|&sample| sample == 0.0));
    }

    #[test]
    fn noise_is_deterministic_and_scaled() {
        let first = generate(&request(SignalKind::Noise, 32)).unwrap();
        let second = generate(&request(SignalKind::Noise, 32)).unwrap();
        assert_eq!(first, second);
        assert!(first[0].iter().all(|sample| sample.abs() <= 0.5));
        assert_ne!(first[0], first[1]);
    }

    #[test]
    fn sweep_and_sine_stay_within_amplitude() {
        for kind in [SignalKind::Sine, SignalKind::Sweep] {
            let channels = generate(&request(kind, 4096)).unwrap();
            assert!(channels[0].iter().all(|sample| sample.abs() <= 0.5 + 1e-5));
        }
    }
}
