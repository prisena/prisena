use std::sync::{Arc, Mutex};

use super::*;

/// Private adapter for WP2's eventual aggregate reservation owner. Every
/// reservation precedes allocation/open/spawn; clones share its last-Drop.
pub(crate) struct LocalBudget {
    limit: LiveResources,
    state: Mutex<(LiveResources, LiveResources)>,
    release_wake: Mutex<Weak<tokio::sync::Notify>>,
}

impl LocalBudget {
    pub fn new(limit: LiveResources) -> Arc<Self> {
        Arc::new(Self {
            limit,
            state: Mutex::new((LiveResources::default(), LiveResources::default())),
            release_wake: Mutex::new(Weak::new()),
        })
    }

    pub fn set_release_wake(&self, wake: &Arc<tokio::sync::Notify>) {
        *self.release_wake.lock().unwrap_or_else(|p| p.into_inner()) = Arc::downgrade(wake);
    }

    pub fn reserve(
        self: &Arc<Self>,
        amount: LiveResources,
    ) -> Result<Arc<Payment>, BrowserFailure> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let next = LiveResources {
            bytes: state
                .0
                .bytes
                .checked_add(amount.bytes)
                .ok_or_else(capacity)?,
            file_descriptors: state
                .0
                .file_descriptors
                .checked_add(amount.file_descriptors)
                .ok_or_else(capacity)?,
            tasks: state
                .0
                .tasks
                .checked_add(amount.tasks)
                .ok_or_else(capacity)?,
            ..LiveResources::default()
        };
        if next.bytes > self.limit.bytes
            || next.file_descriptors > self.limit.file_descriptors
            || next.tasks > self.limit.tasks
        {
            return Err(capacity());
        }
        state.0 = next;
        state.1.bytes = state.1.bytes.max(next.bytes);
        state.1.file_descriptors = state.1.file_descriptors.max(next.file_descriptors);
        state.1.tasks = state.1.tasks.max(next.tasks);
        Ok(Arc::new(Payment {
            budget: Arc::clone(self),
            amount,
        }))
    }

    pub fn snapshot(&self) -> (LiveResources, LiveResources) {
        *self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

pub(crate) struct Payment {
    budget: Arc<LocalBudget>,
    amount: LiveResources,
}

impl RetainedOwnership for Arc<Payment> {
    fn live_resources(&self) -> LiveResources {
        self.amount
    }
}

impl Drop for Payment {
    fn drop(&mut self) {
        let mut state = self.budget.state.lock().unwrap_or_else(|p| p.into_inner());
        state.0.bytes -= self.amount.bytes;
        state.0.file_descriptors -= self.amount.file_descriptors;
        state.0.tasks -= self.amount.tasks;
        drop(state);
        // PaymentWatch and OutputMonitor can now report zero. Notify only
        // after the real owner's debit is released, outside the budget lock.
        let wake = self
            .budget
            .release_wake
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .upgrade();
        if let Some(wake) = wake {
            wake.notify_one();
        }
    }
}

pub(super) fn capacity() -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(BrowserLimitReason::ResourceCapacity),
    }
}

/// Original payment travels with the result; the settlement monitor does not
/// hold it alive and reaches zero only when the last delivered owner drops.
#[derive(Clone, Default)]
pub(super) struct OutputMonitor(Arc<std::sync::atomic::AtomicU64>);
impl RetainedOwnership for OutputMonitor {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.0.load(Ordering::Acquire),
            ..LiveResources::default()
        }
    }
}
pub(super) struct OutputOwner {
    payment: Arc<Payment>,
    monitor: OutputMonitor,
}
impl OutputOwner {
    pub fn new(payment: Arc<Payment>, monitor: OutputMonitor) -> Self {
        monitor.0.fetch_add(payment.amount.bytes, Ordering::AcqRel);
        Self { payment, monitor }
    }
}
impl RetainedOwnership for OutputOwner {
    fn live_resources(&self) -> LiveResources {
        self.payment.amount
    }
}
impl Drop for OutputOwner {
    fn drop(&mut self) {
        self.monitor
            .0
            .fetch_sub(self.payment.amount.bytes, Ordering::AcqRel);
    }
}
pub(super) struct PaymentWatch(pub Weak<Payment>);
impl RetainedOwnership for PaymentWatch {
    fn live_resources(&self) -> LiveResources {
        self.0
            .upgrade()
            .map_or(LiveResources::default(), |p| p.amount)
    }
}
