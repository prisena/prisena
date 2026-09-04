use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use datafusion::catalog::TableProvider;
use datafusion::prelude::SessionContext;
use deltalake::{DeltaTable, DeltaTableBuilder};
use futures::TryStreamExt;
use object_store::path::Path;
use object_store::{GetOptions, ObjectMeta, ObjectStore, ObjectStoreExt};
use sha2::{Digest, Sha256};
use url::Url;

use crate::open::{
    LogObservation, ObservedArtifact, bound_error, capability_evidence, classify_log_artifact,
    hex_digest, make_namespace, map_delta_error, measure_retained, metadata_evidence,
    normalize_inventory_path_for_table, protocol_evidence, reject_catalog_features,
    reject_catalog_managed, retain_active_files, retain_log_evidence, retain_tombstones,
    validate_limits,
};
use crate::remote_store::{RemoteFrozenRevision, RemoteReadOnlyStore};
use crate::{
    DeltaActionCoverage, DeltaActionKind, DeltaActionOccurrence, DeltaArenaRoot,
    DeltaArenaSections, DeltaBoundVersion, DeltaCapabilities, DeltaDecimal, DeltaInventoryRevision,
    DeltaInventoryRole, DeltaLogArtifact, DeltaLogicalFile, DeltaMemberRole, DeltaMetadataEvidence,
    DeltaNumericResourceVector, DeltaNumericRetainedAudit, DeltaOpenError, DeltaOpenLimits,
    DeltaPage, DeltaPageItem, DeltaPageKind, DeltaPageRequest, DeltaProtocolEvidence,
    DeltaProviderInventoryEntry, DeltaReferenceError, DeltaRetainedAudit, DeltaRetainedRawWindow,
    DeltaTombstone,
};

#[derive(Clone, Debug)]
pub struct DeltaCurrentObjectStoreOpen {
    pub store: Arc<dyn ObjectStore>,
    pub table_url: Url,
    pub root_prefix: Path,
    pub limits: DeltaOpenLimits,
}

