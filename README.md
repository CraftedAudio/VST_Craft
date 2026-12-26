<p align="center">
  <img src="manuals/images/VST_Craft/VST_Craft%20Logos-png/VST_Craft%20README%20header.png" alt="VST_Craft: Crafted Audio, audio plug-in suites" width="100%">
</p>

Audio plugins (VST3 + CLAP) written in Rust with [nice-plug](https://codeberg.org/RustAudio/nice-plug), the community-maintained successor to nih-plug. The workspace holds several plugin **suites** (brands). They share DSP and GUI infrastructure, but each suite has its own identity, look and plugins.

Tested in REAPER and FL Studio on Windows, Ableton Live on macOS, and AudioCraft (the ArtCraft project's DAW). See [Host compatibility](#host-compatibility) for the per-plugin test matrix.

## Installing

**Use the [VST_Craft Installer](https://github.com/CraftedAudio/VST_Craft_Installer)** (recommended). It installs any or all of the suites, keeps them up to date, and offers new suites and plugins as they are released. It puts the VST3 and CLAP plugins and the PDF user guides in the standard folders (or folders you pick), checks every download against the release's SHA-256, and removes a suite cleanly when you no longer want it. It also updates itself.

## Clean-room development

Every plugin here is a clean-room implementation. Where a plugin follows an existing product, it was written only from that product's published user manual, public standards, papers and textbooks, never from its code, binaries, presets, samples or artwork. All DSP, artwork, panels, knobs, presets and user guides are our own. The original products and their makers are not named anywhere in the project. The rules, and how assets, downloads and test files are handled, are in [CLEAN-ROOM.md](CLEAN-ROOM.md).

## Showcase

Click a screenshot for the full size. Every plugin has a PDF user guide with a tour of its controls (see [Releases](https://github.com/CraftedAudio/VST_Craft/releases)).

### FantasticPlugins

Modern mixing tools in one flat style: EQ, compressor, limiter, multiband, de-esser, gate, reverb, distortion and delay.

<table>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/contour_eq_showcase.png"><img src="tools/manuals/screens/contour_eq_showcase.png" alt="Contour EQ"></a><br><b>Contour EQ</b>: EQ with a live spectrum analyzer and per-band controls</td><td width="50%" align="center"><a href="tools/manuals/screens/kiln_hero.png"><img src="tools/manuals/screens/kiln_hero.png" alt="Kiln"></a><br><b>Kiln</b>: Multiband saturation and distortion</td></tr>
</table>

### Breakers Audio

Hardware-style processors in six series: channel strips, compressors, EQs, tape, vocal tools and drum triggering.

<table>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/v_tape_37_hero.png"><img src="tools/manuals/screens/v_tape_37_hero.png" alt="V-Tape 37"></a><br><b>V-Tape 37</b>: Tape machine</td><td width="50%" align="center"><a href="tools/manuals/screens/s_channel_hero.png"><img src="tools/manuals/screens/s_channel_hero.png" alt="S-Channel"></a><br><b>S-Channel</b>: Channel strip</td></tr>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/c_opto_2a_hero.png"><img src="tools/manuals/screens/c_opto_2a_hero.png" alt="C-Opto 2A"></a><br><b>C-Opto 2A</b>: Optical leveling amplifier</td><td width="50%" align="center"><a href="tools/manuals/screens/c_fet_76_hero.png"><img src="tools/manuals/screens/c_fet_76_hero.png" alt="C-FET 76"></a><br><b>C-FET 76</b>: FET limiting amplifier</td></tr>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/b_max2_hero.png"><img src="tools/manuals/screens/b_max2_hero.png" alt="B-Max2"></a><br><b>B-Max2</b>: Mastering peak maximizer</td><td width="50%" align="center"><a href="tools/manuals/screens/s_space_hero.png"><img src="tools/manuals/screens/s_space_hero.png" alt="S-Space"></a><br><b>S-Space</b>: Delay and reverb console</td></tr>
</table>

### Aldebaran Audio

Vocal tools: real-time and graphical pitch correction, key and tempo detection, choir and doubling.

<table>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/vocalpitch_pro_hero.png"><img src="tools/manuals/screens/vocalpitch_pro_hero.png" alt="VocalPitch Pro"></a><br><b>VocalPitch Pro</b>: Graphical pitch and timing editor</td><td width="50%" align="center"><a href="tools/manuals/screens/chorale_hero.png"><img src="tools/manuals/screens/chorale_hero.png" alt="Chorale"></a><br><b>Chorale</b>: Choir effect with stage placement</td></tr>
</table>

### Nucleon Audio

Mastering and character: the Exosphere mastering workstation and a record player emulator.

<table>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/exosphere_hero.png"><img src="tools/manuals/screens/exosphere_hero.png" alt="Exosphere"></a><br><b>Exosphere</b>: Mastering workstation with 21 modules</td><td width="50%" align="center"><a href="tools/manuals/screens/shellac_hero.png"><img src="tools/manuals/screens/shellac_hero.png" alt="Shellac"></a><br><b>Shellac</b>: Record player emulator</td></tr>
</table>

### Folkvang Audio

Vintage algorithmic reverb with 22 modes.

<table>
<tr><td width="100%" align="center"><a href="tools/manuals/screens/eraverb_hero.png"><img src="tools/manuals/screens/eraverb_hero.png" alt="EraVerb"></a><br><b>EraVerb</b>: Vintage algorithmic reverb, 22 modes</td></tr>
</table>

### Audio Crew

Creative rhythm effects: a shaped multi-effect, tape-style half-speed and tape stops.

<table>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/soundsculptor_hero.png"><img src="tools/manuals/screens/soundsculptor_hero.png" alt="SoundSculptor"></a><br><b>SoundSculptor</b>: Shaped multi-effect</td><td width="50%" align="center"><a href="tools/manuals/screens/powerdown_hero.png"><img src="tools/manuals/screens/powerdown_hero.png" alt="PowerDown"></a><br><b>PowerDown</b>: Tape stops and backspins</td></tr>
</table>

## Suites

| Suite | Screenshot | Plugin | Description |
|---|---|---|---|
| [**FantasticPlugins**](suites/fantastic/README.md) | <a href="tools/manuals/screens/contour_eq_hero.png"><img src="tools/manuals/screens/contour_eq_hero.png" alt="Contour EQ" width="360"></a> | [**Contour EQ**](suites/fantastic/plugins/contour_eq) | 24-band dynamic parametric EQ with Spectral carving, per-band saturation, M/S Blend, spectrum display, EQ Match and EQ Sketch |
|  | <a href="tools/manuals/screens/taper_hero.png"><img src="tools/manuals/screens/taper_hero.png" alt="Taper" width="360"></a> | [**Taper**](suites/fantastic/plugins/taper) | Compressor with 14 styles, analog character, side chain EQ and oversampling |
|  | <a href="tools/manuals/screens/canopy_hero.png"><img src="tools/manuals/screens/canopy_hero.png" alt="Canopy" width="360"></a> | [**Canopy**](suites/fantastic/plugins/canopy) | Mastering limiter with 8 styles, true peak limiting, loudness metering and dither |
|  | <a href="tools/manuals/screens/shush_hero.png"><img src="tools/manuals/screens/shush_hero.png" alt="Shush" width="360"></a> | [**Shush**](suites/fantastic/plugins/shush) | De-esser with Single Vocal detection, split band processing and a trigger spectrum |
|  | <a href="tools/manuals/screens/latch_hero.png"><img src="tools/manuals/screens/latch_hero.png" alt="Latch" width="360"></a> | [**Latch**](suites/fantastic/plugins/latch) | Gate/expander with six styles (incl. upward expansion and ducking) and an expert side chain |
|  | <a href="tools/manuals/screens/kiln_hero.png"><img src="tools/manuals/screens/kiln_hero.png" alt="Kiln" width="360"></a> | [**Kiln**](suites/fantastic/plugins/kiln) | Multiband distortion and saturation: 26 tube, tape, amp, transformer, saturation and FX styles, with drag-and-drop modulation |
|  | <a href="tools/manuals/screens/cellar_hero.png"><img src="tools/manuals/screens/cellar_hero.png" alt="Cellar" width="360"></a> | [**Cellar**](suites/fantastic/plugins/cellar) | Algorithmic reverb with stepless room models, Decay Rate EQ, Post EQ and decay visualization |
|  | <a href="tools/manuals/screens/terrace_hero.png"><img src="tools/manuals/screens/terrace_hero.png" alt="Terrace" width="360"></a> | [**Terrace**](suites/fantastic/plugins/terrace) | Multiband compressor/expander with up to 6 freely placed bands and Dynamic Phase processing |
|  | <a href="tools/manuals/screens/refrain_hero.png"><img src="tools/manuals/screens/refrain_hero.png" alt="Refrain" width="360"></a> | [**Refrain**](suites/fantastic/plugins/refrain) | Stereo delay with 16 taps, five effects, six character filters in the feedback and drag-and-drop modulation |
| [**Breakers Audio**](suites/breakers/README.md)<br>Core Series | <a href="tools/manuals/screens/b_delay_hero.png"><img src="tools/manuals/screens/b_delay_hero.png" alt="B-Delay" width="360"></a> | [**B-Delay**](suites/breakers/plugins/b_delay) | Hybrid delay: tape-style time changes, modulation, ping pong, feedback filters, LoFi, analog character |
|  | <a href="tools/manuals/screens/b_reverb.png"><img src="tools/manuals/screens/b_reverb.png" alt="B-Reverb" width="360"></a> | [**B-Reverb**](suites/breakers/plugins/b_reverb) | Algorithmic FIR reverb: synthesized impulse responses with shaped envelopes, time filters, echoes, dynamics, modulation |
|  | <a href="tools/manuals/screens/b_comp_hero.png"><img src="tools/manuals/screens/b_comp_hero.png" alt="B-Comp" width="360"></a> | [**B-Comp**](suites/breakers/plugins/b_comp) | Compressor: Punch, tempo-synced release, auto makeup, parallel mix, analog character, limiter, VU meter |
|  | <a href="tools/manuals/screens/b_debreath.png"><img src="tools/manuals/screens/b_debreath.png" alt="B-DeBreath" width="360"></a> | [**B-DeBreath**](suites/breakers/plugins/b_debreath) | Breath remover: automatic breath detection with look-ahead fades, voice and breath paths, room tone |
|  | <a href="tools/manuals/screens/b_harmony_hero.png"><img src="tools/manuals/screens/b_harmony_hero.png" alt="B-Harmony" width="360"></a> | [**B-Harmony**](suites/breakers/plugins/b_harmony) | Eight-voice vocal harmonizer: graph harmonies, MIDI and generated chords in key, per-voice formant, delay, filter and pan, nine modulators |
|  | <a href="tools/manuals/screens/b_max2_hero.png"><img src="tools/manuals/screens/b_max2_hero.png" alt="B-Max2" width="360"></a> | [**B-Max2**](suites/breakers/plugins/b_max2) | Mastering peak maximizer: look-ahead brickwall limiter with automatic release, dither and noise shaping |
|  | <a href="tools/manuals/screens/b_max3_hero.png"><img src="tools/manuals/screens/b_max3_hero.png" alt="B-Max3" width="360"></a> | [**B-Max3**](suites/breakers/plugins/b_max3) | Five-band mastering peak maximizer: linear-phase bands under one central limiter, per band Gain/Priority/Release, Separation, profiles, dither and noise shaping |
|  | <a href="tools/manuals/screens/b_pitch_hero.png"><img src="tools/manuals/screens/b_pitch_hero.png" alt="B-Pitch" width="360"></a> | [**B-Pitch**](suites/breakers/plugins/b_pitch) | Graphical pitch correction: scans the track as it plays, cuts it into notes, piano-roll editing with eight tools, per-note Speed/Note Transition/Ratio, natural and synthetic vibrato, microtonal scales, MIDI export |
|  | <a href="tools/manuals/screens/b_pitch_rt_hero.png"><img src="tools/manuals/screens/b_pitch_rt_hero.png" alt="B-Pitch RT" width="360"></a> | [**B-Pitch RT**](suites/breakers/plugins/b_pitch_rt) | Real-time pitch correction: Speed and Note Transition, Tolerance, Vibrato, Correction %, the keyboard's five note rules and range, reference tone or MIDI target pitch, zero latency (or Low / High Quality), MIDI Learn |
|  | <a href="tools/manuals/screens/b_stereo_hero.png"><img src="tools/manuals/screens/b_stereo_hero.png" alt="B-Stereo" width="360"></a> | [**B-Stereo**](suites/breakers/plugins/b_stereo) | Stereo image processor: width, asymmetry, rotation and a phase-compensated bass shuffler, with M/S input, polarity and swap correction |
|  | <a href="tools/manuals/screens/b_fader_hero.png"><img src="tools/manuals/screens/b_fader_hero.png" alt="B-Fader" width="360"></a> | [**B-Fader**](suites/breakers/plugins/b_fader) | Automatic vocal gain rider: rides the vocal toward a target within a range, follows the music via side chain, Live mode with Spill, writes/reads its fader as automation |
|  | <a href="tools/manuals/screens/b_lufs_main.png"><img src="tools/manuals/screens/b_lufs_main.png" alt="B-LUFS" width="360"></a> | [**B-LUFS**](suites/breakers/plugins/b_lufs) | Loudness meter: momentary, short term, long term by three methods (EBU, LM1, dialog), loudness range, true peak, warnings and counters, history graph, real-time and off-line CSV logs, mono to 5.1 |
|  | <a href="tools/manuals/screens/b_bender_hero.png"><img src="tools/manuals/screens/b_bender_hero.png" alt="B-Bender" width="360"></a> | [**B-Bender**](suites/breakers/plugins/b_bender) | Voice pitch and formant shifter: bends a voice's notes and character in real time, with modulation |
|  | <a href="tools/manuals/screens/b_double_hero.png"><img src="tools/manuals/screens/b_double_hero.png" alt="B-Double" width="360"></a> | [**B-Double**](suites/breakers/plugins/b_double) | Six-voice detuner: one take becomes two, four or six voices, detuned, delayed and spread across the stereo field |
| Classics Series | <a href="tools/manuals/screens/c_opto_2a_hero.png"><img src="tools/manuals/screens/c_opto_2a_hero.png" alt="C-Opto 2A" width="360"></a> | [**C-Opto 2A**](suites/breakers/plugins/c_opto_2a) | Tube opto compressor/limiter |
|  | <a href="tools/manuals/screens/c_opto_3a_hero.png"><img src="tools/manuals/screens/c_opto_3a_hero.png" alt="C-Opto 3A" width="360"></a> | [**C-Opto 3A**](suites/breakers/plugins/c_opto_3a) | Solid-state opto compressor/limiter |
|  | <a href="tools/manuals/screens/c_fet_76_hero.png"><img src="tools/manuals/screens/c_fet_76_hero.png" alt="C-FET 76" width="360"></a> | [**C-FET 76**](suites/breakers/plugins/c_fet_76) | FET compressor/limiter with two revisions and All mode |
|  | <a href="tools/manuals/screens/c_strip_4000e_hero.png"><img src="tools/manuals/screens/c_strip_4000e_hero.png" alt="C-Strip 4000E" width="360"></a> | [**C-Strip 4000E**](suites/breakers/plugins/c_strip_4000e) | Large-format console channel strip: filters, four-band EQ, compressor/limiter, expander/gate |
|  | <a href="tools/manuals/screens/c_bus_4000g.png"><img src="tools/manuals/screens/c_bus_4000g.png" alt="C-Bus 4000G" width="360"></a> | [**C-Bus 4000G**](suites/breakers/plugins/c_bus_4000g) | Console master bus compressor (G series) with external side chain and autofade |
| Vintage Series | <a href="tools/manuals/screens/v_tape_15_hero.png"><img src="tools/manuals/screens/v_tape_15_hero.png" alt="V-Tape 15" width="360"></a> | [**V-Tape 15**](suites/breakers/plugins/v_tape_15) | Tube quarter-inch tape machine with tape delay |
|  | <a href="tools/manuals/screens/v_mu_670_hero.png"><img src="tools/manuals/screens/v_mu_670_hero.png" alt="V-Mu 670" width="360"></a> | [**V-Mu 670**](suites/breakers/plugins/v_mu_670) | Stereo variable-mu tube limiter |
|  | <a href="tools/manuals/screens/v_peq_1a_hero.png"><img src="tools/manuals/screens/v_peq_1a_hero.png" alt="V-PEQ 1A" width="360"></a> | [**V-PEQ 1A**](suites/breakers/plugins/v_peq_1a) | Passive tube program equalizer |
|  | <a href="tools/manuals/screens/v_tape_37_hero.png"><img src="tools/manuals/screens/v_tape_37_hero.png" alt="V-Tape 37" width="360"></a> | [**V-Tape 37**](suites/breakers/plugins/v_tape_37) | Four-track one-inch tube tape machine: tape color and compression, wow and flutter, tape delay |
|  | <a href="tools/manuals/screens/v_adt_66_hero.png"><img src="tools/manuals/screens/v_adt_66_hero.png" alt="V-ADT 66" width="360"></a> | [**V-ADT 66**](suites/breakers/plugins/v_adt_66) | Tape double tracker: two tape machines for a second-performance double, plus tape flanging and phasing |
|  | <a href="tools/manuals/screens/v_master_410_hero.png"><img src="tools/manuals/screens/v_master_410_hero.png" alt="V-Master 410" width="360"></a> | [**V-Master 410**](suites/breakers/plugins/v_master_410) | Mastering transfer console: tape equalization, a stepped equalizer, a diode limiter, a spreader and a meter bridge |
| Florence Series | <a href="tools/manuals/screens/f_vox_hero.png"><img src="tools/manuals/screens/f_vox_hero.png" alt="F-Vox" width="360"></a> | [**F-Vox**](suites/breakers/plugins/f_vox) | Vocal dynamics in three controls: gate, compressor with automatic makeup, output limiter |
|  | <a href="tools/manuals/screens/f_channel_hero.png"><img src="tools/manuals/screens/f_channel_hero.png" alt="F-Channel" width="360"></a> | [**F-Channel**](suites/breakers/plugins/f_channel) | Channel strip: four-band EQ with analyzer, gate/expander and compressor with side chains, clip guard, fader, rotation |
|  | <a href="tools/manuals/screens/f_comp_hero.png"><img src="tools/manuals/screens/f_comp_hero.png" alt="F-Comp" width="360"></a> | [**F-Comp**](suites/breakers/plugins/f_comp) | Program compressor/expander: five controls, ARC, Electro/Opto, Warm/Smooth, mix, trim, output limiter |
| Session Series | <a href="tools/manuals/screens/s_channel_hero.png"><img src="tools/manuals/screens/s_channel_hero.png" alt="S-Channel" width="360"></a> | [**S-Channel**](suites/breakers/plugins/s_channel) | All-in-one channel strip: Pre, Gate, DS, EQ and Comp modules in any order, each in ST/DUO/MS, and a master section |
|  | <a href="tools/manuals/screens/s_vocals_hero.png"><img src="tools/manuals/screens/s_vocals_hero.png" alt="S-Vocals" width="360"></a> | [**S-Vocals**](suites/breakers/plugins/s_vocals) | Vocal chain on six faders (Bass, Treble, Compress, Reverb, Delay, Pitch), each with three colors and clear |
|  | <a href="tools/manuals/screens/s_effects_hero.png"><img src="tools/manuals/screens/s_effects_hero.png" alt="S-Effects" width="360"></a> | [**S-Effects**](suites/breakers/plugins/s_effects) | Effects unit on six faders (EQ, Distortion, Reverb, Short Delay, Long Delay, Pitch), each with three colors and clear; Direct switch, echo throws, ducking |
|  | <a href="tools/manuals/screens/s_tame_hero.png"><img src="tools/manuals/screens/s_tame_hero.png" alt="S-Tame" width="360"></a> | [**S-Tame**](suites/breakers/plugins/s_tame) | Vocal smoother: dynamic De-Box, De-Harsh and De-Ess bands in series |
|  | <a href="tools/manuals/screens/s_space_hero.png"><img src="tools/manuals/screens/s_space_hero.png" alt="S-Space" width="360"></a> | [**S-Space**](suites/breakers/plugins/s_space) | Delay and reverb console: Tape, Throw, Slap and Crowd delays routed into Plate, Room, Hall and Space reverbs |
|  | <a href="tools/manuals/screens/s_bigvocal_hero.png"><img src="tools/manuals/screens/s_bigvocal_hero.png" alt="S-BigVocal" width="360"></a> | [**S-BigVocal**](suites/breakers/plugins/s_bigvocal) | Vocal channel on a few knobs: LoCut/HiCut/MidDip, 6 kHz de-esser, one-knob compressor, Lows/Presence/Air, Focus band, tube and solid-state saturation, Mix |
|  | <a href="tools/manuals/screens/s_stack_main.png"><img src="tools/manuals/screens/s_stack_main.png" alt="S-Stack" width="360"></a> | [**S-Stack**](suites/breakers/plugins/s_stack) | Vocal alignment: puts doubles, harmonies and backing vocals in time and in tune with their lead |
| Guild Series | <a href="tools/manuals/screens/g_tube2_hero.png"><img src="tools/manuals/screens/g_tube2_hero.png" alt="G-Tube2" width="360"></a> | [**G-Tube2**](suites/breakers/plugins/g_tube2) | Dual-stage tube saturator: even-harmonic Beauty and odd-harmonic Beast stages, transformer, bass relief, tone shelves, THD meter, up to 8x oversampling |
|  | <a href="tools/manuals/screens/g_tubemini_hero.png"><img src="tools/manuals/screens/g_tubemini_hero.png" alt="G-TubeMini" width="360"></a> | [**G-TubeMini**](suites/breakers/plugins/g_tubemini) | One-knob triode drive with a cathode follower and transformer |
|  | <a href="tools/manuals/screens/g_drumtrigger_main.png"><img src="tools/manuals/screens/g_drumtrigger_main.png" alt="G-DrumTrigger" width="360"></a> | [**G-DrumTrigger**](suites/breakers/plugins/g_drumtrigger) | Drum replacement and reinforcement: eight sample slots per track, pre-hit layers that lead into each hit, bleed suppression from the other drum tracks, a transient-driven gate, MIDI in/out and MIDI capture |
| [**Aldebaran Audio**](suites/aldebaran/README.md) | <a href="tools/manuals/screens/vocalpitch_rt_hero.png"><img src="tools/manuals/screens/vocalpitch_rt_hero.png" alt="VocalPitch RT" width="360"></a> | [**VocalPitch RT**](suites/aldebaran/plugins/vocalpitch_rt) | Real-time pitch correction for voices and solo instruments, from natural tuning to the hard-tuned sound, with zero latency available |
|  | <a href="tools/manuals/screens/vocalpitch_pro_hero.png"><img src="tools/manuals/screens/vocalpitch_pro_hero.png" alt="VocalPitch Pro" width="360"></a> | [**VocalPitch Pro**](suites/aldebaran/plugins/vocalpitch_pro) | Graphical pitch and timing editor: real-time tuning to the key, note-by-note editing on a pitch graph, timing fixes, up to four harmonies |
|  | <a href="tools/manuals/screens/keysense_hero.png"><img src="tools/manuals/screens/keysense_hero.png" alt="KeySense" width="360"></a> | [**KeySense**](suites/aldebaran/plugins/keysense) | Key, scale, reference tuning and tempo detection; sends the key to every Aldebaran tuner in the project |
|  | <a href="tools/manuals/screens/chorale_hero.png"><img src="tools/manuals/screens/chorale_hero.png" alt="Chorale" width="360"></a> | [**Chorale**](suites/aldebaran/plugins/chorale) | Choir effect: one voice becomes 4 to 32 singers, each with its own pitch, timing, vibrato and voice, placed on a stage |
|  | <a href="tools/manuals/screens/tandem_hero.png"><img src="tools/manuals/screens/tandem_hero.png" alt="Tandem" width="360"></a> | [**Tandem**](suites/aldebaran/plugins/tandem) | Vocal doubler: a second voice or a pair, with its own pitch, timing, vibrato and timbre, in unison or an octave away |
| [**Nucleon Audio**](suites/nucleon/README.md) | <a href="tools/manuals/screens/exosphere_hero.png"><img src="tools/manuals/screens/exosphere_hero.png" alt="Exosphere" width="360"></a> | [**Exosphere**](suites/nucleon/plugins/exosphere) | Mastering suite: a reorderable chain of up to 21 modules, an assistant (Navigator), reference tracks, codec preview, dither and full metering |
|  | <a href="tools/manuals/screens/shellac_hero.png"><img src="tools/manuals/screens/shellac_hero.png" alt="Shellac" width="360"></a> | [**Shellac**](suites/nucleon/plugins/shellac) | Record player emulator: decade, RPM, spindown, lo-fi sampler, wear, mechanical and electrical noise, dust, scratches and warp |
| [**Folkvang Audio**](suites/folkvang/README.md) | <a href="tools/manuals/screens/eraverb_hero.png"><img src="tools/manuals/screens/eraverb_hero.png" alt="EraVerb" width="360"></a> | [**EraVerb**](suites/folkvang/plugins/eraverb) | Vintage algorithmic reverb, 22 modes: the halls, plates, rooms and gated sounds of the first digital reverbs, with their converters and modulation, or clean |
| [**Audio Crew**](suites/audiocrew/README.md) | <a href="tools/manuals/screens/soundsculptor_hero.png"><img src="tools/manuals/screens/soundsculptor_hero.png" alt="SoundSculptor" width="360"></a> | [**SoundSculptor**](suites/audiocrew/plugins/soundsculptor) | Shaped multi-effect: twelve effects and two tools in a chain, moved by drawn waves and by the music, in up to three bands |
|  | <a href="tools/manuals/screens/dragtime_hero.png"><img src="tools/manuals/screens/dragtime_hero.png" alt="DragTime" width="360"></a> | [**DragTime**](suites/audiocrew/plugins/dragtime) | Tape-style slowdown: half-speed, third-speed and slower, locked to the song |
|  | <a href="tools/manuals/screens/powerdown_hero.png"><img src="tools/manuals/screens/powerdown_hero.png" alt="PowerDown" width="360"></a> | [**PowerDown**](suites/audiocrew/plugins/powerdown) | Tape stops, dives, stutters and backspins in time with the song |

## Host compatibility

`X` = working; `-` = not working; a blank cell = not tested yet.

| Suite | Plugin | REAPER (Windows) | FL Studio (Windows) | Ableton Live (macOS) | AudioCraft (ArtCraft DAW) |
|---|---|---|---|---|---|
| FantasticPlugins | [Contour EQ](suites/fantastic/plugins/contour_eq) |  |  |  |  |
| FantasticPlugins | [Taper](suites/fantastic/plugins/taper) |  |  |  |  |
| FantasticPlugins | [Canopy](suites/fantastic/plugins/canopy) |  |  |  |  |
| FantasticPlugins | [Shush](suites/fantastic/plugins/shush) |  |  |  |  |
| FantasticPlugins | [Latch](suites/fantastic/plugins/latch) |  |  |  |  |
| FantasticPlugins | [Kiln](suites/fantastic/plugins/kiln) |  |  |  |  |
| FantasticPlugins | [Cellar](suites/fantastic/plugins/cellar) |  |  |  |  |
| FantasticPlugins | [Terrace](suites/fantastic/plugins/terrace) |  |  |  |  |
| FantasticPlugins | [Refrain](suites/fantastic/plugins/refrain) |  |  |  |  |
| Breakers Audio | [B-Delay](suites/breakers/plugins/b_delay) |  |  |  |  |
| Breakers Audio | [B-Reverb](suites/breakers/plugins/b_reverb) |  |  |  |  |
| Breakers Audio | [B-Comp](suites/breakers/plugins/b_comp) |  |  |  |  |
| Breakers Audio | [B-DeBreath](suites/breakers/plugins/b_debreath) |  |  |  |  |
| Breakers Audio | [B-Harmony](suites/breakers/plugins/b_harmony) |  |  |  |  |
| Breakers Audio | [B-Max2](suites/breakers/plugins/b_max2) |  |  |  |  |
| Breakers Audio | [B-Max3](suites/breakers/plugins/b_max3) |  |  |  |  |
| Breakers Audio | [B-Pitch](suites/breakers/plugins/b_pitch) |  |  |  |  |
| Breakers Audio | [B-Pitch RT](suites/breakers/plugins/b_pitch_rt) |  |  |  |  |
| Breakers Audio | [B-Stereo](suites/breakers/plugins/b_stereo) |  |  |  |  |
| Breakers Audio | [B-Fader](suites/breakers/plugins/b_fader) |  |  |  |  |
| Breakers Audio | [B-LUFS](suites/breakers/plugins/b_lufs) |  |  |  |  |
| Breakers Audio | [B-Bender](suites/breakers/plugins/b_bender) |  |  |  |  |
| Breakers Audio | [B-Double](suites/breakers/plugins/b_double) |  |  |  |  |
| Breakers Audio | [C-Opto 2A](suites/breakers/plugins/c_opto_2a) |  |  |  |  |
| Breakers Audio | [C-Opto 3A](suites/breakers/plugins/c_opto_3a) |  |  |  |  |
| Breakers Audio | [C-FET 76](suites/breakers/plugins/c_fet_76) |  |  |  |  |
| Breakers Audio | [C-Strip 4000E](suites/breakers/plugins/c_strip_4000e) |  |  |  |  |
| Breakers Audio | [C-Bus 4000G](suites/breakers/plugins/c_bus_4000g) |  |  |  |  |
| Breakers Audio | [V-Tape 15](suites/breakers/plugins/v_tape_15) |  |  |  |  |
| Breakers Audio | [V-Mu 670](suites/breakers/plugins/v_mu_670) |  |  |  |  |
| Breakers Audio | [V-PEQ 1A](suites/breakers/plugins/v_peq_1a) |  |  |  |  |
| Breakers Audio | [V-Tape 37](suites/breakers/plugins/v_tape_37) |  |  |  |  |
| Breakers Audio | [V-ADT 66](suites/breakers/plugins/v_adt_66) |  |  |  |  |
| Breakers Audio | [V-Master 410](suites/breakers/plugins/v_master_410) |  |  |  |  |
| Breakers Audio | [F-Vox](suites/breakers/plugins/f_vox) |  |  |  |  |
| Breakers Audio | [F-Channel](suites/breakers/plugins/f_channel) |  |  |  |  |
| Breakers Audio | [F-Comp](suites/breakers/plugins/f_comp) |  |  |  |  |
| Breakers Audio | [S-Channel](suites/breakers/plugins/s_channel) |  |  |  |  |
| Breakers Audio | [S-Vocals](suites/breakers/plugins/s_vocals) |  |  |  |  |
| Breakers Audio | [S-Effects](suites/breakers/plugins/s_effects) |  |  |  |  |
| Breakers Audio | [S-Tame](suites/breakers/plugins/s_tame) |  |  |  |  |
| Breakers Audio | [S-Space](suites/breakers/plugins/s_space) |  |  |  |  |
| Breakers Audio | [S-BigVocal](suites/breakers/plugins/s_bigvocal) |  |  |  |  |
| Breakers Audio | [S-Stack](suites/breakers/plugins/s_stack) |  |  |  |  |
| Breakers Audio | [G-Tube2](suites/breakers/plugins/g_tube2) |  |  |  |  |
| Breakers Audio | [G-TubeMini](suites/breakers/plugins/g_tubemini) |  |  |  |  |
| Breakers Audio | [G-DrumTrigger](suites/breakers/plugins/g_drumtrigger) |  |  |  |  |
| Aldebaran Audio | [VocalPitch RT](suites/aldebaran/plugins/vocalpitch_rt) |  |  |  |  |
| Aldebaran Audio | [VocalPitch Pro](suites/aldebaran/plugins/vocalpitch_pro) |  |  |  |  |
| Aldebaran Audio | [KeySense](suites/aldebaran/plugins/keysense) |  |  |  |  |
| Aldebaran Audio | [Chorale](suites/aldebaran/plugins/chorale) |  |  |  |  |
| Aldebaran Audio | [Tandem](suites/aldebaran/plugins/tandem) |  |  |  |  |
| Nucleon Audio | [Exosphere](suites/nucleon/plugins/exosphere) |  |  |  |  |
| Nucleon Audio | [Shellac](suites/nucleon/plugins/shellac) |  |  |  |  |
| Folkvang Audio | [EraVerb](suites/folkvang/plugins/eraverb) |  |  |  |  |
| Audio Crew | [SoundSculptor](suites/audiocrew/plugins/soundsculptor) |  |  |  |  |
| Audio Crew | [DragTime](suites/audiocrew/plugins/dragtime) |  |  |  |  |
| Audio Crew | [PowerDown](suites/audiocrew/plugins/powerdown) |  |  |  |  |

## Layout

- `crates/`: shared DSP, GUI, modulation and tuning crates.
- `suites/<suite>/`: suite identity (`suite.toml`, `<suite>_kit`), optional suite DSP crates, a
  plugin `template/`, and each plugin as its own crate under `plugins/`.
- `vendor/`: patched baseview, egui-baseview, nice-plug and nice-plug-egui crates, selected by
  `[patch.crates-io]` in the workspace manifest.
- `xtask/`, `tools/`: workspace automation, release-manifest generation and user-guide
  generation.
- `manuals/`: generated guides (PDFs are ignored by git) and the brand-art sources in
  `images/`.

- **Shared code** goes in `crates/`: anything two suites could use. Register new crates under `[workspace.dependencies]` in the root `Cargo.toml`.
- **Suite code** goes in the suite's kit crate (`suites/<suite>/crates/<suite>_kit`): its identity and anything only its plugins share. A suite can have more kit crates in `suites/<suite>/crates/`.
- **Each plugin** is its own crate in `suites/<suite>/plugins/`, so it can be built, tested and bundled on its own. The workspace picks up new crates in these folders automatically.

[ARCHITECTURE.md](ARCHITECTURE.md) explains the dependency direction, plugin anatomy, runtime
model, vendored layers and release pipeline.

## Building

```powershell
# List the suites and their plugins. `xtask` is the default workspace member, so a bare
# `cargo run` does the same without building a plugin.
cargo xtask suites

# Check or build one plugin without compiling the other suites.
cargo check -p contour_eq
cargo build -p contour_eq --release

# Build every plugin. Bare `cargo build` builds only the workspace tool.
cargo build --workspace --release

# Bundle one plugin, several, a whole suite, or every suite. Output is sorted into
# target/bundled/<Suite>/<Series>/ (Breakers Audio has series; the other suites don't)
cargo xtask bundle contour_eq --release
cargo xtask bundle -p contour_eq -p taper --release
cargo xtask bundle-suite fantastic --release
cargo xtask bundle-suite all --release

# Run all tests. Bare `cargo test` covers only the workspace tool.
cargo test --workspace

# Run a plugin as a standalone app (no DAW needed). `--backend dummy` needs no audio device.
cargo run -p contour_eq --features standalone --release -- --backend dummy
```

Copy the resulting `.vst3` folders to `C:\Program Files\Common Files\VST3\` and the `.clap` files to `C:\Program Files\Common Files\CLAP\`. (Released versions are easier to get with the [installer](#installing).)

### macOS

On a Mac, `rustup target add x86_64-apple-darwin aarch64-apple-darwin`, then `cargo xtask bundle-suite all --universal --release` builds universal (Intel + Apple Silicon) bundles. Install to `~/Library/Audio/Plug-Ins/VST3/` and `~/Library/Audio/Plug-Ins/CLAP/`. The bundles are ad-hoc signed, not notarized, so after downloading run `xattr -dr com.apple.quarantine` on them once.

### Releases

Releases are built on GitHub. First set the new version under `[workspace.package]` in `Cargo.toml` (hosts show it as the plugin version), commit and push. Then: Actions tab, **Release**, *Run workflow*, with the same version (for example `v1.2.3`); the run stops at once if the two don't match. It builds Windows, macOS and Linux (x86_64, glibc 2.35+) and the user guides, and attaches one zip per suite and platform (`Breakers-Audio-Windows-v1.2.3.zip`, `Breakers-Audio-macOS-v1.2.3.zip`, `Breakers-Audio-Linux-v1.2.3.zip`, ...) to a draft release, each sorted by suite and series with a `User Guides` folder. A `manifest.json` (written by `tools/release/manifest.py`) lists every suite with its description (from `suite.toml`), plugins, guides and downloads (size, SHA-256, URL), for an installer to read. Check the draft on the Releases page, then publish it. Turn off *Create a draft release* for a test build whose zips are only attached to the run.

`rust-toolchain.toml` pins the Rust version, so local and release builds use the same compiler.

## Contributor documentation

- [AGENTS.md](AGENTS.md): working rules for contributors and coding agents, including the
  clean-room constraints and plugin checklists.
- [ARCHITECTURE.md](ARCHITECTURE.md): how the workspace is layered, how a plugin runs, and what
  each tool owns.
- [CHANGELOG.md](CHANGELOG.md): user-visible changes by release.
- [CLEAN-ROOM.md](CLEAN-ROOM.md) and [ATTRIBUTION.md](ATTRIBUTION.md): provenance, assets and
  licensing requirements.

## Adding a plugin

```powershell
cargo xtask new breakers "Tape Echo"
```

This creates `suites/breakers/plugins/tape_echo` from the suite's `template/` folder: a complete, building plugin (parameters, factory presets with a validation test, the suite's editor style, a standalone binary) with the suite's vendor, a unique CLAP ID (`com.breakersaudio.tape-echo`) and VST3 class ID, and a `bundler.toml` entry. Then build it out from there.

To rename a plugin before release (crate, folder, type names, display name, CLAP and VST3 IDs, preset folder name and bundle name):

```powershell
cargo xtask rename b_delay "Tide Echo"
```

## Adding a suite

1. Create `suites/<suite>/` with a `suite.toml` (copy one and change the name, kit crate, CLAP prefix and VST3 prefix).
2. Create its kit crate in `suites/<suite>/crates/<suite>_kit` with a `pub const SUITE: craft_gui::suite::Suite` (vendor, URL, Documents folder, CLAP prefix), and register it under `[workspace.dependencies]` in the root `Cargo.toml`.
3. Add a `template/` folder (copy another suite's and adjust the editor), then `cargo xtask new <suite> "<Name>"`.

## Rules that keep saved projects and presets working

Hosts identify plugins by their IDs, and projects and presets store parameters by ID. Once a plugin has been released, never change its:

- `CLAP_ID`, `VST3_CLASS_ID` or `NAME`
- parameter IDs (`#[id = "..."]`) or enum variant names used in presets
- `PluginId` name in `factory.rs` (it names the preset folder)

Each suite stores user files in `Documents\<suite folder>\<Plugin>\` (for example `Documents\FantasticPlugins\Taper\Presets`), so suites never mix their files. Presets use the same `.fppreset` JSON format in every suite.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

The patched crates in `vendor/` keep their own licenses: baseview and egui-baseview are MIT or Apache-2.0, and nice-plug-egui is ISC (see the license files in each folder).

### Brand names and logos

The licenses above cover the source code only. They do not cover the brand names (Crafted Audio, VST_Craft, Breakers Audio, FantasticPlugins, Nucleon Audio, Aldebaran Audio, Folkvang Audio, Audio Crew and the plugin names) or the logos and brand art: the files in `manuals/images/` and in the suites' `art/` folders, and the logos the editors draw. All rights to them are reserved. You may build and use the plugins as they are, but if you distribute modified versions, replace the names and logos with your own.
