use std::sync::{Arc, Mutex, mpsc};

use prisena_core::{SelectedHostError, Workbench};
use prisena_format_plugin_contract::{PlatformIdentity, grpc_wire::OwnerReference};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterPayload, AdapterResult, JobExecutionContext,
    RetainedProjectionContext, RetainedProjectionRequest,
};
use prisena_model::document::DocumentPageResultV1;
use prisena_plugin_sdk::{adapter::DefaultFormatAdapter, catalog::AdapterContribution};
use sha2::{Digest, Sha256};

use super::*;

const CDF: &str = "delta.cdf.v1";
const ACTIONS: &str = "delta.actions.v1";
const ACTIONS_LIST: &[u8] = br#"{"version":"1"}"#;

#[cfg(all(
    target_os = "macos",
    feature = "plugin-parquet",
    feature = "query",
    feature = "query-test-controls",
    feature = "worker-memory-ceiling"
))]
#[path = "actions_paired_probe.rs"]
mod actions_paired_probe;

pub(in super::super) fn arm_fixture_ceiling() {
    if std::env::var_os("PRISENA_DELTA_CDF_FIXTURE_CEILING").is_none() {
        return;
    }
    #[cfg(feature = "worker-memory-ceiling")]
    {
        use prisena_worker_diagnostics::worker_memory::{WorkerMemoryRecord, allocator};
        static ARM: std::sync::Once = std::sync::Once::new();
        ARM.call_once(|| {
            let path =
                std::env::temp_dir().join(format!("cdf-test-ceiling-{}", std::process::id()));
            let file = std::fs::File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            std::fs::remove_file(path).unwrap();
            file.set_len(WorkerMemoryRecord::BYTES).unwrap();
            // This test process owns the unlinked file and its sole mapping.
            // The fixture keeps the library's allocator. The release Worker
            // separately exercises the real process memory thresholds.
            let record = unsafe { WorkerMemoryRecord::map(&file) }.unwrap();
            assert!(allocator::arm(record));
        });
    }
    #[cfg(not(feature = "worker-memory-ceiling"))]
    panic!("fixture ceiling requires the paired memory-ceiling feature");
}

fn with_members(count: usize) -> Source {
    let source = cdf_fixture();
    let log = source.log(1);
    let bytes = std::fs::read_to_string(&log).unwrap();
    let mut actions = bytes
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<Json>(line).unwrap())
        .filter(|action| action.get("cdc").is_none())
        .collect::<Vec<_>>();
    let segment = format!("{}/", "\"".repeat(239));
    let prefix = format!("_change_data/{}", segment.repeat(16));
    actions.extend((0..count).map(|member| {
        json!({"cdc": {
            "path": format!("{prefix}member-{member:03}.parquet"),
            "size": 17 + member,
            "partitionValues": {"region": "west"},
            "dataChange": false
        }})
    }));
    std::fs::write(
        log,
        actions
            .iter()
            .map(|action| format!("{action}\n"))
            .collect::<String>(),
    )
    .unwrap();
    source
}

fn project(
    workbench: &Workbench,
    session: &str,
    request: &[u8],
) -> Result<Vec<u8>, SelectedHostError> {
    project_operation(workbench, session, CDF, request)
}

fn project_operation(
    workbench: &Workbench,
    session: &str,
    operation: &str,
    request: &[u8],
) -> Result<Vec<u8>, SelectedHostError> {
    workbench
        .project_retained(
            operation,
            session,
            PrivateFormatPayload::new(request.to_vec()).unwrap(),
        )
        .map(|reply| reply.into_bytes())
}

