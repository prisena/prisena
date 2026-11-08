//! Real submitted-Job probes over SDK-captured IDs. The small 32-byte members
//! are trusted coherence fixtures, not Parquet/data-row admission. The separate
//! normal-Open case uses complete official-writer tables. No ID/Job/source
//! constructor is exposed or fabricated by these tests.

use super::super::append_sources::{self, RowAdmission, RowBindings, RowRefusal};
use super::super::input::{Inspection, Member, MemberKind, SchemaCapture};
use super::super::*;
use prisena_format_plugin_contract::grpc_wire::{
    JobSnapshot, JobState, LocalSourceAuthority, LocalSourceForm, OwnerKind, SourceAuthority,
    source_authority,
};
use prisena_format_plugin_contract::{
    OPERATION_CATALOG_SCHEMA_V1, OperationCatalogV1, PlatformIdentity,
    managed_operation_contract_identity_v1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{
    HostChannelJob, HostJobRequest, WorkerConnection, WorkerConnectionConfig,
    issue_read_only_extension, open_without_links,
};
use prisena_format_worker_runtime::{
    FormatWorkerAdapter, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy,
};
use prisena_paimon::{json, manifest};
use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::table_source_test_support::capture_with_native_listing_observer;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::super::append_test_alloc::measured;

static NEXT: AtomicU64 = AtomicU64::new(1);
const WINDOW: &str = "window-binding-unit";
const SCHEMA: &[u8] = br#"{"version":3,"id":0,"highestFieldId":31,"fields":[{"id":7,"name":"id","type":"INT NOT NULL"},{"id":31,"name":"text","type":"STRING"}],"partitionKeys":[],"primaryKeys":[],"options":{"file.format":"parquet","file.compression":"uncompressed","write-only":"true"},"timeMillis":0}"#;
const SNAPSHOT: &[u8] = br#"{"version":3,"id":1,"schemaId":0,"baseManifestList":"base","deltaManifestList":"delta","commitUser":"unit","commitIdentifier":1,"commitKind":"APPEND","timeMillis":0,"nextRowId":0}"#;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-binding-unit-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root.canonicalize().unwrap())
    }
    fn members() -> Self {
        let source = Self::new();
        for directory in ["schema", "snapshot", "bucket-0"] {
            std::fs::create_dir(source.0.join(directory)).unwrap();
        }
        std::fs::write(source.0.join("schema/schema-0"), SCHEMA).unwrap();
        std::fs::write(source.0.join("snapshot/snapshot-1"), SNAPSHOT).unwrap();
        std::fs::write(source.0.join("bucket-0/a.parquet"), [b'a'; 32]).unwrap();
        std::fs::write(source.0.join("bucket-0/b.parquet"), [b'b'; 32]).unwrap();
        source
    }
    fn official(profile: &str) -> Self {
        Self::official_from("paimon-append-read-v1", profile)
    }
    fn official_from(suite: &str, profile: &str) -> Self {
        fn copy(from: &Path, to: &Path) {
            for item in std::fs::read_dir(from).unwrap() {
                let item = item.unwrap();
                let destination = to.join(item.file_name());
                if item.file_type().unwrap().is_dir() {
                    std::fs::create_dir(&destination).unwrap();
                    copy(&item.path(), &destination);
                } else {
                    assert!(item.file_type().unwrap().is_file());
                    std::fs::copy(item.path(), destination).unwrap();
                }
            }
        }
        let source = Self::new();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data")
            .join(suite)
            .join(profile);
        copy(&fixture, &source.0);
        source
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Omitted,
    Duplicate,
    Swapped,
    Bucket,
    SnapshotSchema,
    Retention,
    CachedFence,
    Cancel,
    NormalOpen,
    MetadataOpen,
    PrimaryKeyOpen,
}
#[derive(Default)]
struct Observed {
    entered: AtomicBool,
    complete: AtomicBool,
    files: AtomicUsize,
}
struct Adapter {
    native: PaimonAdapter,
    mode: Mode,
    observed: Arc<Observed>,
}
impl FormatWorkerAdapter for Adapter {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if matches!(
            self.mode,
            Mode::NormalOpen | Mode::MetadataOpen | Mode::PrimaryKeyOpen
        ) {
            let result = self.native.open(job, context)?;
            let session = self
                .native
                .sessions
                .get(result.published_session_id.as_ref().unwrap(), "test-open")
                .unwrap();
            // A row-admitted Session states its metadata tables (ADR-0234);
            // a metadata-only one states none.
            let stated = session
                .overview
                .query_tables
                .iter()
                .map(|table| table.name.as_str())
                .collect::<Vec<_>>();
            if matches!(self.mode, Mode::MetadataOpen) {
                assert!(stated.is_empty());
            } else {
                assert_eq!(stated, ["snapshots", "schemas", "manifests", "files"]);
            }
            if matches!(self.mode, Mode::MetadataOpen) {
                assert!(session.overview.query_columns.is_empty());
                assert!(matches!(
                    &session.rows,
                    RowAdmission::MetadataOnly(RowRefusal::Profile(
                        prisena_paimon::append::AppendRefusal::Options
                    ))
                ));
                // The specific refusal leads the Open's caveats (D19).
                assert_eq!(
                    session.overview.warnings.first().map(String::as_str),
                    Some(
                        "Preview and Query are unavailable: not supported for this table (table options)."
                    )
                );
                assert!(session.overview.warnings.iter().all(
                    |warning| warning.len() < 256 && !warning.contains("private-source-poison")
                ));
                assert!(
                    !session
                        .overview
                        .source_revision
                        .starts_with("rev·paimon-append-held-v1·")
                );
            } else if matches!(self.mode, Mode::PrimaryKeyOpen) {
                assert_eq!(session.overview.query_columns, ["id", "value"]);
                let RowAdmission::PrimaryKey(rows) = &session.rows else {
                    panic!("official finite private PK fixture")
                };
                let (valid, allocations) = measured(|| {
                    super::super::pk_binding_audit::validate(
                        rows,
                        &session.source,
                        &session.inspection,
                    )
                });
                valid?;
                assert_eq!(allocations, 0, "cached PK audit allocates no storage");
                assert_eq!(session.inspection.snapshot.as_ref().unwrap().id, 4);
                assert_eq!(rows.key_field_index, 0);
                assert_eq!(rows.stored_key_field_id, 1_073_741_823);
                assert_eq!(rows.base.files.len(), 4);
                assert_eq!(session.overview.source_revision, rows.base.revision);
                assert!(rows.base.revision.starts_with("rev·paimon-pk-held-v1·"));
                for file in &rows.base.files {
                    assert_eq!(session.source.member_size(file.member)?, file.declared_size);
                    assert_eq!(
                        session.source.member_path(file.member)?,
                        Path::new(&file.relative_path)
                    );
                }
                let (planning, working) = super::super::append_read::private_pk_quotes(&session)?;
                assert!(planning > 0);
                assert!(working > 64 * 1024 * 1024 && working <= 192 * 1024 * 1024);
                eprintln!("PRIVATE_PK_REQUESTED_LAYOUT planning={planning} working={working}");
                self.observed
                    .files
                    .store(rows.base.files.len(), Ordering::SeqCst);
            } else {
                assert_eq!(
                    session.overview.query_columns,
                    ["id", "flag", "big", "text"]
                );
                let RowAdmission::Append(rows) = &session.rows else {
                    panic!("official finite append fixture")
                };
                super::validate(rows, &session.source, &session.inspection)?;
                assert_eq!(session.overview.source_revision, rows.revision);
                self.observed
                    .files
                    .store(rows.files.len(), Ordering::SeqCst);
            }
            session.retained_audit()?;
            self.observed.complete.store(true, Ordering::SeqCst);
            return Ok(result);
        }
        run_probe(&job, &context, self.mode, &self.observed)?;
        self.observed.complete.store(true, Ordering::SeqCst);
        // These private coherence probes publish no synthetic Session. The real
        // Open Job ends with an explicit test-only failure after its checks.
        Err(AdapterFailure::new("auditProbeComplete", "test-only"))
    }
    fn release_session(&self, id: &str) {
        self.native.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.native.release_owner(owner);
    }
}

