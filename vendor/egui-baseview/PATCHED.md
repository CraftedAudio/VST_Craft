# Patched egui-baseview 0.9.0

This is egui-baseview 0.9.0 from crates.io with four changes, wired in through
`[patch.crates-io]` in the workspace `Cargo.toml`.

## Modal dialogs no longer abort the host

`src/window.rs`, `in_frame()` and its checks at the top of `poll`, `draw`, `resized` and
`on_event`:

A plugin that opens a modal dialog from its UI (`rfd::FileDialog`, `MessageDialog`) blocks
inside `run_ui` while the dialog runs its own message loop. That loop still delivers paint,
timer, resize and mouse messages to the plugin window, and upstream handled them by borrowing
the window's `RefCell`s again: "RefCell already borrowed" panicked inside the window procedure,
which cannot unwind, so the host was aborted with no message (exception 0xc0000409, seen in
REAPER on 2026-11-05 from G-DrumTrigger's Load WAV dialog). The patch skips those nested calls
while a frame is being built; the window catches up on the next frame after the dialog closes.
Every plugin with a file or message dialog depends on this.

That also skips the resize message caused by the app's own `ViewportCommand::InnerSize` (the
plugin's resize corner), which arrives during the frame. So `draw()` calls `App::resized()`
itself after resizing the window; without it the plugin never learned its new size, and couldn't
remember it.

## Files dropped from the system

`src/window.rs`, `on_event()`; `src/lib.rs`, `accept_file_drops_id()` and `NativeDroppedFile`:

baseview reports files dragged over and dropped on a window (`MouseEvent::DragEntered`,
`DragMoved`, `DragLeft`, `DragDropped`), but upstream egui-baseview ignored those events, so a
plugin window could never take a file from Explorer. The patch passes them to egui as
`RawInput::hovered_files` and `dropped_files` (with the pointer moved to the drop position).

A window only accepts the drop (the cursor shows "copy") while its app sets
`egui_baseview::accept_file_drops_id()` to `true` in the context's temporary data;
every other window keeps upstream's behaviour of refusing drops. G-DrumTrigger uses it to load
WAV files into its slots.

## Only keys the app opts out of go to the host

`src/window.rs`, end of `on_event()`:

Upstream reported every key as ignored whenever no text field had focus. That had no effect on
Windows, where baseview kept every key anyway, but vendor/baseview now passes ignored keys to the
host (see its PATCHED.md), so a plugin's own shortcuts (Ctrl+Z, Delete) would have reached the
host too. The patch reports a key as ignored only when the app's `Frame::set_key_capture` leaves
it out and no text field is being typed in; every other key is captured.

That check uses `Context::text_edit_focused()`, not `egui_wants_keyboard_input()`. The latter is
true whenever any widget has focus, and clicking a knob or button gives it focus, so Space stopped
reaching the host after the first click. A passed-through key is returned before it is fed to egui
at all, because egui would otherwise also treat Space as a click on the focused button.

`Frame::new()`: the default key capture leaves out the spacebar (upstream captured everything),
so in every plugin the host's play/stop works while the plugin window has focus. No plugin uses
the spacebar itself (checked 2026-11-19); one that needs it calls
`frame.set_key_capture(KeyCapture::CaptureAll)` in its `ui()`.

## Safe focus and OpenGL context handling inside `wnd_proc` and `Drop`

`src/window.rs`, `on_event()` and `resized()`, and `src/renderer/opengl/renderer.rs`:

- Removed `.unwrap()` on `self.window.focus()` (which aborted hosts with `0xC0000409` whenever the
  host window refused focus during `WM_LBUTTONDOWN`) and on viewport map lookups.
- Removed `.expect()` / `.unwrap()` on `gl_context()`, `make_current()`, `swap_buffers()`, and
  `make_not_current()` inside `Renderer::render()`.
- Stored `WindowContext` on `Renderer` so `Renderer::drop()` calls `make_current()` before
  `self.painter.destroy()` and `make_not_current()` afterwards, instead of deleting GL object IDs
  into another open plugin's active OpenGL context or leaking them with no context current.

Remove this directory and the `[patch.crates-io]` entry if upstream gains an equivalent.
