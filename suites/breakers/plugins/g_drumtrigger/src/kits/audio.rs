//! Decoding the kits' sample files (WAV and FLAC, any channel count) and writing the converted
//! hits as WAV.

use std::io::Cursor;
use std::path::Path;

/// Decoded audio: one buffer per channel.
pub struct Audio {
    pub rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl Audio {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, |c| c.len())
    }
}

/// Longest part of a file kept (seconds): long cymbal tails are cut with a fade.
pub const MAX_SECONDS: f32 = 20.0;

/// Decodes a WAV or FLAC file held in memory (`name` gives the format by its extension).
pub fn decode(bytes: &[u8], name: &str) -> Result<Audio, String> {
    let lower = name.to_lowercase();
    if lower.ends_with(".flac") {
        decode_flac(bytes).map_err(|e| format!("{name}: {e}"))
    } else {
        // Some kits' WAV headers are unusual (odd fmt chunk sizes): read those by hand
        decode_wav(bytes).or_else(|e| decode_wav_lenient(bytes).ok_or(e)).map_err(|e| format!("{name}: {e}"))
    }
}

/// Reads PCM (8 to 32-bit) and 32-bit float WAV data from the `fmt ` and `data` chunks,
/// whatever else the header holds.
fn decode_wav_lenient(b: &[u8]) -> Option<Audio> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |i: usize| b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let u32_at = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let mut pos = 12;
    let mut fmt: Option<(u16, usize, u32, usize)> = None;
    let mut fmt_body: &[u8] = &[];
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= b.len() {
        let id = &b[pos..pos + 4];
        let size = u32_at(pos + 4)? as usize;
        let body = pos + 8;
        let end = (body + size).min(b.len());
        if id == b"fmt " && size >= 16 {
            fmt_body = &b[body..end];
            let mut tag = u16_at(body)?;
            let ch = u16_at(body + 2)? as usize;
            let rate = u32_at(body + 4)?;
            let bits = u16_at(body + 14)? as usize;
            // WAVE_FORMAT_EXTENSIBLE: the real format is in the sub-format GUID
            if tag == 0xFFFE && size >= 26 {
                tag = u16_at(body + 24)?;
            }
            fmt = Some((tag, ch.max(1), rate, bits));
        } else if id == b"data" {
            data = Some(&b[body..end]);
        }
        pos = body + size + (size & 1);
    }
    let ((tag, ch, rate, bits), data) = (fmt?, data?);
    if matches!(tag, 0x674F..=0x6751 | 0x676F..=0x6771) {
        return decode_vorbis_wav(fmt_body, data);
    }
    let bytes = bits.div_ceil(8);
    if bytes == 0 {
        return None;
    }
    let frames = (data.len() / (bytes * ch)).min((MAX_SECONDS * rate as f32) as usize);
    let mut out = vec![Vec::with_capacity(frames); ch];
    for f in 0..frames {
        for (c, o) in out.iter_mut().enumerate() {
            let i = (f * ch + c) * bytes;
            let s = &data[i..i + bytes];
            let v = match (tag, bytes) {
                (3, 4) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                (1, 1) => (s[0] as f32 - 128.0) / 128.0,
                (1, 2) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32_768.0,
                (1, 3) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
                (1, 4) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
                _ => return None,
            };
            o.push(v);
        }
    }
    Some(Audio { rate, channels: out })
}

fn decode_wav(bytes: &[u8]) -> Result<Audio, String> {
    let mut r = hound::WavReader::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let spec = r.spec();
    let ch = spec.channels.max(1) as usize;
    let max = (MAX_SECONDS * spec.sample_rate as f32) as usize * ch;
    let data: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().take(max).collect::<Result<_, _>>().map_err(|e| e.to_string())?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample.clamp(8, 32) - 1)) as f32;
            r.samples::<i32>().take(max).map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>().map_err(|e| e.to_string())?
        }
    };
    Ok(Audio { rate: spec.sample_rate, channels: deinterleave(&data, ch) })
}

