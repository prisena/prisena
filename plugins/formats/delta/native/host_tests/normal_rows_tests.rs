//! Parent-generated real bytes -> fresh child -> unchanged generated factory.
//! Observers only borrow actual accounts/Task; no test provider, callback,
//! constructor allowance, replacement source or execution policy is installed.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use datafusion::arrow::array::{Array, BinaryArray, BooleanArray, Int32Array, Int64Array};
use datafusion::arrow::record_batch::RecordBatch;
use prisena_core::{FormatJobTarget, PrivateFormatPayload};
use prisena_format_plugin_contract::{
    PlatformIdentity,
    grpc_wire::{JobState, OwnerReference},
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterPayload, AdapterResult, JobExecutionContext,
    LocalExecutionHandle, PayloadMemoryUsage, RetainedProjectionRequest,
};
use prisena_model::document::{Block, OpenDocumentResultV1};
use prisena_plugin_harness::{decode_frame, state};
use prisena_plugin_sdk::{
    adapter::{
        DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile, QueryTable,
        QueryTableRequest,
    },
    catalog::AdapterContribution,
};
use serde_json::json;

use super::fixtures::{Source, open_table};
use crate::host_query_tests::plugin_test_support::{HostedPlugin, rows};

fn parent(test: &str, case: &str) -> Option<PathBuf> {
    const KEY: &str = "PRISENA_NORMAL_DELTA_CHILD_ROOT";
    if let Some(root) = std::env::var_os(KEY) {
        return Some(PathBuf::from(root));
    }
    let source = Source::new();
    let root = source.root.join(case);
    fixture(&root, case);
    // A test's name in the harness has no crate prefix; `module_path!` does.
    let exact = test.split_once("::").expect("crate and module").1;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([exact, "--exact", "--nocapture"])
        .env(KEY, &root)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // The child must run this very test, not match nothing and pass.
    assert!(stdout.contains("test result: ok. 1 passed"), "{stdout}");
    None
}
fn fixture(root: &Path, case: &str) {
    super::ordinary_fixture::fixture(root, case);
}
#[derive(Default)]
struct Observations {
    local: Mutex<
        Vec<(
            LocalExecutionHandle,
            std::sync::Weak<datafusion::execution::TaskContext>,
        )>,
    >,
    query: Mutex<
        Vec<(
            prisena_format_worker_runtime::QueryMemoryAccount,
            std::sync::Weak<datafusion::execution::TaskContext>,
        )>,
    >,
    pause: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
    preview_payload: Mutex<Option<mpsc::Sender<AdapterPayload>>>,
    payload_usage: Mutex<Option<mpsc::Sender<PayloadMemoryUsage>>>,
}
struct Observe {
    inner: Arc<dyn DefaultFormatAdapter>,
    observations: Arc<Observations>,
}
impl DefaultFormatAdapter for Observe {
    fn contribution(&self, p: &PlatformIdentity) -> AdapterContribution {
        self.inner.contribution(p)
    }
    fn execute(
        &self,
        j: AdapterJob,
        c: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(j, c)
    }
    fn project_retained(
        &self,
        r: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        if let Some(observer) = self.observations.payload_usage.lock().unwrap().take() {
            observer
                .send(r.memory.as_ref().unwrap().memory_usage())
                .unwrap();
        }
        self.inner.project_retained(r)
    }
    fn local_live_read_profile(&self, key: &str) -> Option<LocalLiveReadProfile> {
        self.inner.local_live_read_profile(key)
    }
    fn execute_local_live_read(
        &self,
        j: AdapterJob,
        c: JobExecutionContext,
        a: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        assert_eq!(j.operation_key, "delta.preview.v1");
        assert_eq!(a.task_context.session_config().batch_size(), 8192);
        assert_eq!(a.task_context.session_config().target_partitions(), 1);
        let handle = j.local_execution.as_ref().unwrap();
        assert!(handle.belongs_to(&j.job_id, &j.worker_group_id, &j.process_epoch));
        self.observations
            .local
            .lock()
            .unwrap()
            .push((handle.clone(), Arc::downgrade(a.task_context)));
        let pause = self.observations.pause.lock().unwrap().take();
        if let Some((entered, released)) = pause {
            entered.send(()).unwrap();
            released.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        let result = self.inner.execute_local_live_read(j, c, a)?;
        if let Some(observer) = self.observations.preview_payload.lock().unwrap().take() {
            observer.send(result.private_result.clone()).unwrap();
        }
        Ok(result)
    }
    fn table_provider(
        &self,
        id: &str,
        r: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        assert_eq!(r.task_context.session_config().batch_size(), 8192);
        let actual = r.query_job.as_ref().unwrap();
        actual.validate(r.task_context, &r.context).unwrap();
        assert_eq!(actual.session_id(), id);
        self.observations
            .query
            .lock()
            .unwrap()
            .push((actual.account().clone(), Arc::downgrade(r.task_context)));
        let table = self.inner.table_provider(id, r)?;
        assert!(table.guard.retained_value_owner().is_some());
        Ok(table)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id)
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner)
    }
}
fn hosted() -> (HostedPlugin, Arc<Observations>) {
    let observations = Arc::new(Observations::default());
    let o = observations.clone();
    (
        HostedPlugin::start_with_adapter("delta", move |inner| {
            Arc::new(Observe {
                inner,
                observations: o,
            })
        }),
        observations,
    )
}
fn zero(o: &Observations) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let local = o.local.lock().unwrap();
        let query = o.query.lock().unwrap();
        let done = local.iter().all(|(a, t)| {
            a.usage().reserved == 0
                && a.usage().registrations == 0
                && !a.usage().fault
                && t.upgrade().is_none()
        }) && query
            .iter()
            .all(|(a, t)| a.reserved() == 0 && t.upgrade().is_none());
        drop(query);
        drop(local);
        if done {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "actual original account/Task did not drain"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn open_normal(h: &HostedPlugin, root: &Path, id: &str) -> (String, OpenDocumentResultV1) {
    let (session, bytes) = open_table(h, root, id, b"{}").unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    document.validate().unwrap();
    (session, document)
}
fn preview(h: &HostedPlugin, session: &str, offset: u64, limit: u64) -> Vec<u8> {
    h.live_read(
        "delta.preview.v1",
        session,
        json!({"request":{},"offset":offset,"limit":limit}),
    )
    .unwrap()
}
fn values(batches: &[RecordBatch], column: usize) -> Vec<i64> {
    batches
        .iter()
        .flat_map(|b| {
            let a = b
                .column(column)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            (0..a.len()).map(|n| a.value(n)).collect::<Vec<_>>()
        })
        .collect()
}
fn release(h: &HostedPlugin, session: &str, root: &Path) {
    assert!(
        h.workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if super::row_source_tests::source_descriptor_count::<64>(root) == 0 {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn delta_normal_generated_document_preview_sql_default_bounds_and_retained_run() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::delta_normal_generated_document_preview_sql_default_bounds_and_retained_run"
        ),
        "normal",
    ) else {
        return;
    };
    let (h, o) = hosted();
    let (session, document) = open_normal(&h, &root, "normal-source");
    assert!(
        document
            .overview
            .source_revision
            .starts_with("rev·delta-held-source-v1·")
    );
    assert_eq!(
        document.overview.query_columns,
        ["id", "label", "payload", "enabled", "narrow", "region"]
    );
    assert_eq!(
        document
            .overview
            .query_tables
            .iter()
            .map(|table| table.name.as_str())
            .collect::<Vec<_>>(),
        ["files", "tombstones", "history"]
    );
    assert!(
        document.document.pages[0].blocks.iter().any(
            |b| matches!(b,Block::Rows{operation,..}if operation.function_id=="delta.preview")
        )
    );
    for (offset, limit) in [
        (0, 100),
        (99, 3),
        (600, 100),
        (601, 1),
        (9_007_199_254_740_991, 1),
    ] {
        let frame = preview(&h, &session, offset, limit);
        let (header, _, batches) = decode_frame(&frame);
        assert_eq!(header["offset"], offset);
        assert!(header["total"].is_null());
        let end = offset.saturating_add(limit).min(601);
        let expected = if offset >= 601 {
            vec![]
        } else {
            (offset as i64..end as i64).collect()
        };
        assert_eq!(values(&batches, 0), expected);
        zero(&o);
    }
    let (_, _, batches) = decode_frame(&preview(&h, &session, 0, 6));
    // The landing page's Rows block named these very columns before the read,
    // each of the kind Preview reads it as (D23).
    let hint = document.document.pages[0]
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Rows { columns_hint, .. } => columns_hint.as_ref(),
            _ => None,
        })
        .expect("the landing Rows block hints its columns");
    assert_eq!(
        hint.iter()
            .map(|column| (column.id.clone(), column.kind))
            .collect::<Vec<_>>(),
        batches[0]
            .schema()
            .fields()
            .iter()
            .map(|field| (
                field.name().clone(),
                prisena_plugin_sdk::document_support::hint_kind(
                    prisena_model::DataTypeFamily::of_arrow(field.data_type())
                )
            ))
            .collect::<Vec<_>>()
    );
    let first = &batches[0];
    let binary = first
        .column(2)
        .as_any()
        .downcast_ref::<BinaryArray>()
        .unwrap();
    assert!(binary.is_null(0));
    assert_eq!(binary.value(1), 1i64.to_le_bytes());
    assert_eq!(binary.value(3), vec![0xab; 4096]);
    let enabled = first
        .column(3)
        .as_any()
        .downcast_ref::<BooleanArray>()
        .unwrap();
    assert!(enabled.value(0));
    assert!(!enabled.value(1));
    let narrow = first
        .column(4)
        .as_any()
        .downcast_ref::<Int32Array>()
        .unwrap();
    assert_eq!(narrow.value(5), 5);
    drop(batches);
    zero(&o);
    for limit in [0, 101] {
        assert!(
            h.live_read(
                "delta.preview.v1",
                &session,
                json!({"request":{},"offset":0,"limit":limit})
            )
            .is_err()
        );
        zero(&o);
    }
    let aggregate = h.function_query(
        "delta.query",
        &session,
        "SELECT COUNT(*) AS n, SUM(id) AS total FROM data",
    );
    let (_, _, batches) = decode_frame(&aggregate);
    assert_eq!(values(&batches, 0), [601]);
    assert_eq!(values(&batches, 1), [600 * 601 / 2]);
    drop(batches);
    zero(&o);
    let frame = h.function_query(
        "delta.query",
        &session,
        "SELECT id, region FROM data WHERE region = 'east' ORDER BY id",
    );
    let (header, _, batches) = decode_frame(&frame);
    assert_eq!(rows(&batches), 500);
    assert_eq!(header["coverage"]["retainedRows"], 500);
    assert_eq!(values(&batches, 0), (0..500).collect::<Vec<_>>());
    drop(batches);
    zero(&o);
    let bad = h.submit_function_query("delta.query", &session, "DELETE FROM data");
    let terminal = h.wait_terminal(&bad);
    assert_eq!(state(&terminal), JobState::Failed);
    assert!(terminal.result.is_none());
    assert!(h.connection.is_live());
    zero(&o);
    // Keep a real acknowledged Run's frame/evidence bytes after closing File.
    let retained = h.claim_function_query(
        "delta.query",
        &session,
        "SELECT id FROM data ORDER BY id LIMIT 3",
    );
    zero(&o);
    release(&h, &session, &root);
    let (_, _, batches) = decode_frame(&retained.frame);
    assert_eq!(values(&batches, 0), [0, 1, 2]);
    assert!(!retained.segment.is_empty());
    zero(&o);
}
#[test]
fn delta_normal_revision_refuses_old_session_and_new_open_recovers() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::delta_normal_revision_refuses_old_session_and_new_open_recovers"
        ),
        "revision",
    ) else {
        return;
    };
    let (h, o) = hosted();
    let (session, old) = open_normal(&h, &root, "revision-old");
    preview(&h, &session, 0, 1);
    zero(&o);
    let data = root.join("part.parquet");
    let old_time = File::open(&data)
        .unwrap()
        .metadata()
        .unwrap()
        .modified()
        .unwrap();
    File::options()
        .write(true)
        .open(&data)
        .unwrap()
        .set_modified(old_time + Duration::from_secs(1))
        .unwrap();
    let failed = h
        .live_read(
            "delta.preview.v1",
            &session,
            json!({"request":{},"offset":0,"limit":1}),
        )
        .unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
    zero(&o);
    let query = h.submit_function_query("delta.query", &session, "SELECT COUNT(*) FROM data");
    let failed = h.wait_terminal(&query);
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
    zero(&o);
    release(&h, &session, &root);
    let (session, new) = open_normal(&h, &root, "revision-new");
    assert_ne!(old.overview.source_revision, new.overview.source_revision);
    let (_, _, batches) = decode_frame(&preview(&h, &session, 600, 1));
    assert_eq!(values(&batches, 0), [600]);
    zero(&o);
    release(&h, &session, &root);
    let (session, previous) = open_normal(&h, &root, "log-old");
    let log = root.join("_delta_log/00000000000000000000.json");
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        file.write_all(b"{\"commitInfo\":{\"operation\":\"WRITE\"}}\n")
            .unwrap();
        file.sync_all().unwrap();
    }
    let failed = h
        .live_read(
            "delta.preview.v1",
            &session,
            json!({"request":{},"offset":0,"limit":1}),
        )
        .unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
    zero(&o);
    release(&h, &session, &root);
    let (session, current) = open_normal(&h, &root, "log-new");
    assert_ne!(
        previous.overview.source_revision,
        current.overview.source_revision
    );
    let (_, _, batches) = decode_frame(&preview(&h, &session, 0, 1));
    assert_eq!(values(&batches, 0), [0]);
    zero(&o);
    release(&h, &session, &root);
}
#[test]
fn delta_normal_unsupported_and_over_add_cap_keep_metadata_without_data_authority() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::delta_normal_unsupported_and_over_add_cap_keep_metadata_without_data_authority"
        ),
        "unsupported",
    ) else {
        return;
    };
    let (h, o) = hosted();
    let (session, document) = open_normal(&h, &root, "unsupported-open");
    assert!(document.overview.query_columns.is_empty());
    // Refused rows keep no Query, so no metadata table either (ADR-0234).
    assert!(document.overview.query_tables.is_empty());
    assert!(
        !document
            .document
            .pages
            .iter()
            .flat_map(|p| &p.blocks)
            .any(|b| matches!(b, Block::Rows { .. }))
    );
    // The refusal leads the Open's caveats, which the landing page states as
    // the Open Attempt's, and its Rows card says why (D19).
    let [withheld, frozen] = document.overview.warnings.as_slice() else {
        panic!("two caveats: {:?}", document.overview.warnings)
    };
    assert!(withheld.starts_with("Preview and Query are unavailable: "));
    assert!(
        frozen.starts_with("Frozen at Version ")
            && frozen.ends_with("; later commits need a new Open.")
    );
    let landing = &document.document.pages[0];
    assert!(landing.blocks.iter().any(|b| matches!(b,
        Block::Warnings { items, scope, .. }
            if *items == document.overview.warnings && scope.as_deref() == Some("Open Attempt"))));
    assert!(landing.blocks.iter().any(|b| matches!(b,
        Block::KeyValues { title: Some(title), rows, .. }
            if title == "Rows" && rows.iter().any(|row| row.label == "Preview and Query"
                && matches!(row.value, prisena_model::document::Value::Absent { .. })))));
    assert_eq!(
        super::row_source_tests::source_descriptor_count::<64>(&root.join("part.parquet")),
        0
    );
    assert!(
        h.live_read(
            "delta.preview.v1",
            &session,
            json!({"request":{},"offset":0,"limit":1})
        )
        .is_err()
    );
    zero(&o);
    let query = h.submit_function_query("delta.query", &session, "SELECT COUNT(*) FROM files");
    let failed = h.wait_terminal(&query);
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
    zero(&o);
    release(&h, &session, &root);
    let over = root.join("over-add-cap");
    let (session, document) = open_normal(&h, &over, "over-add-cap-open");
    assert!(document.overview.query_columns.is_empty());
    assert!(document.overview.query_tables.is_empty());
    for n in 0..17 {
        let path = if n == 0 {
            "part.parquet".into()
        } else {
            format!("part-{n}.parquet")
        };
        assert_eq!(
            super::row_source_tests::source_descriptor_count::<64>(&over.join(path)),
            0
        );
    }
    release(&h, &session, &over);
}
#[test]
fn delta_normal_cancel_actual_live_job_drains_and_worker_recovers() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::delta_normal_cancel_actual_live_job_drains_and_worker_recovers"
        ),
        "cancel",
    ) else {
        return;
    };
    let (h, o) = hosted();
    let (session, _) = open_normal(&h, &root, "cancel-source");
    let (tx, rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *o.pause.lock().unwrap() = Some((tx, release_rx));
    let id = h
        .workbench
        .submit_job(
            "delta.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session.clone(),
            },
            PrivateFormatPayload::new(
                serde_json::to_vec(&json!({"request":{},"offset":0,"limit":100})).unwrap(),
            )
            .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    rx.recv_timeout(Duration::from_secs(30)).unwrap();
    h.workbench.cancel_job(&id).unwrap();
    release_tx.send(()).unwrap();
    let terminal = h.wait_terminal(&id);
    assert_eq!(state(&terminal), JobState::Canceled);
    assert!(terminal.result.is_none());
    zero(&o);
    let (_, _, batches) = decode_frame(&preview(&h, &session, 0, 2));
    assert_eq!(values(&batches, 0), [0, 1]);
    zero(&o);
    release(&h, &session, &root);
}

