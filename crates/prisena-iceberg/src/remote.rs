use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Debug, Display, Formatter};
use std::ops::Range;
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use bytes::Bytes;
use iceberg::spec::{DataFileFormat, FormatVersion, Manifest, ManifestList, TableMetadata};
use url::Url;

use super::{
    ArtifactArena, EvidenceCounts, IcebergArena, IcebergManifestArtifact,
    IcebergManifestOccurrence, IcebergManifestPartitionSummary, IcebergMemberContent,
    IcebergMemberFormat, IcebergOpenError, IcebergOpenLimits, IcebergOverview, IcebergPageKind,
    IcebergPartitionField, IcebergPartitionSpecEvidence, IcebergQueryAvailability,
    IcebergRevisionRoot, IcebergSortField, IcebergSortOrderEvidence, IcebergTable, IdentityArena,
    IdentityBuild, bound_snapshot, content_label, effective_file_sequence, effective_sequence,
    entry_ref, make_namespace, manifest_ref, measure, metric_summary, occurrence_ref,
    partition_values, retained_value, schema_evidence, section, sha256_hex, status_label,
    usize_to_u64, validate_data_file_contract, validate_limits, validate_manifest_contract,
    validate_metadata_evidence_limits, value_ref,
};

type RemotePositiveObjects = BTreeMap<String, IcebergRemoteObject>;
type RemoteNegativeAbsences = BTreeMap<String, IcebergRemoteAbsence>;

/// Bounded format-owned recognition for one explicit remote JSON object. It
/// reads no store, follows no graph, and never guesses among sibling metadata
/// objects.
pub fn is_remote_iceberg_metadata_candidate(
    authorized_prefix: &str,
    metadata_object: &IcebergRemoteObject,
    metadata_bytes: &[u8],
) -> bool {
    let limits = IcebergOpenLimits::default();
    let Ok(authority) = AuthorizedRemotePrefix::parse(authorized_prefix) else {
        return false;
    };
    let Ok(location) = authority.authorize(&metadata_object.location, "metadata JSON") else {
        return false;
    };
    if !location.ends_with(".json")
        || metadata_object.revision.is_empty()
        || metadata_object.size != metadata_bytes.len() as u64
        || metadata_object.size > limits.metadata_bytes
    {
        return false;
    }
    let Ok(metadata) = serde_json::from_slice::<TableMetadata>(metadata_bytes) else {
        return false;
    };
    validate_remote_metadata(&authority, &metadata, limits).is_ok()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IcebergRemoteMemberFile {
    pub location: String,
    pub revision: String,
    pub content: IcebergMemberContent,
    pub format: IcebergMemberFormat,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IcebergRemoteActiveMemberSubject {
    pub file_ref: String,
    pub file_identity_ref: String,
    pub member: IcebergRemoteMemberFile,
    pub record_count: u64,
    pub file_size_in_bytes: u64,
}

/// One immutable positive object revision admitted by the caller-owned remote
/// authority. `revision` is an opaque conditional-read identity (for example,
/// a version ID plus ETag) whose grammar remains owned by that authority.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct IcebergRemoteObject {
    pub location: String,
    pub revision: String,
    pub size: u64,
}

/// One caller-owned negative observation that must remain absent throughout
/// Open and Query. Its opaque token binds the observation to the caller's
/// exact authority generation without exposing credentials here.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct IcebergRemoteAbsence {
    pub location: String,
    pub observation: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IcebergRemoteObservation {
    Present { revision: String, size: u64 },
    Missing { observation: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IcebergRemoteRead {
    pub bytes: Bytes,
    pub revision: String,
    pub size: u64,
}

/// Exact native-only representation account for the frozen remote object
/// closure. Structural Iceberg resources remain in the ordinary account.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IcebergRemoteClosureResourceVector {
    pub positive_object_revisions: u64,
    pub negative_absence_observations: u64,
    pub retained_identity_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IcebergRemoteClosureRetainedAudit {
    pub agrees: bool,
    pub recorded: IcebergRemoteClosureResourceVector,
    pub measured: IcebergRemoteClosureResourceVector,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IcebergRemoteStoreError {
    code: String,
}

impl IcebergRemoteStoreError {
    pub fn new(code: impl Into<String>) -> Self {
        Self { code: code.into() }
    }

    pub fn code(&self) -> &str {
        &self.code
    }
}

impl Display for IcebergRemoteStoreError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.code)
    }
}

impl std::error::Error for IcebergRemoteStoreError {}

/// Narrow revision-aware seam implemented by native remote authority. It has
/// no catalog, credential, list, default-chain, or mutation operation.
#[async_trait]
pub trait IcebergRemoteStore: Send + Sync {
    async fn observe(
        &self,
        location: &str,
    ) -> Result<IcebergRemoteObservation, IcebergRemoteStoreError>;

    async fn read_range(
        &self,
        object: &IcebergRemoteObject,
        range: Range<u64>,
    ) -> Result<IcebergRemoteRead, IcebergRemoteStoreError>;
}

/// Current-Snapshot selection over one explicit caller-provided metadata
/// object and byte value. No metadata directory or catalog is consulted.
pub struct IcebergCurrentRemoteOpen {
    pub authorized_prefix: String,
    pub metadata_object: IcebergRemoteObject,
    pub metadata_bytes: Bytes,
    pub positive_objects: Vec<IcebergRemoteObject>,
    pub negative_absences: Vec<IcebergRemoteAbsence>,
    pub store: Arc<dyn IcebergRemoteStore>,
    pub limits: IcebergOpenLimits,
}

/// Format-owned capture request. Only the explicit metadata object is known
/// initially; the Iceberg decoder discovers Manifest and member identities
/// through the caller's capture-mode store.
pub struct IcebergRemoteStageOpen {
    pub authorized_prefix: String,
    pub metadata_object: IcebergRemoteObject,
    pub metadata_bytes: Bytes,
    pub store: Arc<dyn IcebergRemoteStore>,
    pub limits: IcebergOpenLimits,
}

impl IcebergRemoteStageOpen {
    pub fn new(
        authorized_prefix: impl Into<String>,
        metadata_object: IcebergRemoteObject,
        metadata_bytes: Bytes,
        store: Arc<dyn IcebergRemoteStore>,
    ) -> Self {
        Self {
            authorized_prefix: authorized_prefix.into(),
            metadata_object,
            metadata_bytes,
            store,
            limits: IcebergOpenLimits::default(),
        }
    }
}

impl IcebergCurrentRemoteOpen {
    pub fn new(
        authorized_prefix: impl Into<String>,
        metadata_object: IcebergRemoteObject,
        metadata_bytes: Bytes,
        positive_objects: Vec<IcebergRemoteObject>,
        negative_absences: Vec<IcebergRemoteAbsence>,
        store: Arc<dyn IcebergRemoteStore>,
    ) -> Self {
        Self {
            authorized_prefix: authorized_prefix.into(),
            metadata_object,
            metadata_bytes,
            positive_objects,
            negative_absences,
            store,
            limits: IcebergOpenLimits::default(),
        }
    }
}

impl Debug for IcebergCurrentRemoteOpen {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IcebergCurrentRemoteOpen")
            .field("authorized_prefix", &self.authorized_prefix)
            .field("metadata_object", &self.metadata_object)
            .field(
                "metadata_bytes",
                &format_args!("[{} bytes]", self.metadata_bytes.len()),
            )
            .field("positive_object_count", &self.positive_objects.len())
            .field("negative_absence_count", &self.negative_absences.len())
            .field("store", &"[caller-owned revision-aware store]")
            .field("limits", &self.limits)
            .finish()
    }
}

/// Opaque selection consumed by the second exact remote Open.
pub struct IcebergRemoteSelection {
    authority: AuthorizedRemotePrefix,
    metadata_object: IcebergRemoteObject,
    metadata_bytes: Bytes,
    positive_objects: BTreeMap<String, IcebergRemoteObject>,
    negative_absences: BTreeMap<String, IcebergRemoteAbsence>,
    store: Arc<dyn IcebergRemoteStore>,
    selected_snapshot_id: i64,
    metadata_sha256: String,
    limits: IcebergOpenLimits,
    capture_missing_observations: bool,
}

/// Opaque output of explicit metadata selection for a one-pass staged Open.
pub struct IcebergRemoteStageSelection {
    inner: IcebergRemoteSelection,
}

/// Opaque decoded arena. Native authority freezes its capture-mode store
/// before sealing this value for Session publication.
pub struct IcebergStagedRemoteOpen {
    table: IcebergTable,
}

impl IcebergRemoteSelection {
    pub fn selected_snapshot_id(&self) -> i64 {
        self.selected_snapshot_id
    }

    pub fn metadata_sha256(&self) -> &str {
        &self.metadata_sha256
    }
}

