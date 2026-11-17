//! The real generated factory and existing Host/Runtime, without ReadyRead or
//! capture callbacks/fixture planning/working amounts in the normal call path.
use super::*;
use datafusion::arrow::array::Array;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_model::document::OpenDocumentResultV1;
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile, QueryTable, QueryTableRequest,
};
use std::sync::Weak;
use std::sync::atomic::AtomicUsize;

struct QuerySeen {
    account: prisena_format_worker_runtime::QueryMemoryAccount,
    job: String,
    task: Weak<datafusion::execution::TaskContext>,
    has_value_owner: Option<bool>,
}
struct LocalSeen {
    account: prisena_format_worker_runtime::LocalExecutionHandle,
    task: Weak<datafusion::execution::TaskContext>,
}
// One explicitly requested alias of the actual nominal result carrier. It
// contains no context/issuer/Task/P/W/source or decoded byte copy.
struct FooterPayloadAlias {
    payload: prisena_format_worker_runtime::AdapterPayload,
    original_ptr: usize,
    paid: u64,
    job: String,
}
#[derive(Default)]
pub(crate) struct Seen {
    opens: AtomicUsize,
    query: Mutex<Vec<QuerySeen>>,
    local: Mutex<Vec<LocalSeen>>,
    // Host-side scheduling probe only. The actual generated callback/Task/P
    // still executes; this grants no fixture source or funding constructor.
    footer_observer:
        Mutex<Option<Arc<prisena_plugin_iceberg::capture_probe::footer_observation::Handler>>>,
    footer_pause: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    retain_footer_payload: std::sync::atomic::AtomicBool,
    footer_payload: Mutex<Option<FooterPayloadAlias>>,
}
struct Observe {
    inner: Arc<dyn DefaultFormatAdapter>,
    seen: Arc<Seen>,
}
impl DefaultFormatAdapter for Observe {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> prisena_plugin_sdk::catalog::AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key == "iceberg.open.v1" {
            self.seen.opens.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.execute(job, context)
    }
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.inner.local_live_read_profile(operation)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.seen.local.lock().unwrap().push(LocalSeen {
            account: job.local_execution.as_ref().unwrap().clone(),
            task: Arc::downgrade(actual.task_context),
        });
        if job.operation_key == "iceberg.physical.v1" {
            let pause = self.seen.footer_pause.lock().unwrap().take();
            if let Some((entered, resume)) = pause {
                entered.send(()).unwrap();
                resume.recv_timeout(Duration::from_secs(30)).unwrap();
            }
        }
        let retained = (job.operation_key == "iceberg.physical.v1"
            && self
                .seen
                .retain_footer_payload
                .swap(false, Ordering::AcqRel))
        .then(|| {
            (
                job.job_id.clone(),
                context.live_read_result_receiver().unwrap().clone(),
            )
        });
        let handler = self.seen.footer_observer.lock().unwrap().take();
        let result = if let Some(handler) = handler {
            let observer = prisena_plugin_iceberg::capture_probe::footer_observation::Observer::new(
                context.clone(),
                handler,
            );
            observer
                .with(|| self.inner.execute_local_live_read(job, context, actual))
                .expect("one scoped actual footer observer")
        } else {
            self.inner.execute_local_live_read(job, context, actual)
        };
        if let Some((job, receiver)) = retained
            && let Ok(result) = &result
        {
            let original_ptr = result.private_result.as_ref().as_ptr() as usize;
            // The real direct LiveRead variant shares its original Arc;
            // no Vec, Shared wrapper, alternate mint or result replacement.
            let payload = result.private_result.clone();
            assert_eq!(payload.as_ref().as_ptr() as usize, original_ptr);
            let paid = receiver.encoded_bytes_quote(payload.len()).unwrap();
            let mut slot = self.seen.footer_payload.lock().unwrap();
            assert!(slot.is_none(), "one opt-in native result alias only");
            *slot = Some(FooterPayloadAlias {
                payload,
                original_ptr,
                paid,
                job,
            });
        }
        result
    }
    fn table_provider(
        &self,
        id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let mut seen = {
            let witness = request.query_job.as_ref().unwrap();
            witness
                .validate(request.task_context, &request.context)
                .unwrap();
            QuerySeen {
                account: witness.account().clone(),
                job: witness.job_id().to_owned(),
                task: Arc::downgrade(request.task_context),
                has_value_owner: None,
            }
        };
        let result = self.inner.table_provider(id, request);
        if let Ok(table) = &result {
            seen.has_value_owner = Some(table.guard.retained_value_owner().is_some());
        }
        self.seen.query.lock().unwrap().push(seen);
        result
    }
    fn project_retained(
        &self,
        request: prisena_format_worker_runtime::RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner);
    }
    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}
