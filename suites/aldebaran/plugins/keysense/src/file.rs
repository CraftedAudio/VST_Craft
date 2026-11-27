//! File mode: decodes a whole audio file (WAV, AIFF, FLAC or MP3), mixes it to mono and
//! analyzes it for key, tuning and tempo. Runs on a thread of its own.

use crate::params::Detected;
use craft_tune::beat::TempoAnalyzer;
use craft_tune::songkey::{Decimator, KeyAnalyzer};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The file types File mode opens.
pub const EXTENSIONS: &[&str] = &["wav", "wave", "aif", "aiff", "aifc", "flac", "mp3"];

pub fn supported(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Analyzes a file. `progress` gets 0..1 as it goes; `cancel` stops it.
pub fn analyze(path: &Path, progress: &dyn Fn(f32), cancel: &AtomicBool) -> Result<Detected, String> {
    let mut analyzers: Option<(KeyAnalyzer, TempoAnalyzer)> = None;
    decode(path, progress, cancel, &mut |rate, mono| {
        let (key, tempo) = analyzers.get_or_insert_with(|| (KeyAnalyzer::new(rate), TempoAnalyzer::new(rate)));
        key.push(mono);
        tempo.push(mono);
    })?;
    let (key, tempo) = analyzers.ok_or("The file contains no audio")?;
    let found = key.result().ok_or("No notes found in the file (is it silent?)")?;
    let bpm = tempo.result();
    progress(1.0);
    Ok(Detected::from_song(&found, bpm))
}

/// Decodes a file, mixed to mono at the analysis rate, passing it on block by block with the
/// rate. `progress` goes up to 0.95.
pub fn decode(path: &Path, progress: &dyn Fn(f32), cancel: &AtomicBool, out: &mut dyn FnMut(f32, &[f32])) -> Result<(), String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).map_err(|e| format!("Couldn't open the file: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|_| "Not a WAV, AIFF, FLAC or MP3 file".to_owned())?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("The file has no audio")?;
    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44_100) as f32;
    let total = track.codec_params.n_frames;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|_| "The file's audio format isn't supported".to_owned())?;

    let mut decimator = Decimator::new(sample_rate);
    let rate = decimator.rate();
    let mut mono = Vec::with_capacity(8192);
    let mut frames_read = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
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
                let mut b = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                b.copy_interleaved_ref(decoded);
                mono.clear();
                for frame in b.samples().chunks(channels) {
                    let m = frame.iter().sum::<f32>() / channels as f32;
                    if let Some(y) = decimator.push(m) {
                        mono.push(y);
                    }
                }
                frames_read += (b.samples().len() / channels) as u64;
                if !mono.is_empty() {
                    out(rate, &mono);
                }
                if let Some(n) = total.filter(|&n| n > 0) {
                    progress((frames_read as f32 / n as f32).min(1.0) * 0.95);
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if frames_read == 0 {
        return Err("The file contains no audio".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn a_wav_file_is_analyzed() {
        // Two bars a chord, G major: G B D, C E G, D F# A, G B D
        let rate = 44_100u32;
        let chords: [&[i32]; 4] = [&[55, 59, 62], &[60, 64, 67], &[62, 66, 69], &[55, 59, 62]];
        let mut samples = Vec::new();
        for _ in 0..2 {
            for chord in chords {
                for i in 0..rate as usize {
                    let t = i as f32 / rate as f32;
                    let env = (t * 100.0).min(1.0) * (-t * 1.2).exp();
                    let v: f32 = chord.iter().map(|&n| {
                        let f = 440.0 * ((n as f32 - 69.0) / 12.0).exp2();
                        (1..=5).map(|h| (std::f32::consts::TAU * f * h as f32 * t).sin() * 0.6f32.powi(h - 1)).sum::<f32>()
                    }).sum();
                    samples.push(0.08 * env * v);
                }
            }
        }
        let dir = std::env::temp_dir().join(format!("keysense-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("g major.wav");
        let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for s in &samples {
            let v = (s * 32767.0) as i16;
            w.write_sample(v).unwrap();
            w.write_sample(v).unwrap();
        }
        w.finalize().unwrap();
        let last = std::sync::Mutex::new(0.0f32);
        let d = analyze(&path, &|p| *last.lock().unwrap() = p, &AtomicBool::new(false)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((d.root, d.minor), (7, false), "{d:?}");
        assert!((d.a4 - 440.0).abs() < 1.0);
        assert_eq!(*last.lock().unwrap(), 1.0);
    }

    /// Tempo research: decodes the files listed in `KS_DUMP_LIST` (one per line) to raw f32 at
    /// the analysis rate (the first value is the rate) in `KS_DUMP_DIR`. Short loops are
    /// repeated out to 40 seconds. Read by craft_tune's `beat` research test.
    #[test]
    #[ignore]
    fn dump_for_tempo_research() {
        let list = std::fs::read_to_string(std::env::var("KS_DUMP_LIST").unwrap()).unwrap();
        let dir = PathBuf::from(std::env::var("KS_DUMP_DIR").unwrap());
        for (n, line) in list.lines().map(str::trim).filter(|l| !l.is_empty()).enumerate() {
            let (mut rate, mut audio) = (0.0, Vec::new());
            let result = decode(Path::new(line), &|_| {}, &AtomicBool::new(false), &mut |r, m| {
                rate = r;
                audio.extend_from_slice(m);
            });
            if let Err(e) = result {
                std::fs::write(dir.join(format!("{n:02}.err")), format!("{line}: {e}")).unwrap();
                continue;
            }
            let one = audio.clone();
            while !one.is_empty() && (audio.len() as f32) < 40.0 * rate {
                audio.extend_from_slice(&one);
            }
            let mut bytes = rate.to_le_bytes().to_vec();
            audio.iter().for_each(|v| bytes.extend_from_slice(&v.to_le_bytes()));
            std::fs::write(dir.join(format!("{n:02}.f32")), bytes).unwrap();
        }
    }

    #[test]
    fn only_audio_files_are_taken() {
        assert!(supported(Path::new("Mix.WAV")));
        assert!(supported(Path::new("a/b/song.mp3")));
        assert!(supported(Path::new("x.aiff")));
        assert!(!supported(Path::new("notes.txt")));
        assert!(!supported(Path::new("noext")));
    }
}
