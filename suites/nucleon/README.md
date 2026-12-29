# Nucleon Audio

Mastering tools in a dark, analyzer-centered style: large spectrum displays, cyan/violet/gold accents, and controls in strips below the displays. Shared look and widgets are in `crates/nucleon_kit`; the mastering DSP in `crates/nucleon_dsp`.

- Vendor: Nucleon Audio, CLAP IDs `com.nucleonaudio.<plugin>`, VST3 IDs starting with `Nucleon`
- User files: `Documents\Nucleon Audio\<Plugin>\` (presets, module presets, settings)
- New plugin: `cargo xtask new nucleon "<Plugin Name>"`; bundle all: `cargo xtask bundle-suite nucleon --release`

## Plugins

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/exosphere_hero.png"><img src="../../tools/manuals/screens/exosphere_hero.png" alt="Exosphere" width="360"></a> | **Exosphere** (`plugins/exosphere`) | Mastering suite: a reorderable chain of up to 21 modules, an assistant (Navigator), reference tracks, codec preview, dither and full metering |
| <a href="../../tools/manuals/screens/shellac_hero.png"><img src="../../tools/manuals/screens/shellac_hero.png" alt="Shellac" width="360"></a> | **Shellac** (`plugins/shellac`) | Record player emulator: decade, RPM, spindown, lo-fi sampler, wear, mechanical and electrical noise, dust, scratches and warp |

The processing and panels are original designs. In debug builds, `FP_TEST_SIGNAL=1` feeds the standalone a test signal and `FP_ALL_MODULES=1` starts it with every module in the chain, `FP_OPEN=presets` opens the module preset window, and `FP_PRESET="<factory preset name>"` with that chain loaded. The user guide is `manuals/Nucleon Audio/Exosphere User Guide.pdf` (source: `tools/manuals/content/nucleon/exosphere.py`).

## Shellac

DSP in `crates/nucleon_dsp/src/vinyl.rs`; user guide `manuals/Nucleon Audio/Shellac User Guide.pdf` (source `tools/manuals/content/nucleon/shellac.py`, which supplies its own header rows to `build.py`).

- **Chain**: input gain → Wear → platter (warp and spindown) → + dust and scratches → Decade → + mechanical and electrical noise → Lo-fi → mono → output gain
- **Decade** (1930-2000): frequency response only, high-pass/low-pass Butterworth sections (2nd or 4th order) and one bell per decade (1930: 180 Hz-4 kHz, +5 dB at 1.8 kHz; 2000: 12 Hz-19 kHz). The stereo image is never narrowed; only the Mono switch sums it. Changes crossfade over 30 ms
- **Platter**: the signal is written to a buffer and read back (4-point Hermite) at the platter speed. **Warp** offsets the read point by up to 8.6 ms in one of five shapes (Bowl, Saddle, Edge, Dimple, Ripple) once a rotation, about 3 % pitch deviation at 33 RPM. The read point trails by the warp depth plus 4 samples, reported as latency (about 9 ms) and matched by the bypass path. **Spindown**: linear deceleration over 1.6 s, the level fading near a standstill; switching it off spins up in 0.6 s from where it stopped, then crossfades (80 ms) to the live signal. **RPM** (33 1/3, 45, 78) only sets the rotation rate of warp, dust and scratches
- **Wear**: the treble above a 2 kHz split is saturated harder (tanh), the whole signal is lightly saturated with a little asymmetry, then low-passed from 20 kHz down to 3.6 kHz at 100 %
- **Dust**: Poisson clicks (rate ∝ amount², RPM and platter speed) plus a fine crackle, from a 24-voice pool of decaying noise bursts, high-passed at 900 Hz. **Scratch**: up to six marks at fixed angles, each popping once a rotation for 3-12 rotations; new ones appear as old ones end
- **Mechanical**: rumble (noise through two 28 Hz poles) and a platter tick each rotation, scaled by the platter speed. **Electrical**: 60 Hz hum with harmonics and hiss. Both Off at -48 dB
- **Lo-fi**: 26.04 kHz sample-and-hold without anti-alias filtering, 12-bit quantization, 12 kHz output filter
- 17 factory presets in Starting Points, Character, Sampling and Warp; `spindown` and `bypass` are never stored in presets. The header knob's I/O selection is editor state, not a parameter. Debug standalone: `FP_TEST_SIGNAL=1`, `FP_PRESET="<name>"`
- The spec doesn't describe the inner workings; the filter corners, noise levels, warp depth and shapes, and spindown times above are our own choices

## Exosphere

### Chain and global features

- **Chain**: up to 21 slots, filled from the **+** menu and reordered by dragging tiles. Each tile has power and solo; **Δ** (delta) hears only what the module changes. Power, solo and delta crossfade against a latency-aligned dry signal, so switching never clicks and the latency never changes when a module is turned off. Plugin latency is the sum of the modules' latencies (plus Source Focus and the codec when used)
- **Source Focus** (header): Full Mix, Vocals, Bass or Drums. The whole chain then works on that part of the mix and the rest is added back unchanged
- **Channel modes** per module where it makes sense: Stereo, Mid/Side, Left/Right, Transient/Sustain, each with two lanes of settings, a link switch and lane solo
- **Crossovers** (multiband modules): Analog (Linkwitz-Riley 4th order), Hybrid (complementary 2nd order) or Digital (linear-phase FIR with adjustable steepness), up to 4 bands, drag handles in the display, Learn places them from the program
- **Undo/redo**, **A-D snapshots**, global presets (`.fppreset`) and per-module presets
- **I/O panel**: input/output gain with link, 8 meter types (Peak, RMS, Peak + RMS, K-20, K-14, Momentary, Short Term, Integrated) on 2 scales, optional true-peak detection, momentary / short-term / integrated LUFS, loudness range and peak readouts, Bypass, **Gain Match** (level-matched bypass), Mono, Swap L/R
- **Reference**: up to 10 reference files (WAV, AIFF, FLAC, MP3, AAC/M4A via symphonia), loudness-matched, with loop segments found automatically; their spectrum can be shown in the EQ displays
- **Codec Monitor**: an MDCT perceptual coder (MP3-style and AAC-style, 32-320 kbps) to hear the master through a lossy codec; Solo Artifacts plays only what the codec removes
- **Dither**: 24/20/16/12/8 bit with Off/Low/Medium/Strong amounts, auto-blanking, harmonic suppression, peak limiting, adjustable noise shaping (curve shown), a bit meter and DC offset meter with a DC filter

### Modules

| Module | What it does |
|---|---|
| **Equalizer 1 / 2** | 8 bands per lane: bells, proportional Q, band shelf, shelves (normal, gentle, vintage, resonant), cuts 6-48 dB/oct (incl. resonant and brickwall), surgical shapes. Analog (minimum phase) or Digital (linear phase), Amount, Soft Saturation, Alt+click band listen |
| **Dynamic EQ** | 6 nodes that move their gain when their region crosses a threshold, up or down, with auto-scale, attack/release, offset |
| **Dynamics** | Up to 4 bands, each with a limiter and a compressor (threshold, ratio, attack, release, knee, parallel), peak/envelope/RMS detection, detection filters, look-ahead, adaptive release, auto gain, transfer curve display |
| **Harmonics** | Multiband saturation with 7 characters (Analog, Retro, Tape, Tube, Warm, Triode, Dual Triode), amount and mix per band, oversampling, post filter |
| **Stereo Width** | Width per band, Stereoize (two decorrelation modes), Recover Sides, Prevent Antiphase; polar / level / Lissajous vectorscope and width spectrum |
| **Microdynamics** | Per-band transient/sustain emphasis (impact) with envelope time, tempo sync, stereo link, auto gain |
| **Maximizer** | Look-ahead true-peak limiter: Low Latency, Adaptive I/II/III (Clipping, Crisp, Balanced, Pumping), Spectral (Classic, Modern, Transient) and Multiband modes; Character, upward compression, soft clip, transient emphasis, stereo independence, Learn Input Gain to a LUFS target |
| **Bass Shaper** | Balance and punch of the low end against sweet-spot meters, Sustain Power and Peak Control with thresholds on a bass oscilloscope |
| **Clarifier** | Spectral shaping toward a smooth, noise-like balance (at most ±6 dB) in a frequency region |
| **Low Contrast** | Low-end contrast: positive tightens (out-of-focus content down, attacks through), negative blurs; Punchy or Smooth |
| **Mix Rebalance** | Raises or lowers vocals, bass or drums in a finished mix |
| **Match EQ** | Captures a reference and an apply-to spectrum, then matches with a linear-phase FIR (amount, smoothing, frequency limits) |
| **Resonance Tamer** | Dynamic spectral reduction of resonances (Low/Medium/High), tone, attack/release, region |
| **Tonal Balancer** | Pulls the long-term balance toward one of 11 genre targets (or a Navigator target): Shape or Cut mode, speed, smoothing, sensitivity, tame transients, low/mid/high amounts |
| **Source EQ** | Separates vocals, bass, drums and the rest, each with level and its own EQ nodes |
| **Peak Restore** | Undoes over-limiting: restores flattened peaks above a threshold (Learn sets it) |
| **Retro Compressor** | Program compressor with Sharp/Balanced/Smooth characters and a detector filter (high-pass, bell, shelf) |
| **Retro EQ** | Passive-style program EQ (boost/atten at selectable low and high frequencies, plus a midrange section) |
| **Retro Limiter** | Analog, Tube and Modern limiter characters, true peak, threshold/ceiling link |
| **Retro Tape** | Tape at 7.5/15/30 ips: drive, bias, harmonics, low and high emphasis |

### Navigator

Listens to 4-60 s (10 by default) of the loudest part of a song, then builds and configures a chain toward a target: a genre's balance or one of the reference files. It measures the third-octave tonal balance, width and crest per band, loudness and vocal balance, then sets EQ, Clarifier, Tonal Balancer, Microdynamics, Stereo Width, Mix Rebalance and Maximizer according to the chosen intensity (Subtle to Transformative) and loudness target (Full Scale or Streaming). The results page shows the tonal balance against the target's tunnel, a loudness trim around the planned gain, vocal level and the extras' amounts.

### Implementation notes

- **Source separation** (Source Focus, Mix Rebalance, Source EQ, Navigator vocal balance) is DSP, not machine learning: harmonic/percussive median filtering on an STFT, combined with stereo-center and register cues. It works best on conventional mixes with centered vocals
- **Real-time safety**: nothing on the audio thread allocates or blocks; settings arrive through atomics, `try_lock` and lock-free rings. Debug builds assert this (`assert_process_allocs`). Every DSP module is boxed to keep the plugin struct small
- **CPU**: about 9 % of one core at 48 kHz with all 21 modules in the chain (release build; `cargo test -p exosphere --release --lib cpu_per_module -- --ignored --nocapture` prints the cost of each)
- **Module presets**: 127 built-in presets, 5 to 8 per module (`module_factory.rs`; the two equalizers share a set), listed above the user's own in the module's Presets window. Tests check that each one stays inside its module and does something sensible to the test signal
- **Factory presets**: 16 chains in Starting Points, Genres, Repair and Character; a test plays the test signal through each one and checks the output
- **Not stored in presets**: monitoring states (bypass, mono, swap, solo, delta, reference and codec playback). Match EQ snapshots and Navigator targets are saved with the session, not in preset files
- The Codec Monitor runs at the session's sample rate rather than resampling to the codec's native rate
