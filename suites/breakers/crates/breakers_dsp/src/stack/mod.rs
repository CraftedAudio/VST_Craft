//! The Session Series vocal aligner: lines takes (doubles, harmonies, backing vocals) up with a
//! reference take in time and pitch.
//!
//! Everything here works off-line on whole takes, one frame every 5 ms:
//!
//! - [`analysis`]: level, pitch, a mel spectrum and vocal activity of a take, and the noise
//!   reduction applied to a reference before matching
//! - [`align`]: matches a take against a reference (dynamic time warping in a band around the
//!   take's position) and gives the offset of the take at every frame
//! - [`warp`]: turns that offset into the source position played at every frame, scaled by the
//!   time tightness, with bypassed stretches and sync markers, and kept free of extreme stretches
//! - [`pitch`]: the pitch correction that pulls the take toward the reference, by the pitch
//!   tightness (optionally leaving vibrato alone), plus transpose and formant
//! - [`render`]: plays the take back along the source map (waveform-similarity overlap-add, or a
//!   phase-locked phase vocoder), then shifts its pitch and formants (pitch-synchronous
//!   overlap-add)

pub mod align;
pub mod analysis;
pub mod pitch;
pub mod render;
pub mod warp;

/// Frames per second of the analysis (one every 5 ms).
pub const FRAME_RATE: f32 = 200.0;

/// Samples per analysis frame at a sample rate.
pub fn hop_for(sample_rate: f32) -> usize {
    (sample_rate / FRAME_RATE).round().max(1.0) as usize
}

/// Linear interpolation into a per-frame curve at a fractional frame, holding the ends.
pub fn at_frame(curve: &[f32], frame: f32) -> f32 {
    if curve.is_empty() {
        return 0.0;
    }
    let last = curve.len() - 1;
    if frame <= 0.0 {
        return curve[0];
    }
    let i = frame.floor() as usize;
    if i >= last {
        return curve[last];
    }
    let f = frame - i as f32;
    curve[i] + (curve[i + 1] - curve[i]) * f
}

#[cfg(test)]
mod tests {
    use super::analysis::tests::{phrase, SR};
    use super::analysis::Features;
    use super::*;

    /// Where each note starts (seconds): the first frame of each active run.
    fn onsets(x: &[f32]) -> Vec<f32> {
        let f = Features::analyze(x, SR);
        (1..f.frames()).filter(|&k| f.active[k] && !f.active[k - 1]).map(|k| k as f32 / FRAME_RATE).collect()
    }

    /// Timing of the whole chain on four minutes (run with --ignored --nocapture, release).
    #[test]
    #[ignore]
    fn four_minutes() {
        let reps = 80;
        let one = |delay: f32, stretch: f32| -> Vec<f32> {
            let p = phrase(delay, stretch, 0.0, 3.0);
            (0..reps).flat_map(|_| p.iter().copied()).collect()
        };
        let (reference, take) = (one(0.2, 1.0), one(0.25, 1.04));
        let t = std::time::Instant::now();
        let (fr, ft) = (Features::analyze(&reference, SR), Features::analyze(&take, SR));
        let analyzed = t.elapsed();
        let a = align::align(&fr, &ft);
        let offset = warp::smooth_offset(&a);
        let aligned = t.elapsed();
        let n = offset.len();
        let src = warp::source_map(&offset, &vec![1.0; n], &[]);
        let take_f0 = pitch::take_f0_out(&ft.f0, &src);
        let cents = pitch::correction(&pitch::PitchInput { reference_f0: &fr.f0, take_f0: &take_f0, tightness: &vec![1.0; n], ignore_vibrato: false });
        let job = render::Job { take: &take, sample_rate: SR, hop: hop_for(SR), src: &src, algorithm_b: &vec![false; n], cents: &cents, formant: &vec![0.0; n], f0: &take_f0, from: 0, to: take.len() };
        let _ = render::render(&job, &|| false);
        eprintln!("{} s of audio: analysis (two takes) {:?}, alignment {:?}, render {:?}", take.len() as f32 / SR, analyzed, aligned - analyzed, t.elapsed() - aligned);
    }

    #[test]
    fn a_late_dragging_take_lands_on_the_reference() {
        let reference = phrase(0.2, 1.0, 0.0, 3.5);
        let take = phrase(0.26, 1.06, -20.0, 3.5);
        let (fr, ft) = (Features::analyze(&reference, SR), Features::analyze(&take, SR));
        let a = align::align(&fr, &ft);
        let offset = warp::smooth_offset(&a);
        let n = offset.len();
        let src = warp::source_map(&offset, &vec![1.0; n], &[]);
        let take_f0 = pitch::take_f0_out(&ft.f0, &src);
        let cents = pitch::correction(&pitch::PitchInput { reference_f0: &fr.f0, take_f0: &take_f0, tightness: &vec![1.0; n], ignore_vibrato: false });
        let job = render::Job { take: &take, sample_rate: SR, hop: hop_for(SR), src: &src, algorithm_b: &vec![false; n], cents: &cents, formant: &vec![0.0; n], f0: &take_f0, from: 0, to: take.len() };
        let out = render::render(&job, &|| false);
        let (want, got, before) = (onsets(&reference), onsets(&out), onsets(&take));
        assert_eq!(want.len(), got.len(), "{want:?} {got:?}");
        for ((w, g), b) in want.iter().zip(&got).zip(&before) {
            assert!((w - g).abs() <= 0.015, "onset {w} came out at {g} (was {b})");
        }
        // The 20 cents flat take is in tune now: 0.5 s in is the middle of the first note
        let mut yin = craft_dsp::pitch::Yin::new(SR, 70.0, 1000.0);
        let mut f = 0.0;
        for &v in &out[(0.35 * SR) as usize..(0.6 * SR) as usize] {
            if let Some(d) = yin.push(v) {
                f = d.freq.unwrap_or(0.0);
            }
        }
        assert!((f / 196.0 - 1.0).abs() < 0.004, "{f}");
    }
}
