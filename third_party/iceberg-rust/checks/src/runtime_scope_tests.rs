//! Trusted runtime-seam lifetime tests, not native payment/source authority.
use iceberg::runtime::{Runtime, TaskActivity, TaskLayout, TaskScope};
use iceberg::{Error, ErrorKind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Default)]
struct State {
    active: AtomicUsize,
    clean: AtomicBool,
    refuse: Mutex<Option<Error>>,
    layouts: Mutex<Vec<TaskLayout>>,
}
struct Payload(Arc<State>);
impl Drop for Payload {
    fn drop(&mut self) {
        self.0.clean.store(true, Ordering::Release);
    }
}
struct Activity(Arc<State>);
impl Drop for Activity {
    fn drop(&mut self) {
        assert!(
            self.0.clean.load(Ordering::Acquire),
            "source captures drop before activity retires"
        );
        assert_eq!(self.0.active.fetch_sub(1, Ordering::AcqRel), 1);
    }
}
#[derive(Debug)]
struct Scope(Arc<State>);
impl TaskScope for Scope {
    fn register(&self, source: TaskLayout) -> iceberg::Result<Box<dyn TaskActivity>> {
        self.0.layouts.lock().unwrap().push(source);
        if let Some(error) = self.0.refuse.lock().unwrap().take() {
            return Err(error);
        }
        self.0.active.fetch_add(1, Ordering::AcqRel);
        Ok(Box::new(Activity(self.0.clone())))
    }
}
#[test]
fn never_polled_async_payload_keeps_registration_after_join_handle_drop_until_runtime_cleanup() {
    let tokio = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let state = Arc::new(State::default());
    let runtime = Runtime::new(&tokio).with_task_scope(Arc::new(Scope(state.clone())));
    let entered = Arc::new(AtomicBool::new(false));
    let observed = entered.clone();
    let payload = Payload(state.clone());
    let task = runtime.io().spawn(async move {
        observed.store(true, Ordering::Release);
        std::hint::black_box(&payload);
        futures::future::pending::<()>().await;
    });
    assert_eq!(state.active.load(Ordering::Acquire), 1);
    assert!(!entered.load(Ordering::Acquire));
    drop(task);
    assert_eq!(state.active.load(Ordering::Acquire), 1);
    drop(tokio);
    assert!(!entered.load(Ordering::Acquire));
    assert!(state.clean.load(Ordering::Acquire));
    assert_eq!(state.active.load(Ordering::Acquire), 0);
    let layout = state.layouts.lock().unwrap()[0];
    assert!(!layout.blocking);
    assert!(layout.payload.size() >= std::mem::size_of::<Payload>());
}
#[test]
fn real_queued_blocking_payload_keeps_registration_after_awaiter_drop_until_actual_closure_cleanup()
{
    let tokio = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (entered, received) = std::sync::mpsc::sync_channel(1);
    let (release, waiting) = std::sync::mpsc::sync_channel(1);
    let blocker = tokio.spawn_blocking(move || {
        entered.send(()).unwrap();
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    let state = Arc::new(State::default());
    let runtime = Runtime::new(&tokio).with_task_scope(Arc::new(Scope(state.clone())));
    let ran = Arc::new(AtomicBool::new(false));
    let observed = ran.clone();
    let payload = Payload(state.clone());
    let task = runtime.cpu().spawn_blocking(move || {
        std::hint::black_box(&payload);
        observed.store(true, Ordering::Release);
    });
    assert_eq!(state.active.load(Ordering::Acquire), 1);
    assert!(!ran.load(Ordering::Acquire));
    drop(task);
    assert_eq!(state.active.load(Ordering::Acquire), 1);
    assert!(!ran.load(Ordering::Acquire));
    release.send(()).unwrap();
    tokio.block_on(async {
        blocker.await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while state.active.load(Ordering::Acquire) != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    });
    assert!(ran.load(Ordering::Acquire));
    assert!(state.clean.load(Ordering::Acquire));
    assert!(state.layouts.lock().unwrap()[0].blocking);
}
#[test]
fn registration_refusal_moves_original_error_and_schedules_no_async_or_blocking_work() {
    let tokio = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for blocking in [false, true] {
        let state = Arc::new(State::default());
        *state.refuse.lock().unwrap() =
            Some(Error::new(ErrorKind::DataInvalid, "original scope refusal"));
        let runtime = Runtime::new(&tokio).with_task_scope(Arc::new(Scope(state.clone())));
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let error = if blocking {
            tokio
                .block_on(runtime.cpu().spawn_blocking(move || {
                    observed.fetch_add(1, Ordering::Relaxed);
                }))
                .unwrap_err()
        } else {
            tokio
                .block_on(runtime.io().spawn(async move {
                    observed.fetch_add(1, Ordering::Relaxed);
                }))
                .unwrap_err()
        };
        assert_eq!(error.kind(), ErrorKind::DataInvalid);
        assert!(error.to_string().contains("original scope refusal"));
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert_eq!(state.active.load(Ordering::Acquire), 0);
    }
}
