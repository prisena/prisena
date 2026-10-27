//! Real generated Some-policy Open through core -> Host -> SCM_RIGHTS -> Worker.
//! Only process spawning/Seatbelt are omitted by HostedPlugin. No test bypasses
//! the production typed lease route or constructs a JobExecutionContext.
//! These original metadata/lease regressions remain alongside the separately
//! scoped P5 row tests; Hosted execution still omits spawning and Seatbelt.
use super::*;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use prisena_core::{SelectedHostErrorCode, SessionReferenceKind};
use prisena_format_plugin_contract::grpc_wire::{
    LocalSourceAuthority, LocalSourceForm, OwnerKind, OwnerReference, SourceAuthority,
    source_authority,
};
use prisena_format_plugin_host::{HostJobRequest, WorkerConnectionError};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Page, Value};
use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
use prisena_plugin_sdk::catalog::AdapterContribution;

const INPUT: &[u8] = include_bytes!("../../../../test-data/duckdb-metadata-small.duckdb");
const OPEN: &str = "duckdb.open.v1";
const CATALOG: &str = "duckdb.catalog.v1";
const SUFFIXES: [&str; 3] = [".wal", ".wal.checkpoint", ".wal.recovery"];
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);
pub(super) static NATIVE: Mutex<()> = Mutex::new(());

struct Source {
    root: PathBuf,
    path: PathBuf,
}
impl Source {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-duckdb-host-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_SOURCE.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let root = root.canonicalize().unwrap();
        let path = root.join("metadata.duckdb");
        std::fs::write(&path, INPUT).unwrap();
        Self { root, path }
    }
    fn sibling(&self, suffix: &str) -> PathBuf {
        self.root.join(format!("metadata.duckdb{suffix}"))
    }
    fn writer(&self) -> File {
        OpenOptions::new().write(true).open(&self.path).unwrap()
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn ofd(file: &File, kind: libc::c_short) -> io::Result<()> {
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = kind;
    lock.l_whence = libc::SEEK_SET as libc::c_short;
    // Darwin F_OFD_SETLK, the same admitted nonblocking whole-file primitive.
    if unsafe { libc::fcntl(file.as_raw_fd(), 90, &mut lock) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
fn excluded(writer: &File) {
    let error = ofd(writer, libc::F_WRLCK).expect_err("the delivered original OFD is still leased");
    assert!(matches!(
        error.raw_os_error(),
        Some(libc::EAGAIN | libc::EACCES)
    ));
}
fn writer_available(writer: &File) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ofd(writer, libc::F_WRLCK) {
            Ok(()) => return,
            Err(error) if matches!(error.raw_os_error(), Some(libc::EAGAIN | libc::EACCES)) => {
                assert!(
                    Instant::now() < deadline,
                    "a source owner still excludes the writer"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("writer probe failed: {error}"),
        }
    }
}
fn submit(
    hosted: &HostedPlugin,
    source: &Source,
    id: &str,
    policy: FrozenHostJobPolicy,
) -> Result<String, prisena_core::SelectedHostError> {
    hosted.workbench.accept_local_source(
        OPEN,
        id,
        LocalSourceSelection::StandaloneFile(&source.path),
    )?;
    hosted.workbench.submit_job(
        OPEN,
        &FormatJobTarget::Opening {
            open_request_id: id.into(),
        },
        PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
        policy,
    )
}
fn claim(hosted: &HostedPlugin, job: &str) -> (String, OpenDocumentResultV1) {
    let terminal = hosted.wait_terminal(job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(job).unwrap().unwrap();
    assert!(result.query_run.is_none());
    assert!(result.generation_result.is_none());
    let document: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    document.validate().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    (session, document)
}
fn project(hosted: &HostedPlugin, session: &str, request: serde_json::Value) -> Page {
    let value = hosted.project(CATALOG, session, &serde_json::to_vec(&request).unwrap());
    let result: DocumentPageResultV1 = serde_json::from_value(value).unwrap();
    result.validate().unwrap();
    result.page
}
fn rows(page: &Page) -> &[Vec<Value>] {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows.as_slice()),
            _ => None,
        })
        .unwrap()
}
fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, SessionReferenceKind::File)
            .unwrap()
    );
    assert!(hosted.workbench.session_presentation(session).is_err());
}

