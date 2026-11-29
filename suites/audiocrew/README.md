# Audio Crew

Creative and modulation effects. CLAP IDs start with `com.audiocrew`, VST3 class IDs with
`AudioCrw`, and user files live in `Documents\Audio Crew`.

## Plugins

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/soundsculptor_hero.png"><img src="../../tools/manuals/screens/soundsculptor_hero.png" alt="SoundSculptor" width="360"></a> | **SoundSculptor** (`plugins/soundsculptor`) | Shaped multi-effect: twelve effects and two tools in a chain, moved by drawn waves and by the music, in up to three bands |
| <a href="../../tools/manuals/screens/dragtime_hero.png"><img src="../../tools/manuals/screens/dragtime_hero.png" alt="DragTime" width="360"></a> | **DragTime** (`plugins/dragtime`) | Tape-style slowdown: half-speed, third-speed and slower, locked to the song |
| <a href="../../tools/manuals/screens/powerdown_hero.png"><img src="../../tools/manuals/screens/powerdown_hero.png" alt="PowerDown" width="360"></a> | **PowerDown** (`plugins/powerdown`) | Tape stops, dives, stutters and backspins in time with the song |

## Layout

- `crates/audiocrew_kit`: suite identity, the navy theme with an accent per module
  (`theme::Palette`, `brand`, `accents`), the brand artwork (`mark`: the Icon mark and the
  Primary logo's wordmark as an alpha mask, compiled in from `art/`, which holds plugin-sized
  copies of the files in `Manuals/Images/Audio Crew`; regenerate `art/` if the brand files
  change), and widgets drawn into rectangles with a scale factor (knob, slider, group,
  segmented switch, button).
- `crates/audiocrew_dsp`: signal processing, free of nice-plug. `sculpt` is SoundSculptor's
  engine:
  - `patch` (chain, modules, bands, lanes, timing, envelopes, palette, trigger setup; serde),
    `wave` (drawn waves: points with hard/medium/soft corners and bent segments, editing),
    `presets` (built-in waves, module defaults, Quick Presets), `compile` (the patch rendered
    for the audio thread).
  - `lfo` (clock per band: Beats/Hertz/Pitch, Sync/MIDI/Audio, one-shot; lanes: swing,
    chance, shift, envelope add/multiply/duck, smoothing), `env` (followers, detection
    filters), `bands` (6/12/24 dB splits that sum flat), `trigger` (transient detection, three
    algorithms).
  - `fx`: Time, Pitch (granular, PSOLA vocals/drums, rotary), Drive (12 styles, 2x
    oversampled), Noise, Reverb (convolution), Filter (clean/warm SVF), Flow, Crush, Volume,
    Pan, Width, Echo, Compressor.
  - `noisegen` (34 generated noises), `irgen` (38 generated impulse responses and the
    Decay/Size/Gated shaping), `engine` (runs the chain; 10 ms look-ahead while any module
    uses the Audio trigger), `shared` (patch hand-over, display data, resource slots).

Nothing is allocated or freed on the audio thread: big buffers (Time, Echo, reverb
convolvers, noises, impulse responses) are requested by the engine and built by the plugin's
background loader; the engine swaps them in and leaves what it replaces for the loader to drop.

## Plugins

### SoundSculptor

Shaped multi-effect (`com.audiocrew.soundsculptor`, VST3 `AudioCrwSculpt01`), built
2026-11-23 from the original design.

- 14 modules (12 effects, Compressor and Scope tools), one of each, in any order; up to three
  bands each; drawn LFO waves per lane and band; envelope followers; Sync, MIDI and Audio
  triggers; wave presets, favorites and a 9-slot wave palette (MIDI Switch and automation).
- Extras beyond the spec: the Echo module, LFO swing and per-step chance.
- Host parameters: per module `<key>_on`, per band `<key>_mix_N`, `<key>_v1_N`/`v2_N` (lane
  offsets), `<key>_w1_N`/`w2_N` (palette wave), then settings (`filter_shape`, `verb_decay`,
  ...), `comp_*_N`, `mastermix`, `bypass`. Waves, timing, envelopes, bands and the chain are the
  persisted `patch` (JSON), carried through presets and undo as extra state.
