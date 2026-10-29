//! The operation's stop handle, its tick clock and bounded protocol waits.
//!
//! Every network wait of a running operation races three bounds: the stop
//! handle, the step's own timeout and the frozen Slice deadline (or, during
//! cleanup, the cleanup deadline). A stop is a local request; the operation
//! still settles its connections in `finish`.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use super::failure::{FtpError, FtpStep};
use crate::workspace_browser::contract::{OperationId, StopHandle, StopReason, Tick};

/// The core's monotonic millisecond clock domain. WP1/WP2 inject the real
/// one; Slice deadlines and evidence intervals are read through it, and a
/// remaining duration is converted to a Tokio timer only at the wait site.
pub(crate) trait TickClock: Send + Sync {
    fn now(&self) -> Tick;
}

/// Milliseconds since a fixed origin, for the harness and tests.
pub(crate) struct InstantClock {
    origin: Instant,
}

impl InstantClock {
    pub(crate) fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl TickClock for InstantClock {
    fn now(&self) -> Tick {
        Tick(u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX))
    }
}

/// Cloneable stop request for one operation; the first reason wins.
#[derive(Clone)]
pub(crate) struct FtpStop(Arc<StopState>);

struct StopState {
    operation: OperationId,
    reason: AtomicU8,
    notify: Notify,
}

impl FtpStop {
    pub(crate) fn new(operation: OperationId) -> Self {
        Self(Arc::new(StopState {
            operation,
            reason: AtomicU8::new(0),
            notify: Notify::new(),
        }))
    }

    pub(crate) fn operation(&self) -> OperationId {
        self.0.operation
    }

    pub(crate) fn reason(&self) -> Option<StopReason> {
        decode(self.0.reason.load(Ordering::SeqCst))
    }
}

impl StopHandle for FtpStop {
    fn request_stop(&self, reason: StopReason) {
        let _ =
            self.0
                .reason
                .compare_exchange(0, encode(reason), Ordering::SeqCst, Ordering::SeqCst);
        self.0.notify.notify_waiters();
    }
}

fn encode(reason: StopReason) -> u8 {
    match reason {
        StopReason::Cancelled => 1,
        StopReason::OwnerReleased => 2,
        StopReason::Revoked => 3,
        StopReason::Deadline => 4,
        StopReason::Rebinding => 5,
        StopReason::Capacity => 6,
    }
}

fn decode(value: u8) -> Option<StopReason> {
    Some(match value {
        1 => StopReason::Cancelled,
        2 => StopReason::OwnerReleased,
        3 => StopReason::Revoked,
        4 => StopReason::Deadline,
        5 => StopReason::Rebinding,
        6 => StopReason::Capacity,
        _ => return None,
    })
}

/// Bounds protocol waits by a stop handle (absent during cleanup), each
/// step's timeout and a Tick deadline.
pub(crate) struct Guard<'a> {
    stop: Option<&'a FtpStop>,
    clock: &'a dyn TickClock,
    deadline: Tick,
    /// The operation's own wall deadline is `OperationExpired`; a cleanup
    /// deadline only ends the cleanup step.
    wall: bool,
}

impl<'a> Guard<'a> {
    pub(crate) fn operation(stop: &'a FtpStop, clock: &'a dyn TickClock, deadline: Tick) -> Self {
        Self {
            stop: Some(stop),
            clock,
            deadline,
            wall: true,
        }
    }

    pub(crate) fn cleanup(clock: &'a dyn TickClock, deadline: Tick) -> Self {
        Self {
            stop: None,
            clock,
            deadline,
            wall: false,
        }
    }

    fn deadline_error(&self, step: FtpStep) -> FtpError {
        if self.wall {
            FtpError::expired()
        } else {
            FtpError::timeout(step)
        }
    }

    /// Stop and deadline without waiting.
    pub(crate) fn check(&self, step: FtpStep) -> Result<(), FtpError> {
        if let Some(reason) = self.stop.and_then(FtpStop::reason) {
            return Err(FtpError::stopped(reason));
        }
        if self.clock.now() >= self.deadline {
            return Err(self.deadline_error(step));
        }
        Ok(())
    }

    pub(crate) async fn run<F: Future>(
        &self,
        step: FtpStep,
        timeout: Duration,
        future: F,
    ) -> Result<F::Output, FtpError> {
        // Register before checking: a stop between the check and the wait
        // still wakes this Notified (tokio guarantees it for notify_waiters).
        let notified = self.stop.map(|stop| stop.0.notify.notified());
        self.check(step)?;
        let remaining = Duration::from_millis(self.deadline.0.saturating_sub(self.clock.now().0));
        let (wait, step_bounded) = if timeout < remaining {
            (timeout, true)
        } else {
            (remaining, false)
        };
        let stopped = async move {
            match notified {
                Some(notified) => notified.await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            () = stopped => Err(FtpError::stopped(
                self.stop
                    .and_then(FtpStop::reason)
                    .unwrap_or(StopReason::Cancelled),
            )),
            output = tokio::time::timeout(wait, future) => match output {
                Ok(value) => Ok(value),
                Err(_) if step_bounded => Err(FtpError::timeout(step)),
                Err(_) => Err(self.deadline_error(step)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_browser::wire::BrowserErrorCode;

    #[tokio::test]
    async fn a_stop_wakes_a_registered_wait_and_the_first_reason_wins() {
        let stop = FtpStop::new(OperationId(1));
        let clock = InstantClock::new();
        let trigger = stop.clone();
        let waiter = async {
            let guard = Guard::operation(&stop, &clock, Tick(u64::MAX));
            guard
                .run(
                    FtpStep::Data,
                    Duration::from_secs(60),
                    std::future::pending::<()>(),
                )
                .await
        };
        let stopper = async {
            tokio::task::yield_now().await;
            trigger.request_stop(StopReason::Revoked);
            trigger.request_stop(StopReason::Cancelled);
        };
        let (result, ()) = tokio::join!(waiter, stopper);
        let error = result.unwrap_err();
        assert!(error.is_stop());
        assert_eq!(stop.reason(), Some(StopReason::Revoked));
        assert_eq!(stop.operation(), OperationId(1));
    }

    #[tokio::test]
    async fn step_timeouts_and_the_slice_wall_are_distinct() {
        let stop = FtpStop::new(OperationId(1));
        let clock = InstantClock::new();
        let far = Tick(clock.now().0 + 60_000);
        let step = Guard::operation(&stop, &clock, far)
            .run(
                FtpStep::Greeting,
                Duration::from_millis(5),
                std::future::pending::<()>(),
            )
            .await
            .unwrap_err();
        assert_eq!(step.code, BrowserErrorCode::EndpointUnavailable);
        let near = Tick(clock.now().0 + 5);
        let wall = Guard::operation(&stop, &clock, near)
            .run(
                FtpStep::Greeting,
                Duration::from_secs(60),
                std::future::pending::<()>(),
            )
            .await
            .unwrap_err();
        assert_eq!(wall.code, BrowserErrorCode::OperationExpired);
        let cleanup = Guard::cleanup(&clock, Tick(clock.now().0 + 5))
            .run(
                FtpStep::Completion,
                Duration::from_secs(60),
                std::future::pending::<()>(),
            )
            .await
            .unwrap_err();
        assert_eq!(cleanup.code, BrowserErrorCode::EndpointUnavailable);
    }
}
