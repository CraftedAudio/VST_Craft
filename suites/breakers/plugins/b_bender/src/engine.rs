//! The voice processor: pitch detection, a formant-preserving pitch shifter with its own formant
//! shift, Flatten, and the modulators applied to every control.
//!
//! Two shifters share the work: Live builds its output only from what it has already heard (no
//! latency; the shifted voice trails the input by a period or two), HQ looks ahead so every
//! grain is centered on the moment it replaces (reported to the host as latency). Only the
//! selected one runs; switching fades through silence.
//!
//! The detector's readings go through a [`PitchTracker`] (stray readings, voicing hysteresis,
//! smoothing). Flatten asks the shifter for the target pitch's period outright, so the output
//! sits on the note whatever the voice does, without waiting for the detector.

use crate::modulation::{LfoSettings, ModSettings, Modulators, Slots, MOD_TICK, SEMITONE_SPAN};
use crate::params::{Dest, Span, DESTS, DEST_COUNT, LFOS, SHIFT_MAX, SYNC_NOTES};
use craft_dsp::pitch::Yin;
use craft_dsp::pitch_track::{PitchTracker, Track};
use craft_dsp::psola::{latency_with, Analysis, Shift, Voice};

/// The voice range the detector and shifter are set up for.
pub const MIN_HZ: f32 = 70.0;
pub const MAX_HZ: f32 = 1100.0;
/// The lowest formant factor (-12 semitones).
const FORMANT_MIN: f32 = 0.5;
/// Pitch with modulation reaches two octaves each way.
const PITCH_LIMIT: f32 = 24.0;
/// The shift glides this fast (seconds), so steps (Flatten's note, sequencer steps) don't click.
const SHIFT_GLIDE_S: f32 = 0.008;
/// Unvoiced time, after the tracker's own release, before the next voiced sound counts as a
/// new start (Retrigger).
const PAUSE_S: f32 = 0.02;
const SWITCH_FADE_S: f32 = 0.006;
/// Time between pitch readings (seconds).
const HOP_S: f32 = 0.003;

fn hz_to_midi(f: f32) -> f32 {
    69.0 + 12.0 * (f / 440.0).log2()
}

fn midi_to_period(m: f32, sr: f32) -> f32 {
    sr / (440.0 * 2f32.powf((m - 69.0) / 12.0))
}

/// Settings from the controls (before modulation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub hq: bool,
    pub flatten: bool,
    pub flat_note: i32,
    /// Each destination's control position (normalized 0..1). For a synced rate, the note's.
    pub norm: [f32; DEST_COUNT],
    pub spans: [Span; DEST_COUNT],
    pub slots: [Slots; DEST_COUNT],
    /// The modulators' settings (rate, phase, warp and level are replaced every tick).
    pub mods: ModSettings,
    /// Synced modulators: the rate note's index.
    pub sync: [bool; LFOS],
}

impl Default for Settings {
    fn default() -> Self {
        let spans = DESTS.map(Span::of);
        let norm = DESTS.map(|d| d.default_norm());
        Self { hq: false, flatten: false, flat_note: 60, norm, spans, slots: Default::default(), mods: ModSettings::default(), sync: [false; LFOS] }
    }
}

struct Shifter {
    analysis: Analysis,
    voice: Voice,
}

impl Shifter {
    fn new(sr: f32, latency: usize) -> Self {
        let analysis = Analysis::with_latency(sr, sr / MIN_HZ, latency, FORMANT_MIN);
        let voice = Voice::new(&analysis);
        Self { analysis, voice }
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.voice.reset();
    }
}

pub struct Engine {
    sr: f32,
    yin: Yin,
    live: Shifter,
    hq: Shifter,
    hq_on: bool,
    hq_latency: usize,
    switch_gain: f32,
    pub mods: Modulators,
    settings: Settings,
    /// Each destination's modulated value (plain units), and its position for the display.
    pub values: [f32; DEST_COUNT],
    pub live_norm: [f32; DEST_COUNT],
    /// The tracked pitch, with the sample time each reading describes, so HQ uses the pitch of
    /// the moment it's processing.
    tracker: PitchTracker,
    t: u64,
    unvoiced_s: f32,
    /// The glided shift: semitones, or the absolute target (MIDI) while flattening.
    shift: f32,
    flattening: bool,
    mix: f32,
    tick_pos: usize,
    beats: Option<f64>,
    bpm: f32,
}

