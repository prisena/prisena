//! Exact-instant, format-native Apache Hudi inspection module.
//!
//! This standalone phase is deliberately independent from Prisena's kernel and
//! frontend. It owns Hudi selection, containment, retained evidence, opaque
//! references, resource audit, and guarded provider qualification behind one
//! small interface.

mod contained_store;
mod log_summary;
mod model;
pub mod quick_look;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use datafusion::catalog::TableProvider;
use hudi_core::table::builder::TableBuilder;
use hudi_core::table::{ReadOptions, Table};
use hudi_datafusion::HudiDataSource;
use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt};
use sha2::{Digest, Sha256};
use url::Url;

use contained_store::{ContainedReadOnlyStore, ObjectInventory, RevisionedObject, check_bound};
use log_summary::{ParsedLogBlock, parse_log_blocks};
pub use model::*;

const HUDI_PROVIDER_REVISION: &str = "apache-hudi-rs-pr698-c3e4009-df54-audited-vendor";

#[derive(Clone, Debug)]
struct QueryTerminal {
    code: String,
    reason: String,
}

#[derive(Clone, Debug)]
struct ObservedSelection {
    bound: HudiBoundInstant,
    fingerprints: HudiFingerprints,
}

struct StableObservation {
    selected: ObservedSelection,
    inventory: ObjectInventory,
    store: Arc<ContainedReadOnlyStore>,
    table: Table,
}

#[derive(Clone, Debug)]
struct EvidenceObject {
    path: String,
    bytes: Vec<u8>,
}

pub struct HudiWorkbench {
    base_uri: String,
    source: Arc<ContainedReadOnlyStore>,
    policy: HudiOpenPolicy,
    sequence: AtomicU64,
    selections: Mutex<HashMap<String, ObservedSelection>>,
}

impl HudiWorkbench {
    pub fn new(
        base_uri: impl Into<String>,
        object_store: Arc<dyn ObjectStore>,
        policy: HudiOpenPolicy,
    ) -> Result<Self, HudiFailure> {
        policy.validate()?;
        let base_uri = base_uri.into();
        let parsed = Url::parse(&base_uri).map_err(|error| HudiFailure::InvalidConfiguration {
            message: format!("invalid Hudi base URI: {error}"),
        })?;
        if !matches!(parsed.scheme(), "file" | "memory") {
            return Err(HudiFailure::UnsupportedScheme {
                scheme: parsed.scheme().to_string(),
            });
        }
        let root = Path::from_url_path(parsed.path()).map_err(|error| {
            HudiFailure::InvalidConfiguration {
                message: format!("invalid Hudi contained root: {error}"),
            }
        })?;
        let source = Arc::new(ContainedReadOnlyStore::new(object_store, root.clone())?);
        Ok(Self {
            base_uri,
            source,
            policy,
            sequence: AtomicU64::new(0),
            selections: Mutex::new(HashMap::new()),
        })
    }

    /// Select current state only through upstream Timeline semantics and return
    /// a process-local opaque token. No file-name maximum is used.
    pub async fn select_current(&self) -> Result<OpaqueHudiSelection, HudiFailure> {
        let observed = self.observe_stable_source().await?.selected;
        let sequence = self.sequence.fetch_add(1, Ordering::AcqRel);
        let token = sha256_parts(&[
            self.base_uri.as_bytes(),
            observed.bound.requested_time.as_bytes(),
            observed.fingerprints.closure_sha256.as_bytes(),
            &sequence.to_be_bytes(),
        ]);
        self.selections
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(token.clone(), observed);
        Ok(OpaqueHudiSelection(token))
    }

    /// Perform the authoritative second Open binding. The token is consumed;
    /// drift in the upstream-selected instant or any retained fingerprint is a
    /// terminal result.
    pub async fn open_selected(&self, token: &str) -> Result<Arc<HudiArena>, HudiFailure> {
        let selected = self
            .selections
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(token)
            .ok_or(HudiFailure::UnknownSelection)?;
        let current = self.observe_stable_source().await?;
        compare_selection(&selected, &current.selected)?;
        let arena = HudiArena::capture(
            token,
            self.base_uri.clone(),
            current.table,
            current.store,
            current.inventory,
            current.selected.bound,
            current.selected.fingerprints.clone(),
            self.policy.clone(),
        )
        .await?;
        // Evidence reads and provider construction must not outlive their exact
        // object-revision inventory.
        let after = self.source.inventory(&self.policy).await?;
        let after_fingerprints = fingerprints(&after)?;
        compare_fingerprints(&current.selected.fingerprints, &after_fingerprints)?;
        Ok(Arc::new(arena))
    }

    async fn observe_stable_source(&self) -> Result<StableObservation, HudiFailure> {
        let before = self.source.inventory(&self.policy).await?;
        let before_fingerprints = fingerprints(&before)?;
        preflight_inventory(&before)?;
        let guarded = self.source.guarded(&before);
        let properties = load_properties(guarded.clone(), &before, &self.policy).await?;
        preflight_properties(&properties)?;
        let table = build_table(&self.base_uri, guarded.clone()).await?;
        let bound = bound_instant(&table)?;
        let after = self.source.inventory(&self.policy).await?;
        let after_fingerprints = fingerprints(&after)?;
        compare_fingerprints(&before_fingerprints, &after_fingerprints)?;
        Ok(StableObservation {
            selected: ObservedSelection {
                bound,
                fingerprints: after_fingerprints,
            },
            inventory: before,
            store: guarded,
            table,
        })
    }
}

pub struct HudiArena {
    pub arena_id: String,
    pub base_uri: String,
    pub bound_instant: HudiBoundInstant,
    pub fingerprints: HudiFingerprints,
    pub table_contract: HudiTableContract,
    pub timeline_occurrences: Vec<TimelineOccurrence>,
    pub instant_metadata: Vec<InstantMetadataEvidence>,
    pub partitions: Vec<PartitionEvidence>,
    pub file_groups: Vec<FileGroupEvidence>,
    pub file_slices: Vec<FileSliceEvidence>,
    pub artifacts: Vec<HudiArtifactEvidence>,
    pub log_blocks: Vec<HudiLogBlockSummary>,
    pub operations: HudiOperationEvidence,
    pub capabilities: Vec<HudiCapability>,
    pub raw_values: Vec<RawRetainedValue>,
    pub active_base_files: Vec<ActiveBaseFileSubject>,
    pub provider_inventory: ProviderInventory,
    pub resource_account: HudiResourceAccount,
    pub metadata_source_read_bytes: u64,
    provider: Option<Arc<HudiDataSource>>,
    query_terminal: Option<QueryTerminal>,
    store: Arc<ContainedReadOnlyStore>,
    allowed_provider_paths: BTreeSet<String>,
    refs: BTreeMap<String, HudiNodeAddress>,
    max_page_size: u64,
}

