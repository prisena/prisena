//! Actual runtime-minted Hudi local Some callbacks. Test observation only;
//! no replacement Task/runtime, source grant, payment or production interface.
use std::fs::File;
use std::sync::{Arc, Mutex, Weak};

use datafusion::execution::{TaskContext, memory_pool::MemoryPool};
use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
use prisena_core::{
    FormatJobTarget, LocalSourceSelection, PrivateFormatPayload, SessionReferenceKind,
};
use prisena_format_plugin_contract::{
    PlatformIdentity, WorkerJobSettingsV1, WorkerOpenReadPolicyV1,
    grpc_wire::{JobSnapshot, JobState, OwnerReference},
    worker_policy_revision_v1,
};
use prisena_format_plugin_host::FrozenHostJobPolicy;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionHandle,
    RetainedProjectionRequest,
};
use prisena_model::document::{DocumentRowsHeaderV1, OpenDocumentResultV1};
use prisena_plugin_harness::{decode_frame, state};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile, QueryBinding, QueryTable,
    QueryTableRequest,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, claim, failure_code, rows};

use super::cow_fixture::HudiFixture;

struct Seen {
    account: LocalExecutionHandle,
    task: Weak<TaskContext>,
    pool: Weak<dyn MemoryPool>,
    runtime_id: tokio::runtime::Id,
    job: String,
    worker: String,
    epoch: String,
    policy_revision: String,
}
struct Trace(Mutex<[Option<Seen>; 4]>);
impl Trace {
    fn new() -> Self {
        Self(Mutex::new(std::array::from_fn(|_| None)))
    }
    fn record(&self, job: &AdapterJob, actual: &LocalLiveReadContext<'_>) {
        assert_eq!(job.operation_key, "hudi.preview.v1");
        let account = job
            .local_execution
            .as_ref()
            .expect("real runtime-minted Some account");
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        assert!(
            job.query_memory.is_none()
                && job.query_settings.is_none()
                && job.query_resources.is_none()
        );
        let observation = Seen {
            account: account.clone(),
            task: Arc::downgrade(actual.task_context),
            pool: Arc::downgrade(actual.task_context.memory_pool()),
            runtime_id: actual.runtime.handle().id(),
            job: job.job_id.clone(),
            worker: job.worker_group_id.clone(),
            epoch: job.process_epoch.clone(),
            policy_revision: job.policy_revision.clone(),
        };
        let mut slots = self.0.lock().unwrap();
        assert!(
            slots.iter().flatten().all(|prior| {
                prior.job != observation.job && prior.policy_revision != observation.policy_revision
            }),
            "four distinct actual Worker Jobs and submitted policy revisions"
        );
        let slot = slots
            .iter_mut()
            .find(|slot| slot.is_none())
            .expect("four actual Preview callbacks");
        *slot = Some(observation);
        // No observation lock or borrowed context escapes into the callback.
    }
    fn after_terminal(&self, count: usize, host_job: &str, terminal: &JobSnapshot) {
        assert_eq!(
            terminal.job.as_ref().and_then(|job| job.job_id.as_deref()),
            Some(host_job),
            "Workbench snapshots name the submitted Host handle"
        );
        {
            let slots = self.0.lock().unwrap();
            let seen = slots[count - 1]
                .as_ref()
                .expect("actual local callback ran");
            // Host rewrites snapshot.job to its opaque handle. The unique
            // submitted policy revision survives in both AdapterJob and every
            // terminal snapshot, including a failed Job with no result.
            assert_eq!(
                seen.policy_revision,
                worker_policy_revision_v1(u64::try_from(count).unwrap()),
                "the callback belongs to this exact submitted Preview"
            );
            assert_eq!(
                terminal.job_policy_revision.as_deref(),
                Some(seen.policy_revision.as_str()),
                "the observed account is from THIS terminal Job"
            );
            if let Some(result) = &terminal.result {
                assert_eq!(
                    result.job.as_ref().and_then(|job| job.job_id.as_deref()),
                    Some(seen.job.as_str()),
                    "result references preserve the actual Worker Job ID"
                );
            }
        }
        self.retired(count);
    }
    fn retired(&self, count: usize) {
        let slots = self.0.lock().unwrap();
        assert_eq!(slots.iter().filter(|slot| slot.is_some()).count(), count);
        for seen in slots.iter().flatten() {
            assert!(
                seen.account
                    .belongs_to(&seen.job, &seen.worker, &seen.epoch)
            );
            let usage = seen.account.usage();
            assert!(
                usage.peak > 0,
                "the actual account observed real funded work"
            );
            assert_eq!(
                (usage.reserved, usage.registrations),
                (0, 0),
                "job {} runtime {:?}",
                seen.job,
                seen.runtime_id
            );
            assert!(
                !usage.fault && !usage.overcommitted,
                "job {} runtime {:?}",
                seen.job,
                seen.runtime_id
            );
            assert!(
                seen.task.upgrade().is_none(),
                "actual Task survived terminal for job {}",
                seen.job
            );
            assert!(
                seen.pool.upgrade().is_none(),
                "actual pool survived terminal for job {}",
                seen.job
            );
        }
    }
}

