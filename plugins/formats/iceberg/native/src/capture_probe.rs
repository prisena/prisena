//! Explicit submitted-Job tests of complete source capture and publication.
//! The normal generated factory never constructs this adapter. It returns no
//! fabricated Document/row evidence and adds no product source capability.
use std::alloc::Layout;
use std::path::Path;
use std::sync::{Arc, Mutex};

use apache_avro::Codec;
use apache_avro::types::Value;
use iceberg::spec::{FormatVersion, Manifest, ManifestEntry};
pub use prisena_capture::CaptureFailure;
use prisena_capture::{
    CaptureCheckpoint, CaptureLimits, CapturePhase, CaptureReservation, CaptureRuntime,
    ResourceDelta,
};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterPayload, AdapterResult, JobExecutionContext,
    RetainedProjectionRequest,
};
use prisena_ocf::complete::{CompleteCheck, CompleteCodec};
use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
use prisena_plugin_sdk::local_table::TableInputLimits;
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::{CoveredSession, SessionStore};

use crate::declaration::{IcebergFunctions, IcebergPlugin};
use crate::ocf_import::fixtures;
use crate::snapshot_capture::{
    CaptureRequest, CapturedSnapshot, PublicationObserver, RetainedSnapshot,
    SnapshotCaptureFailure, SnapshotPublicationFailure, capture_row_snapshot,
    capture_table_snapshot,
};
use crate::source_control::{OriginalCaptureControl, SourceControlFailure};

const MIB: u64 = 1024 * 1024;
/// Caller-owned one-shot observation of the ACTUAL metadata capture before
/// unchanged publication. No callback or old Open control enters final facts.
type BeforePublication = Box<
    dyn FnOnce(
            &CapturedSnapshot<CaptureReservation>,
            &AdapterJob,
            &JobExecutionContext,
            &mut OriginalCaptureControl,
        ) -> Result<Option<AdapterPayload>, AdapterFailure>
        + Send,
