//! Actual submitted ordinary Job cancellation after the first decoded batch.
//! Caller-paid observation keeps only Weak values and an alias of its original
//! scheduler account; it creates no second Task, pool, account or Row authority.
use super::*;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, QueryMemoryAccount,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, QueryResultOwner, QueryTable, QueryTableRequest,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};

struct Observation {
    job: String,
    account: QueryMemoryAccount,
    task: Weak<datafusion::execution::TaskContext>,
    schema: Weak<datafusion::arrow::datatypes::Schema>,
    owner: Weak<dyn QueryResultOwner>,
}
#[derive(Default)]
struct PausedBatch {
    entered: AtomicBool,
    released: AtomicBool,
    once: AtomicBool,
    observed: Mutex<Vec<Observation>>,
}
struct ReleaseOnExit(Arc<PausedBatch>);
impl Drop for ReleaseOnExit {
    fn drop(&mut self) {
        self.0.released.store(true, Ordering::Release);
    }
}
struct ObserveQueries {
    inner: Arc<dyn DefaultFormatAdapter>,
    pause: Arc<PausedBatch>,
}
impl DefaultFormatAdapter for ObserveQueries {
    fn contribution(
        &self,
        p: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> AdapterContribution {
        self.inner.contribution(p)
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
        let witness = request.query_job.as_ref().unwrap();
        witness
            .validate(request.task_context, &request.context)
            .unwrap();
        assert_eq!(
            request.task_context.session_config().batch_size(),
            ORDINARY_FIXTURE_BATCH_ROWS as usize
        );
        assert_eq!(request.task_context.session_config().target_partitions(), 1);
        let job = witness.job_id().to_owned();
        let account = witness.account().clone(); // same ledger/account, not open()
        let task = Arc::downgrade(request.task_context);
        let table = self.inner.table_provider(id, request)?;
        let schema = Arc::downgrade(&table.provider.schema());
        let owner = table
            .guard
            .result_owner()
            .expect("existing prepaid native result token");
        self.pause.observed.lock().unwrap().push(Observation {
            job,
            account,
            task,
            schema,
            owner: Arc::downgrade(&owner),
        });
        drop(owner);
        Ok(table)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner);
    }
}

