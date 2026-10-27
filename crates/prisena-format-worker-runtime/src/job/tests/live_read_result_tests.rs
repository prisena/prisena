//! Actual runtime Jobs. This tests the issuer/result lifetime, not format
//! encoding quotes, source readers or a production local profile.
use super::*;
use crate::{LiveReadResultWriter, LocalExecutionHandle, LocalExecutionResourceProfile};
use std::io::Write;

const LOCAL: &str = "lifecycle.logical-preview";
const LEGACY: &str = "lifecycle.ordinary-read";

struct Consumer(LocalExecutionHandle);
impl Drop for Consumer {
    fn drop(&mut self) {
        self.0.shrink(1, 8).unwrap();
        self.0.unregister(1).unwrap();
    }
}
struct ReceiverAdapter {
    base: Arc<TestAdapter>,
    writer: Mutex<Option<LiveReadResultWriter>>,
    payload: Mutex<Option<AdapterPayload>>,
    original_alias: Mutex<Option<AdapterPayload>>,
    handle: Mutex<Option<LocalExecutionHandle>>,
    receiver: Mutex<Option<crate::LiveReadResultReceiver>>,
    entered: Notify,
}
impl ReceiverAdapter {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            base: TestAdapter::new(),
            writer: Mutex::new(None),
            payload: Mutex::new(None),
            original_alias: Mutex::new(None),
            handle: Mutex::new(None),
            receiver: Mutex::new(None),
            entered: Notify::new(),
        })
    }
}
impl FormatWorkerAdapter for ReceiverAdapter {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalExecutionResourceProfile> {
        (operation == LOCAL).then(|| LocalExecutionResourceProfile::new(8, 1).unwrap())
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key != LOCAL {
            assert!(context.live_read_result_receiver().is_none());
            return self.base.execute(job, context);
        }
        assert!(context.open_result_receiver().is_none());
        let handle = job.local_execution.as_ref().unwrap().clone();
        assert!(handle.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        handle.register(1).unwrap();
        handle.grow(1, 8, true).unwrap();
        let consumer = Consumer(handle.clone());
        *self.handle.lock().unwrap() = Some(handle);
        let receiver = context.live_read_result_receiver().unwrap().clone();
        assert_eq!(receiver.frozen_bounds(), job.result_policy);
        *self.receiver.lock().unwrap() = Some(receiver.clone());
        let answer = |private_result| AdapterResult {
            private_result,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        };
        if matches!(
            job.private_request.as_slice(),
            b"foreign-payload" | b"wrapped-payload" | b"custom-wrapped-payload"
        ) {
            let payload = self.payload.lock().unwrap().take().unwrap();
            let payload = match job.private_request.as_slice() {
                b"wrapped-payload" => AdapterPayload::from_shared_owner(Arc::new(payload)),
                b"custom-wrapped-payload" => {
                    AdapterPayload::from_shared_owner(Arc::new(HiddenPayload(payload)))
                }
                _ => payload,
            };
            drop(consumer);
            // Reject both the foreign nominal carrier and arbitrary opaque
            // wrappers, without trying to recursively inspect AsRef owners.
            return Ok(answer(payload));
        }
        if job.private_request == b"unminted" {
            drop(consumer);
            return Ok(answer(b"unminted".to_vec().into()));
        }
        if job.private_request == b"foreign-writer" || job.private_request == b"closed-writer" {
            let mut writer = self.writer.lock().unwrap().take().unwrap();
            let expected = if job.private_request == b"closed-writer" {
                assert!(writer.write_all(b"x").is_err());
                assert_eq!(writer.failure(), Some(crate::PayloadMemoryError::Closed));
                crate::PayloadMemoryError::Closed
            } else {
                crate::PayloadMemoryError::Foreign
            };
            let refused = writer.mint(&context).unwrap_err();
            assert_eq!(refused.error(), expected);
            let writer = refused.into_writer();
            assert_eq!(writer.len(), 4);
            drop(writer);
            drop(consumer);
            return Ok(answer(mint_fixture(&context, b"recovered")?));
        }
        let quote = receiver.encoded_bytes_quote(4).unwrap();
        if job.private_request == b"short" {
            let permit = receiver.reserve(quote - 1).unwrap();
            let refused = match receiver.writer(&context, permit, 4) {
                Ok(_) => panic!("q-1 must refuse before Vec construction"),
                Err(refused) => refused,
            };
            assert_eq!(refused.error(), crate::PayloadMemoryError::Capacity);
            let permit = refused.into_permit();
            receiver.validate_permit(&permit).unwrap();
            drop(permit);
        }
        assert!(matches!(
            receiver.encoded_bytes_quote(job.result_policy.payload_bytes as usize + 1),
            Err(crate::PayloadMemoryError::Capacity)
        ));
        let permit = receiver.reserve(quote).unwrap();
        let mut writer = receiver.writer(&context, permit, 4).unwrap();
        writer.write_all(b"live").unwrap();
        if job.private_request == b"over" {
            assert!(writer.write_all(b"x").is_err());
            assert_eq!(writer.failure(), Some(crate::PayloadMemoryError::Capacity));
            let refused = writer.mint(&context).unwrap_err();
            assert_eq!(refused.error(), crate::PayloadMemoryError::Capacity);
            drop(refused); // original bytes/permit remain inseparable until here
            drop(consumer);
            return Err(AdapterFailure::new("controlledOverflow", "result"));
        }
        if job.private_request == b"cancel" {
            self.entered.notify_one();
            while !context.is_cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            // write_all must stop on cancellation, not retry Interrupted forever.
            assert!(writer.write_all(b"x").is_err());
            assert_eq!(writer.failure(), Some(crate::PayloadMemoryError::Canceled));
            let refused = writer.mint(&context).unwrap_err();
            assert_eq!(refused.error(), crate::PayloadMemoryError::Canceled);
            drop(refused);
            drop(consumer);
            return Err(AdapterFailure::canceled());
        }
        if job.private_request == b"park-writer" {
            *self.writer.lock().unwrap() = Some(writer);
            drop(consumer);
            return Ok(answer(mint_fixture(&context, b"park")?));
        }
        let payload = writer.mint(&context).unwrap();
        if job.private_request == b"park-payload" {
            *self.payload.lock().unwrap() = Some(payload.clone());
            *self.original_alias.lock().unwrap() = Some(payload);
            drop(consumer);
            return Ok(answer(mint_fixture(&context, b"park")?));
        }
        // This synthetic source registration is zero before return; encoded
        // bytes must remain under their independent payload ledger afterward.
        drop(consumer);
        Ok(answer(payload))
    }
    fn release_session(&self, session: &str) {
        self.base.release_session(session);
    }
}
struct HiddenPayload(AdapterPayload);
impl AsRef<[u8]> for HiddenPayload {
    fn as_ref(&self) -> &[u8] {
        self.0.as_ref()
    }
}
// Fixture-only literal reply. This creates current result storage before copy;
// it does not normalize arbitrary production callback return carriers.
fn mint_fixture(
    context: &JobExecutionContext,
    bytes: &[u8],
) -> Result<AdapterPayload, AdapterFailure> {
    let receiver = context.live_read_result_receiver().unwrap();
    let q = receiver
        .encoded_bytes_quote(bytes.len())
        .map_err(payload_memory_failure)?;
    let permit = receiver.reserve(q).map_err(payload_memory_failure)?;
    let mut writer = receiver
        .writer(context, permit, bytes.len())
        .map_err(|e| payload_memory_failure(e.error()))?;
    writer
        .write_all(bytes)
        .map_err(|_| AdapterFailure::new("fixtureWrite", "result"))?;
    writer
        .mint(context)
        .map_err(|e| payload_memory_failure(e.error()))
}
fn discard(runtime: &JobRuntime, id: &str) {
    runtime
        .discard_result(snapshot(runtime, id).result.unwrap())
        .unwrap();
}

fn receiver_runtime(
    adapter: Arc<ReceiverAdapter>,
) -> (Arc<JobRuntime>, CancellationToken, OperationCatalogV1) {
    let mut catalog = catalog();
    let local = catalog
        .operations
        .iter_mut()
        .find(|d| d.operation_key == LOCAL)
        .unwrap();
    local.requires_execution_permit = false;
    let mut legacy = local.clone();
    legacy.operation_key = LEGACY.into();
    catalog.operations.push(legacy);
    let shutdown = CancellationToken::new();
    let runtime = JobRuntime::new(
        &catalog,
        JobRuntimePolicy::default(),
        adapter,
        CallContext {
            worker_epoch: Some("test-epoch".into()),
            connection_epoch: 1,
        },
        "test.worker".into(),
        shutdown.clone(),
        test_inbox(),
    )
    .unwrap();
    (runtime, shutdown, catalog)
}
fn live(
    runtime: &Arc<JobRuntime>,
    catalog: &OperationCatalogV1,
    sequence: u64,
    session: &str,
    bytes: &[u8],
) -> String {
    submit(
        runtime,
        request(
            catalog,
            sequence,
            LOCAL,
            owner(OwnerKind::Session, "window-1", session),
            Some(session),
            bytes,
        ),
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_local_result_outlives_zero_account_and_last_transfer_alone_releases_result_payment()
{
    let adapter = ReceiverAdapter::new();
    let (runtime, shutdown, catalog) = receiver_runtime(adapter.clone());
    let session = open_session(&runtime, &catalog, 1, "window-1").await;
    let id = live(&runtime, &catalog, 2, &session, b"short");
    wait_for_state(&runtime, &id, JobState::Succeeded).await;
    let handle = adapter.handle.lock().unwrap().clone().unwrap();
    assert_eq!(
        (handle.usage().reserved, handle.usage().registrations),
        (0, 0)
    );
    assert_eq!(runtime.lock().unwrap().active.local_live_read, 0);
    let reference = snapshot(&runtime, &id).result.unwrap();
    let alias = runtime.result_reference(&reference).unwrap();
    assert_eq!(alias.as_slice(), b"live");
    runtime.finish_result_transfer(
        &id,
        reference.result_id.as_deref().unwrap(),
        ResultObject::Results,
        true,
    );
    runtime.discard_result(reference).unwrap();
    assert!(runtime.payload_memory.usage().reserved > 0);
    let receiver = adapter.receiver.lock().unwrap().take().unwrap();
    assert!(matches!(
        receiver.reserve(0),
        Err(crate::PayloadMemoryError::Closed)
    ));
    let last = alias.clone();
    drop(alias);
    assert_eq!(runtime.payload_memory.usage().operations, 1);
    drop(last);
    assert_eq!(runtime.payload_memory.usage().reserved, 0);
    assert_eq!(runtime.payload_memory.usage().operations, 0);
    assert!(!shutdown.is_cancelled());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_jobs_reject_foreign_mint_direct_and_opaque_wrapped_payloads_and_closed_writer_without_refunding_live_bytes()
 {
    let adapter = ReceiverAdapter::new();
    let (runtime, shutdown, catalog) = receiver_runtime(adapter.clone());
    let session = open_session(&runtime, &catalog, 1, "window-1").await;
    for (start, mode) in [
        (2, b"foreign-writer".as_slice()),
        (4, b"closed-writer".as_slice()),
    ] {
        let parked = live(&runtime, &catalog, start, &session, b"park-writer");
        wait_for_state(&runtime, &parked, JobState::Succeeded).await;
        assert!(runtime.payload_memory.usage().reserved > 0);
        discard(&runtime, &parked);
        let next = live(&runtime, &catalog, start + 1, &session, mode);
        wait_for_state(&runtime, &next, JobState::Succeeded).await;
        discard(&runtime, &next);
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
    }
    for (start, mode) in [
        (6, b"foreign-payload".as_slice()),
        (8, b"wrapped-payload".as_slice()),
        (10, b"custom-wrapped-payload".as_slice()),
    ] {
        let parked = live(&runtime, &catalog, start, &session, b"park-payload");
        wait_for_state(&runtime, &parked, JobState::Succeeded).await;
        discard(&runtime, &parked);
        assert_eq!(runtime.payload_memory.usage().operations, 1);
        let foreign = live(&runtime, &catalog, start + 1, &session, mode);
        wait_for_state(&runtime, &foreign, JobState::Failed).await;
        let failure = snapshot(&runtime, &foreign).failure.unwrap();
        assert_eq!(failure.code.as_deref(), Some("resultMemoryInvalid"));
        assert!(snapshot(&runtime, &foreign).result.is_none());
        assert!(runtime.payload_memory.usage().reserved > 0);
        // Rejection drops the runtime/wrapper alias, never the independently
        // retained original Job1 permit. Actual last alias alone refunds it.
        let last = adapter.original_alias.lock().unwrap().take().unwrap();
        assert_eq!(last.as_slice(), b"live");
        drop(last);
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        let handle = adapter.handle.lock().unwrap().clone().unwrap();
        assert_eq!(
            (handle.usage().reserved, handle.usage().registrations),
            (0, 0)
        );
    }
    assert!(!shutdown.is_cancelled());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_local_bound_and_cancellation_failures_keep_the_original_terminal_and_release_accounts()
 {
    let adapter = ReceiverAdapter::new();
    let (runtime, shutdown, catalog) = receiver_runtime(adapter.clone());
    let session = open_session(&runtime, &catalog, 1, "window-1").await;
    let overflow = live(&runtime, &catalog, 2, &session, b"over");
    wait_for_state(&runtime, &overflow, JobState::Failed).await;
    assert_eq!(
        snapshot(&runtime, &overflow)
            .failure
            .unwrap()
            .code
            .as_deref(),
        Some("controlledOverflow")
    );
    let canceled = live(&runtime, &catalog, 3, &session, b"cancel");
    tokio::time::timeout(Duration::from_secs(2), adapter.entered.notified())
        .await
        .unwrap();
    resource_cancel(&runtime, &canceled);
    wait_for_state(&runtime, &canceled, JobState::Canceled).await;
    assert!(snapshot(&runtime, &canceled).result.is_none());
    let handle = adapter.handle.lock().unwrap().clone().unwrap();
    assert_eq!(
        (handle.usage().reserved, handle.usage().registrations),
        (0, 0)
    );
    assert_eq!(runtime.payload_memory.usage().reserved, 0);
    assert_eq!(runtime.payload_memory.usage().operations, 0);
    let query = submit(
        &runtime,
        request(
            &catalog,
            4,
            "lifecycle.query",
            owner(OwnerKind::Session, "window-1", &session),
            Some(&session),
            b"query",
        ),
    )
    .unwrap();
    wait_for_state(&runtime, &query, JobState::Succeeded).await;
    let legacy = submit(
        &runtime,
        request(
            &catalog,
            5,
            LEGACY,
            owner(OwnerKind::Session, "window-1", &session),
            Some(&session),
            b"legacy",
        ),
    )
    .unwrap();
    wait_for_state(&runtime, &legacy, JobState::Succeeded).await;
    let generation = submit(
        &runtime,
        request(
            &catalog,
            6,
            "lifecycle.generate",
            owner(
                OwnerKind::Generation,
                "window-1",
                "receiver-phase-generation",
            ),
            None,
            b"phase",
        ),
    )
    .unwrap();
    wait_for_state(&runtime, &generation, JobState::Succeeded).await;
    assert_eq!(runtime.payload_memory.usage().operations, 0);
    assert!(!shutdown.is_cancelled());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_compiled_local_plain_vec_refuses_before_terminal_with_zero_accounts() {
    let adapter = ReceiverAdapter::new();
    let (runtime, shutdown, catalog) = receiver_runtime(adapter.clone());
    let session = open_session(&runtime, &catalog, 1, "window-1").await;
    let bad = live(&runtime, &catalog, 2, &session, b"unminted");
    wait_for_state(&runtime, &bad, JobState::Failed).await;
    assert_eq!(
        snapshot(&runtime, &bad).failure.unwrap().code.as_deref(),
        Some("resultMemoryInvalid")
    );
    assert!(snapshot(&runtime, &bad).result.is_none());
    assert_eq!(runtime.payload_memory.usage().reserved, 0);
    assert_eq!(runtime.payload_memory.usage().operations, 0);
    let handle = adapter.handle.lock().unwrap().clone().unwrap();
    assert_eq!(
        (handle.usage().reserved, handle.usage().registrations),
        (0, 0)
    );
    assert!(!shutdown.is_cancelled());
}
