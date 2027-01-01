//! The first use of a ready lock must not allocate. This can only fail on macOS, where the
//! standard library's locks allocate on first use; the macOS release build runs it.

use craft_dsp::sync::{ready_condvar, ready_mutex};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call goes straight to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ARMED.get() {
            COUNT.set(COUNT.get() + 1);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn allocations(f: impl FnOnce()) -> usize {
    COUNT.set(0);
    ARMED.set(true);
    f();
    ARMED.set(false);
    COUNT.get()
}

#[test]
fn first_use_does_not_allocate() {
    // The counter works
    assert!(allocations(|| drop(std::hint::black_box(Box::new(1u8)))) > 0);

    let m = ready_mutex(5);
    let c = ready_condvar();
    let n = allocations(|| {
        *m.try_lock().unwrap() += 1;
        c.notify_one();
    });
    assert_eq!(n, 0);
    assert_eq!(*m.lock().unwrap(), 6);
}
