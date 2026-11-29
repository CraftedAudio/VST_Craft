# Aldebaran Audio

Vocal pitch correction, key detection and vocal effects. CLAP IDs start with `com.aldebaranaudio`, VST3 class IDs with `Aldebrn`,
and user files live in `Documents\Aldebaran Audio`.

## Plugins

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/vocalpitch_rt_hero.png"><img src="../../tools/manuals/screens/vocalpitch_rt_hero.png" alt="VocalPitch RT" width="360"></a> | **VocalPitch RT** (`plugins/vocalpitch_rt`) | Real-time pitch correction for voices and solo instruments, from natural tuning to the hard-tuned sound, with zero latency available |
| <a href="../../tools/manuals/screens/vocalpitch_pro_hero.png"><img src="../../tools/manuals/screens/vocalpitch_pro_hero.png" alt="VocalPitch Pro" width="360"></a> | **VocalPitch Pro** (`plugins/vocalpitch_pro`) | Graphical pitch and timing editor: real-time tuning to the key, note-by-note editing on a pitch graph, timing fixes, up to four harmonies |
| <a href="../../tools/manuals/screens/keysense_hero.png"><img src="../../tools/manuals/screens/keysense_hero.png" alt="KeySense" width="360"></a> | **KeySense** (`plugins/keysense`) | Key, scale, reference tuning and tempo detection; sends the key to every Aldebaran tuner in the project |
| <a href="../../tools/manuals/screens/chorale_hero.png"><img src="../../tools/manuals/screens/chorale_hero.png" alt="Chorale" width="360"></a> | **Chorale** (`plugins/chorale`) | Choir effect: one voice becomes 4 to 32 singers, each with its own pitch, timing, vibrato and voice, placed on a stage |
| <a href="../../tools/manuals/screens/tandem_hero.png"><img src="../../tools/manuals/screens/tandem_hero.png" alt="Tandem" width="360"></a> | **Tandem** (`plugins/tandem`) | Vocal doubler: a second voice or a pair, with its own pitch, timing, vibrato and timbre, in unison or an octave away |

## Layout

- `crates/aldebaran_kit`: suite identity, theme (the brand's navy and orange), the widget set, the
  brand mark, `Canvas` (a fixed design size scaled uniformly to the window), and `keybus`: KeySense
  sends a key over it and every tuner with Receive Key on takes it. The plugins are separate files
  and may run in separate processes, so a send is a small file in `%TEMP%\Aldebaran Audio`, watched
  by a thread in each receiver. `KeyReceiver` hands keys to the GUI thread (the plugin's
  `execute_gui` task) and sets them through the editor's GUI context once it has opened (so the
  host hears of the change), or directly in the parameters before that.
