<p align="center">
  <img src="Manuals/Images/VST_Craft/VST_Craft%20Logos-png/VST_Craft%20README%20header.png" alt="VST_Craft: Crafted Audio, audio plug-in suites" width="100%">
</p>

Audio plugins (VST3 + CLAP) written in Rust with [nice-plug](https://codeberg.org/RustAudio/nice-plug), the community-maintained successor to nih-plug. The workspace holds several plugin **suites** (brands). They share DSP and GUI infrastructure, but each suite has its own identity, look and plugins.

## Suites

| Suite | Plugins |
|---|---|
| [**FantasticPlugins**](suites/fantastic/README.md) | Contour EQ, Taper, Canopy, Terrace, Shush, Cellar, Kiln, Latch, Refrain |
| [**Breakers Audio**](suites/breakers/README.md) | **Core Series:** B-Bender, B-Comp, B-DeBreath, B-Delay, B-Double, B-Fader, B-Harmony, B-LUFS, B-Max2, B-Max3, B-Pitch, B-Pitch RT, B-Reverb, B-Stereo<br>**Classics Series:** C-Bus 4000G, C-FET 76, C-Opto 2A, C-Opto 3A, C-Strip 4000E<br>**Vintage Series:** V-ADT 66, V-Master 410, V-Mu 670, V-PEQ 1A, V-Tape 15, V-Tape 37<br>**Florence Series:** F-Channel, F-Comp, F-Vox<br>**Session Series:** S-BigVocal, S-Channel, S-Space, S-Stack, S-Tame, S-Vocals<br>**Guild Series:** G-DrumTrigger, G-Tube2, G-TubeMini |
| [**Aldebaran Audio**](suites/aldebaran/README.md) | VocalPitch RT, VocalPitch Pro, KeySense, Chorale, Tandem |
| [**Nucleon Audio**](suites/nucleon/README.md) | Exosphere, Shellac |
| [**Folkvang Audio**](suites/folkvang/README.md) | EraVerb |
| [**Audio Crew**](suites/audiocrew/README.md) | SoundSculptor, DragTime, PowerDown |

## Showcase

Click a screenshot for the full size. Every plugin has a PDF user guide with a tour of its controls (see [Releases](https://github.com/CraftedAudio/VST_Craft/releases)).

### FantasticPlugins

Modern mixing tools in one flat style: EQ, compressor, limiter, multiband, de-esser, gate, reverb, distortion and delay.

<table>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/contour_eq_hero.png"><img src="tools/manuals/screens/contour_eq_hero.png" alt="Contour EQ"></a><br><b>Contour EQ</b>: EQ with a live spectrum analyzer</td><td width="50%" align="center"><a href="tools/manuals/screens/terrace_hero.png"><img src="tools/manuals/screens/terrace_hero.png" alt="Terrace"></a><br><b>Terrace</b>: Multiband dynamics</td></tr>
</table>

### Breakers Audio

Hardware-style processors in six series: channel strips, compressors, EQs, tape, vocal tools and drum triggering.

<table>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/v_tape_37_hero.png"><img src="tools/manuals/screens/v_tape_37_hero.png" alt="V-Tape 37"></a><br><b>V-Tape 37</b>: Tape machine</td><td width="50%" align="center"><a href="tools/manuals/screens/s_channel_hero.png"><img src="tools/manuals/screens/s_channel_hero.png" alt="S-Channel"></a><br><b>S-Channel</b>: Channel strip</td></tr>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/c_opto_2a_hero.png"><img src="tools/manuals/screens/c_opto_2a_hero.png" alt="C-Opto 2A"></a><br><b>C-Opto 2A</b>: Optical leveling amplifier</td><td width="50%" align="center"><a href="tools/manuals/screens/v_mu_670_hero.png"><img src="tools/manuals/screens/v_mu_670_hero.png" alt="V-Mu 670"></a><br><b>V-Mu 670</b>: Variable-mu tube compressor</td></tr>
<tr><td width="50%" align="center"><a href="tools/manuals/screens/b_pitch_rt_hero.png"><img src="tools/manuals/screens/b_pitch_rt_hero.png" alt="B-Pitch RT"></a><br><b>B-Pitch RT</b>: Real-time vocal tuning</td><td width="50%" align="center"><a href="tools/manuals/screens/g_drumtrigger_main.png"><img src="tools/manuals/screens/g_drumtrigger_main.png" alt="G-DrumTrigger"></a><br><b>G-DrumTrigger</b>: Drum replacement and reinforcement</td></tr>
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

## Layout

```
VST_Craft/
├── Cargo.toml             # Workspace: members, shared dependency versions, build profiles
├── bundler.toml           # Display names for bundled plugins (all suites)
├── .cargo/config.toml     # `cargo xtask` alias
├── xtask/                 # Bundler plus suite tools: `new`, `rename`, `bundle-suite`, `suites`
├── crates/                # Shared by every suite
│   ├── craft_dsp/         #   DSP: filter design, shelves, state variable filter, crossovers,
│   │                      #   oversampling, zero-latency convolution, loudness (BS.1770 /
│   │                      #   EBU R128), true peak, dither, envelopes, curve fitting
│   ├── craft_gui/         #   Suite identity (Suite, PluginId), presets, undo/A-B history,
│   │                      #   spectrum analyzer, meter ballistics, standard flat widgets and theme
│   ├── craft_tune/        #   Vocal tuning: scales and note grids, correction, vibrato, key and
│                          #   range detection, the real-time tuner, note segments for graph editors,
│                          #   the key, tuning and tempo of whole mixes (songkey, beat), and a
│                          #   choir of up to 32 placed singers with a stage room (choir, room),
│                          #   and a vocal doubler (doubler)
│   └── craft_mod/         #   Drag-and-drop modulation: XLFO, envelope generator and follower,
│                          #   MIDI and XY sources, slots, a real-time engine and its editor
├── suites/
│   ├── fantastic/
│   │   ├── suite.toml     #   Suite settings read by xtask (name, kit crate, ID prefixes)
│   │   ├── crates/fantastic_kit/   # Suite identity
│   │   ├── template/      #   Starting point for `cargo xtask new fantastic ...`
│   │   └── plugins/       #   contour_eq, taper, canopy, terrace, shush, cellar, kiln, latch, refrain
│   ├── breakers/
│   │   ├── suite.toml
│   │   ├── crates/breakers_kit/    # Suite identity + hardware UI kit (panels, knobs, VU meters, ...)
│   │   ├── crates/breakers_dsp/    # Analog models shared by the suite (opto, FET, console strip, tape, vari-mu, passive EQ, hum, channel strip, vocal chain, vocal smoother, delay and reverb console)
│   │   ├── crates/breakers_pitch/  # Shared by the vocal tuners: saved scale, scale bus between instances, studio look
│   │   ├── template/
│   │   └── plugins/       #   Core: b_delay, b_reverb, b_comp, b_debreath, b_harmony, b_max2, b_max3, b_pitch, b_pitch_rt; Classics: c_opto_2a, c_opto_3a, c_fet_76, c_strip_4000e, c_bus_4000g; Vintage: v_tape_15, v_mu_670, v_peq_1a; Florence: f_vox, f_channel, f_comp; Session: s_channel, s_vocals, s_tame, s_space
│   ├── nucleon/
│   │   ├── suite.toml
│   │   ├── crates/nucleon_kit/     # Suite identity + dark analyzer theme and widgets
│   │   ├── crates/nucleon_dsp/     # Mastering DSP: STFT, partitioned FIR, crossovers, source separation, all Exosphere modules
│   │   ├── template/
│   │   └── plugins/       #   exosphere, shellac
│   └── folkvang/
│       ├── suite.toml
│       ├── crates/folkvang_kit/    # Suite identity + era/light/dark themes, brand mark, scalable widgets
│       ├── crates/folkvang_dsp/    # Reverb building blocks and the multi-mode vintage reverb engine
│       ├── template/
│       └── plugins/       #   eraverb
├── Manuals/               # PDF user guides per suite (generated), and the logos in Images/
├── tools/manuals/         # The user guide generator: content, screenshots, build.py (see its README)
└── vendor/                # Patched dependencies, each with a PATCHED.md:
    ├── baseview/          #   windowing library (timer leak, display scaling, keys to the host)
    ├── egui-baseview/     #   file drops, key passthrough, modal-dialog guard
    └── nice-plug-egui/    #   editor windows reopen at their opening size
```

- **Shared code** goes in `crates/`: anything two suites could use. Register new crates under `[workspace.dependencies]` in the root `Cargo.toml`.
- **Suite code** goes in the suite's kit crate (`suites/<suite>/crates/<suite>_kit`): its identity and anything only its plugins share. A suite can have more kit crates in `suites/<suite>/crates/`.
- **Each plugin** is its own crate in `suites/<suite>/plugins/`, so it can be built, tested and bundled on its own. The workspace picks up new crates in these folders automatically.

## Building

```powershell
# List the suites and their plugins
cargo xtask suites

# Bundle one plugin, several, a whole suite, or every suite. Output is sorted into
# target/bundled/<Suite>/<Series>/ (Breakers Audio has series; the other suites don't)
cargo xtask bundle contour_eq --release
cargo xtask bundle -p contour_eq -p taper --release
cargo xtask bundle-suite fantastic --release
cargo xtask bundle-suite all --release

# Run all tests
cargo test --workspace

# Run a plugin as a standalone app (no DAW needed). `--backend dummy` needs no audio device.
cargo run -p contour_eq --features standalone --release -- --backend dummy
```

Copy the resulting `.vst3` folders to `C:\Program Files\Common Files\VST3\` and the `.clap` files to `C:\Program Files\Common Files\CLAP\`.

### macOS

On a Mac, `rustup target add x86_64-apple-darwin aarch64-apple-darwin`, then `cargo xtask bundle-suite all --universal --release` builds universal (Intel + Apple Silicon) bundles. Install to `~/Library/Audio/Plug-Ins/VST3/` and `~/Library/Audio/Plug-Ins/CLAP/`. The bundles are ad-hoc signed, not notarized, so after downloading run `xattr -dr com.apple.quarantine` on them once.

### Releases

Releases are built on GitHub. First set the new version under `[workspace.package]` in `Cargo.toml` (hosts show it as the plugin version), commit and push. Then: Actions tab, **Release**, *Run workflow*, with the same version (e.g. `v0.2.0`); the run stops at once if the two don't match. It builds Windows and macOS and the user guides, and attaches one zip per suite and platform (`Breakers-Audio-Windows-v0.2.0.zip`, `Breakers-Audio-macOS-v0.2.0.zip`, ...) to a draft release, each sorted by suite and series with a `User Guides` folder. A `manifest.json` (written by `tools/release/manifest.py`) lists every suite with its description (from `suite.toml`), plugins, guides and downloads (size, SHA-256, URL), for an installer to read. Check the draft on the Releases page, then publish it. Turn off *Create a draft release* for a test build whose zips are only attached to the run.

`rust-toolchain.toml` pins the Rust version, so local and release builds use the same compiler.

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

The licenses above cover the source code only. They do not cover the brand names (Crafted Audio, VST_Craft, Breakers Audio, FantasticPlugins, Nucleon Audio, Aldebaran Audio, Folkvang Audio, Audio Crew and the plugin names) or the logos and brand art: the files in `Manuals/Images/` and in the suites' `art/` folders, and the logos the editors draw. All rights to them are reserved. You may build and use the plugins as they are, but if you distribute modified versions, replace the names and logos with your own.
