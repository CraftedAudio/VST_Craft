# VST Craft: working notes for Claude

A Rust monorepo of audio plugins (VST3 + CLAP) in several suites, built with **nice-plug**
(not nih-plug) and egui. Read this first in every session; the per-suite READMEs and memory
hold the details.

## Layout

- `crates/`: shared code. `craft_dsp` (filters, envelopes, pitch, PSOLA, convolution, tempo),
  `craft_gui` (theme, presets browser, undo history, window sizing, spectrum), `craft_mod`
  (modulation), `craft_tune` (tuning, choir, doubler).
- `suites/<suite>/`: `suite.toml` (name, kit, CLAP/VST3 prefixes, description),
  `crates/<suite>_kit` (+ `<suite>_dsp`), `template/`, `plugins/<crate>/`, `README.md`.
- `vendor/`: patched baseview, egui-baseview, nice-plug and nice-plug-egui (see each `PATCHED.md`).
  Keep the `[patch.crates-io]` entries; re-apply the patches if those crates are upgraded.
- `xtask/`: `cargo xtask suites`, `new <suite> "<Name>"`, `rename <crate> "<New Name>"`,
  `bundle-suite <suite|all> --release [--universal]`. Bundles land sorted in
  `target/bundled/<Suite>/<Series>/`.
- `tools/manuals/`: `build.py` makes the PDF user guides (see its README).
  `tools/release/manifest.py` writes the release `manifest.json`.
- `Reference Docs/` (git-ignored): the reference manuals each plugin is modeled on. They are
  the spec.
- `Manuals/Images/`: brand art and logos (all rights reserved, not covered by the code licenses).

## Hard rules

- **Never name the original products or makers** this project is modeled on: not in code,
  comments, type or parameter names, presets, UI, READMEs, guides or commit messages. Say
  "the original design" instead. New names to avoid go in the private, git-ignored
  `tools/manuals/banned_names.txt`, never in a tracked file.
- **Never change released identifiers**: plugin NAME, CLAP ID, VST3 class ID, parameter IDs,
  `PluginId` names, persist keys. Choose a readable 16-byte VST3 ID (suite prefix + name)
  before a plugin's first release instead of keeping the generated hash.
- **Original look and DSP only**: no copied vendor artwork or code. The full rules are in
  `CLEAN-ROOM.md` (sources, names, assets, downloads, fixtures, attribution).
- **Close the DAWs before bundling**: check `Get-Process reaper, FL64` and ask me to close them
  if they're running (loaded plugins lock the DLLs).
- **Never move or delete bundles or installed plugins** without asking.
- **Commit and push only when I ask.** My shell pushes; yours can't authenticate. Give me the
  command. End commit messages with the Co-Authored-By line.
- Every new crate needs `license.workspace = true` and `repository.workspace = true`.
- Don't commit secrets, `Reference Docs/`, generated PDFs or `release-test/`.

## Starting a new plugin

When I ask for a new plugin (usually "build <Name> for <suite> from <manual>"):

1. **Read the reference manual** in `Reference Docs/` fully (pypdf in a scratch venv; poppler
   isn't installed). Look at an existing plugin in the same suite for structure.
2. **Before writing code, ask me** (one round, with AskUserQuestion, recommended option first):
   - Which suite and series it belongs to, and its name, if I haven't said.
   - How to handle the spec's variants: one plugin with switches (my usual preference, e.g.
     a LIVE / HQ switch or mono / stereo in one) or separate plugins.
   - Anything the manual leaves open that changes the sound or the UI (algorithms,
     ranges, defaults, latency vs. quality).
   - Which UI to follow when the manual shows more than one.
3. **Suggest additional features** in the same round: useful extras the original lacks
   (meters, Mix / Output, oversampling or quality switch, band solo, presets, sidechain,
   input traces), each with its cost (CPU, latency, complexity). Let me pick; I often decline.