#[test]
fn delta_cdf_pilot_compares_pages_and_ordinary_failures() {
    arm_fixture_ceiling();
    let hosted = HostedPlugin::start("delta");
    let foreign = hosted.process.create_workbench("foreign-cdf").unwrap();
    let evidence =
        std::env::var_os("PRISENA_DELTA_CDF_PAGE_EVIDENCE").map(std::path::PathBuf::from);
    for count in [0, 1, 100, 101] {
        let source = with_members(count);
        let (session, _) = source.open(&hosted);
        let page = project(&hosted.workbench, &session, b"{}").unwrap();
        let decoded: DocumentPageResultV1 = serde_json::from_slice(&page).unwrap();
        decoded.validate().unwrap();
        assert_eq!(rows(&decoded.page).len(), count.min(100));
        if let Some(root) = &evidence {
            std::fs::write(root.join(format!("{count}-first.json")), &page).unwrap();
        }
        eprintln!(
            "CDF page {count} {} {:x}",
            page.len(),
            Sha256::digest(&page)
        );
        if count == 101 {
            let last = project(&hosted.workbench, &session, br#"{"offset":100}"#).unwrap();
            let decoded: DocumentPageResultV1 = serde_json::from_slice(&last).unwrap();
            assert_eq!(rows(&decoded.page).len(), 1);
            if let Some(root) = &evidence {
                std::fs::write(root.join("101-last.json"), &last).unwrap();
            }
            eprintln!(
                "CDF page 101 offset100 {} {:x}",
                last.len(),
                Sha256::digest(&last)
            );
        }
        for (request, code, subject) in [
            (
                br#"{"unexpected":true}"#.as_slice(),
                "privateSchemaMismatch",
                "delta-cdf",
            ),
            (
                br#"{"offset":10000}"#.as_slice(),
                "invalidWindow",
                "delta-action-window",
            ),
        ] {
            let error = project(&hosted.workbench, &session, request).unwrap_err();
            let failure = error.operation_failure.unwrap();
            assert_eq!(
                (failure.code.as_str(), failure.subject.as_str()),
                (code, subject)
            );
            eprintln!("CDF refusal {count} {code} {subject}");
        }
        let wrong = project(&foreign, &session, br#"{"unexpected":true}"#).unwrap_err();
        assert_eq!(
            wrong.code,
            prisena_core::SelectedHostErrorCode::OwnerMismatch
        );
        assert_eq!(wrong.subject, "session-handle");
        std::fs::remove_file(source.log(1)).unwrap();
        assert_eq!(project(&hosted.workbench, &session, b"{}").unwrap(), page);
        release(&hosted, &session, &source.root);
    }
}

struct Entered {
    context: RetainedProjectionContext,
    release: mpsc::Sender<()>,
}

struct ObserveProjection {
    inner: Arc<dyn DefaultFormatAdapter>,
    entered: mpsc::Sender<Entered>,
    aliases: Arc<Mutex<Vec<AdapterPayload>>>,
    operation: &'static str,
    reply_limit: Option<u32>,
}

impl DefaultFormatAdapter for ObserveProjection {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        let mut contribution = self.inner.contribution(platform);
        if let Some(limit) = self.reply_limit {
            contribution
                .operations
                .iter_mut()
                .find(|declaration| declaration.operation.operation_key == self.operation)
                .unwrap()
                .operation
                .max_response_bytes = limit;
        }
        contribution
    }

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        if request.operation_key != self.operation {
            return self.inner.project_retained(request);
        }
        let (release, waiting) = mpsc::channel();
        self.entered
            .send(Entered {
                context: request.memory.as_ref().unwrap().clone(),
                release,
            })
            .unwrap();
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        let answer = self.inner.project_retained(request)?;
        self.aliases
            .lock()
            .unwrap()
            .push(answer.private_result.clone());
        Ok(answer)
    }

    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
}

#[test]
fn delta_cdf_pilot_observes_four_actual_callbacks_and_last_payload_drop() {
    arm_fixture_ceiling();
    let fixture = with_members(100);
    let (active, encoded) = observe_four_callbacks(&fixture, CDF, b"{}");
    if active {
        assert_eq!(encoded.peak, encoded.reserved);
    }
}

