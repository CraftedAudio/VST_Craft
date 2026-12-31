# Attribution

Every asset the project includes, ships, embeds, downloads for the user or shows in its
documentation, as [CLEAN-ROOM.md](CLEAN-ROOM.md) requires. Add a row in the same change that
adds the asset.

## Original work

| Path | What | Author | Licence | How it was made |
|---|---|---|---|---|
| `suites/*/plugins/*/src/editor*`, `suites/*/crates/*_kit/`, `crates/craft_gui/` | All plugin panels, knobs, meters, displays and icons | VST_Craft contributors | MIT OR Apache-2.0 | Drawn in code with egui at run time; no image files |
| `suites/*/plugins/*/src/factory.rs`, `presets.rs`, `crates/craft_mod/src/presets.rs` | Factory presets and modulation shapes | VST_Craft contributors | MIT OR Apache-2.0 | Written for this project |
| `suites/breakers/crates/breakers_dsp/src/trigger.rs` (`synth`) | G-DrumTrigger's built-in drum sounds | VST_Craft contributors | MIT OR Apache-2.0 | Synthesized in code |
| `FP_TEST_SIGNAL` in each plugin's `lib.rs`, `suites/breakers/plugins/s_stack/src/demo.rs` | Test and demo signals | VST_Craft contributors | MIT OR Apache-2.0 | Synthesized in code |
| `tools/manuals/screens/` | Screenshots in the READMEs and user guides | VST_Craft contributors | MIT OR Apache-2.0 | Captured from our own debug standalones with the synthesized test signal |
| `tools/manuals/content/` | User guide text | VST_Craft contributors | MIT OR Apache-2.0 | Written for this project |

## Brand art (not open source)

| Path | What | Owner | Licence |
|---|---|---|---|
| `manuals/images/` | Suite, series and project logos, README header | Crafted Audio (the maintainer) | All rights reserved |
| `suites/audiocrew/crates/audiocrew_kit/art/`, `suites/birchsound/crates/birchsound_kit/art/`, `suites/folkvang/crates/folkvang_kit/art/` | Suite marks embedded in the plugins (`include_bytes!`) | Crafted Audio (the maintainer) | All rights reserved |

Forks should remove these and use their own.

## Fonts

| Path | Font | Author | Source and version | Licence | Used for |
|---|---|---|---|---|---|
| `tools/manuals/fonts/SourceSans3-*.ttf` | Source Sans 3 (Regular, Italic, Light, Semibold, Bold, Bold Italic) | Adobe | [adobe-fonts/source-sans](https://github.com/adobe-fonts/source-sans) release 3.052R, `TTF-source-sans-3.052R.zip`, unchanged | SIL OFL 1.1 (`OFL-SourceSans3.md`) | User guide text |
| `tools/manuals/fonts/SourceCodePro-*.ttf` | Source Code Pro (Regular, Bold) | Adobe | [adobe-fonts/source-code-pro](https://github.com/adobe-fonts/source-code-pro) release 2.042R-u/1.062R-i/1.026R-vf, `TTF-source-code-pro-2.042R-u_1.062R-i.zip`, unchanged | SIL OFL 1.1 (`OFL-SourceCodePro.md`) | User guide monospace text |
| `tools/manuals/fonts/Barlow-*.ttf` | Barlow (Light, Bold) | The Barlow Project Authors | [jpt/barlow](https://github.com/jpt/barlow) tag 1.422, `fonts/ttf/`, unchanged | SIL OFL 1.1 (`OFL-Barlow.txt`) | Series name on drawn Breakers series lockups |
| (dependency) `epaint_default_fonts` 0.37.0 | Ubuntu Light, Hack, Noto Emoji, emoji-icon-font | Canonical, Source Foundry, Google, the egui authors | crates.io | Ubuntu Font Licence 1.0, MIT, SIL OFL 1.1 | Plugin UI text (egui's built-in fonts) |

## Vendored code

| Path | Crate | Source | Licence | Changes |
|---|---|---|---|---|
| `vendor/baseview/` | baseview 0.4.1 | crates.io (RustAudio/baseview) | MIT OR Apache-2.0 | Patched; see its `PATCHED.md` |
| `vendor/egui-baseview/` | egui-baseview 0.9.0 | crates.io | MIT OR Apache-2.0 | Patched; see its `PATCHED.md` |
| `vendor/nice-plug-egui/` | nice-plug-egui 0.6.0 | crates.io (RustAudio/nice-plug) | ISC | Patched; see its `PATCHED.md` |

All other dependencies are listed in `Cargo.lock` and used unchanged. All are permissively
licensed, or offered under a choice of licences and used under the permissive one; the
symphonia crates and `option-ext` are MPL-2.0 and used unmodified.

## Content downloaded for the user

G-DrumTrigger's **Get Kits** page downloads these on request from their publishers. Nothing is
bundled or committed. Each installed kit gets a `Credits.txt` with its licence and credit line.
The list lives in `suites/breakers/plugins/g_drumtrigger/src/kits/mod.rs`.

| Item | Publisher | Download | Licence |
|---|---|---|---|
| DRSKit 2.1 | DrumGizmo.org | drumgizmo.org `DRSKit2_1.zip` | CC BY 4.0 |
| MuldjordKit 3 | DrumGizmo.org | drumgizmo.org `MuldjordKit3.zip` | CC BY 4.0 |
| CrocellKit 1.1 | DrumGizmo.org | drumgizmo.org `CrocellKit1_1.zip` | CC BY 4.0 |
| Naked Drums | Wilkinson Audio | GitHub sfzinstruments, `master` branch archive | CC BY 4.0 |
| Virtuosity Drums 0.925 | Versilian Studios | GitHub sfzinstruments release v0.925 | CC0 |
| Big Rusty Drums 1.100 | Karoryfer Samples | GitHub sfzinstruments release v1.100 | CC0 |
| SM Drums | Scott McLean, Tod Stillwell, Suleiman Ali | the publisher's Google Drive link | Free to use in music, as stated on the publisher's page; no licence text in the download (kept by the maintainer's decision, 2026-11-29) |
| The Open Source Drum Kit | Real Music Media | GitHub crabacus, `master` branch archive | Public domain |
| AVL Drumkits (5 kits, 2023 repacks) | Glen MacArthur | bandshed.net | CC BY-SA 3.0 |
| Salamander Drumkit | Alexander Holm | archive.org | CC BY-SA 3.0 |
| Groove MIDI Dataset 1.0.0 (MIDI only) | Google LLC | storage.googleapis.com magentadata | CC BY 4.0 |

## Fixtures

No audio, MIDI or other test files are committed. Tests generate their signals in code. The
ignored `vocalpitch_pro` `formant_ab` listening test reads a WAV the maintainer supplies locally.
