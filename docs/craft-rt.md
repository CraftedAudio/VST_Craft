# Proposal: `craft_rt` — a shared real-time handoff contract

## Status

On this branch, `craft_rt` now provides the latest-value mailbox and move-only resource handoff
described below. G-DrumTrigger and S-Stack are the first migrated plugins. G-DrumTrigger's
render callback receives settings, instruments, pre-hit samples and audition samples from
these queues and no longer reaches the editor- or loader-owned locks. S-Stack receives its
rendered take through the same resource handoff and returns the old render for the engine to
drop. DragTime, PowerDown and B-LUFS also publish their meter/scope snapshots through the
latest-value mailbox instead of writing them under a render-thread lock. The shared
`craft_mod` modulation engine now receives its compiled patch through the same mailbox, which
covers both Kiln and Refrain. The remaining migrations are still planned.

## Summary

Several plugins hand editor-owned state and large resources to the audio thread through locks,
shared `Arc`s and `try_lock` retries. Each implementation is slightly different. Some are
careful about where memory is freed; others use `mem::forget` when a return queue fills.

I reviewed all 58 `Plugin::process` implementations and followed their engine helpers. At least
14 plugins reach a `Mutex`/`RwLock` or a lock attempt from the render path. Not all are equally
serious: some only publish meters, while others hand sample libraries and compiled DSP state to
audio.

This proposal describes a small shared in-repo crate, working name **`craft_rt`**, that defines
the missing contract. It is not a new queue library and adds no third-party dependency. It
would provide a small set of safe-Rust mechanisms over existing primitives such as `rtrb`.

## What a professional shared system needs

It needs two distinct mechanisms, not one general-purpose queue:

1. **Latest-value control state.** UI writes freely; audio receives a bounded, preallocated
   snapshot. Intermediate snapshots may be skipped, the final one must arrive, and audio never
   waits for the writer.
2. **Move-only resources.** Patches, sample instruments, impulse responses and buffers travel
   into audio through one queue and return through another. Only the control/worker thread may
   drop the last owner. A full return queue means “do not accept the replacement yet”, not
   `mem::forget`.

The audio-facing types should make cloning an owned resource impossible. The crate’s contract
should explicitly forbid audio-side locks, allocation, deallocation, I/O and blocking.

Control-side mutexes remain fine. The rule is about what the render callback can reach, not
about removing locking from editors or workers.

## Why a shared contract

There are already good local examples. B-Reverb documents its IR worker and returns old
responses through a “garbage” queue. SoundSculptor has a `Handoff` that leaves the replaced
compiled patch for the publisher to drop. Those are the right ideas, but they are implemented
separately and both still contain a mutex retry; B-Reverb also has a leak fallback when the
return queue fills.

Without enforced ownership, safety depends on comments and convention:

- An audio callback can still find a `Mutex`, `RwLock` or `try_lock`.
- Replacing a resource can leave the old one to be dropped by whichever strong reference
  disappears last.
- A full return queue can result in an allocation-free leak instead of safe backpressure.
- Every new feature has to rediscover the rules.

`try_lock` is non-blocking and is not automatically a bug. These are correctness and real-time
predictability risks, not claims that there is a current crash or a data race. Rust already
prevents memory-unsafe races. The missing piece is one ownership design that all plugins can
rely on.

## Proposed scope

`craft_rt` should be small and focused:

- A bounded **latest-value mailbox** for fixed-size or preallocated control state. Publishing
  and taking a snapshot do no allocation. The newest value wins and remains available until
  consumed.
- A bounded **move-only handoff** with an inbound and a return path. The receiving side can
  consume or replace a resource but cannot clone the audio-facing owner. Retired resources are
  always returned for disposal outside audio.
- Producer-side policies for a full queue: retry later, coalesce on the producer side, or wait.
  The audio consumer never waits.
- Tests for allocation, queue-full progress, final-value delivery and the thread on which
  resources are dropped.

Names and exact signatures are open for review. The behaviours above are the part that should
be fixed before plugin code starts depending on them.