impl DeltaCurrentObjectStoreOpen {
    pub fn new(store: Arc<dyn ObjectStore>, table_url: Url, root_prefix: Path) -> Self {
        Self {
            store,
            table_url,
            root_prefix,
            limits: DeltaOpenLimits::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DeltaExactObjectStoreOpen {
    pub store: Arc<dyn ObjectStore>,
    pub table_url: Url,
    pub root_prefix: Path,
    pub version: u64,
    pub limits: DeltaOpenLimits,
}

impl DeltaExactObjectStoreOpen {
    pub fn new(
        store: Arc<dyn ObjectStore>,
        table_url: Url,
        root_prefix: Path,
        version: u64,
    ) -> Self {
        Self {
            store,
            table_url,
            root_prefix,
            version,
            limits: DeltaOpenLimits::default(),
        }
    }
}

/// Opaque current-version selection consumed by the exact second Open.
#[derive(Debug)]
pub struct DeltaObjectStoreSelection {
    pub(crate) store: Arc<dyn ObjectStore>,
    pub(crate) table_url: Url,
    pub(crate) root_prefix: Path,
    pub(crate) version: u64,
    pub(crate) log_fingerprint: String,
    pub(crate) negative_path: Path,
    pub(crate) limits: DeltaOpenLimits,
}

impl DeltaObjectStoreSelection {
    pub fn version(&self) -> DeltaDecimal {
        DeltaDecimal::from_u64(self.version)
    }

    pub fn log_fingerprint(&self) -> &str {
        &self.log_fingerprint
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaObjectStoreMemberSubject {
    pub file_reference: String,
    pub object_path: String,
    pub role: crate::DeltaMemberRole,
}

struct RemoteArena {
    bound_version: DeltaBoundVersion,
    protocol: DeltaProtocolEvidence,
    metadata: DeltaMetadataEvidence,
    capabilities: DeltaCapabilities,
    action_coverage: DeltaActionCoverage,
    sections: DeltaArenaSections,
    log_artifacts: Vec<DeltaLogArtifact>,
    action_occurrences: Vec<DeltaActionOccurrence>,
    active_files: Vec<DeltaLogicalFile>,
    tombstones: Vec<DeltaTombstone>,
    provider_inventory: Vec<DeltaProviderInventoryEntry>,
    retained_bytes: u64,
    namespace: String,
    max_page_size: usize,
}

#[derive(Clone)]
struct RemoteLogObservation {
    evidence: LogObservation,
    object_meta: BTreeMap<String, ObjectMeta>,
    negative_path: Path,
}

/// One immutable remote Delta Bound Version over a caller-owned ObjectStore.
pub struct DeltaBoundObjectStoreTable {
    pub(crate) table: Arc<DeltaTable>,
    pub(crate) store: RemoteReadOnlyStore,
    arena: RemoteArena,
    members: BTreeMap<String, DeltaObjectStoreMemberSubject>,
}

impl DeltaBoundObjectStoreTable {
    pub fn root(&self) -> DeltaArenaRoot {
        DeltaArenaRoot {
            bound_version: self.arena.bound_version.clone(),
            protocol: self.arena.protocol.clone(),
            metadata: self.arena.metadata.clone(),
            capabilities: self.arena.capabilities.clone(),
            action_coverage: self.arena.action_coverage.clone(),
            sections: self.arena.sections.clone(),
            audit: self.audit(),
        }
    }

    /// The two collections one Quick Look Account is projected from
    /// (ADR-0087). Zero source I/O: both were sealed at Open.
    pub fn quick_look_inventory(&self) -> crate::quick_look::DeltaRetainedInventory<'_> {
        crate::quick_look::DeltaRetainedInventory {
            log_artifacts: &self.arena.log_artifacts,
            active_files: &self.arena.active_files,
        }
    }

    pub fn audit(&self) -> DeltaRetainedAudit {
        let store = self.store.audit();
        let deletion_vectors = self
            .arena
            .active_files
            .iter()
            .filter(|file| file.deletion_vector.is_some())
            .count();
        let inventory_bytes = self
            .arena
            .provider_inventory
            .iter()
            .filter(|entry| match &entry.revision {
                DeltaInventoryRevision::ContentSha256 { .. } => true,
                DeltaInventoryRevision::ObjectMeta { content_sha256, .. } => {
                    content_sha256.is_some()
                }
                DeltaInventoryRevision::LocalFileStamp { .. } => false,
            })
            .fold(0_u64, |total, entry| {
                total.saturating_add(
                    entry
                        .observed_bytes
                        .as_str()
                        .parse::<u64>()
                        .unwrap_or(u64::MAX),
                )
            });
        DeltaRetainedAudit {
            retained_bytes: DeltaDecimal::from_u64(self.arena.retained_bytes),
            log_artifacts: DeltaDecimal::from_u64(self.arena.log_artifacts.len() as u64),
            action_occurrences: DeltaDecimal::from_u64(self.arena.action_occurrences.len() as u64),
            active_files: DeltaDecimal::from_u64(self.arena.active_files.len() as u64),
            tombstones: DeltaDecimal::from_u64(self.arena.tombstones.len() as u64),
            deletion_vectors: DeltaDecimal::from_u64(deletion_vectors as u64),
            provider_inventory_entries: DeltaDecimal::from_u64(
                self.arena.provider_inventory.len() as u64
            ),
            provider_inventory_bytes: DeltaDecimal::from_u64(inventory_bytes),
            read_operations: DeltaDecimal::from_u64(store.read_operations),
            distinct_read_paths: DeltaDecimal::from_u64(store.read_paths.len() as u64),
            observed_read_bytes: DeltaDecimal::from_u64(store.observed_read_bytes),
            denied_mutations: DeltaDecimal::from_u64(store.denied_mutations),
            denied_unadmitted_reads: DeltaDecimal::from_u64(store.denied_unadmitted_reads),
            denied_revision_drifts: DeltaDecimal::from_u64(store.denied_revision_drifts),
        }
    }

    pub async fn provider(
        &self,
    ) -> Result<Arc<dyn TableProvider>, datafusion::error::DataFusionError> {
        self.validate_provider_inventory().await.map_err(|reason| {
            datafusion::error::DataFusionError::Plan(format!(
                "remote Delta provider revision check failed before Query: {reason}"
            ))
        })?;
        let provider = self.table.table_provider().await?;
        if provider
            .downcast_ref::<deltalake::delta_datafusion::DeltaScanNext>()
            .is_none()
        {
            return Err(datafusion::error::DataFusionError::Plan(
                "delta-rs did not return DeltaScanNext for the remote bound table".to_owned(),
            ));
        }
        Ok(provider)
    }

    pub async fn validate_provider_inventory(&self) -> Result<(), String> {
        self.store.validate_frozen_inventory().await?;
        let audit = self.store.audit();
        if audit.denied_mutations != 0
            || audit.denied_unadmitted_reads != 0
            || audit.denied_revision_drifts != 0
        {
            return Err(format!(
                "Delta read audit contains denied operations: mutations={}, unadmittedReads={}, revisionDrifts={}",
                audit.denied_mutations, audit.denied_unadmitted_reads, audit.denied_revision_drifts
            ));
        }
        Ok(())
    }

    pub fn member_subjects(&self) -> impl Iterator<Item = &DeltaObjectStoreMemberSubject> {
        self.members.values()
    }

    pub fn resolve_member(
        &self,
        file_reference: &str,
    ) -> Result<DeltaObjectStoreMemberSubject, DeltaReferenceError> {
        self.members
            .get(file_reference)
            .cloned()
            .ok_or(DeltaReferenceError::UnknownMember)
    }

    pub fn retained_raw(
        &self,
        artifact_reference: &str,
        offset: usize,
        length: usize,
    ) -> Result<DeltaRetainedRawWindow, DeltaReferenceError> {
        const MAX_WINDOW: usize = 64 * 1024;
        if length == 0 || length > MAX_WINDOW {
            return Err(DeltaReferenceError::InvalidRawWindow);
        }
        let artifact = self
            .arena
            .log_artifacts
            .iter()
            .find(|artifact| artifact.reference == artifact_reference)
            .ok_or(DeltaReferenceError::UnknownRawReference)?;
        let decoded;
        let bytes = if artifact.raw_encoding == "base64" {
            decoded = BASE64
                .decode(&artifact.retained_raw)
                .map_err(|_| DeltaReferenceError::InvalidRawWindow)?;
            decoded.as_slice()
        } else {
            artifact.retained_raw.as_bytes()
        };
        let start = offset.min(bytes.len());
        let end = start.saturating_add(length).min(bytes.len());
        Ok(DeltaRetainedRawWindow {
            artifact_reference: artifact_reference.to_owned(),
            source_encoding: artifact.raw_encoding.clone(),
            offset: DeltaDecimal::from_u64(start as u64),
            length: DeltaDecimal::from_u64((end - start) as u64),
            total_bytes: DeltaDecimal::from_u64(bytes.len() as u64),
            data_base64: BASE64.encode(&bytes[start..end]),
        })
    }

    pub fn page(&self, request: DeltaPageRequest) -> Result<DeltaPage, DeltaReferenceError> {
        let (kind, total) = self.resolve_parent(&request.parent_reference)?;
        let offset = match request.cursor.as_deref() {
            Some(cursor) => self.decode_cursor(kind, cursor)?,
            None => request.offset.unwrap_or(0),
        };
        let limit = if request.limit == 0 {
            self.arena.max_page_size.min(100)
        } else {
            request
                .limit
                .min(self.arena.max_page_size)
                .min(crate::MAX_PAGE_SIZE)
        };
        let start = offset.min(total);
        let end = start.saturating_add(limit).min(total);
        let items = (start..end)
            .map(|index| match kind {
                DeltaPageKind::LogArtifacts => {
                    DeltaPageItem::LogArtifact(self.arena.log_artifacts[index].clone())
                }
                DeltaPageKind::ActionOccurrences => {
                    DeltaPageItem::ActionOccurrence(self.arena.action_occurrences[index].clone())
                }
                DeltaPageKind::ActiveFiles => {
                    DeltaPageItem::ActiveFile(self.arena.active_files[index].clone())
                }
                DeltaPageKind::Tombstones => {
                    DeltaPageItem::Tombstone(self.arena.tombstones[index].clone())
                }
                DeltaPageKind::ProviderInventory => {
                    DeltaPageItem::ProviderInventory(self.arena.provider_inventory[index].clone())
                }
            })
            .collect();
        Ok(DeltaPage {
            kind,
            items,
            offset: DeltaDecimal::from_u64(start as u64),
            next_cursor: (end < total).then(|| self.encode_cursor(kind, end)),
            total_items: DeltaDecimal::from_u64(total as u64),
        })
    }

    pub fn remeasure_retained_audit(&self) -> Result<DeltaNumericRetainedAudit, DeltaOpenError> {
        let retained_bytes = remeasure_serialized_bytes(&self.arena)?;
        let provider_inventory_bytes =
            crate::guarded_inventory_bytes(&self.arena.provider_inventory)?;
        let measured = DeltaNumericResourceVector {
            retained_bytes,
            log_artifacts: self.arena.log_artifacts.len() as u64,
            action_occurrences: self.arena.action_occurrences.len() as u64,
            active_files: self.arena.active_files.len() as u64,
            tombstones: self.arena.tombstones.len() as u64,
            deletion_vectors: self
                .arena
                .active_files
                .iter()
                .filter(|file| file.deletion_vector.is_some())
                .count() as u64,
            provider_inventory_entries: self.arena.provider_inventory.len() as u64,
            provider_inventory_bytes,
        };
        Ok(DeltaNumericRetainedAudit {
            measured,
            retained_bytes,
            witnessed_subjects: self.members.len() as u64,
            provider_paths: self.arena.provider_inventory.len() as u64,
            opaque_handles: crate::checked_opaque_handles(measured)?,
            agrees: retained_bytes == self.arena.retained_bytes,
        })
    }

    fn resolve_parent(&self, parent: &str) -> Result<(DeltaPageKind, usize), DeltaReferenceError> {
        [
            (
                &self.arena.sections.log_artifacts,
                DeltaPageKind::LogArtifacts,
                self.arena.log_artifacts.len(),
            ),
            (
                &self.arena.sections.action_occurrences,
                DeltaPageKind::ActionOccurrences,
                self.arena.action_occurrences.len(),
            ),
            (
                &self.arena.sections.active_files,
                DeltaPageKind::ActiveFiles,
                self.arena.active_files.len(),
            ),
            (
                &self.arena.sections.tombstones,
                DeltaPageKind::Tombstones,
                self.arena.tombstones.len(),
            ),
            (
                &self.arena.sections.provider_inventory,
                DeltaPageKind::ProviderInventory,
                self.arena.provider_inventory.len(),
            ),
        ]
        .into_iter()
        .find_map(|(reference, kind, total)| (reference == parent).then_some((kind, total)))
        .ok_or(DeltaReferenceError::UnknownParent)
    }

    fn encode_cursor(&self, kind: DeltaPageKind, offset: usize) -> String {
        let body = format!("{}:{kind:?}:{offset}", self.arena.namespace);
        format!("{body}:{:016x}", crate::checksum(body.as_bytes()))
    }

    fn decode_cursor(
        &self,
        kind: DeltaPageKind,
        cursor: &str,
    ) -> Result<usize, DeltaReferenceError> {
        let (body, supplied_checksum) = cursor
            .rsplit_once(':')
            .ok_or(DeltaReferenceError::ForgedCursor)?;
        let expected_body_prefix = format!("{}:{kind:?}:", self.arena.namespace);
        if !body.starts_with(&expected_body_prefix)
            || supplied_checksum != format!("{:016x}", crate::checksum(body.as_bytes()))
        {
            return Err(DeltaReferenceError::ForgedCursor);
        }
        body[expected_body_prefix.len()..]
            .parse()
            .map_err(|_| DeltaReferenceError::ForgedCursor)
    }
}

fn remeasure_serialized_bytes(arena: &RemoteArena) -> Result<u64, DeltaOpenError> {
    let values = [
        serde_json::to_vec(&arena.bound_version),
        serde_json::to_vec(&arena.protocol),
        serde_json::to_vec(&arena.metadata),
        serde_json::to_vec(&arena.capabilities),
        serde_json::to_vec(&arena.action_coverage),
        serde_json::to_vec(&arena.log_artifacts),
        serde_json::to_vec(&arena.action_occurrences),
        serde_json::to_vec(&arena.active_files),
        serde_json::to_vec(&arena.tombstones),
        serde_json::to_vec(&arena.provider_inventory),
    ];
    let serialized = values.into_iter().try_fold(0_u64, |total, value| {
        let value = value.map_err(|_| DeltaOpenError::RetainedMeasurementOverflow)?;
        total
            .checked_add(u64::try_from(value.len()).unwrap_or(u64::MAX))
            .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
    })?;
    arena
        .log_artifacts
        .iter()
        .try_fold(serialized, |total, artifact| {
            total
                .checked_add(u64::try_from(artifact.retained_raw.len()).unwrap_or(u64::MAX))
                .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
        })
}

fn validate_remote_request(
    table_url: &Url,
    root_prefix: &Path,
    limits: DeltaOpenLimits,
) -> Result<(), DeltaOpenError> {
    validate_limits(limits)?;
    if root_prefix.is_root() {
        return Err(DeltaOpenError::TableRoot(
            "remote Delta table root prefix must not be the object-store root".to_owned(),
        ));
    }
    if matches!(table_url.scheme(), "file" | "http" | "https")
        || !table_url.username().is_empty()
        || table_url.password().is_some()
        || table_url.query().is_some()
        || table_url.fragment().is_some()
    {
        return Err(DeltaOpenError::TableRoot(
            "remote Delta table URL must be credential-free, non-HTTP, and have no query or fragment"
                .to_owned(),
        ));
    }
    let url_prefix = Path::from_url_path(table_url.path())
        .map_err(|error| DeltaOpenError::TableRoot(error.to_string()))?;
    if &url_prefix != root_prefix {
        return Err(DeltaOpenError::TableRoot(format!(
            "virtual table URL path {url_prefix} does not equal the authorized root prefix {root_prefix}"
        )));
    }
    Ok(())
}

async fn load_delta(
    store: &RemoteReadOnlyStore,
    table_url: &Url,
    version: Option<u64>,
) -> Result<DeltaTable, DeltaOpenError> {
    let object_store: Arc<dyn ObjectStore> = Arc::new(store.clone());
    let mut builder = DeltaTableBuilder::from_url(table_url.clone())
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?
        .with_storage_backend(object_store, table_url.clone());
    if let Some(version) = version {
        builder = builder.with_version(version);
    }
    builder.load().await.map_err(map_delta_error)
}

async fn observe_log(
    store: &dyn ObjectStore,
    root_prefix: &Path,
    limits: DeltaOpenLimits,
) -> Result<RemoteLogObservation, DeltaOpenError> {
    let log_prefix = join_path(root_prefix, "_delta_log", "log artifact")?;
    let mut listed = store
        .list(Some(&log_prefix))
        .try_collect::<Vec<_>>()
        .await
        .map_err(|error| DeltaOpenError::LogRead(error.to_string()))?;
    listed.sort_by(|left, right| left.location.cmp(&right.location));
    if listed.len() > limits.log_artifacts {
        return Err(bound_error(
            "log artifacts",
            listed.len() as u64,
            limits.log_artifacts as u64,
        ));
    }

    let mut artifacts = Vec::with_capacity(listed.len());
    let mut object_meta = BTreeMap::new();
    let mut total_bytes = 0_u64;
    let mut latest_json_version = None;
    let mut fingerprint = Sha256::new();
    for meta in listed {
        if !meta.location.prefix_matches(&log_prefix) {
            return Err(DeltaOpenError::ReferencedPath {
                scope: "log artifact",
                path: meta.location.to_string(),
                reason: "listed object escapes the authorized Delta log prefix".to_owned(),
            });
        }
        let relative = relative_path(root_prefix, &meta.location, "log artifact")?;
        total_bytes = total_bytes
            .checked_add(meta.size)
            .ok_or_else(|| bound_error("log bytes", u64::MAX, limits.log_bytes))?;
        if total_bytes > limits.log_bytes {
            return Err(bound_error("log bytes", total_bytes, limits.log_bytes));
        }
        if meta.size > limits.raw_artifact_bytes_each {
            return Err(bound_error(
                "raw artifact bytes",
                meta.size,
                limits.raw_artifact_bytes_each,
            ));
        }
        let mut options = GetOptions::default();
        options.if_match.clone_from(&meta.e_tag);
        options.version.clone_from(&meta.version);
        let result = store
            .get_opts(&meta.location, options)
            .await
            .map_err(|error| DeltaOpenError::LogRead(error.to_string()))?;
        if !same_meta_revision(&meta, &result.meta) {
            return Err(DeltaOpenError::SelectionDrift {
                selected_fingerprint: revision_label(&meta),
                opened_fingerprint: revision_label(&result.meta),
            });
        }
        let bytes = result
            .bytes()
            .await
            .map_err(|error| DeltaOpenError::LogRead(error.to_string()))?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) != meta.size {
            return Err(DeltaOpenError::SelectionDrift {
                selected_fingerprint: format!("{} bytes", meta.size),
                opened_fingerprint: format!("{} bytes", bytes.len()),
            });
        }
        let (kind, version) = classify_log_artifact(&relative);
        if kind == crate::DeltaLogArtifactKind::JsonCommit {
            latest_json_version = latest_json_version.max(version);
        }
        let sha256 = hex_digest(&bytes);
        fingerprint.update(relative.as_bytes());
        fingerprint.update(meta.size.to_le_bytes());
        fingerprint.update(meta.e_tag.as_deref().unwrap_or("").as_bytes());
        fingerprint.update(meta.version.as_deref().unwrap_or("").as_bytes());
        fingerprint.update(sha256.as_bytes());
        object_meta.insert(relative.clone(), meta);
        artifacts.push(ObservedArtifact {
            path: relative,
            kind,
            version,
            bytes: bytes.to_vec(),
            sha256,
        });
    }

    let next_version = latest_json_version.map_or(0, |version| version.saturating_add(1));
    let negative_path = join_path(
        root_prefix,
        &format!("_delta_log/{next_version:020}.json"),
        "next log version",
    )?;
    match store.head(&negative_path).await {
        Err(object_store::Error::NotFound { .. }) => {}
        Ok(meta) => {
            return Err(DeltaOpenError::SelectionDrift {
                selected_fingerprint: "negative-observation".to_owned(),
                opened_fingerprint: revision_label(&meta),
            });
        }
        Err(error) => return Err(DeltaOpenError::LogRead(error.to_string())),
    }
    fingerprint.update(b"negative:");
    fingerprint.update(negative_path.as_ref().as_bytes());
    Ok(RemoteLogObservation {
        evidence: LogObservation {
            fingerprint: format!("sha256:{:x}", fingerprint.finalize()),
            latest_json_version,
            artifacts,
        },
        object_meta,
        negative_path,
    })
}

fn ensure_same_observation(
    before: &RemoteLogObservation,
    after: &RemoteLogObservation,
) -> Result<(), DeltaOpenError> {
    if before.evidence.fingerprint == after.evidence.fingerprint
        && before.negative_path == after.negative_path
    {
        Ok(())
    } else {
        Err(DeltaOpenError::SelectionDrift {
            selected_fingerprint: before.evidence.fingerprint.clone(),
            opened_fingerprint: after.evidence.fingerprint.clone(),
        })
    }
}

fn join_path(root: &Path, relative: &str, scope: &'static str) -> Result<Path, DeltaOpenError> {
    let relative = Path::parse(relative).map_err(|error| DeltaOpenError::ReferencedPath {
        scope,
        path: relative.to_owned(),
        reason: error.to_string(),
    })?;
    Ok(Path::from_iter(root.parts().chain(relative.parts())))
}

fn relative_path(root: &Path, full: &Path, scope: &'static str) -> Result<String, DeltaOpenError> {
    let suffix = full
        .prefix_match(root)
        .ok_or_else(|| DeltaOpenError::ReferencedPath {
            scope,
            path: full.to_string(),
            reason: "object escapes the authorized Delta table prefix".to_owned(),
        })?;
    let relative = Path::from_iter(suffix);
    if relative.is_root() {
        return Err(DeltaOpenError::ReferencedPath {
            scope,
            path: full.to_string(),
            reason: "object resolves to the table root".to_owned(),
        });
    }
    Ok(relative.to_string())
}

fn same_meta_revision(left: &ObjectMeta, right: &ObjectMeta) -> bool {
    left.location == right.location
        && left.size == right.size
        && left.e_tag == right.e_tag
        && left.version == right.version
}

fn revision_label(meta: &ObjectMeta) -> String {
    format!(
        "path={};bytes={};etag={};version={}",
        meta.location,
        meta.size,
        meta.e_tag.as_deref().unwrap_or("<none>"),
        meta.version.as_deref().unwrap_or("<none>")
    )
}

#[allow(clippy::too_many_arguments)]
async fn build_provider_inventory(
    store: &RemoteReadOnlyStore,
    root_prefix: &Path,
    table_url: &Url,
    observation: &RemoteLogObservation,
    log_artifacts: &[DeltaLogArtifact],
    actions: &[DeltaActionOccurrence],
    active_files: &[DeltaLogicalFile],
    limits: DeltaOpenLimits,
    namespace: &str,
) -> Result<
    (
        Vec<DeltaProviderInventoryEntry>,
        Vec<(Path, RemoteFrozenRevision)>,
    ),
    DeltaOpenError,
> {
    let mut paths = BTreeMap::new();
    for artifact in log_artifacts {
        paths.insert(artifact.path.clone(), DeltaInventoryRole::Log);
    }
    for file in active_files {
        paths.insert(file.path.clone(), DeltaInventoryRole::Data);
        if let Some(path) = file
            .deletion_vector
            .as_ref()
            .and_then(|vector| vector.inventory_path.as_ref())
        {
            paths.insert(path.clone(), DeltaInventoryRole::DeletionVector);
        }
    }
    for action in actions {
        if action.kind == DeltaActionKind::AddCdcFile
            && let Some(path) = action.path.as_deref()
        {
            paths.insert(
                normalize_inventory_path_for_table(path, table_url, "change data feed file")?,
                DeltaInventoryRole::ChangeDataFeed,
            );
        }
    }
    if paths.len() > limits.provider_inventory_entries {
        return Err(bound_error(
            "provider inventory entries",
            paths.len() as u64,
            limits.provider_inventory_entries as u64,
        ));
    }

    let log_hashes: BTreeMap<_, _> = log_artifacts
        .iter()
        .map(|artifact| (artifact.path.as_str(), artifact.sha256.as_str()))
        .collect();
    let mut inventory = Vec::with_capacity(paths.len());
    let mut frozen = Vec::with_capacity(paths.len());
    let mut guarded_bytes = 0_u64;
    for (index, (relative, role)) in paths.into_iter().enumerate() {
        let full_path = join_path(root_prefix, &relative, inventory_scope(role))?;
        let (meta, content_sha256) = if role == DeltaInventoryRole::Log {
            let meta = observation
                .object_meta
                .get(&relative)
                .cloned()
                .ok_or_else(|| {
                    DeltaOpenError::ProviderInventory(format!(
                        "retained log artifact {relative} has no matching ObjectMeta observation"
                    ))
                })?;
            let digest = log_hashes.get(relative.as_str()).ok_or_else(|| {
                DeltaOpenError::ProviderInventory(format!(
                    "retained log artifact {relative} has no matching digest"
                ))
            })?;
            (meta, Some((*digest).to_owned()))
        } else {
            let meta =
                store
                    .head(&full_path)
                    .await
                    .map_err(|error| DeltaOpenError::ReferencedPath {
                        scope: inventory_scope(role),
                        path: relative.clone(),
                        reason: error.to_string(),
                    })?;
            let content_sha256 = if role == DeltaInventoryRole::DeletionVector {
                if meta.size > limits.raw_artifact_bytes_each {
                    return Err(bound_error(
                        "raw deletion-vector bytes",
                        meta.size,
                        limits.raw_artifact_bytes_each,
                    ));
                }
                let mut options = GetOptions::default();
                options.if_match.clone_from(&meta.e_tag);
                options.version.clone_from(&meta.version);
                let result = store.get_opts(&full_path, options).await.map_err(|error| {
                    DeltaOpenError::ReferencedPath {
                        scope: "deletion vector",
                        path: relative.clone(),
                        reason: error.to_string(),
                    }
                })?;
                if !same_meta_revision(&meta, &result.meta) {
                    return Err(DeltaOpenError::SelectionDrift {
                        selected_fingerprint: revision_label(&meta),
                        opened_fingerprint: revision_label(&result.meta),
                    });
                }
                let bytes = result
                    .bytes()
                    .await
                    .map_err(|error| DeltaOpenError::LogRead(error.to_string()))?;
                if u64::try_from(bytes.len()).unwrap_or(u64::MAX) != meta.size {
                    return Err(DeltaOpenError::SelectionDrift {
                        selected_fingerprint: format!("{} bytes", meta.size),
                        opened_fingerprint: format!("{} bytes", bytes.len()),
                    });
                }
                Some(hex_digest(&bytes))
            } else {
                if meta.e_tag.is_none() && meta.version.is_none() {
                    return Err(DeltaOpenError::ProviderInventory(format!(
                        "remote {role:?} object {relative} has neither ObjectMeta ETag nor version; full data hashing is intentionally forbidden"
                    )));
                }
                None
            };
            (meta, content_sha256)
        };
        if content_sha256.is_some() {
            guarded_bytes = guarded_bytes
                .checked_add(meta.size)
                .ok_or(DeltaOpenError::RetainedMeasurementOverflow)?;
            if guarded_bytes > limits.provider_inventory_bytes {
                return Err(bound_error(
                    "provider inventory bytes",
                    guarded_bytes,
                    limits.provider_inventory_bytes,
                ));
            }
        }
        let revision = RemoteFrozenRevision::from_meta(&meta, content_sha256.clone());
        inventory.push(DeltaProviderInventoryEntry {
            reference: format!("delta-inventory-{namespace}-{index:x}"),
            path: relative,
            role,
            observed_bytes: DeltaDecimal::from_u64(meta.size),
            revision: DeltaInventoryRevision::ObjectMeta {
                e_tag: meta.e_tag,
                version: meta.version,
                content_sha256,
            },
        });
        frozen.push((full_path, revision));
    }
    Ok((inventory, frozen))
}

fn build_members(
    active_files: &[DeltaLogicalFile],
    actions: &[DeltaActionOccurrence],
    table_url: &Url,
) -> Result<BTreeMap<String, DeltaObjectStoreMemberSubject>, DeltaOpenError> {
    let mut members = BTreeMap::new();
    for file in active_files {
        members.insert(
            file.file_reference.clone(),
            DeltaObjectStoreMemberSubject {
                file_reference: file.file_reference.clone(),
                object_path: normalize_inventory_path_for_table(
                    &file.path,
                    table_url,
                    "active data file",
                )?,
                role: DeltaMemberRole::Data,
            },
        );
    }
    for action in actions {
        if action.kind != DeltaActionKind::AddCdcFile {
            continue;
        }
        let (Some(reference), Some(path)) =
            (action.logical_file_reference.as_ref(), action.path.as_ref())
        else {
            continue;
        };
        members
            .entry(reference.clone())
            .or_insert(DeltaObjectStoreMemberSubject {
                file_reference: reference.clone(),
                object_path: normalize_inventory_path_for_table(
                    path,
                    table_url,
                    "change data feed file",
                )?,
                role: DeltaMemberRole::ChangeDataFeed,
            });
    }
    Ok(members)
}

fn inventory_scope(role: DeltaInventoryRole) -> &'static str {
    match role {
        DeltaInventoryRole::Log => "log artifact",
        DeltaInventoryRole::Data => "active data file",
        DeltaInventoryRole::ChangeDataFeed => "change data feed file",
        DeltaInventoryRole::DeletionVector => "deletion vector",
    }
}

pub async fn select_current_object_store(
    request: DeltaCurrentObjectStoreOpen,
) -> Result<DeltaObjectStoreSelection, DeltaOpenError> {
    validate_remote_request(&request.table_url, &request.root_prefix, request.limits)?;
    let store = RemoteReadOnlyStore::new(request.store.clone(), request.root_prefix.clone())
        .map_err(DeltaOpenError::TableRoot)?;
    let before = observe_log(&store, &request.root_prefix, request.limits).await?;
    let table = load_delta(&store, &request.table_url, None).await?;
    reject_catalog_managed(&table)?;
    let version = table.version().ok_or_else(|| {
        DeltaOpenError::Delta("delta-rs returned an uninitialized current table".to_owned())
    })?;
    let after = observe_log(&store, &request.root_prefix, request.limits).await?;
    ensure_same_observation(&before, &after)?;
    if after.evidence.latest_json_version != Some(version) {
        return Err(DeltaOpenError::VersionMismatch {
            expected: DeltaDecimal::from_u64(
                after.evidence.latest_json_version.unwrap_or(u64::MAX),
            ),
            actual: DeltaDecimal::from_u64(version),
        });
    }
    Ok(DeltaObjectStoreSelection {
        store: request.store,
        table_url: request.table_url,
        root_prefix: request.root_prefix,
        version,
        log_fingerprint: after.evidence.fingerprint,
        negative_path: after.negative_path,
        limits: request.limits,
    })
}

pub async fn open_selected_object_store(
    selection: DeltaObjectStoreSelection,
) -> Result<DeltaBoundObjectStoreTable, DeltaOpenError> {
    let store = RemoteReadOnlyStore::new(selection.store.clone(), selection.root_prefix.clone())
        .map_err(DeltaOpenError::TableRoot)?;
    let observation = observe_log(&store, &selection.root_prefix, selection.limits).await?;
    if observation.evidence.fingerprint != selection.log_fingerprint
        || observation.negative_path != selection.negative_path
    {
        return Err(DeltaOpenError::SelectionDrift {
            selected_fingerprint: selection.log_fingerprint,
            opened_fingerprint: observation.evidence.fingerprint,
        });
    }
    open_exact_internal(
        selection.store,
        selection.table_url,
        selection.root_prefix,
        selection.version,
        selection.limits,
        Some(observation),
    )
    .await
}

pub async fn open_exact_object_store(
    request: DeltaExactObjectStoreOpen,
) -> Result<DeltaBoundObjectStoreTable, DeltaOpenError> {
    validate_remote_request(&request.table_url, &request.root_prefix, request.limits)?;
    open_exact_internal(
        request.store,
        request.table_url,
        request.root_prefix,
        request.version,
        request.limits,
        None,
    )
    .await
}

async fn open_exact_internal(
    caller_store: Arc<dyn ObjectStore>,
    table_url: Url,
    root_prefix: Path,
    version: u64,
    limits: DeltaOpenLimits,
    observation: Option<RemoteLogObservation>,
) -> Result<DeltaBoundObjectStoreTable, DeltaOpenError> {
    validate_remote_request(&table_url, &root_prefix, limits)?;
    let store = RemoteReadOnlyStore::new(caller_store, root_prefix.clone())
        .map_err(DeltaOpenError::TableRoot)?;
    let before = match observation {
        Some(observation) => observation,
        None => observe_log(&store, &root_prefix, limits).await?,
    };
    let table = load_delta(&store, &table_url, Some(version)).await?;
    reject_catalog_managed(&table)?;
    let actual = table.version().ok_or_else(|| {
        DeltaOpenError::Delta("delta-rs returned an uninitialized exact table".to_owned())
    })?;
    if actual != version {
        return Err(DeltaOpenError::VersionMismatch {
            expected: DeltaDecimal::from_u64(version),
            actual: DeltaDecimal::from_u64(actual),
        });
    }
    let after_load = observe_log(&store, &root_prefix, limits).await?;
    ensure_same_observation(&before, &after_load)?;

    let namespace = make_namespace(version, &after_load.evidence.fingerprint);
    let state = table
        .snapshot()
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?;
    let protocol = protocol_evidence(state.protocol())?;
    let metadata = metadata_evidence(state.metadata())?;
    reject_catalog_features(&protocol, &metadata)?;
    let (log_artifacts, mut actions, action_coverage) =
        retain_log_evidence(&after_load.evidence, version, limits, &namespace)?;
    let active_files = retain_active_files(&table, limits, &namespace, &table_url).await?;
    let deletion_vectors = active_files
        .iter()
        .filter(|file| file.deletion_vector.is_some())
        .count();
    if deletion_vectors > limits.deletion_vectors {
        return Err(bound_error(
            "deletion vectors",
            deletion_vectors as u64,
            limits.deletion_vectors as u64,
        ));
    }
    let tombstones = retain_tombstones(&table, limits, &namespace).await?;
    let active_by_path: BTreeMap<_, _> = active_files
        .iter()
        .map(|file| (file.path.clone(), file.file_reference.clone()))
        .collect();
    let mut cdf_references = BTreeMap::new();
    for action in &mut actions {
        if let Some(path) = action.path.as_ref() {
            action.logical_file_reference = if action.kind == DeltaActionKind::AddCdcFile {
                let next = cdf_references.len();
                Some(
                    cdf_references
                        .entry(path.clone())
                        .or_insert_with(|| format!("delta-cdf-{namespace}-{next:x}"))
                        .clone(),
                )
            } else {
                active_by_path.get(path).cloned()
            };
        }
    }

    let (provider_inventory, frozen) = build_provider_inventory(
        &store,
        &root_prefix,
        &table_url,
        &after_load,
        &log_artifacts,
        &actions,
        &active_files,
        limits,
        &namespace,
    )
    .await?;
    let members = build_members(&active_files, &actions, &table_url)?;
    let final_observation = observe_log(&store, &root_prefix, limits).await?;
    ensure_same_observation(&after_load, &final_observation)?;
    store
        .freeze(frozen, [final_observation.negative_path.clone()])
        .map_err(DeltaOpenError::ProviderInventory)?;

    let provider = table
        .table_provider()
        .await
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?;
    let delta_provider = provider
        .downcast_ref::<deltalake::delta_datafusion::DeltaScanNext>()
        .ok_or_else(|| {
            DeltaOpenError::ProviderInventory(
                "delta-rs did not return DeltaScanNext during remote qualification".to_owned(),
            )
        })?;
    let session = SessionContext::new();
    delta_provider
        .deletion_vectors(&session.state())
        .await
        .map_err(|error| DeltaOpenError::ProviderInventory(error.to_string()))?;
    store
        .validate_frozen_inventory()
        .await
        .map_err(DeltaOpenError::ProviderInventory)?;

    let capabilities = capability_evidence(&protocol, &metadata, &actions);
    let bound_version = DeltaBoundVersion {
        version: DeltaDecimal::from_u64(version),
        log_fingerprint: final_observation.evidence.fingerprint,
        table_id: state.metadata().id().to_owned(),
        table_name: state.metadata().name().map(ToOwned::to_owned),
        created_time_ms: state.metadata().created_time().map(DeltaDecimal::from_i64),
    };
    let sections = DeltaArenaSections {
        log_artifacts: format!("delta-log-{namespace}"),
        action_occurrences: format!("delta-actions-{namespace}"),
        active_files: format!("delta-active-{namespace}"),
        tombstones: format!("delta-tombstones-{namespace}"),
        provider_inventory: format!("delta-inventory-{namespace}"),
    };
    let retained_bytes = measure_retained(
        &bound_version,
        &protocol,
        &metadata,
        &capabilities,
        &action_coverage,
        &log_artifacts,
        &actions,
        &active_files,
        &tombstones,
        &provider_inventory,
    )?;
    if retained_bytes > limits.retained_bytes {
        return Err(bound_error(
            "retained bytes",
            retained_bytes,
            limits.retained_bytes,
        ));
    }

    Ok(DeltaBoundObjectStoreTable {
        table: Arc::new(table),
        store,
        arena: RemoteArena {
            bound_version,
            protocol,
            metadata,
            capabilities,
            action_coverage,
            sections,
            log_artifacts,
            action_occurrences: actions,
            active_files,
            tombstones,
            provider_inventory,
            retained_bytes,
            namespace,
            max_page_size: limits.page_size,
        },
        members,
    })
}