impl Engine {
    pub fn new(sr: f32) -> Self {
        let hq_latency = Self::latency_for(true, sr);
        let hop = (HOP_S * sr).round() as usize;
        let yin = Yin::with_hop(sr, MIN_HZ, MAX_HZ, Some(hop));
        let tracker = PitchTracker::new(yin.hop() as f32 / sr);
        Self {
            sr,
            yin,
            live: Shifter::new(sr, 0),
            hq: Shifter::new(sr, hq_latency),
            hq_on: false,
            hq_latency,
            switch_gain: 1.0,
            mods: Modulators::new(),
            settings: Settings::default(),
            values: [0.0; DEST_COUNT],
            live_norm: [f32::NAN; DEST_COUNT],
            tracker,
            t: 0,
            unvoiced_s: 1.0,
            shift: 0.0,
            flattening: false,
            mix: 1.0,
            tick_pos: 0,
            beats: None,
            bpm: 120.0,
        }
    }

    /// The latency of a quality setting (samples).
    pub fn latency_for(hq: bool, sr: f32) -> usize {
        if hq { latency_with(sr / MIN_HZ, FORMANT_MIN) } else { 0 }
    }

    /// The latency in effect.
    pub fn latency(&self) -> usize {
        if self.hq_on { self.hq_latency } else { 0 }
    }

    pub fn reset(&mut self) {
        self.yin.reset();
        self.live.reset();
        self.hq.reset();
        self.mods.reset();
        self.tracker.reset();
        self.t = 0;
        self.unvoiced_s = 1.0;
        self.flattening = false;
        self.hq_on = self.settings.hq;
        self.switch_gain = 1.0;
        self.tick_pos = 0;
        self.update(0.0);
        self.shift = self.values[Dest::Pitch.index()];
        self.mix = self.values[Dest::Mix.index()] / 100.0;
    }

    /// New control settings. Returns the latency to report (it changes once a quality switch
    /// has faded through).
    pub fn set(&mut self, s: &Settings) -> usize {
        self.settings = *s;
        self.latency()
    }

    /// The host's position (beats) at the start of the block while playing, and its tempo.
    pub fn set_transport(&mut self, beats: Option<f64>, bpm: f32) {
        self.beats = beats;
        self.bpm = bpm.max(1.0);
    }

    /// The detected pitch (MIDI note) of the moment being output.
    pub fn detected(&self) -> Option<f32> {
        self.aligned().pitch()
    }

    /// The last cycle position of each LFO (for the editor's playhead).
    pub fn lfo_positions(&self) -> [f32; LFOS] {
        std::array::from_fn(|i| self.mods.lfo[i].u)
    }

    /// The tracked pitch of the moment being output.
    fn aligned(&self) -> Track {
        self.tracker.at(self.t.saturating_sub(self.latency() as u64))
    }

