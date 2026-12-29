# VST Craft: agent and contributor guide

VST Craft is a Rust Cargo workspace of audio plugins in VST3 and CLAP format. The plugins are
built with **nice-plug** (not nih-plug) and egui, and are organized into separate brand suites.
Read this guide at the start of every session; the per-suite READMEs and the code hold the
details.

Start with [README.md](README.md) for the product and build overview,
[ARCHITECTURE.md](ARCHITECTURE.md) for the workspace boundaries and runtime model, and
[CHANGELOG.md](CHANGELOG.md) for released changes. [CLEAN-ROOM.md](CLEAN-ROOM.md) is the full
clean-room standard and takes precedence for provenance, assets and naming.

## Repository map

- `crates/`: code shared by every suite.
  - `craft_dsp`: filters, envelopes, pitch, PSOLA, convolution, tempo, loudness, true peak,
    dither, oversampling and other DSP building blocks.
  - `craft_gui`: suite and plugin identity, theme, standard widgets, presets browser, undo and
    A/B history, meters, spectrum and window sizing.
  - `craft_mod`: modulation sources, engine, patches, presets and its editor.
  - `craft_tune`: tuning, pitch and timing detection, correction, choir, doubler and related
    editing models.
  - `craft_host`: the offline measurement host shared by every standalone (`measure`, `analyze`
    and `params`); it drives the plugin without an editor or audio device. See its README.
- `suites/<suite>/`: `suite.toml` (name, kit, CLAP/VST3 prefixes, description),
  `crates/<suite>_kit` and optional `<suite>_dsp` crates, `template/`, `plugins/<crate>/`, and
  the suite README.
- `vendor/`: patched baseview, egui-baseview, nice-plug and nice-plug-egui. See each
  `PATCHED.md`. Keep the `[patch.crates-io]` entries and re-apply the patches when upgrading
  those crates.
- `xtask/`: `cargo xtask suites`, `new <suite> "<Name>"`, `rename <crate> "<New Name>"`, and
  `bundle-suite <suite|all> --release [--universal]`. It is the workspace's default member:
  `cargo run` with no arguments lists the suites, while bare `cargo build` and `cargo test`
  stay on the tooling. Use `-p <crate>` for one plugin or `--workspace` for all. Bundles land
  sorted in `target/bundled/<Suite>/<Series>/`.
- `tools/manuals/`: `build.py` makes the PDF user guides (see its README).
  `tools/release/manifest.py` writes the release `manifest.json`.
- `Reference Docs/` (git-ignored): the maintainer-supplied reference manuals and behaviour
  specifications. They are inputs to clean-room work, not material to publish.
- `manuals/images/`: brand art and logos, all rights reserved and not covered by the code
  licences.

## Hard rules

- **Never name the original products or makers** this project is modeled on: not in code,
  comments, type or parameter names, presets, UI, READMEs, guides or commit messages. Say
  "the original design" instead. New names to avoid go in the private, git-ignored
  `tools/manuals/banned_names.txt`, never in a tracked file.
- **Never change released identifiers**: plugin NAME, CLAP ID, VST3 class ID, parameter IDs,
  `PluginId` names and persist keys. Choose a readable 16-byte VST3 ID (suite prefix + name)
  before a plugin's first release instead of keeping the generated hash.
- **Original look and DSP only**: no copied vendor artwork or code. Follow
  [CLEAN-ROOM.md](CLEAN-ROOM.md) for sources, names, assets, downloads, fixtures and
  attribution.
- **Keep the audio thread real-time safe**: do not allocate, block, lock or do I/O in
  `process`. The workspace enables nice-plug's `assert_process_allocs`; never ship a change
  that relies on disabling it.
- Every new crate needs `license.workspace = true` and `repository.workspace = true`.
- Don’t commit secrets, `Reference Docs/`, generated PDFs, `release-test/`, private test
  recordings or `tools/manuals/banned_names.txt`.
- **Agents don't push: the maintainer pushes, and the agent supplies the command.** Commit
  only when the maintainer asks, use the branch and remote they name and do not rewrite shared
  history. End agent-authored commit messages with a `Co-Authored-By:` trailer naming the
  agent.
- **Close the DAWs before bundling.** Check `Get-Process reaper, FL64` and ask the maintainer
  to close them if they are running; loaded plugins lock the DLLs.
- **Never move or delete bundles or installed plugins** without explicit permission.

## Starting a new plugin

When asked for a new plugin (usually "build <Name> for <suite> from <manual>"):

1. **Read the reference material** in `Reference Docs/` fully, or the approved behaviour
   specification supplied by the maintainer. Look at an existing plugin in the same suite for
   structure. Apply the clean-room rules from the first line; do not inspect or copy a
   proprietary implementation.
2. **Before writing code, ask once**, with a recommended option first and using the available
   question interface:
   - Which suite and series it belongs to, and its name, if not already specified.
   - How to handle the design's variants: one plugin with switches (the usual preference, for
     example a LIVE / HQ switch or mono / stereo in one) or separate plugins.
   - Anything the reference leaves open that changes the sound or UI: algorithms, ranges,
     defaults, latency versus quality.
   - Which UI to follow when more than one is shown.
3. **Suggest additional features in the same round**: useful extras the original design lacks
   (meters, Mix / Output, oversampling or quality switch, band solo, presets, sidechain, input
   traces), each with its cost in CPU, latency and complexity. Let the maintainer pick; they
   often decline.