- `crates/aldebaran_dsp`: the tuning engine. Since 2026-11-19 it lives in the shared
  `crates/craft_tune` (Breakers Audio's B-Pitch plugins use it too) and `aldebaran_dsp` re-exports
  it, so the paths below (`aldebaran_dsp::tuner`, ...) still work. Kept free of nice-plug so a
  non-real-time graphical editor can share it:
  - `notes`: note names (middle C = C3), keys, the 15 scales, per-note states (included, removed,
    bypassed) and the nearest-target search;
  - `vibrato`: the vibrato analyzer (note center versus vibrato, Narrow/Wide threshold, depth)
    and the vibrato generator;
  - `correct`: the corrector (target hysteresis, Retune Speed, Humanize, Expression zone,
    Preserve Vibrato, Cut/Boost; Modern and Classic);
  - `detect`: vocal ranges, range detection and key detection;
  - `tuner`: the real-time engine (YIN every 3 ms, the shared pitch tracker, per-range PSOLA
    shifters for the Live, Low Latency and High Quality modes, the generated vibrato's loudness
    and brightness). Formants move by reshaping each grain's spectral envelope
    (`craft_dsp::psola::FormantShifter`, one per tuner, shared by all its voices).
    `tests/formant_ab.rs` in VocalPitch Pro renders a vocal with the old and new formant methods
    for listening (`FP_AB_IN`, `FP_AB_OUT`, `FP_AB_START`, `FP_AB_SECONDS`).
- `crates/aldebaran_dsp` also has `harmony` (the four-voice Harmony Player), `graph` (Graph
  mode's tracked pitch, Note/Curve/Line objects, rendering, creating objects from audio, Auto
  mode or MIDI, compact storage) and `warp` (time correction: the warp map with Point/Region
  moves and a streaming WSOLA stretcher).
- `plugins/vocalpitch_rt`: **VocalPitch RT**, real-time pitch correction.
- `plugins/vocalpitch_pro`: **VocalPitch Pro**, Auto mode (the tuner plus Advanced vibrato and
  scale controls, MIDI To Notes / Learn Scale, the Harmony Player) and Graph mode (tracking from
  host playback, objects, per-object Retune/Vibrato/Formant, time correction). A background
  worker files captures into the `GraphDoc` (saved with the project; Pitch & Time audio as WAVs in
  `Documents\Aldebaran Audio\VocalPitch Pro\Captures`) and hands rendered correction tables to the
  audio thread without allocating there. Preferences > Captured Audio shows the folder's size
  and exports, imports, archives or deletes captures; every open instance registers the files it
  uses (`captures.rs`), so archiving and deleting only touch files no open instance needs.
  Extra debug helpers: `FP_DEMO` (a tracked demo phrase
  with notes) and `FP_TRACK` (Track Pitch & Time armed at startup); `FP_SHOT=advanced|scale|
  settings|prefs`.
- `plugins/keysense`: **KeySense**, key, scale, reference tuning and tempo detection for whole
  mixes, which sends the key to the tuners. The analysis is `craft_tune::songkey` (spectral peaks
  of 0.74 s frames at about 11 kHz: tuning from their offsets on a circle, the key from a
  pitch-class profile against overtone-aware major and minor templates) and `craft_tune::beat`
  (a band-normalized onset envelope, its autocorrelation scored over four beats, then fitted
  over up to 16 beats). The audio thread only decimates into a ring; `engine.rs` runs Listen mode
  and sends on a worker thread, `file.rs` decodes WAV/AIFF/FLAC/MP3 (symphonia) on its own thread.
  Key / Scale and Send to Tuners are parameters, so key changes can be automated (a rise of Send
  sends). Debug helpers: `FP_TEST_SIGNAL` (a song at 96 BPM, played as if the transport runs)
  and `FP_SHOT=settings|keys`.
- `plugins/chorale`: **Chorale**, one voice into a choir of 4 to 32 singers placed on a stage.
  The engine is `craft_tune::choir`: one YIN + pitch tracker + PSOLA analysis feeds a `Voice`
  per singer. Each singer has a fixed character per seed (sharp/flat, late/early, formants,
  level, vibrato rate/depth/onset), spread over the singers with van der Corput sequences so
  every power-of-two prefix (4, 8, 16) is balanced. Pitch offsets are redrawn per phrase and
  note and glided onto; timing is redrawn per phrase and only moves while unvoiced (slew-limited
  while voiced so held notes don't bend). Distance (depth x Depth) sets level, delay and a
  one-pole air filter; the room (`craft_tune::room`: stereo early reflections and a 4-line FDN)
  hears every singer at about the same level. The `FormantShifter` keeps six grain envelopes
  (singers' grains interleave), which makes Timbre cheap. `stage.rs` holds the persisted stage:
  an arrangement per choir size (Arc, Rows, Line, Cluster or Custom) and the seed; the audio
  thread copies it with `try_read` when the editor bumps `stage_version`. Sections are
  parameters (`level_N`, `mute_N`, `solo_N`). Debug helper: `FP_TEST_SIGNAL` (a sung phrase).
  `cargo test -p craft_tune --release -- --ignored choir_cpu --nocapture` prints the CPU use.
- `plugins/tandem`: **Tandem**, double tracking: one double or a mirrored pair. The engine is
  `craft_tune::doubler`: per vocal range and latency mode (High Quality, Low Latency) a YIN,
  PSOLA analysis and a `Voice` per double, all allocated up front; switching fades out, swaps
  and fades in, and the plugin reports the new latency. A double's pitch offset is drawn per
  note and phrase and glided onto; its timing per word (drawn when the voice stops being
  voiced) and its delay only moves quickly where the delayed double is unvoiced (a voiced flag
  is kept beside the delay line). High Quality delays everything by 15 ms more so a double can
  be early. Vibrato scales the voice's `pitch - center`; octaves multiply the PSOLA ratio
  (formants stay). The sibilance tamer measures the input's power above 4.5 kHz against the
  whole, and its gain is delayed to land 2 ms before the sibilant reaches the doubles. The
  editor's scope reads engine frames from a lock-free ring (`Trace`, one per 3 ms hop).
  Debug helper: `FP_TEST_SIGNAL` (a sung phrase with an "s" in each gap).
  `cargo test -p craft_tune --release -- --ignored doubler_cpu --nocapture` prints the CPU use.
- `template/`: what `cargo xtask new aldebaran "<Name>"` copies.

## VocalPitch RT

Real-time pitch correction for voices and solo instruments, mono or stereo, with MIDI note input.

- Latency: Live 0, Low Latency 112 samples at 48 kHz (Classic 37), High Quality 3.6 periods of the
  range's lowest note (about 45 ms for Alto/Tenor).
- Hard tuning sets the output period exactly; slower correction scales the voice's own cycles,
  so its natural detail survives.
- Presets hold the sound only; range, key, scale, keyboard edits, reference pitch and MIDI
  Targets are left alone (`factory::NOT_IN_PRESETS`).
- Debug-build helpers for screenshots: `FP_TEST_SIGNAL` (a sung phrase, a little out of tune),
  `FP_PRESET=<factory preset>`, `FP_PARAMS="id=value;..."` and
  `FP_SHOT=vibrato|settings|help|scale|range`.

```
cargo test -p craft_tune --release
cargo test -p craft_tune --release cpu_report -- --ignored --nocapture
cargo run -p vocalpitch_rt --features standalone --release -- --backend dummy
cargo xtask bundle-suite aldebaran --release
```
