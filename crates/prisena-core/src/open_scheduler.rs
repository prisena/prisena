//! Process-wide admission. Tickets contain no source authority or format data.
use prisena_model::{CommandResult, MAX_ACTIVE_OPENS, MAX_PENDING_OPENS, MAX_WINDOW_PENDING_OPENS};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::Notify;

#[derive(Clone, Default)]
pub(super) struct OpenScheduler(Arc<Inner>);
#[derive(Default)]
struct Inner {
    state: Mutex<State>,
    changed: Notify,
}
#[derive(Default)]
struct State {
    next: u64,
    next_window: u64,
    next_ready: u64,
    tickets: BTreeMap<u64, Ticket>,
    queries: BTreeSet<u64>,
    windows: BTreeSet<u64>,
}
struct Ticket {
    window: u64,
    ready: Option<u64>,
    running: bool,
    canceled: bool,
}

impl OpenScheduler {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn window(&self) -> u64 {
        let mut state = self.state();
        state.next_window += 1;
        let id = state.next_window;
        state.windows.insert(id);
        id
    }
    pub(super) fn register(&self, window: u64) -> CommandResult<u64> {
        let mut state = self.state();
        if !state.windows.contains(&window) {
            return Err("This Window is closing".into());
        }
        if state.tickets.len() >= MAX_PENDING_OPENS
            || state
                .tickets
                .values()
                .filter(|t| t.window == window)
                .count()
                >= MAX_WINDOW_PENDING_OPENS
        {
            return Err("Too many pending opens; close or cancel a pending Tab before opening another source".into());
        }
        state.next += 1;
        let id = state.next;
        state.tickets.insert(
            id,
            Ticket {
                window,
                ready: None,
                running: false,
                canceled: false,
            },
        );
        Ok(id)
    }
    pub(super) fn ready(&self, id: u64) {
        let mut state = self.state();
        if state.tickets.get(&id).is_some_and(|t| t.ready.is_none()) {
            state.next_ready += 1;
            let order = state.next_ready;
            if let Some(t) = state.tickets.get_mut(&id) {
                t.ready = Some(order);
            }
        }
        drop(state);
        self.0.changed.notify_waiters();
    }
    pub(super) fn cancel(&self, id: u64) {
        if let Some(t) = self.state().tickets.get_mut(&id) {
            t.canceled = true;
        }
        self.0.changed.notify_waiters();
    }
    pub(super) fn release(&self, id: u64) {
        self.state().tickets.remove(&id);
        self.0.changed.notify_waiters();
    }
    pub(super) fn waiting(&self, id: u64) -> (Option<usize>, bool) {
        let state = self.state();
        let Some(ticket) = state.tickets.get(&id) else {
            return (None, false);
        };
        let query = state.queries.contains(&ticket.window);
        let position = ticket
            .ready
            .filter(|_| !ticket.running && !ticket.canceled && !query)
            .map(|order| {
                1 + state
                    .tickets
                    .values()
                    .filter(|t| {
                        t.ready.is_some_and(|r| r < order)
                            && !t.running
                            && !t.canceled
                            && !state.queries.contains(&t.window)
                    })
                    .count()
            });
        (position, query)
    }
    pub(super) async fn acquire(&self, id: u64) -> CommandResult<()> {
        loop {
            let changed = self.0.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut state = self.state();
                let ticket = state
                    .tickets
                    .get(&id)
                    .ok_or("Open request is no longer registered")?;
                if ticket.canceled || !state.windows.contains(&ticket.window) {
                    return Err("Open request was canceled".into());
                }
                if ticket.running {
                    return Ok(());
                }
                let active = state.tickets.values().filter(|t| t.running).count();
                let next = state
                    .tickets
                    .iter()
                    .filter(|(_, t)| {
                        t.ready.is_some()
                            && !t.running
                            && !t.canceled
                            && !state.queries.contains(&t.window)
                    })
                    .min_by_key(|(_, t)| t.ready)
                    .map(|(id, _)| *id);
                if active < MAX_ACTIVE_OPENS && next == Some(id) {
                    state
                        .tickets
                        .get_mut(&id)
                        .expect("the selected ticket exists")
                        .running = true;
                    drop(state);
                    self.0.changed.notify_waiters();
                    return Ok(());
                }
            }
            changed.await;
        }
    }
    pub(super) fn query(&self, window: u64) -> CommandResult<QueryPermit> {
        let mut state = self.state();
        if !state.windows.contains(&window) {
            return Err("This Window is closing".into());
        }
        if state
            .tickets
            .values()
            .any(|t| t.window == window && t.running)
            || !state.queries.insert(window)
        {
            return Err("A source is still opening in this Window; wait for its reader to finish before running a query".into());
        }
        Ok(QueryPermit {
            scheduler: self.clone(),
            window,
        })
    }
    pub(super) async fn wait_released(&self, id: u64) {
        loop {
            let changed = self.0.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if !self.state().tickets.contains_key(&id) {
                return;
            }
            changed.await;
        }
    }
    pub(super) fn close(&self, window: u64) {
        let mut state = self.state();
        state.windows.remove(&window);
        for t in state.tickets.values_mut().filter(|t| t.window == window) {
            t.canceled = true;
        }
        drop(state);
        self.0.changed.notify_waiters();
    }
}
pub(super) struct QueryPermit {
    scheduler: OpenScheduler,
    window: u64,
}
impl Drop for QueryPermit {
    fn drop(&mut self) {
        self.scheduler.state().queries.remove(&self.window);
        self.scheduler.0.changed.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[tokio::test]
    async fn two_readers_share_process_slots_and_canceling_does_not_release_one() {
        let scheduler = OpenScheduler::default();
        let a = scheduler.window();
        let b = scheduler.window();
        let first = scheduler.register(a).unwrap();
        let second = scheduler.register(b).unwrap();
        let third = scheduler.register(a).unwrap();
        for id in [first, second, third] {
            scheduler.ready(id)
        }
        scheduler.acquire(first).await.unwrap();
        scheduler.acquire(second).await.unwrap();
        assert_eq!(scheduler.waiting(third).0, Some(1));
        assert!(
            tokio::time::timeout(Duration::from_millis(10), scheduler.acquire(third))
                .await
                .is_err()
        );
        scheduler.cancel(first);
        assert!(
            tokio::time::timeout(Duration::from_millis(10), scheduler.acquire(third))
                .await
                .is_err()
        );
        scheduler.release(first);
        scheduler.acquire(third).await.unwrap();
        scheduler.release(second);
        scheduler.release(third);
        assert!(scheduler.state().tickets.is_empty());
    }
    #[tokio::test]
    async fn canceled_queue_never_starts_and_queries_only_block_their_owner() {
        let scheduler = OpenScheduler::default();
        let a = scheduler.window();
        let b = scheduler.window();
        let query = scheduler.query(a).unwrap();
        let first = scheduler.register(a).unwrap();
        let second = scheduler.register(b).unwrap();
        scheduler.ready(first);
        scheduler.ready(second);
        scheduler.acquire(second).await.unwrap();
        assert_eq!(scheduler.waiting(first), (None, true));
        scheduler.cancel(first);
        assert!(scheduler.acquire(first).await.is_err());
        scheduler.release(first);
        drop(query);
        scheduler.release(second);
        scheduler.close(a);
        assert!(scheduler.register(a).is_err());
        assert!(scheduler.register(b).is_ok());
    }
    #[tokio::test]
    async fn a_running_open_refuses_this_windows_query_and_only_this_windows() {
        // The other direction of the same gate. An Open queues behind a Query;
        // a Query is *refused* rather than queued behind an Open, which is why
        // the renderer has to state the reason on its own dead Run button —
        // nothing arrives later to explain it.
        let scheduler = OpenScheduler::default();
        let reading_window = scheduler.window();
        let other_window = scheduler.window();
        let reading = scheduler.register(reading_window).unwrap();
        scheduler.ready(reading);
        scheduler.acquire(reading).await.unwrap();

        assert!(scheduler.query(reading_window).is_err());
        let elsewhere = scheduler
            .query(other_window)
            .expect("another Window's Query is unaffected");

        // Cancellation is not release: the slot is held until work drains, and
        // a Query admitted mid-drain would race the reader it was excluded from.
        scheduler.cancel(reading);
        assert!(scheduler.query(reading_window).is_err());
        scheduler.release(reading);
        drop(
            scheduler
                .query(reading_window)
                .expect("the drained slot frees it"),
        );
        drop(elsewhere);
    }

    #[test]
    fn selection_is_bounded_without_consuming_a_read_slot() {
        let scheduler = OpenScheduler::default();
        let a = scheduler.window();
        let b = scheduler.window();
        let c = scheduler.window();
        for _ in 0..MAX_WINDOW_PENDING_OPENS {
            scheduler.register(a).unwrap();
        }
        assert!(scheduler.register(a).is_err());
        for _ in 0..MAX_WINDOW_PENDING_OPENS {
            scheduler.register(b).unwrap();
        }
        assert!(scheduler.register(c).is_err());
        assert_eq!(
            scheduler
                .state()
                .tickets
                .values()
                .filter(|t| t.running)
                .count(),
            0
        );
    }
}