4. Build with `cargo xtask new <suite> "<Name>"`, then:
   - Breakers: set `pub const SERIES` and draw the series badge so it sorts into its folder.
   - Use `craft_gui::window::editor_state` plus the `Remembered` window field and
     `remember()` call (the templates have them).
   - `factory.rs` holds `PLUGIN`, `FACTORY` presets (about 12 to 20, real names, no banned
     words) and `NOT_IN_PRESETS` (for example bypass and audition controls).
   - Apply presets through host parameter changes, never `GuiContext::set_state`.
   - Draggable displays draw their own live values (see Contour EQ `UiState.live`), because
     `param.value()` lags a host buffer after the GUI sets it.
   - Debug standalones support `FP_TEST_SIGNAL=1` (synthesized input) and
     `FP_PRESET="<name>"`.
   - Reuse `craft_dsp`, `craft_gui` and the suite kit before writing new helpers.
5. Where the reference is silent and no decision was supplied, make a sensible choice and
   **list those choices** at the end so the maintainer can change them.

## Finishing a plugin

Do all of these unless the maintainer says otherwise:

1. Run `cargo test -p <crate>` and build the affected crate with no warnings. For a quick DSP
   check without a DAW, the standalone's offline mode is described in
   `crates/craft_host/README.md`.
2. Check the GUI in the debug standalone
   (`cargo run -p <crate> --features standalone -- --backend dummy`) and take screenshots.
3. Bundle: `cargo xtask bundle-suite <suite> --release` (DAWs closed first).
4. Add the user guide: `tools/manuals/content/<suite>/<crate>.py` plus screenshots in
   `tools/manuals/screens/`, then run `python tools/manuals/build.py <crate>`. The build must
   succeed and use no banned name.
5. Update `suites/<suite>/README.md` and the suite table in the root `README.md`.
6. Record the user-visible change under `[Unreleased]` in [CHANGELOG.md](CHANGELOG.md).
7. Save what is not obvious from the code (decisions, your own choices, test status and open
   items) to persistent project memory when available; otherwise put it in the handoff. Do not
   commit private notes.
8. Summarize what was built, the choices to review, CPU and latency, and what to test in a DAW.

## New suite

`suites/<suite>/` needs `suite.toml` (including `description`, shown by the installer), a kit
crate, a `template/` and a README. Manual content and logos go under
`manuals/images/<Suite>/`; those logos are the maintainer's brand art. Ask for the name, CLAP
and VST3 prefixes and the look before starting.

## Changelog and documentation

- Keep [CHANGELOG.md](CHANGELOG.md) for users: describe observable additions, changes and fixes,
  not refactors. Add entries under `[Unreleased]` as part of the change that causes them.
- When cutting a release, move the pending entries into a dated version section and refresh
  the comparison links at the bottom of the file. Do not rewrite history in already released
  sections.
- Update [ARCHITECTURE.md](ARCHITECTURE.md) when crate boundaries, dependency direction,
  runtime responsibilities or the build/release flow change. Keep README as the overview, not
  a second full architecture document.
- `AGENTS.md` is the single source of working instructions for coding agents. `CLAUDE.md` is
  only a pointer to it; do not add repository guidance there.
- When you see an adjacent improvement, finish the requested change and list the idea as a
  separate, optional follow-up with its value and cost. Do not fold unrelated work into the
  current patch unless the maintainer asks.

## DAW testing feedback

The maintainer tests in REAPER and FL Studio on Windows (125% display scaling), mostly VST3.
When a problem is reported: reproduce it first using the standalone, test signal or the
scratchpad `gui_host` drive harness, fix the cause rather than the symptom, rebundle, and say
what to retest.

- Controls dead in every plugin at once: check the host's audio device first.
- One plugin family misbehaving after an update: check for duplicate installs in old folders.
- Host crash: check event 1000 in the Windows Application log, then run the debug standalone
  with stderr redirected to read the panic.

## Screenshots

Capture from the debug standalone with `FP_TEST_SIGNAL=1`, one standalone at a time. Make the
window topmost, move the pointer away (no tooltips), and confirm with `WindowFromPoint` that
the window owns its corners and centre before capturing; otherwise refuse. A plain screen copy
once grabbed another app. `PrintWindow` renders at 100%, not 125%.

## Releases

Only when plugins change. Before tagging:

1. Move the pending changelog entries into a dated version section in `CHANGELOG.md`.
2. Bump `[workspace.package] version` in `Cargo.toml` to the same version without the `v`.
3. Commit when the maintainer has asked for it, and supply the push command.
4. Run the **Release** workflow with the matching `vX.Y.Z`.

The workflow builds Windows, macOS (universal, ad-hoc signed) and Linux (x86_64, glibc 2.35+)
plus the guides, and attaches per-suite zips and `manifest.json` to a draft release. Check the
draft before publishing. `rust-toolchain.toml` pins Rust.

## Environment

- The maintainer works on Windows 11 with PowerShell 5.1 and Git Bash. Write files as UTF-8
  without BOM; use text-aware edit tools rather than PowerShell `Get-Content`/`Set-Content`
  round trips, which can corrupt UTF-8.
- In the maintainer's environment, Python is `C:\Python314\python.exe -E`.
- Documents may be relocated: use `dirs::document_dir()` (or
  `[Environment]::GetFolderPath('MyDocuments')`), never `%USERPROFILE%\Documents`.

## Working with the maintainer

Keep answers short and plain. Give a recommendation rather than a survey of options. Ask only
when the choice is really theirs; otherwise decide, state what you decided and list anything
that should be reviewed.