struct Hosted {
    connection: WorkerConnection,
    runtime: Option<JoinHandle<Result<(), prisena_format_worker_runtime::GrpcRuntimeError>>>,
    adapter: Arc<Adapter>,
}
impl Hosted {
    fn new(mode: Mode) -> Self {
        Self::with_observer(mode, None)
    }
    fn with_observer(mode: Mode, observer: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let native = PaimonAdapter::new(Arc::new(SessionAdmission::default()));
        #[cfg(feature = "test-support")]
        let native = PaimonAdapter {
            before_final_fence: observer,
            ..native
        };
        #[cfg(not(feature = "test-support"))]
        assert!(observer.is_none());
        let contribution =
            declaration::PaimonPlugin(PaimonAdapter::new(Arc::new(SessionAdmission::default())))
                .contribution(&platform);
        let catalog = OperationCatalogV1 {
            schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
            operation_contract: managed_operation_contract_identity_v1(&platform),
            inspection_target_kinds: contribution.inspection_target_kinds,
            // This engine-free harness exercises only Open and its source
            // audit. Real Query dispatch is covered by the Worker harness.
            operations: contribution
                .operations
                .into_iter()
                .filter(|value| value.operation.query.is_none())
                .map(|value| value.operation)
                .collect(),
        };
        assert!(
            catalog
                .operations
                .iter()
                .all(|operation| operation.query.is_none())
        );
        let adapter = Arc::new(Adapter {
            native,
            mode,
            observed: Arc::new(Observed::default()),
        });
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let (host_descriptors, worker_descriptors) = UnixDatagram::pair().unwrap();
        let nonce = "b".repeat(64);
        let epoch = "epoch-binding-unit".to_owned();
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                worker_group_id: "paimon-binding-unit".into(),
                launch_nonce: nonce.clone(),
                process_epoch: epoch.clone(),
                connection_epoch: 1,
            },
            JobRuntimePolicy::default(),
            adapter.clone(),
        )
        .unwrap()
        .with_descriptor_lane(worker_descriptors);
        let runtime = std::thread::spawn(move || runtime.run());
        let connection = WorkerConnection::connect(
            host_control,
            host_bulk,
            WorkerConnectionConfig {
                expected_worker_pid: None,
                operation_contract: catalog.operation_contract.clone(),
                selected_function_ids: catalog
                    .operations
                    .iter()
                    .map(|operation| operation.function_id.clone())
                    .collect(),
                operation_catalog: catalog,
                launch_nonce: nonce,
                process_epoch: epoch,
                connection_epoch: 1,
                policy: managed_operation_protocol_policy_v1(),
            },
        )
        .unwrap();
        connection.attach_descriptor_lane(host_descriptors);
        Self {
            connection,
            runtime: Some(runtime),
            adapter,
        }
    }
    fn submit(&self, root: &Path) -> HostChannelJob {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let descriptor = open_without_links(root, true).unwrap();
        let before = descriptor.metadata().unwrap();
        let token = issue_read_only_extension(root).unwrap();
        let after = std::fs::metadata(root).unwrap();
        assert_eq!((before.dev(), before.ino()), (after.dev(), after.ino()));
        let prepared = self
            .connection
            .prepare_job(HostJobRequest {
                operation_key: "paimon.open.v1".into(),
                owner: OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some(WINDOW.into()),
                    owner_id: Some(format!("open-unit-{number}")),
                },
                session_id: None,
                private_request: b"{}".to_vec(),
                source_reference: None,
                connection_revision: None,
                output_authority: None,
                source_authority: Some(SourceAuthority {
                    source_reference: Some(format!("source-unit-{number}")),
                    scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                        form: LocalSourceForm::TableRoot as i32,
                        canonical_path: root.as_os_str().as_bytes().to_vec(),
                        canonical_metadata_path: Vec::new(),
                        descriptor_ticket: None,
                        sandbox_extension: Some(token),
                    })),
                }),
            })
            .unwrap()
            .with_source_descriptor(descriptor)
            .unwrap();
        self.connection.submit_on_channel(&prepared).unwrap()
    }
    fn terminal(&self, job: &mut HostChannelJob) -> JobSnapshot {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let snapshot = job.current().unwrap().unwrap();
            if matches!(
                JobState::try_from(snapshot.state).unwrap(),
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            ) {
                return snapshot;
            }
            assert!(Instant::now() < deadline, "submitted Job did not terminate");
            job.wait_changed(Duration::from_millis(100)).unwrap();
        }
    }
}
impl Drop for Hosted {
    fn drop(&mut self) {
        let _ = self.connection.shutdown();
        self.connection.abort();
        if let Some(runtime) = self.runtime.take() {
            runtime.join().unwrap().unwrap();
        }
    }
}