#[test]
fn delta_normal_real_decoder_error_and_missing_active_member_never_fallback_then_recover() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::delta_normal_real_decoder_error_and_missing_active_member_never_fallback_then_recover"
        ),
        "physical-error",
    ) else {
        return;
    };
    let (h, o) = hosted();
    let data = root.join("part.parquet");
    let original = std::fs::read(&data).unwrap();
    let mut broken = original.clone();
    let n = broken.len();
    broken[n - 4..].copy_from_slice(b"FAIL");
    std::fs::write(&data, &broken).unwrap();
    let (session, document) = open_normal(&h, &root, "bad-footer-open");
    assert!(!document.overview.query_columns.is_empty());
    let failed = h
        .live_read(
            "delta.preview.v1",
            &session,
            json!({"request":{},"offset":0,"limit":1}),
        )
        .unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
    assert!(h.connection.is_live());
    zero(&o);
    release(&h, &session, &root);
    std::fs::write(&data, &original).unwrap();
    let (session, _) = open_normal(&h, &root, "decoder-recovery");
    assert_eq!(
        values(&decode_frame(&preview(&h, &session, 0, 1)).2, 0),
        [0]
    );
    zero(&o);
    release(&h, &session, &root);
    std::fs::remove_file(&data).unwrap();
    let failure = open_table(&h, &root, "missing-active-member", b"{}").unwrap_err();
    assert_eq!(state(&failure), JobState::Failed);
    assert!(failure.result.is_none());
    assert_eq!(
        super::row_source_tests::source_descriptor_count::<64>(&root),
        0
    );
    std::fs::write(&data, &original).unwrap();
    let (session, _) = open_normal(&h, &root, "missing-recovery");
    preview(&h, &session, 0, 1);
    zero(&o);
    release(&h, &session, &root);
}
#[path = "metadata_table_tests.rs"]
mod metadata_table_tests;
#[path = "preview_pilot_tests.rs"]
mod preview_pilot_tests;
#[path = "query_pilot_tests.rs"]
mod query_pilot_tests;
