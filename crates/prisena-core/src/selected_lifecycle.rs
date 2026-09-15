use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use prisena_model::{MAX_ACTIVE_OPENS, MAX_PENDING_OPENS, MAX_WINDOW_PENDING_OPENS};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LifecycleError {
    Cancelled,
    Capacity,
    Closed,
    OperationInFlight,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProcessLifecycleSnapshot {
    pub windows: usize,
    pub queued_opens: usize,
    pub active_opens: usize,
    pub execution_active: bool,
    pub generation_active: bool,
}

#[derive(Clone, Default)]
pub(crate) struct ProcessLifecycle(Arc<Inner>);

#[derive(Default)]
struct Inner {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    next_ready: u64,
    windows: BTreeSet<String>,
    opens: BTreeMap<String, OpenTicket>,
    execution_window: Option<String>,
    generation_id: Option<String>,
    closed: bool,
}

struct OpenTicket {
    window_id: String,
    ready: Option<u64>,
    running: bool,
    cancelled: bool,
}

impl ProcessLifecycle {
    fn state(&self) -> Result<MutexGuard<'_, State>, LifecycleError> {
        self.0.state.lock().map_err(|_| LifecycleError::Closed)
    }

    pub(crate) fn register_window(&self, window_id: &str) -> Result<(), LifecycleError> {
        let mut state = self.state()?;
        if state.closed || !state.windows.insert(window_id.into()) {
            return Err(LifecycleError::Closed);
        }
        Ok(())
    }

    pub(crate) fn register_open(
        &self,
        window_id: &str,
        open_request_id: &str,
    ) -> Result<(), LifecycleError> {
        let mut state = self.state()?;
        if state.closed || !state.windows.contains(window_id) {
            return Err(LifecycleError::Closed);
        }
        if state.opens.len() >= MAX_PENDING_OPENS
            || state
                .opens
                .values()
                .filter(|ticket| ticket.window_id == window_id)
                .count()
                >= MAX_WINDOW_PENDING_OPENS
        {
            return Err(LifecycleError::Capacity);
        }
        if state
            .opens
            .insert(
                open_request_id.into(),
                OpenTicket {
                    window_id: window_id.into(),
                    ready: None,
                    running: false,
                    cancelled: false,
                },
            )
            .is_some()
        {
            return Err(LifecycleError::Capacity);
        }
        Ok(())
    }

    pub(crate) fn acquire_open(&self, open_request_id: &str) -> Result<OpenPermit, LifecycleError> {
        let mut state = self.state()?;
        state.next_ready = state
            .next_ready
            .checked_add(1)
            .ok_or(LifecycleError::Capacity)?;
        let order = state.next_ready;
        let ticket = state
            .opens
            .get_mut(open_request_id)
            .ok_or(LifecycleError::Closed)?;
        if ticket.ready.is_none() {
            ticket.ready = Some(order);
        }
        loop {
            let ticket = state
                .opens
                .get(open_request_id)
                .ok_or(LifecycleError::Closed)?;
            if ticket.cancelled || !state.windows.contains(&ticket.window_id) || state.closed {
                return Err(LifecycleError::Cancelled);
            }
            if ticket.running {
                return Err(LifecycleError::OperationInFlight);
            }
            let active = state.opens.values().filter(|ticket| ticket.running).count();
            let next = state
                .opens
                .iter()
                .filter(|(_, ticket)| {
                    ticket.ready.is_some()
                        && !ticket.running
                        && !ticket.cancelled
                        && state.execution_window.as_ref() != Some(&ticket.window_id)
                })
                .min_by_key(|(_, ticket)| ticket.ready)
                .map(|(id, _)| id.as_str());
            if active < MAX_ACTIVE_OPENS && next == Some(open_request_id) {
                state
                    .opens
                    .get_mut(open_request_id)
                    .expect("the selected Open ticket exists")
                    .running = true;
                return Ok(OpenPermit {
                    lifecycle: self.clone(),
                    open_request_id: open_request_id.into(),
                    finished: false,
                });
            }
            state = self
                .0
                .changed
                .wait(state)
                .map_err(|_| LifecycleError::Closed)?;
        }
    }

    pub(crate) fn cancel_open(&self, open_request_id: &str) -> Result<bool, LifecycleError> {
        let mut state = self.state()?;
        let Some(ticket) = state.opens.get_mut(open_request_id) else {
            return Ok(false);
        };
        ticket.cancelled = true;
        drop(state);
        self.0.changed.notify_all();
        Ok(true)
    }

    pub(crate) fn finish_open(&self, open_request_id: &str) {
        if let Ok(mut state) = self.0.state.lock() {
            state.opens.remove(open_request_id);
        }
        self.0.changed.notify_all();
    }

    fn release_open_for_retry(&self, open_request_id: &str) {
        if let Ok(mut state) = self.0.state.lock()
            && let Some(ticket) = state.opens.get_mut(open_request_id)
        {
            ticket.running = false;
            ticket.ready = None;
        }
        self.0.changed.notify_all();
    }

    pub(crate) fn acquire_execution(
        &self,
        window_id: &str,
    ) -> Result<ExecutionPermit, LifecycleError> {
        let mut state = self.state()?;
        loop {
            if state.closed || !state.windows.contains(window_id) {
                return Err(LifecycleError::Closed);
            }
            if state
                .opens
                .values()
                .any(|ticket| ticket.window_id == window_id && ticket.running)
            {
                return Err(LifecycleError::OperationInFlight);
            }
            if state.execution_window.is_none() {
                state.execution_window = Some(window_id.into());
                return Ok(ExecutionPermit {
                    lifecycle: self.clone(),
                    window_id: window_id.into(),
                });
            }
            state = self
                .0
                .changed
                .wait(state)
                .map_err(|_| LifecycleError::Closed)?;
        }
    }

    pub(crate) fn acquire_generation(
        &self,
        window_id: &str,
        generation_id: &str,
    ) -> Result<GenerationPermit, LifecycleError> {
        let mut state = self.state()?;
        loop {
            if state.closed || !state.windows.contains(window_id) {
                return Err(LifecycleError::Cancelled);
            }
            if state.generation_id.is_none() {
                state.generation_id = Some(generation_id.into());
                return Ok(GenerationPermit {
                    lifecycle: self.clone(),
                    generation_id: generation_id.into(),
                });
            }
            state = self
                .0
                .changed
                .wait(state)
                .map_err(|_| LifecycleError::Closed)?;
        }
    }

    pub(crate) fn close_window(&self, window_id: &str) {
        if let Ok(mut state) = self.0.state.lock() {
            state.windows.remove(window_id);
            for ticket in state
                .opens
                .values_mut()
                .filter(|ticket| ticket.window_id == window_id)
            {
                ticket.cancelled = true;
            }
        }
        self.0.changed.notify_all();
    }

    pub(crate) fn shutdown(&self) {
        if let Ok(mut state) = self.0.state.lock() {
            state.closed = true;
            for ticket in state.opens.values_mut() {
                ticket.cancelled = true;
            }
        }
        self.0.changed.notify_all();
    }

    pub(crate) fn snapshot(&self) -> ProcessLifecycleSnapshot {
        let Ok(state) = self.0.state.lock() else {
            return ProcessLifecycleSnapshot::default();
        };
        ProcessLifecycleSnapshot {
            windows: state.windows.len(),
            queued_opens: state
                .opens
                .values()
                .filter(|ticket| !ticket.running)
                .count(),
            active_opens: state.opens.values().filter(|ticket| ticket.running).count(),
            execution_active: state.execution_window.is_some(),
            generation_active: state.generation_id.is_some(),
        }
    }
}

