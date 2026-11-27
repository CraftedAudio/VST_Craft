//! Band operations: splitting a band at a frequency and removing bands. Bands always cover the
//! whole spectrum, separated by crossovers, so these shift the following bands' settings.

use crate::params::{BandParams, KilnParams, MAX_BANDS, MAX_FREQ, MIN_FREQ};
use crate::targets::{split_band_key, BAND_KEYS};
use craft_gui::widgets::set_param;
use craft_mod::patch::{Patch, SourceKind, Trigger};
use craft_mod::ModUi;
use nice_plug::prelude::*;

/// Narrowest band, in octaves.
pub const MIN_WIDTH_OCT: f32 = 1.0 / 6.0;

pub fn count(params: &KilnParams) -> usize {
    (params.band_count.value() as usize).clamp(1, MAX_BANDS)
}

/// The frequency range of band `k`.
pub fn edges(params: &KilnParams, k: usize) -> (f32, f32) {
    let n = count(params);
    let lo = if k == 0 { MIN_FREQ } else { params.crossovers[k - 1].freq.value() };
    let hi = if k + 1 >= n { MAX_FREQ } else { params.crossovers[k].freq.value() };
    (lo, hi.max(lo))
}

pub fn band_at(params: &KilnParams, freq: f32) -> usize {
    let n = count(params);
    (0..n).find(|&k| freq < edges(params, k).1).unwrap_or(n - 1)
}

/// Copies every setting of band `from` into band `to` (solo is not copied).
pub fn copy_band(setter: &ParamSetter, params: &KilnParams, from: usize, to: usize) {
    let (a, b): (&BandParams, &BandParams) = (&params.bands[from], &params.bands[to]);
    set_param(setter, &b.enabled, a.enabled.value());
    set_param(setter, &b.mute, a.mute.value());
    set_param(setter, &b.solo, false);
    set_param(setter, &b.style, a.style.value());
    for (src, dst) in [
        (&a.drive, &b.drive),
        (&a.drive_pan, &b.drive_pan),
        (&a.mix, &b.mix),
        (&a.feedback, &b.feedback),
        (&a.feedback_freq, &b.feedback_freq),
        (&a.dynamics, &b.dynamics),
        (&a.bass, &b.bass),
        (&a.mid, &b.mid),
        (&a.treble, &b.treble),
        (&a.presence, &b.presence),
        (&a.level, &b.level),
        (&a.level_pan, &b.level_pan),
    ] {
        set_param(setter, dst, src.value());
    }
}

fn copy_crossover(setter: &ParamSetter, params: &KilnParams, from: usize, to: usize) {
    let (a, b) = (&params.crossovers[from], &params.crossovers[to]);
    set_param(setter, &b.freq, a.freq.value());
    set_param(setter, &b.slope, a.slope.value());
}

/// Moves the modulation of band and crossover targets along when bands are inserted or removed.
/// `band` and `crossover` map an old index to the new one (`None`: the target goes away).
fn remap(patch: &mut Patch, band: impl Fn(usize) -> Option<usize>, crossover: impl Fn(usize) -> Option<usize>) {
    patch.remap_params(|key| match split_band_key(key) {
        Some(("xfreq", j)) => crossover(j).map(|j| format!("xfreq_{}", j + 1)),
        Some((base, k)) if BAND_KEYS.contains(&base) => band(k).map(|k| format!("{base}_{}", k + 1)),
        _ => Some(key.to_string()),
    });
    // Sources triggered by a band input follow their band (or fall back to the main input)
    for s in &mut patch.sources {
        let trigger = match &mut s.kind {
            SourceKind::Eg(e) => &mut e.trigger,
            SourceKind::Ef(e) => &mut e.trigger,
            _ => continue,
        };
        if let Trigger::Band(k) = *trigger {
            *trigger = band(k as usize).map_or(Trigger::Input, |k| Trigger::Band(k as u8));
        }
    }
}

