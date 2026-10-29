use std::sync::{Arc, Mutex};

use super::*;

/// Private adapter for WP2's eventual aggregate reservation owner. Every
/// reservation precedes allocation/open/spawn; clones share its last-Drop.
pub(crate) struct LocalBudget {
    limit: LiveResources,
    state: Mutex<(LiveResources, LiveResources)>,
}

impl LocalBudget {
    pub fn new(limit: LiveResources) -> Arc<Self> {
        Arc::new(Self {
            limit,
            state: Mutex::new((LiveResources::default(), LiveResources::default())),
        })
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
    }
}

pub(super) fn capacity() -> BrowserFailure {
    BrowserFailure {
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(BrowserLimitReason::ResourceCapacity),
    }
}
