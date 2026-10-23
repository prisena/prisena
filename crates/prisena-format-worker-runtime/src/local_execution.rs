//! Per-LiveRead execution accounting owned by the actual runtime Job.
//!
//! This does not allocate a pool or borrow the Query cohort. Product adapters
//! opt in explicitly with a compiled profile; the default is no local account.

use crate::reservation_book::{ReservationBook, ReservationError};
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalExecutionError {
    Capacity,
    Invariant,
}

impl From<ReservationError> for LocalExecutionError {
    fn from(error: ReservationError) -> Self {
        match error {
            ReservationError::Capacity => Self::Capacity,
            ReservationError::Invariant => Self::Invariant,
        }
    }
}

/// A compiled finite resource core, never a WebView or settings value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalExecutionResourceProfile {
    memory_bytes: NonZeroU64,
    max_active: NonZeroU32,
}

impl LocalExecutionResourceProfile {
    pub fn new(memory_bytes: u64, max_active: u32) -> Result<Self, LocalExecutionError> {
        let memory_bytes = NonZeroU64::new(memory_bytes).ok_or(LocalExecutionError::Invariant)?;
        let max_active = NonZeroU32::new(max_active).ok_or(LocalExecutionError::Invariant)?;
        usize::try_from(memory_bytes.get()).map_err(|_| LocalExecutionError::Invariant)?;
        memory_bytes
            .get()
            .checked_mul(u64::from(max_active.get()))
            .ok_or(LocalExecutionError::Invariant)?;
        Ok(Self {
            memory_bytes,
            max_active,
        })
    }