impl HudiArena {
    #[allow(clippy::too_many_arguments)]
    async fn capture(
        selection_token: &str,
        base_uri: String,
        table: Table,
        store: Arc<ContainedReadOnlyStore>,
        inventory: ObjectInventory,
        bound_instant: HudiBoundInstant,
        fingerprints: HudiFingerprints,
        policy: HudiOpenPolicy,
    ) -> Result<Self, HudiFailure> {
        let arena_id = sha256_parts(&[
            selection_token.as_bytes(),
            fingerprints.closure_sha256.as_bytes(),
            bound_instant.requested_time.as_bytes(),
        ]);
        let object_map = inventory.by_path();
        let evidence_objects = load_timeline_evidence(store.clone(), &inventory, &policy).await?;
        let table_options = table.hudi_options();
        let table_contract = table_contract(&table)?;
        let mut refs = BTreeMap::new();
        let mut raw_values = Vec::new();
        let properties_object = evidence_objects
            .iter()
            .find(|object| object.path.ends_with("/.hoodie/hoodie.properties"))
            .ok_or_else(|| HudiFailure::Decode {
                message: "hoodie.properties is absent from the frozen closure".to_string(),
            })?;
        let _ = retain_raw_value(
            &arena_id,
            "hoodie.properties".to_string(),
            &properties_object.bytes,
            &policy,
            &mut refs,
            &mut raw_values,
        )?;

        let (timeline_occurrences, instant_metadata) = capture_timeline(
            &arena_id,
            &evidence_objects,
            &policy,
            &mut refs,
            &mut raw_values,
        )?;
        check_bound(
            "timelineOccurrences",
            u64::try_from(timeline_occurrences.len()).unwrap_or(u64::MAX),
            policy.max_timeline_occurrences,
        )?;

        let read_options = ReadOptions::new().with_as_of_timestamp(&bound_instant.requested_time);
        let slices = table
            .get_file_slices(&read_options)
            .await
            .map_err(HudiFailure::upstream)?;
        check_bound(
            "fileSlices",
            u64::try_from(slices.len()).unwrap_or(u64::MAX),
            policy.max_file_slices,
        )?;
        let structure = capture_structure(
            &arena_id,
            &object_map,
            &slices,
            store.clone(),
            &policy,
            &mut refs,
            &mut raw_values,
        )
        .await?;
        let evidence_object_bytes = evidence_objects.iter().try_fold(0_u64, |total, object| {
            total.checked_add(u64::try_from(object.bytes.len()).unwrap_or(u64::MAX))
        });
        let retained_evidence_bytes = evidence_object_bytes
            .and_then(|total| total.checked_add(structure.log_evidence_bytes_read))
            .ok_or_else(|| HudiFailure::BoundExceeded {
                axis: "evidenceBytes".to_string(),
                attempted: u64::MAX.to_string(),
                limit: policy.max_evidence_bytes.to_string(),
            })?;
        check_bound(
            "evidenceBytes",
            retained_evidence_bytes,
            policy.max_evidence_bytes,
        )?;

        let operations = operation_evidence(
            &timeline_occurrences,
            &instant_metadata,
            &structure.log_blocks,
        );
        let (capabilities, query_terminal) = qualify_capabilities(
            &table_contract,
            &inventory,
            &structure.file_slices,
            &structure.artifacts,
            &structure.log_blocks,
            &table_options,
        );

        let inventory_entries: Vec<ProviderInventoryEntry> = inventory
            .objects
            .iter()
            .map(|object| ProviderInventoryEntry {
                relative_path: relative_to_root(&object.path(), &store.root_string())
                    .unwrap_or_else(|| object.path()),
                bytes: object.meta.size.to_string(),
                revision: object.revision.clone(),
            })
            .collect();
        let allowed_provider_paths: BTreeSet<String> = inventory
            .objects
            .iter()
            .map(RevisionedObject::path)
            .collect();
        let provider_inventory = ProviderInventory {
            closure_sha256: fingerprints.closure_sha256.clone(),
            entries: inventory_entries,
        };

        let provider = if query_terminal.is_none() {
            Some(Arc::new(
                HudiDataSource::from_table(
                    table.clone(),
                    [
                        ("hoodie.read.input.partitions", "2"),
                        ("hoodie.read.file.group.reader.version", "2"),
                    ],
                )
                .await
                .map_err(HudiFailure::upstream)?,
            ))
        } else {
            None
        };
        store.clear_ledger();

        let mut arena = Self {
            arena_id,
            base_uri,
            bound_instant,
            fingerprints,
            table_contract,
            timeline_occurrences,
            instant_metadata,
            partitions: structure.partitions,
            file_groups: structure.file_groups,
            file_slices: structure.file_slices,
            artifacts: structure.artifacts,
            log_blocks: structure.log_blocks,
            operations,
            capabilities,
            raw_values,
            active_base_files: structure.active_base_files,
            provider_inventory,
            resource_account: HudiResourceAccount {
                numeric: HudiNumericResourceVector {
                    retained_bytes: 0,
                    retained_string_bytes: 0,
                    collection_allocation_bytes: 0,
                    raw_value_bytes: 0,
                    witnessed_subjects: 0,
                    provider_paths: 0,
                    opaque_handles: 0,
                    timeline_occurrences: 0,
                    file_slices: 0,
                    log_blocks: 0,
                    active_base_files: 0,
                },
                agrees: false,
                values: BTreeMap::new(),
                vector_sha256: String::new(),
            },
            metadata_source_read_bytes: retained_evidence_bytes,
            provider,
            query_terminal,
            store,
            allowed_provider_paths,
            refs,
            max_page_size: policy.max_page_size,
        };
        let numeric = arena.remeasure_resource_account()?;
        arena.resource_account = resource_account(numeric.clone(), true);
        if arena.remeasure_resource_account()? != numeric {
            return Err(HudiFailure::ResourceAuditMismatch);
        }
        Ok(arena)
    }

    pub fn resolve_ref(&self, reference: &str) -> Result<HudiNodeAddress, HudiFailure> {
        self.refs
            .get(reference)
            .cloned()
            .ok_or(HudiFailure::ForgedReference)
    }

    pub fn timeline_page(
        &self,
        offset: u64,
        limit: u64,
    ) -> Result<HudiPage<TimelineOccurrence>, HudiFailure> {
        page(
            &self.timeline_occurrences,
            offset,
            limit,
            self.max_page_size,
        )
    }

    pub fn file_slice_page(
        &self,
        offset: u64,
        limit: u64,
    ) -> Result<HudiPage<FileSliceEvidence>, HudiFailure> {
        page(&self.file_slices, offset, limit, self.max_page_size)
    }

    pub fn log_block_page(
        &self,
        offset: u64,
        limit: u64,
    ) -> Result<HudiPage<HudiLogBlockSummary>, HudiFailure> {
        page(&self.log_blocks, offset, limit, self.max_page_size)
    }

    pub fn raw_value_page(
        &self,
        offset: u64,
        limit: u64,
    ) -> Result<HudiPage<RawRetainedValue>, HudiFailure> {
        page(&self.raw_values, offset, limit, self.max_page_size)
    }

    pub fn root(&self) -> HudiArenaRoot {
        let sections = [
            (
                HudiPageKind::TimelineOccurrences,
                self.timeline_occurrences.len(),
            ),
            (HudiPageKind::InstantMetadata, self.instant_metadata.len()),
            (HudiPageKind::Partitions, self.partitions.len()),
            (HudiPageKind::FileGroups, self.file_groups.len()),
            (HudiPageKind::FileSlices, self.file_slices.len()),
            (HudiPageKind::Artifacts, self.artifacts.len()),
            (HudiPageKind::LogBlocks, self.log_blocks.len()),
            (HudiPageKind::ActiveBaseFiles, self.active_base_files.len()),
            (HudiPageKind::RawValues, self.raw_values.len()),
        ]
        .into_iter()
        .map(|(kind, count)| HudiSectionSummary {
            kind,
            count: count.to_string(),
        })
        .collect();
        HudiArenaRoot {
            arena_id: self.arena_id.clone(),
            bound_instant: self.bound_instant.clone(),
            fingerprints: self.fingerprints.clone(),
            table_contract: self.table_contract.clone(),
            operations: self.operations.clone(),
            capabilities: self.capabilities.clone(),
            provider_inventory: self.provider_inventory.clone(),
            resource_account: self.resource_account.clone(),
            metadata_source_read_bytes: self.metadata_source_read_bytes.to_string(),
            sections,
            query: self.query_availability(),
        }
    }

    pub fn query_availability(&self) -> HudiQueryAvailability {
        match &self.query_terminal {
            Some(terminal) => HudiQueryAvailability::Disabled {
                code: terminal.code.clone(),
                reason: terminal.reason.clone(),
            },
            None => HudiQueryAvailability::Available {
                provider_revision: HUDI_PROVIDER_REVISION.to_owned(),
                workspace_datafusion: "54.1.0".to_owned(),
                table_type: self.table_contract.table_type.clone(),
                reader_version: "2".to_owned(),
                exact_instant: true,
                mor_execution: self.table_contract.table_type == "MERGE_ON_READ",
            },
        }
    }

    pub fn account_page(&self, request: HudiPageRequest) -> Result<HudiAccountPage, HudiFailure> {
        if request.parent_ref.is_some() {
            return Err(HudiFailure::InvalidPage {
                message: "Hudi root collections do not accept parentRef".to_owned(),
            });
        }
        match request.kind {
            HudiPageKind::TimelineOccurrences => account_page(
                request,
                &self.timeline_occurrences,
                self.max_page_size,
                HudiPageItem::TimelineOccurrence,
            ),
            HudiPageKind::InstantMetadata => account_page(
                request,
                &self.instant_metadata,
                self.max_page_size,
                HudiPageItem::InstantMetadata,
            ),
            HudiPageKind::Partitions => account_page(
                request,
                &self.partitions,
                self.max_page_size,
                HudiPageItem::Partition,
            ),
            HudiPageKind::FileGroups => account_page(
                request,
                &self.file_groups,
                self.max_page_size,
                HudiPageItem::FileGroup,
            ),
            HudiPageKind::FileSlices => account_page(
                request,
                &self.file_slices,
                self.max_page_size,
                HudiPageItem::FileSlice,
            ),
            HudiPageKind::Artifacts => account_page(
                request,
                &self.artifacts,
                self.max_page_size,
                HudiPageItem::Artifact,
            ),
            HudiPageKind::LogBlocks => account_page(
                request,
                &self.log_blocks,
                self.max_page_size,
                HudiPageItem::LogBlock,
            ),
            HudiPageKind::ActiveBaseFiles => account_page(
                request,
                &self.active_base_files,
                self.max_page_size,
                HudiPageItem::ActiveBaseFile,
            ),
            HudiPageKind::RawValues => account_page(
                request,
                &self.raw_values,
                self.max_page_size,
                HudiPageItem::RawValue,
            ),
        }
    }