#[derive(Default)]
struct PauseState {
    entered: bool,
    resumed: bool,
}
struct Probe {
    hold_alias: bool,
    pause: bool,
    calls: AtomicUsize,
    saw_cancel: AtomicBool,
    original_revision: Mutex<Option<String>>,
    alias: Mutex<Option<Arc<File>>>,
    state: Mutex<PauseState>,
    changed: Condvar,
}
impl Probe {
    fn new(hold_alias: bool, pause: bool) -> Arc<Self> {
        Arc::new(Self {
            hold_alias,
            pause,
            calls: AtomicUsize::new(0),
            saw_cancel: AtomicBool::new(false),
            original_revision: Mutex::new(None),
            alias: Mutex::new(None),
            state: Mutex::new(PauseState::default()),
            changed: Condvar::new(),
        })
    }
    fn wait_entered(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut state = self.state.lock().unwrap();
        while !state.entered {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .expect("real Job did not enter the adapter");
            state = self.changed.wait_timeout(state, remaining).unwrap().0;
        }
    }
    fn resume(&self) {
        self.state.lock().unwrap().resumed = true;
        self.changed.notify_all();
    }
}
struct ResumeOnDrop(Arc<Probe>);
impl Drop for ResumeOnDrop {
    fn drop(&mut self) {
        self.0.resume();
    }
}
struct ObservedAdapter {
    native: Arc<dyn DefaultFormatAdapter>,
    probe: Arc<Probe>,
}
impl DefaultFormatAdapter for ObservedAdapter {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> AdapterContribution {
        self.native.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key == OPEN {
            self.probe.calls.fetch_add(1, Ordering::Relaxed);
            // This is the actual received SourceGrant, not LocalSource::for_tests.
            let file = job
                .source
                .as_ref()
                .unwrap()
                .local_standalone_file()
                .unwrap();
            let witness =
                prisena_model::file_witness(&file.descriptor().metadata().unwrap()).unwrap();
            *self.probe.original_revision.lock().unwrap() =
                Some(prisena_model::source_revision(file.path(), witness.stamp));
            if self.probe.hold_alias {
                *self.probe.alias.lock().unwrap() = Some(Arc::clone(file.descriptor()));
            }
            drop(file);
            if self.probe.pause {
                let deadline = Instant::now() + Duration::from_secs(10);
                let mut state = self.probe.state.lock().unwrap();
                state.entered = true;
                self.probe.changed.notify_all();
                while !state.resumed {
                    let remaining = deadline
                        .checked_duration_since(Instant::now())
                        .expect("the test must release its real Job barrier");
                    state = self.probe.changed.wait_timeout(state, remaining).unwrap().0;
                }
                self.probe
                    .saw_cancel
                    .store(context.check_cancelled().is_err(), Ordering::Release);
            }
        }
        self.native.execute(job, context)
    }
    fn query_binding(
        &self,
        session_id: &str,
        request: prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
    ) -> Result<prisena_plugin_sdk::adapter::QueryBinding, AdapterFailure> {
        self.native.query_binding(session_id, request)
    }
    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.native.project_retained(request)
    }
    fn release_session(&self, session: &str) {
        self.native.release_session(session);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.native.release_owner(owner);
    }
}
fn observed(probe: &Arc<Probe>) -> HostedPlugin {
    let probe = Arc::clone(probe);
    HostedPlugin::start_with_adapter("duckdb", move |native| {
        Arc::new(ObservedAdapter { native, probe })
    })
}

