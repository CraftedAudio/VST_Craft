# birchsound

Spectral mixing tools. CLAP IDs start with `com.birchsound`, VST3 class IDs with `BirchSnd`, and
user files live in `Documents\birchsound`.

## Plugins

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/smoother_hero.png"><img src="../../tools/manuals/screens/smoother_hero.png" alt="Smoother" width="360"></a> | **Smoother** (`plugins/smoother`) | Adaptive resonance suppressor: finds ringing, harsh and boomy frequencies as they come and go and cuts only those, with eight nodes, harmonic and transient protection, Learn and Freeze, and a no-latency mode |

## Layout

- `crates/birchsound_kit`: suite identity, the light birch theme, the brand artwork (`mark`: icon
  and wordmark, compiled in from `art/`, plugin-sized copies of the files in
  `manuals/images/birchsound`; regenerate `art/` if the brand files change), and the widgets, drawn
  into rectangles with a scale factor.
- `crates/birchsound_dsp`: signal processing, free of nice-plug.
  - `grid`: the 240 analysis bands (24 per octave from 20 Hz) and the two FFT sizes behind them.
  - `curve`: the nodes' depth curve and limits.
  - `detect`: finds the resonances and turns them into cuts; note tracking and onset detection for
    the two Protect controls.
  - `fir`: turns the cuts into a minimum or linear phase filter and runs it without latency.
  - `smoother`: the engine (`Smoother`, `Settings`), latency, stereo, learn and freeze.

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

```
cargo test -p birchsound_dsp --release
cargo test -p birchsound_dsp --release -- --ignored --nocapture   # CPU
cargo run -p smoother --features standalone -- --backend dummy
cargo xtask bundle-suite birchsound --release
```