    pub fn retained_raw(
        &self,
        request: HudiRetainedRawRequest,
    ) -> Result<HudiRetainedRawWindow, HudiFailure> {
        const MAX_RAW_WINDOW_BYTES: usize = 64 * 1024;
        if request.length == 0 || request.length > MAX_RAW_WINDOW_BYTES {
            return Err(HudiFailure::InvalidPage {
                message: format!(
                    "Hudi retained raw length must be between 1 and {MAX_RAW_WINDOW_BYTES}"
                ),
            });
        }
        let value = self
            .raw_values
            .iter()
            .find(|value| value.value_ref == request.value_ref)
            .ok_or(HudiFailure::ForgedReference)?;
        let bytes = value.utf8_prefix.as_bytes();
        let start = request.offset.min(bytes.len());
        let end = start.saturating_add(request.length).min(bytes.len());
        Ok(HudiRetainedRawWindow {
            value_ref: value.value_ref.clone(),
            label: value.label.clone(),
            offset: start.to_string(),
            returned_bytes: end.saturating_sub(start).to_string(),
            retained_bytes: value.retained_bytes.clone(),
            source_bytes: value.source_bytes.clone(),
            next_offset: (end < bytes.len()).then(|| end.to_string()),
            truncated: value.truncated,
            utf8: String::from_utf8_lossy(&bytes[start..end]).into_owned(),
            sha256: value.sha256.clone(),
        })
    }

    pub fn active_base_file(
        &self,
        file_reference: &str,
    ) -> Result<ActiveBaseFileSubject, HudiFailure> {
        let address = self.resolve_ref(file_reference)?;
        let HudiNodeAddress::ActiveBaseFile { index } = address else {
            return Err(HudiFailure::ForgedReference);
        };
        let index = index
            .parse::<usize>()
            .map_err(|_| HudiFailure::ForgedReference)?;
        self.active_base_files
            .get(index)
            .filter(|subject| subject.file_ref == file_reference)
            .cloned()
            .ok_or(HudiFailure::ForgedReference)
    }

    pub async fn validate_provider_inventory_revisions(&self) -> Result<(), HudiFailure> {
        self.store.validate_expected_inventory().await?;
        self.provider_inventory_audit().map(|_| ())
    }

    pub fn table_provider(&self) -> Result<Arc<dyn TableProvider>, HudiFailure> {
        let provider = self
            .provider
            .clone()
            .ok_or_else(|| HudiFailure::QueryUnavailable {
                reason: self
                    .query_terminal
                    .as_ref()
                    .map(|terminal| terminal.reason.clone())
                    .unwrap_or_else(|| "provider was not qualified".to_string()),
            })?;
        Ok(provider)
    }

    pub async fn table_provider_with_object_store(
        &self,
        object_store: Arc<dyn ObjectStore>,
    ) -> Result<Arc<dyn TableProvider>, HudiFailure> {
        if let Some(terminal) = &self.query_terminal {
            return Err(HudiFailure::QueryUnavailable {
                reason: terminal.reason.clone(),
            });
        }
        let store = Arc::new(ContainedReadOnlyStore::new(
            object_store,
            self.store.root_path(),
        )?);
        let table = build_table(&self.base_uri, store).await?;
        let current = bound_instant(&table)?;
        if current != self.bound_instant {
            return Err(HudiFailure::SourceDrift {
                dimension: "boundInstant".to_owned(),
                selected: self.bound_instant.requested_time.clone(),
                current: current.requested_time,
            });
        }
        Ok(Arc::new(
            HudiDataSource::from_table(
                table,
                [
                    ("hoodie.read.input.partitions", "2"),
                    ("hoodie.read.file.group.reader.version", "2"),
                ],
            )
            .await
            .map_err(HudiFailure::upstream)?,
        ))
    }

    pub fn provider_inventory_audit(&self) -> Result<ProviderInventoryAudit, HudiFailure> {
        let audit = self.store.inventory_audit(&self.allowed_provider_paths);
        if audit.complete {
            Ok(audit)
        } else {
            Err(HudiFailure::ProviderInventoryViolation)
        }
    }

    pub fn remeasure_resource_account(&self) -> Result<HudiNumericResourceVector, HudiFailure> {
        measure_arena(self)
    }

    pub fn audit_resource_account(&self) -> Result<HudiResourceAccount, HudiFailure> {
        let numeric = self.remeasure_resource_account()?;
        Ok(resource_account(
            numeric.clone(),
            numeric == self.resource_account.numeric,
        ))
    }
}

fn account_page<T: Clone>(
    request: HudiPageRequest,
    values: &[T],
    max_page_size: u64,
    wrap: impl Fn(T) -> HudiPageItem,
) -> Result<HudiAccountPage, HudiFailure> {
    let offset = u64::try_from(request.offset).map_err(|_| HudiFailure::InvalidPage {
        message: "Hudi page offset does not fit u64".to_owned(),
    })?;
    let limit = u64::try_from(request.limit).map_err(|_| HudiFailure::InvalidPage {
        message: "Hudi page limit does not fit u64".to_owned(),
    })?;
    let page = page(values, offset, limit, max_page_size)?;
    Ok(HudiAccountPage {
        kind: request.kind,
        parent_ref: request.parent_ref,
        offset: page.offset,
        next_offset: page.next_offset,
        total: page.total,
        items: page.items.into_iter().map(wrap).collect(),
    })
}

