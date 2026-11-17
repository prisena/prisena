//! Actual submitted metadata capture, before unchanged covered publication.
//! Callback/overview/assertion storage is caller-paid test setup. This proves
//! the original Open projection subtotal only, not a production response handoff,
//! cold process/bootstrap profile, retained-projection account or native GUI.
use super::*;
use prisena_model::document::{Block, DocumentOverviewV1, OpenDocumentResultV1, Value};
use prisena_plugin_iceberg::capture_probe::CaptureFailure;
use prisena_plugin_iceberg::document_complete::{
    ProjectionFailure, Refusal, open_captured, open_captured_working_quote,
};
use prisena_plugin_iceberg::source_control::{OriginalCaptureControl, SourceControlFailure};
use prisena_plugin_sdk::table_source_test_support::CaptureRuntime;
use std::fmt::Write as _;

fn overview(source: &CompleteSource) -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        // Actual identities are filled without growth by the callback below.
        // This input/setup storage is not claimed as part of the Document q.
        session_id: String::with_capacity(256),
        source_name: source
            .root
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        source_path: source.root.display().to_string(),
        source_revision: String::with_capacity(128),
        file_size: None,
        modified_at: None,
        warnings: vec![
            "Captured metadata declarations only; Preview and SQL remain unavailable".into(),
        ],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}
fn bind_overview(
    overview: &mut DocumentOverviewV1,
    job: &prisena_format_worker_runtime::AdapterJob,
    revision: [u8; 32],
) {
    assert!(job.job_id.len() <= overview.session_id.capacity());
    overview.session_id.push_str(&job.job_id);
    overview
        .source_revision
        .push_str("iceberg-snapshot-sha256:");
    for byte in revision {
        write!(overview.source_revision, "{byte:02x}").unwrap();
    }
}
fn fact<'a>(document: &'a OpenDocumentResultV1, label: &str) -> &'a Value {
    document
        .document
        .pages
        .iter()
        .flat_map(|page| &page.blocks)
        .filter_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .find_map(|row| match row.as_slice() {
            [Value::Text { value, .. }, evidence] if value == label => Some(evidence),
            _ => None,
        })
        .unwrap_or_else(|| panic!("actual landing evidence {label}"))
}
fn release_complete(
    hosted: &HostedPlugin,
    source: &CompleteSource,
    probe: &CaptureProbe,
    admission: &SessionAdmission,
    job: &str,
    terminal: JobSnapshot,
) {
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(job).unwrap().unwrap();
    assert!(
        result.private_result.is_empty(),
        "probe returns no Document wire payload"
    );
    let session = hosted
        .workbench
        .accept_decoded_result(job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    let runtime = probe.runtime().unwrap();
    assert!(runtime.progress().sealed);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
    let lease = probe.take_lease().unwrap();
    assert!(lease.snapshot().row_members().is_none());
    assert_eq!(lease.snapshot().occurrences().len(), 2);
    assert_eq!(source.descriptors(), 3);
    let (released, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || released.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        source.descriptors(),
        3,
        "original covered lease still holds metadata"
    );
    drop(lease);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(probe)
    );
}

