//! Virtual monotonic time in the contract's `Tick` domain (milliseconds).
//!
//! The contract leaves the clock to WP1/WP2: deadlines, Generation expiry,
//! backpressure and evidence intervals are all `Tick`s. Nothing here reads
//! wall time; only the harness moves the clock. Every move, hold release and
//! stop request "pulses" one shared watch channel, so a parked simulated
//! future re-checks its condition after any harness action. WP2 adapts its
//! own clock seam (`now() -> Tick` plus a wait) to this type in stage two.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::watch;

use crate::workspace_browser::contract::Tick;

/// Whole milliseconds of a contract `Duration`, or None beyond `u64`.
pub(crate) fn duration_ticks(duration: Duration) -> Option<u64> {
    u64::try_from(duration.as_millis()).ok()
}

/// `start + duration` without wrapping, like the contract's deadline math.
pub(crate) fn tick_after(start: Tick, duration: Duration) -> Option<Tick> {
    duration_ticks(duration)
        .and_then(|ticks| start.0.checked_add(ticks))
        .map(Tick)
}

/// One injected clock shared by the harness, the fake Drivers, `SimAuthority`
/// and the browser under test. Clones share the same time and pulse.
#[derive(Clone, Debug)]
pub(crate) struct SimClock {
    inner: Arc<ClockInner>,
}

#[derive(Debug)]
struct ClockInner {
    now: AtomicU64,
    pulse: watch::Sender<u64>,
}

impl SimClock {
    pub(crate) fn starting_at(start: Tick) -> Self {
        Self {
            inner: Arc::new(ClockInner {
                now: AtomicU64::new(start.0),
                pulse: watch::channel(0).0,
            }),
        }
    }

    pub(crate) fn now(&self) -> Tick {
        Tick(self.inner.now.load(Ordering::SeqCst))
    }

    /// Moves time forward by `by`; zero still pulses waiters.
    pub(crate) fn advance(&self, by: Duration) -> Tick {
        let next = tick_after(self.now(), by).expect("simulated time stays inside Tick");
        self.set(next)
    }

    /// Moves time to `target` if it is later. The clock never runs backwards.
    pub(crate) fn advance_to(&self, target: Tick) -> Tick {
        let now = self.now();
        if target > now { self.set(target) } else { now }
    }

    fn set(&self, tick: Tick) -> Tick {
        self.inner.now.store(tick.0, Ordering::SeqCst);
        self.pulse();
        tick
    }

    /// `now + by`, or None on overflow.
    pub(crate) fn after(&self, by: Duration) -> Option<Tick> {
        tick_after(self.now(), by)
    }

    /// Wakes every simulated waiter so it re-checks its condition.
    pub(crate) fn pulse(&self) {
        self.inner
            .pulse
            .send_modify(|version| *version = version.wrapping_add(1));
    }

    /// Changes whenever any harness action may have unblocked a waiter.
    pub(crate) fn version(&self) -> u64 {
        *self.inner.pulse.borrow()
    }

    /// Resolves once `ready` holds. The subscription is taken before each
    /// check, so a pulse between the check and the wait is never missed.
    /// Executor-agnostic: it also works under the noop waker of `exec`.
    pub(crate) async fn wait_until(&self, mut ready: impl FnMut() -> bool + Send) {
        let mut pulses = self.inner.pulse.subscribe();
        loop {
            if ready() {
                return;
            }
            if pulses.changed().await.is_err() {
                // The sender lives as long as this clock; unreachable here.
                return;
            }
        }
    }

    /// Resolves when the harness has advanced the clock to `deadline`.
    pub(crate) fn sleep_until(&self, deadline: Tick) -> impl Future<Output = ()> + Send + use<> {
        let clock = self.clone();
        async move { clock.wait_until(|| clock.now() >= deadline).await }
    }
}

impl crate::workspace_browser::contract::BrowserClock for SimClock {
    fn now(&self) -> Tick {
        SimClock::now(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_browser::sim::exec::{poll_once, run_until_parked};
    use std::pin::pin;

    #[test]
    fn time_is_monotonic_and_only_harness_actions_move_it() {
        let clock = SimClock::starting_at(Tick(10));
        assert_eq!(clock.advance(Duration::from_millis(5)), Tick(15));
        assert_eq!(clock.advance_to(Tick(12)), Tick(15));
        assert_eq!(clock.advance_to(Tick(20)), Tick(20));
        assert_eq!(clock.after(Duration::from_secs(1)), Some(Tick(1_020)));
        assert_eq!(tick_after(Tick(u64::MAX), Duration::from_millis(1)), None);
    }

    #[test]
    fn sleepers_wake_only_when_the_clock_reaches_their_deadline() {
        let clock = SimClock::starting_at(Tick(0));
        let mut sleeper = pin!(clock.sleep_until(Tick(100)));
        assert!(poll_once(sleeper.as_mut()).is_pending());
        clock.advance(Duration::from_millis(99));
        assert!(run_until_parked(sleeper.as_mut(), &clock).is_pending());
        clock.advance(Duration::from_millis(1));
        assert!(run_until_parked(sleeper.as_mut(), &clock).is_ready());
    }
}