fn measure_arena(arena: &HudiArena) -> Result<HudiNumericResourceVector, HudiFailure> {
    let mut strings = NativeBytes::default();
    strings.add_many([
        &arena.arena_id,
        &arena.base_uri,
        &arena.bound_instant.requested_time,
        &arena.bound_instant.action,
        &arena.bound_instant.table_version,
        &arena.bound_instant.timeline_layout_version,
        &arena.fingerprints.properties_sha256,
        &arena.fingerprints.timeline_sha256,
        &arena.fingerprints.log_sha256,
        &arena.fingerprints.closure_sha256,
        &arena.table_contract.table_name,
        &arena.table_contract.table_type,
        &arena.table_contract.table_version,
        &arena.table_contract.timeline_layout_version,
        &arena.table_contract.base_file_format,
        &arena.provider_inventory.closure_sha256,
    ])?;
    for value in [
        arena.bound_instant.completion_time.as_ref(),
        arena.table_contract.database_name.as_ref(),
        arena.table_contract.precombine_field.as_ref(),
        arena.table_contract.record_merge_mode.as_ref(),
        arena.table_contract.key_generator.as_ref(),
        arena.table_contract.create_schema_sha256.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        strings.add(value)?;
    }
    if let Some(terminal) = &arena.query_terminal {
        strings.add_many([&terminal.code, &terminal.reason])?;
    }
    for value in arena
        .table_contract
        .record_keys
        .iter()
        .chain(&arena.table_contract.partition_fields)
    {
        strings.add(value)?;
    }
    for item in &arena.timeline_occurrences {
        strings.add_many([
            &item.node_ref,
            &item.relative_path,
            &item.requested_time,
            &item.action,
            &item.bytes,
            &item.sha256,
        ])?;
        if let Some(value) = &item.completion_time {
            strings.add(value)?;
        }
    }
    for item in &arena.instant_metadata {
        strings.add_many([&item.occurrence_ref, &item.partition_write_stat_groups])?;
        for value in [
            item.operation_type.as_ref(),
            item.total_records_written.as_ref(),
            item.total_records_deleted.as_ref(),
            item.raw_value_ref.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            strings.add(value)?;
        }
    }
    for item in &arena.partitions {
        strings.add_many([&item.node_ref, &item.path, &item.file_group_count])?;
    }
    for item in &arena.file_groups {
        strings.add_many([
            &item.node_ref,
            &item.partition_path,
            &item.file_id,
            &item.active_slice_ref,
        ])?;
    }
    for item in &arena.file_slices {
        strings.add_many([
            &item.node_ref,
            &item.partition_path,
            &item.file_id,
            &item.creation_instant,
        ])?;
        if let Some(value) = &item.base_artifact_ref {
            strings.add(value)?;
        }
        for value in &item.log_artifact_refs {
            strings.add(value)?;
        }
    }
    for item in &arena.artifacts {
        strings.add_many([
            &item.node_ref,
            &item.relative_path,
            &item.file_id,
            &item.extension,
            &item.bytes,
            &item.revision,
        ])?;
    }
    for item in &arena.log_blocks {
        strings.add_many([
            &item.node_ref,
            &item.log_artifact_ref,
            &item.ordinal,
            &item.file_format_version,
            &item.block_type,
            &item.content_bytes,
            &item.header_entries,
            &item.footer_entries,
        ])?;
        for value in [
            item.instant_time.as_ref(),
            item.target_instant_time.as_ref(),
            item.block_identifier.as_ref(),
            item.is_partial.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            strings.add(value)?;
        }
        for value in &item.compacted_block_times {
            strings.add(value)?;
        }
    }
    strings.add_many([
        &arena.operations.commits,
        &arena.operations.delta_commits,
        &arena.operations.replace_commits,
        &arena.operations.rollbacks,
        &arena.operations.cleans,
        &arena.operations.compactions,
        &arena.operations.log_compactions,
        &arena.operations.clusterings,
        &arena.operations.rollback_command_blocks,
        &arena.operations.compacted_source_references,
    ])?;
    for item in &arena.capabilities {
        strings.add_many([&item.family, &item.reason])?;
    }
    let mut raw_value_bytes = 0_u64;
    for item in &arena.raw_values {
        strings.add_many([
            &item.value_ref,
            &item.label,
            &item.utf8_prefix,
            &item.retained_bytes,
            &item.source_bytes,
            &item.sha256,
        ])?;
        raw_value_bytes = checked_add(
            raw_value_bytes,
            u64::try_from(item.utf8_prefix.len()).unwrap_or(u64::MAX),
            "rawValueBytes",
        )?;
    }
    for item in &arena.active_base_files {
        strings.add_many([
            &item.file_ref,
            &item.artifact_ref,
            &item.relative_path,
            &item.bytes,
            &item.format,
        ])?;
    }
    for item in &arena.provider_inventory.entries {
        strings.add_many([&item.relative_path, &item.bytes, &item.revision])?;
    }
    for (reference, address) in &arena.refs {
        strings.add(reference)?;
        let index = match address {
            HudiNodeAddress::TimelineOccurrence { index }
            | HudiNodeAddress::Partition { index }
            | HudiNodeAddress::FileGroup { index }
            | HudiNodeAddress::FileSlice { index }
            | HudiNodeAddress::Artifact { index }
            | HudiNodeAddress::LogBlock { index }
            | HudiNodeAddress::RawValue { index }
            | HudiNodeAddress::ActiveBaseFile { index } => index,
        };
        strings.add(index)?;
    }

    let collection_allocation_bytes = checked_sum(
        [
            vector_allocation_bytes(&arena.timeline_occurrences),
            vector_allocation_bytes(&arena.instant_metadata),
            vector_allocation_bytes(&arena.partitions),
            vector_allocation_bytes(&arena.file_groups),
            vector_allocation_bytes(&arena.file_slices),
            vector_allocation_bytes(&arena.artifacts),
            vector_allocation_bytes(&arena.log_blocks),
            vector_allocation_bytes(&arena.capabilities),
            vector_allocation_bytes(&arena.raw_values),
            vector_allocation_bytes(&arena.active_base_files),
            vector_allocation_bytes(&arena.provider_inventory.entries),
            vector_allocation_bytes(&arena.table_contract.record_keys),
            vector_allocation_bytes(&arena.table_contract.partition_fields),
        ],
        "collectionAllocationBytes",
    )?;
    let retained_bytes = checked_sum(
        [
            u64::try_from(std::mem::size_of::<HudiArena>()).unwrap_or(u64::MAX),
            strings.0,
            collection_allocation_bytes,
        ],
        "retainedBytes",
    )?;
    let witnessed_subjects = checked_sum(
        [
            arena.timeline_occurrences.len(),
            arena.instant_metadata.len(),
            arena.partitions.len(),
            arena.file_groups.len(),
            arena.file_slices.len(),
            arena.artifacts.len(),
            arena.log_blocks.len(),
            arena.raw_values.len(),
            arena.active_base_files.len(),
        ]
        .map(|value| u64::try_from(value).unwrap_or(u64::MAX)),
        "witnessedSubjects",
    )?;
    Ok(HudiNumericResourceVector {
        retained_bytes,
        retained_string_bytes: strings.0,
        collection_allocation_bytes,
        raw_value_bytes,
        witnessed_subjects,
        provider_paths: u64::try_from(arena.provider_inventory.entries.len()).unwrap_or(u64::MAX),
        opaque_handles: u64::try_from(arena.refs.len()).unwrap_or(u64::MAX),
        timeline_occurrences: u64::try_from(arena.timeline_occurrences.len()).unwrap_or(u64::MAX),
        file_slices: u64::try_from(arena.file_slices.len()).unwrap_or(u64::MAX),
        log_blocks: u64::try_from(arena.log_blocks.len()).unwrap_or(u64::MAX),
        active_base_files: u64::try_from(arena.active_base_files.len()).unwrap_or(u64::MAX),
    })
}

#[derive(Default)]
struct NativeBytes(u64);

impl NativeBytes {
    fn add(&mut self, value: &String) -> Result<(), HudiFailure> {
        self.0 = checked_add(
            self.0,
            u64::try_from(value.capacity()).unwrap_or(u64::MAX),
            "retainedStringBytes",
        )?;
        Ok(())
    }

    fn add_many<'a>(
        &mut self,
        values: impl IntoIterator<Item = &'a String>,
    ) -> Result<(), HudiFailure> {
        for value in values {
            self.add(value)?;
        }
        Ok(())
    }
}

fn vector_allocation_bytes<T>(values: &Vec<T>) -> u64 {
    u64::try_from(values.capacity())
        .unwrap_or(u64::MAX)
        .saturating_mul(u64::try_from(std::mem::size_of::<T>()).unwrap_or(u64::MAX))
}

fn checked_add(left: u64, right: u64, axis: &str) -> Result<u64, HudiFailure> {
    left.checked_add(right)
        .ok_or_else(|| HudiFailure::BoundExceeded {
            axis: axis.to_string(),
            attempted: u64::MAX.to_string(),
            limit: u64::MAX.to_string(),
        })
}

fn checked_sum(values: impl IntoIterator<Item = u64>, axis: &str) -> Result<u64, HudiFailure> {
    values
        .into_iter()
        .try_fold(0_u64, |total, value| checked_add(total, value, axis))
}

fn resource_account(numeric: HudiNumericResourceVector, agrees: bool) -> HudiResourceAccount {
    let axes = [
        ("retainedBytes", numeric.retained_bytes),
        ("retainedStringBytes", numeric.retained_string_bytes),
        (
            "collectionAllocationBytes",
            numeric.collection_allocation_bytes,
        ),
        ("rawValueBytes", numeric.raw_value_bytes),
        ("witnessedSubjects", numeric.witnessed_subjects),
        ("providerPaths", numeric.provider_paths),
        ("opaqueHandles", numeric.opaque_handles),
        ("timelineOccurrences", numeric.timeline_occurrences),
        ("fileSlices", numeric.file_slices),
        ("logBlocks", numeric.log_blocks),
        ("activeBaseFiles", numeric.active_base_files),
    ];
    let values = axes
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.to_string()))
        .collect();
    let mut hasher = Sha256::new();
    for (name, value) in axes {
        hasher.update(name.as_bytes());
        hasher.update(value.to_be_bytes());
    }
    HudiResourceAccount {
        numeric,
        agrees,
        values,
        vector_sha256: hex_digest(hasher.finalize().as_slice()),
    }
}

struct CapturedStructure {
    partitions: Vec<PartitionEvidence>,
    file_groups: Vec<FileGroupEvidence>,
    file_slices: Vec<FileSliceEvidence>,
    artifacts: Vec<HudiArtifactEvidence>,
    log_blocks: Vec<HudiLogBlockSummary>,
    active_base_files: Vec<ActiveBaseFileSubject>,
    log_evidence_bytes_read: u64,
}

async fn build_table(
    base_uri: &str,
    store: Arc<ContainedReadOnlyStore>,
) -> Result<Table, HudiFailure> {
    let object_store: Arc<dyn ObjectStore> = store;
    TableBuilder::from_base_uri(base_uri)
        .with_object_store(object_store)
        .with_hudi_option("hoodie.read.file.group.reader.version", "2")
        .build()
        .await
        .map_err(HudiFailure::upstream)
}

fn bound_instant(table: &Table) -> Result<HudiBoundInstant, HudiFailure> {
    let requested = table
        .get_timeline()
        .get_latest_commit_timestamp()
        .map_err(HudiFailure::upstream)?;
    let instant = table
        .get_timeline()
        .completed_commits
        .iter()
        .find(|instant| instant.timestamp == requested)
        .ok_or_else(|| HudiFailure::Decode {
            message: "upstream latest Hudi instant was absent from completed commits".to_string(),
        })?;
    let options = table.hudi_options();
    Ok(HudiBoundInstant {
        requested_time: instant.timestamp.clone(),
        completion_time: instant.completion_timestamp.clone(),
        action: instant.action.as_ref().to_string(),
        table_version: required_option(&options, "hoodie.table.version")?,
        timeline_layout_version: required_option(&options, "hoodie.timeline.layout.version")?,
    })
}

