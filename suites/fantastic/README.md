# FantasticPlugins

Modern, flat-UI mixing and mastering plugins. The processing, styles and interface are original designs. Every plugin uses the suite's standard look (`craft_gui::theme` and widgets) and stores its files in `Documents\FantasticPlugins\<Plugin>\`.

Suite identity: `crates/fantastic_kit` (vendor, CLAP prefix `com.fantasticplugins`, Documents folder). Template for new plugins: `template/` (`cargo xtask new fantastic "<Name>"`).

## Plugins

| Screenshot | Plugin | Status | Description |
|---|---|---|---|
| <a href="../../tools/manuals/screens/contour_eq_hero.png"><img src="../../tools/manuals/screens/contour_eq_hero.png" alt="Contour EQ" width="360"></a> | **Contour EQ** (`plugins/contour_eq`) | Phase 2 | 24-band dynamic parametric EQ with Spectral carving, per-band saturation, M/S Blend, spectrum display, EQ Match and EQ Sketch |
| <a href="../../tools/manuals/screens/taper_hero.png"><img src="../../tools/manuals/screens/taper_hero.png" alt="Taper" width="360"></a> | **Taper** (`plugins/taper`) | Phase 1 | Compressor with 14 styles, analog character, side chain EQ and oversampling |
| <a href="../../tools/manuals/screens/canopy_hero.png"><img src="../../tools/manuals/screens/canopy_hero.png" alt="Canopy" width="360"></a> | **Canopy** (`plugins/canopy`) | Phase 1 | Mastering limiter with 8 styles, true peak limiting, loudness metering and dither |
| <a href="../../tools/manuals/screens/shush_hero.png"><img src="../../tools/manuals/screens/shush_hero.png" alt="Shush" width="360"></a> | **Shush** (`plugins/shush`) | Phase 1 | De-esser with Single Vocal detection, split band processing and a trigger spectrum |
| <a href="../../tools/manuals/screens/latch_hero.png"><img src="../../tools/manuals/screens/latch_hero.png" alt="Latch" width="360"></a> | **Latch** (`plugins/latch`) | Phase 1 | Gate/expander with six styles (incl. upward expansion and ducking) and an expert side chain |
| <a href="../../tools/manuals/screens/kiln_hero.png"><img src="../../tools/manuals/screens/kiln_hero.png" alt="Kiln" width="360"></a> | **Kiln** (`plugins/kiln`) | Phase 2 | Multiband distortion and saturation: 26 tube, tape, amp, transformer, saturation and FX styles, with drag-and-drop modulation |
| <a href="../../tools/manuals/screens/cellar_hero.png"><img src="../../tools/manuals/screens/cellar_hero.png" alt="Cellar" width="360"></a> | **Cellar** (`plugins/cellar`) | Phase 1 | Algorithmic reverb with stepless room models, Decay Rate EQ, Post EQ and decay visualization |
| <a href="../../tools/manuals/screens/terrace_hero.png"><img src="../../tools/manuals/screens/terrace_hero.png" alt="Terrace" width="360"></a> | **Terrace** (`plugins/terrace`) | Phase 1 | Multiband compressor/expander with up to 6 freely placed bands and Dynamic Phase processing |
| <a href="../../tools/manuals/screens/refrain_hero.png"><img src="../../tools/manuals/screens/refrain_hero.png" alt="Refrain" width="360"></a> | **Refrain** (`plugins/refrain`) | Phase 1 | Stereo delay with 16 taps, five effects, six character filters in the feedback and drag-and-drop modulation |

Bundle the whole suite with `cargo xtask bundle-suite fantastic --release`.

In debug builds, every plugin replaces its input with a synthetic test signal when the `FP_TEST_SIGNAL` environment variable is set, so the standalone's dummy backend can exercise the meters and displays.

## Presets (all plugins)

Every plugin has a preset bar in its top bar: `<` and `>` step through presets, and clicking the name opens the browser (search, categories, Save As, Save, Delete, Init, Save as Default, Open Folder, Restore Factory). A `*` after the name means the settings were changed after loading.

