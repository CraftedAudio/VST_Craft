//! A bounded latest-value mailbox.

use rtrb::{Consumer, Producer, PushError};

/// Create a bounded mailbox for copyable control state.
///
/// The sender publishes values and the receiver takes only the newest one. Intermediate
/// values may be skipped. `capacity` is rounded up by the ring buffer as needed; it must
/// be at least one.
pub fn latest<T: Copy>(capacity: usize) -> (LatestSender<T>, LatestReceiver<T>) {
    assert!(
        capacity > 0,
        "a latest-value mailbox needs room for at least one value"
    );
    let (producer, consumer) = rtrb::RingBuffer::new(capacity);
    (
        LatestSender {
            producer,
            pending: None,
        },
        LatestReceiver { consumer },
    )
}

/// Control-thread side of a latest-value mailbox.
///
/// `publish` never blocks and never allocates. If the inbox is full, only the newest
/// pending value is kept; call `flush` from a non-audio loop until `has_pending` is false.
/// Dropping a skipped value happens on the producer side because `T: Copy`.
pub struct LatestSender<T: Copy> {
    producer: Producer<T>,
    pending: Option<T>,
}

impl<T: Copy> LatestSender<T> {
    /// Replace any pending value with `value`, then try to send it.
    pub fn publish(&mut self, value: T) {
        self.pending = Some(value);
        self.flush();
    }

    /// Try to send the pending newest value. Call again from a control thread if the
    /// audio consumer has since made room. This is a no-op when nothing is pending.
    pub fn flush(&mut self) {
        if let Some(value) = self.pending.take() {
            match self.producer.push(value) {
                Ok(()) => {}
                Err(PushError::Full(value)) => self.pending = Some(value),
            }
        }
    }

    /// Whether a value is still waiting for room in the inbox.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
}

/// Audio-thread side of a latest-value mailbox.
pub struct LatestReceiver<T: Copy> {
    consumer: Consumer<T>,
}

impl<T: Copy> LatestReceiver<T> {
    /// Take the newest value, dropping older values from the inbox.
    ///
    /// This is wait-free and allocation-free. `T: Copy` means skipped values have no
    /// destructor that could run on the audio thread. Returns `None` when nothing arrived.
    pub fn take_latest(&mut self) -> Option<T> {
        let mut latest = None;
        while let Ok(value) = self.consumer.pop() {
            latest = Some(value);
        }
        latest
    }

    /// Whether the inbox currently has no values.
    pub fn is_empty(&self) -> bool {
        self.consumer.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_value_wins() {
        let (mut sender, mut receiver) = latest::<u32>(8);
        sender.publish(1);
        sender.publish(2);
        sender.publish(3);
        assert_eq!(receiver.take_latest(), Some(3));
        assert_eq!(receiver.take_latest(), None);
    }

    #[test]
    fn a_full_inbox_keeps_only_the_newest_pending_value() {
        let (mut sender, mut receiver) = latest::<u32>(1);
        sender.publish(1);
        assert!(!sender.has_pending());
        sender.publish(2);
        assert!(sender.has_pending());
        sender.publish(3);
        assert!(sender.has_pending());
        assert_eq!(receiver.take_latest(), Some(1));
        sender.flush();
        assert!(!sender.has_pending());
        assert_eq!(receiver.take_latest(), Some(3));
    }

    #[test]
    fn an_empty_mailbox_returns_none() {
        let (_sender, mut receiver) = latest::<u32>(4);
        assert_eq!(receiver.take_latest(), None);
    }
}