/// Splits the band at `freq` into two. The new (upper) band copies the split band's settings.
/// Returns the index of the new band.
pub fn split(setter: &ParamSetter, params: &KilnParams, mods: &mut ModUi, freq: f32) -> Option<usize> {
    let n = count(params);
    if n >= MAX_BANDS {
        return None;
    }
    let k = band_at(params, freq);
    let (lo, hi) = edges(params, k);
    let min = 2f32.powf(MIN_WIDTH_OCT);
    if freq < lo * min || freq > hi / min {
        return None;
    }
    // Shift the bands and crossovers above up by one (parameter values are read before any of
    // these writes arrive, so the order doesn't matter)
    for i in (k + 1..n).rev() {
        copy_band(setter, params, i, i + 1);
    }
    for j in (k..n - 1).rev() {
        copy_crossover(setter, params, j, j + 1);
    }
    copy_band(setter, params, k, k + 1);
    set_param(setter, &params.crossovers[k].freq, freq);
    set_param(setter, &params.band_count, (n + 1) as i32);
    // The bands above move up; the split band keeps its modulation
    mods.edit(|p| remap(p, |i| Some(if i > k { i + 1 } else { i }), |j| Some(if j >= k { j + 1 } else { j })));
    Some(k + 1)
}

/// Removes band `k`; its neighbor takes over its frequency range.
pub fn remove(setter: &ParamSetter, params: &KilnParams, mods: &mut ModUi, k: usize) {
    let n = count(params);
    if n <= 1 || k >= n {
        return;
    }
    // The band's lower crossover goes away (or its upper one for the first band)
    let gone = if k == 0 { 0 } else { k - 1 };
    for i in k..n - 1 {
        copy_band(setter, params, i + 1, i);
    }
    for j in gone..n - 2 {
        copy_crossover(setter, params, j + 1, j);
    }
    set_param(setter, &params.band_count, (n - 1) as i32);
    let shift = |i: usize, gone: usize| match i.cmp(&gone) {
        std::cmp::Ordering::Less => Some(i),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(i - 1),
    };
    mods.edit(|p| remap(p, |i| shift(i, k), |j| shift(j, gone)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_mod::patch::Target;

    fn keys(p: &Patch) -> Vec<String> {
        p.slots.iter().filter_map(|s| if let Target::Param(k) = &s.target { Some(k.clone()) } else { None }).collect()
    }

    #[test]
    fn modulation_follows_bands() {
        let mut p = Patch::default();
        let x = p.add_source(SourceKind::Xlfo(Default::default())).unwrap();
        let eg = p.add_source(SourceKind::Eg(craft_mod::patch::Eg { trigger: Trigger::Band(2), ..Default::default() })).unwrap();
        for key in ["drive_1", "level_3", "xfreq_2", "mix"] {
            p.connect(x, 0, Target::Param(key.into()), 0.5).unwrap();
        }
        // Split band 2 (index 1): band 3 becomes band 4, crossover 2 becomes 3
        let k = 1;
        remap(&mut p, |i| Some(if i > k { i + 1 } else { i }), |j| Some(if j >= k { j + 1 } else { j }));
        assert_eq!(keys(&p), ["drive_1", "level_4", "xfreq_3", "mix"]);
        assert!(matches!(&p.source(eg).unwrap().kind, SourceKind::Eg(e) if e.trigger == Trigger::Band(3)));

        // Remove band 4 (index 3) and its lower crossover (index 2)
        let shift = |i: usize, gone: usize| match i.cmp(&gone) {
            std::cmp::Ordering::Less => Some(i),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(i - 1),
        };
        remap(&mut p, |i| shift(i, 3), |j| shift(j, 2));
        assert_eq!(keys(&p), ["drive_1", "mix"]);
        assert!(matches!(&p.source(eg).unwrap().kind, SourceKind::Eg(e) if e.trigger == Trigger::Input));
    }
}
