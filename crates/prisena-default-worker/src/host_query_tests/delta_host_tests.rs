//! Probes that use the private compiled Delta factory or process Supervisor.

use std::sync::atomic::{AtomicBool, Ordering};

use prisena_model::document::OpenDocumentResultV1;

use super::*;
pub(super) use crate::plugin_host_tests::plugin_delta::checkpoint_fixtures;
use crate::plugin_host_tests::plugin_delta::fixtures::Source;
pub(super) use crate::plugin_host_tests::plugin_delta::fixtures::{
    ORDINARY_RECORDING_NAME, open_table, ordinary_recording,
};
#[cfg(all(feature = "query", target_os = "macos"))]
use crate::plugin_host_tests::plugin_delta::ordinary_fixture;

#[path = "delta_checkpoint_spawned_tests.rs"]
mod checkpoint_tests;

#[cfg(all(feature = "query", target_os = "macos"))]
#[path = "delta_spawned_rows_tests.rs"]
mod spawned_rows;

/// Stop after the real native Open has independently sealed and published S,
/// before the shared Runtime can accept its result. No source/Job constructor
/// or production failure hook is added for this cleanup regression.
struct AfterCoveredCapture {
    inner: Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
    admission: Arc<prisena_plugin_sdk::session_admission::SessionAdmission>,
    first: AtomicBool,
    entered: std::sync::mpsc::SyncSender<prisena_format_worker_runtime::AdapterReadPolicy>,
}
impl prisena_plugin_sdk::adapter::DefaultFormatAdapter for AfterCoveredCapture {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> prisena_plugin_sdk::catalog::AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: prisena_format_worker_runtime::AdapterJob,
        context: prisena_format_worker_runtime::JobExecutionContext,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        let policy = job.read_policy;
        let before = self.admission.retained_headroom(policy)?;
        let result = self.inner.execute(job, context.clone())?;
        if self.first.swap(false, Ordering::AcqRel) {
            let after = self.admission.retained_headroom(policy)?;
            assert!(
                after < before,
                "the actual native covered Session owns its original bill"
            );
            self.entered.send(policy).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !context.is_cancelled() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(context.is_cancelled());
        }
        Ok(result)
    }
    fn project_retained(
        &self,
        request: prisena_format_worker_runtime::RetainedProjectionRequest,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        self.inner.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner);
    }
}

#[test]
fn real_delta_covered_open_cancel_after_seal_reclaims_original_admission_and_retries() {
    let source = Source::new();
    let admission = Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default());
    let actual_admission = admission.clone();
    let (entered, observe) = std::sync::mpsc::sync_channel(1);
    let hosted = HostedPlugin::start_with_adapter("delta", move |_unused_default| {
        let compiled = crate::plugin_factories::COMPILED
            .iter()
            .find(|p| p.manifest.id == "delta")
            .unwrap();
        Arc::new(AfterCoveredCapture {
            inner: (compiled.create)(actual_admission.clone()),
            admission: actual_admission,
            first: AtomicBool::new(true),
            entered,
        })
    });
    hosted
        .workbench
        .accept_local_source(
            "delta.open.v1",
            "covered-post-seal-cancel",
            LocalSourceSelection::TableRoot(&source.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "delta.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "covered-post-seal-cancel".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let policy = observe.recv_timeout(Duration::from_secs(10)).unwrap();
    let full = policy.process_retained_mib * 1024 * 1024;
    assert!(admission.retained_headroom(policy).unwrap() < full);
    hosted.workbench.cancel_job(&job).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    let deadline = Instant::now() + Duration::from_secs(10);
    while admission.retained_headroom(policy).unwrap() != full && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        admission.retained_headroom(policy).unwrap(),
        full,
        "orphan cleanup releases the one original covered Session bill"
    );
    let (session, document) =
        open_table(&hosted, &source.root, "covered-native-retry", b"{}").unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&document).unwrap();
    assert!(
        document.overview.query_tables.is_empty(),
        "CDF and child tables remain unregistered"
    );
    assert!(admission.retained_headroom(policy).unwrap() < full);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while admission.retained_headroom(policy).unwrap() != full && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(admission.retained_headroom(policy).unwrap(), full);
}