// The inner value is the ordinary compiled prisena_plugin_hudi::create result.
// Every interface forwards unchanged; only the local entry records borrowed
// identities and an account handle which owns neither Task nor memory pool.
struct Observed {
    inner: Arc<dyn DefaultFormatAdapter>,
    trace: Arc<Trace>,
}
impl DefaultFormatAdapter for Observed {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.inner.local_live_read_profile(operation)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.trace.record(&job, &actual);
        self.inner.execute_local_live_read(job, context, actual)
    }
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }
    fn table_provider(
        &self,
        id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        self.inner.table_provider(id, request)
    }
    fn query_binding(
        &self,
        id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryBinding, AdapterFailure> {
        self.inner.query_binding(id, request)
    }
    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}
fn open_fixture(hosted: &HostedPlugin, fixture: &HudiFixture, id: &str) -> String {
    hosted
        .workbench
        .accept_local_source(
            "hudi.open.v1",
            id,
            LocalSourceSelection::TableRoot(&fixture.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "hudi.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: id.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let (open, receipt) = claim(hosted, &job, |result| {
        let open: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
        open.validate().unwrap();
        assert!(
            open.overview
                .source_revision
                .starts_with("hudi-cow-recipe-sha256:")
        );
        open
    });
    assert_eq!(open.overview.source_name, "v6_nonpartitioned");
    receipt.attachment.unwrap().session_handle
}
fn submit_preview(hosted: &HostedPlugin, session: &str, offset: u64, index: usize) -> String {
    let revision = u64::try_from(index).unwrap();
    // The Host only prepares acknowledged revisions. Change the revision,
    // retaining every default setting and resource limit.
    hosted
        .connection
        .apply_worker_job_settings(revision, WorkerJobSettingsV1::default())
        .unwrap();
    hosted
        .workbench
        .submit_job(
            "hudi.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session.into(),
            },
            PrivateFormatPayload::new(
                serde_json::to_vec(&json!({"request":{},"offset":offset,"limit":2})).unwrap(),
            )
            .unwrap(),
            // Same real policy values; each Preview has a distinct transported
            // revision so failed terminals also correlate to their callback.
            FrozenHostJobPolicy::new(
                revision,
                WorkerJobSettingsV1::default(),
                WorkerOpenReadPolicyV1::default(),
            )
            .unwrap(),
        )
        .unwrap()
}
fn succeeded_preview(
    hosted: &HostedPlugin,
    trace: &Trace,
    session: &str,
    offset: u64,
    index: usize,
    expected_rows: u64,
) {
    let job = submit_preview(hosted, session, offset, index);
    let terminal = hosted.wait_terminal(&job);
    // Observe immediately after the actual terminal, before fetch/ack can hide
    // a late release. No arbitrary polling or fresh replacement account is used.
    trace.after_terminal(index, &job, &terminal);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let (_, receipt) = claim(hosted, &job, |result| {
        let (header, schema, batches) = decode_frame(&result.private_result);
        let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
        header.validate().unwrap();
        assert_eq!(
            (
                header.offset,
                header.limit,
                header.total,
                header.retained_rows
            ),
            (offset, 2, None, expected_rows)
        );
        assert!(schema.index_of("_hoodie_record_key").is_ok());
        assert_eq!(rows(&batches), expected_rows as usize);
    });
    assert!(receipt.attachment.is_none());
    assert!(hosted.connection.is_live());
}
fn corrupt_data_headers(fixture: &HudiFixture) {
    // Only this trusted fixed441520-byte original fixture is inspected by the
    // published stock metadata reader. No parser/reader is injected natively.
    let paths = std::fs::read_dir(&fixture.root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "parquet")
        })
        .collect::<Vec<_>>();
    let [selected] = paths.as_slice() else {
        panic!("one trusted selected physical member")
    };
    let original = include_bytes!(
        "../../../../../crates/prisena-parquet-admission/checks/hudi_v6/testdata/v6_nonpartitioned-1-0.parquet"
    );
    assert_eq!(
        std::fs::metadata(selected).unwrap().len(),
        original.len() as u64
    );
    let reader = SerializedFileReader::new(File::open(selected).unwrap()).unwrap();
    let footer_len = u32::from_le_bytes(
        original[original.len() - 8..original.len() - 4]
            .try_into()
            .unwrap(),
    ) as usize;
    let footer = original.len().checked_sub(8 + footer_len).unwrap();
    let mut damaged = original.to_vec();
    let mut changed = false;
    for group in reader.metadata().row_groups() {
        for column in group.columns() {
            let offset = usize::try_from(column.data_page_offset()).unwrap();
            assert!((4..footer).contains(&offset) && original[offset] != 0);
            damaged[offset] = 0;
            changed = true;
        }
    }
    drop(reader);
    assert!(changed);
    assert_eq!(&damaged[footer..], &original[footer..]);
    std::fs::write(selected, damaged).unwrap();
}