- User files: `Documents\Audio Crew\SoundSculptor\{Presets, User Noises, User Reverbs,
  Favorites.json, Settings.json}`.
- CPU at 48 kHz: 0.2 to 1.3 % per module, all 14 about 7 % (20 % with three bands each).
- Debug builds: `FP_TEST_SIGNAL` (drum loop input), `FP_PRESET`, `FP_SELECT=<module key>`,
  `FP_PARAMS`, `FP_SHOT=select|trigger|midi|menu|guide`.
- Guide: `Manuals/Audio Crew/SoundSculptor User Guide.pdf`.

### DragTime

Tape-style slowdown in host-synced loops (`com.audiocrew.dragtime`, VST3 `AudioCrwDragTim1`),
built 2026-11-23 from the original design of a half-speed plugin. Engine:
`audiocrew_dsp::drag`.

- Each loop (1/16 to 8 bars, synced to the song position) plays its first `1/ratio` slowed
  over the whole loop; the read point trails by `p * (1 - 1/ratio)`, so no latency. Works only
  while the host plays (input passes when stopped); audio from before playback started is
  replaced by the input.
- Modes 1.5x, 2x, 3x, 4x, 8x (3x and 8x are additions). Smooth -100..100 (ms = 1000 *
  (|v|/100)^2.5): clockwise crossfades the old read point into the new loop, anticlockwise fades
  the dry in before the loop point. Band Split (LR4 via `sculpt::bands`), Band Solo, Fade
  In/Out (Instant, Fast 5 ms, 1/16..16 bars) reversing mid-fade, Mix.
- Additions: Tape (wow, slowdown-dependent low-pass, light saturation) and Power Quantize
  (Off/Beat/Bar). Presets don't change Power.
- 48 s buffer (8 bars at 40 BPM). Debug: `FP_TEST_SIGNAL` (drum loop with a running
  transport), `FP_PRESET`, `FP_PARAMS`, `FP_SHOT=help`.
- Guide: `Manuals/Audio Crew/DragTime User Guide.pdf`.

### PowerDown

Tape stops, dives, stutters and backspins (`com.audiocrew.powerdown`, VST3 `AudioCrwPowerDn1`),
built 2026-11-23 from the original design of a tape-stop plugin. Engine:
`audiocrew_dsp::stop`.

- One read head with a variable speed (Pitch through Shape: `speed = pitch^(2^(2*shape))`).
  Classic: the head just slows, and jumps back (crossfaded) at 100 %. Modern: cuts at a note
  grid or at transients (Auto); each new head is anchored so it reaches the cut point when the
  dry signal does, crossfading in over the 2 ms (12 ms for Auto) latency. Loop: a slice from
  the moment Pitch leaves 100 % (99 % = stutter at full speed), restarting in time or free.
  Backspin: a ramp to negative speed (automatable `spin`).
- The Stop button and the spring-back are editor motions that set the `pitch` parameter
  inside one gesture, so hosts record them as automation (as in the spec). Stop always takes
  the full Stop Length from where it starts; a release before 0 % shortens the start in
  proportion; a knob release always takes the full Start Length.
- Additions: Backspin, Tape (darkening with the slowdown, wow, saturation), Low Cut that rises
  as the speed falls, Mix; lengths with dotted and triplet values up to 8 bars. Presets don't
  move Pitch or Backspin.
- Latency: Classic 0, Modern 2 ms (Auto 12 ms), Loop 2 ms, or always 12 ms (Reserve). Buffer
  about 40 s; past it the output fades out with a message until Pitch is back at 100 %.
- CPU at 48 kHz: 0.3 to 0.5 % of one core. Debug: `FP_TEST_SIGNAL`, `FP_PRESET`,
  `FP_PARAMS`, `FP_SHOT=help`.
- Guide: `Manuals/Audio Crew/PowerDown User Guide.pdf`.

Typed percentages in all three plugins go through `audiocrew_kit::parse_pct` (plain values,
with or without the % sign).
