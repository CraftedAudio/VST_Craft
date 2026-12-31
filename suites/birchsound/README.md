# birchsound

Spectral mixing tools. CLAP IDs start with `com.birchsound`, VST3 class IDs with `BirchSnd`, and
user files live in `Documents\birchsound`.

## Plugins

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/smoother_hero.png"><img src="../../tools/manuals/screens/smoother_hero.png" alt="Smoother" width="360"></a> | **Smoother** (`plugins/smoother`) | Adaptive resonance suppressor: finds ringing, harsh and boomy frequencies as they come and go and cuts only those, with eight nodes, harmonic and transient protection, Learn and Freeze, and a no-latency mode |
| <a href="../../tools/manuals/screens/fuller_hero.png"><img src="../../tools/manuals/screens/fuller_hero.png" alt="Fuller" width="360"></a> | **Fuller** (`plugins/fuller`) | Adaptive tone shaper: keeps evening out the balance of a sound around its own trend, with four tone controls, a squash range, mid/side, noise guard, Learn and Freeze, and a no-latency mode |
| <a href="../../tools/manuals/screens/crisper_hero.png"><img src="../../tools/manuals/screens/crisper_hero.png" alt="Crisper" width="360"></a> | **Crisper** (`plugins/crisper`) | Adaptive transient processor: turns clicks and hits down or up only at the frequencies they are made of, or both at once, with a five-node sensitivity curve, three window lengths, Ignore Notes, mid/side, Clip Safe and a no-latency mode |

## Layout

- `crates/birchsound_kit`: suite identity, the light birch theme, the brand artwork (`mark`: icon
  and wordmark, compiled in from `art/`, plugin-sized copies of the files in
  `manuals/images/birchsound`; regenerate `art/` if the brand files change), and the widgets, drawn
  into rectangles with a scale factor.
- `crates/birchsound_dsp`: signal processing, free of nice-plug.
  - `grid`: the 240 analysis bands (24 per octave from 20 Hz) and the two FFT sizes behind them.
  - `analysis`: what the engines share: the two-window spectrum measurement, the learned curve,
    loudness meters and ramps.
  - `balance`: Fuller's correction: the trend of the input, the tone controls, squash, noise guard.
  - `clip`: the soft clipper behind Crisper's Clip Safe.
  - `curve`: the nodes' depth curve, limits and direction.
  - `detect`: finds the resonances and turns them into cuts; note tracking and onset detection for
    the two Protect controls.
  - `fir`: turns the cuts into a minimum, linear or mixed phase filter and runs it without latency.
  - `transient`: finds transients per band and turns them into cuts and boosts.
  - `smoother`, `fuller`, `crisper`: the engines: settings, latency, stereo, learn and freeze,
    output.

## Smoother

`com.birchsound.smoother`, VST3 `BirchSndSmoother`.

- Method, all from published research (cited in the module docs): each band's level is compared
  with an average of its surroundings (Grachten, Deruty and Tanguy, ISMIR 2019); filters run in
  partitions without delay (Gardner, JAES 1995); low latency mode uses lopsided analysis windows
  (Mauler and Martin, EUSIPCO 2007); onsets follow the tutorial of Bello et al. (IEEE 2005).
- Windows of 4096 and 1024 samples, blended between 1.2 and 3.6 kHz; sizes double at 88.2 kHz and
  again at 176.4 kHz.
- Latency: 2048 samples at 44.1/48 kHz, 3072 with Linear, 0 with Low Latency at every rate.
- CPU at 48 kHz, stereo: Normal 2.4 %, High 4.2 %, Ultra 7.9 % of one core; at 192 kHz 12 to 28 %.
- A node's depth scales the Depth control in its range (0 dB = as set), up to an effective 15.
- A frozen curve scales with Depth and ignores the nodes, except their Max Cut. It is saved with the
  project, not in presets. Auto Gain only raises, by up to 12 dB.