>;
/// Caller constructs/owns this storage before submitting a Job. It creates no
/// source or Job authority; callbacks never enter a retained Session.
pub struct CaptureProbe {
    observer: Option<Arc<PublicationObserver>>,
    before_publish: Mutex<Option<BeforePublication>>,
    runtime: Mutex<
        Option<(
            CaptureRuntime,
            prisena_format_worker_runtime::AdapterReadPolicy,
        )>,
    >,
    held: Mutex<Option<Arc<CoveredSession<RetainedSnapshot>>>>,
    failure: Mutex<Option<HeldFailure>>,
    after_release: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
/// Actual original typed failure plus any callback owner that it may retain.
/// Dropping it, rather than formatting/converting it, resolves original work.
pub struct HeldFailure {
    _capture: Option<SnapshotCaptureFailure<SourceControlFailure, CaptureReservation>>,
    _publication: Option<SnapshotPublicationFailure>,
    _alive: Option<CompleteCheck<SourceControlFailure>>,
    _alive_payment: Option<CaptureReservation>,
}
impl HeldFailure {
    pub fn publication_failure(&self) -> Option<&SnapshotPublicationFailure> {
        self._publication.as_ref()
    }
    pub fn capture_failure(
        &self,
    ) -> Option<&SnapshotCaptureFailure<SourceControlFailure, CaptureReservation>> {
        self._capture.as_ref()
    }
}
impl CaptureProbe {
    pub fn new(observer: Option<Arc<PublicationObserver>>) -> Self {
        let out = Self {
            observer,
            before_publish: Mutex::new(None),
            runtime: Mutex::new(None),
            held: Mutex::new(None),
            failure: Mutex::new(None),
            after_release: Mutex::new(None),
        };
        // Trusted caller setup warms only these fixed observer mutexes, not
        // input constructors or a source/Schema. No first input pays them.
        drop(out.before_publish.lock().unwrap());
        drop(out.runtime.lock().unwrap());
        drop(out.held.lock().unwrap());
        drop(out.failure.lock().unwrap());
        drop(out.after_release.lock().unwrap());
        out
    }
    /// Trusted test setup owns the closure and any overview/test storage before
    /// Job submission. The callback receives the real original capture/control;
    /// it cannot publish or replace the capture. Working products must drop
    /// or move to a legitimate prior receiver before unchanged seal.
    pub fn before_next_publication(
        &self,
        action: impl FnOnce(
            &CapturedSnapshot<CaptureReservation>,
            &AdapterJob,
            &JobExecutionContext,
            &mut OriginalCaptureControl,
        ) -> Result<(), AdapterFailure>
        + Send
        + 'static,
    ) {
        *self.before_publish.lock().unwrap() =
            Some(Box::new(move |snapshot, job, context, control| {
                action(snapshot, job, context, control).map(|()| None)
            }));
    }
    /// Trusted source-only Host probe: return an actually encoded/paid payload
    /// before unchanged publication. Refused publication drops this owner.
    /// This is never the normal generated factory or a retained Session callback.
    pub fn before_next_payload_publication(
        &self,
        action: impl FnOnce(
            &CapturedSnapshot<CaptureReservation>,
            &AdapterJob,
            &JobExecutionContext,
            &mut OriginalCaptureControl,
        ) -> Result<AdapterPayload, AdapterFailure>
        + Send
        + 'static,
    ) {
        *self.before_publish.lock().unwrap() =
            Some(Box::new(move |snapshot, job, context, control| {
                action(snapshot, job, context, control).map(Some)
            }));
    }
    pub fn runtime(&self) -> Option<CaptureRuntime> {
        self.runtime.lock().unwrap().as_ref().map(|v| v.0.clone())
    }
    pub fn policy(&self) -> Option<prisena_format_worker_runtime::AdapterReadPolicy> {
        self.runtime.lock().unwrap().as_ref().map(|v| v.1)
    }
    pub fn take_failure(&self) -> Option<HeldFailure> {
        self.failure.lock().unwrap().take()
    }
    pub fn take_lease(&self) -> Option<CaptureLease> {
        self.held
            .lock()
            .unwrap()
            .take()
            .map(|session| CaptureLease { session })
    }
    pub fn after_next_release(&self, action: impl FnOnce() + Send + 'static) {
        *self.after_release.lock().unwrap() = Some(Box::new(action));
    }
    fn failed(&self, failure: HeldFailure) {
        let previous = self.failure.lock().unwrap().replace(failure);
        drop(previous);
    }
}
impl Default for CaptureProbe {
    fn default() -> Self {
        Self::new(None)
    }
}
pub struct CaptureLease {
    session: Arc<CoveredSession<RetainedSnapshot>>,
}
impl CaptureLease {
    pub fn snapshot(&self) -> &RetainedSnapshot {
        &self.session
    }
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.session)
    }
    pub fn entry(&self, occurrence: usize, entry: usize) -> Option<EntryLease> {
        let value = self
            .session
            .occurrences()
            .get(occurrence)?
            .manifest()
            .entries()
            .get(entry)?
            .clone();
        Some(EntryLease {
            entry: value,
            _session: self.session.clone(),
        })
    }
}
/// A stock official entry alias and its SAME actual covered Session owner.
/// The entry drops before the last field can return the original admission.
pub struct EntryLease {
    entry: Arc<ManifestEntry>,
    _session: Arc<CoveredSession<RetainedSnapshot>>,
}
impl EntryLease {
    pub fn entry(&self) -> &ManifestEntry {
        &self.entry
    }
}
struct CaptureAdapter {
    sessions: SessionStore<CoveredSession<RetainedSnapshot>>,
    probe: Arc<CaptureProbe>,
    rows: bool,
}
pub fn create(
    admission: Arc<SessionAdmission>,
    probe: Arc<CaptureProbe>,
) -> Arc<dyn DefaultFormatAdapter> {
    Arc::new(IcebergPlugin(CaptureAdapter {
        sessions: SessionStore::new(admission),
        probe,
        rows: false,
    }))
}
/// Explicit source-closure probe; the generated factory never constructs it.
pub fn create_rows(
    admission: Arc<SessionAdmission>,
    probe: Arc<CaptureProbe>,
) -> Arc<dyn DefaultFormatAdapter> {
    Arc::new(IcebergPlugin(CaptureAdapter {
        sessions: SessionStore::new(admission),
        probe,
        rows: true,
    }))
}
impl PluginSessions for CaptureAdapter {
    fn release_session(&self, id: &str) {
        self.sessions.release_session(id);
        let action = self.probe.after_release.lock().unwrap().take();
        if let Some(action) = action {
            action();
        }
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}
fn refused() -> AdapterFailure {
    AdapterFailure::new("icebergCaptureProbeRefused", "probe")
}
impl IcebergFunctions for CaptureAdapter {
    fn physical(
        &self,
        _: prisena_format_worker_runtime::AdapterJob,
        _: prisena_format_worker_runtime::JobExecutionContext,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        Err(refused())
    }

