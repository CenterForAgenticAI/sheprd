//! Coalescing async wakeup signal between background worker threads and GPUI
//! foreground tasks. Multiple `wake()` calls before the task runs collapse into
//! a single wakeup with zero allocation.

use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
};

#[derive(Default)]
struct Inner {
    closed: AtomicBool,
    notified: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

struct SenderGuard(Arc<Inner>);

impl Drop for SenderGuard {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Release);
        if let Some(waker) = self
            .0
            .waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            waker.wake();
        }
    }
}

/// Thread-safe handle that wakes the paired [`WakeReceiver`]. Cloning shares
/// the same channel; the receiver closes only once the last sender drops.
#[derive(Clone)]
pub(crate) struct WakeSender(Arc<SenderGuard>);

impl WakeSender {
    /// Schedules one wakeup on the receiver; repeated calls before the
    /// receiver drains coalesce into one.
    pub(crate) fn wake(&self) {
        if !self.0.0.notified.swap(true, Ordering::AcqRel)
            && let Some(waker) = self
                .0
                .0
                .waker
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
        {
            waker.wake();
        }
    }
}

/// Async receiving end owned by a GPUI foreground task.
pub(crate) struct WakeReceiver(Arc<Inner>);

impl WakeReceiver {
    /// Consume a pending signal when another source already woke the task.
    pub(crate) fn take_pending(&self) {
        self.0.notified.swap(false, Ordering::AcqRel);
    }

    /// Waits for the next wakeup; returns `false` once the sender is dropped
    /// and no pending wakeup remains.
    pub(crate) fn recv(&self) -> impl Future<Output = bool> + '_ {
        Recv(&self.0)
    }
}

struct Recv<'a>(&'a Inner);

impl Future for Recv<'_> {
    type Output = bool;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<bool> {
        if self.0.notified.swap(false, Ordering::AcqRel) {
            return Poll::Ready(true);
        }
        if self.0.closed.load(Ordering::Acquire) {
            return Poll::Ready(false);
        }
        let mut slot = self.0.waker.lock().unwrap_or_else(PoisonError::into_inner);
        // Re-check after registering under the lock so a concurrent `wake()`
        // or `drop()` can never be lost.
        if self.0.notified.swap(false, Ordering::AcqRel) {
            return Poll::Ready(true);
        }
        if self.0.closed.load(Ordering::Acquire) {
            return Poll::Ready(false);
        }
        *slot = Some(cx.waker().clone());
        Poll::Pending
    }
}

pub(crate) fn pair() -> (WakeSender, WakeReceiver) {
    let inner = Arc::new(Inner::default());
    (
        WakeSender(Arc::new(SenderGuard(Arc::clone(&inner)))),
        WakeReceiver(inner),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_bursts_and_closes_on_drop() {
        let (tx, rx) = pair();
        tx.wake();
        tx.wake();
        tx.wake();
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        assert_eq!(Pin::new(&mut rx.recv()).poll(&mut cx), Poll::Ready(true));
        assert_eq!(Pin::new(&mut rx.recv()).poll(&mut cx), Poll::Pending);
        drop(tx);
        assert_eq!(Pin::new(&mut rx.recv()).poll(&mut cx), Poll::Ready(false));
    }
}