#[test]
fn actual_delta_submitted_query_cancel_joins_source_releases_value_payment_then_recovers() {
    // Keep process-wide legacy diagnostics fixtures isolated. Both real Jobs
    // below still share this one Host/File Session/Worker and actual settings.
    const CHILD: &str = "PRISENA_ORDINARY_DELTA_CANCEL_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_delta_submitted_query_cancel_joins_source_releases_value_payment_then_recovers"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "cancel child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("test result: ok. 1 passed; 0 failed; 0 ignored;"),
            "the exact cancellation child must execute one test: {stdout}"
        );
        eprintln!(
            "ordinary cancellation child stdout={} stderr={}",
            stdout,
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let source = Source::new();
    let root = range_fixture(&source);
    run_cancel_source(root, 5, &[]);
}
fn run_cancel_source(
    root: std::path::PathBuf,
    recovery_first: i64,
    extra_required: &[std::path::PathBuf],
) {
    let path = root.join("part.parquet");
    let pause = Arc::new(PausedBatch {
        once: AtomicBool::new(true),
        ..Default::default()
    });
    let callback_state = pause.clone();
    let hook: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if callback_state.once.swap(false, Ordering::AcqRel) {
            callback_state.entered.store(true, Ordering::Release);
            let deadline = Instant::now() + Duration::from_secs(10);
            while !callback_state.released.load(Ordering::Acquire) {
                assert!(
                    Instant::now() < deadline,
                    "test did not release real decoded-batch checkpoint"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    });
    let inner = ordinary_query_probe::create_with_batch_checkpoint_hook(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
        ordinary_query_probe::FixtureBudget {
            planning_bytes: 48 * 1024 * 1024,
            native_preparation_bytes: 8 * 1024 * 1024,
            source_reads: QueryReadLimits {
                metadata_bytes: 4 * 1024 * 1024,
                data_bytes: 8 * 1024 * 1024,
                total_bytes: 12 * 1024 * 1024,
            },
        },
        hook,
    );
    let adapter: Arc<dyn DefaultFormatAdapter> = Arc::new(ObserveQueries {
        inner,
        pause: pause.clone(),
    });
    let assembly = crate::adapter::assemble_worker(
        &native_platform(),
        adapter,
        Some(&ordinary_query_probe::MANIFEST),
    )
    .unwrap();
    let hosted = HostedPlugin::serve(
        "delta",
        ordinary_query_probe::MANIFEST.provider_id(),
        assembly,
        None,
    );
    let _release = ReleaseOnExit(pause.clone()); // drops before HostedPlugin on failure
    let (session, _) = open_table(&hosted, &root, "ordinary-cancel-open", b"{}").unwrap();
    let job = submit_ordinary_query_at_minimum(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while !pause.entered.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "submitted Query never reached real decoded row batch"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    {
        let observations = pause.observed.lock().unwrap();
        assert_eq!(observations.len(), 1);
        let actual = &observations[0];
        assert!(actual.account.belongs_to(&actual.job));
        assert!(actual.account.reserved() > 0);
        assert!(actual.task.upgrade().is_some());
        assert!(actual.schema.upgrade().is_some());
        assert!(actual.owner.upgrade().is_some());
    }
    hosted.workbench.cancel_job(&job).unwrap();
    let waiting = hosted.workbench.poll_job(&job).unwrap().unwrap();
    assert!(
        matches!(state(&waiting), JobState::Running | JobState::Canceling),
        "terminal must await real source cleanup: {waiting:?}"
    );
    pause.released.store(true, Ordering::Release);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    {
        let observations = pause.observed.lock().unwrap();
        let actual = &observations[0];
        assert_eq!(actual.account.reserved(), 0);
        assert!(!actual.account.belongs_to(&actual.job));
        assert!(actual.task.upgrade().is_none());
        assert!(actual.schema.upgrade().is_none());
        assert!(actual.owner.upgrade().is_none());
    }
    for path in std::iter::once(&path).chain(extra_required) {
        assert_eq!(source_descriptor_count::<8>(path), 1);
    }
    assert!(hosted.connection.is_live());
    let recovered = claim_ordinary_query_at_minimum(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT value FROM data LIMIT 7 OFFSET 5",
    );
    let (_, _, batches) = decode_frame(&recovered.frame);
    assert_eq!(rows(&batches), 7);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0),
        recovery_first
    );
    drop(batches);
    drop(recovered);
    {
        let observations = pause.observed.lock().unwrap();
        assert_eq!(observations.len(), 2);
        for actual in observations.iter() {
            assert_eq!(actual.account.reserved(), 0);
            assert!(!actual.account.belongs_to(&actual.job));
            assert!(actual.task.upgrade().is_none());
            assert!(actual.schema.upgrade().is_none());
            assert!(actual.owner.upgrade().is_none());
        }
    }
    assert!(hosted.connection.is_live());
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    for path in std::iter::once(&path).chain(extra_required) {
        wait_source_closed(path);
    }
    assert!(hosted.connection.is_live());
}

#[test]
fn actual_delta_submitted_dv_query_cancel_joins_original_mask_and_recovers() {
    const CHILD: &str = "PRISENA_ORDINARY_DELTA_DV_CANCEL_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_delta_submitted_dv_query_cancel_joins_original_mask_and_recovers"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "DV cancellation child failed: {stdout}\n{stderr}"
        );
        assert!(
            stdout.contains("test result: ok. 1 passed; 0 failed; 0 ignored;"),
            "{stdout}"
        );
        eprintln!("DV cancellation child stdout={stdout} stderr={stderr}");
        return;
    }
    use crate::host_query_tests::delta_dv_fixtures as dv;
    let source = Source::new();
    let root = range_fixture(&source);
    let raw = dv::payload(dv::Kind::Array);
    let vector = dv::install(&root, &raw, 3, false, None).unwrap();
    // Deleted0 shifts the existing actual ordered source offset5 to value6.
    // The original same-Job/account/Task/result-token and drain assertions are
    // shared verbatim with the NoDV case, not replaced by a pre-execution stop.
    run_cancel_source(root, 6, &[vector]);
}