pub(crate) struct OpenPermit {
    lifecycle: ProcessLifecycle,
    open_request_id: String,
    finished: bool,
}

impl OpenPermit {
    pub(crate) fn finish(mut self) {
        self.lifecycle.finish_open(&self.open_request_id);
        self.finished = true;
    }
}

impl Drop for OpenPermit {
    fn drop(&mut self) {
        if !self.finished {
            self.lifecycle.release_open_for_retry(&self.open_request_id);
        }
    }
}

pub(crate) struct ExecutionPermit {
    lifecycle: ProcessLifecycle,
    window_id: String,
}

impl Drop for ExecutionPermit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.lifecycle.0.state.lock()
            && state.execution_window.as_deref() == Some(&self.window_id)
        {
            state.execution_window = None;
        }
        self.lifecycle.0.changed.notify_all();
    }
}

pub(crate) struct GenerationPermit {
    lifecycle: ProcessLifecycle,
    generation_id: String,
}

impl Drop for GenerationPermit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.lifecycle.0.state.lock()
            && state.generation_id.as_deref() == Some(&self.generation_id)
        {
            state.generation_id = None;
        }
        self.lifecycle.0.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn two_open_slots_queue_and_cancel_without_early_release() {
        let lifecycle = ProcessLifecycle::default();
        for window in ["window-a", "window-b", "window-c"] {
            lifecycle.register_window(window).unwrap();
        }
        for (window, open) in [
            ("window-a", "open-a"),
            ("window-b", "open-b"),
            ("window-c", "open-c"),
        ] {
            lifecycle.register_open(window, open).unwrap();
        }
        let first = lifecycle.acquire_open("open-a").unwrap();
        let second = lifecycle.acquire_open("open-b").unwrap();
        let queued = lifecycle.clone();
        let third = thread::spawn(move || queued.acquire_open("open-c"));
        thread::sleep(Duration::from_millis(20));
        assert_eq!(lifecycle.snapshot().active_opens, 2);
        assert_eq!(lifecycle.snapshot().queued_opens, 1);
        lifecycle.cancel_open("open-a").unwrap();
        thread::sleep(Duration::from_millis(20));
        assert_eq!(lifecycle.snapshot().active_opens, 2);
        first.finish();
        let third = third.join().unwrap().unwrap();
        assert_eq!(lifecycle.snapshot().active_opens, 2);
        second.finish();
        third.finish();
        assert_eq!(lifecycle.snapshot().active_opens, 0);
    }

    #[test]
    fn execution_blocks_this_windows_open_and_is_global() {
        let lifecycle = ProcessLifecycle::default();
        lifecycle.register_window("window-a").unwrap();
        lifecycle.register_window("window-b").unwrap();
        lifecycle.register_open("window-a", "open-a").unwrap();
        let execution = lifecycle.acquire_execution("window-a").unwrap();
        let queued = lifecycle.clone();
        let open = thread::spawn(move || queued.acquire_open("open-a"));
        thread::sleep(Duration::from_millis(20));
        assert_eq!(lifecycle.snapshot().queued_opens, 1);
        drop(execution);
        let open = open.join().unwrap().unwrap();
        assert!(matches!(
            lifecycle.acquire_execution("window-a"),
            Err(LifecycleError::OperationInFlight)
        ));
        let other = lifecycle.acquire_execution("window-b").unwrap();
        drop(other);
        open.finish();
    }
}
