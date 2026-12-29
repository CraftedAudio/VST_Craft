//! The real-time tuner: detection, correction and pitch shifting for one or two channels.
//!
//! The detector (YIN, every 3 ms) reads the mono sum; the [`PitchTracker`] cleans its readings.
//! Every hop the tracked pitch *of the moment being output* (the latency back) goes through the
//! vibrato analysis and the corrector, which give the pitch the voice should come out at. Each
//! channel's PSOLA shifter then either sits exactly on that pitch (hard tuning) or scales the
//! voice's own cycles by the correction (so its natural detail survives).
//!
//! Every vocal range has its own detector and shifters (their window and look-ahead follow the
//! lowest pitch), all allocated up front so switching never allocates. Switching range, latency
//! mode or algorithm fades out, swaps and fades back in.
//!
//! Latency modes: **Live** builds the output only from what has been heard (no latency),
//! **Low** looks a couple of milliseconds ahead, **High Quality** looks far enough ahead that
//! every grain is centered on the moment it replaces (the cleanest shifting and formants).

use crate::correct::{Algorithm, CorrectSettings, Correction, Corrector};
use crate::detect::{KeyDetector, RangeDetector, VocalRange};
use crate::grid::Grid;
use crate::transition::{TransitionCorrector, TransitionSettings};
use crate::harmony::{Harmony, HarmonySettings, VoiceInfo, VOICES};
use crate::notes::{a4_for_detune, hz_to_midi, midi_to_hz, step_in_scale, Scale, Targets};
use crate::vibrato::{GenOut, GenSettings, Threshold, VibratoAnalyzer, VibratoGen};
use craft_dsp::pitch::Yin;
use craft_dsp::pitch_track::{PitchTracker, Track};
use craft_dsp::psola::{latency_with, Analysis, FormantShifter, Shift, Voice};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LatencyMode {
    Live,
    #[default]
    Low,
    High,
}

/// Time between pitch readings (seconds).
pub const HOP_S: f32 = 0.003;
/// The lowest formant factor the shifters allow (-12 semitones).
pub const FORMANT_MIN: f32 = 0.5;
/// Low Latency look-ahead at 48 kHz (samples): Modern and Classic.
const LOW_MODERN_48K: f32 = 112.0;
const LOW_CLASSIC_48K: f32 = 37.0;
const SWITCH_FADE_S: f32 = 0.006;
/// The output pitch glides this fast (seconds) so steps never click.
const GLIDE_S: f32 = 0.002;
/// Formant changes glide this fast (seconds).
const FORMANT_GLIDE_S: f32 = 0.015;
/// Samples of output-vibrato trace kept for the display.
pub const TRACE_LEN: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TunerSettings {
    pub range: VocalRange,
    pub latency: LatencyMode,
    pub correct: CorrectSettings,
    pub threshold: Threshold,
    /// Semitones (Modern only).
    pub transpose: f32,
    /// Formant shift in semitones (Modern only).
    pub formant: f32,
    /// Reference offset from A = 440 Hz (cents).
    pub detune_cents: f32,
    /// Pitch tracking: 0 choosy .. 1 relaxed.
    pub tracking: f32,
    pub vibrato_gen: GenSettings,
    /// Formants kept in place as the pitch moves (off: they move with it, like a tape sped up).
    pub formant_correction: bool,
    /// Transpose counts scale degrees of `scale_mask` (Conform to Scale) instead of semitones.
    pub conform: bool,
    pub scale_mask: u16,
    pub harmony: HarmonySettings,
}

impl Default for TunerSettings {
    fn default() -> Self {
        Self {
            range: VocalRange::AltoTenor,
            latency: LatencyMode::Low,
            correct: CorrectSettings::default(),
            threshold: Threshold::Wide,
            transpose: 0.0,
            formant: 0.0,
            detune_cents: 0.0,
            tracking: 0.5,
            vibrato_gen: GenSettings::default(),
            formant_correction: true,
            conform: false,
            scale_mask: 0xfff,
            harmony: HarmonySettings::default(),
        }
    }
}

/// A correction from outside (the graph editor) for the sample being output: the change from
/// the sung pitch and the formant shift (semitones). The tuner still detects and shifts.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct External {
    pub change: f32,
    pub formant: f32,
}

/// Shifter slots per range: Live, Low (Modern), Low (Classic), High Quality.
const SLOTS: usize = 4;

fn slot_for(s: &TunerSettings) -> usize {
    if s.correct.algorithm == Algorithm::Classic {
        return 2;
    }
    match s.latency {
        LatencyMode::Live => 0,
        LatencyMode::Low => 1,
        LatencyMode::High => 3,
    }
}

fn slot_latency(slot: usize, range: VocalRange, sr: f32) -> usize {
    match slot {
        0 => 0,
        1 => (LOW_MODERN_48K * sr / 48_000.0).round() as usize,
        2 => (LOW_CLASSIC_48K * sr / 48_000.0).round() as usize,
        _ => latency_with(max_period(range, sr), FORMANT_MIN),
    }
}

fn max_period(range: VocalRange, sr: f32) -> f32 {
    sr / range.hz().0 * 1.05
}

struct Shifter {
    analysis: Analysis,
    voice: Voice,
}

impl Shifter {
    fn new(sr: f32, range: VocalRange, slot: usize) -> Self {
        let analysis = Analysis::with_latency(sr, max_period(range, sr), slot_latency(slot, range, sr), FORMANT_MIN);
        let voice = Voice::new(&analysis);
        Self { analysis, voice }
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.voice.reset();
    }
}

