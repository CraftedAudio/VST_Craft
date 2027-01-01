# Changelog

Notable, user-visible changes to VST Craft. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and releases use the `vMAJOR.MINOR.PATCH`
tags shown on GitHub. This file begins with the changes after `v0.3.0`; earlier sections are
reconstructed from the tagged history and GitHub Releases.

## [Unreleased]

### Added

- **birchsound**, a new suite, and its first plugin, **Smoother**: an adaptive resonance suppressor.
  It finds ringing, harsh and boomy frequencies as they come and go and cuts only those. Soft and
  Hard modes, eight nodes with their own Max Cut, mid/side, side chain, Protect Harmonics, Protect
  Transients, Learn and Freeze, Auto Gain, linear phase, and a mode that adds no latency.
- **Fuller** (birchsound): an adaptive tone shaper. It keeps the balance of a sound even by cutting
  what rises above the sound's own trend and boosting what falls below it. Four tone controls, a
  squash range, left/right and mid/side, side chain, Noise Guard, Max Boost and Max Cut, Protect
  Transients, Learn and Freeze, Auto Gain, output filters, and a mode that adds no latency.
- **Crisper** (birchsound): an adaptive transient processor. It turns clicks and hits down or up
  only at the frequencies they are made of. Five nodes shape where it works, and each band can cut
  while the rest boosts, or the other way round. Three window lengths, Ignore Notes, left/right and
  mid/side, Auto Gain, Clip Safe, linear phase, and a mode that adds no latency.
- Exosphere: factory presets for every module, five to eight each, as starting points when you
  build a chain by hand. Open them with **Presets** in a module's header; your own module presets
  are listed below them.
- Root contributor documentation: `AGENTS.md` as the working agreement for coding agents,
  `CLAUDE.md` as a pointer to it, `ARCHITECTURE.md` for the workspace design, and this
  changelog.
- README: replaced the duplicated directory tree with concise orientation bullets and links
  to the contributor documentation.
- Offline measurement mode in every standalone: `measure`, `analyze` and `params` drive the
  plugin headlessly without an audio device. `measure` can feed generated signals or a WAV,
  set and trace parameters, write the processed audio, and report levels, true peak, loudness,
  latency, CPU time and an impulse-response spectrum. Shared by every plugin through
  `craft_host`.

### Fixed

- macOS: B-Pitch, B-Pitch RT, B-LUFS, B-Reverb, G-DrumTrigger, Contour EQ, DragTime, PowerDown,
  SoundSculptor and Exosphere no longer allocate a little memory on the audio thread the first
  time they share data with the editor or a background thread.
- Exosphere: your saved module presets no longer appear in the chain preset browser, where loading
  one emptied the chain. They are still in the module's own **Presets** window.
- Exosphere: the Retro Compressor's Auto Gain now holds the level at high ratios too; before, it
  drove the compressor harder instead. Settings that use Auto Gain will play louder and compress less.
- Pitch plugins (B-Pitch, B-Pitch RT, VocalPitch RT, VocalPitch Pro, B-Bender, B-Harmony, S-Stack,
  Chorale, Tandem and SoundSculptor): consonants such as "s" and "t" are recognized within a few
  milliseconds and left untuned, most noticeably in the live and low-latency modes. In high-quality
  modes, consonants and pauses now cross-fade to the original sound, lined up in time.
- B-Pitch, B-Pitch RT, VocalPitch RT and VocalPitch Pro: a held note is less easily pulled off
  pitch by instruments heard behind the voice, so live recordings with stage bleed tune more
  smoothly. Studio recordings sound the same or slightly cleaner. Latency is unchanged.
- VocalPitch RT and VocalPitch Pro (Auto mode): with fast tuning, sliding quickly to another note
  steps straight to it instead of blipping through the notes between. The Classic
  algorithm is unchanged there.
- B-Pitch RT, VocalPitch RT and VocalPitch Pro: short notes a semitone apart, as in a quick run,
  are followed sooner instead of sometimes being taken for vibrato and skipped.