fn table_contract(table: &Table) -> Result<HudiTableContract, HudiFailure> {
    let options = table.hudi_options();
    let table_version = required_option(&options, "hoodie.table.version")?;
    if !matches!(table_version.as_str(), "6" | "8" | "9") {
        return Err(HudiFailure::Unsupported {
            code: "hudiTableVersion".to_string(),
            message: format!("table version {table_version} is not admitted"),
        });
    }
    let layout = required_option(&options, "hoodie.timeline.layout.version")?;
    let expected_layout = if table_version == "6" { "1" } else { "2" };
    if layout != expected_layout {
        return Err(HudiFailure::Unsupported {
            code: "hudiTimelineLayout".to_string(),
            message: format!("table version {table_version} requires layout {expected_layout}"),
        });
    }
    let base_file_format = options
        .get("hoodie.table.base.file.format")
        .cloned()
        .unwrap_or_else(|| "parquet".to_string())
        .to_ascii_lowercase();
    if base_file_format != "parquet" {
        return Err(HudiFailure::Unsupported {
            code: "hudiBaseFileFormat".to_string(),
            message: format!("base file format {base_file_format} is not admitted"),
        });
    }
    let schema_sha = options
        .get("hoodie.table.create.schema")
        .map(|value| sha256(value.as_bytes()));
    Ok(HudiTableContract {
        table_name: required_option(&options, "hoodie.table.name")?,
        database_name: options.get("hoodie.database.name").cloned(),
        table_type: required_option(&options, "hoodie.table.type")?,
        table_version,
        timeline_layout_version: layout,
        base_file_format,
        record_keys: split_option(&options, "hoodie.table.recordkey.fields"),
        partition_fields: split_option(&options, "hoodie.table.partition.fields"),
        precombine_field: options
            .get("hoodie.table.precombine.field")
            .filter(|value| !value.is_empty())
            .cloned(),
        record_merge_mode: options.get("hoodie.record.merge.mode").cloned(),
        key_generator: options.get("hoodie.table.keygenerator.class").cloned(),
        create_schema_sha256: schema_sha,
    })
}