#[test]
fn declared_some_open_rejects_a_plain_fd_then_real_workbench_lease_publishes_original_metadata() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let probe = Probe::new(false, false);
    let hosted = observed(&probe);
    let request = HostJobRequest {
        operation_key: OPEN.into(),
        owner: OwnerReference {
            kind: OwnerKind::Open as i32,
            window_id: Some("window-e2e".into()),
            owner_id: Some("plain-refusal".into()),
        },
        session_id: None,
        private_request: b"{}".to_vec(),
        source_reference: Some("source-plain".into()),
        connection_revision: None,
        source_authority: Some(SourceAuthority {
            source_reference: Some("source-plain".into()),
            scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                form: LocalSourceForm::StandaloneFile as i32,
                canonical_path: source.path.as_os_str().as_bytes().to_vec(),
                canonical_metadata_path: Vec::new(),
                descriptor_ticket: None,
                sandbox_extension: None,
            })),
        }),
        output_authority: None,
    };
    let prepared = hosted
        .connection
        .prepare_job_with_policy(request, HostedPlugin::policy())
        .unwrap();
    let raw = File::open(&source.path).unwrap();
    // Even a raw FD with a real lock cannot be laundered into the typed proof.
    ofd(&raw, libc::F_RDLCK).unwrap();
    assert_eq!(
        prepared.with_source_descriptor(raw).unwrap_err(),
        WorkerConnectionError::InvalidRequest
    );
    let writer = source.writer();
    writer_available(&writer);
    drop(writer);
    assert_eq!(probe.calls.load(Ordering::Relaxed), 0);
    assert!(hosted.connection.is_live());

    let job = submit(&hosted, &source, "some-success", HostedPlugin::policy()).unwrap();
    let (session, open) = claim(&hosted, &job);
    assert_eq!(probe.calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        Some(open.overview.source_revision.as_str()),
        probe.original_revision.lock().unwrap().as_deref()
    );
    assert!(open.overview.query_catalog.is_some());
    assert!(open.overview.query_columns.is_empty() && open.overview.query_tables.is_empty());
    assert!(hosted.describes_function("duckdb.catalog"));
    assert!(hosted.describes_function("duckdb.preview"));
    assert_eq!(
        hosted.describes_function("duckdb.query"),
        cfg!(feature = "query")
    );
    let tables = project(&hosted, &session, serde_json::json!({"section":"tables"}));
    assert_eq!(rows(&tables).len(), 4);
    assert!(
        rows(&tables)
            .iter()
            .all(|row| matches!(row[5], Value::Absent { .. }))
    );
    let code_names = rows(&tables)
        .iter()
        .map(|row| match &row[2] {
            Value::Code { value, .. } => value.as_str(),
            _ => panic!("native table name"),
        })
        .collect::<Vec<_>>();
    assert!(code_names.contains(&"子\"δ"));
    let schemas = project(&hosted, &session, serde_json::json!({"section":"schemas"}));
    assert_eq!(rows(&schemas).len(), 2);
    // Follow the real emitted deferred route, including its native ordinal.
    if let Value::Link {
        target: prisena_model::document::LinkTarget::DeferredPage { page },
        ..
    } = &rows(&tables)[0][0]
    {
        let detail: DocumentPageResultV1 =
            serde_json::from_value(hosted.document_operation(&session, &page.load)).unwrap();
        detail.validate().unwrap();
    } else {
        panic!("the table row must carry its retained route");
    }
    let writer = source.writer();
    excluded(&writer);
    release(&hosted, &session);
    writer_available(&writer);
    // The decoded metadata value is detached; retaining it is no source lease.
    assert_eq!(rows(&tables).len(), 4);
}