## Detected plugins and intended migration

The first migration will be G-DrumTrigger, followed by S-Stack. They exercise both mechanisms
and are the most complete ownership cases.

| Plugin | What reaches the audio path today | Intended use of `craft_rt` |
|---|---|---|
| **G-DrumTrigger** | Settings and member list through `try_read`; instruments, pre-hit samples and audition through `try_lock`; cloned `Arc`s; return-queue `mem::forget` | Deliver settings and resolved bleed membership as latest-value control state. Use move-only handoff for instruments, pre-hit samples and audition. Return replaced resources for loader disposal; remove the leak fallback and audio-side clones. |
| **S-Stack** | Rendered stack capture behind a mutex, cloned into the engine; leaked old render if its return queue is full | Move rendered captures through the resource handoff and return old captures. Remove the render-path lock, clone and leak fallback. |
| **SoundSculptor** | Compiled patches, trace data and time/echo/noise/reverb buffers through several `try_lock` sites in `audiocrew_dsp` | Pass compiled patches and large buffers as move-only resources with proper return. Publish display data through the telemetry path below. |
| **B-Reverb** | IR requests use a mutex retry; ready responses arrive by queue; old responses return by queue with a leak fallback | Keep the existing worker structure. Replace the request lock with latest-value state and make the return path lossless. |
| **Exosphere** | Match curves, match snapshots, meters and display curves exchanged through several `try_lock`s | Deliver control curves and snapshots as latest-value state. Send meter and display curves outward as telemetry rather than locking shared output buffers. |
| **Kiln and Refrain** | Both use `craft_mod`'s compiled modulation patch, synchronized through a lock | Change the shared `craft_mod` handoff to the resource contract. Replaced patches are dropped on the editor side. Fixing the shared path covers both plugins. |
| **B-Harmony** | User-drawn pitch curves read with `try_read` during render | Publish drawn curves as a latest-value snapshot. |
| **Contour EQ** | Analyzer settings read with `try_read` each block | Latest-value control snapshot. |
| **Terrace** | Analyzer settings read with `try_read` while the editor is open | Same latest-value snapshot; the editor-open condition can remain. |
| **VocalPitch Pro** | MIDI-learn result written from the render block with `try_write` | Send the small learn result through an atomic or bounded telemetry queue. |
| **DragTime** | Levels copied to the editor through `try_lock` | Lock-free meter publication. |
| **PowerDown** | Scope data copied to the editor through `try_lock` | Lock-free telemetry queue or atomics. |
| **B-LUFS** | Readings copied to the editor through `try_lock` | Lock-free telemetry publication; the existing CSV writer already runs on the background executor and stays there. |

This is static-review evidence, not a defect count. The proposed migration order is:

1. Add `craft_rt` and its tests.
2. Migrate G-DrumTrigger.
3. Migrate S-Stack.
4. Migrate the heavier resource paths: SoundSculptor, B-Reverb, Exosphere and the `craft_mod`
   path used by Kiln and Refrain.
5. Migrate the small control snapshots and telemetry publishers.

Each plugin can migrate in its own PR after the contract lands. No DSP algorithm, parameter ID,
preset format, audio layout or UI needs to change.

## Acceptance criteria

- The audio path performs no lock acquisition and no resource clone or final drop.
- A full return queue keeps both sides progressing later without allocation, dropping an owned
  resource in audio or leaking it.
- Latest-value updates always deliver the final state, even when intermediate updates are
  skipped.
- Tests cover allocation, queue-full behaviour and the thread that drops retired resources.
- Migrated plugins keep their existing audio output and state behaviour; G-DrumTrigger and
  S-Stack need render regression tests before the switch.
- No new third-party dependency. No `unsafe` needed in the new crate’s API.

## Not in this proposal

This does not redesign editors, consolidate every shared UI service, remove locks from
control-side code or replace nice-plug’s process API. It also does not claim every `try_lock`
above is currently causing a failure. It replaces ad-hoc rules with one explicit contract
before more plugins depend on them.