fn capture_timeline(
    arena_id: &str,
    objects: &[EvidenceObject],
    policy: &HudiOpenPolicy,
    refs: &mut BTreeMap<String, HudiNodeAddress>,
    raw_values: &mut Vec<RawRetainedValue>,
) -> Result<(Vec<TimelineOccurrence>, Vec<InstantMetadataEvidence>), HudiFailure> {
    let mut occurrences = Vec::new();
    let mut metadata = Vec::new();
    for object in objects {
        let Some(parsed) = parse_timeline_occurrence(&object.path) else {
            continue;
        };
        let index = occurrences.len();
        let node_ref = mint_ref(arena_id, "timeline", index, &object.path);
        refs.insert(
            node_ref.clone(),
            HudiNodeAddress::TimelineOccurrence {
                index: index.to_string(),
            },
        );
        let occurrence = TimelineOccurrence {
            node_ref: node_ref.clone(),
            relative_path: object.path.clone(),
            requested_time: parsed.requested_time,
            completion_time: parsed.completion_time,
            action: parsed.action,
            state: parsed.state,
            source: parsed.source,
            bytes: object.bytes.len().to_string(),
            sha256: sha256(&object.bytes),
        };
        if occurrence.state == TimelineOccurrenceState::Completed && !object.bytes.is_empty() {
            let raw_ref = retain_raw_value(
                arena_id,
                format!("instant: {}", object.path),
                &object.bytes,
                policy,
                refs,
                raw_values,
            )?;
            let json = serde_json::from_slice::<serde_json::Value>(&object.bytes).ok();
            metadata.push(InstantMetadataEvidence {
                occurrence_ref: node_ref,
                operation_type: json
                    .as_ref()
                    .and_then(|value| value.get("operationType"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                total_records_written: json
                    .as_ref()
                    .and_then(|value| value.get("totalRecordsWritten"))
                    .and_then(json_decimal),
                total_records_deleted: json
                    .as_ref()
                    .and_then(|value| value.get("totalRecordsDeleted"))
                    .and_then(json_decimal),
                partition_write_stat_groups: json
                    .as_ref()
                    .and_then(|value| value.get("partitionToWriteStats"))
                    .and_then(serde_json::Value::as_object)
                    .map(|value| value.len())
                    .unwrap_or(0)
                    .to_string(),
                raw_value_ref: Some(raw_ref),
            });
        }
        occurrences.push(occurrence);
    }
    Ok((occurrences, metadata))
}

async fn capture_structure(
    arena_id: &str,
    object_map: &BTreeMap<String, RevisionedObject>,
    slices: &[hudi_core::file_group::file_slice::FileSlice],
    store: Arc<ContainedReadOnlyStore>,
    policy: &HudiOpenPolicy,
    refs: &mut BTreeMap<String, HudiNodeAddress>,
    raw_values: &mut Vec<RawRetainedValue>,
) -> Result<CapturedStructure, HudiFailure> {
    let mut partitions_by_path: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut partitions = Vec::new();
    let mut file_groups = Vec::new();
    let mut file_slices = Vec::new();
    let mut artifacts = Vec::new();
    let mut log_blocks = Vec::new();
    let mut active_base_files = Vec::new();
    let mut log_count = 0_u64;
    let mut log_evidence_bytes_read = 0_u64;

    for slice in slices {
        let slice_index = file_slices.len();
        let slice_ref = mint_ref(
            arena_id,
            "slice",
            slice_index,
            &format!("{}:{}", slice.partition_path, slice.file_id()),
        );
        refs.insert(
            slice_ref.clone(),
            HudiNodeAddress::FileSlice {
                index: slice_index.to_string(),
            },
        );
        let group_index = file_groups.len();
        let group_ref = mint_ref(arena_id, "group", group_index, slice.file_id());
        refs.insert(
            group_ref.clone(),
            HudiNodeAddress::FileGroup {
                index: group_index.to_string(),
            },
        );
        file_groups.push(FileGroupEvidence {
            node_ref: group_ref,
            partition_path: slice.partition_path.clone(),
            file_id: slice.file_id().to_string(),
            active_slice_ref: slice_ref.clone(),
        });
        partitions_by_path
            .entry(slice.partition_path.clone())
            .or_default()
            .push(group_index);

        let mut base_artifact_ref = None;
        if let Some(base_file) = &slice.base_file {
            let relative = slice
                .base_file_relative_path()
                .map_err(HudiFailure::upstream)?
                .ok_or_else(|| HudiFailure::Decode {
                    message: "base file disappeared from Hudi File Slice".to_string(),
                })?;
            let object = find_object(object_map, &relative)?;
            let artifact_index = artifacts.len();
            let artifact_ref = mint_ref(arena_id, "artifact", artifact_index, &relative);
            refs.insert(
                artifact_ref.clone(),
                HudiNodeAddress::Artifact {
                    index: artifact_index.to_string(),
                },
            );
            artifacts.push(HudiArtifactEvidence {
                node_ref: artifact_ref.clone(),
                kind: HudiArtifactKind::BaseFile,
                relative_path: relative.clone(),
                file_id: base_file.file_id.clone(),
                extension: base_file.extension.clone(),
                bytes: object.meta.size.to_string(),
                revision: object.revision.clone(),
            });
            let member_index = active_base_files.len();
            let file_ref = mint_ref(arena_id, "baseFile", member_index, &relative);
            refs.insert(
                file_ref.clone(),
                HudiNodeAddress::ActiveBaseFile {
                    index: member_index.to_string(),
                },
            );
            active_base_files.push(ActiveBaseFileSubject {
                file_ref,
                artifact_ref: artifact_ref.clone(),
                relative_path: relative,
                bytes: object.meta.size.to_string(),
                format: base_file.extension.to_ascii_lowercase(),
            });
            base_artifact_ref = Some(artifact_ref);
        }

        let mut log_artifact_refs = Vec::new();
        for log_file in &slice.log_files {
            log_count = log_count.saturating_add(1);
            check_bound("logFiles", log_count, policy.max_log_files)?;
            // The filename version is a rollover ordinal, not the on-wire log
            // format version. Hudi legitimately emits .log.2, .log.3, ...;
            // the native block parser below independently admits only proved
            // on-wire format version 1.
            if log_file.extension != "log" {
                return Err(HudiFailure::Unsupported {
                    code: "hudiLogFileVersion".to_string(),
                    message: format!(
                        "only Hudi .log files are admitted, found .{} version {}",
                        log_file.extension, log_file.version
                    ),
                });
            }
            let relative = slice
                .log_file_relative_path(log_file)
                .map_err(HudiFailure::upstream)?;
            let object = find_object(object_map, &relative)?;
            let artifact_index = artifacts.len();
            let artifact_ref = mint_ref(arena_id, "artifact", artifact_index, &relative);
            refs.insert(
                artifact_ref.clone(),
                HudiNodeAddress::Artifact {
                    index: artifact_index.to_string(),
                },
            );
            artifacts.push(HudiArtifactEvidence {
                node_ref: artifact_ref.clone(),
                kind: HudiArtifactKind::LogFile,
                relative_path: relative.clone(),
                file_id: log_file.file_id.clone(),
                extension: log_file.extension.clone(),
                bytes: object.meta.size.to_string(),
                revision: object.revision.clone(),
            });
            let object_store: Arc<dyn ObjectStore> = store.clone();
            let parsed_file = parse_log_blocks(
                object_store,
                &object.meta.location,
                object.meta.size,
                policy,
            )
            .await?;
            log_evidence_bytes_read = log_evidence_bytes_read
                .checked_add(parsed_file.evidence_bytes_read)
                .ok_or_else(|| HudiFailure::BoundExceeded {
                    axis: "evidenceBytes".to_string(),
                    attempted: u64::MAX.to_string(),
                    limit: policy.max_evidence_bytes.to_string(),
                })?;
            check_bound(
                "evidenceBytes",
                log_evidence_bytes_read,
                policy.max_evidence_bytes,
            )?;
            for parsed in parsed_file.blocks {
                check_bound(
                    "logBlocks",
                    u64::try_from(log_blocks.len() + 1).unwrap_or(u64::MAX),
                    policy.max_log_blocks,
                )?;
                let block = capture_log_block(
                    arena_id,
                    &artifact_ref,
                    &relative,
                    parsed,
                    refs,
                    raw_values,
                    policy,
                )?;
                log_blocks.push(block);
            }
            log_artifact_refs.push(artifact_ref);
        }

        file_slices.push(FileSliceEvidence {
            node_ref: slice_ref,
            partition_path: slice.partition_path.clone(),
            file_id: slice.file_id().to_string(),
            creation_instant: slice.creation_instant_time().to_string(),
            base_artifact_ref,
            log_artifact_refs,
        });
    }

    for (path, group_indices) in partitions_by_path {
        let index = partitions.len();
        let node_ref = mint_ref(arena_id, "partition", index, &path);
        refs.insert(
            node_ref.clone(),
            HudiNodeAddress::Partition {
                index: index.to_string(),
            },
        );
        partitions.push(PartitionEvidence {
            node_ref,
            path,
            file_group_count: group_indices.len().to_string(),
        });
    }

    Ok(CapturedStructure {
        partitions,
        file_groups,
        file_slices,
        artifacts,
        log_blocks,
        active_base_files,
        log_evidence_bytes_read,
    })
}

fn capture_log_block(
    arena_id: &str,
    artifact_ref: &str,
    relative_path: &str,
    parsed: ParsedLogBlock,
    refs: &mut BTreeMap<String, HudiNodeAddress>,
    raw_values: &mut Vec<RawRetainedValue>,
    policy: &HudiOpenPolicy,
) -> Result<HudiLogBlockSummary, HudiFailure> {
    let index = refs
        .values()
        .filter(|value| matches!(value, HudiNodeAddress::LogBlock { .. }))
        .count();
    let node_ref = mint_ref(
        arena_id,
        "logBlock",
        index,
        &format!("{relative_path}:{}", parsed.ordinal),
    );
    refs.insert(
        node_ref.clone(),
        HudiNodeAddress::LogBlock {
            index: index.to_string(),
        },
    );
    let header_json = serde_json::to_vec(&parsed.header).map_err(|error| HudiFailure::Decode {
        message: format!("could not retain Hudi log header: {error}"),
    })?;
    let _ = retain_raw_value(
        arena_id,
        format!("log header: {relative_path}:{}", parsed.ordinal),
        &header_json,
        policy,
        refs,
        raw_values,
    )?;
    Ok(HudiLogBlockSummary {
        node_ref,
        log_artifact_ref: artifact_ref.to_string(),
        ordinal: parsed.ordinal.to_string(),
        file_format_version: parsed.file_format_version.to_string(),
        block_type: parsed.block_type,
        instant_time: parsed.instant_time,
        target_instant_time: parsed.target_instant_time,
        compacted_block_times: parsed.compacted_block_times,
        block_identifier: parsed.block_identifier,
        is_partial: parsed.is_partial,
        content_bytes: parsed.content_bytes.to_string(),
        header_entries: parsed.header.len().to_string(),
        footer_entries: parsed.footer.len().to_string(),
    })
}

fn retain_raw_value(
    arena_id: &str,
    label: String,
    source: &[u8],
    policy: &HudiOpenPolicy,
    refs: &mut BTreeMap<String, HudiNodeAddress>,
    raw_values: &mut Vec<RawRetainedValue>,
) -> Result<String, HudiFailure> {
    let already_retained = raw_values.iter().fold(0_u64, |total, value| {
        total.saturating_add(value.retained_bytes.parse::<u64>().unwrap_or(u64::MAX))
    });
    let remaining = policy.max_raw_value_bytes.saturating_sub(already_retained);
    let retain = usize::try_from(remaining)
        .unwrap_or(usize::MAX)
        .min(source.len());
    let prefix = &source[..retain];
    let index = raw_values.len();
    let value_ref = mint_ref(arena_id, "raw", index, &label);
    refs.insert(
        value_ref.clone(),
        HudiNodeAddress::RawValue {
            index: index.to_string(),
        },
    );
    raw_values.push(RawRetainedValue {
        value_ref: value_ref.clone(),
        label,
        utf8_prefix: String::from_utf8_lossy(prefix).to_string(),
        retained_bytes: retain.to_string(),
        source_bytes: source.len().to_string(),
        truncated: retain < source.len(),
        sha256: sha256(source),
    });
    Ok(value_ref)
}

fn operation_evidence(
    occurrences: &[TimelineOccurrence],
    instant_metadata: &[InstantMetadataEvidence],
    blocks: &[HudiLogBlockSummary],
) -> HudiOperationEvidence {
    let count = |action: &str| {
        occurrences
            .iter()
            .filter(|occurrence| occurrence.action == action)
            .count()
            .to_string()
    };
    HudiOperationEvidence {
        commits: count("commit"),
        delta_commits: count("deltacommit"),
        replace_commits: count("replacecommit"),
        rollbacks: count("rollback"),
        cleans: count("clean"),
        compactions: occurrences
            .iter()
            .filter(|occurrence| occurrence.action == "compaction")
            .count()
            .saturating_add(
                instant_metadata
                    .iter()
                    .filter(|metadata| {
                        metadata
                            .operation_type
                            .as_deref()
                            .is_some_and(|value| value.eq_ignore_ascii_case("compaction"))
                    })
                    .count(),
            )
            .to_string(),
        log_compactions: count("logcompaction"),
        clusterings: occurrences
            .iter()
            .filter(|occurrence| occurrence.action == "clustering")
            .count()
            .saturating_add(
                instant_metadata
                    .iter()
                    .filter(|metadata| {
                        metadata
                            .operation_type
                            .as_deref()
                            .is_some_and(|value| value.eq_ignore_ascii_case("cluster"))
                    })
                    .count(),
            )
            .to_string(),
        rollback_command_blocks: blocks
            .iter()
            .filter(|block| block.block_type == "command" && block.target_instant_time.is_some())
            .count()
            .to_string(),
        compacted_source_references: blocks
            .iter()
            .map(|block| block.compacted_block_times.len())
            .sum::<usize>()
            .to_string(),
    }
}

const RECORD_MERGE_MODE: &str = "hoodie.record.merge.mode";
const RECORD_MERGE_STRATEGY_ID_KEYS: [&str; 2] = [
    "hoodie.record.merge.strategy.id",
    "hoodie.compaction.record.merger.strategy",
];
const PAYLOAD_CLASS_KEYS: [&str; 3] = [
    "hoodie.compaction.payload.class",
    "hoodie.datasource.write.payload.class",
    "hoodie.table.legacy.payload.class",
];
const EVENT_TIME_STRATEGY_ID: &str = "eeb8d96f-b1e4-49fd-bbf8-28ac514178e5";
const COMMIT_TIME_STRATEGY_ID: &str = "ce9acb64-bde0-424c-9b91-f6ebba25356d";
const EVENT_TIME_PAYLOADS: [&str; 2] = [
    "org.apache.hudi.common.model.DefaultHoodieRecordPayload",
    "org.apache.hudi.common.model.EventTimeAvroPayload",
];
const COMMIT_TIME_PAYLOAD: &str = "org.apache.hudi.common.model.OverwriteWithLatestAvroPayload";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InferredMergeMode {
    BuiltIn,
    Custom,
}

fn payload_merge_mode(value: &str) -> Option<InferredMergeMode> {
    if value.is_empty() {
        None
    } else if EVENT_TIME_PAYLOADS.contains(&value) || value == COMMIT_TIME_PAYLOAD {
        Some(InferredMergeMode::BuiltIn)
    } else {
        Some(InferredMergeMode::Custom)
    }
}

fn strategy_merge_mode(value: &str) -> Option<InferredMergeMode> {
    if value.is_empty() {
        None
    } else if matches!(value, EVENT_TIME_STRATEGY_ID | COMMIT_TIME_STRATEGY_ID) {
        Some(InferredMergeMode::BuiltIn)
    } else {
        Some(InferredMergeMode::Custom)
    }
}

fn unsupported_record_merge_source(
    options: &HashMap<String, String>,
    table_version: &str,
) -> Option<&'static str> {
    if let Some(mode) = options.get(RECORD_MERGE_MODE) {
        return (!matches!(
            mode.to_ascii_uppercase().as_str(),
            "COMMIT_TIME_ORDERING" | "EVENT_TIME_ORDERING"
        ))
        .then_some(RECORD_MERGE_MODE);
    }

    // Keep the same key order and version-dependent precedence as the audited
    // vendored reader-v2 resolver. The first present spelling is authoritative;
    // an empty value contributes no inferred mode.
    let payload = PAYLOAD_CLASS_KEYS
        .iter()
        .find_map(|key| options.get(*key).map(|value| (*key, value.as_str())))
        .and_then(|(key, value)| payload_merge_mode(value).map(|mode| (key, mode)));
    let strategy = RECORD_MERGE_STRATEGY_ID_KEYS
        .iter()
        .find_map(|key| options.get(*key).map(|value| (*key, value.as_str())))
        .and_then(|(key, value)| strategy_merge_mode(value).map(|mode| (key, mode)));
    let selected = if table_version.parse::<u8>().unwrap_or_default() >= 8 {
        strategy.or(payload)
    } else {
        payload.or(strategy)
    };
    selected.and_then(|(source, mode)| (mode == InferredMergeMode::Custom).then_some(source))
}

fn qualify_capabilities(
    table: &HudiTableContract,
    inventory: &ObjectInventory,
    slices: &[FileSliceEvidence],
    artifacts: &[HudiArtifactEvidence],
    blocks: &[HudiLogBlockSummary],
    table_options: &HashMap<String, String>,
) -> (Vec<HudiCapability>, Option<QueryTerminal>) {
    let mut capabilities = Vec::new();
    let mut terminal = None;
    let mut capability = |family: &str, disposition, reason: String| {
        capabilities.push(HudiCapability {
            family: family.to_string(),
            disposition,
            reason,
        });
    };

    capability(
        "structure",
        CapabilityDisposition::Supported,
        "exact bound Instant, Timeline, File Groups, File Slices and log headers retained"
            .to_string(),
    );
    capability(
        "writes",
        CapabilityDisposition::Unsupported,
        "caller-owned ObjectStore denies every mutation".to_string(),
    );
    capability(
        "remote",
        CapabilityDisposition::Unsupported,
        "standalone phase admits only file:// and memory:// sources".to_string(),
    );

    if inventory
        .objects
        .iter()
        .any(|object| object.path().contains("/.hoodie/metadata/"))
    {
        terminal = Some(QueryTerminal {
            code: "hudiMetadataTableUnsupported".to_owned(),
            reason: "packaged metadata-table payload recursion is not admitted".to_owned(),
        });
        capability(
            "metadataTableQuery",
            CapabilityDisposition::Unsupported,
            terminal
                .as_ref()
                .map(|terminal| terminal.reason.clone())
                .unwrap_or_default(),
        );
    } else {
        capability(
            "metadataTableQuery",
            CapabilityDisposition::Conditional,
            "metadata declarations may fall back to contained storage listing; packaged MDT payloads are terminal"
                .to_string(),
        );
    }

    let unsupported_block = blocks.iter().find(|block| {
        matches!(
            block.block_type.as_str(),
            "corrupted" | "hfileData" | "cdcData"
        ) || block.is_partial.as_deref() == Some("true")
    });
    if let Some(block) = unsupported_block {
        terminal = Some(QueryTerminal {
            code: "hudiLogBlockUnsupported".to_owned(),
            reason: format!("unproved Hudi log block contract {}", block.block_type),
        });
    }
    if artifacts.iter().any(|artifact| {
        artifact.kind == HudiArtifactKind::BaseFile
            && !artifact.extension.eq_ignore_ascii_case("parquet")
    }) {
        terminal = Some(QueryTerminal {
            code: "hudiBaseFormatUnsupported".to_owned(),
            reason: "only Parquet Hudi base files are admitted".to_owned(),
        });
    }
    let merge_required = table.table_type == "MERGE_ON_READ"
        && slices
            .iter()
            .any(|slice| !slice.log_artifact_refs.is_empty());
    if merge_required
        && let Some(source) = unsupported_record_merge_source(table_options, &table.table_version)
    {
        terminal = Some(QueryTerminal {
            code: "hudiRecordMergeModeUnsupported".to_owned(),
            reason: format!(
                "Hudi record merge semantics inferred from {source} are not admitted when a MOR log merge is required"
            ),
        });
    }
    if table.table_type == "MERGE_ON_READ" && table.table_version == "8" {
        terminal = Some(QueryTerminal {
            code: "hudiV8MorQueryUnsupported".to_owned(),
            reason: "V8 MOR query semantics are not admitted".to_owned(),
        });
    }
    if !matches!(table.table_version.as_str(), "6" | "8" | "9") {
        terminal = Some(QueryTerminal {
            code: "hudiTableVersionUnsupported".to_owned(),
            reason: format!("table version {} is not admitted", table.table_version),
        });
    }
    if table.table_type == "MERGE_ON_READ" && slices.is_empty() {
        terminal = Some(QueryTerminal {
            code: "hudiMorFileSliceUnavailable".to_owned(),
            reason: "MOR table has no active File Slice".to_owned(),
        });
    }

    capability(
        "query",
        if terminal.is_none() {
            CapabilityDisposition::Supported
        } else {
            CapabilityDisposition::Unsupported
        },
        terminal
            .as_ref()
            .map(|terminal| terminal.reason.clone())
            .unwrap_or_else(|| {
                "exact revision-guarded upstream DataFusion provider qualified".to_string()
            }),
    );
    capability(
        "schemaEvolution",
        CapabilityDisposition::Conditional,
        "ordinary retained schema is represented; partial-update log blocks remain terminal"
            .to_string(),
    );
    capability(
        "deleteOrdering",
        CapabilityDisposition::Conditional,
        "proved Avro delete and rollback fixtures admitted; unproved ordering families remain outside the matrix"
            .to_string(),
    );
    (capabilities, terminal)
}

#[derive(Debug)]
struct ParsedTimelineOccurrence {
    requested_time: String,
    completion_time: Option<String>,
    action: String,
    state: TimelineOccurrenceState,
    source: TimelineOccurrenceSource,
}

fn parse_timeline_occurrence(path: &str) -> Option<ParsedTimelineOccurrence> {
    if !path.contains("/.hoodie/") || path.ends_with("hoodie.properties") {
        return None;
    }
    let file_name = path.rsplit('/').next()?;
    let mut parts: Vec<&str> = file_name.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    let state = match parts.last().copied() {
        Some("requested") => {
            parts.pop();
            TimelineOccurrenceState::Requested
        }
        Some("inflight") => {
            parts.pop();
            TimelineOccurrenceState::Inflight
        }
        _ => TimelineOccurrenceState::Completed,
    };
    let action = match parts.as_slice() {
        // Hudi's legacy commit inflight name omits the action suffix.
        [_requested] if state == TimelineOccurrenceState::Inflight => "commit",
        [_requested, action] => action,
        _ => return None,
    };
    if !matches!(
        action,
        "commit"
            | "deltacommit"
            | "replacecommit"
            | "rollback"
            | "clean"
            | "compaction"
            | "logcompaction"
            | "clustering"
            | "restore"
            | "savepoint"
    ) {
        return None;
    }
    let (requested_time, completion_time) = parts[0]
        .split_once('_')
        .map(|(requested, completion)| (requested.to_string(), Some(completion.to_string())))
        .unwrap_or_else(|| (parts[0].to_string(), None));
    Some(ParsedTimelineOccurrence {
        requested_time,
        completion_time,
        action: action.to_string(),
        state,
        source: if path.contains("/history/") {
            TimelineOccurrenceSource::History
        } else {
            TimelineOccurrenceSource::Active
        },
    })
}

fn preflight_inventory(inventory: &ObjectInventory) -> Result<(), HudiFailure> {
    if let Some(object) = inventory.objects.iter().find(|object| {
        object.path().contains("/.hoodie/timeline/history/")
            || object.path().contains("/.hoodie/.archive/")
    }) {
        return Err(HudiFailure::Unsupported {
            code: "hudiLsmTimelineHistory".to_string(),
            message: format!(
                "packaged archived/LSM Timeline object {} is not admitted because the audited upstream reader does not decode V2 LSM history",
                object.path()
            ),
        });
    }
    Ok(())
}

fn fingerprints(inventory: &ObjectInventory) -> Result<HudiFingerprints, HudiFailure> {
    let properties: Vec<&RevisionedObject> = inventory
        .objects
        .iter()
        .filter(|object| object.path().ends_with("/.hoodie/hoodie.properties"))
        .collect();
    if properties.len() != 1 {
        return Err(HudiFailure::Decode {
            message: format!(
                "expected exactly one hoodie.properties, found {}",
                properties.len()
            ),
        });
    }
    Ok(HudiFingerprints {
        properties_sha256: hash_revisions(properties),
        timeline_sha256: hash_revisions(
            inventory
                .objects
                .iter()
                .filter(|object| parse_timeline_occurrence(&object.path()).is_some()),
        ),
        log_sha256: hash_revisions(inventory.objects.iter().filter(|object| {
            object
                .path()
                .rsplit('/')
                .next()
                .is_some_and(|name| name.contains(".log."))
        })),
        closure_sha256: hash_revisions(inventory.objects.iter()),
    })
}

async fn load_properties(
    store: Arc<ContainedReadOnlyStore>,
    inventory: &ObjectInventory,
    policy: &HudiOpenPolicy,
) -> Result<EvidenceObject, HudiFailure> {
    let property_objects = inventory
        .objects
        .iter()
        .filter(|object| object.path().ends_with("/.hoodie/hoodie.properties"))
        .collect::<Vec<_>>();
    if property_objects.len() != 1 {
        return Err(HudiFailure::Decode {
            message: format!(
                "expected exactly one hoodie.properties, found {}",
                property_objects.len()
            ),
        });
    }
    load_evidence_object(store, property_objects[0], policy).await
}

async fn load_timeline_evidence(
    store: Arc<ContainedReadOnlyStore>,
    inventory: &ObjectInventory,
    policy: &HudiOpenPolicy,
) -> Result<Vec<EvidenceObject>, HudiFailure> {
    let selected = inventory
        .objects
        .iter()
        .filter(|object| {
            object.path().ends_with("/.hoodie/hoodie.properties")
                || parse_timeline_occurrence(&object.path()).is_some()
        })
        .collect::<Vec<_>>();
    check_bound(
        "timelineOccurrences",
        u64::try_from(selected.len().saturating_sub(1)).unwrap_or(u64::MAX),
        policy.max_timeline_occurrences,
    )?;
    let mut total = 0_u64;
    let mut evidence = Vec::with_capacity(selected.len());
    for object in selected {
        total = total
            .checked_add(object.meta.size)
            .ok_or_else(|| HudiFailure::BoundExceeded {
                axis: "evidenceBytes".to_string(),
                attempted: u64::MAX.to_string(),
                limit: policy.max_evidence_bytes.to_string(),
            })?;
        check_bound("evidenceBytes", total, policy.max_evidence_bytes)?;
        evidence.push(load_evidence_object(store.clone(), object, policy).await?);
    }
    Ok(evidence)
}

async fn load_evidence_object(
    store: Arc<ContainedReadOnlyStore>,
    object: &RevisionedObject,
    policy: &HudiOpenPolicy,
) -> Result<EvidenceObject, HudiFailure> {
    check_bound(
        "singleEvidenceObjectBytes",
        object.meta.size,
        policy.max_single_evidence_object_bytes,
    )?;
    let bytes = store
        .get(&object.meta.location)
        .await
        .map_err(HudiFailure::upstream)?
        .bytes()
        .await
        .map_err(HudiFailure::upstream)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) != object.meta.size {
        return Err(HudiFailure::SourceDrift {
            dimension: "objectSize".to_string(),
            selected: object.meta.size.to_string(),
            current: bytes.len().to_string(),
        });
    }
    Ok(EvidenceObject {
        path: object.path(),
        bytes: bytes.to_vec(),
    })
}