fn fixture_entry(name: &str) -> manifest::ManifestEntry {
    manifest::ManifestEntry {
        version: 2,
        kind: manifest::FileKind::Add,
        partition: vec![0; 12],
        bucket: 0,
        total_buckets: -1,
        file: manifest::DataFileMeta {
            file_name: name.into(),
            file_size: 32,
            row_count: -1,
            file_source: Some(0),
            ..Default::default()
        },
    }
}
fn rows_mut(session: &mut PaimonSession) -> &mut RowBindings {
    let RowAdmission::Append(rows) = &mut session.rows else {
        panic!("fixture append bindings")
    };
    rows
}
fn validated(session: &PaimonSession) -> Result<(), AdapterFailure> {
    let RowAdmission::Append(rows) = &session.rows else {
        panic!("fixture append bindings")
    };
    super::validate(rows, &session.source, &session.inspection)
}
fn expect_refused(session: &PaimonSession, code: &'static str) -> Result<(), AdapterFailure> {
    if validated(session).is_ok() {
        Err(AdapterFailure::new(code, "test-only"))
    } else {
        Ok(())
    }
}
fn run_probe(
    job: &AdapterJob,
    context: &JobExecutionContext,
    mode: Mode,
    observed: &Observed,
) -> Result<(), AdapterFailure> {
    let runtime = CaptureRuntime::new(
        "append-binding-unit",
        CaptureLimits {
            retained_bytes: 64 * MIB,
            accounted_high_water_bytes: 128 * MIB,
            metadata_source_read_bytes: 8 * MIB,
            witnessed_subjects: 4096,
            provider_paths: 4096,
            opaque_handles: 133,
            deadline_millis: 60_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap();
    let _working = runtime
        .reserve(ResourceDelta::default().working_bytes(64 * MIB))
        .unwrap();
    let mut capture = capture_with_native_listing_observer(
        job,
        context,
        runtime.clone(),
        input::table_input_limits(),
        Arc::new(|| {}),
    )?;
    let mut members = Vec::new();
    for (relative, kind) in [
        ("schema/schema-0", MemberKind::Schema),
        ("snapshot/snapshot-1", MemberKind::Snapshot),
    ] {
        let member = capture.capture_metadata(Path::new(relative), 4096, &mut || {
            context.authorize_read_attempt()
        })?;
        members.push(Member {
            relative: relative.into(),
            kind,
            witness: capture.member_witness(member)?,
            bytes: Arc::clone(capture.metadata_bytes(member)?),
        });
    }
    let schema =
        json::parse_schema(&members[0].bytes, 0, || context.authorize_read_attempt()).unwrap();
    let snapshot =
        json::parse_snapshot(&members[1].bytes, 1, || context.authorize_read_attempt()).unwrap();
    let entries = vec![fixture_entry("a.parquet"), fixture_entry("b.parquet")];
    let files = manifest::reconcile(&entries, manifest::ManifestLimits::default(), || {
        context.authorize_read_attempt()
    })
    .unwrap();
    // Synthetic declarations are trusted fixture facts. The SDK IDs/witnesses
    // below are actual current-Job observations; no physical decoder is run.
    let mut inspection = Inspection {
        source_revision: "trusted-unit-metadata-revision".into(),
        snapshot: Some(snapshot),
        snapshot_member: Some(1),
        schemas: vec![SchemaCapture { member: 0, schema }],
        members,
        lists: vec![],
        manifests: vec![],
        entries,
        changelog_entries: vec![],
        indexes: vec![],
        files,
        latest_hint: None,
        decoded_bytes: 0,
    };
    if matches!(mode, Mode::Cancel) {
        observed.entered.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(5);
        while context.check_cancelled().is_ok() {
            assert!(Instant::now() < deadline, "Host did not cancel current Job");
            std::thread::sleep(Duration::from_millis(1));
        }
        let original = context.authorize_read_attempt().unwrap_err();
        let error = append_sources::capture(&inspection, &mut capture, context).unwrap_err();
        assert_eq!(error, original);
        observed.complete.store(true, Ordering::SeqCst);
        return Err(error);
    }
    let rows = append_sources::capture(&inspection, &mut capture, context)?;
    let RowAdmission::Append(bindings) = &rows else {
        panic!("finite fixture append")
    };
    inspection.source_revision = bindings.revision.clone();
    let source = capture.finish(&mut || context.authorize_read_attempt())?;
    let overview = DocumentOverviewV1 {
        session_id: "fixture-unpublished".into(),
        source_name: "fixture".into(),
        source_path: "fixture".into(),
        source_revision: inspection.source_revision.clone(),
        file_size: None,
        modified_at: None,
        warnings: vec![],
        query_columns: vec![],
        query_tables: vec![],
        query_catalog: None,
    };
    let mut session = PaimonSession {
        source_reference: "fixture-source".into(),
        source,
        inspection,
        overview,
        rows,
        #[cfg(feature = "test-support")]
        private_pk_after_file_eof: None,
    };
    let (valid, allocations) = measured(|| validated(&session));
    valid?;
    assert_eq!(allocations, 0, "cached audit success must allocate nothing");
    match mode {
        Mode::Omitted => {
            rows_mut(&mut session).files.pop();
            expect_refused(&session, "auditAcceptedOmittedFile")?;
        }
        Mode::Duplicate => {
            let first = rows_mut(&mut session).files[0].entry_index;
            rows_mut(&mut session).files[1].entry_index = first;
            expect_refused(&session, "auditAcceptedDuplicateEntry")?;
        }
        Mode::Swapped => {
            rows_mut(&mut session).files[0].entry_index = 1;
            rows_mut(&mut session).files[1].entry_index = 0;
            expect_refused(&session, "auditAcceptedSwappedEntries")?;
        }
        Mode::Bucket => {
            session.inspection.entries[0].bucket = 1;
            expect_refused(&session, "auditAcceptedWrongBucket")?;
        }
        Mode::SnapshotSchema => {
            session.inspection.snapshot.as_mut().unwrap().schema_id = 1;
            expect_refused(&session, "auditAcceptedWrongSnapshotSchema")?;
        }
        Mode::Retention => retention_and_foreign_id(&mut session, &runtime, job, context)?,
        Mode::CachedFence => {
            let root = job
                .source
                .as_ref()
                .unwrap()
                .local_table_root_path()
                .unwrap();
            std::fs::write(root.join("bucket-0/a.parquet"), [b'c'; 33]).unwrap();
            let (valid, allocations) = measured(|| validated(&session));
            valid?;
            assert_eq!(allocations, 0);
            let member = rows_mut(&mut session).files[0].member;
            assert_eq!(session.source.member_size(member)?, 32);
            let error = session
                .source
                .verify(&runtime, &mut || context.authorize_read_attempt())
                .unwrap_err();
            assert_eq!(
                error.code, "sourceChanged",
                "cached agreement is not fresh Required verification"
            );
        }
        Mode::Cancel | Mode::NormalOpen | Mode::MetadataOpen | Mode::PrimaryKeyOpen => {
            unreachable!()
        }
    }
    Ok(())
}

fn retention_and_foreign_id(
    session: &mut PaimonSession,
    runtime: &CaptureRuntime,
    job: &AdapterJob,
    context: &JobExecutionContext,
) -> Result<(), AdapterFailure> {
    let baseline = session.retained_audit()?.retained_bytes;
    let dynamic = |rows: &RowBindings| {
        rows.columns.capacity() * size_of::<append_sources::ColumnBinding>()
            + rows.files.capacity() * size_of::<append_sources::DataBinding>()
            + rows
                .files
                .iter()
                .map(|file| file.relative_path.capacity())
                .sum::<usize>()
            + rows.revision.capacity()
    };
    let before_dynamic = dynamic(rows_mut(session));
    rows_mut(session).columns.reserve(8);
    rows_mut(session).files.reserve(4);
    rows_mut(session).files[0].relative_path.reserve(100);
    let after_dynamic = dynamic(rows_mut(session));
    let enlarged = session.retained_audit()?.retained_bytes;
    assert_eq!(enlarged - baseline, (after_dynamic - before_dynamic) as u64);
    let held = std::mem::replace(
        &mut session.rows,
        RowAdmission::MetadataOnly(RowRefusal::BindingCapacity),
    );
    let metadata_only = session.retained_audit()?.retained_bytes;
    assert_eq!(
        enlarged - metadata_only,
        after_dynamic as u64,
        "enum inline storage must remain billed once in both variants"
    );
    let expected_shell = size_of::<PaimonSession>()
        - size_of::<FrozenTableInput>()
        - size_of::<Inspection>()
        - size_of::<DocumentOverviewV1>();
    assert_eq!(
        metadata_only,
        session.source.retained_audit().retained_bytes
            + session.inspection.retained_bytes()?
            + overview_retained_bytes(&session.overview).unwrap()
            + expected_shell as u64
            + session.source_reference.capacity() as u64
    );
    session.rows = held;
    let original = rows_mut(session).files[0].member;
    let mut other = TableInputCapture::new(
        job.source.as_ref().unwrap().clone(),
        runtime.clone(),
        input::table_input_limits(),
    )?;
    let foreign = other.observe_member(Path::new("bucket-0/a.parquet"), &mut || {
        context.authorize_read_attempt()
    })?;
    let other = other.finish(&mut || context.authorize_read_attempt())?;
    assert_ne!(original, foreign, "IDs come from two actual SDK captures");
    rows_mut(session).files[0].member = foreign;
    assert_eq!(validated(session).unwrap_err().code, "unknownTableMember");
    rows_mut(session).files[0].member = original;
    drop(other);
    let saved = rows_mut(session).columns[0];
    rows_mut(session).columns[0].nullable = !saved.nullable;
    expect_refused(session, "auditAcceptedWrongNullability")?;
    rows_mut(session).columns[0] = saved;
    rows_mut(session).columns.swap(0, 1);
    expect_refused(session, "auditAcceptedWrongColumnOrder")?;
    rows_mut(session).columns.swap(0, 1);
    validated(session)?;
    Ok(())
}

fn probe(mode: Mode) {
    let fixture = Fixture::members();
    let hosted = Hosted::new(mode);
    let mut job = hosted.submit(&fixture.0);
    let terminal = hosted.terminal(&mut job);
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Failed
    );
    assert_eq!(
        terminal
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("auditProbeComplete"),
        "{terminal:?}"
    );
    assert!(hosted.adapter.observed.complete.load(Ordering::SeqCst));
    job.release().unwrap();
}
#[test]
fn captured_binding_audit_refuses_omitted_file() {
    probe(Mode::Omitted);
}
#[test]
fn captured_binding_audit_refuses_duplicate_equal_geometry_entry_reference() {
    probe(Mode::Duplicate);
}
#[test]
fn captured_binding_audit_refuses_swapped_equal_geometry_entries() {
    probe(Mode::Swapped);
}
#[test]
fn captured_binding_audit_refuses_wrong_bucket() {
    probe(Mode::Bucket);
}
#[test]
fn captured_binding_audit_refuses_wrong_snapshot_schema() {
    probe(Mode::SnapshotSchema);
}
#[test]
fn actual_members_and_retained_audit_cover_foreign_ids_inline_and_spare_capacity() {
    probe(Mode::Retention);
}
#[test]
fn cached_member_coherence_is_separate_from_actual_required_source_fence() {
    probe(Mode::CachedFence);
}
#[test]
fn canceled_current_job_cannot_become_a_metadata_only_row_shortfall() {
    let fixture = Fixture::members();
    let hosted = Hosted::new(Mode::Cancel);
    let mut job = hosted.submit(&fixture.0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !hosted.adapter.observed.entered.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    job.cancel().unwrap();
    let terminal = hosted.terminal(&mut job);
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Canceled
    );
    assert!(hosted.adapter.observed.complete.load(Ordering::SeqCst));
    assert!(terminal.result.is_none());
    job.release().unwrap();
}
#[test]
fn normal_open_holds_supported_data_and_missing_member_aborts_then_recovers() {
    for (profile, files) in [("empty", 0), ("append", 2)] {
        let fixture = Fixture::official(profile);
        let hosted = Hosted::new(Mode::NormalOpen);
        let mut job = hosted.submit(&fixture.0);
        let terminal = hosted.terminal(&mut job);
        assert_eq!(
            JobState::try_from(terminal.state).unwrap(),
            JobState::Succeeded,
            "{terminal:?}"
        );
        assert_eq!(hosted.adapter.observed.files.load(Ordering::SeqCst), files);
        assert!(hosted.adapter.observed.complete.load(Ordering::SeqCst));
        let reference = terminal.result.unwrap();
        let session = reference
            .published_session
            .as_ref()
            .unwrap()
            .session_id
            .clone()
            .unwrap();
        let result = hosted.connection.fetch_result(reference.clone()).unwrap();
        let open: prisena_model::document::OpenDocumentResultV1 =
            serde_json::from_slice(&result.private_result).unwrap();
        open.validate().unwrap();
        assert!(
            open.overview
                .source_revision
                .starts_with("rev·paimon-append-held-v1·")
        );
        assert_eq!(open.overview.query_columns, ["id", "flag", "big", "text"]);
        assert_eq!(open.overview.query_tables.len(), 4);
        // The landing page's Rows block names the columns Preview binds,
        // each of its scalar kind (D23).
        use prisena_model::document::{Block, ValueKind};
        let hint = open.document.pages[0]
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Rows { columns_hint, .. } => columns_hint.as_ref(),
                _ => None,
            })
            .expect("the admitted table's Rows block hints its columns");
        assert_eq!(
            hint.iter()
                .map(|column| (column.id.as_str(), column.kind))
                .collect::<Vec<_>>(),
            [
                ("id", ValueKind::Number),
                ("flag", ValueKind::Boolean),
                ("big", ValueKind::Number),
                ("text", ValueKind::Text)
            ]
        );
        job.acknowledge_result(reference).unwrap();
        hosted
            .connection
            .release_session(
                OwnerReference {
                    kind: OwnerKind::Session as i32,
                    window_id: Some(WINDOW.into()),
                    owner_id: Some(session),
                },
                open.overview.session_id,
            )
            .unwrap();
        job.release().unwrap();
    }
    let fixture = Fixture::official("append");
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../test-data/paimon-append-read-v1/oracle.json"
    ))
    .unwrap();
    let case = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["table"] == "append" && case["snapshotId"] == 2)
        .unwrap();
    let relative = case["officialBatchDataSplits"][0]["dataFiles"][0]["relativePath"]
        .as_str()
        .unwrap();
    let path = fixture.0.join(relative);
    let original = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let hosted = Hosted::new(Mode::NormalOpen);
    let mut failed = hosted.submit(&fixture.0);
    let terminal = hosted.terminal(&mut failed);
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Failed
    );
    assert!(terminal.result.is_none());
    assert_eq!(
        terminal
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("sourceTreeNotFound")
    );
    failed.release().unwrap();
    std::fs::write(&path, original).unwrap();
    let mut recovered = hosted.submit(&fixture.0);
    let terminal = hosted.terminal(&mut recovered);
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded,
        "{terminal:?}"
    );
    assert!(hosted.adapter.observed.complete.load(Ordering::SeqCst));
    recovered.release().unwrap();
}