/// Ogg Vorbis held in a WAV file (format tags 0x674F and up, common in sample packs): the Ogg
/// pages sit in the `data` chunk, and in some modes the header pages sit in the `fmt ` chunk's
/// extension. The pages are joined into one Ogg stream and decoded.
fn decode_vorbis_wav(fmt_body: &[u8], data: &[u8]) -> Option<Audio> {
    fn ogg_from(s: &[u8]) -> &[u8] {
        s.windows(4).position(|w| w == b"OggS").map_or(&[], |i| &s[i..])
    }
    let pages = ogg_from(data);
    // A data chunk that starts its own stream (begin-of-stream flag) needs no headers from fmt
    let mut stream = if pages.get(5).is_some_and(|t| t & 2 != 0) { Vec::new() } else { ogg_from(fmt_body.get(18..).unwrap_or(&[])).to_vec() };
    stream.extend_from_slice(pages);
    let stream = first_ogg_stream(&stream);
    let mut r = lewton::inside_ogg::OggStreamReader::new(Cursor::new(stream)).ok()?;
    let rate = r.ident_hdr.audio_sample_rate;
    let ch = (r.ident_hdr.audio_channels as usize).max(1);
    let max = (MAX_SECONDS * rate as f32) as usize;
    let mut out = vec![Vec::new(); ch];
    // A damaged final page ends the decode but keeps what was read
    while let Ok(Some(pkt)) = r.read_dec_packet_generic::<lewton::samples::InterleavedSamples<f32>>() {
        for (i, v) in pkt.samples.into_iter().enumerate() {
            out[i % ch].push(v);
        }
        if out[0].len() >= max {
            break;
        }
    }
    for c in out.iter_mut() {
        c.truncate(max);
    }
    (!out[0].is_empty()).then_some(Audio { rate, channels: out })
}

/// Keeps the pages of the first logical Ogg stream: some files multiplex a second (non-audio)
/// stream in, which the decoder can't follow. Stops at the first damaged page.
fn first_ogg_stream(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut serial = None;
    let mut pos = 0;
    while pos + 27 <= b.len() && &b[pos..pos + 4] == b"OggS" {
        let segs = b[pos + 26] as usize;
        let Some(table) = b.get(pos + 27..pos + 27 + segs) else { break };
        let end = pos + 27 + segs + table.iter().map(|&s| s as usize).sum::<usize>();
        if end > b.len() {
            break;
        }
        let ser = &b[pos + 14..pos + 18];
        if *serial.get_or_insert(ser) == ser {
            out.extend_from_slice(&b[pos..end]);
        }
        pos = end;
    }
    out
}

fn decode_flac(bytes: &[u8]) -> Result<Audio, String> {
    let mut r = claxon::FlacReader::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let info = r.streaminfo();
    let ch = info.channels.max(1) as usize;
    let scale = 1.0 / (1u64 << (info.bits_per_sample.clamp(8, 32) - 1)) as f32;
    let max = (MAX_SECONDS * info.sample_rate as f32) as usize * ch;
    let data: Vec<f32> = r.samples().take(max).map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    Ok(Audio { rate: info.sample_rate, channels: deinterleave(&data, ch) })
}

fn deinterleave(data: &[f32], ch: usize) -> Vec<Vec<f32>> {
    let frames = data.len() / ch;
    (0..ch).map(|c| (0..frames).map(|i| data[i * ch + c]).collect()).collect()
}

