use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use datafusion::prelude::SessionContext;
use deltalake::kernel::{DeletionVectorDescriptor, Metadata, Protocol};
use deltalake::{DeltaTable, DeltaTableBuilder};
use futures::TryStreamExt;
use object_store::ObjectStore;
use prisena_model::file_stamp;
use serde_json::Value;
use sha2::{Digest, Sha256};
use url::Url;

use crate::local_store::{FrozenRevision, LocalReadOnlyStore};
use crate::{
    DeltaActionCoverage, DeltaActionCoverageStatus, DeltaActionKind, DeltaActionOccurrence,
    DeltaArenaSections, DeltaBoundTable, DeltaBoundVersion, DeltaCapabilities,
    DeltaCapabilityStatus, DeltaCdfQualification, DeltaCurrentLocalOpen, DeltaDecimal,
    DeltaDeletionVectorEvidence, DeltaExactLocalOpen, DeltaInventoryRevision, DeltaInventoryRole,
    DeltaKeyValue, DeltaLocalSelection, DeltaLogArtifact, DeltaLogArtifactKind, DeltaLogicalFile,
    DeltaMetadataEvidence, DeltaOpenError, DeltaOpenLimits, DeltaProtocolEvidence,
    DeltaProviderInventoryEntry, DeltaTombstone,
};

static NEXT_NAMESPACE: AtomicU64 = AtomicU64::new(1);
// A private registry identity avoids DataFusion's pre-registered process-root
// `file://` store. The backing implementation remains the caller-owned local
// ObjectStore rooted at the authorized table directory.
const VIRTUAL_TABLE_URL: &str = "memory:///";

#[derive(Clone)]
pub(crate) struct ObservedArtifact {
    pub(crate) path: String,
    pub(crate) kind: DeltaLogArtifactKind,
    pub(crate) version: Option<u64>,
    pub(crate) bytes: Vec<u8>,
    pub(crate) sha256: String,
}

#[derive(Clone)]
pub(crate) struct LogObservation {
    pub(crate) fingerprint: String,
    pub(crate) latest_json_version: Option<u64>,
    pub(crate) artifacts: Vec<ObservedArtifact>,
}

pub async fn select_current_local(
    request: DeltaCurrentLocalOpen,
) -> Result<DeltaLocalSelection, DeltaOpenError> {
    validate_limits(request.limits)?;
    let store = local_store(&request.table_root)?;
    let root = store.canonical_root().to_path_buf();
    let before = observe_log(&store, request.limits).await?;
    let table = load_delta(&store, None).await?;
    reject_catalog_managed(&table)?;
    let version = table.version().ok_or_else(|| {
        DeltaOpenError::Delta("delta-rs returned an uninitialized current table".to_owned())
    })?;
    let after = observe_log(&store, request.limits).await?;
    if before.fingerprint != after.fingerprint {
        return Err(DeltaOpenError::SelectionDrift {
            selected_fingerprint: before.fingerprint,
            opened_fingerprint: after.fingerprint,
        });
    }
    if after.latest_json_version != Some(version) {
        return Err(DeltaOpenError::VersionMismatch {
            expected: DeltaDecimal::from_u64(after.latest_json_version.unwrap_or(u64::MAX)),
            actual: DeltaDecimal::from_u64(version),
        });
    }
    Ok(DeltaLocalSelection {
        table_root: root,
        version,
        log_fingerprint: after.fingerprint,
        limits: request.limits,
    })
}

pub async fn open_selected_local(
    selection: DeltaLocalSelection,
) -> Result<DeltaBoundTable, DeltaOpenError> {
    let store = local_store(&selection.table_root)?;
    let observation = observe_log(&store, selection.limits).await?;
    if observation.fingerprint != selection.log_fingerprint {
        return Err(DeltaOpenError::SelectionDrift {
            selected_fingerprint: selection.log_fingerprint,
            opened_fingerprint: observation.fingerprint,
        });
    }
    open_exact_internal(
        store,
        selection.version,
        selection.limits,
        Some(observation),
    )
    .await
}

pub async fn open_exact_local(
    request: DeltaExactLocalOpen,
) -> Result<DeltaBoundTable, DeltaOpenError> {
    validate_limits(request.limits)?;
    let store = local_store(&request.table_root)?;
    open_exact_internal(store, request.version, request.limits, None).await
}