    pub fn memory_bytes(self) -> u64 {
        self.memory_bytes.get()
    }
    pub fn max_active(self) -> u32 {
        self.max_active.get()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LocalExecutionUsage {
    pub reserved: u64,
    pub peak: u64,
    pub registrations: usize,
    pub fault: bool,
    pub overcommitted: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Unlaunched,
    Open,
    SealedZero,
    Closed,
}

struct State {
    phase: Phase,
    book: ReservationBook,
    fault: bool,
}

struct Account {
    state: Mutex<State>,
    profile: LocalExecutionResourceProfile,
    job_id: String,
    worker_group_id: String,
    process_epoch: String,
    shutdown: CancellationToken,
}

impl Account {
    fn update<T>(
        &self,
        f: impl FnOnce(&mut State) -> Result<T, LocalExecutionError>,
    ) -> Result<T, LocalExecutionError> {
        let (result, fault) = {
            let mut state = self.state.lock().unwrap_or_else(|poison| {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            });
            let result = if state.fault {
                Err(LocalExecutionError::Invariant)
            } else {
                f(&mut state)
            };
            if matches!(result, Err(LocalExecutionError::Invariant)) {
                state.fault = true;
            }
            (result, state.fault)
        };
        // No account lock calls the runtime, plugin, pool or source. The token
        // only fences the actual epoch and has no runtime back-reference.
        if fault {
            self.shutdown.cancel();
        }
        result
    }
}

/// Only its actual JobRecord owns this non-cloneable retirement capability.
pub(crate) struct LocalExecutionOwner {
    account: Arc<Account>,
}

impl LocalExecutionOwner {
    pub(crate) fn new(
        profile: LocalExecutionResourceProfile,
        job_id: &str,
        worker_group_id: &str,
        process_epoch: &str,
        shutdown: CancellationToken,
    ) -> Self {
        Self {
            account: Arc::new(Account {
                state: Mutex::new(State {
                    phase: Phase::Unlaunched,
                    book: ReservationBook::default(),
                    fault: false,
                }),
                profile,
                job_id: job_id.into(),
                worker_group_id: worker_group_id.into(),
                process_epoch: process_epoch.into(),
                shutdown,
            }),
        }
    }

    pub(crate) fn launch(&self) -> Result<LocalExecutionHandle, LocalExecutionError> {
        self.account.update(|state| {
            if state.phase != Phase::Unlaunched {
                return Err(LocalExecutionError::Invariant);
            }
            state.phase = Phase::Open;
            Ok(())
        })?;
        Ok(LocalExecutionHandle {
            account: Arc::clone(&self.account),
        })
    }

    pub(crate) fn seal_zero(&self) -> Result<(), LocalExecutionError> {
        self.account.update(|state| {
            if state.phase != Phase::Open
                || state.book.reserved != 0
                || !state.book.consumers.is_empty()
            {
                return Err(LocalExecutionError::Invariant);
            }
            state.phase = Phase::SealedZero;
            Ok(())
        })
    }

    pub(crate) fn close(&self) -> Result<(), LocalExecutionError> {
        self.account.update(|state| {
            if !matches!(state.phase, Phase::Unlaunched | Phase::SealedZero)
                || state.book.reserved != 0
                || !state.book.consumers.is_empty()
            {
                return Err(LocalExecutionError::Invariant);
            }
            state.phase = Phase::Closed;
            Ok(())
        })
    }
}

impl Drop for LocalExecutionOwner {
    fn drop(&mut self) {
        let _ = self.account.update(|state| {
            if state.phase == Phase::Closed {
                Ok(())
            } else {
                Err(LocalExecutionError::Invariant)
            }
        });
    }
}

/// The actual Job's account, without permission to mint, seal, close or reset it.
#[derive(Clone)]
pub struct LocalExecutionHandle {
    account: Arc<Account>,
}

impl LocalExecutionHandle {
    pub fn profile(&self) -> LocalExecutionResourceProfile {
        self.account.profile
    }

    pub fn belongs_to(&self, job_id: &str, worker_group_id: &str, process_epoch: &str) -> bool {
        self.account.job_id == job_id
            && self.account.worker_group_id == worker_group_id
            && self.account.process_epoch == process_epoch
    }

    pub fn poison(&self) {
        let _ = self
            .account
            .update::<()>(|_| Err(LocalExecutionError::Invariant));
    }

    pub fn usage(&self) -> LocalExecutionUsage {
        let usage = {
            let state = self.account.state.lock().unwrap_or_else(|poison| {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            });
            LocalExecutionUsage {
                reserved: state.book.reserved,
                peak: state.book.peak,
                registrations: state.book.consumers.len(),
                fault: state.fault,
                overcommitted: state.book.reserved > self.account.profile.memory_bytes(),
            }
        };
        if usage.fault {
            self.account.shutdown.cancel();
        }
        usage
    }

    pub fn register(&self, consumer: u64) -> Result<(), LocalExecutionError> {
        self.account.update(|state| {
            if state.phase != Phase::Open {
                return Err(LocalExecutionError::Invariant);
            }
            state.book.register(consumer).map_err(Into::into)
        })
    }

    pub fn unregister(&self, consumer: u64) -> Result<(), LocalExecutionError> {
        self.account.update(|state| {
            if state.phase != Phase::Open {
                return Err(LocalExecutionError::Invariant);
            }
            state.book.unregister(consumer).map_err(Into::into)
        })
    }

    /// Fallible refusal changes no count. Infallible profile overrun is first
    /// recorded truthfully, then fences the epoch; it is not a hard byte bound.
    pub fn grow(
        &self,
        consumer: u64,
        bytes: u64,
        fallible: bool,
    ) -> Result<(), LocalExecutionError> {
        let limit = self.account.profile.memory_bytes();
        self.account.update(|state| {
            if state.phase != Phase::Open {
                return Err(LocalExecutionError::Invariant);
            }
            state
                .book
                .grow(consumer, bytes, fallible.then_some(limit))?;
            if state.book.reserved > limit {
                state.fault = true;
            }
            Ok(())
        })
    }

    pub fn shrink(&self, consumer: u64, bytes: u64) -> Result<(), LocalExecutionError> {
        self.account.update(|state| {
            if state.phase != Phase::Open {
                return Err(LocalExecutionError::Invariant);
            }
            state.book.shrink(consumer, bytes).map_err(Into::into)
        })
    }
}

#[cfg(test)]
mod tests;