#[test]
fn actual_capture_open_document_uses_original_work_until_encoded_last_drop_then_seals() {
    let source = CompleteSource::new();
    let mut overview = overview(&source);
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    let probe = Arc::new(CaptureProbe::default());
    probe.before_next_publication(move |snapshot, job, _, control| {
        bind_overview(&mut overview, job, snapshot.revision());
        let runtime = control.runtime().clone();
        let before = runtime.progress();
        assert!(!before.sealed);
        let quote = open_captured_working_quote(snapshot, &overview).unwrap();
        assert_eq!(
            runtime.progress().working_bytes,
            before.working_bytes,
            "quote creates no permit"
        );
        let projected = open_captured(snapshot, &overview, control).unwrap();
        assert_eq!(projected.quote(), quote);
        assert_eq!(
            runtime.progress().working_bytes,
            before.working_bytes + quote.total as u64
        );
        assert_eq!(
            runtime.progress().outstanding_reservations,
            before.outstanding_reservations + 1
        );
        projected.get().validate().unwrap();
        assert_eq!(projected.get().overview.session_id, job.job_id);
        assert_eq!(
            projected.get().overview.source_revision,
            overview.source_revision
        );
        assert_eq!(
            fact(projected.get(), "Selected snapshot"),
            &Value::text("99")
        );
        assert_eq!(
            fact(projected.get(), "Captured parent occurrences"),
            &Value::text("2")
        );
        assert_eq!(
            fact(projected.get(), "Descriptor closure"),
            &Value::absent("Not captured; row-source coverage unknown")
        );
        assert!(projected.get().overview.query_columns.is_empty());
        assert!(projected.get().overview.query_tables.is_empty());
        let encoded = projected.encode().unwrap();
        assert_eq!(
            runtime.progress().working_bytes,
            before.working_bytes + quote.total as u64
        );
        assert!(encoded.bytes().len() <= quote.encoded_limit);
        let decoded: OpenDocumentResultV1 = serde_json::from_slice(encoded.bytes()).unwrap();
        decoded.validate().unwrap();
        assert_eq!(
            fact(&decoded, "Captured parent occurrences"),
            &Value::text("2")
        );
        assert!(
            decoded
                .document
                .pages
                .iter()
                .any(|page| page.id == "iceberg-complete-manifests")
        );
        drop(decoded);
        // Do not extract a Vec or claim an AdapterResult/retained RPC handoff.
        drop(encoded);
        assert_eq!(runtime.progress().working_bytes, before.working_bytes);
        assert_eq!(
            runtime.progress().outstanding_reservations,
            before.outstanding_reservations
        );
        seen.store(true, Ordering::Release);
        Ok(())
    });
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (job, terminal) = submit(&hosted, &source, "complete-document-original-work");
    assert!(reached.load(Ordering::Acquire));
    release_complete(&hosted, &source, &probe, &admission, &job, terminal);
}

#[test]
fn actual_capture_document_refuses_foreign_account_and_one_less_then_same_open_recovers() {
    let source = CompleteSource::new();
    let mut overview = overview(&source);
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    let probe = Arc::new(CaptureProbe::default());
    probe.before_next_publication(move |snapshot, job, context, control| {
        bind_overview(&mut overview, job, snapshot.revision());
        let runtime = control.runtime().clone();
        let before = runtime.progress();
        // Negative identity test only: another genuine budget cannot pay this
        // already-captured source. It builds no Document or source grant.
        let foreign =
            CaptureRuntime::new("different-capture-document", runtime.limits().clone()).unwrap();
        let mut foreign_control = OriginalCaptureControl::new(foreign.clone(), context.clone());
        assert!(matches!(
            open_captured(snapshot, &overview, &mut foreign_control),
            Err(ProjectionFailure::Refused(Refusal::InconsistentCapture))
        ));
        assert_eq!(foreign.progress().working_bytes, 0);
        assert_eq!(runtime.progress().working_bytes, before.working_bytes);
        let quote = open_captured_working_quote(snapshot, &overview).unwrap();
        let available = runtime.limits().accounted_high_water_bytes
            - before.retained_bytes
            - before.reserved_retained_bytes
            - before.working_bytes;
        assert!(available >= quote.total as u64);
        let blocker = runtime
            .reserve(ResourceDelta::default().working_bytes(available - quote.total as u64 + 1))
            .unwrap();
        let blocked = runtime.progress();
        assert!(matches!(
            open_captured(snapshot, &overview, control),
            Err(ProjectionFailure::Current(SourceControlFailure::Runtime(
                CaptureFailure::LimitExceeded { .. }
            )))
        ));
        assert_eq!(runtime.progress().working_bytes, blocked.working_bytes);
        assert_eq!(
            runtime.progress().outstanding_reservations,
            blocked.outstanding_reservations
        );
        drop(blocker);
        assert_eq!(runtime.progress().working_bytes, before.working_bytes);
        let encoded = open_captured(snapshot, &overview, control)
            .unwrap()
            .encode()
            .unwrap();
        assert_eq!(
            runtime.progress().working_bytes,
            before.working_bytes + quote.total as u64
        );
        drop(encoded);
        assert_eq!(runtime.progress().working_bytes, before.working_bytes);
        seen.store(true, Ordering::Release);
        Ok(())
    });
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (job, terminal) = submit(&hosted, &source, "complete-document-prior-refusal");
    assert!(reached.load(Ordering::Acquire));
    release_complete(&hosted, &source, &probe, &admission, &job, terminal);
}

