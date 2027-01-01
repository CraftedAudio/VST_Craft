//! Moving owned resources into and back out of the audio thread.

use rtrb::{Consumer, Producer, PushError};

/// A resource owned by whichever side currently holds it.
///
/// `Owned` deliberately implements neither `Clone` nor `Deref`. Passing it through a
/// handoff therefore moves the ownership token; audio code accesses the value with
/// `as_ref`/`as_mut`. The control/worker side reclaims retired values and drops them.
#[derive(Debug)]
pub struct Owned<T>(T);

impl<T> Owned<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    pub fn as_ref(&self) -> &T {
        &self.0
    }

    pub fn as_mut(&mut self) -> &mut T {
        &mut self.0
    }

    /// Take the value back, on a non-audio thread.
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// Create a pair of bounded queues: resources toward audio and retired ones back.
///
/// Neither direction allocates after construction. Use a one-slot inbound queue when the
/// producer should coalesce replacements (the sender keeps only the newest pending value).
pub fn handoff<T>(inbound: usize, returned: usize) -> (HandoffSender<T>, HandoffReceiver<T>) {
    assert!(
        inbound > 0,
        "a resource handoff needs room for at least one incoming resource"
    );
    assert!(
        returned > 0,
        "a resource handoff needs room for at least one returned resource"
    );
    let (to_audio, audio_inbox) = rtrb::RingBuffer::new(inbound);
    let (audio_returns, from_audio) = rtrb::RingBuffer::new(returned);
    (
        HandoffSender {
            incoming: to_audio,
            returned: from_audio,
            pending: None,
        },
        HandoffReceiver {
            incoming: audio_inbox,
            returned: audio_returns,
            stalled: None,
        },
    )
}

/// Control/worker-thread side of a resource handoff.
pub struct HandoffSender<T> {
    incoming: Producer<T>,
    returned: Consumer<T>,
    pending: Option<T>,
}

impl<T> HandoffSender<T> {
    /// Offer a resource. If the inbox is full, it replaces the pending value and is sent
    /// by a later call to `flush`. Dropping the replaced pending value happens here, never
    /// on the audio thread.
    pub fn publish(&mut self, value: T) {
        self.pending = Some(value);
        self.flush();
    }

    /// Try to send the newest pending resource. Call from a control/worker loop when
    /// `has_pending` is true. This never blocks.
    pub fn flush(&mut self) {
        if let Some(value) = self.pending.take() {
            match self.incoming.push(value) {
                Ok(()) => {}
                Err(PushError::Full(value)) => self.pending = Some(value),
            }
        }
    }

    /// Whether a resource is waiting for room in the inbound queue.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Reclaim one resource the audio side has finished with. Drop it on this thread.
    pub fn recv_returned(&mut self) -> Option<T> {
        self.returned.pop().ok()
    }

    /// Reclaim every currently returned resource.
    pub fn drain_returned(&mut self) {
        while self.recv_returned().is_some() {}
    }
}

/// Audio-thread side of a resource handoff.
pub struct HandoffReceiver<T> {
    incoming: Consumer<T>,
    returned: Producer<T>,
    /// Defensive overflow if the return queue ever refuses a value after the space check.
    /// With one audio-side producer that should not happen, but retaining it avoids a panic,
    /// leak or audio-side drop even under a bug.
    stalled: Option<T>,
}

impl<T> HandoffReceiver<T> {
    /// Install the newest available incoming resources into `current`, returning every
    /// replaced value to the control thread.
    ///
    /// A replacement is only accepted when the replaced resource can be queued for return.
    /// If the return queue is full, the new resource stays in the inbound queue for a later
    /// call. Returns whether `current` changed.
    pub fn install_latest(&mut self, current: &mut Option<T>) -> bool {
        let mut changed = false;
        loop {
            if !self.return_stalled() {
                break;
            }
            if current.is_some() && self.returned.slots() == 0 {
                break;
            }
            let Ok(new) = self.incoming.pop() else { break };
            let old = current.replace(new);
            if let Some(old) = old {
                if let Err(PushError::Full(old)) = self.returned.push(old) {
                    // The check above says this cannot happen with our single producer.
                    // Keep it instead of panicking or freeing it on the audio thread.
                    self.stalled = Some(old);
                    changed = true;
                    break;
                }
            }
            changed = true;
        }
        changed
    }

