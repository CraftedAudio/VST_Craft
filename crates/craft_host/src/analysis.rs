//! Measurements over plain `f32` channel data: levels, loudness, true peak, latency helpers,
//! file comparisons and impulse-response spectra.

use std::path::Path;

use craft_dsp::loudness::LoudnessAnalyzer;
use craft_dsp::truepeak::TruePeakDetector;
use realfft::RealFftPlanner;
use serde::Serialize;

fn db_amplitude(value: f32) -> Option<f32> {
    if value.is_finite() && value > 0.0 {
        Some(20.0 * value.log10())
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelStats {
    pub peak: f32,
    pub peak_dbfs: Option<f32>,
    pub rms: f32,
    pub rms_dbfs: Option<f32>,
    pub true_peak: f32,
    pub true_peak_dbtp: Option<f32>,
    pub dc_offset: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioStats {
    pub frames: usize,
    pub channels: usize,
    pub sample_rate: f32,
    pub peak: f32,
    pub peak_dbfs: Option<f32>,
    pub rms: f32,
    pub rms_dbfs: Option<f32>,
    pub true_peak: f32,
    pub true_peak_dbtp: Option<f32>,
    pub loudness_integrated_lufs: Option<f32>,
    pub loudness_range_lu: Option<f32>,
    pub dc_offset_max_abs: f32,
    pub samples_above_full_scale: usize,
    pub non_finite_samples: usize,
    pub per_channel: Vec<ChannelStats>,
}

fn loudness(
    channels: &[Vec<f32>],
    sample_rate: f32,
    non_finite: usize,
) -> (Option<f32>, Option<f32>) {
    let channel_count = channels.len();
    let frames = channels.first().map_or(0, Vec::len);
    // LoudnessAnalyzer follows BS.1770 for stereo/mono. For surround layouts we leave the
    // field empty rather than reporting the first two channels as if they were the whole mix.
    if non_finite > 0
        || channel_count == 0
        || channel_count > 2
        || (frames as f32) < sample_rate * 0.4
    {
        return (None, None);
    }
    let mut analyzer = LoudnessAnalyzer::new(sample_rate as f64);
    let second = channels.get(1);
    for (frame, &first_sample) in channels[0].iter().enumerate().take(frames) {
        let mut values = [0.0f32; 2];
        values[0] = first_sample;
        if let Some(second) = second {
            values[1] = second[frame];
        }
        let _ = analyzer.push(&values[..channel_count]);
    }
    if analyzer.integrated <= -149.0 {
        (None, None)
    } else {
        (Some(analyzer.integrated), Some(analyzer.range))
    }
}

pub fn analyze_channels(channels: &[Vec<f32>], sample_rate: f32) -> AudioStats {
    let frames = channels.first().map_or(0, Vec::len);
    let channel_count = channels.len();
    let mut non_finite_samples = 0usize;
    let mut samples_above_full_scale = 0usize;
    let mut total_energy = 0f64;
    let mut total_finite = 0u64;
    let mut overall_peak = 0f32;
    let mut overall_true_peak = 0f32;
    let mut dc_offset_max_abs = 0f32;
    let mut per_channel = Vec::with_capacity(channel_count);

    for data in channels {
        let mut peak = 0f32;
        let mut energy = 0f64;
        let mut finite = 0u64;
        let mut true_peak = 0f32;
        let mut dc_sum = 0f64;
        let mut detector = TruePeakDetector::default();
        for &sample in data {
            if !sample.is_finite() {
                non_finite_samples += 1;
                continue;
            }
            let absolute = sample.abs();
            peak = peak.max(absolute);
            if absolute > 1.0 {
                samples_above_full_scale += 1;
            }
            energy += sample as f64 * sample as f64;
            finite += 1;
            dc_sum += sample as f64;
            true_peak = true_peak.max(detector.process(sample));
        }
        let rms = if finite > 0 {
            (energy / finite as f64).sqrt() as f32
        } else {
            0.0
        };
        let dc_offset = if finite > 0 {
            (dc_sum / finite as f64).abs() as f32
        } else {
            0.0
        };
        overall_peak = overall_peak.max(peak);
        overall_true_peak = overall_true_peak.max(true_peak);
        dc_offset_max_abs = dc_offset_max_abs.max(dc_offset);
        total_energy += energy;
        total_finite += finite;
        per_channel.push(ChannelStats {
            peak,
            peak_dbfs: db_amplitude(peak),
            rms,
            rms_dbfs: db_amplitude(rms),
            true_peak,
            true_peak_dbtp: db_amplitude(true_peak),
            dc_offset,
        });
    }

    let rms = if total_finite > 0 {
        (total_energy / total_finite as f64).sqrt() as f32
    } else {
        0.0
    };
    let (loudness_integrated_lufs, loudness_range_lu) =
        loudness(channels, sample_rate, non_finite_samples);

    AudioStats {
        frames,
        channels: channel_count,
        sample_rate,
        peak: overall_peak,
        peak_dbfs: db_amplitude(overall_peak),
        rms,
        rms_dbfs: db_amplitude(rms),
        true_peak: overall_true_peak,
        true_peak_dbtp: db_amplitude(overall_true_peak),
        loudness_integrated_lufs,
        loudness_range_lu,
        dc_offset_max_abs,
        samples_above_full_scale,
        non_finite_samples,
        per_channel,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioComparison {
    pub first_frames: usize,
    pub second_frames: usize,
    pub channels: usize,
    pub max_abs_difference: Option<f32>,
    pub max_abs_difference_dbfs: Option<f32>,
    pub rms_difference: Option<f32>,
    pub rms_difference_dbfs: Option<f32>,
    pub bit_identical: bool,
    pub non_finite_differences: usize,
}

/// Compare two channel sets as if the shorter one were padded with silence. The caller is
/// expected to have checked that the channel counts and sample rates match.
pub fn compare_channels(first: &[Vec<f32>], second: &[Vec<f32>]) -> AudioComparison {
    let first_frames = first.first().map_or(0, Vec::len);
    let second_frames = second.first().map_or(0, Vec::len);
    let total_frames = first_frames.max(second_frames);
    let channels = first.len().max(second.len());
    let mut max_abs_difference = 0f32;
    let mut sum_sq = 0f64;
    let mut finite = 0u64;
    let mut non_finite_differences = 0usize;
    let mut bit_identical = first_frames == second_frames && first.len() == second.len();

    for channel in 0..channels {
        let first_channel = first.get(channel);
        let second_channel = second.get(channel);
        for frame in 0..total_frames {
            let a = first_channel.map_or(0.0, |values| values.get(frame).copied().unwrap_or(0.0));
            let b = second_channel.map_or(0.0, |values| values.get(frame).copied().unwrap_or(0.0));
            if bit_identical && a.to_bits() != b.to_bits() {
                bit_identical = false;
            }
            let difference = a - b;
            if !difference.is_finite() {
                non_finite_differences += 1;
                continue;
            }
            let absolute = difference.abs();
            max_abs_difference = max_abs_difference.max(absolute);
            sum_sq += difference as f64 * difference as f64;
            finite += 1;
        }
    }

    let rms_difference = if finite > 0 {
        Some((sum_sq / finite as f64).sqrt() as f32)
    } else if total_frames == 0 {
        Some(0.0)
    } else {
        None
    };
    let has_finite_difference = finite > 0 || total_frames == 0;
    AudioComparison {
        first_frames,
        second_frames,
        channels,
        max_abs_difference: has_finite_difference.then_some(max_abs_difference),
        max_abs_difference_dbfs: has_finite_difference
            .then(|| db_amplitude(max_abs_difference))
            .flatten(),
        rms_difference,
        rms_difference_dbfs: rms_difference.and_then(db_amplitude),
        bit_identical,
        non_finite_differences,
    }
}

/// Write the frequency response of an impulse response as CSV (one magnitude column per
/// channel). `input_amplitude` is the amplitude of the impulse fed into the plugin; it is divided
/// out so the result is the linear transfer gain. The transform is zero-padded to the next power
/// of two.
pub fn write_frequency_response_csv(
    path: &Path,
    channels: &[Vec<f32>],
    sample_rate: f32,
    input_amplitude: f32,
) -> Result<(), String> {
    if channels.is_empty() || channels[0].is_empty() {
        return Err("cannot measure a frequency response without captured audio".to_string());
    }
    if !(input_amplitude.is_finite() && input_amplitude != 0.0) {
        return Err("the frequency response needs a non-silent impulse signal".to_string());
    }
    let frames = channels[0].len();
    let fft_length = frames.max(1).next_power_of_two();
    let mut planner = RealFftPlanner::<f32>::new();
    let real_to_complex = planner.plan_fft_forward(fft_length);

    let mut magnitudes: Vec<Vec<f32>> = Vec::with_capacity(channels.len());
    for channel in channels {
        let mut input = vec![0.0f32; fft_length];
        input[..channel.len()].copy_from_slice(channel);
        let mut spectrum = real_to_complex.make_output_vec();
        real_to_complex
            .process(&mut input, &mut spectrum)
            .map_err(|error| format!("FFT failed: {error}"))?;
        magnitudes.push(
            spectrum
                .iter()
                .map(|value| value.norm() / input_amplitude.max(f32::MIN_POSITIVE))
                .collect(),
        );
    }

    let mut csv = String::new();
    csv.push_str("frequency_hz");
    for channel in 0..channels.len() {
        csv.push_str(&format!(",ch{channel}_db"));
    }
    csv.push('\n');
    for bin in 0..=fft_length / 2 {
        let frequency = bin as f32 * sample_rate / fft_length as f32;
        csv.push_str(&format!("{frequency:.4}"));
        for channel in &magnitudes {
            let magnitude = channel[bin];
            if magnitude > 0.0 {
                csv.push_str(&format!(",{:.6}", 20.0 * magnitude.log10()));
            } else {
                csv.push_str(",-inf");
            }
        }
        csv.push('\n');
    }
    std::fs::write(path, csv).map_err(|error| format!("{}: {error}", path.display()))
}

/// The largest absolute output sample (over all channels) and its index. Used to estimate the
/// latency from an impulse response when the plugin reports no latency.
pub fn peak_position(channels: &[Vec<f32>]) -> Option<(usize, f32)> {
    let mut best: Option<(usize, f32)> = None;
    for channel in channels {
        for (index, &sample) in channel.iter().enumerate() {
            if !sample.is_finite() {
                continue;
            }
            let absolute = sample.abs();
            if best.is_none_or(|(_, previous)| absolute > previous) {
                best = Some((index, absolute));
            }
        }
    }
    best
}

/// The first sample index at which any channel leaves silence (above a very small floor).
pub fn first_non_silent_position(channels: &[Vec<f32>]) -> Option<usize> {
    const FLOOR: f32 = 1e-7;
    let mut first: Option<usize> = None;
    for channel in channels {
        for (index, &sample) in channel.iter().enumerate() {
            if sample.is_finite() && sample.abs() > FLOOR {
                first = Some(first.map_or(index, |previous| previous.min(index)));
                break;
            }
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_find_peak_rms_and_non_finite() {
        let channels = vec![vec![0.5, -0.5, f32::NAN], vec![0.0, 0.0, 0.0]];
        let stats = analyze_channels(&channels, 48_000.0);
        assert_eq!(stats.frames, 3);
        assert_eq!(stats.channels, 2);
        assert_eq!(stats.non_finite_samples, 1);
        assert!((stats.peak - 0.5).abs() < 1e-6);
        assert!(stats.peak_dbfs.unwrap() < -6.0);
        assert!(stats.loudness_integrated_lufs.is_none());
    }

    #[test]
    fn compare_reports_exact_matches_and_padding() {
        let a = vec![vec![1.0, 0.0, 0.0]];
        let b = vec![vec![1.0, 0.0]];
        let same = compare_channels(&a, &a);
        assert!(same.bit_identical);
        assert_eq!(same.max_abs_difference, Some(0.0));
        let padded = compare_channels(&a, &b);
        assert!(!padded.bit_identical);
        assert_eq!(padded.max_abs_difference, Some(0.0));
        let different = compare_channels(&a, &[vec![0.5, 0.0, 0.0]]);
        assert_eq!(different.max_abs_difference, Some(0.5));
    }

    #[test]
    fn positions_find_the_impulse() {
        let channels = vec![vec![0.0, 0.0, 1.0, 0.0]];
        assert_eq!(first_non_silent_position(&channels), Some(2));
        assert_eq!(peak_position(&channels), Some((2, 1.0)));
    }
}