#[test]
fn actual_capture_document_preserves_cancel_before_reservation_and_never_publishes() {
    let source = CompleteSource::new();
    let mut overview = overview(&source);
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    let probe = Arc::new(CaptureProbe::default());
    probe.before_next_publication(move |snapshot, job, _, control| {
        bind_overview(&mut overview, job, snapshot.revision());
        let runtime = control.runtime().clone();
        let before = runtime.progress();
        runtime.request_cancel();
        assert!(matches!(
            open_captured(snapshot, &overview, control),
            Err(ProjectionFailure::Current(SourceControlFailure::Runtime(
                CaptureFailure::Canceled
            )))
        ));
        assert_eq!(runtime.progress().working_bytes, before.working_bytes);
        assert_eq!(
            runtime.progress().outstanding_reservations,
            before.outstanding_reservations
        );
        seen.store(true, Ordering::Release);
        Ok(())
    });
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (_, terminal) = submit(&hosted, &source, "complete-document-pre-reserve-cancel");
    assert!(reached.load(Ordering::Acquire));
    assert_failed(&terminal, &probe);
    let failure = probe.take_failure().unwrap();
    assert!(matches!(
        failure.publication_failure().unwrap().runtime_failure(),
        Some(CaptureFailure::Canceled)
    ));
    let runtime = probe.runtime().unwrap();
    assert!(!runtime.progress().sealed);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}