    /// Applies the modulation: every destination's value, and the modulators' own settings.
    fn update(&mut self, dt: f32) {
        let s = &self.settings;
        for d in DESTS {
            let i = d.index();
            let sum = self.mods.sum(&s.slots[i]);
            let span = s.spans[i];
            let modulated = s.slots[i].iter().any(|sl| sl.source != crate::params::ModSource::None && sl.depth != 0.0);
            if d.in_semitones() {
                let limit = if d == Dest::Pitch { PITCH_LIMIT } else { SHIFT_MAX };
                let v = (span.plain(s.norm[i]) + sum * SEMITONE_SPAN).clamp(-limit, limit);
                self.values[i] = v;
                self.live_norm[i] = if modulated { span.norm(v) } else { f32::NAN };
            } else {
                let n = (s.norm[i] + 0.5 * sum).clamp(0.0, 1.0);
                self.values[i] = span.plain(n);
                self.live_norm[i] = if modulated { n } else { f32::NAN };
            }
        }
        let mut ms = s.mods;
        for k in 0..LFOS {
            let [rate, phase, warp, level] = Dest::lfo(k).map(|d| self.values[d.index()]);
            let l: &mut LfoSettings = &mut ms.lfo[k];
            if s.sync[k] {
                let i = Dest::lfo(k)[0].index();
                let n = (s.norm[i] + 0.5 * self.mods.sum(&s.slots[i])).clamp(0.0, 1.0);
                if self.live_norm[i].is_finite() {
                    self.live_norm[i] = n;
                }
                let note = (n * (SYNC_NOTES.len() - 1) as f32).round() as usize;
                let quarters = SYNC_NOTES[note].1 as f64;
                l.period_beats = Some(quarters);
                l.period_s = (quarters * 60.0 / self.bpm as f64) as f32;
            } else {
                l.period_beats = None;
                l.period_s = 1.0 / rate.max(1e-3);
            }
            l.phase = phase / 360.0;
            l.warp = warp;
            l.level = level;
        }
        ms.am_attack_s = self.values[Dest::AmAttack.index()] * 0.001;
        ms.am_release_s = self.values[Dest::AmRelease.index()] * 0.001;
        ms.am_level = self.values[Dest::AmLevel.index()];
        ms.pt_level = self.values[Dest::PtLevel.index()];
        if dt > 0.0 {
            let det = self.aligned().pitch();
            self.mods.tick(&ms, dt, det, self.beats);
            if let Some(b) = self.beats.as_mut() {
                *b += dt as f64 * self.bpm as f64 / 60.0;
            }
        }
        self.settings.mods = ms;
    }

    /// Processes one sample of the (mono) voice. Returns the shifted voice; mix it with the
    /// input delayed by [`Engine::latency`] using [`Engine::mix`].
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let sr = self.sr;
        self.t += 1;
        if let Some(d) = self.yin.push(x) {
            let raw = d.freq.map(hz_to_midi);
            // How far back the reading describes (see `Yin::age`)
            let age = self.yin.age() as u64;
            let was_voiced = self.tracker.latest().voiced;
            let track = self.tracker.push_detection(raw, d.clarity, self.t.saturating_sub(age));
            // Restart retriggered modulators when the voice comes back after a pause
            if track.voiced && !was_voiced && self.unvoiced_s >= PAUSE_S {
                let ms = self.settings.mods;
                self.mods.voice_started(&ms);
            }
            let hop_s = self.yin.hop() as f32 / sr;
            self.unvoiced_s = if track.voiced { 0.0 } else { self.unvoiced_s + hop_s };
            let period = self.tracker.shifter_pitch().map(|m| midi_to_period(m, sr));
            for shifter in [&mut self.live, &mut self.hq] {
                let at = shifter.analysis.time().saturating_sub(age);
                shifter.analysis.set_period_at(period, at);
            }
        }

        // Quality changes fade out, switch, and fade back in
        let fade = 1.0 / (SWITCH_FADE_S * sr);
        if self.settings.hq != self.hq_on {
            self.switch_gain -= fade;
            if self.switch_gain <= 0.0 {
                self.switch_gain = 0.0;
                self.hq_on = self.settings.hq;
                if self.hq_on { self.hq.reset() } else { self.live.reset() }
            }
        } else if self.switch_gain < 1.0 {
            self.switch_gain = (self.switch_gain + fade).min(1.0);
        }

        let attack = self.settings.mods.am_attack_s;
        let release = self.settings.mods.am_release_s;
        self.mods.follow(x, attack, release, sr);
        if self.tick_pos == 0 {
            self.update(MOD_TICK as f32 / sr);
        }
        self.tick_pos = (self.tick_pos + 1) % MOD_TICK;