fn preflight_properties(properties: &EvidenceObject) -> Result<(), HudiFailure> {
    let text =
        String::from_utf8(properties.bytes.clone()).map_err(|error| HudiFailure::Decode {
            message: format!("hoodie.properties is not UTF-8: {error}"),
        })?;
    let values: HashMap<String, String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
        .collect();
    let version = values
        .get("hoodie.table.version")
        .or_else(|| values.get("hoodie.table.initial.version"))
        .cloned()
        .ok_or_else(|| HudiFailure::Decode {
            message: "hoodie.table.version is missing".to_string(),
        })?;
    if !matches!(version.as_str(), "6" | "8" | "9") {
        return Err(HudiFailure::Unsupported {
            code: "hudiTableVersion".to_string(),
            message: format!("table version {version} is not admitted"),
        });
    }
    let layout = values
        .get("hoodie.timeline.layout.version")
        .cloned()
        .unwrap_or_else(|| if version == "6" { "1" } else { "2" }.to_string());
    let expected = if version == "6" { "1" } else { "2" };
    if layout != expected {
        return Err(HudiFailure::Unsupported {
            code: "hudiTimelineLayout".to_string(),
            message: format!("table version {version} requires timeline layout {expected}"),
        });
    }
    let format = values
        .get("hoodie.table.base.file.format")
        .map(String::as_str)
        .unwrap_or("parquet")
        .to_ascii_lowercase();
    if format != "parquet" {
        return Err(HudiFailure::Unsupported {
            code: "hudiBaseFileFormat".to_string(),
            message: format!("base file format {format} is not admitted"),
        });
    }
    Ok(())
}