#[test]
fn hudi_some_callbacks_retire_accounts_tasks_and_pools_on_success_empty_and_checked_error() {
    let healthy = HudiFixture::new();
    let bad = HudiFixture::new();
    corrupt_data_headers(&bad);
    let trace = Arc::new(Trace::new());
    let observed = trace.clone();
    let hosted = HostedPlugin::start_with_adapter("hudi", move |inner| {
        Arc::new(Observed {
            inner,
            trace: observed,
        })
    });
    let connection = Arc::as_ptr(&hosted.connection);
    let session = open_fixture(&hosted, &healthy, "some-healthy");
    succeeded_preview(&hosted, &trace, &session, 0, 1, 2);
    succeeded_preview(&hosted, &trace, &session, 10_000, 2, 0);
    let malformed = open_fixture(&hosted, &bad, "some-bad-pages");
    let job = submit_preview(&hosted, &malformed, 0, 3);
    let failed = hosted.wait_terminal(&job);
    trace.after_terminal(3, &job, &failed);
    assert_eq!(state(&failed), JobState::Failed, "{failed:?}");
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("hudiMalformedPhysical"),
        "{failed:?}"
    );
    assert!(failed.result.is_none());
    assert!(hosted.workbench.fetch_result(&job).unwrap().is_none());
    let worker = hosted.workbench.job_worker(&job).unwrap();
    assert_eq!(hosted.workbench.forget_settled_jobs(&worker).unwrap(), 1);
    assert!(
        hosted
            .workbench
            .release_session_reference(&malformed, SessionReferenceKind::File)
            .unwrap()
    );
    assert!(hosted.connection.is_live());
    assert_eq!(Arc::as_ptr(&hosted.connection), connection);
    succeeded_preview(&hosted, &trace, &session, 0, 4, 2);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap()
    );
    let ownership = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            ownership.sessions,
            ownership.jobs,
            ownership.fetched_result_count,
            ownership.fetched_result_bytes
        ),
        (0, 0, 0, 0)
    );
    trace.retired(4);
}
