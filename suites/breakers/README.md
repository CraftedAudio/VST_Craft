# Breakers Audio

Plugins with their own front panels, many modeled on real hardware. Unlike FantasticPlugins, there is no common look: each plugin draws the faceplate of the unit it models. What they share is in `crates/breakers_kit`.

- Vendor: Breakers Audio, CLAP IDs `com.breakersaudio.<plugin>`, VST3 IDs starting with `Breakers`
- User files: `Documents\Breakers Audio\<Plugin>\` (presets, settings)
- New plugin: `cargo xtask new breakers "<Plugin Name>"`; bundle all: `cargo xtask bundle-suite breakers --release`

## Series

The suite is organized in product lines. Each plugin declares its series (`pub const SERIES` in its `lib.rs`, from `breakers_kit::series`) and prints the series badge at the top of its faceplate with `panel.series_badge(...)`. New series are added in `crates/breakers_kit/src/series.rs`.

## Plugins

### Core Series

The everyday studio tools. Faceplates carry the `BREAKERS CORE SERIES` badge.

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/b_delay_hero.png"><img src="../../tools/manuals/screens/b_delay_hero.png" alt="B-Delay" width="360"></a> | **B-Delay** (`plugins/b_delay`) | Hybrid delay: tape-style time changes, modulation, ping pong, feedback filters, LoFi, analog character |
| <a href="../../tools/manuals/screens/b_reverb.png"><img src="../../tools/manuals/screens/b_reverb.png" alt="B-Reverb" width="360"></a> | **B-Reverb** (`plugins/b_reverb`) | Algorithmic FIR reverb: synthesized impulse responses with shaped envelopes, time filters, echoes, dynamics, modulation |
| <a href="../../tools/manuals/screens/b_comp_hero.png"><img src="../../tools/manuals/screens/b_comp_hero.png" alt="B-Comp" width="360"></a> | **B-Comp** (`plugins/b_comp`) | Compressor: Punch, tempo-synced release, auto makeup, parallel mix, analog character, limiter, VU meter |
| <a href="../../tools/manuals/screens/b_debreath.png"><img src="../../tools/manuals/screens/b_debreath.png" alt="B-DeBreath" width="360"></a> | **B-DeBreath** (`plugins/b_debreath`) | Breath remover: automatic breath detection with look-ahead fades, voice and breath paths, room tone |
| <a href="../../tools/manuals/screens/b_harmony_hero.png"><img src="../../tools/manuals/screens/b_harmony_hero.png" alt="B-Harmony" width="360"></a> | **B-Harmony** (`plugins/b_harmony`) | Eight-voice vocal harmonizer: graph harmonies, MIDI and generated chords in key, per-voice formant, delay, filter and pan, nine modulators |
| <a href="../../tools/manuals/screens/b_max2_hero.png"><img src="../../tools/manuals/screens/b_max2_hero.png" alt="B-Max2" width="360"></a> | **B-Max2** (`plugins/b_max2`) | Mastering peak maximizer: look-ahead brickwall limiter with automatic release, dither and noise shaping |
| <a href="../../tools/manuals/screens/b_max3_hero.png"><img src="../../tools/manuals/screens/b_max3_hero.png" alt="B-Max3" width="360"></a> | **B-Max3** (`plugins/b_max3`) | Five-band mastering peak maximizer: linear-phase bands under one central limiter, per band Gain/Priority/Release, Separation, profiles, dither and noise shaping |
| <a href="../../tools/manuals/screens/b_pitch_hero.png"><img src="../../tools/manuals/screens/b_pitch_hero.png" alt="B-Pitch" width="360"></a> | **B-Pitch** (`plugins/b_pitch`) | Graphical pitch correction: scans the track as it plays, cuts it into notes, piano-roll editing with eight tools, per-note Speed/Note Transition/Ratio, natural and synthetic vibrato, microtonal scales, MIDI export |
| <a href="../../tools/manuals/screens/b_pitch_rt_hero.png"><img src="../../tools/manuals/screens/b_pitch_rt_hero.png" alt="B-Pitch RT" width="360"></a> | **B-Pitch RT** (`plugins/b_pitch_rt`) | Real-time pitch correction: Speed and Note Transition, Tolerance, Vibrato, Correction %, the keyboard's five note rules and range, reference tone or MIDI target pitch, zero latency (or Low / High Quality), MIDI Learn |
| <a href="../../tools/manuals/screens/b_stereo_hero.png"><img src="../../tools/manuals/screens/b_stereo_hero.png" alt="B-Stereo" width="360"></a> | **B-Stereo** (`plugins/b_stereo`) | Stereo image processor: width, asymmetry, rotation and a phase-compensated bass shuffler, with M/S input, polarity and swap correction |
| <a href="../../tools/manuals/screens/b_fader_hero.png"><img src="../../tools/manuals/screens/b_fader_hero.png" alt="B-Fader" width="360"></a> | **B-Fader** (`plugins/b_fader`) | Automatic vocal gain rider: rides the vocal toward a target within a range, follows the music via side chain, Live mode with Spill, writes/reads its fader as automation |
| <a href="../../tools/manuals/screens/b_lufs_main.png"><img src="../../tools/manuals/screens/b_lufs_main.png" alt="B-LUFS" width="360"></a> | **B-LUFS** (`plugins/b_lufs`) | Loudness meter: momentary, short term, long term by three methods (EBU, LM1, dialog), loudness range, true peak, warnings and counters, history graph, real-time and off-line CSV logs, mono to 5.1 |
| <a href="../../tools/manuals/screens/b_bender_hero.png"><img src="../../tools/manuals/screens/b_bender_hero.png" alt="B-Bender" width="360"></a> | **B-Bender** (`plugins/b_bender`) | Voice pitch and formant shifter: bends a voice's notes and character in real time, with modulation |
| <a href="../../tools/manuals/screens/b_double_hero.png"><img src="../../tools/manuals/screens/b_double_hero.png" alt="B-Double" width="360"></a> | **B-Double** (`plugins/b_double`) | Six-voice detuner: one take becomes two, four or six voices, detuned, delayed and spread across the stereo field |

The processing and panels are original designs. In debug builds all of them take `FP_TEST_SIGNAL=1` to feed the standalone a test signal.

#### B-Delay

- **Delay** 1-3500 ms, or note values from 1/64 to 2/1 synced to the host tempo (Host) or a manual tempo (BPM). Switching between milliseconds and notes keeps the nearest time. Changing the time glides like a tape machine changing speed, so the pitch bends and settles
- **Tap pad**: the delay becomes the time between the last two taps (rounded to a note value in the synced modes); its lamp blinks at the delay time
- **Feedback** 0-200 %: above 100 % repeats build up (a soft limiter in the loop keeps them in check)
- **Modulation**: a triangle LFO on the delay time, Depth 0-100 and Rate 0.1 Hz-6 kHz (chorus and flanging up to audio-rate FM), or a note value when synced
- **Ping Pong** and **phase reverse** per side (stereo and mono-to-stereo; the phase switches work as a pair in mono-to-stereo)
- **High and low pass filters** (12 dB/oct, off at their ends) inside the feedback loop, with a **Link** knob that moves both together like a band pass
- **LoFi** (the band limit and resolution of an early digital delay) and **Analog** Off/1-4: saturation and darkening inside the loop, plus noise and (modes 3-4) hum
- Dry/Wet, Output +/-18 dB, an LED output meter (0 to -48 dBFS) with a peak lamp, latency-free soft bypass
- Mono, stereo and mono-to-stereo layouts; 26 factory presets (slapback, rhythmic, ping pong, tape and vintage, modulation, creative)

#### B-Reverb

- **The FIR engine**: the impulse response is synthesized from the parameters on a background thread (both channels in parallel) and convolved with zero latency (`craft_dsp::convolution`). New responses crossfade in computed from the same input history, so the tail never cuts off. About 1.5 % of one core at 48 kHz, even with 12 s responses
- **Main**: Pre-Delay 0-500 ms or synced (1/2 to 1/128), Build Up 0-2 s, Size 0.5-2 (reflection spacing and build-up curve), Reverb Time 0.1-12 s (time to fall 120 dB), ER Select (10 reflection patterns with a picture of each), ER/Tail balance, Dry/Wet, Output, Reverse
- **Display**: the decay envelope with the early reflections and input echoes; drag the handles for Build Up, the X point (X-Time/X-Gain) and Reverb Time; zoom 0.3-12 s; Test plays a burst into the reverb; input and output meters
- **Decay envelope**: X-Time and X-Gain bend the linear decay into two slopes (gates, swells, blooms), Density from smooth to sparse echoes
- **EQ**: an ER filter (high shelf cutting down to -80 dB, the wall material) and a tail EQ with low/high shelves and two bells, on a graph with draggable points
- **Time filter**: Damping (decay time ratio below and above two cutoffs, with draggable points), or a resonant low/high pass sweeping between F1 and F2 over the tail, driven by an envelope (attack/decay as % of the reverb time) or an LFO (free or synced), with Q, Mix and Flip
- **Input echoes** (7 tempo-synced tap patterns, discrete to the output and/or diffused into the reverb), **output echoes** (four delayed replicas of the reverb with Amount, Size, Tone), **dynamics** (Duck keyed from the dry signal, Comp keyed from the reverb, DeEss on the reverb input), **modulation** (chaotic AM on the reverb input, FM chorus mix at the output)
- **Global**: Drive into a clipper, Analog, Digital 12/8 bit, tempo from the host or internal
- Collapsed view for the essentials; Expand grows the window for the advanced sections; 32 factory presets (halls, rooms, plates, chambers and churches, nonlinear, special)

#### B-Comp

- **Threshold** 0 to -48 dB (the big knob: clockwise compresses more), **Ratio** 1-50:1 with a 6 dB soft knee, **Attack** 0.5-100 ms
- **Punch** 0-30: transients rising faster than the program get through the compression, even with the fastest attack
- **Release** 3 ms-3 s, or note values synced to the host tempo (Host) or a manual tempo (BPM), with a tempo readout
- **Automatic makeup gain** (keeps the compressed signal at about the same level), **Mix** for parallel compression
- **Analog** Off/1-4 (transformer, tube, transistor and driven-hard flavors), **Limiter** (nothing passes -0.1 dBFS), **Output** +/-18 dB
- **VU meter** on IN, GR or OUT (a 48 dB compressor scale; GR includes the mix position and the limiter), peak lamp
- Mono and stereo; 24 factory presets (vocals, drums incl. parallel and pumping, bass, instruments, bus and master, creative)

#### B-DeBreath

- **Detection**: every ~10 ms the last 40 ms are rated for breath-likeness (0-100): noise-like (spectral flatness, no pitch), energy in the mid band, little low end, and not a sibilant. A breath is an event above the **Breath threshold** and below the **Energy threshold** (-64 to 0 dBFS), with a little hysteresis so detection doesn't chatter
- **Graphs**: five-second histories of the Breath rating and the Energy, with the threshold lines and the detected breaths marked in orange; the threshold faders line up with the graphs
- **Removal**: **Reduction** 0 dB to -inf, **Fade Out** and **Fade In** 0.1-200 ms. Look-ahead (about 0.22 s of latency, reported to the host) lets the fade-out end exactly where a breath begins
- **Voice / Breath** monitoring: the two paths always add up to the original, so a duplicated track can carry the breaths separately
- **Room Tone**: fills reduced breaths with very quiet noise (at most -80 dB, scaled by the reduction) so the floor doesn't drop out
- Mono and stereo; 10 factory presets (singing and speech)
- Detection was tuned on synthetic vowels, breaths and sibilants; unvoiced consonants that sound like breaths ("h") can trigger it when they're quiet, which the Energy threshold controls

#### B-Harmony

- **Pitch engine**: YIN pitch detection every 3 ms, a pitch tracker (`craft_dsp::pitch_track`: stray and octave readings rejected, voicing hysteresis, a de-jittered pitch and a steady note center, looked up at the moment being output) and pitch-synchronous overlap-add shifting (`craft_dsp::psola`, marks placed by matching each cycle to the one before), with independent formant control. Harmonies in key or on notes move the voice's center onto the note (the singer's vibrato comes along) and change notes only when the voice is clearly closer to the next one for 40 ms; flattened harmonies and Hard correction sit exactly on the note. B-Bender shares the tracker and shifter; its Flatten also sits exactly on the note. About 67 ms of latency at the default Min Note (G0, 49 Hz), reported to the host; a lower Min Note detects deeper voices but adds latency (changing it restarts the plugin)
- **Harmonies on the graph**: up to eight fixed harmonies placed with the mouse (left/right = pan, up/down = level). Click an empty spot to add one (Ctrl+click for a flattened one, fixed at a note), drag to move, right-click to delete, mouse wheel for pitch, horizontal wheel for formant, double-click to type the pitch. The tabs above select a harmony or the Notes harmonies
- **Per harmony**: on, solo, pitch +/-24 semitones (diatonic steps in key when Key is on, semitones when off) and fine, Flatten to a fixed note, formant +/-12, delay 1-1000 ms or synced with feedback, LPF/HPF/BPF filter, pan and level
- **Key & Scale**: 12 keys, 13 scales plus a custom scale. The scale editor (EDIT) marks each note Legal, or moves it up or down; editing a preset starts a custom scale from it. LOCK keeps the key and scale when presets load
- **Notes harmonies**: notes played from MIDI, from the on-screen keyboard, or generated from the input's own pitch (GENERATE NOTES, with tolerance in cents and time, free or synced) go through a chord map (Single Note, interval harmonies, triads, sevenths, Choir, Wide Choir, Gospel, Dark Below, ...) and play on the voices the fixed harmonies leave free, with ADSR 1 on their level and velocity. The keyboard shows incoming notes (pink), triggered notes (teal dots) and the detected pitch
- **Global**: glide (ms or synced), formant correction (keeps the voice's character as the pitch moves), global pitch and formant offsets, stereo spread
- **Mixer**: source correction (Natural, Hard, to the triggered Notes, or Off), Source, Harmony and Output levels, output meter
- **Snapshots**: up to 32 snapshots of the harmony and Notes settings and their modulation assignments (not the modulators' own settings), recalled by clicking or by the automatable Snapshot parameter; right-click overwrites; 23 factory presets
- **Modulators** (the bar at the bottom; click one to edit it, the arrow hides the section). Pitch, Formant, Delay, Feedback, Filter, Pan and Level of every harmony and of the Notes panel have four modulation slots each:
  - **Assigning**: drag a modulator's button onto a control (the controls that accept it are framed in blue), or right-click a slot for the menu (which also has the MIDI sources: Velocity, Keyboard, PitchWheel, ModWheel, AfterTouch). Drag a slot up or down for the depth, double-click it for zero, choose None to remove it. Arcs inside the knob show each depth in the modulator's color; the white dot is where the modulation puts the control right now. On the graph, ghost markers show where modulation moves a harmony's pan and level, and Notes markers sit at their own modulated positions
  - **Depth**: 100 % sweeps a control's whole range; on Pitch, 100 % is two octaves each way, so a sequencer step of +7 at 100 % is a fifth. Pitch modulation happens before the harmony's key correction
  - **M1-M4**: LFO (Sine, Triangle, Saw Up/Down, Square, Pulse, Random, Smooth Random, or a shape drawn on the graph) or SEQ (2-16 steps, -24 to +24, set by clicking the graph). Trigger: Synced (to the host's position), Retrigger, Legato, Poly (one per note), Free. Mode: One Shot, Loop, Seesaw, Hold. Rate 0.06-30 Hz or synced (a cycle, or a step in SEQ), Phase, Warp (0.1-100), Smooth (1-1000 ms), Level
  - **A1, A2**: ADSR envelopes (0.1 ms-10 s, curves 0.1-10) triggered by incoming notes; per note for Notes harmonies, shared by the fixed harmonies. A1 also shapes the Notes level
  - **AM** follows the voice's level (Attack, Release, Level 0-2); **PT** follows its pitch (C3 = 0, two octaves = full scale; Smooth, Offset, Level 0-2); **SP** gives each note its own value (Inward, Outward or Random; Retrigger re-spreads all notes low to high on every new note, Poly keeps each note's value; Spread, Level). Fixed harmonies get spreader values by harmony number
  - Modulation is updated every 16 samples; gain and pan are smoothed and the delay glides, so modulated delay works like a chorus. Drawn LFO shapes are saved with the project, not in preset files
- Mono-in/stereo-out and stereo; MIDI input (notes, pitch wheel, mod wheel, aftertouch)

#### B-Max2

- The model is `breakers_dsp::maximizer`. **Threshold** (0 to -30 dB) raises the input into a look-ahead brickwall limiter; **Out Ceiling** (0 to -30 dB) sets the highest peak out. Everything below the threshold changes level by ceiling minus threshold; nothing goes past the ceiling (tested without the final safety clamp: the look-ahead gain alone holds it). Both are triangles beside the meters, with readouts underneath (drag either; double-click a triangle for 0 dB)
- 1.5 ms look-ahead (reported to the host as latency): the gain needed by each sample is held at its minimum over the window and averaged over the same window, so it's always down in time for a peak, along a smooth curve. The channels are linked
- **ARC** (automatic release): quick after short peaks, slower when the level itself stays over the threshold, where fast release would distort. With ARC off, **Release** is fixed, 0.01 ms to 1 s
- **Requantize** (the last step): **Quantize** 24, 22, 20, 18 or 16 bit; **Dither** type 1 (wide-band triangular, no distortion, about 5 dB over plain rounding), type 2 (narrow-band, several dB quieter with a trace of distortion, silent on digital black) or off; **Shaping** Moderate, Normal, Ultra (ninth-order, about 9, 15 and 23 dB of noise gain toward Nyquist at 44.1 kHz, lowering the noise in the 1-6 kHz region by about 7, 10 and 16 dB) or off. Click a button to step through, right-click to go back
- Meters: input and output peaks (30 dB scale, peak-hold readouts), the attenuation meter with its peak hold (click a readout to reset); 11 factory presets (mastering for CD and streaming, requantizing per the manual's recommendations, pumping and crushed effects)
- Stereo and mono (the original is stereo only)

#### B-Max3

- The model is `breakers_dsp::multimax`. **Band split**: four Kaiser-windowed linear-phase low-passes (uniformly partitioned overlap-save, ~5 ms blocks); band 1 is the first low-pass, bands 2-4 the differences of neighbors, band 5 the delayed input minus the last, so the bands always sum back to the input exactly (a pure delay until limiting starts). Crossover changes are designed one filter per block once the values have been still for 30 ms, then crossfaded in over one block from the same input history (no clicks, no CPU spike)
- **Limiting mixer** (one limiter for all bands): per sample, the wide-band gain the summed bands need is shared out in dB by weight = detector share x priority. Shares are each band's peak detector (30 ms release) blended toward equal shares as **Separation** goes from 100 to 0 (at 0 all bands move together). **Priority** is a power ratio (+12 dB = a sixteenth of the share). Newton's method finds the smallest reduction that brings each channel's signed sum to full scale; out-of-phase cases fall back to wide-band. Each band then releases on its own: its reference **Release** x **Master Release**, blended geometrically with an adaptive release (fast for peaks, slow when sustained) by a per-band amount set by the **Behavior** (ARC 0.7, Warm 0.95..0.2 low to high, Scaled the reverse, Aggressive 0.85 with halved adaptive times, Manual 0.1). Attack = 5 ms look-ahead (window minimum then moving average)
- A 1.5 ms wide-band brickwall (`maximizer::Limiter`) after the mixer catches the remainder and applies **Out Ceiling**: nothing passes it. Total latency 80 ms at every sample rate (the FIR length absorbs the rest), reported to the host. About 2.7 % of one core at 48 kHz
- **Profiles** (Basic, Warm, Clear, Transparent, Punchy, Smooth, Low Focus, Single Band) are written by the editor into the crossover, Separation, Priority, Release and Behavior parameters; the `profile` parameter (not automatable) only remembers the choice, and the selector shows `*` when the settings no longer match
- Panel: B-Max2's meters with a Threshold/Ceiling link handle between them, master Release knob/readout, Behavior, Profile, ADVANCED (folds out the multiband section; `#[persist] advanced`), requantizer as in B-Max2 with a resolution light. Multiband section: gain/frequency graph (live gain line, 0.8 s ghost with shade, peak-hold line; band markers drag up/down for linked Gain+Priority, left/right to move the band; crossover markers along the bottom; drags start on press and draw their own values until release), crossover and Separation readouts, a strip per band (level vs. relative threshold, reduction, Gain, Gain/Priority link handle, Priority, Release, Solo). Solo is editor state via `Shared::solo`, cleared when the editor closes
- 17 factory presets (Mastering, Styles built on the profiles, Tone, Requantize); a test checks that presets naming a profile carry its exact values. Debug standalone: `FP_TEST_SIGNAL=1`, `FP_PRESET="<name>"`, `FP_ADVANCED=1`
- User decisions (2026-11-19): both front ends of the spec in one plugin (simple view + ADVANCED), linear phase only (no low-latency mode), B-Max2's look, band Solo as the one extra

