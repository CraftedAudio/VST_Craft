//! Debug builds only: a demo session for the standalone (which has a single instance). With
//! `FP_DEMO` set, the instance becomes a lead vocal (REF 1) and four more tracks join without an
//! audio thread: two doubles of the lead, a harmony (REF 2) and its double, each sung a little
//! early or late, rushed or dragged, and off pitch.

use crate::model::{Role, Span, TrackState};
use crate::session::{lock, write, Registry, Slot};
use std::f32::consts::TAU;
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};

const RATE: f32 = 48_000.0;

/// The melody: (start, length) in seconds and the note in semitones above A2 (110 Hz).
const NOTES: [(f32, f32, f32); 14] = [
    (0.5, 0.42, 10.0),
    (1.0, 0.30, 12.0),
    (1.4, 0.80, 14.0),
    (2.5, 0.35, 12.0),
    (2.95, 0.35, 10.0),
    (3.4, 1.10, 7.0),
    (5.0, 0.40, 10.0),
    (5.5, 0.30, 12.0),
    (5.9, 0.75, 15.0),
    (6.9, 0.35, 14.0),
    (7.35, 0.35, 12.0),
    (7.8, 1.30, 10.0),
    (9.6, 0.45, 7.0),
    (10.15, 1.20, 5.0),
];

/// A pseudo-random value in -1..1.
fn rnd(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 32767.5 - 1.0
}

/// One take of the melody: `interval` semitones from the lead, with timing and pitch wobbles
/// drawn from `seed`.
fn take(seed: u32, interval: f32, jitter: f32, detune: f32, bright: f32) -> Vec<f32> {
    let len = (12.5 * RATE) as usize;
    let mut out = vec![0.0f32; len];
    let mut noise = seed;
    for (k, (start, dur, note)) in NOTES.iter().enumerate() {
        let k = k as u32 + seed * 31;
        let s = start + jitter * rnd(k * 7 + 1);
        let d = dur * (1.0 + 0.6 * jitter * rnd(k * 7 + 2));
        let cents = detune * rnd(k * 7 + 3);
        let f = 110.0 * 2f32.powf((note + interval) / 12.0 + cents / 1200.0);
        let gains: Vec<f32> = (1..=30)
            .map(|h| {
                let x = h as f32 * f;
                (0.25 / h as f32 + 1.0 / (1.0 + ((x - 650.0) / 160.0).powi(2)) + 0.7 / (1.0 + ((x - 1100.0 * bright) / 220.0).powi(2)) + 0.25 / (1.0 + ((x - 2600.0) / 400.0).powi(2))) * (x < 12_000.0) as u8 as f32
            })
            .collect();
        let (a, b) = ((s * RATE) as usize, (((s + d) * RATE) as usize).min(len));
        let mut phase = 0.0f32;
        for (i, o) in out[a..b].iter_mut().enumerate() {
            let t = i as f32 / RATE;
            let env = (t / 0.03).min(1.0) * ((d - t) / 0.06).clamp(0.0, 1.0);
            let vib = 1.0 + 0.004 * (TAU * 5.2 * t).sin() * (t / 0.4).min(1.0);
            phase = (phase + f * vib / RATE) % 1.0;
            let v: f32 = gains.iter().enumerate().map(|(h, g)| g * (TAU * (h + 1) as f32 * phase).sin()).sum();
            *o = 0.11 * env * v;
        }
        // A consonant before every other note: a burst of hiss
        if k % 2 == 0 {
            let c0 = a.saturating_sub((0.07 * RATE) as usize);
            for (i, o) in out[c0..a].iter_mut().enumerate() {
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let w = (i as f32 / (a - c0) as f32 * std::f32::consts::PI).sin();
                *o += 0.05 * w * (noise as f32 / u32::MAX as f32 - 0.5);
            }
        }
    }
    out
}

/// Turns the session into the demo.
pub fn fill(reg: &Arc<Registry>, own: &Arc<Slot>) {
    let parts: [(&str, Role, u8, u32, f32, f32, f32, f32); 5] = [
        ("Lead Vocal", Role::Ref, 1, 1, 0.0, 0.0, 0.0, 1.0),
        ("Double 1", Role::Sync, 1, 2, 0.0, 0.05, 25.0, 0.95),
        ("Double 2", Role::Sync, 1, 3, 0.0, 0.07, 30.0, 1.08),
        ("Harmony", Role::Ref, 2, 4, 4.0, 0.03, 10.0, 1.0),
        ("Harmony Dbl", Role::Sync, 2, 5, 4.0, 0.06, 25.0, 1.05),
    ];
    for (i, (name, role, group, seed, interval, jitter, detune, bright)) in parts.iter().enumerate() {
        let slot = if i == 0 {
            own.clone()
        } else {
            let state = Arc::new(RwLock::new(TrackState::default()));
            let globals = Arc::new(RwLock::new(Default::default()));
            reg.join(state, globals, crate::model::new_id()).0
        };
        {
            let mut st = write(&slot.state);
            st.name = (*name).into();
            st.name_edited = true;
            st.role = *role;
            st.group = *group;
            st.order = i as u32;
            st.capture = false;
            match i {
                // An ignored breath in the lead (and its outline over the doubles)
                0 => {
                    st.ignore.push(Span::new(4.62, 4.85));
                    st.overlay = true;
                }
                // A bypassed stretch on the first double
                1 => st.bypass.push(Span::new(9.5, 10.0)),
                // A sync marker on the second double
                2 => st.markers.push(crate::model::Marker { id: 1, src: 5.86, at: 5.9, home: 5.86, left: 0.15, right: 0.15 }),
                // A looser second half on the harmony double
                4 => {
                    st.split_at(5.0);
                    st.regions[1].time = 70.0;
                }
                _ => {}
            }
        }
        let audio = take(*seed, *interval, *jitter, *detune, *bright);
        write(&slot.take).write(0, &audio);
        lock(&slot.info).take_rev = 1;
        let peaks = crate::capture::Peaks::new(&audio, 0);
        *write(&slot.take_peaks) = Some(Arc::new(peaks));
    }
    reg.sample_rate.store(RATE, Ordering::Relaxed);
    reg.touch();
}