fn hash_revisions<'a>(objects: impl IntoIterator<Item = &'a RevisionedObject>) -> String {
    let mut hasher = Sha256::new();
    for object in objects {
        hasher.update(object.path().as_bytes());
        hasher.update([0]);
        hasher.update(object.meta.size.to_be_bytes());
        hasher.update(object.revision.as_bytes());
    }
    hex_digest(hasher.finalize().as_slice())
}

fn compare_selection(
    selected: &ObservedSelection,
    current: &ObservedSelection,
) -> Result<(), HudiFailure> {
    if selected.bound != current.bound {
        return Err(HudiFailure::SourceDrift {
            dimension: "boundInstant".to_string(),
            selected: selected.bound.requested_time.clone(),
            current: current.bound.requested_time.clone(),
        });
    }
    compare_fingerprints(&selected.fingerprints, &current.fingerprints)
}

fn compare_fingerprints(
    selected: &HudiFingerprints,
    current: &HudiFingerprints,
) -> Result<(), HudiFailure> {
    for (dimension, selected, current) in [
        (
            "propertiesFingerprint",
            &selected.properties_sha256,
            &current.properties_sha256,
        ),
        (
            "timelineFingerprint",
            &selected.timeline_sha256,
            &current.timeline_sha256,
        ),
        ("logFingerprint", &selected.log_sha256, &current.log_sha256),
        (
            "closureFingerprint",
            &selected.closure_sha256,
            &current.closure_sha256,
        ),
    ] {
        if selected != current {
            return Err(HudiFailure::SourceDrift {
                dimension: dimension.to_string(),
                selected: selected.clone(),
                current: current.clone(),
            });
        }
    }
    Ok(())
}

fn find_object<'a>(
    object_map: &'a BTreeMap<String, RevisionedObject>,
    relative: &str,
) -> Result<&'a RevisionedObject, HudiFailure> {
    object_map
        .iter()
        .find(|(path, _)| path.ends_with(&format!("/{relative}")))
        .map(|(_, object)| object)
        .ok_or_else(|| HudiFailure::ContainmentViolation {
            path: relative.to_string(),
        })
}

fn required_option(options: &HashMap<String, String>, key: &str) -> Result<String, HudiFailure> {
    options
        .get(key)
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or_else(|| HudiFailure::Decode {
            message: format!("required Hudi option {key} is missing"),
        })
}

fn split_option(options: &HashMap<String, String>, key: &str) -> Vec<String> {
    options
        .get(key)
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn json_decimal(value: &serde_json::Value) -> Option<String> {
    if let Some(value) = value.as_u64() {
        Some(value.to_string())
    } else if let Some(value) = value.as_i64() {
        Some(value.to_string())
    } else {
        value.as_str().map(str::to_string)
    }
}

fn mint_ref(arena_id: &str, kind: &str, index: usize, material: &str) -> String {
    format!(
        "hudi·{}",
        sha256_parts(&[
            arena_id.as_bytes(),
            kind.as_bytes(),
            index.to_string().as_bytes(),
            material.as_bytes(),
        ])
    )
}

fn relative_to_root(path: &str, root: &str) -> Option<String> {
    path.strip_prefix(root)
        .map(|value| value.trim_start_matches('/').to_string())
}

fn page<T: Clone>(
    values: &[T],
    offset: u64,
    limit: u64,
    max_page_size: u64,
) -> Result<HudiPage<T>, HudiFailure> {
    if limit == 0 || limit > max_page_size {
        return Err(HudiFailure::InvalidPage {
            message: format!("limit must be between 1 and {max_page_size}"),
        });
    }
    let start = usize::try_from(offset).map_err(|_| HudiFailure::InvalidPage {
        message: "offset does not fit this process".to_string(),
    })?;
    if start > values.len() {
        return Err(HudiFailure::InvalidPage {
            message: format!("offset {offset} exceeds total {}", values.len()),
        });
    }
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let end = start.saturating_add(limit).min(values.len());
    Ok(HudiPage {
        items: values[start..end].to_vec(),
        offset: offset.to_string(),
        total: values.len().to_string(),
        next_offset: (end < values.len()).then(|| end.to_string()),
    })
}

fn sha256(bytes: &[u8]) -> String {
    sha256_parts(&[bytes])
}

fn sha256_parts(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
        hasher.update([0]);
    }
    hex_digest(hasher.finalize().as_slice())
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(output, "{byte:02x}");
    }
    output
}
