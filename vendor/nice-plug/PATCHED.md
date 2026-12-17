# Patched nice-plug 0.4.2

This is nice-plug 0.4.2 from crates.io with fixes for CLAP/VST3 auxiliary bus bounds, audio buffer pointer/slice safety, and CLAP wrapper hardening, wired in through `[patch.crates-io]` in the workspace `Cargo.toml`.

## Auxiliary input/output bounds checks (`clap/wrapper.rs`, `vst3/wrapper.rs`)

- Fixed `aux_input_idx >= process.audio_inputs_count as usize` and `aux_output_idx >= process.audio_outputs_count as usize` in the CLAP `process()` buffer setup (upstream used `>`, reading one `clap_audio_buffer` past the end whenever a host omitted an optional auxiliary/sidechain bus).
- Fixed `aux_input_idx >= data.numInputs as usize` (upstream checked `> data.numOutputs as usize`) and `aux_output_idx >= data.numOutputs as usize` in VST3 `process()`.

## Audio buffer pointer and slice safety (`util/buffer_management.rs`)

- Clamped main and auxiliary channel counts against `output_slices.len()` / `input_storage.len()` and checked individual channel pointers for null before forming slices instead of dereferencing null pointers (some hosts pass non-null `data32` arrays containing `NULL` channel pointers when an optional sidechain bus is unrouted, which triggered an access violation while holding `buffer_manager.try_borrow_mut()`, leaking the borrow and stalling subsequent `process()` / `activate()` calls).
- Used `std::slice::from_raw_parts` (instead of `from_raw_parts_mut`) when reading main/auxiliary input pointers so immutable host input buffers cannot alias mutable slices.
- Resized `aux_input_storage` channels to `num_samples` and zero-filled them when auxiliary input buses or channels are omitted or null, removing the debug assertion on omitted optional auxiliary buses.

## CLAP parameter, GUI, track-info, and state hardening (`clap/wrapper.rs`, `state.rs`)

- Changed `ext_params_get_info` bounds check from `>` to `>=`, and returned `false` early from `ext_params_value_to_text` when `size == 0`.
- Made `ClapHostCallbacks.host_gui` optional in `ext_gui_create` so hosts omitting `clap.gui` do not panic, returned `false` without leaking the `Arc` if `editor` is `None`, and added null checks for `width`/`height` in `ext_gui_adjust_size`.
- Guarded `host_track_info.get` against `None` in `update_track_info_from_host`.
- Bounded `read_buffer.spare_capacity_mut()[..length as usize]` in `ext_state_load` and deferred `Task::StateChanged` via `schedule_gui_deferred()` / `request_callback()` so `ext_state::load` does not call `host_params->rescan()` re-entrantly.
- Silenced release unused-variable warnings on `param_ptr` and `param_value` in `wrapper/state.rs`.

## Shared background worker & Windows event loop class safety (`event_loop/background_thread.rs`, `event_loop/windows.rs`)

- Kept `worker_thread` alive (`continue` instead of `return`) when an already-dropped plugin instance's `Weak<Executor>` fails to upgrade, and made `WorkerThread::drop` non-panicking if the channel closed.
- Added an atomic sequence suffix to `WindowsEventLoop::new_and_spawn` window class names so simultaneous opens on the same `QueryPerformanceCounter` tick cannot collide on `RegisterClassExA`.

Remove this directory and the `[patch.crates-io]` entry once a fixed nice-plug is released.