/// A peaking filter (for the generated vibrato's brightness).
#[derive(Default, Clone, Copy)]
struct Peak {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Peak {
    fn set(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = std::f32::consts::TAU * freq / sr;
        let alpha = w.sin() / (2.0 * q);
        let cos = w.cos();
        let a0 = 1.0 + alpha / a;
        self.b = [(1.0 + alpha * a) / a0, -2.0 * cos / a0, (1.0 - alpha * a) / a0];
        self.a = [-2.0 * cos / a0, (1.0 - alpha / a) / a0];
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// What the display shows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Meters {
    /// The sung pitch of the moment being output (MIDI, in the detuned reference).
    pub detected: Option<f32>,
    /// The output pitch, transpose and generated vibrato included.
    pub output: Option<f32>,
    pub target: Option<i32>,
    /// The correction applied (cents; positive = raised).
    pub change_cents: f32,
    /// Detected vibrato depth (cents).
    pub vibrato_depth: f32,
}

pub struct Tuner {
    sr: f32,
    channels: usize,
    yins: Vec<Yin>,
    /// [channel][range][slot]
    shifters: Vec<Vec<Vec<Shifter>>>,
    tracker: PitchTracker,
    analyzer: VibratoAnalyzer,
    out_analyzer: VibratoAnalyzer,
    corrector: Corrector,
    gen: VibratoGen,
    range_detector: RangeDetector,
    range_yin: Yin,
    key_detector: KeyDetector,
    settings: TunerSettings,
    targets: Targets,
    /// The range and slot in use (they change once a switch has faded out).
    range: VocalRange,
    slot: usize,
    switch_gain: f32,
    t: u64,
    hop: usize,
    hop_pos: usize,
    correction: Correction,
    gen_out: GenOut,
    /// Glided output: exact pitch (MIDI) or relative change (semitones).
    glide: f32,
    /// The gliding formant shift (octaves) and how much the formants follow the pitch (0..1).
    formant_oct: f32,
    formant_follow: f32,
    exact: bool,
    gain: f32,
    peaks: [Peak; 2],
    peak_db: f32,
    meters: Meters,
    trace: [f32; TRACE_LEN],
    trace_pos: usize,
    key_result: Option<(u8, Scale)>,
    range_result: Option<Option<VocalRange>>,
    /// Harmony voices on channel 0's analysis: [range][slot][voice].
    harm_voices: Vec<Vec<Vec<Voice>>>,
    harmony: Harmony,
    harm_glide: [f32; VOICES],
    harm_was_on: bool,
    harmony_out: [f32; 2],
    external: Option<External>,
    sidechain: f32,
    /// This hop's transpose in semitones (Conform to Scale turns degrees into semitones).
    transpose_now: f32,
    hops: u64,
    /// Moves formants for every shifter and harmony voice (they run one after another).
    formants: FormantShifter,
    resampled_formants: bool,
    /// Speed / Note Transition correction on a grid, in place of the Auto corrector.
    transition: Option<(TransitionSettings, Grid)>,
    tcorr: TransitionCorrector,
    /// A target that replaces the grid's (MIDI note and pitch), for the transition corrector.
    force: Option<(i32, f32)>,
}

impl Tuner {
    /// A tuner for up to `channels` (1 or 2) channels.
    pub fn new(sr: f32, channels: usize) -> Self {
        let channels = channels.clamp(1, 2);
        let hop = (HOP_S * sr).round() as usize;
        let yins = VocalRange::ALL
            .iter()
            .map(|r| {
                let (lo, hi) = r.hz();
                Yin::with_hop(sr, lo * 0.95, hi * 1.05, Some(hop))
            })
            .collect();
        let shifters: Vec<Vec<Vec<Shifter>>> = (0..channels).map(|_| VocalRange::ALL.iter().map(|&r| (0..SLOTS).map(|slot| Shifter::new(sr, r, slot)).collect()).collect()).collect();
        let harm_voices = shifters[0].iter().map(|r| r.iter().map(|s| (0..VOICES).map(|_| Voice::new(&s.analysis)).collect()).collect()).collect();
        let settings = TunerSettings::default();
        let longest = VocalRange::ALL.iter().map(|&r| max_period(r, sr)).fold(0.0, f32::max);
        Self {
            formants: FormantShifter::new(sr, longest),
            resampled_formants: false,
            sr,
            channels,
            yins,
            shifters,
            tracker: PitchTracker::new(hop as f32 / sr),
            analyzer: VibratoAnalyzer::new(),
            out_analyzer: VibratoAnalyzer::new(),
            corrector: Corrector::new(),
            gen: VibratoGen::new(),
            range_detector: RangeDetector::new(),
            range_yin: Yin::with_hop(sr, 24.0, 2100.0, Some((0.01 * sr) as usize)),
            key_detector: KeyDetector::new(),
            settings,
            targets: Targets::default(),
            range: settings.range,
            slot: slot_for(&settings),
            switch_gain: 1.0,
            t: 0,
            hop,
            hop_pos: 0,
            correction: Correction::default(),
            gen_out: GenOut::default(),
            glide: 0.0,
            formant_oct: 0.0,
            formant_follow: 0.0,
            exact: false,
            gain: 1.0,
            peaks: [Peak::default(); 2],
            peak_db: 0.0,
            meters: Meters::default(),
            trace: [0.0; TRACE_LEN],
            trace_pos: 0,
            key_result: None,
            range_result: None,
            harm_voices,
            harmony: Harmony::new(sr),
            harm_glide: [0.0; VOICES],
            harm_was_on: false,
            harmony_out: [0.0; 2],
            external: None,
            sidechain: 0.0,
            transpose_now: 0.0,
            hops: 0,
            transition: None,
            tcorr: TransitionCorrector::new(),
            force: None,
        }
    }

    /// Corrects with Speed and Note Transition on `grid` instead of the Auto corrector (None
    /// goes back to it). The settings' range and latency still come from [`Tuner::set`].
    pub fn set_transition(&mut self, t: Option<(TransitionSettings, Grid)>) {
        if t.is_none() && self.transition.is_some() {
            self.tcorr.reset();
        }
        self.transition = t;
    }

    /// A target that replaces the grid's (MIDI note, tuned pitch), or None.
    pub fn set_force_target(&mut self, f: Option<(i32, f32)>) {
        self.force = f;
    }

    /// Graph mode: the correction for the next sample comes from outside (None: the tuner's
    /// own corrector, Auto mode).
    pub fn set_external(&mut self, e: Option<External>) {
        self.external = e;
    }

    /// The side-chain input for the harmony gate (next sample).
    pub fn set_sidechain(&mut self, x: f32) {
        self.sidechain = x;
    }

    /// The loudest each harmony voice has been since the last call.
    pub fn take_harmony_peaks(&mut self) -> [f32; VOICES] {
        self.harmony.take_peaks()
    }