impl Debug for IcebergRemoteSelection {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IcebergRemoteSelection")
            .field("authorized_prefix", &self.authority.canonical)
            .field("metadata_object", &self.metadata_object)
            .field(
                "metadata_bytes",
                &format_args!("[{} bytes]", self.metadata_bytes.len()),
            )
            .field("positive_object_count", &self.positive_objects.len())
            .field("negative_absence_count", &self.negative_absences.len())
            .field("selected_snapshot_id", &self.selected_snapshot_id)
            .field("metadata_sha256", &self.metadata_sha256)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl IcebergTable {
    pub fn select_current_remote(
        request: IcebergCurrentRemoteOpen,
    ) -> Result<IcebergRemoteSelection, IcebergOpenError> {
        select_remote_metadata(request, true, false)
    }

    pub fn select_current_remote_stage(
        request: IcebergRemoteStageOpen,
    ) -> Result<IcebergRemoteStageSelection, IcebergOpenError> {
        let metadata_object = request.metadata_object.clone();
        let selection = select_remote_metadata(
            IcebergCurrentRemoteOpen {
                authorized_prefix: request.authorized_prefix,
                metadata_object,
                metadata_bytes: request.metadata_bytes,
                positive_objects: vec![request.metadata_object],
                negative_absences: Vec::new(),
                store: request.store,
                limits: request.limits,
            },
            false,
            true,
        )?;
        Ok(IcebergRemoteStageSelection { inner: selection })
    }

    pub async fn stage_remote_open(
        selection: IcebergRemoteStageSelection,
    ) -> Result<IcebergStagedRemoteOpen, IcebergOpenError> {
        let table = Self::open_selected_remote_internal(selection.inner).await?;
        Ok(IcebergStagedRemoteOpen { table })
    }

    pub async fn seal_staged_remote(
        staged: IcebergStagedRemoteOpen,
    ) -> Result<Self, IcebergOpenError> {
        let source = staged.table.arena.remote_source.as_ref().ok_or_else(|| {
            IcebergOpenError::RemoteClosure(
                "staged remote arena has no caller-owned source".to_owned(),
            )
        })?;
        source.validate().await?;
        Ok(staged.table)
    }

    pub async fn open_selected_remote(
        selection: IcebergRemoteSelection,
    ) -> Result<Self, IcebergOpenError> {
        if selection.capture_missing_observations {
            return Err(IcebergOpenError::RemoteClosure(
                "capture selection must pass through stage_remote_open".to_owned(),
            ));
        }
        Self::open_selected_remote_internal(selection).await
    }

    async fn open_selected_remote_internal(
        mut selection: IcebergRemoteSelection,
    ) -> Result<Self, IcebergOpenError> {
        let captured = selection.capture_missing_observations;
        let table = open_selected_remote_arena(&mut selection).await?;
        if !captured {
            let source = table.arena.remote_source.as_ref().ok_or_else(|| {
                IcebergOpenError::RemoteClosure("exact remote arena has no source".to_owned())
            })?;
            source.validate().await?;
        }
        Ok(table)
    }
}

fn select_remote_metadata(
    request: IcebergCurrentRemoteOpen,
    require_manifest_list_observation: bool,
    capture_missing_observations: bool,
) -> Result<IcebergRemoteSelection, IcebergOpenError> {
    validate_limits(request.limits)?;
    let authority = AuthorizedRemotePrefix::parse(&request.authorized_prefix)?;
    let metadata_location =
        authority.authorize(&request.metadata_object.location, "metadata JSON")?;
    if !metadata_location.ends_with(".json") {
        return Err(IcebergOpenError::MetadataLocation(
            "explicit remote metadata object must have a .json suffix".to_owned(),
        ));
    }
    if request.metadata_object.revision.is_empty() {
        return Err(IcebergOpenError::RemoteClosure(
            "metadata object revision must not be empty".to_owned(),
        ));
    }
    let metadata_size = u64::try_from(request.metadata_bytes.len())
        .map_err(|_| IcebergOpenError::RetainedMeasurementOverflow)?;
    if metadata_size != request.metadata_object.size {
        return Err(IcebergOpenError::RemoteClosure(format!(
            "metadata byte length {metadata_size} differs from observed size {}",
            request.metadata_object.size
        )));
    }
    if metadata_size > request.limits.metadata_bytes {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "metadata JSON",
            observed: metadata_size,
            limit: request.limits.metadata_bytes,
        });
    }

    let (positive_objects, negative_absences) = build_closure(
        &authority,
        &request.metadata_object,
        request.positive_objects,
        request.negative_absences,
    )?;
    let metadata: TableMetadata = serde_json::from_slice(&request.metadata_bytes)
        .map_err(|error| IcebergOpenError::MetadataDecode(error.to_string()))?;
    if metadata.format_version() == FormatVersion::V3 {
        return Err(IcebergOpenError::UnsupportedV3);
    }
    if metadata.encryption_keys_iter().next().is_some() {
        return Err(IcebergOpenError::EncryptionUnsupported {
            scope: "table metadata",
        });
    }
    if metadata.statistics_iter().next().is_some()
        || metadata.partition_statistics_iter().next().is_some()
    {
        return Err(IcebergOpenError::ManifestContract {
            manifest: request.metadata_object.location.clone(),
            reason: "statistics/Puffin sidecars are not admitted by the remote Iceberg slice"
                .to_owned(),
        });
    }
    authority.authorize(metadata.location(), "table location")?;
    let snapshot = metadata
        .current_snapshot()
        .ok_or(IcebergOpenError::MissingCurrentSnapshot)?;
    let snapshot_id = snapshot.snapshot_id();
    if let Some(main) = metadata.snapshot_for_ref("main")
        && main.snapshot_id() != snapshot_id
    {
        return Err(IcebergOpenError::MainReferenceMismatch {
            current: snapshot_id,
            main: main.snapshot_id(),
        });
    }
    if snapshot.encryption_key_id().is_some() {
        return Err(IcebergOpenError::EncryptionUnsupported {
            scope: "manifest list",
        });
    }
    validate_metadata_evidence_limits(&metadata, snapshot, request.limits)?;
    let manifest_list = authority.authorize(snapshot.manifest_list(), "manifest list")?;
    if require_manifest_list_observation && !positive_objects.contains_key(&manifest_list) {
        return Err(IcebergOpenError::RemoteClosure(format!(
            "bound manifest list {manifest_list} has no positive object revision"
        )));
    }
    let metadata_sha256 = sha256_hex(&request.metadata_bytes);
    Ok(IcebergRemoteSelection {
        authority,
        metadata_object: request.metadata_object,
        metadata_bytes: request.metadata_bytes,
        positive_objects,
        negative_absences,
        store: request.store,
        selected_snapshot_id: snapshot_id,
        metadata_sha256,
        limits: request.limits,
        capture_missing_observations,
    })
}