#### B-Pitch and B-Pitch RT

The two vocal tuners share the tuning engine with the Aldebaran Audio plugins (`crates/craft_tune`: pitch tracking, cycle-matched PSOLA with spectral formant correction, vibrato analysis) and `crates/breakers_pitch` (the saved scale, the scale bus between instances, the shared studio look).

- **The grid** (`craft_tune::grid`): 12 notes per octave, each with a rule (**Legal**, **Illegal** to the nearest legal note, **Up**, **Down**, **Bypass**) and a tuning in cents per scale degree. 49 scales in groups (Western, Tunings, Middle Eastern, Indian, East Asian, Gamelan); microtonal ones (Rast, Bayati, Saba, Sikah, Huzam, Slendro, Pelog, just and Pythagorean tunings) are made of tuned degrees. **User Scale** starts with every note illegal. Notes outside the keyboard range are never corrected, and the range also picks the detector setup. Rules and tuning are saved per project in `breakers_pitch::ScaleStore` (not parameters), so other instances can send one in
- **Correction** (`craft_tune::transition`): a correction closes the gap between the voice and its target at **Speed** within a note and at **Note Transition** after the target has changed (and while the voice moves between notes), blended in log time. The target changes once the voice is past halfway to another note (50 cents in a chromatic grid; tuned and scale-widened notes move that point); **Tolerance Cents** adds to that distance, **Tolerance Time** lets it change after the voice has stayed that long, and with both either one does. **Vibrato** on measures the gap from the note's center so vibrato is never corrected away, and **Depth** scales it (0-200 %). **Ratio** / **Correction %** applies part of it. Tests: 0.2 cents SD on hard tuning in every latency mode, Rast's half-flat third reached within 4 cents
- **Send Scale to All / Receive Key**: the two plugins are separate files that share no memory, so a sent scale is a small JSON file in `%TEMP%\Breakers Audio\` that every instance's background thread watches (300 ms). Receivers take the root, scale, rules and tuning and keep their own range
- **Key detection** (an extra, both plugins): listens during playback and sets the root and a major or minor scale

**B-Pitch RT** (`com.breakersaudio.b-pitch-rt`, VST3 `BreakersBPitB437`):

- Speed and Note Transition 0.1-800 ms (log, defaults 15 / 120) with **Link** (moving one moves the other by as much), Tolerance Cents Off-40 and Time Off-300 ms, Vibrato on (default) with Depth, Correction on/off and 1-100 %, Formant Corrected / Non-Corrected, Reference 415.3-466.16 Hz, IN/OUT meters (-28..0 dBFS), the target note with the correction in cents (readout and meter), the sung note
- The keyboard (C0-C7): rule cells over the keys (click: next rule, right-click: back; Group Octaves applies to every octave), the range as a grayed area with borders to drag, the sung note lit orange, the target marked green. Keys and MIDI notes play a **Reference Tone** (Level ±18 dB) or force the **Target Pitch** (the newest held note wins; Speed and Note Transition still apply)
- **Quality** (an extra, the user's choice): Zero Latency (the default, as the spec), Low Latency (~2 ms) or High Quality look-ahead, reported to the host
- **MIDI Learn**: right-click a control. A controller's moves are used at once by the audio thread and written to the host as ordinary edits while the editor is open; host automation of the same parameter wins. Mappings are saved with the project (`#[persist = "midi-learn"]`), not with presets
- 16 factory presets (Natural, Live, Effect, Instrument); presets leave the song's setup alone (reference, quality, keyboard function, Receive Key). Debug standalone: `FP_TEST_SIGNAL=1`, `FP_SCALE="9:Natural Minor"`, `FP_PRESET="<name>"`