    fn preview(
        &self,
        _: AdapterJob,
        _: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(refused())
    }
    fn query(
        &self,
        _: &str,
        _: prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
    ) -> Result<prisena_plugin_sdk::adapter::QueryTable, AdapterFailure> {
        Err(refused())
    }

    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        // Independent framework error is prepared before capture/seal; no
        // source-derived Error formatting/allocation is used after seal.
        let refused_outcome = refused();
        let retained = (16 * MIB)
            .min(
                job.read_policy
                    .session_retained_mib
                    .checked_mul(MIB)
                    .ok_or_else(refused)?,
            )
            .min(self.sessions.retained_headroom(job.read_policy)?);
        let runtime = CaptureRuntime::new(
            "iceberg-complete-capture-probe",
            CaptureLimits {
                retained_bytes: retained,
                accounted_high_water_bytes: retained + 32 * MIB,
                metadata_source_read_bytes: 8 * MIB,
                witnessed_subjects: 130,
                provider_paths: 130,
                opaque_handles: 131,
                deadline_millis: job
                    .read_policy
                    .open_deadline_seconds
                    .checked_mul(1000)
                    .ok_or_else(refused)?,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .map_err(|_| refused())?;
        runtime
            .checkpoint(CaptureCheckpoint {
                phase: CapturePhase::BindingRevision,
                completed_units: 0,
                total_units: None,
            })
            .map_err(|_| refused())?;
        *self.probe.runtime.lock().unwrap() = Some((runtime.clone(), job.read_policy));
        let alive = {
            let runtime = runtime.clone();
            let current = context.clone();
            move || {
                runtime
                    .check_live()
                    .map_err(SourceControlFailure::Runtime)?;
                current
                    .authorize_read_attempt()
                    .map_err(SourceControlFailure::Current)
            }
        };
        // Actual closure Layout + ArcInner header/padding, before Arc creation.
        let layout = Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(Layout::for_value(&alive))
            .map_err(|_| refused())?
            .0
            .pad_to_align();
        let alive_payment = runtime
            .reserve(ResourceDelta::default().working_bytes(layout.size() as u64))
            .map_err(|_| refused())?;
        let alive: CompleteCheck<SourceControlFailure> = Arc::new(alive);
        let mut control = OriginalCaptureControl::new(runtime.clone(), context.clone());
        let capture = if self.rows {
            capture_row_snapshot
        } else {
            capture_table_snapshot
        };
        let captured = match capture(
            CaptureRequest {
                job: &job,
                context: context.clone(),
                input_limits: TableInputLimits {
                    max_members: 130,
                    max_descriptors: 133,
                    max_listings: 1,
                    ..TableInputLimits::default()
                },
                snapshot: prisena_iceberg::snapshot_recipe::SnapshotChoice::Current,
                codec: CompleteCodec::Null,
            },
            &mut control,
            alive.clone(),
        ) {
            Ok(v) => v,
            Err(error) => {
                self.probe.failed(HeldFailure {
                    _capture: Some(error),
                    _publication: None,
                    _alive: Some(alive),
                    _alive_payment: Some(alive_payment),
                });
                return Err(refused_outcome);
            }
        };
        let before_publish = self.probe.before_publish.lock().unwrap().take();
        let private_result = match before_publish {
            Some(action) => action(&captured, &job, &context, &mut control)?,
            None => None,
        }
        .unwrap_or_else(|| Vec::new().into());
        drop(alive);
        drop(alive_payment);
        drop(control);
        let publication = match self.probe.observer.as_deref() {
            Some(observer) => {
                captured.publish_observed(&self.sessions, &job.job_id, &job, &context, observer)
            }
            None => captured.publish(&self.sessions, &job.job_id, &job, &context),
        };
        if let Err(error) = publication {
            self.probe.failed(HeldFailure {
                _capture: None,
                _publication: Some(error),
                _alive: None,
                _alive_payment: None,
            });
            return Err(refused_outcome);
        }
        let lease = self.sessions.get(&job.job_id, "capture-probe")?;
        let previous = self.probe.held.lock().unwrap().replace(lease);
        drop(previous);
        // Default probe returns no payload. An explicitly installed trusted
        // callback may carry a real funded Document through this actual result.
        Ok(AdapterResult {
            private_result,
            published_session_id: Some(job.job_id),
            query_run: None,
            generation_result: None,
        })
    }
    fn history(&self, _: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        Err(refused())
    }
    fn metadata(&self, _: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        Err(refused())
    }
    fn raw(&self, _: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        Err(refused())
    }
    fn schema(&self, _: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        Err(refused())
    }
    fn snapshots(&self, _: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        Err(refused())
    }
}
/// Only a trusted fixture producer: fresh caller-owned temporary root, original
/// Apache Writer, two parent occurrences of one actual physical Manifest. No
/// data/delete file is created or opened; their paths remain declarations.
pub fn write_fixture(root: &Path) -> std::io::Result<()> {
    write_fixture_inner(root, None)
}
/// Fresh data closure fixture: actual caller-written Parquet bodies/extents,
/// one physical Manifest and two live data files plus an absent deleted file.
pub fn write_row_fixture(root: &Path, bytes: &[u8], rows: u64) -> std::io::Result<()> {
    write_fixture_inner(root, Some((bytes, rows, RowFixtureProfile::Data)))
}
/// Augment a fresh unopened real V2 row fixture with position deletes. Caller
/// supplies physical bodies; this writer retains existing5 and newly-added7
/// sequence coordinates and actual data/delete Manifests. No reader authority.
pub fn add_position_delete_row_fixture(
    root: &Path,
    data_bytes: &[u8],
    data_rows: u64,
    deletes: [(&[u8], u64); 2],
) -> std::io::Result<()> {
    fn status(value: &Value) -> i32 {
        let Value::Record(fields) = value else {
            unreachable!()
        };
        let Value::Int(status) = fields.iter().find(|(name, _)| name == "status").unwrap().1 else {
            unreachable!()
        };
        status
    }
    fn materialize(
        mut fixture: fixtures::Fixture,
        update: impl Fn(&mut Value),
    ) -> fixtures::Fixture {
        let reader = apache_avro::Reader::new(fixture.bytes.as_slice()).unwrap();
        let metadata = reader
            .user_metadata()
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<Vec<_>>();
        drop(reader);
        fixture.values.iter_mut().for_each(update);
        let refs = metadata
            .iter()
            .map(|(key, value)| (key.as_str(), value.clone()))
            .collect::<Vec<_>>();
        fixtures::body(fixture.writer, fixture.values, &refs, Codec::Null)
    }
    std::fs::create_dir(root.join("delete"))?;
    for (index, (bytes, _)) in deletes.iter().enumerate() {
        std::fs::write(
            root.join(format!("delete/positions-{index}.parquet")),
            bytes,
        )?;
    }
    let mut data = fixtures::local_data_fixture(data_bytes, data_rows);
    // Exercise the critical earlier-task then later-task order. The original
    // planner must NOT apply old5 deletes to the later7 data declaration.
    data.values.sort_by_key(status);
    let data = materialize(data, |_| {});
    let positions = materialize(
        fixtures::local_file_fixture(deletes[0].0, deletes[0].1, [1, 1], false, false),
        |value| {
            let index = status(value) as usize;
            let Value::Record(fields) = value else {
                unreachable!()
            };
            let Value::Record(file) = &mut fields
                .iter_mut()
                .find(|(name, _)| name == "data_file")
                .unwrap()
                .1
            else {
                unreachable!()
            };
            for (name, value) in file {
                match name.as_str() {
                    "file_path" => {
                        *value = Value::String(format!("delete/positions-{index}.parquet"))
                    }
                    "file_size_in_bytes" if index < deletes.len() => {
                        *value = Value::Long(i64::try_from(deletes[index].0.len()).unwrap())
                    }
                    "record_count" if index < deletes.len() => {
                        *value = Value::Long(i64::try_from(deletes[index].1).unwrap())
                    }
                    _ => (),
                }
            }
        },
    );
    std::fs::write(root.join("metadata/manifest.avro"), &data.bytes)?;
    std::fs::write(
        root.join("metadata/positions-manifest.avro"),
        &positions.bytes,
    )?;
    let list_path = root.join("metadata/list.avro");
    let list_bytes = std::fs::read(&list_path)?;
    let reader = apache_avro::Reader::new(list_bytes.as_slice()).unwrap();
    let writer = reader.writer_schema().clone();
    let metadata = reader
        .user_metadata()
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Vec<_>>();
    let mut values = reader.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(values.len(), 1);
    let Value::Record(fields) = &mut values[0] else {
        unreachable!()
    };
    for (name, value) in fields {
        if name == "manifest_length" {
            *value = Value::Long(i64::try_from(data.bytes.len()).unwrap());
        }
    }
    let mut entry = values[0].clone();
    let Value::Record(fields) = &mut entry else {
        unreachable!()
    };
    for (name, value) in fields {
        match name.as_str() {
            "manifest_path" => *value = Value::String("metadata/positions-manifest.avro".into()),
            "manifest_length" => {
                *value = Value::Long(i64::try_from(positions.bytes.len()).unwrap())
            }
            "content" => *value = Value::Int(1),
            "added_rows_count" => *value = Value::Long(i64::try_from(deletes[1].1).unwrap()),
            "existing_rows_count" | "deleted_rows_count" => {
                *value = Value::Long(i64::try_from(deletes[0].1).unwrap())
            }
            _ => (),
        }
    }
    values.push(entry);
    let refs = metadata
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect::<Vec<_>>();
    let list = fixtures::body(writer, values, &refs, Codec::Null);
    std::fs::write(list_path, list.bytes)
}

/// Descriptor-only test inputs. A role declaration is not proof that the body
/// has the delete-file schema or that any delete was applied.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum RowFixtureProfile {
    Data,
    RepeatedParentData,
    HistoricalSourcesData,
    PositionDelete,
    EqualityDelete,
    ConflictingDeleteRoles,
    WrongExtent,
}
pub fn write_row_fixture_profile(
    root: &Path,
    bytes: &[u8],
    rows: u64,
    profile: RowFixtureProfile,
) -> std::io::Result<()> {
    if profile == RowFixtureProfile::HistoricalSourcesData {
        write_history_row_fixture(root, bytes, rows)
    } else {
        write_fixture_inner(root, Some((bytes, rows, profile)))
    }
}
fn write_fixture_inner(
    root: &Path,
    data: Option<(&[u8], u64, RowFixtureProfile)>,
) -> std::io::Result<()> {
    use std::io::Write;
    fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?
            .write_all(bytes)
    }
    std::fs::create_dir_all(root.join("metadata"))?;
    let manifest = if let Some((bytes, rows, profile)) = data {
        std::fs::create_dir(root.join("data"))?;
        for status in [0, 1] {
            write(&root.join(format!("data/part-{status}.parquet")), bytes)?;
        }
        match profile {
            RowFixtureProfile::Data
            | RowFixtureProfile::RepeatedParentData
            | RowFixtureProfile::HistoricalSourcesData => fixtures::local_data_fixture(bytes, rows),
            RowFixtureProfile::PositionDelete => {
                fixtures::local_file_fixture(bytes, rows, [1, 1], false, false)
            }
            RowFixtureProfile::EqualityDelete => {
                fixtures::local_file_fixture(bytes, rows, [2, 2], false, false)
            }
            RowFixtureProfile::ConflictingDeleteRoles => {
                fixtures::local_file_fixture(bytes, rows, [1, 2], true, false)
            }
            RowFixtureProfile::WrongExtent => {
                fixtures::local_file_fixture(bytes, rows, [0, 0], false, true)
            }
        }
    } else {
        fixtures::empty_partition_fixture(FormatVersion::V2, true, Codec::Null).0
    };
    let actual = Manifest::parse_avro(&manifest.bytes).unwrap();
    let metadata = actual.metadata();
    let mut list = fixtures::list_fixture(FormatVersion::V2, true, Codec::Null);
    for value in &mut list.values {
        let Value::Record(fields) = value else {
            unreachable!()
        };
        for (name, value) in fields {
            match name.as_str() {
                "manifest_path" => *value = Value::String("metadata/manifest.avro".into()),
                "manifest_length" => *value = Value::Long(manifest.bytes.len() as i64),
                "content"
                    if data.is_some_and(|(_, _, p)| {
                        matches!(
                            p,
                            RowFixtureProfile::PositionDelete
                                | RowFixtureProfile::EqualityDelete
                                | RowFixtureProfile::ConflictingDeleteRoles
                        )
                    }) =>
                {
                    *value = Value::Int(1)
                }
                "partitions" => *value = Value::Union(0, Box::new(Value::Null)),
                "added_rows_count" | "existing_rows_count" | "deleted_rows_count"
                    if data.is_some() =>
                {
                    *value = Value::Long(i64::try_from(data.unwrap().1).unwrap())
                }
                _ => (),
            }
        }
    }
    let mut second = list.values[0].clone();
    let Value::Record(fields) = &mut second else {
        unreachable!()
    };
    for (name, value) in fields {
        match name.as_str() {
            "added_snapshot_id" => *value = Value::Long(98),
            "sequence_number" => *value = Value::Long(6),
            "min_sequence_number" => *value = Value::Long(4),
            _ => (),
        }
    }
    if data.is_none() || data.is_some_and(|(_, _, p)| p == RowFixtureProfile::RepeatedParentData) {
        list.values.push(second);
    }
    let list = fixtures::body(
        list.writer,
        list.values,
        &[
            ("snapshot-id", b"99".to_vec()),
            ("format-version", b"2".to_vec()),
            ("sequence-number", b"7".to_vec()),
        ],
        Codec::Null,
    );
    let json = serde_json::json!({"format-version":2,"table-uuid":"8fb646c9-52cc-4a98-a567-4851e949c884","location":"local-declaration-only","last-sequence-number":7,"last-updated-ms":1735689600000i64,"last-column-id":2,"schemas":[serde_json::to_value(&metadata.schema).unwrap()],"current-schema-id":0,"partition-specs":[{"spec-id":0,"fields":[]}],"default-spec-id":0,"last-partition-id":999,"sort-orders":[{"order-id":0,"fields":[]}],"default-sort-order-id":0,"properties":{},"current-snapshot-id":99,"snapshots":[{"snapshot-id":99,"sequence-number":7,"timestamp-ms":1735689600000i64,"schema-id":0,"manifest-list":"metadata/list.avro","summary":{"operation":"append"}}],"refs":{"main":{"snapshot-id":99,"type":"branch"}},"snapshot-log":[],"metadata-log":[]});
    write(&root.join("metadata/manifest.avro"), &manifest.bytes)?;
    write(&root.join("metadata/list.avro"), &list.bytes)?;
    write(
        &root.join("metadata/selected.json"),
        &serde_json::to_vec(&json)?,
    )
}

