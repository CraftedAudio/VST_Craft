//! Bounded handoffs for editor, worker and audio threads.
//!
//! Two mechanisms cover the patterns used by the plugins:
//!
//! - [`LatestSender`]: the newest copyable control value wins. The audio consumer never
//!   waits for the writer. A producer-side pending slot keeps the newest value when the
//!   bounded inbox is full; a control thread must call [`LatestSender::flush`] again.
//! - [`handoff`]: move-only resources go to the audio thread and come back for disposal.
//!   [`HandoffReceiver::install_latest`] only accepts a resource when the replaced one can
//!   be returned, so a full return queue is backpressure, never a leak or an audio-side
//!   drop.
//!
//! The audio-facing types ([`LatestReceiver`], [`HandoffReceiver`]) expose no lock,
//! allocation or blocking operation. Producers may use control-side locks around their
//! sender; audio code never sees them.

#![forbid(unsafe_code)]

mod handoff;
mod latest;

pub use handoff::{handoff, HandoffReceiver, HandoffSender, Owned};
pub use latest::{latest, LatestReceiver, LatestSender};