async fn open_selected_remote_arena(
    selection: &mut IcebergRemoteSelection,
) -> Result<IcebergTable, IcebergOpenError> {
    let metadata_raw = read_exact_object(
        selection.store.as_ref(),
        &selection.metadata_object,
        selection.limits.metadata_bytes,
        "metadata JSON",
    )
    .await?;
    let opened_sha256 = sha256_hex(&metadata_raw);
    if opened_sha256 != selection.metadata_sha256
        || metadata_raw.as_ref() != selection.metadata_bytes.as_ref()
    {
        return Err(IcebergOpenError::MetadataRevisionMismatch {
            selected_sha256: selection.metadata_sha256.clone(),
            opened_sha256,
        });
    }
    let metadata: TableMetadata = serde_json::from_slice(&metadata_raw)
        .map_err(|error| IcebergOpenError::MetadataDecode(error.to_string()))?;
    validate_remote_metadata(&selection.authority, &metadata, selection.limits)?;
    let snapshot = metadata
        .current_snapshot()
        .ok_or(IcebergOpenError::MissingCurrentSnapshot)?;
    if snapshot.snapshot_id() != selection.selected_snapshot_id {
        return Err(IcebergOpenError::SnapshotMismatch {
            expected: selection.selected_snapshot_id,
            actual: snapshot.snapshot_id(),
        });
    }

    let selected_schema = snapshot
        .schema(&metadata)
        .map_err(|error| IcebergOpenError::MetadataDecode(error.to_string()))?;
    let (bound_snapshot, snapshot_summary) = bound_snapshot(
        snapshot,
        metadata.uuid().to_string(),
        opened_sha256,
        &selected_schema,
    );
    let (schema_evidence, schema_fields) =
        schema_evidence(&selected_schema, selection.limits.schema_fields)?;
    let mut partition_specs = metadata
        .partition_specs_iter()
        .map(|spec| IcebergPartitionSpecEvidence {
            spec_id: spec.spec_id(),
            is_default: spec.spec_id() == metadata.default_partition_spec_id(),
            fields: spec
                .fields()
                .iter()
                .map(|field| IcebergPartitionField {
                    source_id: field.source_id,
                    field_id: field.field_id,
                    name: field.name.clone(),
                    transform: field.transform.to_string(),
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    partition_specs.sort_by_key(|spec| spec.spec_id);
    let mut sort_orders = metadata
        .sort_orders_iter()
        .map(|order| IcebergSortOrderEvidence {
            order_id: order.order_id.to_string(),
            is_default: order.order_id == metadata.default_sort_order_id(),
            fields: order
                .fields
                .iter()
                .map(|field| IcebergSortField {
                    source_id: field.source_id,
                    transform: field.transform.to_string(),
                    direction: field.direction.to_string(),
                    null_order: field.null_order.to_string(),
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    sort_orders.sort_by_key(|order| {
        order
            .order_id
            .parse::<i64>()
            .expect("Iceberg SortOrder ID projection is canonical decimal")
    });

    let namespace = make_namespace(metadata.uuid().to_string().as_str(), &metadata_raw);
    let metadata_location = selection
        .authority
        .authorize(&selection.metadata_object.location, "metadata JSON")?;
    let manifest_list_location = selection
        .authority
        .authorize(snapshot.manifest_list(), "manifest list")?;
    let manifest_list_object =
        require_positive_observation(selection, &manifest_list_location, "manifest list").await?;
    let manifest_list_raw = read_exact_object(
        selection.store.as_ref(),
        &manifest_list_object,
        selection.limits.manifest_list_bytes,
        "manifest list",
    )
    .await?;
    let manifest_list =
        ManifestList::parse_with_version(&manifest_list_raw, metadata.format_version())
            .map_err(|error| IcebergOpenError::ManifestListDecode(error.to_string()))?;
    if manifest_list.entries().len() > selection.limits.manifest_count {
        return Err(IcebergOpenError::BoundExceeded {
            scope: "manifest occurrence count",
            observed: usize_to_u64(manifest_list.entries().len())?,
            limit: usize_to_u64(selection.limits.manifest_count)?,
        });
    }

    let mut used_positive =
        BTreeSet::from([metadata_location.clone(), manifest_list_location.clone()]);
    let mut used_negative = BTreeSet::new();
    let mut retained_values = Vec::new();
    let metadata_value_ref = value_ref(&namespace, retained_values.len());
    retained_values.push(retained_value(
        metadata_value_ref,
        "metadata JSON",
        "application/json",
        metadata_raw.to_vec(),
    ));
    let manifest_list_value_ref = value_ref(&namespace, retained_values.len());
    retained_values.push(retained_value(
        manifest_list_value_ref,
        "manifest list Avro",
        "application/avro",
        manifest_list_raw.to_vec(),
    ));

    let mut occurrences = Vec::with_capacity(manifest_list.entries().len());
    let mut artifact_by_location = BTreeMap::<String, usize>::new();
    let mut artifacts = Vec::<ArtifactArena>::new();
    let mut entries = Vec::new();
    let mut identities = BTreeMap::<String, IdentityBuild>::new();
    let mut total_manifest_bytes = 0_u64;

    for (occurrence_index, manifest_file) in manifest_list.entries().iter().enumerate() {
        if manifest_file.key_metadata.is_some() {
            return Err(IcebergOpenError::EncryptionUnsupported { scope: "Manifest" });
        }
        let manifest_location = selection
            .authority
            .authorize(&manifest_file.manifest_path, "Manifest")?;
        let manifest_object =
            require_positive_observation(selection, &manifest_location, "Manifest").await?;
        used_positive.insert(manifest_location.clone());
        let artifact_index = if let Some(index) = artifact_by_location.get(&manifest_location) {
            if artifacts[*index].listed_contract != *manifest_file {
                return Err(IcebergOpenError::ManifestContract {
                    manifest: manifest_file.manifest_path.clone(),
                    reason: "the same Manifest path has conflicting manifest-list declarations"
                        .to_owned(),
                });
            }
            *index
        } else {
            let raw = read_exact_object(
                selection.store.as_ref(),
                &manifest_object,
                selection.limits.manifest_bytes_each,
                "Manifest",
            )
            .await?;
            if manifest_file.manifest_length < 0
                || u64::try_from(manifest_file.manifest_length).ok()
                    != Some(usize_to_u64(raw.len())?)
            {
                return Err(IcebergOpenError::ManifestContract {
                    manifest: manifest_file.manifest_path.clone(),
                    reason: format!(
                        "manifest-list length {} differs from observed length {}",
                        manifest_file.manifest_length,
                        raw.len()
                    ),
                });
            }
            total_manifest_bytes = total_manifest_bytes
                .checked_add(usize_to_u64(raw.len())?)
                .ok_or(IcebergOpenError::RetainedMeasurementOverflow)?;
            if total_manifest_bytes > selection.limits.total_manifest_bytes {
                return Err(IcebergOpenError::BoundExceeded {
                    scope: "total Manifest bytes",
                    observed: total_manifest_bytes,
                    limit: selection.limits.total_manifest_bytes,
                });
            }
            let manifest =
                Manifest::parse_avro(&raw).map_err(|error| IcebergOpenError::ManifestDecode {
                    manifest: manifest_file.manifest_path.clone(),
                    reason: error.to_string(),
                })?;
            validate_manifest_contract(manifest_file, &manifest)?;
            let new_index = artifacts.len();
            let manifest_ref = manifest_ref(&namespace, new_index);
            let retained_value_ref = value_ref(&namespace, retained_values.len());
            let sha256 = sha256_hex(&raw);
            let byte_length = raw.len().to_string();
            retained_values.push(retained_value(
                retained_value_ref.clone(),
                format!("Manifest {new_index} Avro"),
                "application/avro",
                raw.to_vec(),
            ));
            let mut artifact_entry_indices = Vec::with_capacity(manifest.entries().len());
            for (entry_ordinal, entry) in manifest.entries().iter().enumerate() {
                if entries.len() >= selection.limits.entry_count {
                    return Err(IcebergOpenError::BoundExceeded {
                        scope: "Manifest entry count",
                        observed: usize_to_u64(entries.len() + 1)?,
                        limit: usize_to_u64(selection.limits.entry_count)?,
                    });
                }
                let data_file = entry.data_file();
                validate_data_file_contract(
                    data_file,
                    manifest.metadata().schema(),
                    &selected_schema,
                )?;
                selection
                    .authority
                    .authorize(data_file.file_path(), "member file")?;
                let identity_index = identities.len();
                let build = identities
                    .entry(data_file.file_path().to_owned())
                    .or_insert_with(|| IdentityBuild::new(identity_index, data_file, &namespace));
                build.observe(entry.status(), data_file)?;
                let evidence = super::IcebergManifestEntry {
                    entry_ref: entry_ref(&namespace, entries.len()),
                    manifest_ref: manifest_ref.clone(),
                    ordinal: entry_ordinal.to_string(),
                    status: status_label(entry.status()).to_owned(),
                    snapshot_id: Some(
                        entry
                            .snapshot_id()
                            .unwrap_or(manifest_file.added_snapshot_id)
                            .to_string(),
                    ),
                    sequence_number: effective_sequence(entry, manifest_file)
                        .map(|value| value.to_string()),
                    file_sequence_number: effective_file_sequence(entry, manifest_file)
                        .map(|value| value.to_string()),
                    file_identity_ref: build.identity_ref.clone(),
                    content: content_label(data_file.content_type()).to_owned(),
                    file_format: data_file.file_format().to_string(),
                    record_count: data_file.record_count().to_string(),
                    file_size_in_bytes: data_file.file_size_in_bytes().to_string(),
                    partition: partition_values(&manifest, data_file)?,
                    metrics: metric_summary(data_file)?,
                };
                artifact_entry_indices.push(entries.len());
                entries.push(evidence);
            }
            artifacts.push(ArtifactArena {
                canonical_path: std::path::PathBuf::new(),
                remote_location: Some(manifest_location.clone()),
                evidence: IcebergManifestArtifact {
                    manifest_ref,
                    manifest_location: manifest_file.manifest_path.clone(),
                    sha256,
                    byte_length,
                    schema_id: manifest.metadata().schema_id(),
                    partition_spec_id: manifest.metadata().partition_spec().spec_id(),
                    content: manifest.metadata().content().to_string(),
                    entry_count: manifest.entries().len().to_string(),
                    retained_value_ref,
                },
                entry_indices: artifact_entry_indices,
                listed_contract: manifest_file.clone(),
            });
            artifact_by_location.insert(manifest_location, new_index);
            new_index
        };

        occurrences.push(IcebergManifestOccurrence {
            occurrence_ref: occurrence_ref(&namespace, occurrence_index),
            ordinal: occurrence_index.to_string(),
            manifest_ref: artifacts[artifact_index].evidence.manifest_ref.clone(),
            manifest_location: manifest_file.manifest_path.clone(),
            manifest_length: manifest_file.manifest_length.to_string(),
            partition_spec_id: manifest_file.partition_spec_id,
            content: manifest_file.content.to_string(),
            sequence_number: manifest_file.sequence_number.to_string(),
            min_sequence_number: manifest_file.min_sequence_number.to_string(),
            added_snapshot_id: manifest_file.added_snapshot_id.to_string(),
            added_files_count: manifest_file
                .added_files_count
                .map(|value| value.to_string()),
            existing_files_count: manifest_file
                .existing_files_count
                .map(|value| value.to_string()),
            deleted_files_count: manifest_file
                .deleted_files_count
                .map(|value| value.to_string()),
            added_rows_count: manifest_file
                .added_rows_count
                .map(|value| value.to_string()),
            existing_rows_count: manifest_file
                .existing_rows_count
                .map(|value| value.to_string()),
            deleted_rows_count: manifest_file
                .deleted_rows_count
                .map(|value| value.to_string()),
            partitions: manifest_file
                .partitions
                .as_deref()
                .unwrap_or_default()
                .iter()
                .enumerate()
                .map(|(ordinal, summary)| IcebergManifestPartitionSummary {
                    ordinal: ordinal.to_string(),
                    contains_null: summary.contains_null,
                    contains_nan: summary.contains_nan,
                    lower_bound_base64: summary
                        .lower_bound
                        .as_deref()
                        .map(|value| base64::engine::general_purpose::STANDARD.encode(value)),
                    upper_bound_base64: summary
                        .upper_bound
                        .as_deref()
                        .map(|value| base64::engine::general_purpose::STANDARD.encode(value)),
                })
                .collect(),
        });
    }

    let mut identity_arenas = Vec::with_capacity(identities.len());
    for (_, build) in identities {
        identity_arenas.push(
            finish_remote_identity(build, selection, &mut used_positive, &mut used_negative)
                .await?,
        );
    }
    identity_arenas.sort_by(|left, right| {
        left.evidence
            .file_identity_ref
            .cmp(&right.evidence.file_identity_ref)
    });
    require_exact_closure(selection, &used_positive, &used_negative)?;
    validate_remote_closure(selection).await?;

    let active_data_files = identity_arenas
        .iter()
        .filter(|identity| identity.is_active() && identity.evidence.content == "data")
        .count();
    let active_delete_files = identity_arenas
        .iter()
        .filter(|identity| identity.is_active() && identity.evidence.content != "data")
        .count();
    let query = IcebergQueryAvailability::for_members(&identity_arenas);
    let overview = IcebergOverview {
        format_version: match metadata.format_version() {
            FormatVersion::V1 => 1,
            FormatVersion::V2 => 2,
            FormatVersion::V3 => unreachable!("v3 rejected before publication"),
        },
        metadata_location: metadata_location.clone(),
        table_location: metadata.location().to_owned(),
        bound_snapshot: bound_snapshot.clone(),
        manifest_occurrences: occurrences.len().to_string(),
        manifest_artifacts: artifacts.len().to_string(),
        manifest_entries: entries.len().to_string(),
        file_identities: identity_arenas.len().to_string(),
        active_data_files: active_data_files.to_string(),
        active_delete_files: active_delete_files.to_string(),
        query: query.clone(),
    };
    let root_projection = IcebergRevisionRoot {
        bound_snapshot,
        selected_schema: schema_evidence,
        partition_spec_count: partition_specs.len().to_string(),
        sort_order_count: sort_orders.len().to_string(),
        sections: vec![
            section(IcebergPageKind::SnapshotSummary, snapshot_summary.len()),
            section(IcebergPageKind::SchemaFields, schema_fields.len()),
            section(IcebergPageKind::PartitionSpecs, partition_specs.len()),
            section(IcebergPageKind::SortOrders, sort_orders.len()),
            section(IcebergPageKind::ManifestOccurrences, occurrences.len()),
            section(IcebergPageKind::ManifestArtifacts, artifacts.len()),
            section(IcebergPageKind::ManifestEntries, entries.len()),
            section(IcebergPageKind::FileIdentities, identity_arenas.len()),
            section(IcebergPageKind::RetainedValues, retained_values.len()),
        ],
        retained_value_count: retained_values.len().to_string(),
        query,
    };
    let recorded = measure(
        &retained_values,
        EvidenceCounts {
            snapshot_summary_entries: snapshot_summary.len(),
            schema_fields: schema_fields.len(),
            partition_specs: partition_specs.len(),
            partition_spec_fields: partition_specs.iter().try_fold(0_usize, |total, spec| {
                total
                    .checked_add(spec.fields.len())
                    .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
            })?,
            sort_orders: sort_orders.len(),
            sort_fields: sort_orders.iter().try_fold(0_usize, |total, order| {
                total
                    .checked_add(order.fields.len())
                    .ok_or(IcebergOpenError::RetainedMeasurementOverflow)
            })?,
            manifest_occurrences: occurrences.len(),
            manifest_artifacts: artifacts.len(),
            manifest_entries: entries.len(),
            file_identities: identity_arenas.len(),
            active_file_references: identity_arenas
                .iter()
                .filter(|identity| identity.is_active())
                .count(),
        },
    )?;
    let recorded_closure =
        measure_remote_closure(&selection.positive_objects, &selection.negative_absences)?;
    let source = Arc::new(IcebergRemoteArenaSource {
        authority: selection.authority.clone(),
        metadata_location,
        manifest_list_location,
        positive_objects: selection.positive_objects.clone(),
        negative_absences: selection.negative_absences.clone(),
        store: Arc::clone(&selection.store),
        recorded: recorded_closure,
    });
    let arena = IcebergArena {
        local_root: None,
        metadata_path: std::path::PathBuf::new(),
        manifest_list_path: std::path::PathBuf::new(),
        overview,
        root: root_projection,
        snapshot_summary,
        schema_fields,
        partition_specs,
        sort_orders,
        occurrences,
        artifacts,
        entries,
        identities: identity_arenas,
        retained_values,
        recorded,
        remote_source: Some(source),
    };
    let measured = arena.measure()?;
    if recorded != measured {
        return Err(IcebergOpenError::RetainedMeasurementOverflow);
    }
    Ok(IcebergTable {
        arena: Arc::new(arena),
    })
}

impl IcebergTable {
    pub async fn open_current_remote(
        request: IcebergCurrentRemoteOpen,
    ) -> Result<Self, IcebergOpenError> {
        let selection = Self::select_current_remote(request)?;
        Self::open_selected_remote(selection).await
    }

    pub fn remeasure_remote_closure_audit(
        &self,
    ) -> Result<Option<IcebergRemoteClosureRetainedAudit>, IcebergOpenError> {
        let Some(source) = self.arena.remote_source.as_ref() else {
            return Ok(None);
        };
        let measured = measure_remote_closure(&source.positive_objects, &source.negative_absences)?;
        Ok(Some(IcebergRemoteClosureRetainedAudit {
            agrees: measured == source.recorded,
            recorded: source.recorded,
            measured,
        }))
    }

    /// Rebuild the exact provider through a freshly reacquired caller store.
    /// The retained closure stays immutable; only the authority generation
    /// behind the narrow store seam is replaced.
    pub async fn query_provider_with_remote_store(
        &self,
        store: Arc<dyn IcebergRemoteStore>,
    ) -> Result<super::IcebergQueryProvider, super::IcebergQueryError> {
        let source = self.arena.remote_source.as_ref().ok_or_else(|| {
            super::IcebergQueryError::Provider(
                "local Iceberg tables do not accept a remote store".to_owned(),
            )
        })?;
        let rebound = Arc::new(source.with_store(store));
        super::query::build_remote_query_provider(self, rebound).await
    }

    /// Revalidate the complete retained positive and negative object closure
    /// through a freshly reacquired caller-owned store. Worker composition
    /// uses this after child capture and before Session publication, while
    /// retaining no credential capability in the public interface.
    pub async fn validate_remote_closure_with_store(
        &self,
        store: Arc<dyn IcebergRemoteStore>,
    ) -> Result<(), IcebergOpenError> {
        let source = self.arena.remote_source.as_ref().ok_or_else(|| {
            IcebergOpenError::RemoteClosure(
                "local Iceberg tables do not accept a remote store".to_owned(),
            )
        })?;
        source.with_store(store).validate().await
    }
}

#[derive(Clone, Debug)]
struct AuthorizedRemotePrefix {
    url: Url,
    canonical: String,
    path: String,
}

pub(crate) struct IcebergRemoteArenaSource {
    authority: AuthorizedRemotePrefix,
    pub(crate) metadata_location: String,
    pub(crate) manifest_list_location: String,
    pub(crate) positive_objects: BTreeMap<String, IcebergRemoteObject>,
    pub(crate) negative_absences: BTreeMap<String, IcebergRemoteAbsence>,
    pub(crate) store: Arc<dyn IcebergRemoteStore>,
    recorded: IcebergRemoteClosureResourceVector,
}

impl Debug for IcebergRemoteArenaSource {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IcebergRemoteArenaSource")
            .field("authority", &self.authority.canonical)
            .field("metadata_location", &self.metadata_location)
            .field("manifest_list_location", &self.manifest_list_location)
            .field("positive_object_count", &self.positive_objects.len())
            .field("negative_absence_count", &self.negative_absences.len())
            .field("recorded", &self.recorded)
            .field("store", &"[caller-owned revision-aware store]")
            .finish()
    }
}

impl IcebergRemoteArenaSource {
    fn with_store(&self, store: Arc<dyn IcebergRemoteStore>) -> Self {
        Self {
            authority: self.authority.clone(),
            metadata_location: self.metadata_location.clone(),
            manifest_list_location: self.manifest_list_location.clone(),
            positive_objects: self.positive_objects.clone(),
            negative_absences: self.negative_absences.clone(),
            store,
            recorded: self.recorded,
        }
    }

    pub(crate) fn authorize(
        &self,
        location: &str,
        scope: &'static str,
    ) -> Result<String, IcebergOpenError> {
        self.authority.authorize(location, scope)
    }

    pub(crate) async fn validate(&self) -> Result<(), IcebergOpenError> {
        if measure_remote_closure(&self.positive_objects, &self.negative_absences)? != self.recorded
        {
            return Err(IcebergOpenError::RemoteClosure(
                "remote retained-closure remeasurement disagrees".to_owned(),
            ));
        }
        for object in self.positive_objects.values() {
            observe_positive(self.store.as_ref(), object).await?;
        }
        for absence in self.negative_absences.values() {
            observe_absence(self.store.as_ref(), absence).await?;
        }
        Ok(())
    }

    pub(crate) async fn validate_object(
        &self,
        object: &IcebergRemoteObject,
    ) -> Result<(), IcebergOpenError> {
        observe_positive(self.store.as_ref(), object).await
    }

    pub(crate) async fn read_range(
        &self,
        object: &IcebergRemoteObject,
        range: Range<u64>,
    ) -> Result<Bytes, IcebergOpenError> {
        if range.start > range.end || range.end > object.size {
            return Err(IcebergOpenError::RemoteClosure(format!(
                "read range {}..{} exceeds {} at {}",
                range.start, range.end, object.size, object.location
            )));
        }
        observe_positive(self.store.as_ref(), object).await?;
        let expected_length = range.end - range.start;
        let read = self
            .store
            .read_range(object, range)
            .await
            .map_err(|error| IcebergOpenError::RemoteStore {
                location: object.location.clone(),
                reason: error.code,
            })?;
        let observed_length = u64::try_from(read.bytes.len())
            .map_err(|_| IcebergOpenError::RetainedMeasurementOverflow)?;
        if read.revision != object.revision
            || read.size != object.size
            || observed_length != expected_length
        {
            return Err(IcebergOpenError::RemoteRevision {
                location: object.location.clone(),
                expected: format!(
                    "{}@{} ({} range bytes)",
                    object.revision, object.size, expected_length
                ),
                observed: format!(
                    "{}@{} ({} range bytes)",
                    read.revision, read.size, observed_length
                ),
            });
        }
        Ok(read.bytes)
    }
}

impl AuthorizedRemotePrefix {
    fn parse(value: &str) -> Result<Self, IcebergOpenError> {
        let mut url = Url::parse(value)
            .map_err(|error| IcebergOpenError::RemoteAuthority(error.to_string()))?;
        if url.scheme() == "file" || url.cannot_be_a_base() || url.host_str().is_none() {
            return Err(IcebergOpenError::RemoteAuthority(
                "authority must be an absolute non-file hierarchical URL".to_owned(),
            ));
        }
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(IcebergOpenError::RemoteAuthority(
                "authority must not contain userinfo, query, or fragment".to_owned(),
            ));
        }
        reject_ambiguous_remote_path(url.path())?;
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&path);
        let canonical = url.to_string().trim_end_matches('/').to_owned();
        Ok(Self {
            url,
            canonical,
            path,
        })
    }

    fn authorize(&self, value: &str, scope: &'static str) -> Result<String, IcebergOpenError> {
        let url = Url::parse(value).map_err(|error| IcebergOpenError::ReferencedLocation {
            scope,
            location: value.to_owned(),
            reason: format!("remote location must be an absolute URL: {error}"),
        })?;
        if url.scheme() != self.url.scheme()
            || url.host_str() != self.url.host_str()
            || url.port_or_known_default() != self.url.port_or_known_default()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(IcebergOpenError::ReferencedLocation {
                scope,
                location: value.to_owned(),
                reason: "location escapes the authorized remote scheme/authority".to_owned(),
            });
        }
        reject_ambiguous_remote_path(url.path()).map_err(|error| {
            IcebergOpenError::ReferencedLocation {
                scope,
                location: value.to_owned(),
                reason: error.to_string(),
            }
        })?;
        let candidate_path = url.path().trim_end_matches('/');
        let contained = candidate_path == self.path
            || (candidate_path.starts_with(&self.path)
                && candidate_path.as_bytes().get(self.path.len()) == Some(&b'/'));
        if !contained {
            return Err(IcebergOpenError::ReferencedLocation {
                scope,
                location: value.to_owned(),
                reason: "location escapes the authorized remote prefix".to_owned(),
            });
        }
        Ok(url.to_string().trim_end_matches('/').to_owned())
    }
}

fn reject_ambiguous_remote_path(path: &str) -> Result<(), IcebergOpenError> {
    let lower = path.to_ascii_lowercase();
    if path.contains('\\')
        || path.chars().any(char::is_control)
        || lower.contains("%2e")
        || lower.contains("%2f")
        || lower.contains("%5c")
    {
        return Err(IcebergOpenError::RemoteAuthority(
            "encoded dot/slash, backslash, and control path forms are not admitted".to_owned(),
        ));
    }
    Ok(())
}

fn build_closure(
    authority: &AuthorizedRemotePrefix,
    metadata: &IcebergRemoteObject,
    positives: Vec<IcebergRemoteObject>,
    negatives: Vec<IcebergRemoteAbsence>,
) -> Result<(RemotePositiveObjects, RemoteNegativeAbsences), IcebergOpenError> {
    let mut positive_map = BTreeMap::new();
    for mut object in positives {
        let location = authority.authorize(&object.location, "positive object revision")?;
        if object.revision.is_empty() {
            return Err(IcebergOpenError::RemoteClosure(format!(
                "positive object {location} has an empty revision"
            )));
        }
        object.location = location.clone();
        if positive_map.insert(location.clone(), object).is_some() {
            return Err(IcebergOpenError::RemoteClosure(format!(
                "duplicate positive object observation for {location}"
            )));
        }
    }
    let metadata_location = authority.authorize(&metadata.location, "metadata JSON")?;
    match positive_map.get(&metadata_location) {
        Some(object) if object == metadata => {}
        Some(_) => {
            return Err(IcebergOpenError::RemoteClosure(
                "metadata object conflicts with its positive observation".to_owned(),
            ));
        }
        None => {
            return Err(IcebergOpenError::RemoteClosure(
                "metadata object is absent from positive observations".to_owned(),
            ));
        }
    }

    let mut negative_map = BTreeMap::new();
    for mut absence in negatives {
        let location = authority.authorize(&absence.location, "negative absence observation")?;
        if absence.observation.is_empty() {
            return Err(IcebergOpenError::RemoteClosure(format!(
                "negative absence {location} has an empty observation token"
            )));
        }
        if positive_map.contains_key(&location) {
            return Err(IcebergOpenError::RemoteClosure(format!(
                "{location} is both positively present and negatively absent"
            )));
        }
        absence.location = location.clone();
        if negative_map.insert(location.clone(), absence).is_some() {
            return Err(IcebergOpenError::RemoteClosure(format!(
                "duplicate negative absence observation for {location}"
            )));
        }
    }
    Ok((positive_map, negative_map))
}

fn measure_remote_closure(
    positives: &RemotePositiveObjects,
    negatives: &RemoteNegativeAbsences,
) -> Result<IcebergRemoteClosureResourceVector, IcebergOpenError> {
    let mut retained_identity_bytes = 0_u64;
    for object in positives.values() {
        retained_identity_bytes = retained_identity_bytes
            .checked_add(usize_to_u64(object.location.len())?)
            .and_then(|value| value.checked_add(usize_to_u64(object.revision.len()).ok()?))
            .and_then(|value| value.checked_add(std::mem::size_of::<u64>() as u64))
            .ok_or(IcebergOpenError::RetainedMeasurementOverflow)?;
    }
    for absence in negatives.values() {
        retained_identity_bytes = retained_identity_bytes
            .checked_add(usize_to_u64(absence.location.len())?)
            .and_then(|value| value.checked_add(usize_to_u64(absence.observation.len()).ok()?))
            .ok_or(IcebergOpenError::RetainedMeasurementOverflow)?;
    }
    Ok(IcebergRemoteClosureResourceVector {
        positive_object_revisions: usize_to_u64(positives.len())?,
        negative_absence_observations: usize_to_u64(negatives.len())?,
        retained_identity_bytes,
    })
}

fn validate_remote_metadata(
    authority: &AuthorizedRemotePrefix,
    metadata: &TableMetadata,
    limits: IcebergOpenLimits,
) -> Result<(), IcebergOpenError> {
    if metadata.format_version() == FormatVersion::V3 {
        return Err(IcebergOpenError::UnsupportedV3);
    }
    if metadata.encryption_keys_iter().next().is_some() {
        return Err(IcebergOpenError::EncryptionUnsupported {
            scope: "table metadata",
        });
    }
    if metadata.statistics_iter().next().is_some()
        || metadata.partition_statistics_iter().next().is_some()
    {
        return Err(IcebergOpenError::ManifestContract {
            manifest: metadata.location().to_owned(),
            reason: "statistics/Puffin sidecars are not admitted by the remote Iceberg slice"
                .to_owned(),
        });
    }
    authority.authorize(metadata.location(), "table location")?;
    let snapshot = metadata
        .current_snapshot()
        .ok_or(IcebergOpenError::MissingCurrentSnapshot)?;
    if let Some(main) = metadata.snapshot_for_ref("main")
        && main.snapshot_id() != snapshot.snapshot_id()
    {
        return Err(IcebergOpenError::MainReferenceMismatch {
            current: snapshot.snapshot_id(),
            main: main.snapshot_id(),
        });
    }
    if snapshot.encryption_key_id().is_some() {
        return Err(IcebergOpenError::EncryptionUnsupported {
            scope: "manifest list",
        });
    }
    authority.authorize(snapshot.manifest_list(), "manifest list")?;
    validate_metadata_evidence_limits(metadata, snapshot, limits)
}

async fn observe_positive(
    store: &dyn IcebergRemoteStore,
    object: &IcebergRemoteObject,
) -> Result<(), IcebergOpenError> {
    let observation =
        store
            .observe(&object.location)
            .await
            .map_err(|error| IcebergOpenError::RemoteStore {
                location: object.location.clone(),
                reason: error.code,
            })?;
    match observation {
        IcebergRemoteObservation::Present { revision, size }
            if revision == object.revision && size == object.size =>
        {
            Ok(())
        }
        IcebergRemoteObservation::Present { revision, size } => {
            Err(IcebergOpenError::RemoteRevision {
                location: object.location.clone(),
                expected: format!("{}@{}", object.revision, object.size),
                observed: format!("{revision}@{size}"),
            })
        }
        IcebergRemoteObservation::Missing { observation } => {
            Err(IcebergOpenError::RemoteRevision {
                location: object.location.clone(),
                expected: format!("{}@{}", object.revision, object.size),
                observed: format!("missing({observation})"),
            })
        }
    }
}

async fn observe_absence(
    store: &dyn IcebergRemoteStore,
    absence: &IcebergRemoteAbsence,
) -> Result<(), IcebergOpenError> {
    let observation =
        store
            .observe(&absence.location)
            .await
            .map_err(|error| IcebergOpenError::RemoteStore {
                location: absence.location.clone(),
                reason: error.code,
            })?;
    match observation {
        IcebergRemoteObservation::Missing { observation } if observation == absence.observation => {
            Ok(())
        }
        IcebergRemoteObservation::Missing { observation } => {
            Err(IcebergOpenError::RemoteRevision {
                location: absence.location.clone(),
                expected: format!("absent({})", absence.observation),
                observed: format!("absent({observation})"),
            })
        }
        IcebergRemoteObservation::Present { .. } => Err(IcebergOpenError::RemoteAbsenceChanged {
            location: absence.location.clone(),
        }),
    }
}

async fn read_exact_object(
    store: &dyn IcebergRemoteStore,
    object: &IcebergRemoteObject,
    limit: u64,
    scope: &'static str,
) -> Result<Bytes, IcebergOpenError> {
    if object.size > limit {
        return Err(IcebergOpenError::BoundExceeded {
            scope,
            observed: object.size,
            limit,
        });
    }
    observe_positive(store, object).await?;
    let read = store
        .read_range(object, 0..object.size)
        .await
        .map_err(|error| IcebergOpenError::RemoteStore {
            location: object.location.clone(),
            reason: error.code,
        })?;
    let read_length = u64::try_from(read.bytes.len())
        .map_err(|_| IcebergOpenError::RetainedMeasurementOverflow)?;
    if read.revision != object.revision || read.size != object.size || read_length != object.size {
        return Err(IcebergOpenError::RemoteRevision {
            location: object.location.clone(),
            expected: format!("{}@{}", object.revision, object.size),
            observed: format!("{}@{} ({} bytes)", read.revision, read.size, read_length),
        });
    }
    Ok(read.bytes)
}

fn missing_or_unknown(
    selection: &IcebergRemoteSelection,
    location: &str,
    scope: &'static str,
) -> IcebergOpenError {
    let reason = if selection.negative_absences.contains_key(location) {
        "location is frozen as absent"
    } else {
        "location has no admitted positive object revision"
    };
    IcebergOpenError::ReferencedLocation {
        scope,
        location: location.to_owned(),
        reason: reason.to_owned(),
    }
}

async fn capture_observation_if_needed(
    selection: &mut IcebergRemoteSelection,
    location: &str,
    scope: &'static str,
) -> Result<(), IcebergOpenError> {
    if selection.positive_objects.contains_key(location)
        || selection.negative_absences.contains_key(location)
    {
        return Ok(());
    }
    if !selection.capture_missing_observations {
        return Err(missing_or_unknown(selection, location, scope));
    }
    let observation =
        selection
            .store
            .observe(location)
            .await
            .map_err(|error| IcebergOpenError::RemoteStore {
                location: location.to_owned(),
                reason: error.code,
            })?;
    match observation {
        IcebergRemoteObservation::Present { revision, size } => {
            selection.positive_objects.insert(
                location.to_owned(),
                IcebergRemoteObject {
                    location: location.to_owned(),
                    revision,
                    size,
                },
            );
        }
        IcebergRemoteObservation::Missing { observation } => {
            selection.negative_absences.insert(
                location.to_owned(),
                IcebergRemoteAbsence {
                    location: location.to_owned(),
                    observation,
                },
            );
        }
    }
    Ok(())
}

async fn require_positive_observation(
    selection: &mut IcebergRemoteSelection,
    location: &str,
    scope: &'static str,
) -> Result<IcebergRemoteObject, IcebergOpenError> {
    capture_observation_if_needed(selection, location, scope).await?;
    selection
        .positive_objects
        .get(location)
        .cloned()
        .ok_or_else(|| missing_or_unknown(selection, location, scope))
}

async fn finish_remote_identity(
    build: IdentityBuild,
    selection: &mut IcebergRemoteSelection,
    used_positive: &mut BTreeSet<String>,
    used_negative: &mut BTreeSet<String>,
) -> Result<IdentityArena, IcebergOpenError> {
    if build.live > 0 && build.deleted > 0 {
        return Err(IcebergOpenError::ConflictingIdentity {
            location: build.location,
        });
    }
    if build.format == DataFileFormat::Puffin {
        return Err(IcebergOpenError::ManifestContract {
            manifest: build.location,
            reason: "Puffin member files are not admitted by the remote Iceberg slice".to_owned(),
        });
    }
    let location = selection
        .authority
        .authorize(&build.location, "member file")?;
    capture_observation_if_needed(selection, &location, "member file").await?;
    let membership = match (build.live, build.deleted) {
        (0, _) => "deletedOnly",
        (_, 0) => "active",
        _ => unreachable!("live/deleted conflict rejected above"),
    };
    let object = selection.positive_objects.get(&location).cloned();
    let absence = selection.negative_absences.get(&location).cloned();
    if object.is_none() && absence.is_none() {
        return Err(missing_or_unknown(selection, &location, "member file"));
    }
    let remote_member = if build.live > 0 {
        let object =
            object.ok_or_else(|| missing_or_unknown(selection, &location, "live member"))?;
        if object.size != build.file_size {
            return Err(IcebergOpenError::ManifestContract {
                manifest: build.location.clone(),
                reason: format!(
                    "declared file size {} differs from observed size {}",
                    build.file_size, object.size
                ),
            });
        }
        observe_positive(selection.store.as_ref(), &object).await?;
        used_positive.insert(location.clone());
        Some(IcebergRemoteMemberFile {
            location: location.clone(),
            revision: object.revision.clone(),
            content: super::member_content(build.content),
            format: super::member_format(build.format),
        })
    } else {
        match (object, absence) {
            (Some(object), None) => {
                observe_positive(selection.store.as_ref(), &object).await?;
                used_positive.insert(location.clone());
            }
            (None, Some(absence)) => {
                observe_absence(selection.store.as_ref(), &absence).await?;
                used_negative.insert(location.clone());
            }
            (Some(_), Some(_)) => unreachable!("closure rejects positive/negative conflicts"),
            (None, None) => unreachable!("unknown observation rejected above"),
        }
        None
    };

    if let Some(referenced) = build.referenced_data_file.as_deref() {
        let referenced = selection
            .authority
            .authorize(referenced, "referenced data file")?;
        capture_observation_if_needed(selection, &referenced, "referenced data file").await?;
        match (
            selection.positive_objects.get(&referenced).cloned(),
            selection.negative_absences.get(&referenced).cloned(),
        ) {
            (Some(object), None) => {
                observe_positive(selection.store.as_ref(), &object).await?;
                used_positive.insert(referenced);
            }
            (None, Some(absence)) if build.live == 0 => {
                observe_absence(selection.store.as_ref(), &absence).await?;
                used_negative.insert(referenced);
            }
            _ => {
                return Err(missing_or_unknown(
                    selection,
                    &referenced,
                    "referenced data file",
                ));
            }
        }
    }

    let file_ref = remote_member
        .as_ref()
        .map(|_| format!("{}:file", build.identity_ref));
    let remote_subject = remote_member.map(|member| IcebergRemoteActiveMemberSubject {
        file_ref: file_ref
            .clone()
            .expect("live remote member always receives a file reference"),
        file_identity_ref: build.identity_ref.clone(),
        member,
        record_count: build.record_count,
        file_size_in_bytes: build.file_size,
    });
    Ok(IdentityArena {
        evidence: super::IcebergFileIdentity {
            file_identity_ref: build.identity_ref,
            file_ref,
            location: build.location,
            content: content_label(build.content).to_owned(),
            file_format: build.format.to_string(),
            membership: membership.to_owned(),
            live_occurrences: build.live.to_string(),
            deleted_occurrences: build.deleted.to_string(),
            record_count: build.record_count.to_string(),
            file_size_in_bytes: build.file_size.to_string(),
            referenced_data_file: build.referenced_data_file,
            content_offset: build.content_offset.map(|value| value.to_string()),
            content_size_in_bytes: build.content_size.map(|value| value.to_string()),
        },
        subject: None,
        remote_subject,
    })
}

fn require_exact_closure(
    selection: &IcebergRemoteSelection,
    used_positive: &BTreeSet<String>,
    used_negative: &BTreeSet<String>,
) -> Result<(), IcebergOpenError> {
    let supplied_positive = selection
        .positive_objects
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();
    let supplied_negative = selection
        .negative_absences
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();
    if supplied_positive != *used_positive {
        let unexpected = supplied_positive
            .difference(used_positive)
            .next()
            .cloned()
            .unwrap_or_else(|| "[missing required positive observation]".to_owned());
        return Err(IcebergOpenError::RemoteClosure(format!(
            "positive object closure is not exact at {unexpected}"
        )));
    }
    if supplied_negative != *used_negative {
        let unexpected = supplied_negative
            .difference(used_negative)
            .next()
            .cloned()
            .unwrap_or_else(|| "[missing required negative observation]".to_owned());
        return Err(IcebergOpenError::RemoteClosure(format!(
            "negative absence closure is not exact at {unexpected}"
        )));
    }
    Ok(())
}

async fn validate_remote_closure(
    selection: &IcebergRemoteSelection,
) -> Result<(), IcebergOpenError> {
    for object in selection.positive_objects.values() {
        observe_positive(selection.store.as_ref(), object).await?;
    }
    for absence in selection.negative_absences.values() {
        observe_absence(selection.store.as_ref(), absence).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::sync::Mutex;

    use iceberg::io::FileIO;
    use iceberg::spec::{
        DataContentType, DataFileBuilder, DataFileFormat, ManifestListWriter,
        ManifestWriterBuilder, NestedField, PartitionSpec, PrimitiveType, Schema, Struct, Type,
    };
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    type FakeReadLog = Arc<Mutex<Vec<(String, Range<u64>)>>>;

    #[derive(Debug)]
    struct NoopStore;

    #[async_trait]
    impl IcebergRemoteStore for NoopStore {
        async fn observe(
            &self,
            _location: &str,
        ) -> Result<IcebergRemoteObservation, IcebergRemoteStoreError> {
            Err(IcebergRemoteStoreError::new("not-read-during-selection"))
        }

        async fn read_range(
            &self,
            _object: &IcebergRemoteObject,
            _range: Range<u64>,
        ) -> Result<IcebergRemoteRead, IcebergRemoteStoreError> {
            Err(IcebergRemoteStoreError::new("not-read-during-selection"))
        }
    }

    #[test]
    fn selects_current_snapshot_only_from_explicit_metadata_bytes() {
        let bytes = Bytes::from_static(
            br#"{
                "format-version": 2,
                "table-uuid": "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
                "location": "s3://bucket/table",
                "last-sequence-number": 7,
                "last-updated-ms": 1720000000000,
                "last-column-id": 1,
                "schemas": [{"type":"struct","schema-id":0,"fields":[{"id":1,"name":"id","required":true,"type":"long"}]}],
                "current-schema-id": 0,
                "partition-specs": [{"spec-id":0,"fields":[]}],
                "default-spec-id": 0,
                "last-partition-id": 999,
                "properties": {},
                "current-snapshot-id": 41,
                "snapshots": [{"snapshot-id":41,"sequence-number":7,"timestamp-ms":1720000000000,"manifest-list":"s3://bucket/table/metadata/snap.avro","summary":{"operation":"append"},"schema-id":0}],
                "snapshot-log": [{"timestamp-ms":1720000000000,"snapshot-id":41}],
                "metadata-log": [],
                "sort-orders": [{"order-id":0,"fields":[]}],
                "default-sort-order-id": 0,
                "refs": {"main":{"snapshot-id":41,"type":"branch"}}
            }"#,
        );
        let metadata = IcebergRemoteObject {
            location: "s3://bucket/table/metadata/00001.metadata.json".to_owned(),
            revision: "version=1;etag=metadata".to_owned(),
            size: bytes.len() as u64,
        };
        let manifest_list = IcebergRemoteObject {
            location: "s3://bucket/table/metadata/snap.avro".to_owned(),
            revision: "version=1;etag=list".to_owned(),
            size: 0,
        };
        let selection = IcebergTable::select_current_remote(IcebergCurrentRemoteOpen {
            authorized_prefix: "s3://bucket/table".to_owned(),
            metadata_object: metadata.clone(),
            metadata_bytes: bytes,
            positive_objects: vec![metadata, manifest_list],
            negative_absences: Vec::new(),
            store: Arc::new(NoopStore),
            limits: IcebergOpenLimits::default(),
        })
        .expect("select explicit current Snapshot");
        assert_eq!(selection.selected_snapshot_id(), 41);
    }

    #[derive(Clone, Debug)]
    struct FakeStore {
        objects: Arc<Mutex<BTreeMap<String, (String, Bytes)>>>,
        absences: Arc<Mutex<BTreeMap<String, String>>>,
        reads: FakeReadLog,
    }

    impl FakeStore {
        fn new(objects: impl IntoIterator<Item = (String, String, Bytes)>) -> Self {
            Self {
                objects: Arc::new(Mutex::new(
                    objects
                        .into_iter()
                        .map(|(location, revision, bytes)| (location, (revision, bytes)))
                        .collect(),
                )),
                absences: Arc::new(Mutex::new(BTreeMap::new())),
                reads: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn read_locations(&self) -> Vec<String> {
            self.reads
                .lock()
                .unwrap()
                .iter()
                .map(|(location, _)| location.clone())
                .collect()
        }

        fn fresh_generation(&self) -> Self {
            Self {
                objects: Arc::new(Mutex::new(self.objects.lock().unwrap().clone())),
                absences: Arc::new(Mutex::new(self.absences.lock().unwrap().clone())),
                reads: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn put(&self, location: impl Into<String>, revision: impl Into<String>, bytes: Bytes) {
            self.objects
                .lock()
                .unwrap()
                .insert(location.into(), (revision.into(), bytes));
        }

        fn remove(&self, location: &str) {
            self.objects.lock().unwrap().remove(location);
        }

        fn take(&self, location: &str) -> (String, Bytes) {
            self.objects
                .lock()
                .unwrap()
                .remove(location)
                .expect("fixture object")
        }

        fn change_revision(&self, location: &str, revision: impl Into<String>) {
            let mut objects = self.objects.lock().unwrap();
            let (_, bytes) = objects.get(location).expect("fixture object").clone();
            objects.insert(location.to_owned(), (revision.into(), bytes));
        }

        fn change_bytes_without_revision(&self, location: &str) {
            let mut objects = self.objects.lock().unwrap();
            let (revision, bytes) = objects.get(location).expect("fixture object").clone();
            let mut changed = bytes.to_vec();
            changed[0] = b' ';
            objects.insert(location.to_owned(), (revision, Bytes::from(changed)));
        }
    }

    #[async_trait]
    impl IcebergRemoteStore for FakeStore {
        async fn observe(
            &self,
            location: &str,
        ) -> Result<IcebergRemoteObservation, IcebergRemoteStoreError> {
            if let Some((revision, bytes)) = self.objects.lock().unwrap().get(location) {
                return Ok(IcebergRemoteObservation::Present {
                    revision: revision.clone(),
                    size: bytes.len() as u64,
                });
            }
            Ok(IcebergRemoteObservation::Missing {
                observation: self
                    .absences
                    .lock()
                    .unwrap()
                    .get(location)
                    .cloned()
                    .unwrap_or_else(|| "unbound-absence".to_owned()),
            })
        }

        async fn read_range(
            &self,
            object: &IcebergRemoteObject,
            range: Range<u64>,
        ) -> Result<IcebergRemoteRead, IcebergRemoteStoreError> {
            self.reads
                .lock()
                .unwrap()
                .push((object.location.clone(), range.clone()));
            let objects = self.objects.lock().unwrap();
            let (revision, bytes) = objects
                .get(&object.location)
                .ok_or_else(|| IcebergRemoteStoreError::new("missing"))?;
            let start = usize::try_from(range.start)
                .map_err(|_| IcebergRemoteStoreError::new("range-start"))?;
            let end = usize::try_from(range.end)
                .map_err(|_| IcebergRemoteStoreError::new("range-end"))?;
            let bytes = bytes
                .get(start..end)
                .ok_or_else(|| IcebergRemoteStoreError::new("range"))?;
            let size = objects
                .get(&object.location)
                .expect("object remains borrowed")
                .1
                .len() as u64;
            Ok(IcebergRemoteRead {
                bytes: Bytes::copy_from_slice(bytes),
                revision: revision.clone(),
                size,
            })
        }
    }

    async fn empty_remote_request() -> (TempDir, IcebergCurrentRemoteOpen) {
        let temp = TempDir::new().expect("temporary remote fixture staging");
        let list_path = temp.path().join("snapshot.avro");
        let output = FileIO::new_with_fs()
            .new_output(list_path.to_string_lossy())
            .expect("manifest list output")
            .writer()
            .await
            .expect("manifest list writer");
        let mut writer = ManifestListWriter::v2(output, 41, None, 7);
        writer
            .add_manifests(std::iter::empty())
            .expect("empty Manifest sequence");
        writer.close().await.expect("write empty manifest list");
        let list_bytes = Bytes::from(fs::read(&list_path).expect("manifest list bytes"));
        let list_location = "s3://bucket/table/metadata/snapshot.avro".to_owned();
        let metadata_location = "s3://bucket/table/metadata/00001.metadata.json".to_owned();
        let metadata_bytes = Bytes::from(
            serde_json::to_vec(&json!({
                "format-version": 2,
                "table-uuid": "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
                "location": "s3://bucket/table",
                "last-sequence-number": 7,
                "last-updated-ms": 1720000000000_i64,
                "last-column-id": 1,
                "schemas": [{"type":"struct","schema-id":0,"fields":[{"id":1,"name":"id","required":true,"type":"long"}]}],
                "current-schema-id": 0,
                "partition-specs": [{"spec-id":0,"fields":[]}],
                "default-spec-id": 0,
                "last-partition-id": 999,
                "properties": {},
                "current-snapshot-id": 41,
                "snapshots": [{"snapshot-id":41,"sequence-number":7,"timestamp-ms":1720000000000_i64,"manifest-list":list_location,"summary":{"operation":"append"},"schema-id":0}],
                "snapshot-log": [{"timestamp-ms":1720000000000_i64,"snapshot-id":41}],
                "metadata-log": [],
                "sort-orders": [{"order-id":0,"fields":[]}],
                "default-sort-order-id": 0,
                "refs": {"main":{"snapshot-id":41,"type":"branch"}}
            }))
            .expect("metadata JSON"),
        );
        let metadata = IcebergRemoteObject {
            location: metadata_location.clone(),
            revision: "metadata-r1".to_owned(),
            size: metadata_bytes.len() as u64,
        };
        let list = IcebergRemoteObject {
            location: list_location.clone(),
            revision: "list-r1".to_owned(),
            size: list_bytes.len() as u64,
        };
        let store = FakeStore::new([
            (
                metadata_location,
                metadata.revision.clone(),
                metadata_bytes.clone(),
            ),
            (list_location, list.revision.clone(), list_bytes),
        ]);
        (
            temp,
            IcebergCurrentRemoteOpen {
                authorized_prefix: "s3://bucket/table".to_owned(),
                metadata_object: metadata.clone(),
                metadata_bytes,
                positive_objects: vec![metadata, list],
                negative_absences: Vec::new(),
                store: Arc::new(store),
                limits: IcebergOpenLimits::default(),
            },
        )
    }

    #[tokio::test]
    async fn second_exact_open_revalidates_metadata_and_publishes_the_same_account() {
        let (_staging, request) = empty_remote_request().await;
        let selection =
            IcebergTable::select_current_remote(request).expect("select explicit remote metadata");
        let table = IcebergTable::open_selected_remote(selection)
            .await
            .expect("complete exact remote Open");
        assert_eq!(table.overview().bound_snapshot.snapshot_id, "41");
        assert_eq!(table.overview().manifest_occurrences, "0");
        assert_eq!(table.revision_root().selected_schema.field_count, "1");
        assert!(table.remeasure_retained_audit().unwrap().agrees);
    }

    struct FullRemoteFixture {
        _staging: TempDir,
        request: IcebergCurrentRemoteOpen,
        store: FakeStore,
        metadata_location: String,
        manifest_list_location: String,
        data_manifest_location: String,
        data_location: String,
        equality_delete_location: String,
        position_delete_location: String,
        expired_location: String,
    }

    async fn full_remote_fixture() -> FullRemoteFixture {
        full_remote_fixture_with_data_format(DataFileFormat::Parquet).await
    }

    async fn full_remote_fixture_with_data_format(
        active_data_format: DataFileFormat,
    ) -> FullRemoteFixture {
        let staging = TempDir::new().expect("remote fixture staging");
        let schema = Arc::new(
            Schema::builder()
                .with_schema_id(7)
                .with_identifier_field_ids([1])
                .with_fields([Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                ))])
                .build()
                .expect("remote fixture schema"),
        );
        let spec = PartitionSpec::unpartition_spec();
        let file_io = FileIO::new_with_fs();
        let data_location = "s3://bucket/table/data/rows.parquet".to_owned();
        let equality_delete_location = "s3://bucket/table/data/equality-deletes.parquet".to_owned();
        let position_delete_location = "s3://bucket/table/data/position-deletes.parquet".to_owned();
        let expired_location = "s3://bucket/table/data/expired.parquet".to_owned();
        let data_bytes = Bytes::from_static(b"parquet-data");
        let equality_bytes = Bytes::from_static(b"equality-delete");
        let position_bytes = Bytes::from_static(b"position-delete");

        let data_manifest_path = staging.path().join("data-manifest.avro");
        let mut data_writer = ManifestWriterBuilder::new(
            file_io
                .new_output(data_manifest_path.to_string_lossy())
                .expect("data Manifest output"),
            Some(41),
            Arc::clone(&schema),
            spec.clone(),
        )
        .build_v2_data();
        data_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(data_location.clone())
                    .file_format(active_data_format)
                    .partition(Struct::empty())
                    .record_count(10)
                    .file_size_in_bytes(data_bytes.len() as u64)
                    .partition_spec_id(0)
                    .build()
                    .expect("remote data file"),
                4,
            )
            .expect("add remote data file");
        data_writer
            .add_delete_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(expired_location.clone())
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(1)
                    .file_size_in_bytes(19)
                    .partition_spec_id(0)
                    .build()
                    .expect("remote deleted-only file"),
                2,
                Some(2),
            )
            .expect("add remote deleted-only file");
        let mut data_manifest = data_writer
            .write_manifest_file()
            .await
            .expect("write remote data Manifest");
        let data_manifest_bytes =
            Bytes::from(fs::read(&data_manifest_path).expect("data Manifest bytes"));
        let data_manifest_location = "s3://bucket/table/metadata/data-manifest.avro".to_owned();
        data_manifest.manifest_path = data_manifest_location.clone();

        let delete_manifest_path = staging.path().join("delete-manifest.avro");
        let mut delete_writer = ManifestWriterBuilder::new(
            file_io
                .new_output(delete_manifest_path.to_string_lossy())
                .expect("delete Manifest output"),
            Some(41),
            schema,
            spec,
        )
        .build_v2_deletes();
        delete_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::EqualityDeletes)
                    .file_path(equality_delete_location.clone())
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(2)
                    .file_size_in_bytes(equality_bytes.len() as u64)
                    .equality_ids(Some(vec![1]))
                    .partition_spec_id(0)
                    .build()
                    .expect("remote equality delete"),
                5,
            )
            .expect("add remote equality delete");
        delete_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::PositionDeletes)
                    .file_path(position_delete_location.clone())
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(1)
                    .file_size_in_bytes(position_bytes.len() as u64)
                    .referenced_data_file(Some(data_location.clone()))
                    .partition_spec_id(0)
                    .build()
                    .expect("remote position delete"),
                5,
            )
            .expect("add remote position delete");
        let mut delete_manifest = delete_writer
            .write_manifest_file()
            .await
            .expect("write remote delete Manifest");
        let delete_manifest_bytes =
            Bytes::from(fs::read(&delete_manifest_path).expect("delete Manifest bytes"));
        let delete_manifest_location = "s3://bucket/table/metadata/delete-manifest.avro".to_owned();
        delete_manifest.manifest_path = delete_manifest_location.clone();

        let manifest_list_path = staging.path().join("snapshot.avro");
        let output = file_io
            .new_output(manifest_list_path.to_string_lossy())
            .expect("manifest list output")
            .writer()
            .await
            .expect("manifest list writer");
        let mut list_writer = ManifestListWriter::v2(output, 41, None, 7);
        list_writer
            .add_manifests([data_manifest, delete_manifest].into_iter())
            .expect("remote Manifest list entries");
        list_writer
            .close()
            .await
            .expect("write remote manifest list");
        let manifest_list_bytes =
            Bytes::from(fs::read(&manifest_list_path).expect("manifest list bytes"));
        let manifest_list_location = "s3://bucket/table/metadata/snapshot.avro".to_owned();
        let metadata_location = "s3://bucket/table/metadata/00001.metadata.json".to_owned();
        let metadata_bytes = Bytes::from(
            serde_json::to_vec(&json!({
                "format-version": 2,
                "table-uuid": "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
                "location": "s3://bucket/table",
                "last-sequence-number": 7,
                "last-updated-ms": 1720000000000_i64,
                "last-column-id": 1,
                "schemas": [{"type":"struct","schema-id":7,"fields":[{"id":1,"name":"id","required":true,"type":"long"}],"identifier-field-ids":[1]}],
                "current-schema-id": 7,
                "partition-specs": [{"spec-id":0,"fields":[]}],
                "default-spec-id": 0,
                "last-partition-id": 999,
                "properties": {},
                "current-snapshot-id": 41,
                "snapshots": [{"snapshot-id":41,"sequence-number":7,"timestamp-ms":1720000000000_i64,"manifest-list":manifest_list_location,"summary":{"operation":"append"},"schema-id":7}],
                "snapshot-log": [{"timestamp-ms":1720000000000_i64,"snapshot-id":41}],
                "metadata-log": [],
                "sort-orders": [{"order-id":0,"fields":[]}],
                "default-sort-order-id": 0,
                "refs": {"main":{"snapshot-id":41,"type":"branch"}}
            }))
            .expect("remote metadata JSON"),
        );
        let objects = vec![
            IcebergRemoteObject {
                location: metadata_location.clone(),
                revision: "metadata-r1".to_owned(),
                size: metadata_bytes.len() as u64,
            },
            IcebergRemoteObject {
                location: manifest_list_location.clone(),
                revision: "list-r1".to_owned(),
                size: manifest_list_bytes.len() as u64,
            },
            IcebergRemoteObject {
                location: data_manifest_location.clone(),
                revision: "data-manifest-r1".to_owned(),
                size: data_manifest_bytes.len() as u64,
            },
            IcebergRemoteObject {
                location: delete_manifest_location.clone(),
                revision: "delete-manifest-r1".to_owned(),
                size: delete_manifest_bytes.len() as u64,
            },
            IcebergRemoteObject {
                location: data_location.clone(),
                revision: "data-r1".to_owned(),
                size: data_bytes.len() as u64,
            },
            IcebergRemoteObject {
                location: equality_delete_location.clone(),
                revision: "eq-r1".to_owned(),
                size: equality_bytes.len() as u64,
            },
            IcebergRemoteObject {
                location: position_delete_location.clone(),
                revision: "pos-r1".to_owned(),
                size: position_bytes.len() as u64,
            },
        ];
        let store = FakeStore::new([
            (
                metadata_location.clone(),
                "metadata-r1".to_owned(),
                metadata_bytes.clone(),
            ),
            (
                manifest_list_location.clone(),
                "list-r1".to_owned(),
                manifest_list_bytes,
            ),
            (
                data_manifest_location,
                "data-manifest-r1".to_owned(),
                data_manifest_bytes,
            ),
            (
                delete_manifest_location,
                "delete-manifest-r1".to_owned(),
                delete_manifest_bytes,
            ),
            (data_location.clone(), "data-r1".to_owned(), data_bytes),
            (
                equality_delete_location.clone(),
                "eq-r1".to_owned(),
                equality_bytes,
            ),
            (
                position_delete_location.clone(),
                "pos-r1".to_owned(),
                position_bytes,
            ),
        ]);
        store
            .absences
            .lock()
            .unwrap()
            .insert(expired_location.clone(), "absent-at-open".to_owned());
        let request = IcebergCurrentRemoteOpen {
            authorized_prefix: "s3://bucket/table".to_owned(),
            metadata_object: objects[0].clone(),
            metadata_bytes,
            positive_objects: objects,
            negative_absences: vec![IcebergRemoteAbsence {
                location: expired_location.clone(),
                observation: "absent-at-open".to_owned(),
            }],
            store: Arc::new(store.clone()),
            limits: IcebergOpenLimits::default(),
        };
        FullRemoteFixture {
            _staging: staging,
            request,
            store,
            metadata_location,
            manifest_list_location,
            data_manifest_location: "s3://bucket/table/metadata/data-manifest.avro".to_owned(),
            data_location,
            equality_delete_location,
            position_delete_location,
            expired_location,
        }
    }

    #[tokio::test]
    async fn exact_remote_open_retains_data_equality_and_position_delete_members_without_payload_reads()
     {
        let fixture = full_remote_fixture().await;
        let table = IcebergTable::open_current_remote(fixture.request)
            .await
            .expect("open full remote Snapshot");
        assert_eq!(table.overview().manifest_artifacts, "2");
        assert_eq!(table.overview().manifest_entries, "4");
        assert_eq!(table.overview().active_data_files, "1");
        assert_eq!(table.overview().active_delete_files, "2");
        let subjects = table
            .active_remote_member_subjects()
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(subjects.len(), 3);
        assert!(subjects.iter().any(|subject| {
            subject.member.location == fixture.data_location
                && subject.member.content == IcebergMemberContent::Data
        }));
        assert!(subjects.iter().any(|subject| {
            subject.member.location == fixture.equality_delete_location
                && subject.member.content == IcebergMemberContent::EqualityDeletes
        }));
        assert!(subjects.iter().any(|subject| {
            subject.member.location == fixture.position_delete_location
                && subject.member.content == IcebergMemberContent::PositionDeletes
        }));
        let audit = table.remeasure_retained_audit().unwrap();
        assert!(audit.agrees);
        assert_eq!(audit.measured.active_file_references, 3);
        let closure = table
            .remeasure_remote_closure_audit()
            .unwrap()
            .expect("remote closure account");
        assert!(closure.agrees);
        assert_eq!(closure.measured.positive_object_revisions, 7);
        assert_eq!(closure.measured.negative_absence_observations, 1);
        assert!(closure.measured.retained_identity_bytes > 0);
        // Open has no need to consume any data/delete payload. If it had, the
        // invalid stand-in bytes above would have failed format parsing.
        assert_eq!(
            fixture.metadata_location,
            table.overview().metadata_location
        );
        assert_eq!(
            fixture.manifest_list_location,
            table.overview().bound_snapshot.manifest_list_location
        );
        assert_eq!(
            fixture.expired_location,
            "s3://bucket/table/data/expired.parquet"
        );
        let reads = fixture.store.read_locations();
        assert_eq!(reads.len(), 4);
        assert!(reads.contains(&fixture.metadata_location));
        assert!(reads.contains(&fixture.manifest_list_location));
        assert!(!reads.contains(&fixture.data_location));
        assert!(!reads.contains(&fixture.equality_delete_location));
        assert!(!reads.contains(&fixture.position_delete_location));
    }

    #[tokio::test]
    async fn staged_capture_discovers_and_decodes_each_structural_artifact_once_before_seal() {
        let fixture = full_remote_fixture().await;
        let request = fixture.request;
        let selection = IcebergTable::select_current_remote_stage(IcebergRemoteStageOpen {
            authorized_prefix: request.authorized_prefix,
            metadata_object: request.metadata_object,
            metadata_bytes: request.metadata_bytes,
            store: request.store,
            limits: request.limits,
        })
        .expect("select explicit metadata for staged capture");
        let staged = IcebergTable::stage_remote_open(selection)
            .await
            .expect("stage one-pass remote arena");
        assert_eq!(fixture.store.read_locations().len(), 4);
        let table = IcebergTable::seal_staged_remote(staged)
            .await
            .expect("seal frozen staged arena");
        assert_eq!(fixture.store.read_locations().len(), 4);
        let closure = table
            .remeasure_remote_closure_audit()
            .unwrap()
            .expect("staged closure audit");
        assert!(closure.agrees);
        assert_eq!(closure.measured.positive_object_revisions, 7);
        assert_eq!(closure.measured.negative_absence_observations, 1);
    }

    #[tokio::test]
    async fn staged_capture_rejects_revision_drift_at_the_prepublication_seal() {
        let fixture = full_remote_fixture().await;
        let request = fixture.request;
        let selection = IcebergTable::select_current_remote_stage(IcebergRemoteStageOpen {
            authorized_prefix: request.authorized_prefix,
            metadata_object: request.metadata_object,
            metadata_bytes: request.metadata_bytes,
            store: request.store,
            limits: request.limits,
        })
        .expect("select staged remote metadata");
        let staged = IcebergTable::stage_remote_open(selection)
            .await
            .expect("stage remote arena before drift");
        fixture
            .store
            .change_revision(&fixture.data_location, "data-r2");
        let error = IcebergTable::seal_staged_remote(staged)
            .await
            .err()
            .expect("seal must reject post-stage source drift");
        assert!(matches!(error, IcebergOpenError::RemoteRevision { .. }));
    }

    #[tokio::test]
    async fn remote_query_uses_the_exact_static_provider_and_validates_its_read_audit() {
        let fixture = full_remote_fixture().await;
        let store = fixture.store.clone();
        let table = IcebergTable::open_current_remote(fixture.request)
            .await
            .expect("open full remote Snapshot");
        let provider = table
            .query_provider()
            .await
            .expect("build exact remote provider");
        assert_eq!(store.read_locations().len(), 4);
        assert_eq!(provider.inventory().manifest_list_paths, 1);
        assert_eq!(provider.inventory().manifest_paths, 2);
        assert_eq!(provider.inventory().active_data_paths, 1);
        assert_eq!(provider.inventory().active_delete_paths, 2);
        assert_eq!(provider.inventory().planned_data_paths, 1);
        assert_eq!(provider.inventory().planned_delete_paths, 2);
        assert_eq!(provider.inventory().planned_delete_associations, 2);
        assert_eq!(provider.inventory().unattached_active_delete_paths, 0);
        let audit = provider
            .validate_after_query()
            .await
            .expect("validate remote provider audit");
        assert!(audit.read_operations >= 3);
        assert_eq!(audit.denied_unadmitted_reads, 0);
        assert_eq!(audit.denied_mutations, 0);
    }

    #[tokio::test]
    async fn remote_query_rebinds_only_to_the_fresh_caller_store_generation() {
        let fixture = full_remote_fixture().await;
        let old_store = fixture.store.clone();
        let table = IcebergTable::open_current_remote(fixture.request)
            .await
            .expect("open original remote generation");
        let fresh_store = old_store.fresh_generation();
        old_store.change_revision(&fixture.data_location, "revoked-old-generation");
        let provider = table
            .query_provider_with_remote_store(Arc::new(fresh_store.clone()))
            .await
            .expect("fresh generation matches the retained closure");
        provider
            .validate_after_query()
            .await
            .expect("fresh generation remains valid");
        assert_eq!(old_store.read_locations().len(), 4);
        assert!(fresh_store.read_locations().is_empty());
    }

    #[tokio::test]
    async fn remote_selection_rejects_metadata_revision_drift_before_exact_open() {
        let fixture = full_remote_fixture().await;
        let selection = IcebergTable::select_current_remote(fixture.request)
            .expect("select remote Snapshot before drift");
        fixture
            .store
            .change_revision(&fixture.metadata_location, "metadata-r2");
        let error = IcebergTable::open_selected_remote(selection)
            .await
            .err()
            .expect("metadata revision drift must reject exact Open");
        assert!(matches!(error, IcebergOpenError::RemoteRevision { .. }));
    }

    #[tokio::test]
    async fn exact_open_rejects_metadata_byte_drift_even_under_the_same_revision_token() {
        let fixture = full_remote_fixture().await;
        let selection = IcebergTable::select_current_remote(fixture.request)
            .expect("select remote Snapshot before byte drift");
        fixture
            .store
            .change_bytes_without_revision(&fixture.metadata_location);
        let error = IcebergTable::open_selected_remote(selection)
            .await
            .err()
            .expect("metadata byte drift must reject exact Open");
        assert!(matches!(
            error,
            IcebergOpenError::MetadataRevisionMismatch { .. }
        ));
    }

    #[tokio::test]
    async fn historical_bound_snapshot_never_refreshes_to_a_later_metadata_object() {
        let fixture = full_remote_fixture().await;
        let store = fixture.store.clone();
        let table = IcebergTable::open_current_remote(fixture.request)
            .await
            .expect("open bound historical Snapshot");
        store.put(
            "s3://bucket/table/metadata/00002.metadata.json",
            "metadata-r2",
            Bytes::from_static(b"later metadata is outside the closure"),
        );
        let provider = table
            .query_provider()
            .await
            .expect("later metadata object must not refresh the bound Snapshot");
        assert_eq!(table.overview().bound_snapshot.snapshot_id, "41");
        provider
            .validate_after_query()
            .await
            .expect("unknown later metadata is not listed or adopted");
    }

    #[tokio::test]
    async fn query_terminal_audit_rejects_a_changed_data_revision() {
        let fixture = full_remote_fixture().await;
        let store = fixture.store.clone();
        let data_location = fixture.data_location.clone();
        let table = IcebergTable::open_current_remote(fixture.request)
            .await
            .expect("open bound remote Snapshot");
        let provider = table
            .query_provider()
            .await
            .expect("build provider before source drift");
        store.change_revision(&data_location, "data-r2");
        let error = provider
            .validate_after_query()
            .await
            .expect_err("changed data revision must fail terminal audit");
        assert!(matches!(
            error,
            super::super::IcebergQueryError::SourceRevision { .. }
        ));
    }

    #[tokio::test]
    async fn query_preflight_rejects_revision_drift_before_provider_publication() {
        let fixture = full_remote_fixture().await;
        let store = fixture.store.clone();
        let data_location = fixture.data_location.clone();
        let table = IcebergTable::open_current_remote(fixture.request)
            .await
            .expect("open bound remote Snapshot");
        store.change_revision(&data_location, "data-r2");
        let error = table
            .query_provider()
            .await
            .err()
            .expect("preflight drift must reject provider publication");
        assert!(matches!(
            error,
            super::super::IcebergQueryError::SourceRevision { .. }
        ));
    }

    #[tokio::test]
    async fn negative_absence_invalidation_rejects_publication() {
        let fixture = full_remote_fixture().await;
        let selection = IcebergTable::select_current_remote(fixture.request)
            .expect("select before negative observation changes");
        fixture.store.put(
            fixture.expired_location,
            "expired-late-r1",
            Bytes::from_static(b"late expired object"),
        );
        let error = IcebergTable::open_selected_remote(selection)
            .await
            .err()
            .expect("a formerly absent member becoming present must fail Open");
        assert!(matches!(
            error,
            IcebergOpenError::RemoteAbsenceChanged { .. }
        ));
    }

    #[tokio::test]
    async fn late_manifest_and_live_data_are_rejected_outside_the_positive_closure() {
        for manifest_case in [true, false] {
            let mut fixture = full_remote_fixture().await;
            let location = if manifest_case {
                fixture.data_manifest_location.clone()
            } else {
                fixture.data_location.clone()
            };
            fixture
                .request
                .positive_objects
                .retain(|object| object.location != location);
            fixture
                .request
                .negative_absences
                .push(IcebergRemoteAbsence {
                    location: location.clone(),
                    observation: "absent-before-open".to_owned(),
                });
            fixture
                .store
                .absences
                .lock()
                .unwrap()
                .insert(location.clone(), "absent-before-open".to_owned());
            let (revision, bytes) = fixture.store.take(&location);
            let selection = IcebergTable::select_current_remote(fixture.request)
                .expect("metadata selection does not follow the graph");
            fixture.store.put(location, revision, bytes);
            let error = IcebergTable::open_selected_remote(selection)
                .await
                .err()
                .expect("late graph object must not be adopted");
            assert!(matches!(error, IcebergOpenError::ReferencedLocation { .. }));
        }
    }

    #[tokio::test]
    async fn missing_positive_object_is_rejected_even_when_its_declared_revision_is_retained() {
        let fixture = full_remote_fixture().await;
        let selection = IcebergTable::select_current_remote(fixture.request)
            .expect("select exact remote Snapshot");
        fixture.store.remove(&fixture.data_location);
        let error = IcebergTable::open_selected_remote(selection)
            .await
            .err()
            .expect("missing positive data object must fail Open");
        assert!(matches!(error, IcebergOpenError::RemoteRevision { .. }));
    }

    #[tokio::test]
    async fn external_manifest_uri_is_rejected_before_any_graph_read() {
        let mut fixture = full_remote_fixture().await;
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&fixture.request.metadata_bytes).unwrap();
        metadata["snapshots"][0]["manifest-list"] =
            serde_json::Value::String("s3://other-bucket/table/snapshot.avro".to_owned());
        let bytes = Bytes::from(serde_json::to_vec(&metadata).unwrap());
        fixture.request.metadata_bytes = bytes.clone();
        fixture.request.metadata_object.size = bytes.len() as u64;
        let metadata_observation = fixture
            .request
            .positive_objects
            .iter_mut()
            .find(|object| object.location == fixture.metadata_location)
            .unwrap();
        metadata_observation.size = bytes.len() as u64;
        fixture
            .store
            .put(fixture.metadata_location, "metadata-r1", bytes);
        let error = IcebergTable::select_current_remote(fixture.request)
            .expect_err("external URI must fail selection");
        assert!(matches!(error, IcebergOpenError::ReferencedLocation { .. }));
    }

    #[tokio::test]
    async fn frozen_remote_provider_denies_unknown_reads_and_all_mutation() {
        let fixture = full_remote_fixture().await;
        let table = IcebergTable::open_current_remote(fixture.request)
            .await
            .expect("open exact remote Snapshot");
        let provider = table.query_provider().await.expect("build remote provider");
        assert_eq!(
            provider
                .exercise_remote_storage_denials(
                    "s3://bucket/table/data/not-in-retained-inventory.parquet",
                )
                .await,
            Some((true, true))
        );
        let error = provider
            .validate_after_query()
            .await
            .expect_err("denied attempts must prevent successful terminal audit");
        assert!(matches!(error, super::super::IcebergQueryError::Audit(_)));
    }

    #[tokio::test]
    async fn remote_open_retains_orc_and_avro_with_a_query_gate_but_rejects_puffin() {
        for format in [DataFileFormat::Avro, DataFileFormat::Orc] {
            let fixture = full_remote_fixture_with_data_format(format).await;
            let table = IcebergTable::open_current_remote(fixture.request)
                .await
                .expect("remote physical child remains inspectable");
            assert!(matches!(
                table.query_availability(),
                IcebergQueryAvailability::Disabled { .. }
            ));
        }
        let fixture = full_remote_fixture_with_data_format(DataFileFormat::Puffin).await;
        let error = IcebergTable::open_current_remote(fixture.request)
            .await
            .err()
            .expect("Puffin must fail remote Open");
        assert!(matches!(error, IcebergOpenError::ManifestContract { .. }));
    }

    #[tokio::test]
    async fn remote_selection_rejects_v3_and_puffin_statistics_sidecars() {
        let (_staging, mut v3) = empty_remote_request().await;
        let mut metadata: serde_json::Value = serde_json::from_slice(&v3.metadata_bytes).unwrap();
        metadata["format-version"] = json!(3);
        metadata["next-row-id"] = json!(0);
        let bytes = Bytes::from(serde_json::to_vec(&metadata).unwrap());
        replace_remote_metadata_bytes(&mut v3, bytes);
        assert!(matches!(
            IcebergTable::select_current_remote(v3),
            Err(IcebergOpenError::UnsupportedV3)
        ));

        let (_staging, mut puffin) = empty_remote_request().await;
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&puffin.metadata_bytes).unwrap();
        metadata["statistics"] = json!([{
            "snapshot-id": 41,
            "statistics-path": "s3://bucket/table/metadata/stats.puffin",
            "file-size-in-bytes": 10,
            "file-footer-size-in-bytes": 2,
            "blob-metadata": []
        }]);
        let bytes = Bytes::from(serde_json::to_vec(&metadata).unwrap());
        replace_remote_metadata_bytes(&mut puffin, bytes);
        assert!(matches!(
            IcebergTable::select_current_remote(puffin),
            Err(IcebergOpenError::ManifestContract { .. })
        ));
    }

    #[tokio::test]
    async fn caller_supplied_extra_positive_object_is_not_silently_admitted() {
        let mut fixture = full_remote_fixture().await;
        let location = "s3://bucket/table/data/unreferenced.parquet".to_owned();
        let bytes = Bytes::from_static(b"unreferenced");
        fixture.request.positive_objects.push(IcebergRemoteObject {
            location: location.clone(),
            revision: "extra-r1".to_owned(),
            size: bytes.len() as u64,
        });
        fixture.store.put(location, "extra-r1", bytes);
        let selection = IcebergTable::select_current_remote(fixture.request)
            .expect("selection does not traverse the graph");
        let error = IcebergTable::open_selected_remote(selection)
            .await
            .err()
            .expect("unreferenced positive closure member must fail exact Open");
        assert!(matches!(error, IcebergOpenError::RemoteClosure(_)));
    }

    fn replace_remote_metadata_bytes(request: &mut IcebergCurrentRemoteOpen, bytes: Bytes) {
        let size = bytes.len() as u64;
        request.metadata_bytes = bytes;
        request.metadata_object.size = size;
        request
            .positive_objects
            .iter_mut()
            .find(|object| object.location == request.metadata_object.location)
            .expect("metadata positive observation")
            .size = size;
    }
}