- **Location**: `Documents\FantasticPlugins\<Plugin>\Presets\` (Windows' actual Documents folder, so a relocated or OneDrive-synced Documents folder is respected). Back up that folder to keep your presets.
- **Format**: one human-readable JSON file per preset (`.fppreset`), keyed by stable parameter IDs. Parameters missing from a preset load at their defaults, so presets stay loadable as plugins gain parameters.
- **Categories**: subfolders. Type `Folder/Name` in Save As to create one.
- **Factory presets**: written to `Presets\Factory` the first time the browser is opened, and restorable with *Restore Factory*. When an update ships a different factory set, the missing presets are added the next time the browser opens (existing files are never overwritten). Factory presets can't be overwritten from the browser (use Save As).
- **Factory libraries** (about 285 presets in total), organized by instrument and task and based on common published starting points (EQ frequency charts, compression, gating and reverb cheat sheets, streaming loudness targets): Contour EQ 61 (drums, bass, guitars, keys and synths, vocals, strings and brass, mix bus, mastering, a Dynamic folder for de-essing, plosives, resonances and side chain pockets, a Color folder for band saturation and M/S Blend, and a Spectral folder for sidechain carving and internal resonance suppression), Taper 48, Kiln 44, Cellar 34, Terrace 31, Latch 28, Canopy 24, Shush 24. They're starting points: set the threshold or gain to your material first.
- **Default Setting**: *Save as Default* stores `Default Setting.fppreset`, which new instances start from. Projects saved in your DAW still restore their own settings.
- **Not stored in presets**: GUI settings (display ranges, meter scale, layout) and monitoring switches (bypass, audition), so loading a preset never bypasses the plugin or leaves you listening to the side chain.
- Presets are applied as regular parameter changes through the host: they're undoable, show up in automation lanes, and never block the plugin window (a full state load waits on the audio thread, which can hang in hosts that stop processing bypassed plugins).

Contour EQ's EQ Match reference spectra live next to the presets, in `Documents\FantasticPlugins\Contour EQ\Reference Spectra\`.

## Contour EQ

### Implemented

- **24 bands**, each with 10 shapes: Bell, Low/High Shelf, Low/High Cut, Notch, Band Pass, Tilt Shelf, Flat Tilt, All Pass
- **Slopes** from 6 to 96 dB/oct for every shape, with adjustable resonance (Q) on cut and shelf filters
- **Per-band stereo placement**: Stereo, Left, Right, Mid, Side, plus Split into L/R or M/S pairs
- **M/S Blend placement**: one band on mid and side at once, with a Mid/Side balance (center = both in full), a side frequency offset (±3 oct) and a side gain offset; the side copy is drawn dashed with an S marker
- **Dynamic EQ** on bell, shelf and tilt bands: dynamic range ring, auto or custom threshold, attack/release, external side chain trigger, band-limited detection
- **Per-band saturation**: Tape, Tube, Transistor or Sheen with an amount, applied only to the band's own frequency region (2x oversampled with zero-latency IIR half-band filters, only the change is added back), with a drive ring on the band's dot
- **Gain-Q interaction** (analog-style, bell only)
- **Interactive display**: drag the curve or double-click to create bands (shape chosen by position), drag to move, Ctrl-drag for Q, Alt to constrain, Shift for fine control, mouse wheel for Q/slope (Ctrl = gain, Alt = dynamic range), rectangle and Ctrl/Shift multi-selection, Alt-click to bypass, right-click band menu, Delete key, double-click a dot for value entry (notes like `A4` and `C#3+13` work), drag the frequency scale to zoom/pan
- **Hover label** with solo (hold to audition the affected region; for cut filters you hear what is removed), bypass and delete
- **Spectrum analyzer**: pre, post and side chain; range, resolution, speed, tilt and freeze settings
- **Output**: gain, L/R or M/S pan, phase invert, auto gain, gain scale, soft global bypass, output meter
- **Character modes**: Clean, Subtle, Warm saturation
- **Undo/redo and A/B comparison**, resizable window, display range ±3/6/12/30 dB with auto-expand
- **EQ Sketch**: draw a curve from left to right and bands are added along the way. Each excursion from the 0 dB line becomes one band; strokes that start at the left edge or end at the right edge become shelves, or cuts when drawn all the way down; deep, narrow dips become notches; steepness sets Q and slope. Moving back to the left erases and lets you redraw. Starts automatically when there are no bands (toggle in the background right-click menu), or with the *EQ Sketch* button at any time.
- **Spectral carving**: full-spectrum automatic ducking and resonance suppression driven by either the external **Side Chain** or **Internal** signal, switchable between **Zero Latency** (48-band ERB-spaced state-variable filter bank) and **Linear Phase** (windowed overlap-add FIR, 1536 samples PDC), with **Sharpness** (broad tonal carving to surgical peak suppression), **Pre-EQ / Post-EQ** routing, draggable **Low Cut / High Cut** range lines, **M/S** or **L/R** Balance, **Stereo Link**, **Delta** and **Listen** auditioning, a separate 24-band **Spectral Weighting EQ** (editable sensitivity curve on the display with per-band Stereo/Left/Right/Mid/Side placement, Copy Main, Clear, and Weight EQ bypass), and a live translucent reduction curve on the display
- **EQ Match**: analyzes the plugin input and a reference, shows both spectra and the difference curve, then proposes bands, with a *Detail* slider for how many. Reference sources:
  - **Another track**: any other Contour EQ instance in the session, listed by track name (its post-EQ output is analyzed even while its window is closed)
  - **Side chain**: route any track into the side chain input
  - **Plugin input recorded now**: for example an earlier take at another point in the song
  - **Saved reference spectra**: save any analyzed input by name; stored in `Documents\FantasticPlugins\Contour EQ\Reference Spectra`
  - **Audio file**: WAV files (up to 10 minutes are analyzed)

