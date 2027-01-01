//! The audio-side operations must not touch the allocator.

use craft_rt::{handoff, latest, Owned};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Counting;

static COUNT: AtomicUsize = AtomicUsize::new(0);
static ARMED: AtomicBool = AtomicBool::new(false);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ARMED.load(Ordering::Relaxed) {
            COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn audio_side_handoffs_do_not_allocate() {
    let (mut sender, mut receiver) = latest::<u32>(2);
    sender.publish(1);
    sender.publish(2);
    let (mut resource_sender, mut resource_receiver) = handoff::<Owned<u32>>(2, 2);
    resource_sender.publish(Owned::new(10));
    resource_sender.publish(Owned::new(20));
    let mut current = None;

    COUNT.store(0, Ordering::Relaxed);
    ARMED.store(true, Ordering::Relaxed);
    let latest_value = receiver.take_latest();
    let changed = resource_receiver.install_latest(&mut current);
    ARMED.store(false, Ordering::Relaxed);

    assert_eq!(latest_value, Some(2));
    assert!(changed);
    assert_eq!(COUNT.load(Ordering::Relaxed), 0);
    assert_eq!(current.as_ref().map(|value| *value.as_ref()), Some(20));
    assert_eq!(
        resource_sender.recv_returned().map(Owned::into_inner),
        Some(10)
    );
}