#[test]
fn each_exact_wal_sibling_and_a_real_writer_refuse_before_adapter_then_recover() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let probe = Probe::new(false, false);
    let hosted = observed(&probe);
    for (index, suffix) in SUFFIXES.into_iter().enumerate() {
        let sibling = source.sibling(suffix);
        std::fs::write(&sibling, b"").unwrap();
        let error = submit(
            &hosted,
            &source,
            &format!("wal-refused-{index}"),
            HostedPlugin::policy(),
        )
        .unwrap_err();
        assert_eq!(error.code, SelectedHostErrorCode::InvalidAuthority);
        assert_eq!(
            error.operation_failure.unwrap().code,
            "fileReadLeaseRequiredSiblingPresent"
        );
        assert_eq!(probe.calls.load(Ordering::Relaxed), 0);
        assert!(hosted.connection.is_live());
        std::fs::remove_file(sibling).unwrap();
    }
    let writer = source.writer();
    ofd(&writer, libc::F_WRLCK).unwrap();
    let error = submit(&hosted, &source, "writer-refused", HostedPlugin::policy()).unwrap_err();
    assert_eq!(
        error.operation_failure.unwrap().code,
        "fileReadLeaseLockUnavailable"
    );
    assert_eq!(probe.calls.load(Ordering::Relaxed), 0);
    drop(writer);
    let job = submit(&hosted, &source, "after-refusals", HostedPlugin::policy()).unwrap();
    let (session, _) = claim(&hosted, &job);
    release(&hosted, &session);
    writer_available(&source.writer());
}

#[test]
fn issued_real_source_alias_keeps_the_ofd_after_session_owner_release_until_its_last_drop() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let probe = Probe::new(true, false);
    let hosted = observed(&probe);
    let job = submit(&hosted, &source, "issued-alias", HostedPlugin::policy()).unwrap();
    let (session, _) = claim(&hosted, &job);
    let writer = source.writer();
    excluded(&writer);
    release(&hosted, &session);
    // Real issued File ownership, not a fabricated Run or a test-only SDK source.
    excluded(&writer);
    let alias = probe.alias.lock().unwrap().take().unwrap();
    let second = Arc::clone(&alias);
    drop(alias);
    excluded(&writer);
    drop(second);
    writer_available(&writer);
}

#[test]
fn actual_open_publication_budget_refusal_drops_only_the_new_native_source_and_recovers() {
    let _serial = NATIVE.lock().unwrap();
    let first = Source::new();
    let second = Source::new();
    let probe = Probe::new(false, false);
    let hosted = observed(&probe);
    let one_session = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1 {
            process_sessions: 1,
            ..WorkerOpenReadPolicyV1::default()
        },
    )
    .unwrap();
    let job = submit(&hosted, &first, "budget-first", one_session).unwrap();
    let (session, _) = claim(&hosted, &job);
    let refused = submit(&hosted, &second, "budget-refused", one_session).unwrap();
    let terminal = hosted.wait_terminal(&refused);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("workerSessionLimit")
    );
    assert!(terminal.result.is_none());
    assert_eq!(probe.calls.load(Ordering::Relaxed), 2);
    assert_eq!(
        rows(&project(
            &hosted,
            &session,
            serde_json::json!({"section":"tables"})
        ))
        .len(),
        4
    );
    writer_available(&second.writer());
    release(&hosted, &session);
    writer_available(&first.writer());
    let retry = submit(&hosted, &second, "budget-recovered", one_session).unwrap();
    let (recovered, _) = claim(&hosted, &retry);
    release(&hosted, &recovered);
}

#[test]
fn canceled_real_job_reaches_the_actual_open_source_fence_and_publishes_no_session() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let probe = Probe::new(false, true);
    let hosted = observed(&probe);
    let resume = ResumeOnDrop(Arc::clone(&probe));
    let job = submit(
        &hosted,
        &source,
        "cancel-before-native",
        HostedPlugin::policy(),
    )
    .unwrap();
    probe.wait_entered();
    hosted.workbench.cancel_job(&job).unwrap();
    drop(resume);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    assert!(probe.saw_cancel.load(Ordering::Acquire));
    assert!(terminal.result.is_none());
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    writer_available(&source.writer());
    // This is pre-native source-fence cancellation, not an interrupt during a C++ call.
}

// Real adapter row Jobs are compiled only after the P5 activation patch.
#[cfg(feature = "query")]
#[path = "duckdb_rows_tests.rs"]
mod row_jobs;