**B-Pitch** (`com.breakersaudio.b-pitch`, VST3 `BreakersBPitch01`):

- Follows the host timeline. Playing a stretch it hasn't heard **scans** it: the audio thread tracks the pitch of the moment being output (High Quality alignment) and sends it, with waveform peaks, through a ring to a worker; the audio passes uncorrected meanwhile (the overview turns orange). When a phrase has ended (150 ms of silence, or playback stopped) the worker cuts it into notes with the new-scan settings (initially Speed 15, Note Transition 120, Ratio 100 %, as the spec). From then on that stretch plays back corrected: the worker renders the notes into a per-hop correction (`craft_tune::segment::render`) that the tuner applies through its external-correction input
- **Segmentation** (`craft_tune::segment`): each hop is assigned a grid note, held through excursions shorter than **Tolerance**; a leap steeper than 30 semitones/s and more than a whole step away counts at once. **Vibrato** segmentation finds natural vibrato (a 3-9 Hz swing of more than ~12 cents around the zero-phase center) and judges those stretches by their center; such notes are highlighted red, keep their vibrato and can be scaled by **Natural Vibrato** (Amount 0-200 %, Attack). **Synthetic Vibrato**: Sine, Triangle, Square, Saw Up, Saw Down, Pre-delay 0-2 s, Rate 1-20 Hz, Depth 0-400 cents peak to peak, Attack
- Correction, segmentation and vibrato settings are per note: they apply to the selected notes, or with nothing selected to new scans. Changing the scale, Tolerance or Vibrato with notes selected re-cuts them (**Re-Segment** does it on demand). **Styles** menu: seven correction styles
- **Tools**: Note (select, move along the grid's targets, trim touching borders), Zoom, Slice, Merge (takes the next note's target; with a selection, brings it to the clicked note), Pencil, Curve (smooth moves; grab near an end to slant), Line, Hand; Ctrl/Alt/Ctrl+Alt modifiers and a right-click tool menu. 32-step graph undo with history menus (Clear Selection's erased scan is restored by undo). **Clear Selection** erases the selected notes and their scan so the next playback rescans it; **Clear All** (two clicks) starts over
- Piano roll with the rule column and the range; **Edit Scale** shows one octave with each note's tuning in cents to drag. Overview (Track Overview or Field of View), ruler in Min/Sec, Bars/Beats or Samples, Follow Timeline, the position window (note and cents under the pointer)
- **Export MIDI**: a format 0 file of the corrected notes (or the selection) with the correction contour as pitch bend, ±2 semitones (0 = -200 cents, 16383 = +200). **Receive MIDI**: a MIDI note held during playback becomes the target live
- Globals are the only parameters: Reference 220-880 Hz (set it before scanning; the scan remembers it and the panel warns if it changes), Global Pitch Shift ±12, Formant, Receive MIDI, Receive Key. The document (`#[persist = "doc"]`, pitch packed as cents) holds no audio
- Not possible in a plugin: controlling the host's transport (the original's play, stop and loop buttons), so B-Pitch follows the host and the ruler doesn't set loops. The spacebar is passed to the host while the plugin window has focus (in every plugin, through the vendored baseview/egui-baseview patches), so play/stop still works from the keyboard. No ten-minute limit, so no session start time
- Debug standalone: `FP_DEMO=1` (a scanned, segmented test phrase), `FP_SCALE="9:Natural Minor"`, `FP_TEST_SIGNAL=1`
- User decisions (2026-11-19): engine shared with Aldebaran through `crates/craft_tune`; RT zero latency with a Quality switch; 12-note grid with cent offsets; one new shared studio look; extras Key Detect and MIDI Learn (RT); no time correction in B-Pitch

#### B-Stereo