- The settings menu applies to every instance and is kept in
  `Documents\birchsound\Smoother\Settings.json`.
- Debug standalone: `FP_TEST_SIGNAL=1`, `FP_PRESET="<name>"`, `FP_PARAMS="depth=7;mode=Hard"`,
  `FP_SELECT=<node 1-8>`.
- Not yet tried in a DAW. Mono and stereo only; no surround.

## Fuller

`com.birchsound.fuller`, VST3 `BirchSndFuller01`.

- Method: the same analysis as Smoother, with band powers corrected to power per 1/24 octave. A
  weighted least-squares line through the levels gives the input's level and slope (spectral slope:
  Peeters et al., JASA 2011); the correction moves the smoothed spectrum toward that line plus the
  tone controls. Bands far below the line count as empty and are not boosted.
- Amount: 0 to 7 moves up to 75 % of the way, with finer steps below 3, and ignores level; 7 to 10
  goes to 90 % and adds upward and downward compression around a threshold shaped by the
  A-weighting curve. Squash Cal 0 dB suits -18 LUFS, which is what its Set button aims for.
- Noise Guard: no boosts more than 80 dB (at 0+ %) to 30 dB (at 100 %) below the loudest band of
  the recent past.
- Normal and High use mixed-phase filters: broad moves without phase shift, detail with minimum
  phase. High halves the update interval and resolves about 1/2 octave instead of 4/5.
- Latency: 2048 samples at 44.1/48 kHz, 0 with Low Latency at every rate.
- CPU at 48 kHz, stereo: Normal 2.9 %, High 5.2 % of one core; at 192 kHz 12 to 18 %.
- Measured at Amount 7: even noise stays within about 0.3 dB, and a 10 dB bump or dip one octave
  wide is corrected by about 5 dB. At Amount 10, 14 dB of level difference becomes 5.5 dB.
- A frozen curve scales with Amount and ignores the tone controls, range and focus.
- Debug standalone: as for Smoother, except `FP_SELECT`.
- Not yet tried in a DAW. Mono and stereo only.

## Crisper

`com.birchsound.crisper`, VST3 `BirchSndCrisper1`.

- Method: a band holds a transient while it is louder than its own maximum of the recent past (25
  to 55 ms, up to one window ago, over neighboring bands too; Boeck and Widmer, DAFx-13). Steady
  noise, voice pulses, vibrato and slides stay below that maximum, so they need no exceptions.
- Windows (at 44.1/48 kHz): 256, 512 or 1024 samples, eight measurements per window at Normal,
  16 at High, 32 at Ultra. Filters: 256, 1024 or 2048 taps, minimum or linear phase.
- Ignore Notes goes by how suddenly a rise begins and how uneven the spectrum is. Its limits were
  set on four vocal recordings with `examples/crisper_lab.rs`. There, at 100 % and with the Short
  window, notes changed by more than 3 dB fell from 32 to 7 %, clicks from 45 to 39 %.
- Latency: half a window (128, 256 or 512 samples), plus half the filter with Linear (128, 512 or
  1024). 0 with Low Latency at every rate.
- CPU at 48 kHz, stereo: Normal 2.8 to 4.1 %, High 6 %, Ultra 11 to 13 % of one core; at 192 kHz
  9 to 33 %.
- Clip Safe oversamples only what the clipper changes, so it adds no delay.
- Debug standalone: as for Smoother, with `FP_SELECT=<1 to 5>` (Low Cut, three bands, High Cut).
- Not yet tried in a DAW. Mono and stereo only, no side chain.

```
cargo run --release -p birchsound_dsp --example crisper_lab -- <wav files>
cargo test -p birchsound_dsp --release
cargo test -p birchsound_dsp --release -- --ignored --nocapture   # CPU
cargo run -p smoother --features standalone -- --backend dummy
cargo xtask bundle-suite birchsound --release
```