- Pitch plugins (B-Pitch, B-Pitch RT, VocalPitch RT, VocalPitch Pro, B-Bender, B-Harmony, S-Stack,
  Chorale, Tandem and SoundSculptor): shifted voices keep more of their air. The top octave, most
  noticeable in breath, was dulled slightly even by small corrections.
- EraVerb: reverb tails in the 1970s color stay clean as they fade, and fade further before they
  end, instead of turning noisy. Loud sounds keep their grain, and the Grit modes and Cloister are unchanged.
- B-Double: detuned and octave-down voices no longer roughen on certain notes (for example
  around 82 Hz and 175 Hz). Voices now join whole cycles of the waveform. Latency and controls
  are unchanged.

### Changed

- Workspace tooling: `xtask` is now the default member, so `cargo run` lists the suites and
  plugins instead of failing on ambiguous binaries, and bare `cargo build` or `cargo test`
  stays on the tooling. Use the explicit `-p <crate>` or `--workspace` scopes for plugins.
- Normalized the generic documentation folders to `manuals/images`; brand subfolders keep
  their names. The manual-builder README now describes all six suites and the bundled
  open-licensed fonts, and the release examples use a neutral placeholder version.

## [0.3.0] - 2026-12-18

### Added

- Linux releases: x86_64 bundles for glibc 2.35 and newer, per-suite Linux zips and Linux
  entries in `manifest.json`.
- Contour EQ: a 24-band Spectral Weighting EQ with a smooth analyzer and a dedicated Spectral
  panel.
- Contour EQ: spectral sidechain ducking and resonance suppression.

### Fixed

- S-Channel: corrected the reported latency with the limiter off; it was one sample short.
- G-DrumTrigger: sample collection and preset path handling on Linux, including preservation
  of collected files' modification dates.
- Host wrappers: hardened CLAP/VST3 auxiliary-bus bounds, audio buffer access, and CLAP
  parameter, GUI, track-info and state handling.

## [0.2.0] - 2026-12-07

### Added

- S-Effects, a Session Series effects unit with six processing faders, three colours per
  effect, Direct, Duck, echo throws and metering.
- G-DrumTrigger: pre-hit layers with reverse, stretch, pitch, fades, offset, level, pan and
  phase controls, eight built-in pre-hit sounds, and pre-hit samples carried in presets and
  sessions.
- G-DrumTrigger: loading of WAV files that contain Ogg Vorbis audio.
- Contour EQ: per-band coloured curves with glow fills, per-band Tape/Tube/Transistor/Sheen
  saturation, and M/S Blend placement with mid/side balance and side frequency and gain
  offsets.
- `manifest.json` in release artifacts, for the VST_Craft Installer.
- Installer-based installation instructions, plus the clean-room policy, attribution ledger
  and open-licensed guide fonts.

### Changed

- C-FET 76: feedback sidechain, two-stage release and 4× oversampling, with retuned factory
  presets.
- Pitch processing: pitch readings now land close to the audio they describe, PSOLA marks are
  re-placed after voice onsets, note choice follows short gaps faster, and S-Stack moves pitch
  and formants through the shared engine.
- EraVerb: reduced high-frequency noise in the 70s and 80s colours.

### Fixed

- Pitch processing: octave-up errors and unwanted pitch shifting of consonant noise.
- Contour EQ: Solo now holds until the mouse button is released, and dragging a band while
  soloing starts from the pointer's current position.

## [0.1.0] - 2026-11-28

### Added

- First public release: 57 VST3 and CLAP plugins in six suites (FantasticPlugins, Breakers
  Audio, Aldebaran Audio, Nucleon Audio, Folkvang Audio and Audio Crew).
- The shared DSP, GUI, modulation and tuning crates; suite templates; `xtask` scaffolding and
  bundling commands; the user-guide generator; and the Windows/macOS release workflow.

[Unreleased]: https://github.com/CraftedAudio/VST_Craft/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/CraftedAudio/VST_Craft/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/CraftedAudio/VST_Craft/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/CraftedAudio/VST_Craft/releases/tag/v0.1.0