        // Flatten aims at an absolute pitch (the note plus the Pitch control), otherwise the
        // shift is relative. Switching between the two starts the glide afresh.
        let pitch = self.values[Dest::Pitch.index()];
        let flattening = self.settings.flatten && self.aligned().voiced;
        let target = if flattening { (self.settings.flat_note as f32 + pitch).clamp(0.0, 127.0) } else { pitch };
        if flattening != self.flattening {
            self.flattening = flattening;
            self.shift = target;
        }
        self.shift += (target - self.shift) * (1.0 - (-1.0 / (SHIFT_GLIDE_S * sr)).exp());
        let shift = if flattening { Shift::Period(midi_to_period(self.shift, sr)) } else { Shift::Ratio(2f32.powf(self.shift / 12.0)) };
        let formant = 2f32.powf(self.values[Dest::Formant.index()] / 12.0);
        let mix = self.values[Dest::Mix.index()] / 100.0;
        self.mix += (mix - self.mix) * (1.0 - (-1.0 / (0.005 * sr)).exp());

        let shifter = if self.hq_on { &mut self.hq } else { &mut self.live };
        shifter.analysis.push(x);
        shifter.voice.process_shift(&shifter.analysis, shift, formant) * self.switch_gain
    }

    /// The wet share of the output (0..1), smoothed.
    pub fn mix(&self) -> f32 {
        self.mix
    }

    /// How much of the dry signal plays: it fades with the wet one while the quality switches,
    /// since its delay changes too.
    pub fn dry_gain(&self) -> f32 {
        self.switch_gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modulation::Slot;
    use crate::params::{LfoKind, ModSource};

    const SR: f32 = 48_000.0;

    /// A buzzy vowel at `f` Hz: harmonics under a fixed formant envelope.
    fn vowel(f: f32, n: usize) -> f32 {
        let t = n as f32 / SR;
        (1..30)
            .map(|h| {
                let fh = f * h as f32;
                let env = (-((fh - 700.0) / 300.0).powi(2)).exp() + 0.6 * (-((fh - 1200.0) / 400.0).powi(2)).exp() + 0.05;
                env * (std::f32::consts::TAU * fh * t).sin() / (h as f32).sqrt()
            })
            .sum::<f32>()
            * 0.1
    }

    fn settings_with(f: impl Fn(&mut Settings)) -> Settings {
        let mut s = Settings::default();
        f(&mut s);
        s
    }

    fn render(s: &Settings, f0: f32, seconds: f32) -> Vec<f32> {
        let mut e = Engine::new(SR);
        e.set(s);
        e.reset();
        (0..(seconds * SR) as usize).map(|n| e.process(vowel(f0, n))).collect()
    }

    /// The fundamental of a signal by autocorrelation over a plausible range.
    fn pitch_of(x: &[f32]) -> f32 {
        let mut yin = Yin::new(SR, 50.0, 1500.0);
        let mut found = Vec::new();
        for v in x {
            if let Some(d) = yin.push(*v) {
                if let Some(f) = d.freq {
                    found.push(f);
                }
            }
        }
        found.sort_by(|a, b| a.total_cmp(b));
        found[found.len() / 2]
    }

    fn set_pitch(s: &mut Settings, semis: f32) {
        s.norm[Dest::Pitch.index()] = Span::of(Dest::Pitch).norm(semis);
    }

    #[test]
    fn shifts_pitch_in_both_qualities() {
        for hq in [false, true] {
            for semis in [7.0, -5.0, 12.0] {
                let s = settings_with(|s| {
                    s.hq = hq;
                    set_pitch(s, semis);
                });
                let y = render(&s, 200.0, 1.5);
                let f = pitch_of(&y[24_000..]);
                let want = 200.0 * 2f32.powf(semis / 12.0);
                assert!((f / want - 1.0).abs() < 0.01, "hq {hq} {semis}: {f} vs {want}");
            }
        }
    }

    #[test]
    fn live_has_no_latency_and_hq_reports_its_look_ahead() {
        assert_eq!(Engine::latency_for(false, SR), 0);
        let hq = Engine::latency_for(true, SR);
        assert!(hq > 1000 && hq < 3000, "{hq}");
        let mut e = Engine::new(SR);
        assert_eq!(e.set(&settings_with(|s| s.hq = true)), 0);
        for n in 0..2000 {
            e.process(vowel(200.0, n));
        }
        assert_eq!(e.latency(), hq);
    }

    #[test]
    fn formant_shift_keeps_the_pitch() {
        let s = settings_with(|s| s.norm[Dest::Formant.index()] = Span::of(Dest::Formant).norm(6.0));
        let y = render(&s, 180.0, 1.5);
        let f = pitch_of(&y[24_000..]);
        assert!((f / 180.0 - 1.0).abs() < 0.01, "{f}");
        // ...while the harmonics' weight moves up with the formants
        let centroid = |x: &[f32]| {
            let (mut num, mut den) = (0.0f32, 0.0f32);
            for h in 1..30 {
                let w = std::f32::consts::TAU * 180.0 * h as f32 / SR;
                let (re, im) = x.iter().enumerate().fold((0.0f32, 0.0f32), |(re, im), (n, v)| (re + v * (w * n as f32).cos(), im + v * (w * n as f32).sin()));
                let mag = (re * re + im * im).sqrt();
                num += mag * h as f32;
                den += mag;
            }
            num / den
        };
        let plain = render(&Settings::default(), 180.0, 1.5);
        let (up, flat) = (centroid(&y[24_000..48_000]), centroid(&plain[24_000..48_000]));
        assert!(up > 1.25 * flat, "{up} vs {flat}");
    }

    #[test]
    fn live_shifting_holds_its_level() {
        let s = settings_with(|s| set_pitch(s, 4.0));
        let y = render(&s, 220.0, 2.0);
        let rms: Vec<f32> = y[9600..].chunks(960).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
        let (lo, hi) = rms.iter().fold((f32::MAX, 0.0f32), |(a, b), &r| (a.min(r), b.max(r)));
        assert!(lo > 0.7 * hi, "{lo}..{hi}");
    }

    #[test]
    fn flatten_holds_one_note() {
        // A voice gliding from 190 to 260 Hz comes out on A2 (110 Hz) is MIDI 57 with C3 = 60
        let s = settings_with(|s| {
            s.flatten = true;
            s.flat_note = 57;
        });
        let mut e = Engine::new(SR);
        e.set(&s);
        e.reset();
        let mut phase = 0.0f32;
        let y: Vec<f32> = (0..96_000)
            .map(|n| {
                let f = 190.0 + 70.0 * n as f32 / 96_000.0;
                phase = (phase + f / SR) % 1.0;
                let x = (std::f32::consts::TAU * phase).sin() * 0.3 + 0.1 * (std::f32::consts::TAU * phase * 2.0).sin();
                e.process(x)
            })
            .collect();
        let want = 440.0 * 2f32.powf((57.0 - 69.0) / 12.0);
        for part in [&y[24_000..48_000], &y[72_000..96_000]] {
            let f = pitch_of(part);
            assert!((f / want - 1.0).abs() < 0.02, "{f} vs {want}");
        }
    }

    /// A sung-like vowel whose pitch wanders: vibrato, slow drift and cycle-to-cycle jitter.
    fn wobbly_voice(f0: f32, seconds: f32) -> Vec<f32> {
        let mut phase = 0.0f64;
        let mut rng = 1u32;
        let mut jitter = 0.0f32;
        (0..(seconds * SR) as usize)
            .map(|n| {
                let t = n as f32 / SR;
                if n % 200 == 0 {
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    jitter = (rng as f32 / u32::MAX as f32 - 0.5) * 0.2;
                }
                let semis = 0.4 * (std::f32::consts::TAU * 5.5 * t).sin() + 0.3 * (std::f32::consts::TAU * 0.4 * t).sin() + jitter;
                phase += (f0 * 2f32.powf(semis / 12.0) / SR) as f64;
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

    /// Pitch readings (cents from `f`) of a signal, every 10 ms over 40 ms windows.
    fn cents_track(x: &[f32], f: f32) -> Vec<f32> {
        let mut yin = Yin::with_hop(SR, 80.0, 1000.0, Some(480));
        x.iter().filter_map(|v| yin.push(*v)).filter_map(|d| d.freq).map(|g| 1200.0 * (g / f).log2()).collect()
    }

    #[test]
    fn flatten_is_steady_on_a_wobbly_voice() {
        // Vibrato, drift and jitter all come out flat on the note, in both qualities
        for hq in [false, true] {
            let s = settings_with(|s| {
                s.hq = hq;
                s.flatten = true;
                s.flat_note = 57;
            });
            let mut e = Engine::new(SR);
            e.set(&s);
            e.reset();
            let y: Vec<f32> = wobbly_voice(196.0, 3.0).into_iter().map(|x| e.process(x)).collect();
            let want = 440.0 * 2f32.powf((57.0 - 69.0) / 12.0);
            let c = cents_track(&y[SR as usize..], want);
            let mean = c.iter().sum::<f32>() / c.len() as f32;
            let sd = (c.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / c.len() as f32).sqrt();
            let worst = c.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
            assert!(mean.abs() < 3.0 && sd < 3.0 && worst < 10.0, "hq {hq}: mean {mean:.1} sd {sd:.1} worst {worst:.1} cents");
        }
    }

    #[test]
    fn a_sequencer_steps_the_pitch() {
        let s = settings_with(|s| {
            let l = &mut s.mods.lfo[1];
            l.kind = LfoKind::Seq;
            l.steps = 2;
            l.seq[0] = 0.0;
            l.seq[1] = 7.0;
            l.smooth_s = 0.001;
            s.norm[Dest::M2Rate.index()] = Span::of(Dest::M2Rate).norm(1.0);
            s.slots[Dest::Pitch.index()][0] = Slot { source: ModSource::M2, depth: 1.0 };
        });
        // One step per second: the second step is a fifth up
        let y = render(&s, 200.0, 2.0);
        let low = pitch_of(&y[12_000..44_000]);
        let high = pitch_of(&y[60_000..92_000]);
        assert!((low / 200.0 - 1.0).abs() < 0.01, "{low}");
        assert!((high / (200.0 * 1.4983) - 1.0).abs() < 0.01, "{high}");
    }

    #[test]
    fn modulators_modulate_each_other() {
        // M2 at full level on M1's Level: M1's level follows M2
        let mut e = Engine::new(SR);
        let s = settings_with(|s| {
            s.mods.lfo[1].shape = crate::params::LfoShape::Square;
            s.norm[Dest::M1Level.index()] = 0.5;
            s.slots[Dest::M1Level.index()][0] = Slot { source: ModSource::M2, depth: 1.0 };
        });
        e.set(&s);
        e.reset();
        let mut seen = (f32::MAX, f32::MIN);
        for n in 0..96_000 {
            e.process(vowel(200.0, n));
            let v = e.values[Dest::M1Level.index()];
            seen = (seen.0.min(v), seen.1.max(v));
        }
        assert!(seen.0 < 0.05 && seen.1 > 0.95, "{seen:?}");
    }

    #[test]
    fn mix_and_dry_follow_the_control() {
        let s = settings_with(|s| s.norm[Dest::Mix.index()] = 0.25);
        let mut e = Engine::new(SR);
        e.set(&s);
        e.reset();
        for n in 0..4800 {
            e.process(vowel(200.0, n));
        }
        assert!((e.mix() - 0.25).abs() < 1e-3);
        assert_eq!(e.dry_gain(), 1.0);
    }

    #[test]
    #[ignore]
    fn cpu_report() {
        for hq in [false, true] {
            let s = settings_with(|s| {
                s.hq = hq;
                set_pitch(s, 3.0);
                s.norm[Dest::Formant.index()] = Span::of(Dest::Formant).norm(-2.0);
                s.slots[Dest::Pitch.index()][0] = Slot { source: ModSource::M1, depth: 0.2 };
            });
            let mut e = Engine::new(SR);
            e.set(&s);
            e.reset();
            let n = 48_000 * 10;
            let t = std::time::Instant::now();
            let mut acc = 0.0;
            for i in 0..n {
                acc += e.process(vowel(200.0, i));
            }
            println!("hq {hq}: {:.2}% of a core ({acc})", t.elapsed().as_secs_f64() / 10.0 * 100.0);
        }
    }
}