#[test]
fn actual_open_document_rebinds_to_prior_receiver_then_unchanged_seal_and_host_framing_succeed() {
    use prisena_format_worker_runtime::{AdapterPayload, OpenResultReceiver, PayloadMemoryError};
    use prisena_plugin_iceberg::document_complete::OpenHandoffCause;
    let source = CompleteSource::new();
    let mut overview = overview(&source);
    let held = Arc::new(std::sync::Mutex::new(None::<AdapterPayload>));
    let observed = Arc::new(std::sync::Mutex::new(None::<OpenResultReceiver>));
    drop(held.lock().unwrap());
    drop(observed.lock().unwrap());
    let retain = held.clone();
    let observation = observed.clone();
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    let probe = Arc::new(CaptureProbe::default());
    probe.before_next_payload_publication(move |snapshot, job, context, control| {
        bind_overview(&mut overview, job, snapshot.revision());
        let runtime = control.runtime().clone();
        let before = runtime.progress();
        let encoded = open_captured(snapshot, &overview, control)
            .unwrap()
            .encode()
            .unwrap();
        let bytes_ptr = encoded.bytes().as_ptr();
        let encoded_work = runtime.progress().working_bytes;
        assert!(encoded_work > before.working_bytes);
        let receiver = context
            .open_result_receiver()
            .expect("this actual Open minted the receiver")
            .clone();
        assert_eq!(receiver.memory_usage().reserved, 0);
        // Foreign capture cannot refund a payment from the original runtime.
        let foreign =
            CaptureRuntime::new("foreign-open-receiver", runtime.limits().clone()).unwrap();
        let mut foreign_control = OriginalCaptureControl::new(foreign.clone(), context.clone());
        let refused = encoded.into_open_payload(&mut foreign_control).unwrap_err();
        assert!(matches!(
            refused.cause(),
            ProjectionFailure::Current(OpenHandoffCause::ForeignCapture)
        ));
        assert_eq!(runtime.progress().working_bytes, encoded_work);
        assert_eq!(receiver.memory_usage().reserved, 0);
        assert_eq!(foreign.progress().working_bytes, 0);
        let encoded = refused.into_encoded();
        assert_eq!(encoded.bytes().as_ptr(), bytes_ptr);
        let q = encoded.open_response_bytes().unwrap() as u64;
        assert!(q <= receiver.limit_bytes());
        let blocker = receiver.reserve(receiver.limit_bytes() - q + 1).unwrap();
        let refused = encoded.into_open_payload(control).unwrap_err();
        assert!(matches!(
            refused.cause(),
            ProjectionFailure::Current(OpenHandoffCause::Receiver(PayloadMemoryError::Capacity))
        ));
        assert_eq!(refused.bytes().as_ptr(), bytes_ptr);
        assert_eq!(
            runtime.progress().working_bytes,
            encoded_work,
            "failed receiver transfer keeps the original working payment"
        );
        drop(blocker);
        let payload = refused.into_encoded().into_open_payload(control).unwrap();
        assert_eq!(
            payload.as_slice().as_ptr(),
            bytes_ptr,
            "same existing allocation, with no byte copy"
        );
        assert_eq!(receiver.memory_usage().reserved, q);
        assert_eq!(
            runtime.progress().working_bytes,
            before.working_bytes,
            "only prior receiver ownership permits original encoding W to refund"
        );
        assert_eq!(
            runtime.progress().outstanding_reservations,
            before.outstanding_reservations
        );
        // Decode the returned bytes at the Host below; do not construct a
        // second unpaid native model after original model/encoding W refunded.
        *retain.lock().unwrap() = Some(payload.clone());
        *observation.lock().unwrap() = Some(receiver);
        seen.store(true, Ordering::Release);
        Ok(payload)
    });
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (job, terminal) = submit(&hosted, &source, "complete-document-prior-open-receiver");
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    assert!(reached.load(Ordering::Acquire));
    let runtime = probe.runtime().unwrap();
    assert!(runtime.progress().sealed);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
    let receiver = observed.lock().unwrap().take().unwrap();
    assert!(matches!(
        receiver.reserve(0),
        Err(PayloadMemoryError::Closed)
    ));
    assert!(receiver.memory_usage().reserved > 0);
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    document.validate().unwrap();
    assert_eq!(
        fact(&document, "Captured parent occurrences"),
        &Value::text("2")
    );
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    let lease = probe.take_lease().unwrap();
    assert_eq!(source.descriptors(), 3);
    let (released, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || released.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(source.descriptors(), 3);
    drop(lease);
    assert_eq!(
        source.descriptors(),
        0,
        "the detached encoded alias carries no source/Job/Session owner"
    );
    assert!(receiver.memory_usage().reserved > 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
    drop(held.lock().unwrap().take());
    assert_eq!(receiver.memory_usage().reserved, 0);
    assert_eq!(receiver.memory_usage().operations, 0);
}

#[test]
fn actual_open_prior_receiver_drops_on_unchanged_publication_cancel_without_session() {
    use prisena_format_worker_runtime::OpenResultReceiver;
    let source = CompleteSource::new();
    let mut overview = overview(&source);
    let observed = Arc::new(std::sync::Mutex::new(None::<OpenResultReceiver>));
    drop(observed.lock().unwrap());
    let observation = observed.clone();
    let probe = Arc::new(CaptureProbe::default());
    probe.before_next_payload_publication(move |snapshot, job, context, control| {
        bind_overview(&mut overview, job, snapshot.revision());
        let encoded = open_captured(snapshot, &overview, control)
            .unwrap()
            .encode()
            .unwrap();
        let payload = encoded.into_open_payload(control).unwrap();
        let receiver = context.open_result_receiver().unwrap().clone();
        assert!(receiver.memory_usage().reserved > 0);
        *observation.lock().unwrap() = Some(receiver);
        assert!(
            control.runtime().request_cancel(),
            "cancel the actual original capture before its unchanged publication fence"
        );
        Ok(payload)
    });
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (_, terminal) = submit(
        &hosted,
        &source,
        "complete-document-receiver-publication-cancel",
    );
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert!(
        terminal.result.is_none(),
        "failed publication exposes no payload or Session"
    );
    assert!(probe.take_lease().is_none());
    let receiver = observed.lock().unwrap().take().unwrap();
    assert_eq!(
        receiver.memory_usage().reserved,
        0,
        "the actual unpublished payload owner was discarded"
    );
    assert_eq!(receiver.memory_usage().operations, 0);
    let failure = probe
        .take_failure()
        .expect("the actual publication failure retains its original source owners");
    assert!(failure.publication_failure().is_some());
    drop(failure);
    let runtime = probe.runtime().unwrap();
    assert!(!runtime.progress().sealed);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}