/// A stereo mix being built from sources.
pub struct Mix {
    pub rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl Mix {
    pub fn new(rate: u32) -> Self {
        Self { rate, left: Vec::new(), right: Vec::new() }
    }

    /// Adds a mono signal at a gain (dB) and pan (-1 left .. 1 right, constant power).
    pub fn add_mono(&mut self, x: &[f32], gain_db: f32, pan: f32) {
        let g = db(gain_db);
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        let (gl, gr) = (a.cos() * std::f32::consts::SQRT_2 * g, a.sin() * std::f32::consts::SQRT_2 * g);
        self.grow(x.len());
        for (i, v) in x.iter().enumerate() {
            self.left[i] += v * gl;
            self.right[i] += v * gr;
        }
    }

    /// Adds a stereo pair at a gain (dB).
    pub fn add_stereo(&mut self, l: &[f32], r: &[f32], gain_db: f32) {
        let g = db(gain_db);
        self.grow(l.len().max(r.len()));
        for (i, v) in l.iter().enumerate() {
            self.left[i] += v * g;
        }
        for (i, v) in r.iter().enumerate() {
            self.right[i] += v * g;
        }
    }

    /// Adds a decoded file: mono files are centred, the first two channels of others are used.
    pub fn add_audio(&mut self, a: &Audio, gain_db: f32) {
        match a.channels.len() {
            0 => {}
            1 => self.add_mono(&a.channels[0], gain_db, 0.0),
            _ => self.add_stereo(&a.channels[0], &a.channels[1], gain_db),
        }
    }

    fn grow(&mut self, n: usize) {
        if self.left.len() < n {
            self.left.resize(n, 0.0);
            self.right.resize(n, 0.0);
        }
    }

    pub fn is_silent(&self) -> bool {
        self.left.iter().chain(self.right.iter()).all(|v| v.abs() < 1e-6)
    }
}

pub fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

/// RMS over the first `seconds` (the attack), for choosing mics and checking polarity.
pub fn attack_rms(x: &[f32], rate: u32, seconds: f32) -> f32 {
    let n = ((seconds * rate as f32) as usize).clamp(1, x.len().max(1)).min(x.len());
    if n == 0 {
        return 0.0;
    }
    (x[..n].iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt()
}

/// The correlation of two signals over their first `seconds` (-1..1).
pub fn correlation(a: &[f32], b: &[f32], rate: u32, seconds: f32) -> f32 {
    let n = ((seconds * rate as f32) as usize).min(a.len()).min(b.len());
    let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..n {
        ab += a[i] as f64 * b[i] as f64;
        aa += a[i] as f64 * a[i] as f64;
        bb += b[i] as f64 * b[i] as f64;
    }
    if aa <= 0.0 || bb <= 0.0 {
        0.0
    } else {
        (ab / (aa * bb).sqrt()) as f32
    }
}

/// Writes a stereo (or mono when both sides match) 32-bit float WAV, trailing silence cut.
pub fn write_wav(path: &Path, rate: u32, left: &[f32], right: &[f32]) -> Result<(), String> {
    write_wav_as(path, rate, left, right, false)
}

/// As [`write_wav`], as 24-bit integers when `int24` (the signal must be within full scale).
pub fn write_wav_as(path: &Path, rate: u32, left: &[f32], right: &[f32], int24: bool) -> Result<(), String> {
    let n = left.len().max(right.len());
    let get = |c: &[f32], i: usize| c.get(i).copied().unwrap_or(0.0);
    // Cut the silent end (below -100 dB), keeping a few milliseconds
    let mut end = n;
    while end > 0 && get(left, end - 1).abs() < 1e-5 && get(right, end - 1).abs() < 1e-5 {
        end -= 1;
    }
    let end = (end + (rate as usize / 200)).min(n).max(1);
    let mono = (0..end).all(|i| (get(left, i) - get(right, i)).abs() < 1e-7);
    let spec = if int24 {
        hound::WavSpec { channels: if mono { 1 } else { 2 }, sample_rate: rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int }
    } else {
        hound::WavSpec { channels: if mono { 1 } else { 2 }, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float }
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut put = |v: f32| -> Result<(), String> {
        if int24 {
            w.write_sample((v.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32).map_err(|e| e.to_string())
        } else {
            w.write_sample(v).map_err(|e| e.to_string())
        }
    };
    for i in 0..end {
        put(get(left, i))?;
        if !mono {
            put(get(right, i))?;
        }
    }
    w.finalize().map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip_and_mono_detection() {
        let dir = std::env::temp_dir().join(format!("gdt_audio_{}", std::process::id()));
        let x: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let p = dir.join("m.wav");
        write_wav(&p, 48_000, &x, &x).unwrap();
        let a = decode(&std::fs::read(&p).unwrap(), "m.wav").unwrap();
        assert_eq!(a.channels.len(), 1);
        assert!((a.channels[0][100] - x[100]).abs() < 1e-6);
        let mut m = Mix::new(48_000);
        m.add_mono(&x, 0.0, -1.0);
        write_wav(&p, 48_000, &m.left, &m.right).unwrap();
        let a = decode(&std::fs::read(&p).unwrap(), "m.wav").unwrap();
        assert_eq!(a.channels.len(), 2);
        assert!(a.channels[1].iter().all(|v| v.abs() < 1e-6));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