async fn open_exact_internal(
    store: LocalReadOnlyStore,
    version: u64,
    limits: DeltaOpenLimits,
    observation: Option<LogObservation>,
) -> Result<DeltaBoundTable, DeltaOpenError> {
    validate_limits(limits)?;
    let before = match observation {
        Some(observation) => observation,
        None => observe_log(&store, limits).await?,
    };
    let namespace = make_namespace(version, &before.fingerprint);
    // Decode and validate the retained occurrence stream before giving the
    // upstream reader a chance to reconcile an ambiguous commit.
    let (log_artifacts, mut actions, action_coverage) =
        retain_log_evidence(&before, version, limits, &namespace)?;
    let table = load_delta(&store, Some(version)).await?;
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
    let after_load = observe_log(&store, limits).await?;
    if before.fingerprint != after_load.fingerprint {
        return Err(DeltaOpenError::SelectionDrift {
            selected_fingerprint: before.fingerprint,
            opened_fingerprint: after_load.fingerprint,
        });
    }

    let state = table
        .snapshot()
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?;
    let protocol = protocol_evidence(state.protocol())?;
    let metadata = metadata_evidence(state.metadata())?;
    reject_catalog_features(&protocol, &metadata)?;

    let active_files = retain_active_files(
        &table,
        limits,
        &namespace,
        &Url::parse(VIRTUAL_TABLE_URL).expect("static virtual root"),
    )
    .await?;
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

    let (cdf_qualification, cdf_inventory_paths) =
        qualify_local_cdf(&store, version, &metadata, &actions);

    let provider_inventory = build_provider_inventory(
        &store,
        &log_artifacts,
        &actions,
        &active_files,
        &cdf_inventory_paths,
        limits,
        &namespace,
    )?;
    let members = build_members(&store, &active_files, &actions)?;
    store
        .freeze(provider_inventory.iter().map(|entry| {
            let bytes = entry
                .observed_bytes
                .as_str()
                .parse::<u64>()
                .unwrap_or(u64::MAX);
            let revision = match &entry.revision {
                DeltaInventoryRevision::ContentSha256 { sha256 } => FrozenRevision::ContentSha256 {
                    bytes,
                    sha256: sha256.clone(),
                },
                DeltaInventoryRevision::LocalFileStamp { modified_nanos } => {
                    FrozenRevision::LocalFileStamp(prisena_model::FileStamp {
                        bytes,
                        modified_nanos: modified_nanos
                            .as_str()
                            .parse::<u128>()
                            .unwrap_or(u128::MAX),
                    })
                }
                DeltaInventoryRevision::ObjectMeta { .. } => unreachable!(
                    "local provider inventory never contains remote ObjectMeta revisions"
                ),
            };
            (entry.path.clone(), revision)
        }))
        .map_err(DeltaOpenError::ProviderInventory)?;

    let provider = table
        .table_provider()
        .await
        .map_err(|error| map_delta_message(error.to_string()))?;
    let delta_provider = provider
        .downcast_ref::<deltalake::delta_datafusion::DeltaScanNext>()
        .ok_or_else(|| {
            DeltaOpenError::ProviderInventory(
                "delta-rs did not return DeltaScanNext during qualification".to_owned(),
            )
        })?;
    let session = SessionContext::new();
    delta_provider
        .deletion_vectors(&session.state())
        .await
        .map_err(|error| DeltaOpenError::ProviderInventory(error.to_string()))?;

    let final_observation = observe_log(&store, limits).await?;
    if after_load.fingerprint != final_observation.fingerprint {
        return Err(DeltaOpenError::SelectionDrift {
            selected_fingerprint: after_load.fingerprint,
            opened_fingerprint: final_observation.fingerprint,
        });
    }

    let mut capabilities = capability_evidence(&protocol, &metadata, &actions);
    capabilities.change_data_feed = cdf_qualification.status;
    let bound_version = DeltaBoundVersion {
        version: DeltaDecimal::from_u64(version),
        log_fingerprint: final_observation.fingerprint,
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
    )?
    .checked_add(
        u64::try_from(
            serde_json::to_vec(&cdf_qualification)
                .map_err(|_| DeltaOpenError::RetainedMeasurementOverflow)?
                .len(),
        )
        .unwrap_or(u64::MAX),
    )
    .ok_or(DeltaOpenError::RetainedMeasurementOverflow)?;
    if retained_bytes > limits.retained_bytes {
        return Err(bound_error(
            "retained bytes",
            retained_bytes,
            limits.retained_bytes,
        ));
    }

    Ok(DeltaBoundTable {
        table: Arc::new(table),
        store,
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
        members,
        retained_bytes,
        cdf_qualification,
        namespace,
        max_page_size: limits.page_size,
    })
}