    /// Hops processed so far (a new one means new meters).
    pub fn hops(&self) -> u64 {
        self.hops
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The latency of a set of settings (samples).
    pub fn latency_for(s: &TunerSettings, sr: f32) -> usize {
        slot_latency(slot_for(s), s.range, sr)
    }

    /// The latency in effect (it changes once a switch has faded through).
    pub fn latency(&self) -> usize {
        slot_latency(self.slot, self.range, self.sr)
    }

    pub fn reset(&mut self) {
        self.range = self.settings.range;
        self.slot = slot_for(&self.settings);
        for y in &mut self.yins {
            y.reset();
        }
        for ch in &mut self.shifters {
            for r in ch.iter_mut() {
                for s in r.iter_mut() {
                    s.reset();
                }
            }
        }
        self.tracker.reset();
        self.analyzer.reset();
        self.out_analyzer.reset();
        self.corrector.reset();
        self.tcorr.reset();
        self.gen.reset();
        self.switch_gain = 1.0;
        self.t = 0;
        self.hop_pos = 0;
        self.correction = Correction::default();
        self.gen_out = GenOut::default();
        self.glide = 0.0;
        self.exact = false;
        self.gain = 1.0;
        self.peaks = [Peak::default(); 2];
        self.peak_db = 0.0;
        self.meters = Meters::default();
        for r in &mut self.harm_voices {
            for s in r.iter_mut() {
                s.iter_mut().for_each(Voice::reset);
            }
        }
        self.harmony.reset();
        self.harm_was_on = false;
        self.harmony_out = [0.0; 2];
    }

    /// New settings. Returns the latency to report.
    pub fn set(&mut self, s: &TunerSettings) -> usize {
        self.settings = *s;
        self.analyzer.set_threshold(s.threshold);
        self.out_analyzer.set_threshold(s.threshold);
        let threshold = 0.06 + 0.22 * s.tracking.clamp(0.0, 1.0);
        for y in &mut self.yins {
            y.set_threshold(threshold);
        }
        self.latency()
    }

    pub fn set_targets(&mut self, t: &Targets) {
        self.targets = *t;
    }

    pub fn meters(&self) -> Meters {
        self.meters
    }

    /// The output-vibrato trace (semitones around the note) and the position of its newest
    /// sample; one sample per hop.
    pub fn trace(&self) -> (&[f32; TRACE_LEN], usize) {
        (&self.trace, self.trace_pos)
    }

    pub fn start_key_detection(&mut self) {
        self.key_detector.start();
        self.key_result = None;
    }

    pub fn cancel_key_detection(&mut self) {
        self.key_detector.cancel();
    }

    pub fn key_progress(&self) -> Option<f32> {
        self.key_detector.listening().then(|| self.key_detector.progress())
    }

    pub fn take_key_result(&mut self) -> Option<(u8, Scale)> {
        self.key_result.take()
    }

    pub fn start_range_detection(&mut self) {
        self.range_detector.start();
        self.range_yin.reset();
        self.range_result = None;
    }

    pub fn cancel_range_detection(&mut self) {
        self.range_detector.cancel();
    }

    pub fn range_progress(&self) -> Option<f32> {
        self.range_detector.listening().then(|| self.range_detector.progress())
    }

    /// Once range detection has finished: the range, or None if nothing pitched was heard.
    pub fn take_range_result(&mut self) -> Option<Option<VocalRange>> {
        self.range_result.take()
    }

    fn a4(&self) -> f32 {
        a4_for_detune(self.settings.detune_cents)
    }

    /// The tracked pitch of the moment being output.
    fn aligned(&self) -> Track {
        self.tracker.at(self.t.saturating_sub(self.latency() as u64))
    }

    /// One hop: correction for the moment being output.
    fn hop_step(&mut self) {
        self.hops += 1;
        let dt = self.hop as f32 / self.sr;
        let s = self.settings;
        let track = self.aligned();
        let pitch = track.pitch();
        let vib = self.analyzer.step(pitch, dt);
        let mut cs = s.correct;
        if cs.algorithm == Algorithm::Classic {
            cs.expression = 0.0;
        }
        let c = match &self.transition {
            Some((ts, grid)) => self.tcorr.step(pitch, &vib, grid, ts, self.force, dt),
            None => self.corrector.step(pitch, &vib, &self.targets, &cs, dt),
        };
        if c.note_on {
            self.gen.note_on();
        }
        self.gen_out = self.gen.step(&s.vibrato_gen, dt, c.voiced);
        if let Some(r) = self.key_detector.push(pitch.map(|_| vib.center), !vib.chasing, dt) {
            self.key_result = Some(r);
        }
        let modern = cs.algorithm == Algorithm::Modern;
        // Transpose, in scale degrees when conforming to the scale
        let transpose = if !modern {
            0.0
        } else if s.conform {
            let steps = s.transpose.round() as i32;
            let base = c.target.unwrap_or(c.output.round() as i32);
            (step_in_scale(base, steps, s.scale_mask) - base) as f32
        } else {
            s.transpose
        };
        self.transpose_now = transpose;
        // In graph mode the correction comes from outside; the display follows it
        let (out_pitch, target, change) = match self.external {
            Some(e) => (pitch.map(|p| p + e.change), None, e.change),
            None => (c.voiced.then_some(c.output), c.target, c.change),
        };
        self.meters = Meters {
            detected: pitch,
            output: out_pitch.map(|o| o + transpose + self.gen_out.pitch_semis),
            target,
            change_cents: change * 100.0,
            vibrato_depth: vib.depth_cents,
        };
        if s.harmony.on {
            let info = VoiceInfo { voiced: out_pitch.is_some(), note: target, output: out_pitch.unwrap_or(0.0) + transpose };
            let info = VoiceInfo { note: info.note.map(|n| n + transpose.round() as i32), ..info };
            self.harmony.hop(&s.harmony, &info, dt);
        }
        // The output's vibrato (its own analysis, so note changes don't show as swings)
        let out_vib = self.out_analyzer.step(out_pitch.map(|o| o + self.gen_out.pitch_semis), dt);
        let around = out_vib.vibrato;
        self.trace_pos = (self.trace_pos + 1) % TRACE_LEN;
        self.trace[self.trace_pos] = around;
        self.correction = c;
    }

    /// Processes one sample per channel (`x[..channels]`) in place.
    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        let sr = self.sr;
        let n = self.channels.min(x.len());
        self.t += 1;
        let mono = if n == 2 { 0.5 * (x[0] + x[1]) } else { x[0] };
        let a4 = self.a4();

        // Detection on the range in use
        let r = self.range.index();
        if let Some(d) = self.yins[r].push(mono) {
            // A frame a little too rough to read on its own (a fast slide blurs the window)
            // still counts when it continues the pitch being followed, so slides are followed
            // rather than lost and then caught up with in a jump
            let followed = self.tracker.latest().pitch();
            let raw = d.freq.or(d.candidate).map(|f| hz_to_midi(f, a4)).filter(|m| d.freq.is_some() || followed.is_some_and(|p| (m - p).abs() < 4.0));
            // How far back the reading describes (see `Yin::age`)
            let age = self.yins[r].age() as u64;
            self.tracker.push_detection(raw, d.clarity, self.t.saturating_sub(age));
            // The next reading has to be cleaner to leave this note, so bleed can't take it over
            let following = self.tracker.latest().pitch().map(|m| midi_to_hz(m, a4));
            self.yins[r].follow(following);
            let period = self.tracker.shifter_pitch().map(|m| sr / midi_to_hz(m, a4));
            let slot = self.slot;
            for ch in 0..n {
                let a = &mut self.shifters[ch][r][slot].analysis;
                let at = a.time().saturating_sub(age);
                a.set_period_at(period, at);
            }
        }
        if self.range_detector.listening() {
            let found = self.range_yin.push(mono).map(|d| d.freq);
            let dt = 1.0 / sr;
            if let Some(result) = self.range_detector.push(found.flatten(), dt) {
                self.range_result = Some(result);
            }
        }

        // Switching range, latency or algorithm: fade out, swap, fade back in
        let want_slot = slot_for(&self.settings);
        let want_range = self.settings.range;
        let fade = 1.0 / (SWITCH_FADE_S * sr);
        if want_slot != self.slot || want_range != self.range {
            self.switch_gain -= fade;
            if self.switch_gain <= 0.0 {
                self.switch_gain = 0.0;
                if want_range != self.range {
                    self.yins[want_range.index()].reset();
                    self.tracker.reset();
                    self.analyzer.reset();
                    self.corrector.reset();
                    self.tcorr.reset();
                }
                self.range = want_range;
                self.slot = want_slot;
                for ch in 0..n {
                    self.shifters[ch][self.range.index()][self.slot].reset();
                }
            }
        } else if self.switch_gain < 1.0 {
            self.switch_gain = (self.switch_gain + fade).min(1.0);
        }

        self.hop_pos += 1;
        if self.hop_pos >= self.hop {
            self.hop_pos = 0;
            self.hop_step();
        }

        // The shift: exact pitch for hard tuning, otherwise the voice's own cycles scaled
        let s = &self.settings;
        let modern = s.correct.algorithm == Algorithm::Modern;
        let transpose = self.transpose_now;
        let mut c = self.correction;
        let mut extra_formant = 0.0;
        if let Some(e) = self.external {
            // Graph mode: the voice's own cycles, scaled by the graph's correction
            c.exact = false;
            c.change = e.change;
            extra_formant = e.formant;
        }
        let a = 1.0 - (-1.0 / (GLIDE_S * sr)).exp();
        // The shift, and the pitch ratio it applies (for formants that move with the pitch)
        let (shift, ratio) = if c.voiced {
            let exact = c.exact;
            let goal = if exact { c.output + transpose + self.gen_out.pitch_semis } else { c.change + transpose + self.gen_out.pitch_semis };
            if exact != self.exact {
                self.exact = exact;
                self.glide = goal;
            }
            self.glide += (goal - self.glide) * a;
            if exact {
                (Shift::Period(sr / midi_to_hz(self.glide, a4)), ((self.glide - (c.output - c.change)) / 12.0).exp2())
            } else {
                let r = (self.glide / 12.0).exp2();
                (Shift::Ratio(r), r)
            }
        } else {
            self.exact = false;
            self.glide += (transpose - self.glide) * a;
            let r = (self.glide / 12.0).exp2();
            (Shift::Ratio(r), r)
        };
        // Formants glide (knob moves, automation, graph objects and switching Formant
        // Correction arrive as steps), in octaves, and follow the pitch by a gliding amount
        let fa = 1.0 - (-1.0 / (FORMANT_GLIDE_S * sr)).exp();
        let shape_goal = if modern { (s.formant + extra_formant + self.gen_out.formant_semis) / 12.0 } else { 0.0 };
        self.formant_oct += (shape_goal - self.formant_oct) * fa;
        let follow_goal = if s.formant_correction || !modern { 0.0 } else { 1.0 };
        self.formant_follow += (follow_goal - self.formant_follow) * fa;
        let formant = (self.formant_oct.exp2() * ratio.powf(self.formant_follow)).clamp(FORMANT_MIN, 2.0);

        // Generated vibrato's loudness and brightness
        let g = self.gen_out;
        let gain_goal = 10f32.powf(g.amp_db / 20.0);
        self.gain += (gain_goal - self.gain) * a;
        let timbre_on = s.vibrato_gen.on && s.vibrato_gen.timbre_db > 0.0;
        if timbre_on && self.hop_pos.is_multiple_of(16) && (g.timbre_db - self.peak_db).abs() > 0.01 {
            self.peak_db = g.timbre_db;
            for p in &mut self.peaks {
                p.set(sr, 1500.0, 0.9, self.peak_db);
            }
        }

        let range = self.range.index();
        let slot = self.slot;
        let dry_mono = mono;
        for (ch, v) in x.iter_mut().enumerate().take(n) {
            let sh = &mut self.shifters[ch][range][slot];
            sh.analysis.push(*v);
            let mut y = if self.resampled_formants { sh.voice.process_shift(&sh.analysis, shift, formant) } else { sh.voice.process_shift_with(&sh.analysis, shift, formant, &mut self.formants) };
            if timbre_on {
                y = self.peaks[ch].process(y);
            }
            *v = y * self.gain * self.switch_gain;
        }

        // Harmonies: more voices on channel 0's grains, each straight to its own pitch
        let hs = &self.settings.harmony;
        if hs.on {
            if !self.harm_was_on {
                self.harm_was_on = true;
                self.harm_voices[range][slot].iter_mut().for_each(Voice::reset);
                self.harmony.reset();
            }
            let pitches = self.harmony.pitches();
            let mut raw = [0.0f32; VOICES];
            let analysis = &self.shifters[0][range][slot].analysis;
            for v in 0..VOICES {
                let voice = &mut self.harm_voices[range][slot][v];
                let f = Harmony::formant(hs, v);
                let shift = match pitches[v] {
                    Some(p) => {
                        let g = &mut self.harm_glide[v];
                        *g += (p - *g) * a;
                        if (p - *g).abs() > 6.0 {
                            *g = p;
                        }
                        Shift::Period(sr / midi_to_hz(*g, a4))
                    }
                    None => Shift::Ratio(1.0),
                };
                raw[v] = if self.resampled_formants { voice.process_shift(analysis, shift, f) } else { voice.process_shift_with(analysis, shift, f, &mut self.formants) };
            }
            let level = if hs.gate_external { self.sidechain } else { dry_mono };
            let (mix, input_gain) = self.harmony.mix(hs, &raw, level);
            for v in x.iter_mut().take(n) {
                *v *= input_gain;
            }
            let g = self.switch_gain;
            if n == 2 {
                x[0] += mix[0] * g;
                x[1] += mix[1] * g;
            } else {
                x[0] += 0.5 * (mix[0] + mix[1]) * g;
            }
            self.harmony_out = mix;
        } else {
            self.harm_was_on = false;
        }
    }