### Planned (not yet implemented)

- Natural Phase and Linear Phase processing modes for the 24 parametric EQ bands
- Spectrum Grab
- Instance list and collision detection (the cross-instance registry used by EQ Match is the foundation for this)
- Audible preview of EQ Match bands before *Finish* (the proposal is currently shown as a curve)
- Piano keyboard display (note names are available via the *Notes* toggle)
- Band copy/paste, MIDI Learn
- Fractional slopes, brickwall cuts, 0 dB/oct band pass
- Free (custom-range) dynamics triggering and trigger audition
- Surround/Atmos layouts
- Analog-matched response near Nyquist (currently bilinear, so bands very close to Nyquist are slightly narrowed)

## Taper

A compressor with 14 styles.

### Implemented

- **Dynamics**: Threshold (with side chain level ring), Auto Threshold (level-independent), Ratio 1:1 to ∞:1, Knee 0–72 dB, Range, Audition Triggering (hear what is being removed)
- **Time**: Attack 0.005–250 ms, Release 10 ms–2.5 s with Auto Release, Lookahead up to 20 ms, Hold
- **Gain**: Wet gain with mid/side balance ring and Auto Gain (mid/side aware), Dry gain for parallel compression, Mix 0–200 %
- **14 styles**:
  - Modern: Clean, Versatile, Smooth, Punch, Upward, TTM (3-band upward + downward around 90 Hz / 2.5 kHz)
  - Classic: Op-El and Vari-Mu (feedback, tube coloring), Classic (feedback), Opto (opto release memory)
  - Utility: Vocal (automatic ratio and knee), Mastering (extra gain smoothing), Bus, Pumping
- **Program-dependent release**: fast recovery after transients, slow after sustained gain reduction (strength varies per style)
- **Character**: Tube, Diode, Bright saturation with Drive and Pre/Post routing
- **Side chain**: level, audition, trigger from Internal / External / Host Sync (rate, offset 50–200 %, pulse length) / MIDI notes; Stereo Link 0–200 % with Mid, Side, M>S and S>M modes; 6-band side chain EQ (all Contour EQ shapes, stereo/mid/side per band) over a live trigger spectrum
- **Displays**: scrolling level display (input, output, gain change), knee display with live input level, input/GR/output meters with peak readouts and momentary loudness (BS.1770), meter scale 9–90 dB, compact layout
- **Processing**: oversampling up to 32x and maximum lookahead with exact latency reporting, latency-compensated soft bypass, input/output level and pan (Alt-drag reverse links them, as well as wet/dry and threshold/drive)
- Undo/redo, A/B comparison, resizable window

### Planned (not yet implemented)

- Surround / Dolby Atmos channel linking
- Brickwall slopes in the side chain EQ, band copy/paste
- Analog "drift" in the character modes
- Instance list integration, MIDI Learn

## Canopy

A mastering limiter with 8 styles.

### Implemented

