//! Actual reader ownership on successful LIMIT, consumer drop and I/O error.
//!
//! No test in this module traverses plan metrics. That exercises cleanup
//! without metric traversal; it is not the application's CaptureProfile::Off
//! protocol or proof that a future checked handler owns no hidden runtime.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

use datafusion::catalog::TableProvider;
use datafusion::physical_plan::{collect, execute_stream};
use futures::StreamExt;

use super::{
    AdmissionGate, Event, GateRelease, Mutation, Refusal, RoutingContext, TestResult,
    contains_delta, is_data_read, open, provider, query_runtime, query_runtime_builder, session,
};

#[derive(Clone, Copy, Debug)]
enum Outcome {
    Limit,
    ConsumerDrop,
    ReadError,
}

fn reader_cleanup_without_metric_traversal(outcome: Outcome, multi_thread: bool) -> TestResult {
    let runtime = query_runtime(multi_thread)?;
    let (weak_context, events) = runtime.block_on(async {
        let opened = open("table-with-dv-small", 0, Mutation::None).await?;
        let refusal = match outcome {
            Outcome::ReadError => Refusal::DataRead,
            _ => Refusal::None,
        };
        let route = Arc::new(RoutingContext::new(&opened, refusal));
        let weak_context = Arc::downgrade(&route);
        let events = Arc::clone(&route.events);
        let provider = Arc::new(provider(&opened, Arc::clone(&route)).await?);
        let session = session(&opened, 2, 1, false)?;
        let task_context = session.task_ctx();
        let plan = if matches!(outcome, Outcome::Limit) {
            session.register_table("data", provider.clone())?;
            let frame = session.sql("SELECT value FROM data LIMIT 1").await?;
            frame.create_physical_plan().await?
        } else {
            provider.scan(&session.state(), None, &[], None).await?
        };
        assert!(contains_delta(&plan));
        drop(route);
        drop(provider);
        drop(session);
        drop(opened);
        assert!(
            weak_context.upgrade().is_some(),
            "the actual physical plan retains the scope after provider/session owners leave"
        );
        match outcome {
            Outcome::Limit => {
                let batches = collect(Arc::clone(&plan), task_context).await?;
                assert_eq!(
                    batches.iter().map(|batch| batch.num_rows()).sum::<usize>(),
                    1
                );
            }
            Outcome::ConsumerDrop => {
                let mut stream = execute_stream(Arc::clone(&plan), task_context)?;
                let first = stream.next().await.expect("actual first data batch")?;
                assert!(first.num_rows() > 0 && first.num_rows() < 10);
                assert!(
                    weak_context.upgrade().is_some(),
                    "an active stream cannot outlive its scope"
                );
                drop(first);
                drop(stream);
            }
            Outcome::ReadError => {
                let error = collect(Arc::clone(&plan), task_context)
                    .await
                    .expect_err("the actual page reader must return its injected source failure");
                assert!(
                    error
                        .to_string()
                        .contains("read-context fixture data source failed"),
                    "unexpected reader error: {error}"
                );
            }
        }
        assert!(
            weak_context.upgrade().is_some(),
            "the retained plan still owns its source/read account"
        );
        drop(plan);
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>((weak_context, events))
    })?;
    // This is the actual runtime's normal drop/join, not an inferred store
    // counter. Any started blocking work must finish before it returns.
    drop(runtime);
    assert!(
        weak_context.upgrade().is_none(),
        "after all owners and the actual runtime drain, no scope remains"
    );
    let events = events.lock().unwrap();
    let created: BTreeSet<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::ReaderCreated(id, _) => Some(*id),
            _ => None,
        })
        .collect();
    let dropped: BTreeSet<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::ReaderDropped(id) => Some(*id),
            _ => None,
        })
        .collect();
    assert!(
        !created.is_empty(),
        "the actual source-backed reader must run"
    );
    assert_eq!(created, dropped, "every actual reader reached Drop");
    if matches!(outcome, Outcome::ReadError) {
        assert!(events.iter().any(|event| match event {
            Event::ReaderFault(id) => created.contains(id),
            _ => false,
        }));
    }
    Ok(())
}

#[test]
fn actual_limit_releases_readers_and_scope_without_metric_traversal() -> TestResult {
    for multi_thread in [false, true] {
        reader_cleanup_without_metric_traversal(Outcome::Limit, multi_thread)?;
    }
    Ok(())
}

#[test]
fn early_consumer_drop_releases_readers_and_scope_without_metric_traversal() -> TestResult {
    for multi_thread in [false, true] {
        reader_cleanup_without_metric_traversal(Outcome::ConsumerDrop, multi_thread)?;
    }
    Ok(())
}

#[test]
fn actual_reader_error_releases_readers_and_scope_without_metric_traversal() -> TestResult {
    for multi_thread in [false, true] {
        reader_cleanup_without_metric_traversal(Outcome::ReadError, multi_thread)?;
    }
    Ok(())
}

fn cancelled_queued_selection_retains_scope(multi_thread: bool) -> TestResult {
    let runtime = query_runtime_builder(multi_thread)
        .max_blocking_threads(1)
        .build()?;
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let gate = Arc::new(AdmissionGate {
        entered: entered_tx,
        released: Mutex::new(false),
        release_changed: Condvar::new(),
    });
    let _release_on_failure = GateRelease(Arc::clone(&gate));
    let weak_context = runtime.block_on(async {
        // Complete fixture loading before occupying the only blocking slot:
        // the task under test is the real provider's explicit-file resolver.
        let opened = open("table-with-dv-small", 0, Mutation::None).await?;
        let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
        let weak = Arc::downgrade(&route);
        let cancelled = Arc::clone(&route.cancelled);
        let selected: Vec<_> = opened
            .allowed_keys
            .iter()
            .filter(|key| is_data_read(key))
            .cloned()
            .collect();
        assert_eq!(
            selected.len(),
            1,
            "the immutable fixture has one active physical file"
        );
        let provider = provider(&opened, Arc::clone(&route))
            .await?
            .with_file_paths(selected);
        let session = session(&opened, 2, 1, false)?;
        let state = session.state();
        let parked_gate = Arc::clone(&gate);
        let parked = tokio::task::spawn_blocking(move || parked_gate.wait());
        // This control wait does not consume a blocking-pool slot. The only
        // slot must already be held before the actual provider is polled.
        entered_rx.recv_timeout(Duration::from_secs(10))?;
        let mut planning = Box::pin(provider.scan(&state, None, &[], None));
        assert!(
            futures::poll!(planning.as_mut()).is_pending(),
            "explicit file resolution waits behind the occupied blocking slot"
        );
        cancelled.store(true, Ordering::Release);
        drop(planning);
        drop(provider);
        drop(route);
        drop(state);
        drop(session);
        drop(opened);
        assert!(
            weak.upgrade().is_some(),
            "the actual queued resolver owns its scope after all query/future owners leave"
        );
        // Dropping a JoinHandle does not cancel the already-started pool
        // control; its actual end is covered by the final runtime join.
        drop(parked);
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(weak)
    })?;
    assert!(
        weak_context.upgrade().is_some(),
        "the queued resolver must keep its context while the only pool slot is held"
    );
    gate.release();
    drop(runtime);
    assert!(
        weak_context.upgrade().is_none(),
        "the real runtime join leaves neither queued nor started resolver ownership"
    );
    Ok(())
}

#[test]
fn cancelled_explicit_selection_retains_queued_resolver_scope_until_pool_release() -> TestResult {
    for multi_thread in [false, true] {
        cancelled_queued_selection_retains_scope(multi_thread)?;
    }
    Ok(())
}