pub(crate) fn normal() -> (HostedPlugin, Arc<Seen>) {
    let seen = Arc::new(Seen::default());
    let observe = seen.clone();
    let hosted = HostedPlugin::start_with_adapter("iceberg", move |actual_generated| {
        Arc::new(Observe {
            inner: actual_generated,
            seen: observe,
        })
    });
    (hosted, seen)
}
pub(crate) fn open_normal(
    hosted: &HostedPlugin,
    source: &CompleteSource,
    name: &str,
) -> (String, OpenDocumentResultV1) {
    let (id, terminal) = submit(hosted, source, name);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&id).unwrap().unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    document.validate().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(&id, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    (session, document)
}
pub(crate) fn released(hosted: &HostedPlugin, id: &str, source: &CompleteSource) {
    hosted
        .workbench
        .release_session_reference(id, SessionReferenceKind::File)
        .unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while source.descriptors() != 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        source.descriptors(),
        0,
        "real descriptor cleanup, not only reference ACK"
    );
}
pub(crate) fn accounts_retired(seen: &Seen) {
    for local in seen.local.lock().unwrap().iter() {
        let usage = local.account.usage();
        assert_eq!(
            (usage.reserved, usage.registrations, usage.fault),
            (0, 0, false)
        );
        assert!(
            local.task.upgrade().is_none(),
            "no actual local Task in result bytes"
        );
    }
    for query in seen.query.lock().unwrap().iter() {
        assert_eq!(query.account.reserved(), 0);
        assert!(!query.account.belongs_to(&query.job));
        assert!(
            query.task.upgrade().is_none(),
            "ordinary original Task retired before framing claim"
        );
        assert!(
            query.has_value_owner.is_none_or(|present| present),
            "every successful native binding supplies its canonical value hold"
        );
    }
}
pub(crate) fn body(n: usize) -> CompleteSource {
    super::ordinary_body(n)
}
fn scalar(batch: &RecordBatch, column: usize) -> i64 {
    batch
        .column(column)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .value(0)
}
#[test]
fn generated_ordinary_open_document_preview_and_registered_sql_share_one_captured_closure_and_retire_real_accounts()
 {
    let source = body(257); // Native256 boundary and true total514; not a reduced fixture.
    let (hosted, seen) = normal();
    let (session, document) = open_normal(&hosted, &source, "ordinary-generated-one-capture");
    assert_eq!(seen.opens.load(Ordering::SeqCst), 1);
    assert_eq!(document.overview.query_columns, ["id", "region"]);
    assert!(
        serde_json::to_string(&document)
            .unwrap()
            .contains("iceberg.preview")
    );
    assert_eq!(
        source.descriptors(),
        5,
        "same metadata3 + original data2 descriptors"
    );
    let preview = hosted
        .live_read(
            "iceberg.preview.v1",
            &session,
            serde_json::json!({"request":{},"offset":0,"limit":100}),
        )
        .unwrap();
    let (header, schema, batches) = decode_frame(&preview);
    assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
    assert_eq!(header["retainedRows"], 100);
    assert!(
        header["total"].is_null(),
        "a limited scan is not whole-population proof"
    );
    assert_eq!(schema.field(0).name(), "id");
    assert_eq!(schema.field(1).data_type(), &DataType::Utf8);
    let mut next = 0;
    for batch in batches {
        let ids = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        let text = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        for row in 0..batch.num_rows() {
            assert_eq!(ids.value(row), next);
            match next % 4 {
                0 => assert!(text.is_null(row)),
                1 => assert_eq!(text.value(row), ""),
                2 => assert_eq!(text.value(row), "元"),
                _ => assert_eq!(text.value(row), "east"),
            }
            next += 1;
        }
    }
    assert_eq!(next, 100);
    let totals = hosted.claim_function_query(
        "iceberg.query",
        &session,
        "SELECT COUNT(*) AS n, SUM(id) AS total_id, COUNT(region) AS nonnull FROM data",
    );
    let (_, _, batches) = decode_frame(&totals.frame);
    assert_eq!(
        (
            scalar(&batches[0], 0),
            scalar(&batches[0], 1),
            scalar(&batches[0], 2)
        ),
        (514, 65792, 384)
    );
    assert_eq!(totals.plan_phases().len(), 4);
    let projected = hosted.claim_function_query(
        "iceberg.query",
        &session,
        "SELECT region,id FROM data WHERE id >= 255 ORDER BY id,region LIMIT 3",
    );
    let (_, schema, batches) = decode_frame(&projected.frame);
    assert_eq!(
        (
            schema.field(0).name().as_str(),
            schema.field(1).name().as_str()
        ),
        ("region", "id")
    );
    assert_eq!(rows(&batches), 3);
    let values = batches
        .iter()
        .flat_map(|batch| {
            let text = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            let ids = batch
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            (0..batch.num_rows()).map(move |i| {
                (
                    if text.is_null(i) {
                        None
                    } else {
                        Some(text.value(i))
                    },
                    ids.value(i),
                )
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        [(Some("east"), 255), (Some("east"), 255), (None, 256)]
    );
    let zero =
        hosted.claim_function_query("iceberg.query", &session, "SELECT id FROM data LIMIT 0");
    assert_eq!(rows(&decode_frame(&zero.frame).2), 0);
    accounts_retired(&seen);
    assert_eq!(
        seen.opens.load(Ordering::SeqCst),
        1,
        "Preview/SQL never recapture Open"
    );
    released(&hosted, &session, &source);
    // Raw final encoded frames remain usable after source and execution owner
    // cleanup. They have the separate real result ledger, no Task/source P/W.
    assert_eq!(decode_frame(&preview).0["retainedRows"], 100);
    assert_eq!(scalar(&decode_frame(&totals.frame).2[0], 0), 514);
}
#[test]
fn generated_ordinary_missing_live_member_preserves_source_failure_without_json_fallback_and_recovers()
 {
    let source = body(2);
    std::fs::remove_file(source.root.join("data/part-0.parquet")).unwrap();
    let (hosted, seen) = normal();
    let (job, terminal) = submit(&hosted, &source, "ordinary-missing-live-member");
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("sourceTreeNotFound")
    );
    assert!(
        terminal.result.is_none(),
        "no JSON-only success after row capture"
    );
    assert!(hosted.workbench.fetch_result(&job).unwrap().is_none());
    assert_eq!(seen.opens.load(Ordering::SeqCst), 1);
    assert!(seen.local.lock().unwrap().is_empty());
    assert!(seen.query.lock().unwrap().is_empty());
    let until = Instant::now() + Duration::from_secs(5);
    while source.descriptors() != 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        source.descriptors(),
        0,
        "failed Open releases actual descriptors"
    );
    let fresh = body(2);
    let (session, _) = open_normal(&hosted, &fresh, "ordinary-missing-member-recovery");
    let count = hosted.claim_function_query("iceberg.query", &session, "SELECT COUNT(*) FROM data");
    assert_eq!(scalar(&decode_frame(&count.frame).2[0], 0), 4);
    accounts_retired(&seen);
    released(&hosted, &session, &fresh);
}
#[test]
fn generated_ordinary_required_source_change_refuses_preview_and_sql_then_same_host_recovers() {
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "ordinary-before-source-change");
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .open(source.root.join("data/part-0.parquet"))
        .unwrap()
        .write_all(&[1])
        .unwrap();
    let preview = hosted
        .live_read(
            "iceberg.preview.v1",
            &session,
            serde_json::json!({"request":{},"offset":0,"limit":100}),
        )
        .unwrap_err();
    assert_eq!(state(&preview), JobState::Failed);
    assert_eq!(failure_code(&preview).as_deref(), Some("sourceChanged"));
    let query =
        hosted.submit_function_query("iceberg.query", &session, "SELECT COUNT(*) FROM data");
    let terminal = hosted.wait_terminal(&query);
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    assert!(hosted.workbench.fetch_result(&query).unwrap().is_none());
    accounts_retired(&seen);
    released(&hosted, &session, &source);
    let fresh = body(257);
    let (recovered, _) = open_normal(&hosted, &fresh, "same-host-real-source-recovery");
    let frame =
        hosted.claim_function_query("iceberg.query", &recovered, "SELECT COUNT(*) FROM data");
    assert_eq!(scalar(&decode_frame(&frame.frame).2[0], 0), 514);
    let preview = hosted
        .live_read(
            "iceberg.preview.v1",
            &recovered,
            serde_json::json!({"request":{},"offset":256,"limit":3}),
        )
        .unwrap();
    assert_eq!(rows(&decode_frame(&preview).2), 3);
    accounts_retired(&seen);
    released(&hosted, &recovered, &fresh);
}
#[test]
fn generated_explicit_none_uses_true_empty_plan_and_undeclared_stays_metadata_without_row_descriptor_io()
 {
    for declaration in [
        Some(serde_json::Value::Null),
        Some(serde_json::json!(-1)),
        None,
    ] {
        let source = body(1);
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&std::fs::read(source.selected()).unwrap()).unwrap();
        if let Some(value) = &declaration {
            metadata["current-snapshot-id"] = value.clone();
        } else {
            metadata
                .as_object_mut()
                .unwrap()
                .remove("current-snapshot-id");
        }
        metadata["refs"] = serde_json::json!({});
        metadata["snapshot-log"] = serde_json::json!([]);
        metadata["snapshots"][0]["manifest-list"] =
            serde_json::json!("metadata/missing-historical-list.avro");
        std::fs::write(source.selected(), serde_json::to_vec(&metadata).unwrap()).unwrap();
        let (hosted, seen) = normal();
        let (session, document) = open_normal(&hosted, &source, "ordinary-real-empty-choice");
        assert_eq!(
            source.descriptors(),
            1,
            "no current list/manifest/data was read or held"
        );
        let has_rows = serde_json::to_string(&document)
            .unwrap()
            .contains("iceberg.preview");
        assert_eq!(has_rows, declaration.is_some());
        if declaration.is_some() {
            let query =
                hosted.claim_function_query("iceberg.query", &session, "SELECT COUNT(*) FROM data");
            assert_eq!(scalar(&decode_frame(&query.frame).2[0], 0), 0);
            let preview = hosted
                .live_read(
                    "iceberg.preview.v1",
                    &session,
                    serde_json::json!({"request":{},"offset":0,"limit":100}),
                )
                .unwrap();
            assert_eq!(rows(&decode_frame(&preview).2), 0);
        } else {
            let preview = hosted
                .live_read(
                    "iceberg.preview.v1",
                    &session,
                    serde_json::json!({"request":{},"offset":0,"limit":100}),
                )
                .unwrap_err();
            assert_eq!(
                failure_code(&preview).as_deref(),
                Some("icebergRowsUnavailable")
            );
            let query = hosted.submit_function_query(
                "iceberg.query",
                &session,
                "SELECT COUNT(*) FROM data",
            );
            assert_eq!(
                failure_code(&hosted.wait_terminal(&query)).as_deref(),
                Some("icebergRowsUnavailable")
            );
        }
        accounts_retired(&seen);
        released(&hosted, &session, &source);
    }
}

#[path = "physical_footer.rs"]
pub(crate) mod physical_footer;