#[test]
fn normal_metadata_only_open_uses_a_bounded_human_axis_without_source_text() {
    let fixture = Fixture::official("empty");
    let path = fixture.0.join("schema/schema-0");
    let mut schema: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    schema["options"]["unsupported-private-setting"] = serde_json::json!("private-source-poison");
    std::fs::write(path, serde_json::to_vec(&schema).unwrap()).unwrap();
    let hosted = Hosted::new(Mode::MetadataOpen);
    let mut job = hosted.submit(&fixture.0);
    let terminal = hosted.terminal(&mut job);
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded,
        "{terminal:?}"
    );
    assert!(hosted.adapter.observed.complete.load(Ordering::SeqCst));
    job.release().unwrap();
}

#[cfg(feature = "test-support")]
#[test]
fn data_member_changed_after_covered_preparation_refuses_open_publication_and_recovers() {
    let fixture = Fixture::official("append");
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../test-data/paimon-append-read-v1/oracle.json"
    ))
    .unwrap();
    let case = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["table"] == "append" && case["snapshotId"] == 2)
        .unwrap();
    let relative = case["officialBatchDataSplits"][0]["dataFiles"][0]["relativePath"]
        .as_str()
        .unwrap();
    let path = fixture.0.join(relative);
    let original = std::fs::read(&path).unwrap();
    let mutation_path = path.clone();
    let first = AtomicBool::new(true);
    let hosted = Hosted::with_observer(
        Mode::NormalOpen,
        Some(Arc::new(move || {
            if first.swap(false, Ordering::SeqCst) {
                std::fs::write(&mutation_path, b"changed").unwrap();
            }
        })),
    );
    let mut failed = hosted.submit(&fixture.0);
    let terminal = hosted.terminal(&mut failed);
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Failed,
        "{terminal:?}"
    );
    assert_eq!(
        terminal
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("sourceChanged")
    );
    assert!(terminal.result.is_none());
    assert!(!hosted.adapter.observed.complete.load(Ordering::SeqCst));
    failed.release().unwrap();
    std::fs::write(path, original).unwrap();
    let mut recovered = hosted.submit(&fixture.0);
    let terminal = hosted.terminal(&mut recovered);
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded,
        "{terminal:?}"
    );
    assert!(hosted.adapter.observed.complete.load(Ordering::SeqCst));
    recovered.release().unwrap();
}