fn observe_four_callbacks(
    fixture: &Source,
    operation: &'static str,
    request: &[u8],
) -> (bool, prisena_format_worker_runtime::PayloadMemoryUsage) {
    let (entered, arrivals) = mpsc::channel();
    let aliases = Arc::new(Mutex::new(Vec::new()));
    let retained = Arc::clone(&aliases);
    let hosted = HostedPlugin::start_with_adapter("delta", move |inner| {
        Arc::new(ObserveProjection {
            inner,
            entered,
            aliases: retained,
            operation,
            reply_limit: None,
        })
    });
    let (session, _) = fixture.open(&hosted);
    let (context, results) = std::thread::scope(|scope| {
        let calls = (0..4)
            .map(|_| {
                scope.spawn(|| project_operation(&hosted.workbench, &session, operation, request))
            })
            .collect::<Vec<_>>();
        let callbacks = (0..4)
            .map(|_| arrivals.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect::<Vec<_>>();
        let context = callbacks[0].context.clone();
        let starting = context.memory_usage();
        assert_eq!(starting.operations, 4);
        assert_eq!(starting.reserved, 0);
        let fifth = project_operation(&hosted.workbench, &session, operation, request).unwrap_err();
        assert_eq!(
            fifth.code,
            prisena_core::SelectedHostErrorCode::CapacityExceeded
        );
        assert_eq!(fifth.subject, "worker-capacity");
        eprintln!("{operation} fifth {:?} {}", fifth.code, fifth.subject);
        for callback in callbacks {
            callback.release.send(()).unwrap();
        }
        let results = calls
            .into_iter()
            .map(|call| call.join().unwrap().unwrap())
            .collect::<Vec<_>>();
        (context, results)
    });
    assert!(results.iter().all(|result| result == &results[0]));
    let encoded = context.memory_usage();
    assert_eq!(encoded.operations, 4);
    assert_eq!(encoded.leases, 4);
    assert!(encoded.peak >= encoded.reserved);
    assert!(encoded.reserved >= (results[0].len() * 4) as u64);
    eprintln!("{operation} four callbacks {encoded:?}");
    release(&hosted, &session, &fixture.root);
    assert_eq!(context.memory_usage().reserved, encoded.reserved);
    aliases.lock().unwrap().clear();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let usage = context.memory_usage();
        assert!(!usage.fault);
        if usage.operations == 0 {
            assert_eq!(usage.reserved, 0);
            assert_eq!(usage.leases, 0);
            break;
        }
        assert!(Instant::now() < deadline, "{usage:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
    (context.worker_memory_ceiling_active(), encoded)
}

#[test]
fn delta_cdf_pilot_preserves_the_reply_gate_for_the_same_encoded_page() {
    arm_fixture_ceiling();
    let fixture = with_members(100);
    verify_reply_gate(&fixture, CDF, b"{}", br#"{"offset":99}"#);
}

fn verify_reply_gate(
    fixture: &Source,
    operation: &'static str,
    first_request: &[u8],
    last_request: &[u8],
) {
    let strict = HostedPlugin::start("delta");
    let (session, _) = fixture.open(&strict);
    let body = project_operation(&strict.workbench, &session, operation, first_request).unwrap();
    release(&strict, &session, &fixture.root);
    drop(strict);

    // Use the actual reply gate with a fixture limit one byte below the page.
    let (entered, arrivals) = mpsc::channel();
    let aliases = Arc::new(Mutex::new(Vec::new()));
    let retained = Arc::clone(&aliases);
    let limit = u32::try_from(body.len()).unwrap() - 1;
    let hosted = HostedPlugin::start_with_adapter("delta", move |inner| {
        Arc::new(ObserveProjection {
            inner,
            entered,
            aliases: retained,
            operation,
            reply_limit: Some(limit),
        })
    });
    let (session, _) = fixture.open(&hosted);
    let run = |request| {
        std::thread::scope(|scope| {
            let call =
                scope.spawn(|| project_operation(&hosted.workbench, &session, operation, request));
            let callback = arrivals.recv_timeout(Duration::from_secs(5)).unwrap();
            callback.release.send(()).unwrap();
            (call.join().unwrap(), callback.context)
        })
    };
    let (refused, context) = run(first_request);
    let failure = refused.unwrap_err();
    assert_eq!(
        failure.code,
        prisena_core::SelectedHostErrorCode::CapacityExceeded
    );
    assert_eq!(failure.subject, "worker-capacity");
    let mut held = aliases.lock().unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].as_slice(), body);
    held.clear();
    drop(held);
    assert_eq!(context.memory_usage().reserved, 0);
    let (accepted, _) = run(last_request);
    let page: DocumentPageResultV1 = serde_json::from_slice(&accepted.unwrap()).unwrap();
    assert_eq!(rows(&page.page).len(), 1);
    eprintln!(
        "{operation} reply gate {} bytes at {} {:?}",
        body.len(),
        limit,
        failure.code
    );
}

#[test]
fn delta_cdf_pilot_honors_a_canceled_call_and_readmits_the_session() {
    arm_fixture_ceiling();
    verify_canceled_call(&with_members(1), CDF, b"{}", 1);
}

fn verify_canceled_call(
    fixture: &Source,
    operation: &'static str,
    request: &[u8],
    rows_after: usize,
) {
    use prisena_format_plugin_contract::WorkerJobSettingsV1;
    use prisena_format_worker_runtime::PayloadMemoryError;

    let (entered, arrivals) = mpsc::channel();
    let aliases = Arc::new(Mutex::new(Vec::new()));
    let retained = Arc::clone(&aliases);
    let hosted = HostedPlugin::start_with_adapter("delta", move |inner| {
        Arc::new(ObserveProjection {
            inner,
            entered,
            aliases: retained,
            operation,
            reply_limit: None,
        })
    });
    let (session, _) = fixture.open(&hosted);
    hosted
        .process
        .worker_registry()
        .apply_worker_job_settings(
            1,
            WorkerJobSettingsV1 {
                transfer_timeout_seconds: 1,
                ..Default::default()
            },
        )
        .unwrap();
    std::thread::scope(|scope| {
        let call =
            scope.spawn(|| project_operation(&hosted.workbench, &session, operation, request));
        let callback = arrivals.recv_timeout(Duration::from_secs(5)).unwrap();
        let error = call.join().unwrap().unwrap_err();
        eprintln!(
            "{operation} canceled transfer {:?} {}",
            error.code, error.subject
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if callback.context.checkpoint() == Err(PayloadMemoryError::Canceled) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the call cancellation did not reach the Worker"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        callback.release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while callback.context.memory_usage().operations != 0 {
            assert!(
                Instant::now() < deadline,
                "the canceled callback did not retire"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let usage = callback.context.memory_usage();
        assert_eq!(usage.reserved, 0);
        assert_eq!(usage.leases, 0);
        assert!(aliases.lock().unwrap().is_empty());

        let next =
            scope.spawn(|| project_operation(&hosted.workbench, &session, operation, request));
        arrivals
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .release
            .send(())
            .unwrap();
        let page: DocumentPageResultV1 =
            serde_json::from_slice(&next.join().unwrap().unwrap()).unwrap();
        assert_eq!(rows(&page.page).len(), rows_after);
    });
}

fn actions_fixture(count: usize) -> Source {
    let fixture = with_members(count);
    if count != 0 {
        let path = fixture.log(1);
        let mut log = std::fs::read_to_string(&path).unwrap();
        let member = log.find("{\"cdc\":").unwrap();
        // Pad inside the first object to exercise a second 8 KiB byte window.
        // The decoded declaration and its captured path remain identical.
        log.insert_str(member + 1, &" ".repeat(1024));
        std::fs::write(path, log).unwrap();
    }
    fixture
}

#[test]
fn delta_actions_pilot_compares_list_detail_and_original_byte_windows() {
    arm_fixture_ceiling();
    let hosted = HostedPlugin::start("delta");
    let foreign = hosted.process.create_workbench("foreign-actions").unwrap();
    let evidence =
        std::env::var_os("PRISENA_DELTA_ACTIONS_PAGE_EVIDENCE").map(std::path::PathBuf::from);
    for members in [0, 1, 100, 101] {
        let fixture = actions_fixture(members);
        let (session, _) = fixture.open(&hosted);
        let call =
            |request: &[u8]| project_operation(&hosted.workbench, &session, ACTIONS, request);
        let mut cases = vec![(ACTIONS_LIST, "list")];
        if members != 0 {
            cases.extend([
                (br#"{"version":"1","ordinal":4}"#.as_slice(), "detail"),
                (
                    br#"{"version":"1","ordinal":4,"offset":8192}"#.as_slice(),
                    "bytes-next",
                ),
            ]);
        }
        if members >= 100 {
            cases.push((br#"{"version":"1","offset":100}"#.as_slice(), "list-next"));
        }
        let replies = cases
            .into_iter()
            .map(|(request, label)| {
                let bytes = call(request).unwrap();
                let document: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
                document.validate().unwrap();
                match label {
                    "list" => assert_eq!(rows(&document.page).len(), (members + 4).min(100)),
                    "list-next" => assert_eq!(rows(&document.page).len(), members + 4 - 100),
                    _ => assert!(
                        document
                            .page
                            .blocks
                            .iter()
                            .any(|block| matches!(block, Block::Code { .. }))
                    ),
                }
                if let Some(root) = &evidence {
                    std::fs::write(root.join(format!("{members}-{label}.json")), &bytes).unwrap();
                }
                eprintln!(
                    "Actions page {members} {label} {} {:x}",
                    bytes.len(),
                    Sha256::digest(&bytes)
                );
                (request, bytes)
            })
            .collect::<Vec<_>>();
        for (request, code, subject) in [
            (
                br#"{"unexpected":true}"#.as_slice(),
                "privateSchemaMismatch",
                "delta-actions",
            ),
            (
                br#"{"ordinal":1}"#.as_slice(),
                "invalidWindow",
                "delta-action-identity",
            ),
            (
                br#"{"version":"40","ordinal":1}"#.as_slice(),
                "invalidWindow",
                "delta-action-version",
            ),
            (
                br#"{"version":"1","ordinal":500}"#.as_slice(),
                "invalidWindow",
                "delta-action-ordinal",
            ),
            (
                br#"{"version":"1","ordinal":0,"offset":1}"#.as_slice(),
                "invalidWindow",
                "delta-action-byte-window",
            ),
        ] {
            let refused = call(request).unwrap_err().operation_failure.unwrap();
            assert_eq!(
                (refused.code.as_str(), refused.subject.as_str()),
                (code, subject)
            );
            eprintln!("Actions refusal {members} {code} {subject}");
        }
        let refused =
            project_operation(&foreign, &session, ACTIONS, br#"{"unexpected":true}"#).unwrap_err();
        assert_eq!(
            refused.code,
            prisena_core::SelectedHostErrorCode::OwnerMismatch
        );
        assert_eq!(refused.subject, "session-handle");
        std::fs::remove_file(fixture.log(1)).unwrap();
        for (request, expected) in replies {
            assert_eq!(call(request).unwrap(), expected);
        }
        release(&hosted, &session, &fixture.root);
    }
}

#[test]
fn delta_actions_pilot_observes_four_callbacks_and_last_payload_drop() {
    arm_fixture_ceiling();
    let (active, usage) = observe_four_callbacks(&actions_fixture(100), ACTIONS, ACTIONS_LIST);
    if active && std::env::var_os("PRISENA_ACTIONS_PILOT_EXPECT_UNPAID").is_some() {
        assert_eq!(usage.peak, usage.reserved);
    } else {
        assert!(usage.peak > usage.reserved);
    }
}

#[test]
fn delta_actions_pilot_preserves_reply_gate_and_cancellation() {
    arm_fixture_ceiling();
    verify_reply_gate(
        &actions_fixture(100),
        ACTIONS,
        ACTIONS_LIST,
        br#"{"version":"1","offset":103}"#,
    );
    verify_canceled_call(&actions_fixture(1), ACTIONS, ACTIONS_LIST, 5);
}

#[test]
#[ignore = "exports the Actions fixture to a create-new TMP directory"]
fn export_delta_actions_for_native_pilot() {
    let fixture = actions_fixture(101);
    crate::host_query_tests::plugin_test_support::export_fixture(
        &fixture.root,
        "PRISENA_DELTA_ACTIONS_EXPORT_ROOT",
        "delta-actions",
        &[
            "_delta_log/00000000000000000000.json",
            "_delta_log/00000000000000000001.json",
            "region=east/part-00000.parquet",
            "region=west/part-00001.parquet",
        ],
        json!({"selectedVersion":1,"firstPageActions":100,"lastPageActions":5,"bytesOrdinal":4}),
    )
    .unwrap();
}

#[test]
#[ignore = "exports the locked CDF pilot fixture to a create-new TMP directory"]
fn export_delta_cdf_for_native_pilot() {
    let fixture = with_members(101);
    crate::host_query_tests::plugin_test_support::export_fixture(
        &fixture.root,
        "PRISENA_DELTA_CDF_EXPORT_ROOT",
        "delta-cdf",
        &[
            "_delta_log/00000000000000000000.json",
            "_delta_log/00000000000000000001.json",
            "region=east/part-00000.parquet",
            "region=west/part-00001.parquet",
        ],
        json!({"selectedVersion":1,"firstPageMembers":100,"lastPageMembers":1}),
    )
    .unwrap();
}
