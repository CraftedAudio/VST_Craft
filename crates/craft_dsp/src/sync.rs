//! Locks the audio thread may `try_lock`.
//!
//! On macOS the standard library's `Mutex` and `Condvar` allocate the first time they are used,
//! even by `try_lock` or `notify_one`. If that first use is on the audio thread, the audio thread
//! allocates. These constructors do the first use up front, so it happens wherever the plugin is
//! built. On Windows and Linux they cost next to nothing. `RwLock` doesn't allocate anywhere.

use std::sync::{Condvar, Mutex};

/// A mutex the audio thread can `try_lock` without allocating.
pub fn ready_mutex<T>(value: T) -> Mutex<T> {
    let m = Mutex::new(value);
    drop(m.lock());
    m
}

/// A condition variable the audio thread can notify without allocating.
pub fn ready_condvar() -> Condvar {
    let c = Condvar::new();
    c.notify_one();
    c
}
