# Patched baseview 0.4.1

This is baseview 0.4.1 from crates.io with four fixes, wired in through `[patch.crates-io]` in the
workspace `Cargo.toml`.

## Timer leak on Windows

`src/wrappers/win32/window/handle.rs`, `create_timer()`:

Upstream calls `SetTimer(NULL, 0, elapse, NULL)` to get a free timer ID and then creates the real
window timer with that ID. The first call also creates a periodic thread timer that is never
killed. The redraw timer is stopped and recreated on nearly every frame, so an open plugin window
leaked about 60 timers per second. After roughly three minutes the host process hit the Windows
quota of 10,000 USER objects. From then on `SetTimer` failed for every window in the process: the
plugin UI froze, other plugin UIs (e.g. REAPER's ReaEQ) stopped updating, and audio kept running.
Only restarting the host recovered.

The patch takes IDs from a process-wide counter instead, since window timer IDs only need to be
unique per window.

## Window cut off under display scaling (FL Studio)

`src/platform/win/window.rs`, `wnd_proc_inner()`, `WM_SHOWWINDOW` and `WM_PAINT`:

Hosts ask for the editor size before the window exists, when the display scale isn't known yet,
so they get the 100 % size. Once created, the window measures the real scale (e.g. 125 %), grows
to match and asks the host to resize its frame. Upstream sends that request from
`WM_SHOWWINDOW`, which arrives while the host is still inside VST3 `IPlugView::attached()`;
nice-plug's VST3 wrapper ignores resize requests until `attached()` returns. Hosts that ask for
the size again afterwards (REAPER) were fine. Hosts that don't (FL Studio) kept the smaller frame
and cut off the right and bottom of the UI until the window was resized by hand.

The patch sends the request on the first `WM_PAINT` instead, which only comes from the message
loop after `attached()` has returned.

## Windows reopening 25 % larger (REAPER, VST3)

`src/platform/win/window_state.rs`, `WindowSharedState::init()`, and `src/platform/win/window.rs`,
`after_create()`:

In per-monitor-DPI-aware hosts baseview uses the host's suggested scale factor. Upstream creates
the window at the display scale (for example 760 logical = 950 physical at 125 %) but leaves the
suggested scale unset, so `scale_factor()` reports 1.0. When the host then calls VST3
`setContentScaleFactor(1.25)`, `suggest_scale_factor()` converts 950 physical at "1.0" to 950
logical and resizes the window to 1188 physical. Every reopened window came up 25 % larger. In
plugins that remember their size, it grew again on each open.

The patch records the scale the window was created at (or rescaled to in `after_create`) as the
starting suggested scale, so a matching suggestion from the host changes nothing.

## Keys a plugin doesn't use reach the host (Windows)

`src/platform/win/window.rs`, `wnd_proc_inner()`, the keyboard messages; `window_state.rs`,
`pending_key_down`:

baseview's keyboard hook takes every key message addressed to the plugin window, and upstream
then dropped the handler's `EventStatus`, so a key the plugin ignored never reached the host: once
the plugin window had been clicked, the spacebar no longer started or stopped playback. The patch
posts ignored keys through the host's own message loop so its shortcuts apply, and hands keyboard
focus back with them, as clicking the plugin window's title bar would.

Focus and the key go to the host window that had focus before the plugin window took it
(`host_focus`, from WM_SETFOCUS; see `host_key_target()`), falling back to the top-level window.
The direct parent isn't enough: FL Studio drops Space while focus is on the panel around the plugin
(TVST3Panel), even after the plugin's VST3 `onKeyDown` says it didn't handle it, and plays only
with focus on the plugin form further up (TPluginForm). REAPER accepted the direct parent.

Keys that make a character arrive as a key-down
held back until the character message; that key-down is what gets passed on (the host's message
loop makes the character from it again). Which keys are ignored is up to egui-baseview's key
capture (see vendor/egui-baseview/PATCHED.md): only keys a plugin opts out of.

## Win32 paint, focus, hook lock, WGL leak, and DPI/timer stability (Windows)

- `src/platform/win/window.rs`, `WM_PAINT` and `BV_REQUEST_REDRAW`, plus `src/wrappers/win32/window/handle.rs`:
  uses `BeginPaint`/`EndPaint` so the update region validates cleanly (preventing perpetual
  `WM_PAINT` ↔ `BV_REQUEST_REDRAW` spinning on the host UI thread) and respects `wparam` delays > 16 ms.
- `src/wrappers/win32/window/handle.rs`, `set_focus()`: clears `SetLastError(0)` before `SetFocus`.
- `src/wrappers/win32/window.rs`, `with_dummy_window()`: destroys the temporary dummy `HWND` after
  probing WGL extensions so repeated editor opens do not leak `HWND`/`HDC`/window-class atoms.
- `src/platform/win/window.rs`, `WM_DPICHANGED` and `WM_GETMINMAXINFO`: replaced `.unwrap()` calls
  inside `wnd_proc` with fallible handling so errors cannot abort the host process.
- `src/platform/win/hook.rs`: drops the `HOOK_STATE` read lock before calling `wnd_proc::<BaseviewWindow>`
  and avoids storing null hooks or panicking on lock poisoning.
- `src/platform/win/window_state.rs`: checks `hwnd.is_window()` in `WindowSharedState::drop` before
  calling `KillTimer` on already-destroyed windows.

Remove this directory and the `[patch.crates-io]` entry once a fixed baseview is released.