/// Fresh current source plus two historical snapshots: one absent Manifest List,
/// and one real list/Manifest whose data bodies are absent. Capture must select
/// only current99 and must not acquire historical source authority.
pub fn write_history_row_fixture(root: &Path, bytes: &[u8], rows: u64) -> std::io::Result<()> {
    use std::io::Write;
    fn rewrite(original: &Path, target: &Path, update: impl Fn(&mut Value)) -> std::io::Result<()> {
        let bytes = std::fs::read(original)?;
        let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
        let writer = reader.writer_schema().clone();
        let metadata = reader
            .user_metadata()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>();
        let mut values = reader.collect::<Result<Vec<_>, _>>().unwrap();
        values.iter_mut().for_each(update);
        let refs = metadata
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect::<Vec<_>>();
        let fixture = fixtures::body(writer, values, &refs, Codec::Null);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)?
            .write_all(&fixture.bytes)
    }
    write_row_fixture(root, bytes, rows)?;
    rewrite(
        &root.join("metadata/manifest.avro"),
        &root.join("metadata/history-manifest.avro"),
        |value| {
            let Value::Record(fields) = value else {
                unreachable!()
            };
            let Value::Record(file) = &mut fields
                .iter_mut()
                .find(|(name, _)| name == "data_file")
                .unwrap()
                .1
            else {
                unreachable!()
            };
            file.iter_mut()
                .find(|(name, _)| name == "file_path")
                .unwrap()
                .1 = Value::String("data/missing-historical-body.parquet".into());
        },
    )?;
    let extent = std::fs::metadata(root.join("metadata/history-manifest.avro"))?.len();
    rewrite(
        &root.join("metadata/list.avro"),
        &root.join("metadata/history-list.avro"),
        |value| {
            let Value::Record(fields) = value else {
                unreachable!()
            };
            for (name, value) in fields {
                match name.as_str() {
                    "manifest_path" => {
                        *value = Value::String("metadata/history-manifest.avro".into())
                    }
                    "manifest_length" => *value = Value::Long(i64::try_from(extent).unwrap()),
                    "added_snapshot_id" => *value = Value::Long(97),
                    "sequence_number" | "min_sequence_number" => *value = Value::Long(5),
                    _ => (),
                }
            }
        },
    )?;
    let selected = root.join("metadata/selected.json");
    let mut metadata: serde_json::Value = serde_json::from_slice(&std::fs::read(&selected)?)?;
    metadata["snapshots"].as_array_mut().unwrap().extend([
        serde_json::json!({"snapshot-id":97,"sequence-number":5,"timestamp-ms":1735689599998i64,"schema-id":0,"manifest-list":"metadata/history-list.avro","summary":{"operation":"append"}}),
        serde_json::json!({"snapshot-id":98,"sequence-number":6,"timestamp-ms":1735689599999i64,"schema-id":0,"manifest-list":"metadata/missing-history-list.avro","summary":{"operation":"append"}}),
    ]);
    metadata["snapshot-log"] = serde_json::json!([
        {"timestamp-ms":1735689599998i64,"snapshot-id":97},
        {"timestamp-ms":1735689599999i64,"snapshot-id":98},
        {"timestamp-ms":1735689600000i64,"snapshot-id":99},
    ]);
    std::fs::write(selected, serde_json::to_vec(&metadata)?)
}