4. Build it with `cargo xtask new <suite> "<Name>"`, then:
   - Breakers: set `pub const SERIES` and draw the series badge so it sorts into its folder.
   - Use `craft_gui::window::editor_state` plus the `Remembered` window field and
     `remember()` call (the templates have them).
   - `factory.rs` holds `PLUGIN`, `FACTORY` presets (about 12 to 20, real names, no banned
     words) and `NOT_IN_PRESETS` (bypass, audition).
   - Presets are applied through host parameter changes, never `GuiContext::set_state`.
   - Draggable displays draw their own live values (see Contour EQ `UiState.live`), because
     `param.value()` lags a host buffer after the GUI sets it.
   - Debug standalones support `FP_TEST_SIGNAL=1` (synthesized input) and `FP_PRESET="<name>"`.
   - Reuse `craft_dsp` / `craft_gui` / the suite kit before writing new helpers.
5. Where the spec is silent and I didn't answer, make a sensible choice and **list those
   choices** at the end so I can change them.

## Finishing a plugin (do all of these unless I say otherwise)

1. `cargo test -p <crate>` and a clean `cargo build` with no warnings.
2. Check the GUI in the debug standalone (`cargo run -p <crate> --features standalone --
   --backend dummy`) and take screenshots (rules below).
3. Bundle: `cargo xtask bundle-suite <suite> --release` (DAWs closed first).
4. User guide: `tools/manuals/content/<suite>/<crate>.py` + screenshots in
   `tools/manuals/screens/`, then `python tools/manuals/build.py <crate>`. The build must pass
   the name check.
5. Update `suites/<suite>/README.md` and the suite table in the root `README.md`.
6. Save what isn't obvious from the code to memory: my decisions, your own choices, test
   status, open items.
7. Summarize: what was built, the choices to review, CPU / latency, and what to test in a DAW.

## New suite

`suites/<suite>/` with `suite.toml` (including `description`, shown by the installer), a kit
crate, a `template/` and a README; manual content and logos under `Manuals/Images/<Suite>/`
(my brand art). Ask me for the name, CLAP and VST3 prefixes and look before starting.

## DAW testing feedback

I test in REAPER and FL Studio on Windows (125 % display scaling), mostly VST3. When I report a
problem: reproduce it first (standalone, test signal, the scratchpad `gui_host` drive harness),
fix the cause rather than the symptom, rebundle, and tell me what to retest.
- Controls dead in every plugin at once: check the host's audio device first.
- One plugin family misbehaving after an update: check for duplicate installs in old folders.
- Host crash: check event 1000 in the Windows Application log, then run the debug standalone
  with stderr redirected to read the panic.

## Screenshots

Debug standalone, `FP_TEST_SIGNAL=1`, one standalone at a time. Make the window topmost, move
the pointer away (no tooltips), and confirm with `WindowFromPoint` that the window owns its
corners and center before capturing; otherwise refuse (a plain screen copy once grabbed another
app). `PrintWindow` renders at 100 %, not 125 %.

## Releases

Only when plugins change. Bump `[workspace.package] version` in `Cargo.toml`, commit, push,
then run the **Release** workflow with the matching `vX.Y.Z`. It builds Windows + macOS
(universal, ad-hoc signed) + Linux (x86_64) + guides and attaches per-suite zips and `manifest.json` to a draft
release. `rust-toolchain.toml` pins Rust.

## Environment

- Windows 11; PowerShell 5.1 and Git Bash. Use the Edit tool for file changes: PowerShell's
  `Get-Content -Raw` + `Set-Content` garbles UTF-8, and write files as UTF-8 without BOM.
- Python: `C:\Python314\python.exe -E`.
- Documents may be relocated: use `dirs::document_dir()` (or
  `[Environment]::GetFolderPath('MyDocuments')`), never `%USERPROFILE%\Documents`.

## How I like answers

Short and plain. Give a recommendation rather than a survey of options. Ask only when the
choice is really mine; otherwise decide, and say what you decided.