- **Limiting**: Gain 0–30 dB (Alt-drag lowers the output by the same amount) into a lookahead limiter with a guaranteed ceiling: the gain is never above what any sample needs (sliding minimum plus smoothing over the lookahead window)
- **8 styles**: Transparent, Punchy, Dynamic (transient enhancement), Allround, Aggressive (clipping), Modern, Bus, Safe. Each style sets the release behavior, soft clipping and minimum lookahead.
- **Advanced**: Lookahead 0–5 ms, Attack, Release, separate channel linking for the transient and release stages
- **True Peak limiting** (4x inter-sample peak detection, ITU-R BS.1770) and **oversampling** up to 32x
- **Output**: Output level (the ceiling), DC offset filter, external side chain triggering, Unity Gain monitoring, Audition Limiting (hear only what is removed), latency-compensated soft bypass
- **Dither**: 16–24 bits with Basic, Optimized and Weighted noise shaping
- **Level display**: scrolling input, output and gain reduction with peak labels and a loudness line; Fast, Slow, Infinite (whole song) or Off
- **Meters**: gain reduction and output (sample or true peak, green when true peak metering is on); scales 16/32/48 dB, K-12/14/20 and Loudness
- **Loudness** (EBU R128): momentary, short term and integrated LUFS, loudness range (LRA), max momentary/short term, target presets (-9/-14/-16/-23/-24 LUFS), +9/+18 LU scale, pause, reset and auto-reset on playback start
- **Lock Output**: keeps gain, output, true peak, oversampling and dither settings when loading presets
- Undo/redo, A/B comparison, compact layout, resizable window

### Planned (not yet implemented)

- Surround / Dolby Atmos channel linking
- Host-synced Infinite display, loudness history export
- MIDI Learn

## Latch

A gate/expander with six styles.

### Implemented

