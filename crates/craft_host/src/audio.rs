//! WAV reading and writing for the offline host. Everything inside the host and the analysis is
//! kept as `f32` channel slices; only the edges speak WAV.

use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

#[derive(Debug, Clone)]
pub struct AudioFile {
    pub sample_rate: f32,
    pub channels: Vec<Vec<f32>>,
}

impl AudioFile {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }
}

fn wav_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

pub fn read_wav(path: &Path) -> Result<AudioFile, String> {
    let mut reader = WavReader::open(path).map_err(|error| wav_error(path, error))?;
    let spec = reader.spec();
    if spec.channels == 0 {
        return Err(wav_error(path, "the WAV file has no channels"));
    }
    let num_channels = spec.channels as usize;
    let mut channels: Vec<Vec<f32>> = vec![Vec::new(); num_channels];

    match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Float, 32) => {
            for (index, sample) in reader.samples::<f32>().enumerate() {
                let sample = sample.map_err(|error| wav_error(path, error))?;
                channels[index % num_channels].push(sample);
            }
        }
        (SampleFormat::Int, bits) => {
            let scale = 1.0f32 / (1u64 << (bits.saturating_sub(1))) as f32;
            match bits {
                8 => {
                    for (index, sample) in reader.samples::<i8>().enumerate() {
                        let sample = sample.map_err(|error| wav_error(path, error))?;
                        channels[index % num_channels].push(sample as f32 * scale);
                    }
                }
                16 => {
                    for (index, sample) in reader.samples::<i16>().enumerate() {
                        let sample = sample.map_err(|error| wav_error(path, error))?;
                        channels[index % num_channels].push(sample as f32 * scale);
                    }
                }
                24 | 32 => {
                    for (index, sample) in reader.samples::<i32>().enumerate() {
                        let sample = sample.map_err(|error| wav_error(path, error))?;
                        channels[index % num_channels].push(sample as f32 * scale);
                    }
                }
                other => {
                    return Err(wav_error(
                        path,
                        format!("unsupported integer WAV bit depth {other}"),
                    ))
                }
            }
        }
        (format, bits) => {
            return Err(wav_error(
                path,
                format!("unsupported WAV sample format {format:?} with {bits} bits"),
            ))
        }
    }

    if channels[0].is_empty() {
        return Err(wav_error(path, "the WAV file has no audio frames"));
    }

    Ok(AudioFile {
        sample_rate: spec.sample_rate as f32,
        channels,
    })
}

pub fn write_wav(path: &Path, channels: &[Vec<f32>], sample_rate: f32) -> Result<(), String> {
    if channels.is_empty() {
        return Err("cannot write a WAV file without audio channels".to_string());
    }
    let frames = channels[0].len();
    if channels.iter().any(|channel| channel.len() != frames) {
        return Err("cannot write a WAV file with channels of different lengths".to_string());
    }
    if channels.len() > u16::MAX as usize {
        return Err("too many channels for a WAV file".to_string());
    }

    let spec = WavSpec {
        channels: channels.len() as u16,
        sample_rate: sample_rate.round().max(1.0) as u32,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut writer = WavWriter::create(path, spec).map_err(|error| wav_error(path, error))?;
    for frame in 0..frames {
        for channel in channels {
            writer
                .write_sample(channel[frame])
                .map_err(|error| wav_error(path, error))?;
        }
    }
    writer.finalize().map_err(|error| wav_error(path, error))
}