    /// Move any defensively retained old value back to the return queue when there is room.
    fn return_stalled(&mut self) -> bool {
        let Some(old) = self.stalled.take() else {
            return true;
        };
        match self.returned.push(old) {
            Ok(()) => true,
            Err(PushError::Full(old)) => {
                self.stalled = Some(old);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn replacement_returns_the_old_resource() {
        let (mut sender, mut receiver) = handoff::<u32>(1, 4);
        let mut current = None;
        sender.publish(10);
        sender.publish(20);
        assert!(sender.has_pending());
        assert!(receiver.install_latest(&mut current));
        assert_eq!(current, Some(10));
        assert!(sender.has_pending());
        sender.flush();
        assert!(receiver.install_latest(&mut current));
        assert_eq!(current, Some(20));
        assert_eq!(sender.recv_returned(), Some(10));
        assert_eq!(sender.recv_returned(), None);
    }

    #[test]
    fn a_full_return_queue_stops_acceptance_without_losing_the_new_resource() {
        let (mut sender, mut receiver) = handoff::<u32>(4, 1);
        let mut current = None;
        sender.publish(0);
        assert!(receiver.install_latest(&mut current));
        assert_eq!(current, Some(0));
        sender.publish(1);
        sender.publish(2);
        assert!(receiver.install_latest(&mut current));
        assert_eq!(current, Some(1));
        // The single return slot is now full, so 2 must remain in the inbound queue.
        assert!(!receiver.install_latest(&mut current));
        assert_eq!(current, Some(1));
        assert_eq!(sender.recv_returned(), Some(0));
        assert!(receiver.install_latest(&mut current));
        assert_eq!(current, Some(2));
        assert_eq!(sender.recv_returned(), Some(1));
    }

    #[test]
    fn sender_coalesces_pending_replacements() {
        let (mut sender, mut receiver) = handoff::<u32>(1, 2);
        let mut current = None;
        sender.publish(1);
        sender.publish(2);
        sender.publish(3);
        assert!(receiver.install_latest(&mut current));
        assert_eq!(current, Some(1));
        assert_eq!(sender.recv_returned(), None);
        sender.flush();
        assert!(receiver.install_latest(&mut current));
        assert_eq!(current, Some(3));
        assert_eq!(sender.recv_returned(), Some(1));
        assert!(!sender.has_pending());
        assert!(!receiver.install_latest(&mut current));
    }

    #[test]
    fn owned_is_moved_not_cloned() {
        let value = Owned::new(42_u32);
        let mut sender_pair = handoff::<Owned<u32>>(1, 1);
        let mut current = None;
        sender_pair.0.publish(value);
        assert!(sender_pair.1.install_latest(&mut current));
        assert_eq!(current.as_ref().map(|v| *v.as_ref()), Some(42));
        let old = current.take();
        assert_eq!(old.map(Owned::into_inner), Some(42));
    }

    struct Probe(Arc<AtomicUsize>);
    impl Drop for Probe {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn a_replaced_resource_is_returned_before_it_is_dropped() {
        let drops = Arc::new(AtomicUsize::new(0));
        let (mut sender, mut receiver) = handoff::<Owned<Probe>>(1, 2);
        let mut current = None;
        sender.publish(Owned::new(Probe(drops.clone())));
        assert!(receiver.install_latest(&mut current));
        sender.publish(Owned::new(Probe(drops.clone())));
        assert!(receiver.install_latest(&mut current));
        // The replaced probe is waiting in the return queue, not dropped here.
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        let old = sender
            .recv_returned()
            .expect("the replaced resource comes back");
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        drop(old);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
    }
}
