# Patched nice-plug-egui 0.6.0

This is nice-plug-egui 0.6.0 from crates.io with three additions, wired in through
`[patch.crates-io]` in the workspace `Cargo.toml`.

## The scaled size before the first window opens

`src/lib.rs`, `EguiEditorState::system_scale_factor()` and `guess_scale_factor()`;
`Cargo.toml`, a `windows-sys` dependency:

Hosts ask for the editor size before a window exists. Upstream doesn't know the display scale
then and reports the 100 % size. FL Studio kept its frame at that size even after the window
asked to grow (see vendor/baseview/PATCHED.md), so under 125 % Windows scaling the UI was laid out
in 80 % of the space it needed. Panels that scale to fit (Breakers) looked fine; fixed layouts
(FantasticPlugins, Exosphere) were cut off on the right and bottom until resized by hand.

Until a window has reported its scale, the patch guesses it on Windows: 1.0 if the host's calling
thread isn't DPI aware, otherwise the DPI of the foreground window (the host, normally), falling
back to the system DPI. Other platforms keep upstream's 1.0.

## Reopening at the opening size

`src/lib.rs`, `EguiEditorState::reset_on_open()`; `src/editor.rs`, `spawn()` and
`EguiEditorHandle::drop()`:

Upstream keeps the last window size in memory and reopens at it. On Windows with display scaling
(for example 125 %), the stored size could pick up the scale factor, so plugin windows in REAPER
sometimes reopened larger each time. A state made with `reset_on_open()` puts its size and zoom
back to the opening values when the window closes (hosts ask for the size before opening the
next window) and again when it opens. States made with `from_size()` behave as upstream.

The suites build their states with `craft_gui::window::editor_state()`, which also caps the
opening size.

## Remembered window sizes

`src/lib.rs`, `WindowMemory`, `EguiEditorState::remember_with()`, `opening()`, `remember()`,
`forget_window()`, `screen_logical()`, `default_window_size()` and `reset_window_size()`;
`src/editor.rs`, `UserAppWrapper` (`build`, `ui`, `resized`), `spawn()`, `size()` and
`EguiEditorHandle::drop()`; `src/resizable_window.rs`, `corner()`:

A `reset_on_open()` state given a `WindowMemory` opens at the size the memory recalls instead of
the default. Only sizes the user chooses are stored: the resize corner remembers the window's
settled size a few frames after a drag (`remember_window_size_when_settled()`), and a reset
remembers the default (`reset_window_size()`, `remember_window_size()`). Resizes made by the host
are never stored. A first version stored every resize, and in REAPER windows then grew by the
display scale on every open (reproduced with a test host that enlarges its frame by 1.25 and
calls `set_size`). When an instance with no size of its own closes, it keeps the size it opened
at. Sizes are logical pixels, kept within the work area of the host's screen. Before a window opens, `size()` reports the
recalled size, since a project's saved size can arrive after the last window closed.
`craft_gui::window::remember()` supplies the memory: the instance's size saved in the project,
else the plugin's last chosen size.

The default size is put in the egui context (`default_window_size()`), and double-clicking the
resize corner of a `ResizableWindow` (or of `resizable_window::corner()`, for editors the host
resizes by its frame) returns the window to it.

Remove this directory and the `[patch.crates-io]` entry if upstream gains an equivalent, and
switch `craft_gui::window` to it.
