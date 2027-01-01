//! Builds impulse responses on a background thread.
//!
//! The audio thread posts the latest settings (without blocking or allocating); the worker
//! waits a moment for changes to settle, synthesizes both channels in parallel, prepares them
//! for the convolvers and hands them back through a lock-free queue. Responses the convolvers
//! are done with come back the same way, so memory is never freed on the audio thread.

use crate::ir::{generate_channel, IrSettings};
use craft_dsp::convolution::{ConvolverIr, Layout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub type IrPair = (Box<ConvolverIr>, Box<ConvolverIr>);

/// Changes arriving within this time are folded into one response.
const SETTLE: Duration = Duration::from_millis(15);

struct Inner {
    request: Mutex<Option<IrSettings>>,
    wake: Condvar,
    quit: AtomicBool,
}

pub struct Worker {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
    /// Finished responses (audio thread side).
    pub ready: rtrb::Consumer<IrPair>,
    garbage: rtrb::Producer<Box<ConvolverIr>>,
    last_sent: Option<IrSettings>,
}

impl Worker {
    pub fn new(layout: Layout) -> Self {
        let inner = Arc::new(Inner { request: craft_dsp::sync::ready_mutex(None), wake: craft_dsp::sync::ready_condvar(), quit: AtomicBool::new(false) });
        let (ready_tx, ready) = rtrb::RingBuffer::new(4);
        let (garbage, garbage_rx) = rtrb::RingBuffer::new(64);
        let thread_inner = inner.clone();
        let thread = std::thread::Builder::new()
            .name("B-Reverb IR".into())
            .spawn(move || run(thread_inner, layout, ready_tx, garbage_rx))
            .ok();
        Self { inner, thread, ready, garbage, last_sent: None }
    }

    /// Asks for a response for these settings if they differ from the last request. Never
    /// blocks: if the worker holds the lock, the request is simply retried next time.
    pub fn request(&mut self, s: &IrSettings) {
        if self.last_sent.as_ref() == Some(s) {
            return;
        }
        if let Ok(mut slot) = self.inner.request.try_lock() {
            *slot = Some(*s);
            drop(slot);
            self.inner.wake.notify_one();
            self.last_sent = Some(*s);
        }
    }

    /// Hands a used response back for freeing off the audio thread.
    pub fn dispose(&mut self, ir: Box<ConvolverIr>) {
        if let Err(rtrb::PushError::Full(ir)) = self.garbage.push(ir) {
            // Can't happen in practice (the worker drains this constantly); leaking beats
            // freeing on the audio thread
            std::mem::forget(ir);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.inner.quit.store(true, Ordering::Relaxed);
        self.inner.wake.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(inner: Arc<Inner>, layout: Layout, mut ready: rtrb::Producer<IrPair>, mut garbage: rtrb::Consumer<Box<ConvolverIr>>) {
    let drain = |garbage: &mut rtrb::Consumer<Box<ConvolverIr>>| while garbage.pop().is_ok() {};
    loop {
        // Wait for a request
        let mut settings = {
            let mut slot = inner.request.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if inner.quit.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(s) = slot.take() {
                    break s;
                }
                slot = inner.wake.wait_timeout(slot, Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
                drain(&mut garbage);
            }
        };
        // Let a burst of changes (a knob being turned) settle
        loop {
            std::thread::sleep(SETTLE);
            match inner.request.lock().unwrap_or_else(|e| e.into_inner()).take() {
                Some(newer) => settings = newer,
                None => break,
            }
        }
        let (left, right) = std::thread::scope(|scope| {
            let r = scope.spawn(|| generate_channel(&settings, 1));
            let l = generate_channel(&settings, 0);
            (l, r.join().unwrap_or_default())
        });
        let mut pair: IrPair = (Box::new(ConvolverIr::new(&left, &layout)), Box::new(ConvolverIr::new(&right, &layout)));
        loop {
            match ready.push(pair) {
                Ok(()) => break,
                Err(rtrb::PushError::Full(p)) => {
                    if inner.quit.load(Ordering::Relaxed) {
                        return;
                    }
                    pair = p;
                    std::thread::sleep(Duration::from_millis(5));
                    drain(&mut garbage);
                }
            }
        }
        drain(&mut garbage);
    }
}