- The model is `breakers_dsp::imager`. Order: input mode (L-R, or M-S decoded with L = M + S, R = M - S) → polarity → swap → Width → Asymmetry → Rotation → Shuffle (with Bass Trim) → Gain. In M-S mode polarity and swap act on M and S, so one polarity button swaps L and R and Swap inverts one side, as the spec describes
- Width, Asymmetry and Rotation are one 2 x 2 matrix: **Width** (0-3) scales S; **Asymmetry** (-90 to +90) is a balance followed by the rotation that re-centres the middle, `M' = M - sin(a) S`, `S' = cos(a) S` (negative favours the left; centre untouched); **Rotation** (-45 to +45) rotates the L/R vector, moving a sound at pan angle p to p + r with its power unchanged (positive is right; sounds pushed past an edge come back in antiphase)
- **Shuffle** (1-3 below **Freq** 350-1400 Hz): mid and side each go through the same fourth-order Linkwitz-Riley crossover and the side's low band is multiplied by Shuffle. LR4's bands are in phase, so M and S keep identical phase (the phase compensation) and mono sources are untouched; the whole output gets the crossover's allpass, which changes peaks slightly even at the defaults (as the spec warns). **Bass Trim** (-6 to +6 dB) scales both low bands; no automatic trim, so dual mono stays exactly unchanged
- Switches crossfade their matrix over 10 ms; no latency
- Panel: slate unit with Gain, Width, Shuffle and Freq faders, input mode, polarity (+/-), Swap, Bass Trim readout and Reset (Width, Asymmetry, Rotation, Shuffle) on the left; the half-round vector display (where original L, C and R end up, direction = M/S angle, length = level from -24 dB at the origin to +6 dB at the rim; antiphase vectors in amber along the base) with a live trace of the input behind it; Asymmetry and Rotation sliders with a BAL grip between them that moves both (a balance control); output meters (L-R or M-S, peak holds, click to reset), meter mode and an output correlation meter on the right
- Display dragging: plain drag sets Rotation (across) and Gain (up/down), Alt-drag sets Asymmetry and Width; Alt can change mid-drag
- 25 factory presets (Full Reset, mastering per the spec's guidance, correction, M-S decoding, mixing, close speakers and spaced pairs, special effects); stereo only (dual mono sources are routed to a stereo track first); the correlation meter and input trace are additions to the spec

#### B-Fader

- The model is `breakers_dsp::rider` (zero latency, decisions every 16 samples with the gain ramped between). Vocal detector: 120 Hz high-pass, then RMS over 120 ms (Slow) or 40 ms (Fast). One fixed threshold, no speech/singing classification: active when the level is above `target - 18 - vocal sensitivity` (raised to Spill in Live mode)
- While active the rider glides toward `target + music lift - level`, clamped to the range (up 320/90 ms, down 160/45 ms for Slow/Fast); below the threshold it glides slowly to the Idle position (450 ms). Range ends keep 1 dB apart and Idle stays inside them
- Music side chain (dynamic target compensation): RMS over 400 ms, compared with a reference level that follows quieter music over ~3 s and louder music at only 0.1 dB/s (and follows outright for 1.5 s whenever music starts from silence below -60 dBFS). Lift = `(music - reference) * (music sensitivity + 12) / 12`, i.e. dB for dB at 0, none at -12, twice at +12; never negative, up to 12 dB, 600 ms glide. The music light shows the lift (full at 6 dB). Behaviour follows the user's description of the original; the exact constants are my own
- Rider fader is the host parameter `rider`. Off: engine. Read: the parameter (host automation), with the engine following along. Grabbing the fader sets a manual flag so its value wins, and riding carries on from there. Write: the editor holds one gesture on `rider` and sends the engine's position every frame, so writing needs the window open (nice-plug only lets the editor write parameters). Undo/A-B use `History::excluding(.., &["rider"])`; presets skip `rider`, `automation` and `bypass`
- One plugin covering the spec's four versions: mono or stereo, a mono or stereo "Music" side chain, and a LIVE switch that turns on Spill
- Panel: portrait unit; detector section (Target strip with the vocal level and a draggable target window, Ride/Idle lights, Attack switch, Live + Spill, Vocal and Music Sensitivity, music, clip and side chain status) over a satin fader deck (input meter, Range fader with Min/Max caps and Idle arrow, the Rider fader, Output, output meter, effective range/rider/output readouts, Off/Write/Read). The input and output meters are additions to the spec
- 20 factory presets (vocals, follow the music, dialog, live)

#### B-LUFS

- The model is `breakers_dsp::loudness`; the audio passes through untouched (no latency). The spec's Plus components (true peak limiter, Gain fader, Trim) are deliberately left out: this is the monitoring and logging meter only
- 100 ms blocks of weighted mean square, summed over the measured channels with BS.1770's weights (surrounds x1.41, LFE out of loudness but in True Peak). Momentary = last 4 blocks; Short Term = last 30 (EBU) or the Short Time setting (LM1/DIAL, up to 2 min). True Peak: `craft_dsp::truepeak` (4x) per channel
- Long Term, all three always measured (each logged): **EBU** = BS.1770 gating (400 ms blocks, absolute -70 LUFS, relative -10 LU; exact, since each 0.1 dB histogram bin also keeps its summed mean square); **LM1** = power mean of every block above the absolute gate; **DIAL** = blocks where dialog is detected, counted 0.5 s late and only if dialog was detected both then and when the block was measured (keeps the edges of a line from letting music in). Loudness Range per EBU Tech 3342 (3 s windows, -20 LU gate, 10th-95th percentile)
- Dialog detector (my own): 10 ms frames over the last second; dialog when level > -55 dBFS, > 40 % of the energy in 300 Hz-3 kHz, the speech band's frame levels spread > 12 dB (90th-10th percentile), and > 40 % of the envelope's modulation (Hann-windowed DFT, 1-25 Hz) at 2-8 Hz; held 0.6 s. Tested on synthetic speech vs a band (and speech over a quieter bed)
- Weightings: K (`craft_dsp::loudness::k_weighting`, made public for this), A/B/C (IEC 61672 poles, bilinear with each pole prewarped to its own frequency), M = ITU-R 468 with 0 dB at 2 kHz (poles from the standard's polynomial by Durand-Kerner; matched-z poles plus zeros at -1 and -0.3 below 80 kHz, bilinear above; within 0.6 dB to 10 kHz at 44.1/48/96 kHz), None. Readings: K in LUFS (-0.691), others sine-referenced dB, Leq(M) in dB SPL (+105, so a -20 dBFS 2 kHz tone reads 85). With Leq(M) the Short Term Max/Min settings rescale to the spec's 70-92 and 42-83 dB SPL and the Target reads +109
- Warnings: Short Term over Max / under Min (Unders need Short Term above -70 LUFS and a full window), each lit until 5 s back inside, counted on lighting while measuring; True Peak Max latches until the hold is cleared. Measuring = Play && (!Follow Transport || host playing); Long Term, Range, counters, Max Short Term and the timer only advance while measuring, the meters and peak holds always run. Changing weighting/channels/filters doesn't reset (press Reset)
- Logs (`log.rs`): header with the settings and UTC time, then one row per measured second (time, host position, M, S, LT EBU/LM1/DIAL, range, TP in that second, holds, PLR, dialog and warning asterisks). Real-time rows go to the background thread (`BackgroundTask` = the row); the off-line log keeps the first 4 h in a `Vec` reserved up front and is written in `Drop` if a path was chosen. Log paths aren't saved with the project
- Automation Warning: hidden `IntParam` `warning` (-1 Under, 0, +1 Over), stepped by the editor (so only while the window is open). Undo/A-B and presets skip `measure`, `follow` and `warning`
- Panel: dark graphite rack unit with aqua segment readouts: Short Term / Long Term (target tick or arrow) / Range, an extras column (Max Short, Max Momentary, PLR), the measurement strip (Unders, Overs, Play, Pause, Follow Transport, timer, Reset), Momentary bar (zones by Short Term Min/Max, Target markers, scale per Momentary Scale; LU scales count from the Target or -23) and True Peak bar with click-to-clear holds, the history graph (1/5/15 min, Short Term + Momentary, dashed Target and limits), and the settings panel (Method, Channel per layout, Weighting, Short Time, limits, LPF/HPF, Momentary Scale, logging). HIDE SETTINGS gives the space to the history (saved in the `view` persist field). The history graph, Max Short Term, Max Momentary and PLR are additions to the spec
- Layouts: stereo, mono, 5.1 (L R C LFE Ls Rs) and 5.0 (L R C Ls Rs); 20 factory presets (EBU R128 scales, ATSC A/85 incl. dialog, ARIB TR-B32, OP-59, streaming, cinema Leq(M) 85/82, games incl. handheld pre-filters, Leq(A)/(C)/RMS measurement). Debug: `FP_TEST_SIGNAL=1` (band at three levels plus a talking voice), `FP_HISTORY=1` (starts with the settings hidden)

### Classics Series

Models of classic studio compressors. Faceplates carry the `BREAKERS CLASSICS SERIES` badge. Shared DSP is in `crates/breakers_dsp` (opto cell, FET compressor, hum and amplifier color); shared UI in `breakers_kit::classic` (In/GR/Out VU meter with 0 VU = -18 dBFS, mains switch). All three have one detector for both channels, an Analog switch (50 Hz / 60 Hz hum and noise, or Off) and an In/GR/Out VU meter.

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/c_opto_2a_hero.png"><img src="../../tools/manuals/screens/c_opto_2a_hero.png" alt="C-Opto 2A" width="360"></a> | **C-Opto 2A** (`plugins/c_opto_2a`) | Tube opto compressor/limiter |
| <a href="../../tools/manuals/screens/c_opto_3a_hero.png"><img src="../../tools/manuals/screens/c_opto_3a_hero.png" alt="C-Opto 3A" width="360"></a> | **C-Opto 3A** (`plugins/c_opto_3a`) | Solid-state opto compressor/limiter |
| <a href="../../tools/manuals/screens/c_fet_76_hero.png"><img src="../../tools/manuals/screens/c_fet_76_hero.png" alt="C-FET 76" width="360"></a> | **C-FET 76** (`plugins/c_fet_76`) | FET compressor/limiter with two revisions and All mode |
| <a href="../../tools/manuals/screens/c_strip_4000e_hero.png"><img src="../../tools/manuals/screens/c_strip_4000e_hero.png" alt="C-Strip 4000E" width="360"></a> | **C-Strip 4000E** (`plugins/c_strip_4000e`) | Large-format console channel strip: filters, four-band EQ, compressor/limiter, expander/gate |
| <a href="../../tools/manuals/screens/c_bus_4000g.png"><img src="../../tools/manuals/screens/c_bus_4000g.png" alt="C-Bus 4000G" width="360"></a> | **C-Bus 4000G** (`plugins/c_bus_4000g`) | Console master bus compressor (G series) with external side chain and autofade |

#### C-Opto 2A and C-Opto 3A

- **The opto cell**: about 10 ms attack and a two-stage release. Roughly half the reduction recovers within tens of milliseconds, the rest over half a second to several seconds, and longer after sustained heavy compression, so a passage can sound different on a second pass, as on the hardware
- **Peak Reduction** (non-linear, like the hardware) and **Gain** (makeup): 0-100 on the 2A (unity gain at 32.28), 0-10 on the 3A (unity at 4.08); **Comp** (about 3:1, soft) or **Limit** (about 100:1)
- **HiFreq** reshapes the detector above 1 kHz: on the 2A the lows count less (less compression), on the 3A the highs count more (heavier compression); both work as a de-esser of sorts. 100 is flat
- Tube output stage on the 2A (second harmonic, under 0.5 % THD at 0 VU), cleaner solid-state stage on the 3A
- 12 and 11 factory presets (vocals, bass, instruments, drums, bus)

#### C-FET 76

- **Input** and **Output** (-inf to 0 dB) set the drive into a fixed threshold and the level out; at the defaults (-30 / -18) the unit is at unity below threshold
- **Attack** 1-7 (about 0.8 ms down to 20 microseconds) and **Release** 1-7 (about 1.1 s down to 50 ms), 7 being fastest; the release slows with deeper reduction
- **Ratio** 4:1, 8:1, 12:1, 20:1, with the threshold rising with the ratio (-18 dBFS at 4:1, -12 dBFS at 20:1), and **All** (all buttons in): over-compression, where louder input gives quieter output, with extra distortion
- **Comp Off** keeps the amplifiers' color with no compression; harmonic color increases with gain reduction
- **Revision**: Bluey (earlier, more color and noise, slightly slower; silver faceplate with a blue stripe) or Blacky (low-noise; black faceplate)
- 16 factory presets (vocals, drums incl. All-mode rooms and parallel, bass, guitars, keys, special)
#### C-Strip 4000E

- Modeled on an E-series console channel; the model is `breakers_dsp::console`
- **Filters**: high-pass 16-350 Hz at 18 dB/oct and low-pass 3-22 kHz at 12 dB/oct, each out when turned fully left; **Split** moves them ahead of the dynamics
- **EQ**: HF 1.5-16 kHz and LF 30-450 Hz shelves (±16.5 dB) that become bells (±18 dB, Q set by the frequency) with **Bell**; HMF 600 Hz-7 kHz and LMF 200 Hz-2.5 kHz with Q 0.1-3.5 and gain ranging from ±15 dB at Q 0.1 to ±18 dB at Q 3.5
- **Compressor**: soft knee, ratio 1 to infinity (limiter), threshold +10 to -20 dB, automatic makeup gain from ratio and threshold, program-dependent attack (faster for sharp transients) or **F.ATK** 1 ms, release 0.1-4 s
- **Expander/gate**: threshold -30 to +10 dB, range 0-40 dB, 1:2 expansion or **Gate** with hysteresis (closes 4 dB below where it opens), F.ATK, release 0.1-4 s; one shared gain element with the compressor, separate gain reduction lamps for each
- **Routing**: Dyn To **Bypass** / **Ch Out** (dynamics after the EQ) and EQ To **Bypass** / **Dyn S-C** (filters and EQ into the side chain only, for de-essing; with Split the filters stay in the audio path), as in the manual's routing diagrams
- **Master**: input trim ±18 dB (aligned -18 dBFS = 0 dBu), phase reverse, **Analogue** on/off, In/Out level meter with a peak readout, output fader; 16 factory presets
#### C-Bus 4000G

- Modeled on the G-series console's master bus compressor; the model is `breakers_dsp::buscomp`. A stereo VCA compressor: one detector for both channels, gain reduction smoothed in decibels like a VCA control voltage, a knee that is soft at 2:1 and firmer at 10:1
- **Threshold** -15 to +15 dB around 0 dBu (aligned 0 dBu = -18 dBFS, so +18 dBu is full scale), **Make Up** -5 to +15 dB, **Ratio** 2:1, 4:1, 10:1, **Attack** 0.1, 0.3, 1, 3, 10, 30 ms, **Release** 0.1, 0.3, 0.6, 1.2 s or **Auto** (quick recovery after short peaks, slow after sustained compression)
- **S/C**: the detector listens to the external side chain input when the host connects one (the lamp beside it shows whether one is connected)
- **Autofade**: Fade starts a linear fade out over **Rate-S** (1-60 s); pressing again fades back in, a third press skips back to unity. It works on the output whether the compressor is in or bypassed
- **In** (off is bypass), **Analogue** (VCA and output-stage saturation and noise), a compression meter reading 0-20 dB with small amounts spread out; 11 factory presets (mix bus glue, drum bus, groups, side chain ducking)
### Vintage Series

Tube-era gear. Faceplates carry the `BREAKERS VINTAGE SERIES` badge. The models live in `crates/breakers_dsp` (`tape`, `varimu`, `passive`).

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/v_tape_15_hero.png"><img src="../../tools/manuals/screens/v_tape_15_hero.png" alt="V-Tape 15" width="360"></a> | **V-Tape 15** (`plugins/v_tape_15`) | Tube quarter-inch tape machine with tape delay |
| <a href="../../tools/manuals/screens/v_mu_670_hero.png"><img src="../../tools/manuals/screens/v_mu_670_hero.png" alt="V-Mu 670" width="360"></a> | **V-Mu 670** (`plugins/v_mu_670`) | Stereo variable-mu tube limiter |
| <a href="../../tools/manuals/screens/v_peq_1a_hero.png"><img src="../../tools/manuals/screens/v_peq_1a_hero.png" alt="V-PEQ 1A" width="360"></a> | **V-PEQ 1A** (`plugins/v_peq_1a`) | Passive tube program equalizer |
| <a href="../../tools/manuals/screens/v_tape_37_hero.png"><img src="../../tools/manuals/screens/v_tape_37_hero.png" alt="V-Tape 37" width="360"></a> | **V-Tape 37** (`plugins/v_tape_37`) | Four-track one-inch tube tape machine: tape color and compression, wow and flutter, tape delay |
| <a href="../../tools/manuals/screens/v_adt_66_hero.png"><img src="../../tools/manuals/screens/v_adt_66_hero.png" alt="V-ADT 66" width="360"></a> | **V-ADT 66** (`plugins/v_adt_66`) | Tape double tracker: two tape machines for a second-performance double, plus tape flanging and phasing |
| <a href="../../tools/manuals/screens/v_master_410_hero.png"><img src="../../tools/manuals/screens/v_master_410_hero.png" alt="V-Master 410" width="360"></a> | **V-Master 410** (`plugins/v_master_410`) | Mastering transfer console: tape equalization, a stepped equalizer, a diode limiter, a spreader and a meter bridge |

#### V-Tape 15

- **Speed** 7.5 ips (head bump, less top, darker hiss) or 15 ips (fuller range, hiss an octave higher); **Bias** Nominal or Over (cleaner, slightly darker); **Flux** 150-1020 nWb/m (how hard the head drives the tape; 185 is the reference)
- Record path: input tube stage, pre-emphasis, tape saturation, de-emphasis (so highs saturate first), speed EQ, **wow & flutter** (0-100, 50 as modeled), output tube stage, **noise** (Off, -40 to 0 dB, with modulation noise riding on the signal). **Monitor** Input hears only the input stage
- **Record** and **Playback** levels with **Link I/O** (moving one moves the other the opposite way), VU meter on input or output with a **calibration screw** (0 VU = -24 to -8 dBFS)
- **Tape delay**: 1-500 ms (133 and 266 ms are the 15 and 7.5 ips slaps), Slap or Feedback, Level, a lowpass in the echo path; the time glides like a moving head
- 3 ms of reported latency (the center of the wow and flutter modulation); 12 factory presets

#### V-Mu 670

- Variable-mu gain reduction: an extremely soft knee whose ratio keeps rising with level; tube color increases as the bias shifts under reduction; four transformers roll off the extremes
- Per channel: **Input** (-20 to 0, unity at -14), **Threshold** 0-10 (non-linear: 0 leaves program material alone unless the Input drives it hard, the middle gives a few dB on a mix peaking at -6 dBFS, 10 is heavy limiting), **Time Constant** 1-6 (1-4 fixed from 0.3 to 5 s release; 5 and 6 automatic: fast after single peaks, up to 10 s after repeated peaks and 25 s for sustained level), **Output** +/-18 dB
- **Link**: Left/Right (two compressors), Linked (one detector, the upper controls set both; the lower row dims), Lat/Vert (sum and difference through a matrix: compress the center and sides separately)
- **On** (compression off keeps the tube stages), **Mains** 50/60 Hz/Off, two gain reduction meters; mono uses the upper channel; 12 factory presets

#### V-PEQ 1A

- **Low**: Boost and Atten (0-10, 18 dB each) at 20/30/60/100 Hz. Used together they don't cancel: the attenuation sits higher than the boost, giving a deep low boost with a dip above it (about +7 dB at 20 Hz and -5 dB around 100-200 Hz with both at 10 on 60 Hz)
- **High boost**: a bell at 3-16 kHz (0-10, 20 dB) with **Bandwidth** from sharp to broad; **High atten**: a shelf cut at 5/10/20 kHz (18 dB)
- Tube makeup stage and transformers (a slight top roll-off, and the small upper-mid lift the unit shows with everything at zero); **In** switches the curves out but keeps the tube stage; **Mains**, **Gain** +/-18 dB, output meter with clip lamp; 14 factory presets
### Florence Series

Smooth, modern-classic channel processing. Faceplates are ivory with navy display wells and carry the `BREAKERS FLORENCE SERIES` badge; the gate is lapis blue and the compressor terracotta throughout. The processing is in `crates/breakers_dsp/src/florence.rs`, the shared panel parts (wells, bar meters, level handles, value boxes, step buttons) in `breakers_kit::florence`.

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/f_vox_hero.png"><img src="../../tools/manuals/screens/f_vox_hero.png" alt="F-Vox" width="360"></a> | **F-Vox** (`plugins/f_vox`) | Vocal dynamics in three controls: gate, compressor with automatic makeup, output limiter |
| <a href="../../tools/manuals/screens/f_channel_hero.png"><img src="../../tools/manuals/screens/f_channel_hero.png" alt="F-Channel" width="360"></a> | **F-Channel** (`plugins/f_channel`) | Channel strip: four-band EQ with analyzer, gate/expander and compressor with side chains, clip guard, fader, rotation |
| <a href="../../tools/manuals/screens/f_comp_hero.png"><img src="../../tools/manuals/screens/f_comp_hero.png" alt="F-Comp" width="360"></a> | **F-Comp** (`plugins/f_comp`) | Program compressor/expander: five controls, ARC, Electro/Opto, Warm/Smooth, mix, trim, output limiter |

#### F-Comp

- Shares F-Vox's two stages: RMS detector (45 ms) and the vocal curve's 18 dB soft knee centered on the threshold, here ending at the set **Ratio** (1.01:1 to 50:1, or 0.99:1 to 0.5:1 for up to 24 dB of expansion), then a 1.5 ms look-ahead limiter at 0 dBFS
- **Threshold** 0 to -60 dBFS (handle on the input meters), **Attack** 0.5 ms to 5 s, **Release** 5 ms to 5 s, **Gain** +/- 30 dB makeup (handle on the output meters), **Mix** 0-100 % (parallel), **Trim** +/- 18 dB after the mix
- **ARC**: release x0.25 after peaks above the sustained reduction, growing with it; **Opto/Electro**: release scaled by the reduction, turning around at 3 dB (Electro 0.2x at 0 dB up to 3x; Opto 3x at 0 dB down to 0.35x); **Warm**: second and third harmonics of the band under 180 Hz, scaled by the reduction (full at 12 dB)
- Ratio handle on the gain-change display (1:1 at the zero line, compression below, expansion above), limiter light (amber, red from 6 dB), peak readouts; 24 factory presets

#### F-Vox

- **Gate** (minus infinity to 0 dBFS): a gentle 1:2 downward expander with a 10 dB soft knee (at most 60 dB down), set against the input **Energy** meter. Drag the handle below the scale for off
- **Comp** (0 to -36 dB): threshold and ratio in one control. The ratio follows an 18 dB soft knee centered on the threshold: 1:1 nine dB below it, 2:1 at it, infinity:1 nine dB over (louder signals come out at the threshold). Automatic makeup rises as the control goes down (about +5 dB at -6, +10.5 at -12, +16 at -18, +32 at -36): the average of 83 % of the control's depth and what the curve takes from a full-scale peak less 1 dB.5 ms look-ahead limiter (reported latency) that never lets a peak past it. **Link** makes Comp and Gain move together, to hear the compression without the level change
- The center display shows the total reduction (gate plus compressor) with a peak readout; output meters with peak readouts (click to reset); 14 factory presets (vocals, speech, live, instruments)

#### F-Channel

- **EQ**: four bands in double precision on a display from 16 Hz to 21.4 kHz and +/-18 dB, with a pink-weighted post-EQ analyzer, the frequency and note under the pointer, and one-band or all-band controls. Band 1: bell, low shelf, low resonant shelf, high-pass; band 2: bell and the low shelves; band 3: bell and the high shelves; band 4: bell, high shelf, high resonant shelf, low-pass. Bells are asymmetric (a cut narrows toward twice the Q), analog shelves have a gentle dip or bump outside the shelf, resonant shelves a clear overshoot set by Q, the cut filters are third order (18 dB/oct at Q 1, softer knee below). Drag markers (Shift locks the direction, Alt drags Q), wheel for Q, double-click toggles a band, right-click steps its type; switching a band on engages the EQ
- **Gate/Expander**: threshold (minus infinity to +18 dB) on the gate's input meter, floor (minus infinity to 0), release 10 ms-5 s; Gate (4 dB hysteresis, closes to the floor) or Expander (1:2, soft knee)
- **Compressor**: threshold -60 to +18 dB on its energy meter, ratio 0.5:1-50:1 (below 1:1 expands upward), attack 0-500 ms, release 5 ms-5 s or ARC; **Vox** mode uses the vocal compressor's progressive ratio (an 18 dB soft knee centered on the threshold, from 1:1 nine dB below it through 2:1 to a brick wall nine dB over; the Ratio readout shows the ratio at the current level). It follows the gate
- **Side chains** for both: Internal (the dynamics' input), Pre-EQ or External (the host's side-chain input), a HPF/LPF/BPF/BRF filter (bandwidth 0.1-8 octaves) drawn on the EQ display, and Listen
- **Signal path** EQ > Dyn (a 1.5 ms look-ahead clip guard after the fader holds 0 dBFS; its light goes yellow, then red) or Dyn > EQ (the clip light shows the overshoot; click it to lower the fader by that much). Total attenuation meter (gate, compressor, clip guard) with peak hold, output fader -30 to +30 dB on the output meters, phase reverse, **Rotate** (stereo image rotation, +/-45 degrees, keeping the width) or **Pan** in the mono-in, stereo-out layout
- Stereo, mono to stereo and mono layouts; 17 factory presets (vocals, de-essing, drums, instruments, ducking, utility)

### Session Series

Engineer-style tools for mixing sessions, badge `BREAKERS SESSION SERIES`. Unlike Florence, each Session plugin has its own look. DSP in `crates/breakers_dsp/src/session.rs` (S-Channel), `vocals.rs` (S-Vocals), `effects.rs` (S-Effects, sharing the S-Vocals reverbs, crossfades and doubler), `tame.rs` (S-Tame), `space.rs` (S-Space) and `bigvocal.rs` (S-BigVocal), panel parts (strips, amber-lit buttons, linked knobs and faders, LED columns, filter icons) in `breakers_kit::session`.

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/s_channel_hero.png"><img src="../../tools/manuals/screens/s_channel_hero.png" alt="S-Channel" width="360"></a> | **S-Channel** (`plugins/s_channel`) | All-in-one channel strip: Pre, Gate, DS, EQ and Comp modules in any order, each in ST/DUO/MS, and a master section |
| <a href="../../tools/manuals/screens/s_vocals_hero.png"><img src="../../tools/manuals/screens/s_vocals_hero.png" alt="S-Vocals" width="360"></a> | **S-Vocals** (`plugins/s_vocals`) | Vocal chain on six faders (Bass, Treble, Compress, Reverb, Delay, Pitch), each with three colors and clear |
| <a href="../../tools/manuals/screens/s_effects_hero.png"><img src="../../tools/manuals/screens/s_effects_hero.png" alt="S-Effects" width="360"></a> | **S-Effects** (`plugins/s_effects`) | Effects unit on six faders (EQ, Distortion, Reverb, Short Delay, Long Delay, Pitch), each with three colors and clear; Direct switch, echo throws, ducking |
| <a href="../../tools/manuals/screens/s_tame_hero.png"><img src="../../tools/manuals/screens/s_tame_hero.png" alt="S-Tame" width="360"></a> | **S-Tame** (`plugins/s_tame`) | Vocal smoother: dynamic De-Box, De-Harsh and De-Ess bands in series |
| <a href="../../tools/manuals/screens/s_space_hero.png"><img src="../../tools/manuals/screens/s_space_hero.png" alt="S-Space" width="360"></a> | **S-Space** (`plugins/s_space`) | Delay and reverb console: Tape, Throw, Slap and Crowd delays routed into Plate, Room, Hall and Space reverbs |
| <a href="../../tools/manuals/screens/s_bigvocal_hero.png"><img src="../../tools/manuals/screens/s_bigvocal_hero.png" alt="S-BigVocal" width="360"></a> | **S-BigVocal** (`plugins/s_bigvocal`) | Vocal channel on a few knobs: LoCut/HiCut/MidDip, 6 kHz de-esser, one-knob compressor, Lows/Presence/Air, Focus band, tube and solid-state saturation, Mix |
| <a href="../../tools/manuals/screens/s_stack_main.png"><img src="../../tools/manuals/screens/s_stack_main.png" alt="S-Stack" width="360"></a> | **S-Stack** (`plugins/s_stack`) | Vocal alignment: puts doubles, harmonies and backing vocals in time and in tune with their lead |

#### S-Channel

- Dark console-strip panel laid out like the spec's: five strips in processing order (drag the arrows to reorder; the order is one parameter, `order`, an index into the 120 permutations) and the master section. All modules start off
- Every per-side parameter exists twice (`a_*` = left or mid, `b_*` = right or side, nested `SideParams`); the strips move both sides keeping offsets, the expanded view (window icon) has a column per side with **Link**, plus the gate and compressor side chains. Mono tracks use side `a` only
- **Pre**: HP/LP 6/12/18/24 dB/oct with resonance 0.1-4 (1 = flat, scales the last section's Q), Thump (bell +2/+4 dB at 70 Hz with a dip at 190 Hz), saturation Odd (tanh), Even (biased tanh), Heavy (clipper with a rounded corner), Crush (pre-emphasis, asymmetric curve, 6 kHz tone filter); 4x oversampled (always running, so the latency is constant) and loudness-matched (300 ms energy follower)
- **Gate**: gate (close threshold or 3 dB hysteresis) or 1:2 expander with a 6 dB knee, floor, attack, release; side-chain HP/LP with band link
- **DS**: two dynamic EQ bands (low shelf, bell 1 oct, narrow 1/4 oct, high shelf), 4:1 over the threshold, at most 18 dB, 1/60 ms; detection half relative (band level plus half its distance below the full-band level), applied as x + (g - 1) x region
- **EQ**: resonant shelf (Q 1.4), shelf (Q 0.6) or parametric for High and Low; Mid wide (Q 0.55), Tone wide (two Q 1.1 bells at f/1.15 and f x 1.15), narrow (Q 2.2), parametric
- **Comp**: VCA (feed-forward, peak, 2 dB knee), FET (feedback: reduction = (ratio - 1) x the output's overshoot, odd harmonics with the reduction), OPT (feedback, 10 ms averaging, release slowed by a memory of the reduction), SOFT (12 dB knee starting at the threshold); side-chain low shelf, bell and HP, listen; mix and output
- **Master**: input/output faders per channel with link, phase invert, look-ahead limiter (threshold = ceiling, -30 to 0 dB), monitor modes, VU meters (input, total reduction or output, trim 4-26 dB), LED meters with clip lights and peak readouts
- Ctrl+drag a DS or compressor side-chain frequency to listen while sweeping; **Focus** rings each factory preset's key controls (`FOCUS` in `factory.rs`); 21 factory presets. Debug standalone: `FP_PRESET="<name>"` loads a preset, `FP_EXPAND=<0-4>` opens a module's expanded view
- **Not implemented yet: the Insert slot.** The spec includes an insert point that hosts one other plugin (any VST3 the user has) inside the strip, as a sixth position in the module order. It was left out of the first version because it means building a plugin host inside a plugin; it's on the roadmap. See *Roadmap: the Insert slot* below

#### S-Vocals

- Graphite console unit under a violet header, laid out like the spec's: input (grille, sensitivity light, Input Sens fader, meter -26 to 0 dBFS with latching clip lights, balance), the legend window and color buttons over six faders, and the output (reduction window, meter, fader). Click a color button to step up (green, blue, red, clear), right-click to step back, or click a name in the legend
- Faders are -10 to +10 in 0.1 steps; colors are enums with Clear first (`bass_color` Sub/Lower/Upper, `treble_color` Bite/Top/Roof, `comp_color` Push/Spank/Wall, `reverb_color` Tight/Large/Chamber, `delay_color` Slap/Eighth/Quarter, `pitch_color` Stereo/Wide/Spreader); defaults are the green colors with every fader at 0 (the "house setup")
- Chain: balance, sensitivity (1.5 dB a step, restored after the compressor), fixed 70 Hz high-pass, Bass (Sub shelf 100 Hz, Lower bell 200 Hz, Upper bell 420 Hz) and Treble (Bite bell 3.2 kHz, Top shelf 6.5 kHz, Roof shelf 12 kHz) at 1 dB a step, Compress (Push 3:1 RMS, Spank 5:1 peak into tanh, Wall 2.5:1 RMS in series with 12:1 peak; 1.5 dB of threshold a step, automatic makeup), fixed de-esser (6.5 kHz detector against the full band, dynamic shelf from 4.8 kHz, up to 8 dB), then the dry voice plus Reverb (eight-line FDNs: Tight 0.9 s, Large 2.8 s, Chamber 3.8 s, the user's spec: 0.5-1, 2-3 and 3.5+ s), Delay (1/16, 1/8 ping-pong, 1/4 ping-pong at the host tempo, 120 BPM fallback) and Pitch (2-4 grain-shifted voices, 7-24 cents)
- Effect faders: 1 dB a step around the house level, so -10 is still in the mix at -10 dB; only the clear color (the gray light) switches an effect off. Every color runs with its own 30 ms fade, so switching crossfades; the reverbs and delays sleep once their tails are gone. EQ colors glide their gains instead of switching coefficients
- Stereo and mono-to-stereo layouts; zero latency; 19 factory presets, which never store `sens` or `balance`. Debug standalone: `FP_PRESET="<name>"`, `FP_TEST_SIGNAL=1` (a sung phrase with sibilants)
- The spec leaves the colors' inner workings unstated: the frequencies, compressor designs, rooms, echo feedback and detune amounts above are our own choices

#### S-Effects

- Graphite console unit under a teal header, the S-Vocals layout: input (long-delay send selector, sensitivity light, Input Sens fader, meter, balance), the legend window and color buttons over six faders, and the output (Duck knob with a reduction meter, meter, DIRECT lamp, Output fader). DSP `breakers_dsp::effects`
- Colors (Clear first): `eq_color` Top/Filter/Telephone, `dist_color` Drive/Crunch/Fuzz, `reverb_color` Room/Hall/Canyon, `short_color` Slap/Eighth/Dot Eighth, `long_color` Quarter/Half/Whole, `pitch_color` Tape Phase/Chorus/Wide. Defaults are the green colors, faders at 0, `direct` on, `long_send` Off (the spec's default), `duck` 0
- Chain: balance, sensitivity (1.5 dB a step, restored after the distortion), EQ in series (Top: 5 kHz shelf, 1 dB a step; Filter: + sweeps a 24 dB/oct resonant HP 20 Hz-2 kHz, - a LP 20 kHz-400 Hz; Telephone: HP and LP close in with a resonant mid peak up to 9 dB, + centered 1.5 kHz, - 850 Hz, the user's description), Distortion in series (Drive biased tanh, Crunch firm knee, Fuzz hard plus rectified octave; base drive 6/14/22 dB, 1.5 dB a step, peak-matched makeup, 2x IIR half-band oversampling so no latency), then Direct plus the returns: Reverb (FDNs: Room 1.1 s, Hall 2.6 s, Canyon 5.5 s with 85 ms pre-delay), Short Delay (Slap 95 ms fixed, 1/8 and dotted 1/8 ping-pong), Long Delay (1/4 wide, 1/2 ping-pong, whole wide; tape wow and tanh feedback), Pitch (Tape Phase: fixed 1 ms tape plus one swept 0.05-1.95 ms; Chorus three voices a side; Wide: +/- 8 cent doubles)
- Send Long Delay (`long_send` Hold/Off/Throw): gates the long delays' send with a 4 ms fade; tails ring out. THROW in the editor is momentary (a held gesture writes Throw, release writes Off), so it records as automation
- Duck (extra, user pick): input envelope (5/250 ms) maps -36..-6 dBFS to 0..18 dB x depth on the reverb and delay returns, not on Pitch
- Effect faders: 1 dB a step around each color's house level; only clear switches an effect off; every color has its own 30 ms fade. Stereo and mono-to-stereo layouts; zero latency; 20 factory presets that never store `sens` or `balance`. Debug standalone: `FP_PRESET`, `FP_TEST_SIGNAL=1`
- The spec doesn't describe the colors' inner workings: frequencies, drive curves, rooms, delay feedback, wow and modulation depths are our own choices

#### S-Tame

- Gunmetal unit with a bronze-framed oxblood lattice panel holding the three bands (big threshold knob, BP button, arc attenuation meter, listen button, curved FREQ slider with the center frequency), tall level meters and Input/Output knobs at the sides, name plate at the bottom. DSP `breakers_dsp::tame`
- Each band: band-pass (0 dB at the center) on the stage input, linked energy detection, soft-knee (6 dB) gain computer, then `y = x + (g - 1) * band(x)`, so an idle band is exactly transparent and the gain moves per sample without filter redesigns. Zero latency
- Threshold 0-100 = 0 to -50 dB of band level (0 never attenuates); FREQ 0-100 logarithmic over 200 Hz-1 kHz / 1.2-3 kHz / 3.5-12 kHz. De-Box 3:1, 1 oct, 5/150 ms, max 15 dB; De-Harsh 4:1, 1 oct, 2/90 ms, max 15 dB; De-Ess 8:1, 1.5 oct, 0.5/60 ms, max 18 dB. Meters full past 12 dB
- Listen outputs that stage's band-pass and nothing after it; the editor keeps listen exclusive. Bypass and listen crossfade over 10 ms. Input/Output +/- 18 dB
- Params nested per band (`boxy_`, `harsh_`, `ess_` + `thresh`, `freq`, `listen`, `bypass`); 17 factory presets; listen and bypass are not stored in presets
- The spec gives the ranges but not the detection, ratios, bandwidths or timing; those are our own choices

#### S-Space

- Graphite console under a violet header, laid out like the spec's: input meters, mute overview and Input fader on the left; a teal delay display over four delay strips (1 Tape, 2 Throw, 3 Slap, 4 Crowd) and an amber reverb display over four reverb strips (A Plate, B Room, C Hall, D Space); output meters, Mix with lock and Output fader on the right. Touch a strip (or its name tab, or the display arrows) to show it on its display. DSP `breakers_dsp::space`
- Strips: fader -inf (-60) to +10 dB, HP 20 Hz-2 kHz and LP 1-20 kHz (12 dB/oct, off at the ends), solo (only soloed processors reach the mix; sends keep flowing), mute (silences sends too; flashes while another strip is soloed; a reverb's flashes gray when a delay routed to it is muted), MOD 0-100: four depth zones, rate 0.1-6 Hz within each
- Routing (bottom row of the delay display, `<delay>_to_a..d`, `_to_out`, `_send_a..d`, `_out_lvl`): a reverb with no delay routed to it hears the dry input; once any delay is routed to it, it hears only its delays (the user's reading of the original). The Routing tab swaps the display for the send faders
- Tape/Throw: two taps (left/right), 1-5000 ms or note values, per-tap feedback through a band-limited, lossy tanh loop so repeats fall away quickly (Tape 80 Hz-3.2 kHz + 140 Hz thump bell; Throw the same loop band-passed 280 Hz-4.2 kHz + 1.3 kHz mid push), Offset 0-20 % (Tap 1 x(1+o), Tap 2 x(1-o)); Throw's trigger gates the input (`throw_trigger`, momentary, not in presets). Slap: one tap, VSO 7.5/15/30 ips sets 333/167/83 ms (2.5 in head gap) and an EQ curve that stays until another speed is chosen. Crowd: a short allpass smear into 12 taps, 5-45 ms (Tight) to 12-240 ms (Wide), each later tap quieter, darker and panned wider, so it thickens rather than repeats
- Reverbs: eight-line FDNs with low/mid/high decay bands (crossovers 250 Hz / 4 kHz; RT Low and RT High x0.25-x4), pre-delay 0-1000 ms, time 0.1-20 s, per-type size, diffusion and output EQ. Plate: small and heavily diffused, bright, no reflections (instant). Room: small, close hard reflections (2-27 ms), upper-mid presence and soft tanh grit. Hall: large and warm, fed through rising build taps (0-225 ms) so the tail swells in. Space is non-linear at any setting: a reflection burst, then a tail held near full and cut; Decay (0.04-3.5) sets a = 0.3-1, hold = T x (1 - 0.85 a), release 10 + (1 - a) x 400 ms, with the internal decay stretched so the tail loses under 10 dB across the hold. Reverb MOD modulates the lines and blends a chorus into the tail
- Mix 0-100 % (default 30) with a lock (`presets.set_locked`); the wet sum passes a 20 kHz low-pass instead of resampling to 44.1 kHz. Stereo and mono-to-stereo; zero latency; processors sleep when silent; 20 factory presets. Debug standalone: `FP_PRESET="<name>"`, `FP_TEST_SIGNAL=1` (drums and plucks)
- The spec leaves the delay and reverb voicings, crowd tap pattern, gate behavior and modulation rates unstated: those are our own choices

#### S-BigVocal

- Original retro-futurist (steampunk) panel, drawn in code: riveted iron plate, a brass machine ring, background gears that turn with the gain reduction, two brass "goggle" meters with ivory faces (30 dB to 0; IN/OUT levels or GR/D-S reduction; latching clip lights) and the sensitivity bulb on the bridge, a copper meter selector, a bypass jewel, big knurled Input/Output knobs, a bronze tone plate (LoCut, bone EQ levers, HiCut, MidDip slide), a valve-wheel Compress, a Focus switch with amount, saturation pistons, Mix and a copper nameplate. Arc-set labels via `TextShape::with_angle`
- Chain (`breakers_dsp::bigvocal`): Input, LoCut (18 dB/oct, 17 Hz-1 kHz) / HiCut (12 dB/oct, 21-1.2 kHz) / MidDip (fixed -6.5 dB, 301 Hz-1 kHz, fades out when switched Off), each Off past the end of its range; de-esser (dynamic bell 2 oct wide at 6 kHz, side chain high-passed at 3.5 kHz; -10 to -45 dBFS, 2:1-8:1); Compress; Lows shelf 300 Hz / Presence bell 3 kHz (proportional Q) / Air shelf 15 kHz, +/- 12 dB; then dry + Focus + saturation summed, Mix against the input, Output
- Compress copies the spec's fixed low threshold (user decision): RMS leveler at -24 dBFS, 12 dB knee, 1.15:1 at 0 to 5:1, fast/slow (program-dependent) release; into a peak limiter at -12 dBFS, 1:1 to 20:1 (a^2.5), FET-style grit near the top. A loud vocal is leveled a little even at 0; makeup grows with sqrt(knob)
- Focus 1/2: band-pass at 1 or 2 kHz (1.2 oct), 6:1 at -36 dBFS with 30 ms attack / 90 ms release, added back x2 x amount (50 = house); both bands glide, so switching crossfades
- Saturation (one shared LoCut/HiCut pair after the sum, user decision): Tube (one-sided: tanh on the positive half, gentle x/(1 - x/10) on the negative, so even harmonics lead) and Solid State (symmetric x/(1+|x|^2.5)^0.4); 2x oversampled, always running, so latency is a constant 31 samples (dry, Focus, Mix dry and bypass are delayed to match). Each level-matched by a makeup table at a nominal level, blended at up to 0.55 x sqrt(knob), the sum pulled down 1/(1 + 0.5 x weight)
- Extras beyond the spec (user decision): Focus Amount, Mix, oversampled saturation. Mono and stereo layouts. 22 factory presets including **Bitchin Vocal** (the house sound, requested by the user); presets never store `input` or `meter`. Debug standalone: `FP_PRESET="<name>"`, `FP_TEST_SIGNAL=1` (a sung phrase with sibilants)
- The spec gives the controls, fixed frequencies and ranges but not the curves, ratios, timings or saturation shapes; those are our own choices

#### Roadmap: the Insert slot

What it takes to add the spec's insert point to S-Channel:

- **Scanning and loading**: find plugin bundles (`C:\Program Files\Common Files\VST3`, `...\CLAP`), read their metadata, load the chosen one and keep a cached list
- **Hosting the audio**: call the hosted plugin in the module chain on the audio thread with matching buffers, sample rate and block size. When its latency changes, S-Channel reports a new total to the DAW
- **Its window**: open its editor in a floating window, which is simpler, or embed it in the S-Channel panel as a child window
- **Its state**: save the hosted plugin's identity and state blob in a persisted field of S-Channel's state, so projects and presets restore it
- **Its parameters**: nice-plug parameters are fixed at compile time, so the hosted plugin's controls can't appear in the DAW. The usual answer is a handful of generic macro slots ("Insert 1-8") mapped to its parameters
- **Robustness**: a hosted plugin that crashes takes the DAW down with S-Channel. Each format also has its own threading rules for which calls must come from the main thread

Open-source building blocks:

- [`clack`](https://github.com/prokopyl/clack): safe Rust bindings for hosting CLAP plugins (`clack-host`). This is the easiest route
- [`vst3`](https://github.com/coupler-rs/vst3-rs) and [`vst3-sys`](https://github.com/RustAudio/vst3-sys): low-level Rust bindings for the VST3 COM interfaces. Hosting needs the host-side interfaces (`IHostApplication`, `IComponentHandler`, `IPlugFrame`, parameter-change queues, state streams) written by hand
- The Steinberg VST3 SDK: the reference hosting code (`audiohost` and the validator). Check its license terms for the version used
- In C++: JUCE (`AudioPluginFormatManager`; GPL or commercial license) and Carla (GPL). They're useful as working references, but their licenses don't fit this codebase as dependencies

Rough effort: a floating-window CLAP host, a few weeks. VST3 with an embedded editor, state and macro slots, a couple of months to make solid.

### Guild Series

Boutique tools, each with its own panel. Faceplates carry the `BREAKERS GUILD SERIES` badge.

| Screenshot | Plugin | Description |
|---|---|---|
| <a href="../../tools/manuals/screens/g_tube2_hero.png"><img src="../../tools/manuals/screens/g_tube2_hero.png" alt="G-Tube2" width="360"></a> | **G-Tube2** (`plugins/g_tube2`) | Dual-stage tube saturator: even-harmonic Beauty and odd-harmonic Beast stages, transformer, bass relief, tone shelves, THD meter, up to 8x oversampling |
| <a href="../../tools/manuals/screens/g_tubemini_hero.png"><img src="../../tools/manuals/screens/g_tubemini_hero.png" alt="G-TubeMini" width="360"></a> | **G-TubeMini** (`plugins/g_tubemini`) | One-knob triode drive with a cathode follower and transformer |
| <a href="../../tools/manuals/screens/g_drumtrigger_main.png"><img src="../../tools/manuals/screens/g_drumtrigger_main.png" alt="G-DrumTrigger" width="360"></a> | **G-DrumTrigger** (`plugins/g_drumtrigger`) | Drum replacement and reinforcement: eight sample slots per track, pre-hit layers that lead into each hit, bleed suppression from the other drum tracks, a transient-driven gate, MIDI in/out and MIDI capture |

#### G-DrumTrigger

- **Session**: every instance in the host joins one session (`session.rs`, like S-Stack). Any window edits any channel (tabs along the top); Input, Mix, Output and Bypass stay host parameters of each instance and can only be changed in that track's window (user decision). A channel can be **Listen only** (no latency, passes audio through) so hi-hats or overheads can serve as bleed sources
- **Detection** (`breakers_dsp::trigger::Detector`): detection filters (24 dB/oct low and high cut), a peak-hold envelope (15 ms hold, so low drums don't ripple), Detail (absolute threshold), Sensitivity (how far a hit must rise above the level before it: 15.5 dB at 0 to 1.5 dB at 100; and how far below recent hits it may be: 6 dB to 48 dB), ReTrigger (blind time). Onsets are found by walking back to where the envelope began rising; the level is measured over a short window after the onset (velocity on a 48 dB scale)
- **Timing**: latency modes Live/Low/Normal = 4 / 11.6 / 23.2 ms; the detector runs `latency - window` behind the input, so samples start exactly on the original hit in the delayed output, and other tracks' audio for the same moment has arrived even when the host processes them later (if the host buffer is larger than that wait, the window says so). Latency changes are reported without reloading
- **Leakage Suppression**: the reference is the sum of the chosen channels' input (lock-free rings on the host timeline, `session::Feed`) and, optionally, the side-chain input (user decision: kept as the fallback). The reference goes through the same detection filters; its envelope (held 20 ms) scaled by 6 x (amount)^2 is taken off the track's before detection. The display shows the result in red
- **Sounds** (`library.rs`): any folder of WAVs is an instrument. Articulations from sub-folders and from file names (numbers, `V01`, `RR2`, `vel3` ignored), velocity layers by measured attack loudness (files within 1.5 dB are round robins), leading silence trimmed. One-shots: LOAD > WAV files, or drop files from Explorer (patched egui-baseview, see `vendor/egui-baseview/PATCHED.md`). Built-in drums (`breakers_dsp::trigger::synth`, 12 sounds, 6 layers x 3 round robins) are rendered at the host rate. Missing files are searched for by name in the library folder. A loader thread loads and caches instruments for all instances
- **Slots**: volume, pan, tune, solo, mute, phase; attack / sustain / release envelope; Dynamics (0-200, 100 = amplitude by velocity squared); Velocity curve (50 linear); Range (the velocities a slot plays, after its curve, for velocity splits); Curve Link per control
- **Align** (Triggering, -10..+10 ms, user request 2026-11-06): shifts the samples against the delayed original. Later is a plain delay; earlier shortens the detector's `wait` (so up to `latency - measure`: 2 / 8.6 / 18.2 ms). It's a track setting (not in presets, kept in sessions) and also moves MIDI out and capture, not the gate. The plugin's own alignment was checked first: matching drums line up within 0.2-0.4 ms in all modes, so audible offsets come from the material's attack shapes (or missing host PDC)
- **Pre-hit** (`prehit.rs`, `editor/prehit.rs`, user request 2026-12-03): two layers per channel that end on every hit (PRE-HIT view of the slot panel). The loader renders each layer off the audio thread whenever its source or shape changes: the source's loudest hit, silence trimmed at -60 dB, Reverse, the last 2 s kept, stretched to the length with `craft_tune::warp::Stretcher` (WSOLA, pitch kept), resampled by the pitch ratio (length kept), fades baked in. Eight synthesized built-in pre-hits (`pre-*` ids, shaped to build into their end). Timing: the output is delayed by the longest heard layer's length less its Offset (user decision: latency follows the length exactly) while the detector keeps its wait, so each hit is known before its pre-hit starts; MIDI-in and Test Hit hits wait for it too. Close hits (user decision, a switch): Fit starts at the previous hit with a 5 ms fade-in, Full overlaps, Skip drops it. Pre-hit samples are carried by presets, sessions and Collect (`Channel::source_at`, index `SLOTS + k`)
- **Test Hit pad** (slots header, user request 2026-11-06): a click plays the edited channel's slots as one hit (velocity 1-127 from left to right) with no audio or transport, through the same curves, ranges, Mix and Bypass. The editor stores the velocity in `Member::pad`; the audio thread takes it at the next block (no MIDI out, no capture)
- **Get Kits** (`kits/`, user request 2026-11-06): one-click installs of free kits from their publishers' sites (DRSKit, MuldjordKit, CrocellKit, Naked Drums, Virtuosity, Big Rusty, SM Drums, The Open Source Drum Kit, AVL Drumkits, Salamander, and the Groove MIDI Dataset into `Grooves`). `kits::CATALOG` holds the URLs, sizes and licenses; `download.rs` resumes `.part` files (Range) and refuses HTML error pages; `archive.rs` reads zips in place and unpacks tar.bz2; the converters write `<library>/<kit>/<drum>/[Close|Mix]/hit NNN.wav`:
  - `drumgizmo.rs`: multichannel hits from the instrument XML; close mics from the kit file's `main` channels or by level (within 12 dB of the loudest), polarity by correlation, Mix = close + overheads -4 dB + room -8 dB, trigger channels dropped
  - `convert.rs`: `write_multi_mic` pairs per-mic files of one take (Big Rusty by name per mic folder, Virtuosity by name minus the mic token); grouped copies for single-mic kits (SM Drums' `RR` folders flattened)
  - `sfz.rs`: a small SFZ reader (#define/#include from the program's folder, header inheritance, default_path, CC gating by `set_cc`, default keyswitch) used to pair Naked Drums' takes by key, velocity range and `seq_position`
  - Mixed hits are written as float, then `Hits::finish` rewrites the folder as 24-bit, turned down by one gain if any mix passed full scale. Unreadable files are skipped and counted (a lenient WAV parser reads odd headers first)
  - Kits go to `Settings::kits_folder`, asked for on the first install (user request 2026-11-06: Documents is backed up in real time, and kits are gigabytes). Outside the library, the browser shows it as an extra "Installed Kits" root, and missing samples are searched there too. Changing it leaves installed kits in place (the page names them). The Groove MIDI Dataset still goes to Documents (3 MB)
  - Kit presets (`kits/presets.rs`, user request 2026-11-06, on by default with a checkbox): after an install, one preset per drum folder in `Presets/Kits/<kit>/...`, loading slot 1 with the folder (articulation "Close" when present) and Low/High Cut or ReTrigger guessed from the name. They hold paths only; Remove deletes them with the kit. User presets in sub-folders now show as a tree in the browser
  - A kit folder holds `Credits.txt` and the hidden `.gdt-kit.json` marker (the browser shows it as a group, not an instrument). Installs run one at a time on a worker thread (`kits::manager()`), survive the window closing, and check free space first
  - Ignored tests `install_real_kits`, `load_installed_kits`, `downloads_resume` and `download_through_the_manager` exercise real archives (`GDT_KIT_LIB`, `GDT_KIT_IDS`)
- **Gate**: opened by the detected hits (not a level), attack / hold / release, on the original only
- **MIDI**: input plays the slots (channel and note), output sends each hit, MIDI Capture writes the hits from bar 1 (960 PPQ) to `Documents\Breakers Audio\G-DrumTrigger\MIDI Capture`, Save .MID or drag onto a track (`dragout.rs`: the Shell's data object and drop source, started from a thread timer after the frame)
- **Browser and presets**: built-in drums, factory presets (12, built-ins only), user presets (JSON in `Documents\Breakers Audio\G-DrumTrigger\Presets`: slots, pre-hit and triggering/gate settings, not the track's routing, latency or MIDI), the library folder (default `Documents\Breakers Audio\G-DrumTrigger\Library`). Nothing is bundled (some licenses don't allow it, user asked 2026-11-05); see Get Kits
- **Portable presets** (`presets.rs`): sample paths are saved as is plus relative to the preset file and to the library; loading tries them in that order, then the name search. PRESETS page: save to the library, Save As / Open anywhere, and session files (`.gdtsession`: every channel with its track settings, bleed sources by name; opening matches channels by name)
- **Collect Samples** (`collect.rs`, COLLECT page): copies the WAV files the slots read into `<folder>/G-DrumTrigger Samples/<channel>/<sound>/` on a thread, with a preset per channel (and a session file when all channels are collected) next to them. A source used twice is copied once; files already there (same size and date) are skipped; samples already inside the folder stay put; built-ins can be rendered to WAV (`<name> V01 RR1.wav`). By default the slots switch to the copies (one undo step; the loaded instruments are reused through `Registry::alias`). The folder is saved per channel (`collect_dir`) and searched for missing samples along with the library; Find Missing adds another folder for the session (`Registry::find_missing_in`)
- Debug standalone: `FP_TEST_SIGNAL=1` (a snare track with ghost notes and kick bleed), `FP_DEMO=1` (a filled-in channel), `FP_SHOT=curves|prehit|settings|kits|browser|presets|collect`

### Not yet implemented

- S-Channel: the Insert slot (plugin hosting, see above)
- MIDI Learn (only B-Pitch RT has it)
- Surround layouts (B-Reverb)
- B-Harmony: the Note Map Editor (custom chord maps), selecting several harmonies at once, the modulator shape library and user shape files, modulating the Global controls. Snapshot recall by automation needs the editor open

## The hardware UI kit (`breakers_kit`)

### Panels: design coordinates

Lay out a panel the way the hardware is drawn. Pick a design size with the unit's proportions (for example 1000 x 360 for a 2U rack unit) and place everything in those units. `Panel::fit` scales the design to the window, keeping the aspect ratio and centering it, so resizing zooms the whole unit instead of rearranging it.

```rust
let panel = Panel::fit(area, vec2(720.0, 260.0));
let painter = ui.painter_at(area);
FACEPLATE.paint(&painter, &panel);              // finish, bevel
panel.screws(&painter, 14.0, 5.0);              // corner screws
panel.label(&painter, 110.0, 62.0, "INPUT", 12.0, FACEPLATE.ink);
panel.section(&painter, Rect::from_min_size(pos2(40.0, 50.0), vec2(150.0, 180.0)), "COMPRESSOR", 10.0, FACEPLATE.ink, FACEPLATE.base);
HwKnob::new(&params.input, &setter).show(ui, panel.square(110.0, 140.0, 130.0));
```

`Panel` converts positions (`pos`), rectangles (`rect`, `square` for knob footprints), lengths (`len`) and fonts (`font`) from design units to the screen. Call `panel::keep_aspect(ui, DESIGN, TOOLBAR)` once per frame to snap the window back to the panel's proportions after the user resizes it.

### Faceplates

`Faceplate { base, ink, accent, finish, corner }` paints the panel: `Finish::Flat`, `Brushed` (aluminum grain) or `Satin` (soft sheen), with a bevel. For photo-real panels, draw artwork instead (see Skins). Helpers on `Panel`: `label`, `text`, `line`, `section` (outline with the title set into the top edge), `screw`, `screws`.

### Controls

All controls are bound to parameters and generic over the parameter type, so one knob type drives float, integer and enum parameters (stepped ones snap to their positions). Each takes its screen rect and draws only the control; labels belong to the faceplate.

| Control | For | Notes |
|---|---|---|
| `HwKnob` | any parameter | `KnobLook::skirted()`, `chicken_head()`, `knurled()` or `filmstrip(...)`, with custom colors; 300 degree sweep (adjustable); optional `DialScale` with ticks and labels, or `step_labels()` to print each position's name (selectors) |
| `Toggle` | bool, 2-3 position enum | Bat-handle switch; vertical or horizontal, optionally inverted. Clicking the upper half moves up, the lower half down |
| `LampButton` | bool or enum | Push button with a lamp, optional text on the cap, square or round; `selects(i)` makes radio-button rows for enums |
| `Fader` | any parameter | Vertical or horizontal, with tick marks |
| `VuMeter` + `Needle` | display | Classic VU face; `Needle::vu()` has standard VU ballistics (99 % in 300 ms, about 1.5 % overshoot) and `vu_position(db)` maps levels to the voltage-linear scale |
| `led`, `led_ladder` | display | Round LED with glow; segmented LED meters |
| `SegmentDisplay` | display | Seven-segment LED/VFD readout with ghost segments, decimal points and `/` (for note values) |
| `SegmentReadout` | any parameter | A segment display you drag like a knob (also wheel, double-click entry) |

Mouse handling is the same everywhere: drag vertically (Shift for fine), mouse wheel (one position per notch on stepped controls), double-click to type a value, Ctrl+click to reset; hovering shows the value.

### Skins (artwork)

For panels built from rendered or photographed artwork, put PNGs in the plugin (for example `skin/`) and compile them in:

```rust
static FACE: &[u8] = include_bytes!("../skin/face.png");
static KNOB: &[u8] = include_bytes!("../skin/knob_128.png"); // 128 frames stacked vertically

skin::image(ui.ctx(), "face", FACE).paint(&painter, panel.rect);
let strip = Filmstrip::new(skin::image(ui.ctx(), "knob", KNOB), 128);
HwKnob::new(&params.drive, &setter).look(KnobLook::filmstrip(strip)).show(ui, rect);
```

Images are decoded once and cached. Draw artwork at about twice the design size so it stays sharp on high-DPI screens and when the window is enlarged.

### What comes from `craft_gui`

Presets (`PresetBrowser`, factory presets, Documents folder), undo/redo and A/B (`History`), and meter ballistics work with hardware panels unchanged. The template puts them in a thin toolbar above the panel, which keeps the faceplate itself authentic.

## Making a plugin

1. `cargo xtask new breakers "<Plugin Name>"` creates a working plugin: input/output gain, bypass, a VU meter, a brushed faceplate and the toolbar.
2. Set `DESIGN` in `src/editor.rs` to the unit's proportions and lay out its panel.
3. Add the parameters in `src/params.rs` (IDs are permanent once released), the processing in `src/lib.rs`, and factory presets in `src/factory.rs`.
4. In debug builds, set `FP_TEST_SIGNAL=1` to feed the standalone a test tone: `cargo run -p <plugin> --features standalone -- --backend dummy`.
