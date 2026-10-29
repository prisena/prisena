//! Deterministic manual polling for simulated futures.
//!
//! Tests can also await the same futures on a current-thread Tokio runtime;
//! these helpers exist for interleavings a runtime would hide: park one
//! operation at a hold, run another, then resume the first. Every simulated
//! wait is a `SimClock::wait_until`, so "no pulse since the last poll" means
//! the future is parked on the harness and only a harness action can move it.
//! Nothing is ever dropped while pending here; callers keep the pinned future
//! and must poll it to completion, honoring the contract's non-cancel-safety.

use std::future::Future;
use std::pin::{Pin, pin};
use std::task::{Context, Poll, Waker};

use super::clock::SimClock;

/// One poll with a noop waker.
pub(crate) fn poll_once<F: Future + ?Sized>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

/// Polls until Ready, or until a poll leaves the shared pulse unchanged while
/// Pending: then the future waits for a harness action (hold release, clock
/// advance, stop) and is reported Pending.
pub(crate) fn run_until_parked<F: Future + ?Sized>(
    mut future: Pin<&mut F>,
    clock: &SimClock,
) -> Poll<F::Output> {
    loop {
        let before = clock.version();
        if let Poll::Ready(output) = poll_once(future.as_mut()) {
            return Poll::Ready(output);
        }
        if clock.version() == before {
            return Poll::Pending;
        }
    }
}

/// Runs a future that the test knows cannot park on a hold. Parking here is a
/// harness misuse (an unreleased hold or an unadvanced deadline), reported
/// as a test failure naming that condition instead of hanging.
pub(crate) fn block_on<F: Future>(future: F, clock: &SimClock) -> F::Output {
    let mut future = pin!(future);
    match run_until_parked(future.as_mut(), clock) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!(
            "simulated future parked: release its hold or advance the clock before blocking on it"
        ),
    }
}