fn build_members(
    store: &LocalReadOnlyStore,
    active_files: &[DeltaLogicalFile],
    actions: &[DeltaActionOccurrence],
) -> Result<BTreeMap<String, crate::DeltaMemberSubject>, DeltaOpenError> {
    let mut members = BTreeMap::new();
    for file in active_files {
        members.insert(
            file.file_reference.clone(),
            crate::DeltaMemberSubject {
                file_reference: file.file_reference.clone(),
                canonical_path: contained_file(store, &file.path, "active data file")?,
                role: crate::DeltaMemberRole::Data,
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
            .or_insert(crate::DeltaMemberSubject {
                file_reference: reference.clone(),
                canonical_path: contained_file(store, path, "change data feed file")?,
                role: crate::DeltaMemberRole::ChangeDataFeed,
            });
    }
    Ok(members)
}

fn qualify_local_cdf(
    store: &LocalReadOnlyStore,
    bound_version: u64,
    metadata: &DeltaMetadataEvidence,
    actions: &[DeltaActionOccurrence],
) -> (DeltaCdfQualification, BTreeSet<String>) {
    let configured = metadata
        .configuration
        .iter()
        .find(|entry| entry.key == "delta.enableChangeDataFeed")
        .is_some_and(|entry| entry.value.eq_ignore_ascii_case("true"));
    let has_cdc_action = actions
        .iter()
        .any(|action| action.kind == DeltaActionKind::AddCdcFile);
    if !configured {
        let (status, reason) = if has_cdc_action {
            (
                DeltaCapabilityStatus::Unsupported,
                "retained CDC actions disagree with the bound metadata configuration".to_owned(),
            )
        } else {
            (
                DeltaCapabilityStatus::NotPresent,
                "the bound table metadata does not enable Change Data Feed".to_owned(),
            )
        };
        return (
            DeltaCdfQualification {
                status,
                minimum_version: None,
                maximum_version: None,
                registered_as_default_table: false,
                reason: Some(reason),
            },
            BTreeSet::new(),
        );
    }

    if metadata.configuration.iter().any(|entry| {
        entry.key == "delta.columnMapping.mode" && !entry.value.eq_ignore_ascii_case("none")
    }) {
        return unsupported_cdf(
            "the pinned delta-rs native CDF scanner rejects column-mapped tables",
        );
    }

    let start = actions
        .iter()
        .filter(|action| action.kind == DeltaActionKind::Metadata)
        .filter(|action| {
            action
                .raw
                .pointer("/metaData/configuration/delta.enableChangeDataFeed")
                .and_then(Value::as_str)
                .is_some_and(|value| value.eq_ignore_ascii_case("true"))
        })
        .filter_map(|action| action.version.as_str().parse::<u64>().ok())
        .min();
    let Some(start) = start else {
        return unsupported_cdf(
            "the enabling metadata action is outside the retained JSON occurrence terminal",
        );
    };

    let retained_versions: BTreeSet<u64> = actions
        .iter()
        .filter_map(|action| action.version.as_str().parse::<u64>().ok())
        .collect();
    if (start..=bound_version).any(|version| !retained_versions.contains(&version)) {
        return unsupported_cdf(
            "the exact CDF range is not closed by a contiguous retained JSON commit sequence",
        );
    }

    let mut paths = BTreeSet::new();
    for action in actions.iter().filter(|action| {
        action
            .version
            .as_str()
            .parse::<u64>()
            .is_ok_and(|version| version >= start && version <= bound_version)
    }) {
        let is_cdc = action.kind == DeltaActionKind::AddCdcFile;
        let is_changed_file = matches!(action.kind, DeltaActionKind::Add | DeltaActionKind::Remove)
            && action
                .raw
                .get(match action.kind {
                    DeltaActionKind::Add => "add",
                    DeltaActionKind::Remove => "remove",
                    _ => unreachable!(),
                })
                .and_then(|value| value.get("dataChange"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
        if !is_cdc && !is_changed_file {
            continue;
        }
        if !is_cdc
            && action
                .raw
                .get(match action.kind {
                    DeltaActionKind::Add => "add",
                    DeltaActionKind::Remove => "remove",
                    _ => unreachable!(),
                })
                .and_then(|value| value.get("deletionVector"))
                .is_some_and(|value| !value.is_null())
        {
            return unsupported_cdf(
                "the admitted native CDF range contains a deletion-vector file action",
            );
        }
        let Some(path) = action.path.as_deref() else {
            return unsupported_cdf("a retained CDF file action has no path");
        };
        let path = match normalize_inventory_path(path, "change data feed file") {
            Ok(path) => path,
            Err(error) => return unsupported_cdf(&error.to_string()),
        };
        if let Err(error) = contained_file(store, &path, "change data feed file") {
            return unsupported_cdf(&error.to_string());
        }
        paths.insert(path);
    }

    (
        DeltaCdfQualification {
            status: DeltaCapabilityStatus::Available,
            minimum_version: Some(DeltaDecimal::from_u64(start)),
            maximum_version: Some(DeltaDecimal::from_u64(bound_version)),
            registered_as_default_table: false,
            reason: None,
        },
        paths,
    )
}

fn unsupported_cdf(reason: &str) -> (DeltaCdfQualification, BTreeSet<String>) {
    (
        DeltaCdfQualification {
            status: DeltaCapabilityStatus::Unsupported,
            minimum_version: None,
            maximum_version: None,
            registered_as_default_table: false,
            reason: Some(reason.to_owned()),
        },
        BTreeSet::new(),
    )
}

async fn load_delta(
    store: &LocalReadOnlyStore,
    version: Option<u64>,
) -> Result<DeltaTable, DeltaOpenError> {
    let location = Url::parse(VIRTUAL_TABLE_URL).expect("static Delta table URL");
    let object_store: Arc<dyn ObjectStore> = Arc::new(store.clone());
    let mut builder = DeltaTableBuilder::from_url(location.clone())
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?
        .with_storage_backend(object_store, location);
    if let Some(version) = version {
        builder = builder.with_version(version);
    }
    builder.load().await.map_err(map_delta_error)
}

pub(crate) fn map_delta_error(error: deltalake::DeltaTableError) -> DeltaOpenError {
    map_delta_message(error.to_string())
}

fn map_delta_message(message: String) -> DeltaOpenError {
    if message.contains("catalog-managed") || message.contains("max_catalog_version") {
        DeltaOpenError::CatalogManaged
    } else if (message.contains("Feature '") && message.contains("not supported"))
        || message.contains("Unsupported table features required")
        || (message.contains("Invalid protocol action") && message.contains("features"))
    {
        DeltaOpenError::UnsupportedReaderFeature(message)
    } else {
        DeltaOpenError::Delta(message)
    }
}

pub(crate) fn validate_limits(limits: DeltaOpenLimits) -> Result<(), DeltaOpenError> {
    if limits.log_artifacts == 0
        || limits.log_bytes == 0
        || limits.raw_artifact_bytes_each == 0
        || limits.action_occurrences == 0
        || limits.active_files == 0
        || limits.tombstones == 0
        || limits.deletion_vectors == 0
        || limits.provider_inventory_entries == 0
        || limits.provider_inventory_bytes == 0
        || limits.retained_bytes == 0
        || limits.page_size == 0
        || limits.page_size > 500
    {
        return Err(DeltaOpenError::InvalidLimits(
            "all limits must be positive and page_size must be at most 500".to_owned(),
        ));
    }
    Ok(())
}

fn local_store(root: &FsPath) -> Result<LocalReadOnlyStore, DeltaOpenError> {
    let store = LocalReadOnlyStore::new(root).map_err(DeltaOpenError::TableRoot)?;
    store.require_directory("_delta_log").map_err(|error| {
        DeltaOpenError::TableRoot(format!(
            "table root has no safe _delta_log directory: {error}"
        ))
    })?;
    Ok(store)
}

async fn observe_log(
    store: &LocalReadOnlyStore,
    limits: DeltaOpenLimits,
) -> Result<LogObservation, DeltaOpenError> {
    let mut files = store
        .list_source("_delta_log")
        .map_err(DeltaOpenError::LogRead)?;
    files.sort_by(|left, right| left.location.cmp(&right.location));
    if files.len() > limits.log_artifacts {
        return Err(bound_error(
            "log artifacts",
            files.len() as u64,
            limits.log_artifacts as u64,
        ));
    }

    let mut artifacts = Vec::with_capacity(files.len());
    let mut total_bytes = 0_u64;
    let mut latest_json_version = None;
    let mut fingerprint = Sha256::new();
    for meta in files {
        let relative = meta.location.to_string();
        let (_, _, bytes) = store
            .read_source(meta.location.as_ref())
            .map_err(DeltaOpenError::LogRead)?;
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        total_bytes = total_bytes
            .checked_add(length)
            .ok_or_else(|| bound_error("log bytes", u64::MAX, limits.log_bytes))?;
        if total_bytes > limits.log_bytes {
            return Err(bound_error("log bytes", total_bytes, limits.log_bytes));
        }
        if length > limits.raw_artifact_bytes_each {
            return Err(bound_error(
                "raw artifact bytes",
                length,
                limits.raw_artifact_bytes_each,
            ));
        }
        let (kind, version) = classify_log_artifact(&relative);
        if kind == DeltaLogArtifactKind::JsonCommit {
            latest_json_version = latest_json_version.max(version);
        }
        let sha256 = hex_digest(&bytes);
        fingerprint.update(relative.as_bytes());
        fingerprint.update(length.to_le_bytes());
        fingerprint.update(sha256.as_bytes());
        artifacts.push(ObservedArtifact {
            path: relative,
            kind,
            version,
            bytes,
            sha256,
        });
    }
    Ok(LogObservation {
        fingerprint: format!("sha256:{:x}", fingerprint.finalize()),
        latest_json_version,
        artifacts,
    })
}

pub(crate) fn classify_log_artifact(path: &str) -> (DeltaLogArtifactKind, Option<u64>) {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name == "_last_checkpoint" {
        return (DeltaLogArtifactKind::LastCheckpoint, None);
    }
    let version = name.get(..20).and_then(|value| value.parse::<u64>().ok());
    let components: Vec<_> = name.split('.').collect();
    if components.len() == 4
        && components[0].len() == 20
        && components[1].len() == 20
        && components[2] == "compacted"
        && components[3] == "json"
        && components[0].bytes().all(|byte| byte.is_ascii_digit())
        && components[1].bytes().all(|byte| byte.is_ascii_digit())
    {
        (
            DeltaLogArtifactKind::LogCompaction,
            components[1].parse::<u64>().ok(),
        )
    } else if name.contains(".checkpoint") && version.is_some() {
        (DeltaLogArtifactKind::Checkpoint, version)
    } else if name.len() == 25
        && name.ends_with(".json")
        && version.is_some()
        && name[..20].bytes().all(|byte| byte.is_ascii_digit())
    {
        (DeltaLogArtifactKind::JsonCommit, version)
    } else if name.ends_with(".crc") && version.is_some() {
        (DeltaLogArtifactKind::Checksum, version)
    } else {
        (DeltaLogArtifactKind::Other, version)
    }
}

pub(crate) fn retain_log_evidence(
    observation: &LogObservation,
    bound_version: u64,
    limits: DeltaOpenLimits,
    namespace: &str,
) -> Result<
    (
        Vec<DeltaLogArtifact>,
        Vec<DeltaActionOccurrence>,
        DeltaActionCoverage,
    ),
    DeltaOpenError,
> {
    let mut artifacts = Vec::new();
    let mut actions = Vec::new();
    let mut checkpoint_count = 0_u64;
    let mut log_compaction_ranges = Vec::new();
    let mut json_versions = BTreeSet::new();
    let mut protocol_versions = BTreeSet::new();
    let mut metadata_versions = BTreeSet::new();
    let mut file_actions = BTreeMap::new();
    for (artifact_index, artifact) in observation.artifacts.iter().enumerate() {
        if artifact
            .version
            .is_some_and(|version| version > bound_version)
        {
            continue;
        }
        let (raw_encoding, retained_raw) = match artifact.kind {
            DeltaLogArtifactKind::JsonCommit
            | DeltaLogArtifactKind::LogCompaction
            | DeltaLogArtifactKind::LastCheckpoint
            | DeltaLogArtifactKind::Checksum => (
                "utf8".to_owned(),
                String::from_utf8(artifact.bytes.clone()).map_err(|error| {
                    DeltaOpenError::LogDecode(format!("{}: {error}", artifact.path))
                })?,
            ),
            DeltaLogArtifactKind::Checkpoint if artifact.path.ends_with(".json") => (
                "utf8".to_owned(),
                String::from_utf8(artifact.bytes.clone()).map_err(|error| {
                    DeltaOpenError::LogDecode(format!("{}: {error}", artifact.path))
                })?,
            ),
            _ => ("base64".to_owned(), BASE64.encode(&artifact.bytes)),
        };
        let reference = format!("delta-artifact-{namespace}-{artifact_index:x}");
        artifacts.push(DeltaLogArtifact {
            reference,
            path: artifact.path.clone(),
            kind: artifact.kind,
            version: artifact.version.map(DeltaDecimal::from_u64),
            observed_bytes: DeltaDecimal::from_u64(artifact.bytes.len() as u64),
            sha256: artifact.sha256.clone(),
            raw_encoding,
            retained_raw,
        });
        if artifact.kind == DeltaLogArtifactKind::Checkpoint {
            checkpoint_count += 1;
        }
        if artifact.kind == DeltaLogArtifactKind::LogCompaction {
            let (start, end) = log_compaction_range(&artifact.path).ok_or_else(|| {
                DeltaOpenError::LogDecode(format!(
                    "{} has an invalid log-compaction range",
                    artifact.path
                ))
            })?;
            log_compaction_ranges.push((start, end));
        }
        if artifact.kind != DeltaLogArtifactKind::JsonCommit {
            continue;
        }
        let version = artifact.version.expect("JSON commit version");
        if !json_versions.insert(version) {
            return Err(DeltaOpenError::LogDecode(format!(
                "duplicate JSON commit artifact for version {version}"
            )));
        }
        let text = std::str::from_utf8(&artifact.bytes)
            .map_err(|error| DeltaOpenError::LogDecode(format!("{}: {error}", artifact.path)))?;
        for (ordinal, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            if actions.len() >= limits.action_occurrences {
                return Err(bound_error(
                    "action occurrences",
                    (actions.len() + 1) as u64,
                    limits.action_occurrences as u64,
                ));
            }
            let raw: Value = serde_json::from_str(line).map_err(|error| {
                DeltaOpenError::LogDecode(format!("{} action {ordinal}: {error}", artifact.path))
            })?;
            let recognized_keys = [
                "protocol",
                "metaData",
                "add",
                "remove",
                "cdc",
                "txn",
                "commitInfo",
                "domainMetadata",
            ]
            .into_iter()
            .filter(|key| raw.get(key).is_some())
            .count();
            if recognized_keys > 1 {
                return Err(DeltaOpenError::LogDecode(format!(
                    "{} action {ordinal} contains multiple action keys",
                    artifact.path
                )));
            }
            let (kind, path) = classify_action(&raw);
            match kind {
                DeltaActionKind::Protocol if !protocol_versions.insert(version) => {
                    return Err(DeltaOpenError::LogDecode(format!(
                        "duplicate protocol action in version {version}"
                    )));
                }
                DeltaActionKind::Metadata if !metadata_versions.insert(version) => {
                    return Err(DeltaOpenError::LogDecode(format!(
                        "duplicate metadata action in version {version}"
                    )));
                }
                DeltaActionKind::Add | DeltaActionKind::Remove | DeltaActionKind::AddCdcFile => {
                    let Some(action_path) = path.as_deref() else {
                        return Err(DeltaOpenError::LogDecode(format!(
                            "{} action {ordinal} has no path",
                            artifact.path
                        )));
                    };
                    let normalized = normalize_inventory_path(action_path, "action occurrence")?;
                    let flag = match kind {
                        DeltaActionKind::Add => 0b001_u8,
                        DeltaActionKind::Remove => 0b010_u8,
                        DeltaActionKind::AddCdcFile => 0b100_u8,
                        _ => unreachable!(),
                    };
                    let seen = file_actions.entry((version, normalized)).or_insert(0_u8);
                    let message = if *seen & flag != 0 {
                        Some(match kind {
                            DeltaActionKind::Add => "duplicate or conflicting add action path",
                            DeltaActionKind::Remove => {
                                "duplicate or conflicting remove action path"
                            }
                            DeltaActionKind::AddCdcFile => {
                                "duplicate or conflicting CDC action path"
                            }
                            _ => unreachable!(),
                        })
                    } else if flag == 0b100 && *seen & 0b011 != 0
                        || flag & 0b011 != 0 && *seen & 0b100 != 0
                    {
                        Some("conflicting data/CDF action path")
                    } else {
                        None
                    };
                    if let Some(message) = message {
                        return Err(DeltaOpenError::LogDecode(format!(
                            "{message} in version {version}"
                        )));
                    }
                    *seen |= flag;
                }
                _ => {}
            }
            actions.push(DeltaActionOccurrence {
                reference: format!("delta-action-{namespace}-{version:x}-{ordinal:x}"),
                version: DeltaDecimal::from_u64(version),
                ordinal: DeltaDecimal::from_u64(ordinal as u64),
                kind,
                path,
                logical_file_reference: None,
                raw,
            });
        }
    }
    let substituted_compaction = log_compaction_ranges.iter().find(|(start, end)| {
        let expected = end
            .checked_sub(*start)
            .and_then(|span| span.checked_add(1))
            .unwrap_or(u64::MAX);
        let retained =
            u64::try_from(json_versions.range(*start..=*end).count()).unwrap_or(u64::MAX);
        retained != expected
    });
    let (status, reason) = if checkpoint_count > 0 {
        (
            DeltaActionCoverageStatus::CheckpointOccurrencesUnavailable,
            Some(
                "delta-rs exposes the reconciled snapshot but not public checkpoint action occurrences; checkpoint bytes are retained raw"
                    .to_owned(),
            ),
        )
    } else if let Some((start, end)) = substituted_compaction {
        (
            DeltaActionCoverageStatus::LogCompactionOccurrencesUnavailable,
            Some(format!(
                "the retained log compaction for versions {start} through {end} substitutes for removed JSON commits; its reconciled actions cannot recover exact original action occurrences"
            )),
        )
    } else {
        (DeltaActionCoverageStatus::JsonComplete, None)
    };
    Ok((
        artifacts,
        actions,
        DeltaActionCoverage {
            status,
            json_versions: DeltaDecimal::from_u64(json_versions.len() as u64),
            checkpoint_artifacts: DeltaDecimal::from_u64(checkpoint_count),
            reason,
        },
    ))
}

fn log_compaction_range(path: &str) -> Option<(u64, u64)> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let components: Vec<_> = name.split('.').collect();
    if components.len() != 4
        || components[0].len() != 20
        || components[1].len() != 20
        || components[2] != "compacted"
        || components[3] != "json"
        || !components[0].bytes().all(|byte| byte.is_ascii_digit())
        || !components[1].bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let start = components[0].parse::<u64>().ok()?;
    let end = components[1].parse::<u64>().ok()?;
    (start < end).then_some((start, end))
}

fn classify_action(raw: &Value) -> (DeltaActionKind, Option<String>) {
    let keys = [
        ("protocol", DeltaActionKind::Protocol),
        ("metaData", DeltaActionKind::Metadata),
        ("add", DeltaActionKind::Add),
        ("remove", DeltaActionKind::Remove),
        ("cdc", DeltaActionKind::AddCdcFile),
        ("txn", DeltaActionKind::Transaction),
        ("commitInfo", DeltaActionKind::CommitInfo),
        ("domainMetadata", DeltaActionKind::DomainMetadata),
    ];
    for (key, kind) in keys {
        if let Some(value) = raw.get(key) {
            return (
                kind,
                value
                    .get("path")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
            );
        }
    }
    (DeltaActionKind::Unknown, None)
}

pub(crate) async fn retain_active_files(
    table: &DeltaTable,
    limits: DeltaOpenLimits,
    namespace: &str,
    table_url: &Url,
) -> Result<Vec<DeltaLogicalFile>, DeltaOpenError> {
    let views = table
        .get_active_add_actions_by_partitions(&[])
        .try_collect::<Vec<_>>()
        .await
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?;
    if views.len() > limits.active_files {
        return Err(bound_error(
            "active files",
            views.len() as u64,
            limits.active_files as u64,
        ));
    }
    views
        .into_iter()
        .enumerate()
        .map(|(index, view)| {
            #[allow(deprecated)]
            let add = view.add_action();
            let path =
                normalize_inventory_path_for_table(&add.path, table_url, "active data file")?;
            let deletion_vector = add
                .deletion_vector
                .as_ref()
                .map(|descriptor| deletion_vector_evidence(descriptor, table_url))
                .transpose()?;
            let partition_values =
                serde_json::to_value(BTreeMap::from_iter(add.partition_values.into_iter()))
                    .map_err(|error| DeltaOpenError::LogDecode(error.to_string()))?;
            let statistics = add
                .stats
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|error| DeltaOpenError::LogDecode(error.to_string()))?;
            Ok(DeltaLogicalFile {
                file_reference: format!("delta-file-{namespace}-{index:x}"),
                path,
                declared_bytes: DeltaDecimal::from_i64(add.size),
                modification_time_ms: DeltaDecimal::from_i64(add.modification_time),
                num_records: view
                    .num_records()
                    .map(|value| DeltaDecimal::from_u64(value as u64)),
                partition_values,
                statistics,
                deletion_vector,
            })
        })
        .collect()
}

fn deletion_vector_evidence(
    descriptor: &DeletionVectorDescriptor,
    virtual_root: &Url,
) -> Result<DeltaDeletionVectorEvidence, DeltaOpenError> {
    let storage_type = descriptor.storage_type.to_string();
    let inventory_path = match storage_type.as_str() {
        "i" => None,
        "p" => Some(normalize_inventory_url(
            &Url::parse(&descriptor.path_or_inline_dv).map_err(|error| {
                DeltaOpenError::ReferencedPath {
                    scope: "deletion vector",
                    path: descriptor.path_or_inline_dv.clone(),
                    reason: error.to_string(),
                }
            })?,
            virtual_root,
            "deletion vector",
        )?),
        "u" => {
            let length = descriptor.path_or_inline_dv.len();
            if length < 20 {
                return Err(DeltaOpenError::ReferencedPath {
                    scope: "deletion vector",
                    path: descriptor.path_or_inline_dv.clone(),
                    reason: "UUID-relative DV descriptor is shorter than 20 bytes".to_owned(),
                });
            }
            let prefix_length = length - 20;
            let decoded =
                z85::decode(&descriptor.path_or_inline_dv[prefix_length..]).map_err(|error| {
                    DeltaOpenError::ReferencedPath {
                        scope: "deletion vector",
                        path: descriptor.path_or_inline_dv.clone(),
                        reason: error.to_string(),
                    }
                })?;
            let uuid = uuid::Uuid::from_slice(&decoded).map_err(|error| {
                DeltaOpenError::ReferencedPath {
                    scope: "deletion vector",
                    path: descriptor.path_or_inline_dv.clone(),
                    reason: error.to_string(),
                }
            })?;
            let prefix = &descriptor.path_or_inline_dv[..prefix_length];
            let relative = if prefix.is_empty() {
                format!("deletion_vector_{uuid}.bin")
            } else {
                format!("{prefix}/deletion_vector_{uuid}.bin")
            };
            let mut table_directory = virtual_root.clone();
            if !table_directory.path().ends_with('/') {
                table_directory.set_path(&format!("{}/", table_directory.path()));
            }
            Some(normalize_inventory_url(
                &table_directory.join(&relative).map_err(|error| {
                    DeltaOpenError::ReferencedPath {
                        scope: "deletion vector",
                        path: descriptor.path_or_inline_dv.clone(),
                        reason: error.to_string(),
                    }
                })?,
                virtual_root,
                "deletion vector",
            )?)
        }
        other => {
            return Err(DeltaOpenError::ReferencedPath {
                scope: "deletion vector",
                path: descriptor.path_or_inline_dv.clone(),
                reason: format!("unsupported deletion-vector storage type {other}"),
            });
        }
    };
    Ok(DeltaDeletionVectorEvidence {
        storage_type,
        path_or_inline_dv: descriptor.path_or_inline_dv.clone(),
        offset: descriptor
            .offset
            .map(|value| DeltaDecimal::from_i64(i64::from(value))),
        size_in_bytes: DeltaDecimal::from_i64(i64::from(descriptor.size_in_bytes)),
        cardinality: DeltaDecimal::from_i64(descriptor.cardinality),
        inventory_path,
    })
}

pub(crate) async fn retain_tombstones(
    table: &DeltaTable,
    limits: DeltaOpenLimits,
    namespace: &str,
) -> Result<Vec<DeltaTombstone>, DeltaOpenError> {
    let state = table
        .snapshot()
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?;
    let tombstones = state
        .all_tombstones(table.log_store().as_ref())
        .try_collect::<Vec<_>>()
        .await
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?;
    if tombstones.len() > limits.tombstones {
        return Err(bound_error(
            "tombstones",
            tombstones.len() as u64,
            limits.tombstones as u64,
        ));
    }
    tombstones
        .into_iter()
        .enumerate()
        .map(|(index, tombstone)| {
            Ok(DeltaTombstone {
                reference: format!("delta-tombstone-{namespace}-{index:x}"),
                path: normalize_inventory_path(&tombstone.path(), "tombstone")?,
                deletion_timestamp_ms: tombstone.deletion_timestamp().map(DeltaDecimal::from_i64),
                data_change: tombstone.data_change(),
                declared_bytes: tombstone.size().map(DeltaDecimal::from_i64),
            })
        })
        .collect()
}

fn build_provider_inventory(
    store: &LocalReadOnlyStore,
    log_artifacts: &[DeltaLogArtifact],
    _actions: &[DeltaActionOccurrence],
    active_files: &[DeltaLogicalFile],
    cdf_inventory_paths: &BTreeSet<String>,
    limits: DeltaOpenLimits,
    namespace: &str,
) -> Result<Vec<DeltaProviderInventoryEntry>, DeltaOpenError> {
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
    for path in cdf_inventory_paths {
        paths
            .entry(path.clone())
            .or_insert(DeltaInventoryRole::ChangeDataFeed);
    }
    if paths.len() > limits.provider_inventory_entries {
        return Err(bound_error(
            "provider inventory entries",
            paths.len() as u64,
            limits.provider_inventory_entries as u64,
        ));
    }
    let inventory: Vec<DeltaProviderInventoryEntry> = paths
        .into_iter()
        .enumerate()
        .map(|(index, (path, role))| {
            let (_location, metadata, bytes) = match role {
                DeltaInventoryRole::Log | DeltaInventoryRole::DeletionVector => {
                    let (location, metadata, bytes) =
                        store.read_source(&path).map_err(|reason| {
                            DeltaOpenError::ReferencedPath {
                                scope: "provider inventory",
                                path: path.clone(),
                                reason,
                            }
                        })?;
                    (location, metadata, Some(bytes))
                }
                DeltaInventoryRole::Data | DeltaInventoryRole::ChangeDataFeed => {
                    let (location, metadata) = store.inspect_source(&path).map_err(|reason| {
                        DeltaOpenError::ReferencedPath {
                            scope: "provider inventory",
                            path: path.clone(),
                            reason,
                        }
                    })?;
                    (location, metadata, None)
                }
            };
            let stamp = file_stamp(&metadata).map_err(DeltaOpenError::ProviderInventory)?;
            let revision = match bytes {
                Some(bytes) => DeltaInventoryRevision::ContentSha256 {
                    sha256: hex_digest(&bytes),
                },
                None => DeltaInventoryRevision::LocalFileStamp {
                    modified_nanos: DeltaDecimal::from_u128(stamp.modified_nanos),
                },
            };
            Ok(DeltaProviderInventoryEntry {
                reference: format!("delta-inventory-{namespace}-{index:x}"),
                path,
                role,
                observed_bytes: DeltaDecimal::from_u64(stamp.bytes),
                revision,
            })
        })
        .collect::<Result<_, _>>()?;
    let total_bytes = inventory.iter().try_fold(0_u64, |total, entry| {
        if !matches!(entry.revision, DeltaInventoryRevision::ContentSha256 { .. }) {
            return Ok(total);
        }
        let bytes = entry
            .observed_bytes
            .as_str()
            .parse::<u64>()
            .map_err(|error| DeltaOpenError::ProviderInventory(error.to_string()))?;
        total
            .checked_add(bytes)
            .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
    })?;
    if total_bytes > limits.provider_inventory_bytes {
        return Err(bound_error(
            "provider inventory bytes",
            total_bytes,
            limits.provider_inventory_bytes,
        ));
    }
    Ok(inventory)
}

fn contained_file(
    store: &LocalReadOnlyStore,
    path: &str,
    scope: &'static str,
) -> Result<PathBuf, DeltaOpenError> {
    store
        .inspect_source(path)
        .map(|(location, _)| location)
        .map_err(|reason| DeltaOpenError::ReferencedPath {
            scope,
            path: path.to_owned(),
            reason,
        })
}

pub(crate) fn normalize_inventory_path(
    path: &str,
    scope: &'static str,
) -> Result<String, DeltaOpenError> {
    normalize_inventory_path_for_table(
        path,
        &Url::parse(VIRTUAL_TABLE_URL).expect("static local Delta table URL"),
        scope,
    )
}

pub(crate) fn normalize_inventory_path_for_table(
    path: &str,
    table_root: &Url,
    scope: &'static str,
) -> Result<String, DeltaOpenError> {
    match Url::parse(path) {
        Ok(url) => normalize_inventory_url(&url, table_root, scope),
        Err(_) => object_store::path::Path::parse(path)
            .map(|path| path.to_string())
            .map_err(|error| DeltaOpenError::ReferencedPath {
                scope,
                path: path.to_owned(),
                reason: error.to_string(),
            }),
    }
}

fn normalize_inventory_url(
    url: &Url,
    table_root: &Url,
    scope: &'static str,
) -> Result<String, DeltaOpenError> {
    if url.scheme() != table_root.scheme()
        || url.host_str() != table_root.host_str()
        || url.port_or_known_default() != table_root.port_or_known_default()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(DeltaOpenError::ReferencedPath {
            scope,
            path: url.to_string(),
            reason: "reference authority differs from the caller-authorized Delta table".to_owned(),
        });
    }
    let root = object_store::path::Path::from_url_path(table_root.path()).map_err(|error| {
        DeltaOpenError::ReferencedPath {
            scope,
            path: table_root.to_string(),
            reason: error.to_string(),
        }
    })?;
    let referenced = object_store::path::Path::from_url_path(url.path()).map_err(|error| {
        DeltaOpenError::ReferencedPath {
            scope,
            path: url.to_string(),
            reason: error.to_string(),
        }
    })?;
    let suffix = referenced
        .prefix_match(&root)
        .ok_or_else(|| DeltaOpenError::ReferencedPath {
            scope,
            path: url.to_string(),
            reason: "reference path escapes the caller-authorized Delta table prefix".to_owned(),
        })?;
    let relative = object_store::path::Path::from_iter(suffix);
    if relative.is_root() {
        return Err(DeltaOpenError::ReferencedPath {
            scope,
            path: url.to_string(),
            reason: "reference resolves to the table root rather than an object".to_owned(),
        });
    }
    Ok(relative.to_string())
}

pub(crate) fn protocol_evidence(
    protocol: &Protocol,
) -> Result<DeltaProtocolEvidence, DeltaOpenError> {
    Ok(DeltaProtocolEvidence {
        min_reader_version: DeltaDecimal::from_i64(i64::from(protocol.min_reader_version())),
        min_writer_version: DeltaDecimal::from_i64(i64::from(protocol.min_writer_version())),
        reader_features: protocol
            .reader_features()
            .unwrap_or_default()
            .iter()
            .map(ToString::to_string)
            .collect(),
        writer_features: protocol
            .writer_features()
            .unwrap_or_default()
            .iter()
            .map(ToString::to_string)
            .collect(),
        raw: serde_json::to_value(protocol)
            .map_err(|error| DeltaOpenError::LogDecode(error.to_string()))?,
    })
}

pub(crate) fn metadata_evidence(
    metadata: &Metadata,
) -> Result<DeltaMetadataEvidence, DeltaOpenError> {
    let mut configuration: Vec<_> = metadata
        .configuration()
        .iter()
        .map(|(key, value)| DeltaKeyValue {
            key: key.clone(),
            value: value.clone(),
        })
        .collect();
    configuration.sort_by(|left, right| left.key.cmp(&right.key));
    Ok(DeltaMetadataEvidence {
        description: metadata.description().map(ToOwned::to_owned),
        partition_columns: metadata.partition_columns().to_vec(),
        configuration,
        schema: serde_json::to_value(
            metadata
                .parse_schema()
                .map_err(|error| DeltaOpenError::LogDecode(error.to_string()))?,
        )
        .map_err(|error| DeltaOpenError::LogDecode(error.to_string()))?,
        raw: serde_json::to_value(metadata)
            .map_err(|error| DeltaOpenError::LogDecode(error.to_string()))?,
    })
}

pub(crate) fn reject_catalog_managed(table: &DeltaTable) -> Result<(), DeltaOpenError> {
    let state = table
        .snapshot()
        .map_err(|error| DeltaOpenError::Delta(error.to_string()))?;
    if state.snapshot().table_configuration().is_catalog_managed() {
        return Err(DeltaOpenError::CatalogManaged);
    }
    Ok(())
}

pub(crate) fn reject_catalog_features(
    protocol: &DeltaProtocolEvidence,
    metadata: &DeltaMetadataEvidence,
) -> Result<(), DeltaOpenError> {
    let feature = protocol
        .reader_features
        .iter()
        .chain(protocol.writer_features.iter())
        .any(|feature| feature == "catalogManaged" || feature == "catalogOwned-preview");
    let configured = metadata
        .configuration
        .iter()
        .any(|entry| entry.key == "delta.feature.catalogManaged");
    if feature || configured {
        Err(DeltaOpenError::CatalogManaged)
    } else {
        Ok(())
    }
}

pub(crate) fn capability_evidence(
    protocol: &DeltaProtocolEvidence,
    metadata: &DeltaMetadataEvidence,
    actions: &[DeltaActionOccurrence],
) -> DeltaCapabilities {
    let has_feature = |name: &str| {
        protocol.reader_features.iter().any(|value| value == name)
            || protocol.writer_features.iter().any(|value| value == name)
    };
    let configuration: BTreeMap<_, _> = metadata
        .configuration
        .iter()
        .map(|entry| (entry.key.as_str(), entry.value.as_str()))
        .collect();
    let deletion_vectors = has_feature("deletionVectors")
        || configuration.get("delta.enableDeletionVectors") == Some(&"true");
    let column_mapping = configuration
        .get("delta.columnMapping.mode")
        .is_some_and(|mode| *mode != "none");
    let cdf = configuration.get("delta.enableChangeDataFeed") == Some(&"true")
        || actions.iter().any(|action| {
            action.kind == DeltaActionKind::AddCdcFile
                || action
                    .raw
                    .pointer("/metaData/configuration/delta.enableChangeDataFeed")
                    .and_then(Value::as_str)
                    == Some("true")
        });
    DeltaCapabilities {
        query: DeltaCapabilityStatus::Available,
        deletion_vectors: if deletion_vectors {
            DeltaCapabilityStatus::Available
        } else {
            DeltaCapabilityStatus::NotPresent
        },
        column_mapping: if column_mapping {
            DeltaCapabilityStatus::Available
        } else {
            DeltaCapabilityStatus::NotPresent
        },
        change_data_feed: if cdf {
            // A table property is only presence evidence. The local Open path
            // replaces this terminal after it has closed every native CDF
            // input path and exact JSON version; remote Open has no CDF leaf.
            DeltaCapabilityStatus::Unsupported
        } else {
            DeltaCapabilityStatus::NotPresent
        },
        catalog_managed: DeltaCapabilityStatus::Unsupported,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn measure_retained(
    bound: &DeltaBoundVersion,
    protocol: &DeltaProtocolEvidence,
    metadata: &DeltaMetadataEvidence,
    capabilities: &DeltaCapabilities,
    coverage: &DeltaActionCoverage,
    artifacts: &[DeltaLogArtifact],
    actions: &[DeltaActionOccurrence],
    files: &[DeltaLogicalFile],
    tombstones: &[DeltaTombstone],
    inventory: &[DeltaProviderInventoryEntry],
) -> Result<u64, DeltaOpenError> {
    let values = [
        serde_json::to_vec(bound),
        serde_json::to_vec(protocol),
        serde_json::to_vec(metadata),
        serde_json::to_vec(capabilities),
        serde_json::to_vec(coverage),
        serde_json::to_vec(artifacts),
        serde_json::to_vec(actions),
        serde_json::to_vec(files),
        serde_json::to_vec(tombstones),
        serde_json::to_vec(inventory),
    ];
    let serialized = values.into_iter().try_fold(0_u64, |total, value| {
        let value = value.map_err(|_| DeltaOpenError::RetainedMeasurementOverflow)?;
        total
            .checked_add(u64::try_from(value.len()).unwrap_or(u64::MAX))
            .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
    })?;
    artifacts.iter().try_fold(serialized, |total, artifact| {
        total
            .checked_add(u64::try_from(artifact.retained_raw.len()).unwrap_or(u64::MAX))
            .ok_or(DeltaOpenError::RetainedMeasurementOverflow)
    })
}

pub(crate) fn make_namespace(version: u64, fingerprint: &str) -> String {
    let sequence = NEXT_NAMESPACE.fetch_add(1, Ordering::Relaxed);
    let digest = hex_digest(format!("{version}:{fingerprint}:{sequence}").as_bytes());
    digest[..20].to_owned()
}

pub(crate) fn hex_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn bound_error(scope: &'static str, observed: u64, limit: u64) -> DeltaOpenError {
    DeltaOpenError::BoundExceeded {
        scope,
        observed: DeltaDecimal::from_u64(observed),
        limit: DeltaDecimal::from_u64(limit),
    }
}
