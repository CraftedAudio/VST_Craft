# Folkvang Audio

Reverbs and other space and time effects. CLAP IDs start with `com.folkvangaudio`, VST3 class IDs
with `Folkvng`, and user files live in `Documents\Folkvang Audio`.

## Plugins

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/eraverb_hero.png"><img src="../../tools/manuals/screens/eraverb_hero.png" alt="EraVerb" width="360"></a> | **EraVerb** (`plugins/eraverb`) | Vintage algorithmic reverb, 22 modes: the halls, plates, rooms and gated sounds of the first digital reverbs, with their converters and modulation, or clean |

## Layout

- `crates/folkvang_kit`: suite identity, run-time themes (`theme::Palette`: an Era palette per era,
  plus plain Light and Dark), the brand artwork (`mark`: the Icon mark and the Primary logo's
  wordmark, compiled in from `art/`, which holds plugin-sized copies of the files in
  `manuals/images/Folkvang Audio`; the wordmark is an alpha mask tinted to the theme; regenerate
  `art/` if the brand files change), and a widget set drawn into
  rectangles with a scale factor (`widgets`: knob with label above and value below, group frame,
  segmented switch, button).
- `crates/folkvang_dsp`: signal processing, free of nice-plug.
  - `blocks`: delay line (cubic and linear taps), Schroeder allpass, the two-shelf loop damper
    (complementary one-pole splits, so the loop never gains), fixed-point quantizer, saturation,
    fast sine, seeded RNG.
  - `vintage`: EraVerb's engine. `modes` (the 22 mode definitions), `network` (eight lines with two
    in-loop allpasses each, mixed as a ring with a rotation between opposite points or through a
    Hadamard matrix; per-line loss designed from each line's loop length), `early` (discrete,
    wandering and dense early reflections), `nonlin` (gated tapped line), `color` (era stage), and
    `Engine` (pre-delay, two cores crossfaded on mode/color changes, EQ, ducking, `mix`,
    `envelope_db` for the display).

## Plugins

### EraVerb

Vintage algorithmic reverb (`com.folkvangaudio.eraverb`, VST3 `FolkvngEraVerb01`), built
2026-11-22 from the vintage reverb spec (`vintage-reverb-spec.md` in the reference documents) and
its reference screenshots.

- 22 modes in seven families: Halls (Concert Hall, Bright Hall, Cloister, Grit Hall, Warp Hall,
  Cathedral, Classic Hall), Plates (Plate, Grit Plate, Silk Plate), Rooms (Room, Silk Room, Grand
  Room), Chambers (Chamber, Warp Chamber, Warp Clear, Classic Chamber), Spaces (Scatter Space,
  Swirl Space, Silk Space), Ambience, Nonlinear. Mode IDs are stable (`#[id]` on the enum);
  never reorder.
- Motion kinds: chorus (LFO-swept taps), wandering (crossfaded random tap lengths, no pitch change;
  its crossfade loss is made up in the mids and highs), chaotic (random-walk wow plus flutter, with
  saturation), ensemble (three LFOs per line).
- Color: 1970s = 9 kHz 4th-order band-limit, 12-bit converters (rounded; gain-ranged below -12 dBFS
  peak, so the step halves per 6 dB up to four times and tails don't sink into noise), 16-bit loop (truncated
  toward zero, so no limit cycles), modulation in whole samples held for 16 samples, aperture peak
  at 6.5 kHz; 1980s = 13 kHz 2nd-order, 16-bit converters, 18-bit loop, 1/8-sample modulation held
  4 samples with jitter, aperture at 9 kHz; Now = clean. The Grit modes and Cloister keep 12-bit
  converters in every color, without gain ranging.
- Parameter IDs follow the spec's preset keys (`Mix`, `PreDelay`, `Decay`, `Size`, `Attack`,
  `EarlyDiffusion`, `LateDiffusion`, `BassMult`, `BassXover`, `HighShelf`, `HighFreq`, `ModRate`,
  `ModDepth`, `HighCut`, `LowCut`, `ColorMode`, `ReverbMode`), plus `Ducking`, `DuckRelease`,
  `Output` (reverb level, -24 to +12 dB, dry untouched) and `Bypass`. A GR bar under the Ducking knobs
  shows the ducker's live gain reduction. The theme is a `#[persist = "theme"]` string, and the last choice is kept in
  `Documents\Folkvang Audio\EraVerb\Theme.txt` for new instances.
- User decisions (2026-11-22): all 22 modes in one build; the reference's one-row layout with our
  own look plus an envelope display above Decay, era-tinted themes (Era/Light/Dark); our own mode
  names; Ducking as the one extra (with Duck Release). 2026-11-23, after A/B tests against Cellar:
  the wet level was raised by 5 dB (it was -4 dB, Cellar is +0.5 to +2.5 dB), an Output knob was added
  and the Ducking GR bar.
- Measured: RT60 within 10 % of a 2 s setting in every mode (noise-burst test), the same at 48 and
  96 kHz; wet level +1 dB for steady noise at the defaults in every mode (per-mode gain to -4 dB, then
  `WET_LEVEL_DB`'s +5 dB lift; tested within 1 dB); mono in
  gives an L/R correlation under 0.3 after 100 ms; stable for 3 s of noise at maximum
  size/decay/diffusion/modulation in every mode and color; Mix 0 is bit-identical; mode and color
  changes crossfade over 80 ms. CPU about 1.4 to 2 % of one core at 48 kHz.
- 37 factory presets (Init plus folders by family). Zero latency; stereo, mono-to-stereo and mono.
- Debug standalone: `FP_TEST_SIGNAL=1` (drum-like hits), `FP_PRESET="<name>"`,
  `FP_PARAMS="ReverbMode=Plate;ColorMode=1970s"`, `FP_THEME=era|light|dark`, `FP_SHOT=modes`.
- Not yet tried in a DAW.

```
cargo test -p folkvang_dsp --release
cargo test -p folkvang_dsp --release -- --ignored --nocapture   # wet levels and CPU per mode
cargo run -p eraverb --features standalone --release -- --backend dummy
cargo xtask bundle eraverb --release
```

## Planned

- More Folkvang plugins.
