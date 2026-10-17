//! The real shared Query executor must drain nested tasks before the Host
//! sees a terminal state or another Window starts using its execution permit.
use super::*;
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{
    PlatformIdentity, QuerySettingValueV1, default_query_settings_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, QueryTable, QueryTableRequest, RetainedTable,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Control {
    once: AtomicBool,
    tasks: AtomicUsize,
    entered: AtomicUsize,
    release: AtomicBool,
    failure: bool,
}
struct TaskGuard(Arc<Control>);
impl Drop for TaskGuard {
    fn drop(&mut self) {
        self.0.tasks.fetch_sub(1, Ordering::SeqCst);
    }
}
struct ReleaseOnDrop(Arc<Control>);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release.store(true, Ordering::SeqCst);
    }
}
struct DrainAdapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    control: Arc<Control>,
}
impl DefaultFormatAdapter for DrainAdapter {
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
        request: QueryTableRequest,
    ) -> Result<QueryTable, AdapterFailure> {
        let context = request.context.clone();
        let mut table = self.inner.table_provider(id, request)?;
        if self.control.once.swap(false, Ordering::SeqCst) {
            let control = Arc::clone(&self.control);
            let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
            table.provider = Arc::new(RetainedTable::new(schema, move || {
                let (entered, ready) = std::sync::mpsc::channel();
                let live = Arc::clone(&control);
                let entered_async = entered.clone();
                tokio::spawn(async move {
                    live.tasks.fetch_add(1, Ordering::SeqCst);
                    live.entered.fetch_add(1, Ordering::SeqCst);
                    let _guard = TaskGuard(live);
                    entered_async.send(()).unwrap();
                    std::future::pending::<()>().await;
                });
                let live = Arc::clone(&control);
                tokio::task::spawn_blocking(move || {
                    live.tasks.fetch_add(1, Ordering::SeqCst);
                    live.entered.fetch_add(1, Ordering::SeqCst);
                    let _guard = TaskGuard(Arc::clone(&live));
                    entered.send(()).unwrap();
                    while !live.release.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                });
                for _ in 0..2 {
                    ready.recv_timeout(Duration::from_secs(2)).unwrap();
                }
                if !control.failure {
                    while !context.is_cancelled() {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
                Err(datafusion::arrow::error::ArrowError::ComputeError(
                    "controlled scan failure".into(),
                ))
            }));
        }
        Ok(table)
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

#[test]
fn query_failure_cancel_and_owner_close_drain_before_terminal_and_next_permit() {
    for mode in ["failure", "cancel", "owner_close"] {
        let control = Arc::new(Control {
            once: AtomicBool::new(true),
            tasks: AtomicUsize::new(0),
            entered: AtomicUsize::new(0),
            release: AtomicBool::new(false),
            failure: mode == "failure",
        });
        let hosted = HostedPlugin::start_with_adapter("parquet", |inner| {
            Arc::new(DrainAdapter {
                inner,
                control: Arc::clone(&control),
            })
        });
        let _release = ReleaseOnDrop(Arc::clone(&control));
        let session = hosted.open_demo();
        let other = hosted._process.create_workbench("other-window").unwrap();
        let next_session = open_in(
            &other,
            "parquet.open.v1",
            "open-next",
            &demo_fixture(),
            b"{}",
        )
        .unwrap()
        .0;
        let declaration = hosted
            .workbench
            .session_query_declaration("parquet.query", &session)
            .unwrap();
        let mut settings = default_query_settings_v1(&declaration);
        for setting in &mut settings.values {
            if let QuerySettingValueV1::Integer { key, value } = setting
                && key == "queryEngine.executorThreads"
            {
                *value = 2;
            }
        }
        let prepared = hosted
            .workbench
            .prepare_session_query_with_settings(
                "parquet.query",
                &session,
                PrivateFormatPayload::new(br#"{"sql":"SELECT id FROM data","captureProfile":{"runtimeMetrics":"collect"}}"#.to_vec()).unwrap(),
                settings,
                HostedPlugin::policy(),
            )
            .unwrap();
        let job = hosted.workbench.submit_prepared(prepared).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while control.entered.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline, "nested tasks did not enter");
            std::thread::sleep(Duration::from_millis(1));
        }
        let next = other
            .submit_session_query(
                "parquet.query",
                &next_session,
                PrivateFormatPayload::new(br#"{"sql":"SELECT COUNT(*) FROM data","captureProfile":{"runtimeMetrics":"collect"}}"#.to_vec())
                    .unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        match mode {
            "cancel" => {
                hosted.workbench.cancel_job(&job).unwrap();
            }
            "owner_close" => {
                hosted.workbench.fence();
                hosted.workbench.shutdown().unwrap();
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(30));
        if mode != "owner_close" {
            let snapshot = hosted.workbench.poll_job(&job).unwrap().unwrap();
            assert!(matches!(
                state(&snapshot),
                JobState::Running | JobState::Canceling
            ));
        }
        assert_eq!(
            state(&other.poll_job(&next).unwrap().unwrap()),
            JobState::Queued,
            "{mode}: nested blocking task still owns the permit"
        );
        assert!(control.tasks.load(Ordering::SeqCst) > 0);
        control.release.store(true, Ordering::SeqCst);
        if mode != "owner_close" {
            let snapshot = hosted.wait_terminal(&job);
            assert_eq!(
                state(&snapshot),
                if mode == "failure" {
                    JobState::Failed
                } else {
                    JobState::Canceled
                }
            );
            assert_eq!(
                control.tasks.load(Ordering::SeqCst),
                0,
                "{mode}: terminal precedes nested task exit"
            );
        }
        let snapshot = wait_for_in(&other, &next, |snapshot| {
            state(snapshot) == JobState::Succeeded
        });
        assert_eq!(
            control.tasks.load(Ordering::SeqCst),
            0,
            "{mode}: next permit precedes nested task exit"
        );
        let result = other.fetch_result(&next).unwrap().unwrap();
        assert_eq!(decode_frame(&result.private_result).2[0].num_rows(), 1);
        other
            .accept_decoded_result(&next, snapshot.result.unwrap())
            .unwrap();
        other.fence();
        other.shutdown().unwrap();
    }
}