- **Threshold** (with side chain level ring), **Ratio** (1:1 expansion up to 100:1 gating), **Range**
- **6 styles**, each with tuned hysteresis (the gate closes a little below where it opens, so it doesn't flutter):
  - Classic (peak detection, release slows after long open phases, great on drums), Clean (smoothed, minimal flutter), Vocal (gentle opening and release), Guitar (follows the decay of the note, for gating before distortion)
  - Upward (amplifies above its own threshold and ratio, with smaller ranges), Ducking (inverted gating: lowers the signal while the side chain is loud)
- **Attack**, **Release**, **Hold** (up to 250 ms), **Knee**, **Lookahead** up to 10 ms with an enable switch (zero latency when off and not oversampled)
- **Display**: output over input on a 60 dB scale with the threshold line, the transfer curve with threshold markers and the live detector level, a show/hide toggle; input/output meter with a clickable peak readout and clip indicator
- **Expert mode** (none of it applies when it's off): internal or external side chain, Audition, 48 dB/oct side chain high and low pass filters (drag the triangles, the area between them or Alt-drag to move both; at the ends they're off), side chain level per detector with a mix ring choosing its source (centered = fully linked, hard left/right = unlinked, anything in between or cross-linked; mid/side in Mid/Side mode), Wet and Dry levels with pan
- **MIDI triggering**: a held note opens the gate as if a 0 dB signal entered the side chain
- Oversampling up to 4x, Left/Right or Mid/Side channel mode, input/output level and pan, latency-compensated soft bypass
- Undo/redo, A/B, 28 factory presets, resizable window

### Planned (not yet implemented)

- Alt-linking the two side chain mix rings, MIDI Learn

## Kiln

Multiband distortion and saturation with 26 styles.

### Implemented

- **Up to 6 bands** covering the whole spectrum: hover the top of the display and click "+" to split a band at that frequency (the new band copies its settings); Linkwitz-Riley crossovers at 12, 24 or 48 dB/oct (or an exact complementary split at 6 dB/oct) whose bands sum back flat
- **26 styles**:
  - Tube: Subtle, Clean, Warm, Radio, Juicy, Broken (asymmetric clipping with bias sag)
  - Tape: Subtle, Clean, Warm, Extreme (pre/de-emphasis around a soft-knee saturator, warm low end, high frequency loss)
  - Amp: Clean, American, British, Crunchy, Smooth Lead, Screaming Lead (cascaded gain stages with interstage filtering and a cabinet EQ)
  - Transformer: Subtle, Warm, Lush
  - Saturation: Gentle, Heavy
  - FX: Smudge (the signal modulates its own delay time), Breakdown (sub-octave plus hard clipping), Foldback (wavefolding), Rectify, Destroy (bit crushing and sample rate reduction)
- **Per band**: Enabled, Mix, Feedback with ringing frequency, Dynamics (left gates, right pumps), Style, Drive with a pan ring and automatic level compensation, Tone (bass, mid, treble, presence), Level (-inf to +36 dB) with a pan ring, solo and mute (Ctrl-click for exclusive)
- **Display**: output spectrum, band regions, level buttons (drag vertically for level, Alt for drive, horizontally to move both crossovers; mouse wheel; Ctrl-click resets), draggable crossovers with slope buttons (click/right-click), rectangle, Ctrl and Shift multi-selection with linked controls
- **Global**: High Quality oversampling of the distortion stage (Off, Good 8x, Superb 32x) with exact latency compensation, Unrestricted Feedback (otherwise feedback dies away when the input goes silent), Stereo or Mid/Side channel mode, input/output level and pan, Mix, soft bypass, output meter
- **Modulation** (phase 2, shared `craft_mod` crate): XLFO step sequencer, envelope generators, envelope followers (with Transient mode), MIDI sources and up to 6 XY controllers/sliders, connected by dragging a source's dot onto a control. 82 targets: every band knob and pan ring, the band buttons (level) and crossover lines in the display, input/output level and pan, and Mix. While dragging, hovering a band in the display selects it so its knobs can be reached. Envelopes and followers trigger on the input, the side chain, MIDI or **one band's input** (with Listen). Modulation follows its band when bands are split or removed. Live rings, indicator dots, source flow, section presets, renamable sources; the patch is stored in presets, undo and A/B
- Side chain input and MIDI input (for the modulation sources)
- Undo/redo, A/B, 44 factory presets (8 with modulation), resizable window
- CPU (one core, 48 kHz): about 1 % for one band, 9 % for three bands at 8x, 48 % for six bands at 32x

### Planned (not yet implemented)

- Linear Phase mode, band presets, MIDI Learn

## Cellar

An algorithmic reverb with stepless room models.

### Implemented

- **Space**: one stepless knob through ten room models (Ambience, Small Room, Room, Studio, Chamber, Small Hall, Hall, Large Hall, Church, Cathedral; 0.2 to 10 s). Every property is interpolated and delay lengths glide, so turning it never clicks. The knob shows the final decay time, and a menu jumps straight to a room.
- **Decay Rate** 25-400 %, **Style** (Modern, Vintage with darker tone and more shimmer, Plate with fast build-up and no early reflections)
- **Predelay** 0-500 ms with tempo sync (1/4 to 1/32) and a 50-200 % offset for dotted and triplet times
- **Character** (clean, to lively reflections, to chorus-like modulation), **Thickness** (density plus saturation inside the tank), **Distance** (early reflection level and brightness, build-up time), **Brightness** (high frequency decay and tone)
- **Stereo Width** 0-150 %: mono, maximum cross-feed at 50 %, independent channels at 100 %, an emphasized side signal above
- **Ducking**, **Auto Gate** (hold time or tempo sync, automatic threshold), **Freeze** (click to toggle, or hold to freeze only while held), **Mix** with **Lock Mix** (keeps the mix when loading presets; remembered for new instances)
- **Decay Rate EQ**: 6 bands (Bell, Low/High Shelf, Notch) on the blue curve shape the decay time per frequency. Each line of the 16-line feedback delay network has an octave graphic EQ whose loss scales with the line's length, so the measured decay follows the curve (within about 3 % in the tests).
- **Post EQ**: 6 bands (Bell, Low/High Shelf, Low/High Cut 12-96 dB/oct, stereo/left/right/mid/side placement) on the yellow curve, with automatic gain compensation
- **Display**: drag either curve to add a band (shelves at the edges), double-click for a Post EQ band (cuts at the edges), Ctrl/double-click near the bottom for a decay notch; drag dots for frequency and rate/gain, Ctrl-drag or wheel for Q, Shift fine, Alt to constrain, Alt-click bypass, Ctrl+Alt-click shape, Alt+Shift-click slope; rectangle and Ctrl multi-selection; hover panel and right-click menus; RT60 readout under the mouse; Post EQ range ±9/18/30 dB
- **Analyzer**: Reverb+Post (output spectrum plus fading yellow snapshots of the reverb that fall off at each frequency's decay time), Pre+Post, or Off; output meter
- Input and output level with pan, soft bypass, undo/redo, A/B, 34 factory presets, resizable window
- About 4 % of one CPU core at 48 kHz

### Planned (not yet implemented)

- Impulse response import (analyzing an IR into settings)
- Surround / Dolby Atmos layouts
- Piano keyboard display, value entry by double-clicking band dots, MIDI Learn

## Shush

A de-esser for single vocals and full mixes.

### Implemented

- **Threshold** with a side chain level ring and the round **Audition Triggering** button (hear only what is removed); **Range** 0-24 dB limits the reduction smoothly
- **Single Vocal** mode: sibilance is told apart from other sounds by how much of the source's energy sits in the trigger range, so bright vowels are left alone. With the threshold at -inf, every sibilant is reduced by about the full Range.
- **Allround** mode: triggers on the filtered frequency range only (mixes, drums, high frequency limiting)
- **Trigger frequencies**: high-pass and low-pass handles from 2 to 20 kHz over a live spectrum of the filtered trigger signal; **Audition Side Chain**
- **Wide Band** (gain on the whole signal) or **Split Band** (a dynamic high shelf just below the high-pass frequency, zero latency, low frequencies untouched)
- Internal or **external side chain**, **Stereo Link** 0-200 % with mid-only or side-only processing
- **Lookahead** up to 15 ms with an enable switch (15 ms latency when on, zero latency when off), oversampling up to 4x
- **Level display**: the input waveform with de-essed parts highlighted (removed part light green, what remains dark green); output and gain reduction meters with clickable peak readouts and a clip indicator
- Input and output level with pan, latency-compensated soft bypass, undo/redo, A/B, 24 factory presets, resizable window

### Planned (not yet implemented)

- Linear-phase split band processing (the current split band is minimum phase with no added latency)
- MIDI Learn

## Terrace

A multiband compressor/expander built around bands rather than crossovers: create a band where you want to work and the rest of the spectrum stays untouched.

### Implemented

- **Up to 6 freely placed bands** with independent low/high crossovers and slopes from 6 to 48 dB/oct
- **Dynamic Phase processing**: each band is a gain-symmetric pair of minimum-phase shelving filters. At 0 dB it is exactly the identity, so idle bands add no phase shift and no latency. Phase changes appear only where gain is applied, and there is no overshoot at the crossovers. Bands snapped together share their crossover: equal gains on a fully snapped chain behave as a plain gain.
- **Dynamics per band**: Threshold (with side chain level ring), Range (its sign selects downward or upward processing), Compress/Expand mode, giving downward/upward compression and downward/upward expansion; Attack and Release in % (actual times depend on the program and on the band's frequency, with lower bands slower); Ratio 1:1–100:1, Knee 0–48 dB, Lookahead 0–20 ms
- **Band output**: level (the peak dot) with a mid/side balance ring; bypass, solo and mute
- **Expert mode**: Band or Free (any range) side chain triggering, internal or external side chain, trigger audition, Stereo Link 0–200 % (beyond 100 %: mid-only or side-only processing)
- **Interactive display**: click (first band) or double-click to create bands; drag the peak dot for level and frequency (constrained to one direction, Alt for free movement), squashing and then pushing aside any bands in the way (dragging back restores them); drag crossover lines, with snapping to neighbors and the display edges; Split and Unsnap buttons on shared crossovers; drag the range line; mouse wheel for band width; slope buttons (click/right-click/wheel); solo/mute buttons; rectangle, Ctrl and Shift multi-selection with linked controls; right-click menus; Delete key; frequency scale zoom/pan; display range ±3/6/12/30 dB with auto-expand
- **Curves**: each band's potential dynamic range, plus the overall live response
- **Global**: oversampling up to 4x, lookahead enable (20 ms latency), input and output level with pan, Mix 0–200 % (scales all static and dynamic gain changes), latency-compensated soft bypass, output meter
- **Spectrum analyzer**: pre, post and side chain; resolution, speed, tilt and freeze
- Undo/redo, A/B comparison, resizable window
- About 2 % of one CPU core with 6 compressing bands at 48 kHz (7.4 % with 4x oversampling and lookahead)

### Planned (not yet implemented)

- Linear Phase and Minimum Phase (crossover-split) processing modes
- Band presets, MIDI Learn


## Refrain

A stereo delay with two programmable delay lines.

### Implemented

- **Delay**: Delay Time 5 ms-2 s, or synced (1/64 to 2 bars) with an Offset of 50-200 % (type `d` or `t` for dotted and triplet); a Delay Time Pan ring that makes one side up to 400 % longer; tap tempo on the DELAY label; Freeze (modulatable; the buffer loops untouched by the loop's processing); Ping Pong starting left or right; **Read Mode** Tape (the read position glides, bending the pitch) or Stretch (time changes in crossfaded 30 ms grains, the pitch stays)
- **Feedback** 0-200 % into a transparent-then-bounded loop saturation, feedback pan, cross feedback, left/right polarity inversion, DC blocking
- **Output**: Stereo Width (input half, then output half), Wet level with balance (L/R or M/S), Mix with Lock Mix (global), Left/Right or Mid/Side channel mode, wet input/output level and pan, soft bypass
- **Effects** (click to switch on, drag for the amount; all modulatable): Drive (+24 dB into the loop with partial make-up), Lo-Fi (sample rate and bit depth together), Diffuse (four modulated allpasses per side), Dynamics (gate/expand left, pumping compression right), Pitch (granular, ±12 semitones, mirroring, in or after the feedback; minimum delay 45 ms)
- **Ducking** (amount and release) and **tape character** (Wow & Flutter, Age: head bump, high-frequency loss, saturation and hiss in the loop)
- **Filters**: up to 6 in the feedback (a second bank with the same settings filters the taps). Low/high/band pass in 10 saturating styles (Smooth, Warm, Tube, Raw, Gentle, Ladder, Diode, Acid, Scream, Vintage) plus Clean, 6-48 dB/oct; clean Bell, Low/High Shelf and Notch. Per-filter pan spreads the side cutoffs up to two octaves. Serial, Parallel or Per Channel routing. Auto Mute Self-Osc. All state variable / ladder filters retuned per 32-sample block, so modulation is smooth; the display's curves match the processing (tested)
- **Filter display**: drag the curve or double-click/Ctrl+click to create (shape by position), drag (frequency and gain or resonance), Ctrl+drag (pan / Q), wheel (slope or Q, Ctrl gain), Alt/Ctrl+Alt/Alt+Shift clicks, rectangle and Ctrl/Shift selection, hover value display (double-click values), right-click menus, wet analyzer, modulated curve, per-side curves when panned
- **Delay display**: the dry input and both channels' repeats (an analytic model of the loop including the filters' broadband gain), lit by the input history as the audio passes; drag a repeat for time (sideways) and feedback (up/down)
- **Taps**: main tap (level, pan, on) plus 15 taps (time as a fraction of the delay, level, pan, on) in Tap Edit mode: double-click or floating + to add, drag, Ctrl+drag pan, selection, hover values, right-click and Patterns menus (10 built-in patterns, user patterns in `Documents\FantasticPlugins\Refrain\Tap Patterns`, random, space evenly, ramps, reset pan, delete all)
- **Modulation** (`craft_mod`): XLFO (16-step sequencer with per-step value, random, curve and glide; rate or synced length with offset; balance, glide, phase; MIDI retrigger/legato; Snap), envelope generator (delay/attack/decay/sustain/hold/release with curve slopes; input, side chain, a band's input (in Kiln) or MIDI trigger; threshold with level ring; Neutral Sustain), envelope follower (input or side chain; Envelope or Transient mode), MIDI source (velocity, note, pitch bend, mod wheel, aftertouch, any CC; six response curves), XY controllers and sliders (6, as host parameters). Drag a source's dot onto any of 95 targets; slot panels with on/off, invert, level (Alt: all of a source), changeable ends, nested slots on slot levels; indicator dots, live rings, source flow, hide/show, renaming, section presets with Save As Default. Up to 24 sources and 96 slots. The patch is saved with the project and in presets, and undo and A/B cover it
- 38 factory presets in Basics, Ping Pong, Tape, Rhythmic, Filtered, Modulated (with modulation patches), Pitch, and Lo-Fi & Ambient
- Undo/redo, A/B, resizable window
- CPU (one core, 48 kHz): about 0.3 % for a plain delay, 3 % with 6 filters and 15 taps, 7 % with everything on (`cargo test -p refrain --release -- --ignored engine_cpu --nocapture`)
- Debug helpers: `FP_TEST_SIGNAL`, `FP_PRESET=<factory preset>`, `FP_DEMO=1` (one source of every kind), `FP_TAPS=1`, `FP_EXPAND=1|xlfo|eg|ef|midi`

### Planned (not yet implemented)

- MIDI Learn, MIDI program changes
- Full Screen mode and size presets (the window is freely resizable)
- Surround layouts