/// Explicit genuine-Job read/binding harness only; never installed by create.
pub mod ready_read;

/// Closed trusted fixture targets; never a request/source constructor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetadataFixtureMember {
    ManifestList,
    Manifest,
}
/// Rewrite a fresh unopened fixture with an ordinary non-reserved OCF metadata
/// value. Apache's actual writer emits a valid larger OCF; schema/records and
/// semantic metadata remain unchanged. If the Manifest grows, every real list
/// occurrence receives its new actual length. Setup is caller-owned, not C.
pub fn pad_metadata_fixture(
    root: &Path,
    member: MetadataFixtureMember,
    padding_bytes: usize,
) -> std::io::Result<usize> {
    if padding_bytes > 2 * 1024 * 1024 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    fn rewrite(
        path: &Path,
        padding: Option<usize>,
        manifest_length: Option<usize>,
    ) -> std::io::Result<usize> {
        let bytes = std::fs::read(path)?;
        let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
        let writer = reader.writer_schema().clone();
        let mut metadata = reader
            .user_metadata()
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<Vec<_>>();
        let mut values = reader.collect::<Result<Vec<_>, _>>().unwrap();
        if let Some(bytes) = padding {
            metadata.push(("prisena-test-padding".into(), vec![b'p'; bytes]));
        }
        if let Some(length) = manifest_length {
            for value in &mut values {
                let Value::Record(fields) = value else {
                    unreachable!()
                };
                fields
                    .iter_mut()
                    .find(|(name, _)| name == "manifest_length")
                    .unwrap()
                    .1 = Value::Long(i64::try_from(length).unwrap());
            }
        }
        let refs = metadata
            .iter()
            .map(|(key, value)| (key.as_str(), value.clone()))
            .collect::<Vec<_>>();
        let fixture = fixtures::body(writer, values, &refs, Codec::Null);
        std::fs::write(path, &fixture.bytes)?;
        Ok(fixture.bytes.len())
    }
    let relative = match member {
        MetadataFixtureMember::ManifestList => "metadata/list.avro",
        MetadataFixtureMember::Manifest => "metadata/manifest.avro",
    };
    let length = rewrite(&root.join(relative), Some(padding_bytes), None)?;
    if member == MetadataFixtureMember::Manifest {
        rewrite(&root.join("metadata/list.avro"), None, Some(length))?;
    }
    Ok(length)
}