    /// Moves formants by resampling grains, the older and lighter method, instead of by
    /// reshaping their spectral envelope (for comparisons).
    #[doc(hidden)]
    pub fn set_resampled_formants(&mut self, on: bool) {
        self.resampled_formants = on;
    }

    /// The input of channel `ch` delayed by the latency (for a dry path or bypass).
    pub fn delayed(&self, ch: usize) -> f32 {
        self.shifters[ch.min(self.channels - 1)][self.range.index()][self.slot].analysis.delayed()
    }

    /// How much a dry path should play while the tuner switches (its delay changes too).
    pub fn dry_gain(&self) -> f32 {
        self.switch_gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{Override, Scale};

    const SR: f32 = 48_000.0;

    /// A sung-like vowel whose pitch follows `semis(t)` around `f0`.
    fn voice(f0: f32, seconds: f32, semis: impl Fn(f32) -> f32) -> Vec<f32> {
        let mut phase = 0.0f64;
        (0..(seconds * SR) as usize)
            .map(|n| {
                let t = n as f32 / SR;
                phase += (f0 * (semis(t) / 12.0).exp2() / SR) as f64;
                (1..30)
                    .map(|h| {
                        let fh = f0 * h as f32;
                        let env = (-((fh - 700.0) / 300.0).powi(2)).exp() + 0.6 * (-((fh - 1200.0) / 400.0).powi(2)).exp() + 0.05;
                        env * (std::f32::consts::TAU * (phase * h as f64).fract() as f32).sin() / (h as f32).sqrt()
                    })
                    .sum::<f32>()
                    * 0.1
            })
            .collect()
    }

    fn render(s: &TunerSettings, targets: &Targets, x: &[f32]) -> Vec<f32> {
        let mut t = Tuner::new(SR, 1);
        t.set(s);
        t.set_targets(targets);
        t.reset();
        x.iter()
            .map(|&v| {
                let mut b = [v];
                t.process(&mut b);
                b[0]
            })
            .collect()
    }

    /// Pitch readings in cents from `f`, every 10 ms.
    fn cents(x: &[f32], f: f32) -> Vec<f32> {
        let mut yin = Yin::with_hop(SR, 70.0, 1000.0, Some(480));
        x.iter().filter_map(|v| yin.push(*v)).filter_map(|d| d.freq).map(|g| 1200.0 * (g / f).log2()).collect()
    }

    fn stats(c: &[f32]) -> (f32, f32, f32) {
        let mean = c.iter().sum::<f32>() / c.len() as f32;
        let sd = (c.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / c.len() as f32).sqrt();
        let worst = c.iter().map(|v| (v - mean).abs()).fold(0.0f32, f32::max);
        (mean, sd, worst)
    }

    fn chromatic() -> Targets {
        Targets::from_scale(0, Scale::Chromatic, |_| Override::Scale)
    }

    fn hard() -> TunerSettings {
        TunerSettings { correct: CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn hard_tuning_lands_on_the_note_in_every_latency_mode() {
        // 220 Hz is A3 (MIDI 57); sing 35 cents sharp with vibrato, drift and jitter
        let x = voice(220.0 * (0.35f32 / 12.0).exp2(), 3.0, |t| 0.3 * (std::f32::consts::TAU * 5.5 * t).sin() + 0.1 * (std::f32::consts::TAU * 0.4 * t).sin());
        for latency in [LatencyMode::Live, LatencyMode::Low, LatencyMode::High] {
            let s = TunerSettings { latency, ..hard() };
            let y = render(&s, &chromatic(), &x);
            let (mean, sd, worst) = stats(&cents(&y[SR as usize..], 220.0));
            eprintln!("{latency:?}: mean {mean:.1} sd {sd:.1} worst {worst:.1} cents");
            assert!(mean.abs() < 4.0 && sd < 4.0 && worst < 14.0, "{latency:?}: mean {mean:.1} sd {sd:.1} worst {worst:.1}");
        }
    }

    #[test]
    fn transition_correction_tunes_in_every_latency_mode() {
        // 35 cents sharp of A3 with a vibrato kept within the note
        let x = voice(220.0 * (0.35f32 / 12.0).exp2(), 3.0, |t| 0.1 * (std::f32::consts::TAU * 5.5 * t).sin());
        let ts = TransitionSettings { speed_s: 0.0001, transition_s: 0.0001, vibrato: false, ..Default::default() };
        for latency in [LatencyMode::Live, LatencyMode::Low, LatencyMode::High] {
            let mut t = Tuner::new(SR, 1);
            t.set(&TunerSettings { latency, ..TunerSettings::default() });
            t.set_transition(Some((ts, Grid::default())));
            t.reset();
            let y: Vec<f32> = x
                .iter()
                .map(|&v| {
                    let mut b = [v];
                    t.process(&mut b);
                    b[0]
                })
                .collect();
            let (mean, sd, worst) = stats(&cents(&y[SR as usize..], 220.0));
            eprintln!("transition {latency:?}: mean {mean:.1} sd {sd:.1} worst {worst:.1} cents");
            assert!(mean.abs() < 4.0 && sd < 4.0 && worst < 14.0, "{latency:?}: mean {mean:.1} sd {sd:.1} worst {worst:.1}");
        }
    }

    #[test]
    fn a_tuned_grid_note_is_reached_exactly() {
        // Rast on C: E is 50 cents flat. Sing E (MIDI 64) 20 cents sharp
        let rast = crate::grid::PRESETS.iter().position(|p| p.name == "Rast").unwrap();
        let grid = crate::grid::ScaleState::from_preset(0, rast).grid();
        let e = 440.0 * ((64.0f32 - 69.0) / 12.0).exp2();
        let x = voice(e * (0.2f32 / 12.0).exp2(), 2.0, |_| 0.0);
        let mut t = Tuner::new(SR, 1);
        t.set(&TunerSettings { latency: LatencyMode::High, ..TunerSettings::default() });
        t.set_transition(Some((TransitionSettings { speed_s: 0.0001, vibrato: false, ..Default::default() }, grid)));
        t.reset();
        let y: Vec<f32> = x
            .iter()
            .map(|&v| {
                let mut b = [v];
                t.process(&mut b);
                b[0]
            })
            .collect();
        let (mean, _, _) = stats(&cents(&y[SR as usize / 2..], e));
        assert!((mean + 50.0).abs() < 4.0, "{mean}");
    }

    #[test]
    fn an_external_correction_moves_the_voice() {
        let x = voice(220.0, 2.0, |_| 0.0);
        let mut t = Tuner::new(SR, 1);
        t.set(&TunerSettings { latency: LatencyMode::High, ..TunerSettings::default() });
        t.set_targets(&chromatic());
        t.reset();
        let y: Vec<f32> = x
            .iter()
            .map(|&v| {
                t.set_external(Some(External { change: 2.0, formant: 0.0 }));
                let mut b = [v];
                t.process(&mut b);
                b[0]
            })
            .collect();
        let (mean, _, _) = stats(&cents(&y[SR as usize / 2..], 220.0 * (2.0f32 / 12.0).exp2()));
        assert!(mean.abs() < 4.0, "{mean}");
    }

    #[test]
    fn conform_to_scale_transposes_by_degrees() {
        // A (57) in C major, two degrees up: C (60), three semitones
        let x = voice(220.0, 2.0, |_| 0.0);
        let s = TunerSettings { transpose: 2.0, conform: true, scale_mask: Scale::Major.mask(0), ..hard() };
        let major = Targets::from_scale(0, Scale::Major, |_| Override::Scale);
        let y = render(&s, &major, &x);
        let (mean, _, _) = stats(&cents(&y[SR as usize / 2..], 220.0 * (3.0f32 / 12.0).exp2()));
        assert!(mean.abs() < 5.0, "{mean}");
    }

    #[test]
    fn harmonies_sound_at_their_interval() {
        // One voice a fixed fifth up, input muted: only the harmony comes out
        let x = voice(220.0, 2.0, |_| 0.0);
        let mut h = HarmonySettings { on: true, interval_mode: crate::harmony::IntervalMode::Fixed, mute_input: true, pitch_var_cents: 0.0, timing_var_s: 0.0, ..Default::default() };
        h.voices[0].interval = 7;
        h.voices[0].trigger = true;
        h.voices[0].level_db = 0.0;
        let s = TunerSettings { harmony: h, ..hard() };
        let y = render(&s, &chromatic(), &x);
        let (mean, sd, _) = stats(&cents(&y[SR as usize / 2..], 220.0 * (7.0f32 / 12.0).exp2()));
        assert!(mean.abs() < 5.0 && sd < 6.0, "mean {mean} sd {sd}");
        let rms = (y[SR as usize..].iter().map(|v| v * v).sum::<f32>() / SR).sqrt();
        assert!(rms > 0.02, "{rms}");
    }

    #[test]
    fn note_changes_keep_the_level_steady() {
        // A voice stepping between out-of-tune notes, hard-tuned: no dropouts or bursts as the
        // shift jumps from note to note
        let notes = [57.0, 60.3, 63.7, 62.2, 59.8];
        let x = voice(220.0, 3.0, |t| notes[((t / 0.6) as usize).min(4)] - 57.0);
        for latency in [LatencyMode::Live, LatencyMode::Low, LatencyMode::High] {
            let s = TunerSettings { latency, ..hard() };
            let lat = Tuner::latency_for(&s, SR);
            let y = render(&s, &chromatic(), &x);
            let rms = |v: &[f32]| (v.iter().map(|a| a * a).sum::<f32>() / v.len() as f32).sqrt();
            let chunk = 480;
            let (mut lo, mut hi) = (f32::MAX, 0.0f32);
            for k in (SR as usize / 4 / chunk)..(x.len() - lat) / chunk - 1 {
                let o = rms(&y[k * chunk + lat..(k + 1) * chunk + lat]);
                let i = rms(&x[k * chunk..(k + 1) * chunk]);
                lo = lo.min(o / i);
                hi = hi.max(o / i);
            }
            eprintln!("{latency:?}: output/input level {lo:.2}..{hi:.2}");
            // The quietest 10 ms depends on which grain falls on a jump: over a dozen timings of
            // these notes it ranges from 0.56 (0.52 with marks on whole samples) to 0.75
            assert!(lo > 0.5 && hi < 1.5, "{latency:?}: {lo:.2}..{hi:.2}");
        }
    }

    /// Glitches in `y`: the deepest hole (a 5 ms level against the quieter of the levels 15 ms
    /// either side) and the worst pop (the click energy, the second difference, of 2 ms against
    /// the median around it over 60 ms).
    fn glitches(y: &[f32], dry: Option<(&[f32], usize)>) -> (f32, f32) {
        let lvl = |s: &[f32], a: usize, n: usize| (s[a..a + n].iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt();
        let (w, gap) = (240, 720);
        let mut hole = f32::MAX;
        let mut i = gap;
        while i + w + gap < y.len() {
            let here = lvl(y, i, w);
            let around = lvl(y, i - gap, w).min(lvl(y, i + gap, w));
            // Against the dry voice's own dip at the same moment (it changes level too)
            let own = match dry {
                Some((x, lat)) if i >= lat + gap && i - lat + w + gap < x.len() => {
                    let j = i - lat;
                    (lvl(x, j, w) / lvl(x, j - gap, w).min(lvl(x, j + gap, w)).max(1e-9)).min(1.0)
                }
                _ => 1.0,
            };
            // Only where there's sound to lose
            if around > 0.01 {
                hole = hole.min(here / around / own);
            }
            i += 48;
        }
        let d2: Vec<f32> = y.windows(3).map(|v| (v[2] - 2.0 * v[1] + v[0]).powi(2)).collect();
        let bw = 96;
        let blocks: Vec<f32> = d2.chunks(bw).map(|c| c.iter().sum::<f32>()).collect();
        let mut pop = 0.0f32;
        for k in 15..blocks.len().saturating_sub(15) {
            let mut near: Vec<f32> = blocks[k - 15..k + 15].to_vec();
            near.sort_by(f32::total_cmp);
            let med = near[near.len() / 2];
            if med > 1e-9 {
                pop = pop.max(blocks[k] / med);
            }
        }
        (hole, pop)
    }

    #[test]
    fn hard_tuning_reaches_the_new_note_soon_after_a_scoop() {
        // A quick scoop down 4.4 semitones (60 ms, ending at 0.86 s): hard tuning settles on
        // the new note soon after the voice does, rather than holding the old one (it took
        // 140 ms when the detector lost the slide and the note waited for the center)
        let x = voice(220.0, 1.4, |t| 2.7 - 4.4 * {
            let k = ((t - 0.8) / 0.06).clamp(0.0, 1.0);
            k * k * (3.0 - 2.0 * k)
        });
        for latency in [LatencyMode::Live, LatencyMode::Low, LatencyMode::High] {
            let s = TunerSettings { latency, ..hard() };
            let mut t = Tuner::new(SR, 1);
            t.set(&s);
            t.set_targets(&chromatic());
            t.reset();
            let lat = Tuner::latency_for(&s, SR) as f32 / SR;
            let mut landed = None;
            for (i, &v) in x.iter().enumerate() {
                let mut b = [v];
                t.process(&mut b);
                let at = i as f32 / SR - lat;
                if at > 0.8 && landed.is_none() && t.correction.target == Some(55) {
                    landed = Some(at);
                }
            }
            let landed = landed.expect("reached the new note");
            eprintln!("{latency:?}: on the new note {:.0} ms after the scoop ended", (landed - 0.86) * 1000.0);
            assert!(landed < 0.86 + 0.07, "{latency:?}: {landed}");
        }
    }

    #[test]
    fn pitch_transitions_have_no_holes_or_pops() {
        // Notes sung out of tune, reached by a jump, by a quick scoop, and by a wide vibrato
        // that swings across the boundary between two notes (hard tuning flips between them)
        let notes = [57.0, 60.4, 64.6, 62.2, 59.7, 55.3];
        let at = |t: f32| notes[((t / 0.45) as usize).min(5)] - 57.0;
        let scoop = move |t: f32| {
            let k = ((t / 0.45) as usize).min(5);
            let into = t - k as f32 * 0.45;
            let prev = notes[k.saturating_sub(1)];
            let x = (into / 0.06).min(1.0);
            prev + (notes[k] - prev) * (x * x * (3.0 - 2.0 * x)) - 57.0
        };
        let inputs: [(&str, Vec<f32>); 3] = [
            ("jumps", voice(220.0, 2.7, at)),
            ("scoops", voice(220.0, 2.7, scoop)),
            ("vibrato across a boundary", voice(220.0, 2.7, |t| 0.5 + 0.7 * (std::f32::consts::TAU * 5.5 * t).sin())),
        ];
        for (name, x) in &inputs {
            let (dry_hole, dry_pop) = glitches(&x[SR as usize / 4..], None);
            eprintln!("{name}: dry hole {dry_hole:.2} pop {dry_pop:.1}");
            for algorithm in [Algorithm::Modern, Algorithm::Classic] {
                for latency in [LatencyMode::Live, LatencyMode::Low, LatencyMode::High] {
                    for retune in [0.0, 0.05] {
                        if algorithm == Algorithm::Classic && latency != LatencyMode::Low {
                            continue;
                        }
                        let s = TunerSettings { latency, correct: CorrectSettings { algorithm, retune_s: retune, preserve_vibrato: false, ..Default::default() }, ..Default::default() };
                        let y = render(&s, &chromatic(), x);
                        let lat = Tuner::latency_for(&s, SR);
                        let (hole, pop) = glitches(&y[SR as usize / 4..], Some((&x[SR as usize / 4..], lat)));
                        eprintln!("  {algorithm:?} {latency:?} retune {:>3.0} ms: hole {hole:.2} pop {pop:.1}", retune * 1000.0);
                        // Before the fixes, jumps dropped to 0.16 and scoops to 0.18
                        assert!(hole > 0.42, "{name}, {algorithm:?} {latency:?} retune {retune}: hole {hole:.2}");
                    }
                }
            }
        }
    }

    #[test]
    fn natural_tuning_keeps_the_vibrato_and_centers_it() {
        // 30 cents flat with a ±40 cent vibrato: centered on the note, the swing kept
        let x = voice(220.0 * (-0.3f32 / 12.0).exp2(), 3.0, |t| 0.4 * (std::f32::consts::TAU * 5.0 * t).sin());
        let s = TunerSettings { correct: CorrectSettings { retune_s: 0.05, preserve_vibrato: true, ..Default::default() }, latency: LatencyMode::High, ..Default::default() };
        let y = render(&s, &chromatic(), &x);
        let c = cents(&y[SR as usize..], 220.0);
        let (mean, sd, _) = stats(&c);
        assert!(mean.abs() < 6.0, "mean {mean:.1}");
        // A ±40 cent sine has an SD of about 28 cents
        assert!(sd > 20.0 && sd < 36.0, "sd {sd:.1}");
    }

    #[test]
    fn the_scale_decides_the_note() {
        // C# (MIDI 61, 277.2 Hz) sung in C major goes to C or D: sing 20 cents above C#
        let f = 440.0 * ((61.2f32 - 69.0) / 12.0).exp2();
        let x = voice(f, 2.0, |_| 0.0);
        let major = Targets::from_scale(0, Scale::Major, |_| Override::Scale);
        let y = render(&hard(), &major, &x);
        let d = 440.0 * ((62.0f32 - 69.0) / 12.0).exp2();
        let (mean, _, _) = stats(&cents(&y[SR as usize / 2..], d));
        assert!(mean.abs() < 5.0, "{mean}");
    }

    /// How far below the harmonics the rest of the output's spectrum sits (dB, 60 Hz to 10
    /// kHz, from 1 s on), for a steady input whose output should be steady at `f_out`.
    fn purity(y: &[f32], f_out: f64) -> f64 {
        let part: Vec<f64> = y[SR as usize..].iter().map(|&v| v as f64).collect();
        let m = part.len();
        let fft = realfft::RealFftPlanner::<f64>::new().plan_fft_forward(m);
        let mut buf: Vec<f64> = part.iter().enumerate().map(|(i, &s)| s * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / m as f64).cos())).collect();
        let mut spec = fft.make_output_vec();
        fft.process(&mut buf, &mut spec).unwrap();
        let hz = SR as f64 / m as f64;
        let (mut harm, mut rest) = (0.0f64, 0.0f64);
        for (k, c) in spec.iter().enumerate() {
            let fk = k as f64 * hz;
            if !(60.0..10_000.0).contains(&fk) {
                continue;
            }
            let h = (fk / f_out).round();
            if h >= 1.0 && (fk - h * f_out).abs() <= 4.0 {
                harm += c.norm_sqr();
            } else {
                rest += c.norm_sqr();
            }
        }
        10.0 * (harm / rest.max(1e-30)).log10()
    }

    #[test]
    fn tuned_steady_notes_stay_pure() {
        // Steady notes sung off pitch: once tuned, the output is as periodic as the input (no
        // wobble from the detector or the marks, which sounds buzzy and synthetic)
        for midi in [50.3f32, 57.4, 62.7, 69.2, 74.6] {
            let f_in = 440.0 * ((midi - 69.0) / 12.0).exp2();
            let f_out = 440.0 * ((midi.round() - 69.0) / 12.0).exp2();
            let x = voice(f_in, 3.0, |_| 0.0);
            let dry = purity(&x, f_in as f64);
            let mut row = format!("MIDI {midi}: dry {dry:5.1}");
            for latency in [LatencyMode::Low, LatencyMode::High] {
                for retune in [0.0, 0.02, 0.08] {
                    let s = TunerSettings { latency, correct: CorrectSettings { retune_s: retune, ..Default::default() }, ..Default::default() };
                    let p = purity(&render(&s, &chromatic(), &x), f_out as f64);
                    row += &format!("  {latency:?} {:>2.0}ms {p:5.1}", retune * 1000.0);
                    assert!(p > 35.0, "MIDI {midi} {latency:?} retune {retune}: {p:.1} dB");
                }
            }
            eprintln!("{row}");
        }
    }

    #[test]
    fn transpose_moves_the_output() {
        let x = voice(220.0, 2.0, |_| 0.0);
        let s = TunerSettings { transpose: 7.0, ..hard() };
        let y = render(&s, &chromatic(), &x);
        let (mean, _, _) = stats(&cents(&y[SR as usize / 2..], 220.0 * (7.0f32 / 12.0).exp2()));
        assert!(mean.abs() < 5.0, "{mean}");
    }

    #[test]
    fn detune_moves_the_reference() {
        // With A = 445 Hz (about +19.6 cents), a 445 Hz voice is in tune
        let x = voice(445.0 / 2.0, 2.0, |_| 0.0);
        let s = TunerSettings { detune_cents: 1200.0 * (445.0f32 / 440.0).log2(), ..hard() };
        let y = render(&s, &chromatic(), &x);
        let (mean, _, _) = stats(&cents(&y[SR as usize / 2..], 222.5));
        assert!(mean.abs() < 4.0, "{mean}");
    }

    #[test]
    fn latency_per_mode() {
        let s = TunerSettings::default();
        assert_eq!(Tuner::latency_for(&TunerSettings { latency: LatencyMode::Live, ..s }, SR), 0);
        assert_eq!(Tuner::latency_for(&TunerSettings { latency: LatencyMode::Low, ..s }, SR), 112);
        let classic = TunerSettings { correct: CorrectSettings { algorithm: Algorithm::Classic, ..s.correct }, latency: LatencyMode::High, ..s };
        assert_eq!(Tuner::latency_for(&classic, SR), 37);
        let hq = Tuner::latency_for(&TunerSettings { latency: LatencyMode::High, ..s }, SR);
        assert!(hq > 1000 && hq < 4000, "{hq}");
    }

    #[test]
    fn stereo_channels_are_both_tuned() {
        let x = voice(220.0 * (0.3f32 / 12.0).exp2(), 2.0, |_| 0.0);
        let mut t = Tuner::new(SR, 2);
        t.set(&hard());
        t.set_targets(&chromatic());
        t.reset();
        let (mut l, mut r) = (Vec::new(), Vec::new());
        for &v in &x {
            let mut b = [v, v * 0.5];
            t.process(&mut b);
            l.push(b[0]);
            r.push(b[1]);
        }
        for ch in [&l, &r] {
            let (mean, _, _) = stats(&cents(&ch[SR as usize / 2..], 220.0));
            assert!(mean.abs() < 4.0, "{mean}");
        }
    }

    #[test]
    fn key_detection_hears_a_melody() {
        // An E minor melody: E G B A G F# E, two seconds a note
        let notes = [64.0, 67.0, 71.0, 69.0, 67.0, 66.0, 64.0, 71.0];
        let x = voice(440.0 * ((52.0f32 - 69.0) / 12.0).exp2(), 16.0, |t| notes[((t / 2.0) as usize).min(7)] - 52.0);
        let mut t = Tuner::new(SR, 1);
        t.set(&TunerSettings::default());
        t.reset();
        t.start_key_detection();
        let mut found = None;
        for &v in &x {
            let mut b = [v];
            t.process(&mut b);
            if let Some(k) = t.take_key_result() {
                found = Some(k);
            }
        }
        assert_eq!(found, Some((4, Scale::Minor)));
    }

    #[test]
    #[ignore]
    fn cpu_report() {
        let x = voice(220.0, 10.0, |t| 0.3 * (std::f32::consts::TAU * 5.5 * t).sin());
        for latency in [LatencyMode::Live, LatencyMode::Low, LatencyMode::High] {
            let s = TunerSettings { latency, transpose: 2.0, formant: -1.0, ..Default::default() };
            let mut t = Tuner::new(SR, 1);
            t.set(&s);
            t.set_targets(&chromatic());
            t.reset();
            let start = std::time::Instant::now();
            let mut acc = 0.0;
            for &v in &x {
                let mut b = [v];
                t.process(&mut b);
                acc += b[0];
            }
            println!("{latency:?}: {:.2} % of a core ({acc})", start.elapsed().as_secs_f64() / 10.0 * 100.0);
        }
    }
}