#[test]
fn private_pk_open_uses_original_capture_ids_and_distinct_paid_retained_closure() {
    // This is the ordinary current submitted Open Job over a disposable copy of
    // the pinned official table. It grants no production PK/Query acceptance.
    let fixture = Fixture::official_from("paimon-standard-v1", "pk_mor");
    let hosted = Hosted::new(Mode::PrimaryKeyOpen);
    let mut job = hosted.submit(&fixture.0);
    let terminal = hosted.terminal(&mut job);
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded,
        "{terminal:?}"
    );
    assert_eq!(hosted.adapter.observed.files.load(Ordering::SeqCst), 4);
    assert!(hosted.adapter.observed.complete.load(Ordering::SeqCst));
    let reference = terminal.result.unwrap();
    let session = reference
        .published_session
        .as_ref()
        .unwrap()
        .session_id
        .clone()
        .unwrap();
    let result = hosted.connection.fetch_result(reference.clone()).unwrap();
    let open: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&result.private_result).unwrap();
    open.validate().unwrap();
    assert!(
        open.overview
            .source_revision
            .starts_with("rev·paimon-pk-held-v1·")
    );
    assert_eq!(open.overview.query_columns, ["id", "value"]);
    assert_eq!(open.overview.query_tables.len(), 4);
    job.acknowledge_result(reference).unwrap();
    hosted
        .connection
        .release_session(
            OwnerReference {
                kind: OwnerKind::Session as i32,
                window_id: Some(WINDOW.into()),
                owner_id: Some(session),
            },
            open.overview.session_id,
        )
        .unwrap();
    job.release().unwrap();
}