/// Trusted parent fixture encodings; Snappy is a valid negative oracle only,
/// never an additional admitted native Complete codec.
#[derive(Clone, Copy, Debug)]
pub enum MetadataFixtureCodec {
    Null,
    RawDeflate,
    Snappy,
}
impl MetadataFixtureCodec {
    fn apache(self) -> Codec {
        match self {
            Self::Null => Codec::Null,
            Self::RawDeflate => Codec::Deflate(Default::default()),
            Self::Snappy => Codec::Snappy,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct MetadataFixtureEncoding {
    pub manifest_bytes: usize,
    pub list_bytes: usize,
}
/// Caller-owned parent setup. Uses actual Apache compression and updates every
/// real parent length to the new STORED Manifest bytes before writing the list.
pub fn recode_metadata_fixture(
    root: &Path,
    list: MetadataFixtureCodec,
    manifest: MetadataFixtureCodec,
) -> std::io::Result<MetadataFixtureEncoding> {
    recode_metadata_fixture_inner(root, list, manifest, false)
}
/// Valid raw Deflate OCF carrying an oversized decoded bytes value. Its small
/// stored body must fail Complete's decoded envelope before any official Schema
/// callback; this producer grants no admission or production constructor bill.
pub fn recode_metadata_decoded_limit_fixture(
    root: &Path,
) -> std::io::Result<MetadataFixtureEncoding> {
    recode_metadata_fixture_inner(
        root,
        MetadataFixtureCodec::RawDeflate,
        MetadataFixtureCodec::RawDeflate,
        true,
    )
}
fn recode_metadata_fixture_inner(
    root: &Path,
    list: MetadataFixtureCodec,
    manifest: MetadataFixtureCodec,
    decoded_limit: bool,
) -> std::io::Result<MetadataFixtureEncoding> {
    fn rewrite(
        path: &Path,
        codec: Codec,
        manifest_length: Option<usize>,
        decoded_limit: bool,
    ) -> std::io::Result<usize> {
        let bytes = std::fs::read(path)?;
        let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
        let writer = reader.writer_schema().clone();
        let metadata = reader
            .user_metadata()
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<Vec<_>>();
        let mut values = reader.collect::<Result<Vec<_>, _>>().unwrap();
        if let Some(length) = manifest_length {
            for value in &mut values {
                let Value::Record(fields) = value else {
                    unreachable!()
                };
                fields
                    .iter_mut()
                    .find(|(name, _)| name == "manifest_length")
                    .unwrap()
                    .1 = Value::Long(i64::try_from(length).unwrap());
            }
        }
        if decoded_limit {
            let Value::Record(fields) = &mut values[0] else {
                unreachable!()
            };
            let Value::Record(file) = &mut fields
                .iter_mut()
                .find(|(name, _)| name == "data_file")
                .unwrap()
                .1
            else {
                unreachable!()
            };
            let (_, key) = file
                .iter_mut()
                .find(|(name, _)| name == "key_metadata")
                .unwrap();
            *key = Value::Union(1, Box::new(Value::Bytes(vec![0; 2 * 1024 * 1024])));
        }
        let refs = metadata
            .iter()
            .map(|(key, value)| (key.as_str(), value.clone()))
            .collect::<Vec<_>>();
        let fixture = fixtures::body(writer, values, &refs, codec);
        std::fs::write(path, &fixture.bytes)?;
        Ok(fixture.bytes.len())
    }
    let manifest_bytes = rewrite(
        &root.join("metadata/manifest.avro"),
        manifest.apache(),
        None,
        decoded_limit,
    )?;
    let list_bytes = rewrite(
        &root.join("metadata/list.avro"),
        list.apache(),
        Some(manifest_bytes),
        false,
    )?;
    Ok(MetadataFixtureEncoding {
        manifest_bytes,
        list_bytes,
    })
}

/// Parent-only raw stream negatives inside otherwise valid captured OCF framing.
#[derive(Clone, Copy, Debug)]
pub enum MetadataDeflateFault {
    Trailing,
    Truncated,
    ReservedBlockType,
}
pub fn fault_metadata_deflate_fixture(
    root: &Path,
    member: MetadataFixtureMember,
    fault: MetadataDeflateFault,
) -> std::io::Result<()> {
    recode_metadata_fixture(
        root,
        MetadataFixtureCodec::RawDeflate,
        MetadataFixtureCodec::RawDeflate,
    )?;
    let relative = match member {
        MetadataFixtureMember::ManifestList => "metadata/list.avro",
        MetadataFixtureMember::Manifest => "metadata/manifest.avro",
    };
    let path = root.join(relative);
    let bytes = std::fs::read(&path)?;
    let header = prisena_ocf::inspect(
        &mut std::io::Cursor::new(&bytes),
        bytes.len() as u64,
        &prisena_ocf::OcfOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(header.blocks.len(), 1, "closed trusted fixture");
    assert_eq!(header.compression, "deflate");
    let block = &header.blocks[0];
    let mut payload = bytes[block.payload_offset as usize..block.sync_offset as usize].to_vec();
    match fault {
        MetadataDeflateFault::Trailing => payload.push(0),
        MetadataDeflateFault::Truncated => {
            payload.pop().unwrap();
        }
        MetadataDeflateFault::ReservedBlockType => payload[0] = 0x07,
    }
    fn long(out: &mut Vec<u8>, value: u64) {
        // Closed positive OCF lengths/counts, not a production parser.
        let mut value = value.checked_mul(2).unwrap();
        while value >= 128 {
            out.push((value as u8 & 0x7f) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }
    let mut changed = bytes[..block.offset as usize].to_vec();
    long(&mut changed, block.record_count);
    long(&mut changed, payload.len() as u64);
    changed.extend_from_slice(&payload);
    changed.extend_from_slice(&bytes[block.sync_offset as usize..]);
    std::fs::write(&path, &changed)?;
    if member == MetadataFixtureMember::Manifest {
        let path = root.join("metadata/list.avro");
        let bytes = std::fs::read(&path)?;
        let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
        let writer = reader.writer_schema().clone();
        let metadata = reader
            .user_metadata()
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<Vec<_>>();
        let mut values = reader.collect::<Result<Vec<_>, _>>().unwrap();
        for value in &mut values {
            let Value::Record(fields) = value else {
                unreachable!()
            };
            fields
                .iter_mut()
                .find(|(name, _)| name == "manifest_length")
                .unwrap()
                .1 = Value::Long(i64::try_from(changed.len()).unwrap());
        }
        let metadata = metadata
            .iter()
            .map(|(key, value)| (key.as_str(), value.clone()))
            .collect::<Vec<_>>();
        let fixture = fixtures::body(
            writer,
            values,
            &metadata,
            Codec::Deflate(Default::default()),
        );
        std::fs::write(path, fixture.bytes)?;
    }
    Ok(())
}

/// Parent oracle only: read actual stored files with the original Apache reader.
/// Cold Open children receive these counts, never construct this reader first.
pub fn metadata_fixture_record_counts(root: &Path) -> std::io::Result<(usize, usize)> {
    fn count(path: &Path) -> std::io::Result<usize> {
        let bytes = std::fs::read(path)?;
        let reader = apache_avro::Reader::new(bytes.as_slice()).unwrap();
        Ok(reader.collect::<Result<Vec<_>, _>>().unwrap().len())
    }
    Ok((
        count(&root.join("metadata/list.avro"))?,
        count(&root.join("metadata/manifest.avro"))?,
    ))
}

#[path = "capture_probe/equality_fixture.rs"]
mod equality_fixture;
pub use equality_fixture::{add_mixed_position_row_fixture, write_equality_row_fixture};

mod v1_metadata;
pub use v1_metadata::{V1MetadataFixture, write_v1_metadata_fixture};

#[path = "capture_probe/evolution_fixture.rs"]
mod evolution_fixture;
pub use evolution_fixture::{FlatEvolutionFixture, write_flat_evolution_row_fixture};

mod identity_fixture;
pub use identity_fixture::{IdentityPartitionFixture, write_identity_partition_row_fixture};

mod combination_fixture;
pub use combination_fixture::{
    EvolutionDeleteFamily, EvolutionDeleteOptions, write_evolution_delete_fixture,
};

/// Scoped synchronous observation only; no adapter/funding/source constructor.
pub mod footer_observation {
    pub use crate::footer_inspection::observation::{
        Handler, Kind, Observer, Stage, View, is_clear,
    };
}
