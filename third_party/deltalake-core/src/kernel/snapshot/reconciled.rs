//! Process-local import of a complete, already reconciled fixed-Version state.
//!
//! This is a trusted typed handoff, not log authentication/replay. Callers pay
//! for constructing Protocol/Metadata/Add inputs BEFORE this call, prove their
//! complete recipe/state relationship, and retain their original admission until
//! every derived schema/Arrow/error alias dies. Snapshot's permit does not attach
//! itself to naked nested Arcs or buffers. No production allocation bound follows
//! from these finite input counters or from a successful trusted-fixture test.

use std::fmt::Debug;
use std::sync::Arc;

use arrow_array::Array as _;

use delta_kernel::actions::{Metadata, Protocol};
use delta_kernel::engine::arrow_data::ArrowEngineData;
use delta_kernel::expressions::{MapData, Scalar, StructData};
use delta_kernel::log_segment::LogSegment;
use delta_kernel::path::ParsedLogPath;
use delta_kernel::schema::{DataType, StructField};
use delta_kernel::snapshot::Snapshot as KernelSnapshot;
use delta_kernel::table_configuration::TableConfiguration;
use delta_kernel::table_features::TableFeature;
use delta_kernel::{EvaluationHandler, Version};
use url::Url;

use super::{MaterializedFiles, Snapshot};
use crate::kernel::models::actions::serde_path::encode_path;
use crate::kernel::{ARROW_HANDLER, Add, StructDataExt};
use crate::{DeltaResult, DeltaTableError};

/// Exact declared input extents for a caller's PRIOR constructor admission.
/// These are not a materialized-layout/RSS estimate. The conforming finite-proof
/// caller supplies and retains its own complete schema/config/evaluator/seed and
/// owning-error allowance; native backend/layout admission remains separate.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReconciledSnapshotLayout {
    /// Complete active Add count, including an actually empty inventory.
    pub active_adds: usize,
    /// Owned recipe slots, including a separately retained latest-commit slot.
    pub recipe_files: usize,
    /// Original schemaString UTF-8 bytes, decoded once by the official constructor.
    pub schema_json_bytes: usize,
    /// Sum of retained admitted strings; no materialized allocation estimate.
    pub declared_string_bytes: usize,
    /// Declared configuration/partition/tag entries in the admitted inputs.
    pub map_entries: usize,
}

/// Opaque original caller payment. Cloning its Arc transfers no new credit.
pub trait ReconciledSnapshotReservation: Debug + Send + Sync + 'static {}
impl<T: Debug + Send + Sync + 'static> ReconciledSnapshotReservation for T {}

/// One process-local, already funded caller; no executor, store or SDK here.
pub trait ReconciledSnapshotControl: Debug + Send + Sync + 'static {
    /// Authenticate a DV-bearing original Add against the same caller's
    /// immutable admitted inventory. This confirms metadata identity only;
    /// external bytes/mask construction remain the actual execution's W.
    fn admit_original_deletion_vector(&self, _index: usize, _add: &Add) -> DeltaResult<()> {
        Err(refused("original checked DV descriptor admission required"))
    }
    /// Preserve this caller's original cancellation/deadline/source failure.
    fn checkpoint(&self) -> DeltaResult<()>;
    /// Optional allocation observation around only the fixed, source-free
    /// Arrow handler LazyLock access. The input-dependent create_many remains
    /// outside this scope. These callbacks grant no reservation or authority.
    fn enter_source_free_arrow_handler(&self) {}
    /// End the fixed Arrow handler observation before input-dependent creation.
    /// This callback grants no reservation or source authority.
    fn leave_source_free_arrow_handler(&self) {}
    /// Confirm prior complete constructor admission and retain its original
    /// payment. This callback must not retroactively fund already built inputs.
    fn reserve(
        &self,
        input: ReconciledSnapshotLayout,
    ) -> DeltaResult<Arc<dyn ReconciledSnapshotReservation>>;
}

#[derive(Debug)]
pub(super) struct ReconciledAdmission {
    pub(super) control: Arc<dyn ReconciledSnapshotControl>,
    // Last: drop the control's own resources before this covering payment.
    _payment: Arc<dyn ReconciledSnapshotReservation>,
}
impl PartialEq for ReconciledAdmission {
    fn eq(&self, _other: &Self) -> bool {
        // Content equality is already covered by the genuine kernel state and
        // materialized batches. Process-local owner identity is not content.
        true
    }
}
fn refused(reason: &'static str) -> DeltaTableError {
    DeltaTableError::Generic(format!("Reconciled Delta seed refused: {reason}"))
}
fn plus(value: &mut usize, n: usize) -> DeltaResult<()> {
    *value = value
        .checked_add(n)
        .ok_or_else(|| refused("input extent overflow"))?;
    Ok(())
}

#[derive(Clone, Copy)]
enum OriginalProfile {
    NoDv,
    ExecutionDv,
    MappedNoDv,
}
impl Snapshot {
    /// Import an already reconciled COMPLETE active inventory at exactly V.
    ///
    /// Inputs must come from the same bounded original recipe, with genuine
    /// Protocol/Metadata fields and empty original format options (the official
    /// metadata visitor cannot retain those options). P/M input construction is
    /// caller-paid, not retroactively paid here. The official configuration
    /// constructor decodes the original schemaString once. No JSON roundtrip,
    /// default Engine, log reads or background runtime is used by this method.
    ///
    /// This finite flat/string-partition/NoDV profile always scans WITHOUT file
    /// statistics/pruning, while retaining genuine raw stats in the seed/cache.
    /// It requires the complete checked DeltaScanNext route and refuses serde.
    /// Existing/current source closure, P/W and last-alias admission stay with
    /// the conforming caller; this API grants no native row authority.
    pub fn try_from_reconciled_no_dv(
        table_root: &Url,
        version: Version,
        log_segment: &LogSegment,
        protocol: &Protocol,
        metadata: &Metadata,
        active_adds: &[Add],
        control: Arc<dyn ReconciledSnapshotControl>,
    ) -> DeltaResult<Self> {
        Self::try_from_reconciled_profile(
            table_root,
            version,
            log_segment,
            protocol,
            metadata,
            active_adds,
            control,
            OriginalProfile::NoDv,
        )
    }
    /// Import the genuine original DV descriptors without reading or decoding
    /// their payload. Every descriptor additionally needs the original control's
    /// admission; physical execution must use the checked original-W context.
    /// No stats/pruning/default engine/source authority is introduced here.
    pub fn try_from_reconciled_execution_dv(
        table_root: &Url,
        version: Version,
        log_segment: &LogSegment,
        protocol: &Protocol,
        metadata: &Metadata,
        active_adds: &[Add],
        control: Arc<dyn ReconciledSnapshotControl>,
    ) -> DeltaResult<Self> {
        Self::try_from_reconciled_profile(
            table_root,
            version,
            log_segment,
            protocol,
            metadata,
            active_adds,
            control,
            OriginalProfile::ExecutionDv,
        )
    }
    /// Separate original-input flat column-mapped NoDV import. The genuine
    /// schemaString/configuration are interpreted by original TableConfiguration;
    /// physical file identity, metadata ownership and execution remain caller
    /// obligations. No stats, default reader, DV or new source is admitted.
    pub fn try_from_reconciled_mapped_no_dv(
        table_root: &Url,
        version: Version,
        log_segment: &LogSegment,
        protocol: &Protocol,
        metadata: &Metadata,
        active_adds: &[Add],
        control: Arc<dyn ReconciledSnapshotControl>,
    ) -> DeltaResult<Self> {
        Self::try_from_reconciled_profile(
            table_root,
            version,
            log_segment,
            protocol,
            metadata,
            active_adds,
            control,
            OriginalProfile::MappedNoDv,
        )
    }
    fn try_from_reconciled_profile(
        table_root: &Url,
        version: Version,
        log_segment: &LogSegment,
        protocol: &Protocol,
        metadata: &Metadata,
        active_adds: &[Add],
        control: Arc<dyn ReconciledSnapshotControl>,
        profile: OriginalProfile,
    ) -> DeltaResult<Self> {
        control.checkpoint()?;
        if table_root.query().is_some()
            || table_root.fragment().is_some()
            || !table_root.username().is_empty()
            || table_root.password().is_some()
            || !table_root.path().ends_with('/')
            || table_root
                .join("_delta_log/")
                .map_err(|_| refused("invalid table-root URL"))?
                != log_segment.log_root
            || log_segment.end_version != version
        {
            return Err(refused("root/recipe/fixed Version mismatch"));
        }
        if active_adds.len() > 128
            || metadata.schema_string().len() > 32 * 1024
            || metadata.id().is_empty()
            || metadata.format_provider() != "parquet"
        {
            return Err(refused("finite input profile"));
        }
        let legacy = protocol.min_reader_version() == 1
            && protocol.min_writer_version() == 2
            && protocol.reader_features().is_none()
            && protocol.writer_features().is_none();
        let v2 = protocol.min_reader_version() == 3
            && protocol.min_writer_version() == 7
            && protocol.reader_features() == Some(&[TableFeature::V2Checkpoint][..])
            && protocol.writer_features().is_some_and(|features| {
                features.contains(&TableFeature::V2Checkpoint)
                    && features.iter().all(|f| {
                        matches!(
                            f,
                            TableFeature::V2Checkpoint
                                | TableFeature::DomainMetadata
                                | TableFeature::IdentityColumns
                                | TableFeature::AppendOnly
                                | TableFeature::Invariants
                        )
                    })
            });
        let dv = matches!(profile, OriginalProfile::ExecutionDv)
            && protocol.min_reader_version() == 3
            && protocol.min_writer_version() == 7
            && protocol.reader_features().is_some_and(|features| {
                features.contains(&TableFeature::DeletionVectors)
                    && features.iter().all(|f| {
                        matches!(
                            f,
                            TableFeature::DeletionVectors | TableFeature::V2Checkpoint
                        )
                    })
            })
            && protocol.writer_features().is_some_and(|features| {
                features.contains(&TableFeature::DeletionVectors)
                    && features.iter().all(|f| {
                        matches!(
                            f,
                            TableFeature::DeletionVectors
                                | TableFeature::V2Checkpoint
                                | TableFeature::DomainMetadata
                        )
                    })
            });
        let mapped = matches!(profile, OriginalProfile::MappedNoDv)
            && ((protocol.min_reader_version() == 2
                && protocol.min_writer_version() == 5
                && protocol.reader_features().is_none()
                && protocol.writer_features().is_none())
                || (protocol.min_reader_version() == 3
                    && protocol.min_writer_version() == 7
                    && protocol.reader_features().is_some_and(|features| {
                        features.contains(&TableFeature::ColumnMapping)
                            && features.iter().all(|f| {
                                matches!(
                                    f,
                                    TableFeature::ColumnMapping | TableFeature::V2Checkpoint
                                )
                            })
                    })
                    && protocol.writer_features().is_some_and(|features| {
                        features.contains(&TableFeature::ColumnMapping)
                            && features.iter().all(|f| {
                                matches!(
                                    f,
                                    TableFeature::ColumnMapping
                                        | TableFeature::V2Checkpoint
                                        | TableFeature::DomainMetadata
                                )
                            })
                    })));
        if matches!(profile, OriginalProfile::MappedNoDv) && !mapped {
            return Err(refused("mapped NoDV protocol profile"));
        }
        if matches!(profile, OriginalProfile::NoDv) && !legacy && !v2 {
            return Err(refused("NoDV protocol profile"));
        }
        if matches!(profile, OriginalProfile::ExecutionDv) && !dv {
            return Err(refused("original execution DV protocol profile"));
        }
        let mut layout = ReconciledSnapshotLayout {
            active_adds: active_adds.len(),
            recipe_files: log_segment.listed.ascending_commit_files.len()
                + log_segment.listed.checkpoint_parts.len()
                + usize::from(log_segment.listed.latest_commit_file.is_some()),
            schema_json_bytes: metadata.schema_string().len(),
            ..Default::default()
        };
        if layout.recipe_files > 129
            || !log_segment.listed.ascending_compaction_files.is_empty()
            || log_segment.listed.latest_crc_file.is_some()
        {
            return Err(refused("unsupported recipe members"));
        }
        for part in log_segment
            .listed
            .ascending_commit_files
            .iter()
            .chain(log_segment.listed.checkpoint_parts.iter())
            .chain(log_segment.listed.latest_commit_file.iter())
        {
            control.checkpoint()?;
            let relative = part
                .location
                .location
                .as_str()
                .strip_prefix(log_segment.log_root.as_str())
                .ok_or_else(|| refused("foreign recipe path"))?;
            if relative.is_empty()
                || relative.contains('/')
                || relative.contains('?')
                || relative.contains('#')
            {
                return Err(refused("nonlocal recipe path"));
            }
            plus(
                &mut layout.declared_string_bytes,
                part.location.location.as_str().len(),
            )?;
        }
        for text in [
            Some(metadata.id()),
            metadata.name(),
            metadata.description(),
            Some(metadata.schema_string().as_str()),
        ]
        .into_iter()
        .flatten()
        {
            plus(&mut layout.declared_string_bytes, text.len())?;
        }
        for (key, value) in metadata.configuration() {
            control.checkpoint()?;
            plus(&mut layout.map_entries, 1)?;
            plus(&mut layout.declared_string_bytes, key.len())?;
            plus(&mut layout.declared_string_bytes, value.len())?;
            let accepted = match key.as_str() {
                "delta.appendOnly" => matches!(value.as_str(), "true" | "false"),
                "delta.enableChangeDataFeed" => value == "false",
                "delta.enableDeletionVectors" => value == "false" || dv && value == "true",
                "delta.columnMapping.mode" => {
                    if mapped {
                        matches!(value.as_str(), "name" | "id")
                    } else {
                        value == "none"
                    }
                }
                "delta.columnMapping.maxColumnId" if mapped => {
                    value.parse::<i32>().is_ok_and(|n| n > 0)
                }
                "delta.checkpointPolicy" => matches!(value.as_str(), "classic" | "v2"),
                "delta.checkpoint.writeStatsAsStruct" | "delta.checkpoint.writeStatsAsJson" => {
                    matches!(value.as_str(), "true" | "false")
                }
                "delta.checkpointInterval" => value.parse::<u64>().is_ok_and(|n| n > 0),
                _ => !key.starts_with("delta."),
            };
            if !accepted {
                return Err(refused("configuration profile"));
            }
        }
        for name in metadata.partition_columns() {
            plus(&mut layout.declared_string_bytes, name.len())?;
        }
        for (index, add) in active_adds.iter().enumerate() {
            control.checkpoint()?;
            if add.size < 0
                || add.path.is_empty()
                || add.path.starts_with('/')
                || add.path.contains(['\\', '\0'])
                || add.path.split('/').any(|p| matches!(p, "" | "." | ".."))
                || add.path.split('/').next().is_some_and(|p| p.contains(':'))
                || active_adds[..index]
                    .iter()
                    .any(|previous| previous.path == add.path)
                || add.deletion_vector.is_some() && !dv
                || add.base_row_id.is_some()
                || add.default_row_commit_version.is_some()
                || add.clustering_provider.is_some()
            {
                return Err(refused("active Add identity/NoDV profile"));
            }
            if add.partition_values.len() != metadata.partition_columns().len()
                || !mapped
                    && add
                        .partition_values
                        .keys()
                        .any(|key| !metadata.partition_columns().contains(key))
            {
                return Err(refused("complete partition key set"));
            }
            if let Some(vector) = &add.deletion_vector {
                // Original typed fields, never a normalized/deleted descriptor.
                // Binary framing/cardinality/highest validation precedes the
                // official decoder later under actual execution W.
                if vector.size_in_bytes < 12
                    || vector.cardinality < 0
                    || vector.offset.is_some_and(|n| n < 1)
                    || matches!(
                        vector.storage_type,
                        crate::kernel::models::actions::StorageType::AbsolutePath
                    )
                    || matches!(
                        vector.storage_type,
                        crate::kernel::models::actions::StorageType::Inline
                    ) && vector.offset.is_some()
                    || matches!(
                        vector.storage_type,
                        crate::kernel::models::actions::StorageType::UuidRelativePath
                    ) && vector.offset.is_none()
                {
                    return Err(refused("finite original execution DV descriptor"));
                }
                control.admit_original_deletion_vector(index, add)?;
                plus(
                    &mut layout.declared_string_bytes,
                    vector.path_or_inline_dv.len(),
                )?;
                plus(&mut layout.declared_string_bytes, 1)?;
            }
            plus(&mut layout.declared_string_bytes, add.path.len())?;
            if let Some(stats) = &add.stats {
                plus(&mut layout.declared_string_bytes, stats.len())?;
            }
            for (key, value) in add
                .partition_values
                .iter()
                .chain(add.tags.iter().flat_map(|m| m.iter()))
            {
                plus(&mut layout.map_entries, 1)?;
                plus(&mut layout.declared_string_bytes, key.len())?;
                plus(
                    &mut layout.declared_string_bytes,
                    value.as_ref().map_or(0, String::len),
                )?;
            }
        }
        if layout.declared_string_bytes > 8 * 1024 * 1024 || layout.map_entries > 16_384 {
            return Err(refused("finite string/map profile"));
        }
        // This callback precedes every clone/configuration/scalar/Arrow builder
        // below. Its caller has already paid for the original typed inputs.
        let payment = control.reserve(layout)?;
        control.checkpoint()?;
        // The published Metadata field is private; its official typed scalar
        // conversion exposes genuine retained options without JSON roundtrip.
        // This clone is inside the caller's prior finite-input admission.
        let metadata_scalar: StructData = metadata.clone().into();
        let format = metadata_scalar
            .index_of("format")
            .and_then(|i| metadata_scalar.values().get(i));
        let empty_options = match format {
            Some(Scalar::Struct(format)) => format
                .index_of("options")
                .and_then(|i| format.values().get(i))
                .is_some_and(|v| matches!(v, Scalar::Map(map) if map.pairs().is_empty())),
            _ => false,
        };
        if !empty_options {
            return Err(refused("nonempty or malformed format options"));
        }
        drop(metadata_scalar);
        // ParsedLogPath/LogSegment fields are exposed by internal-api. Reparse
        // genuine member names and rerun official contiguity/parts validation,
        // rather than trusting a caller-mutated version/checkpoint field.
        let mut listed = log_segment.listed.clone();
        for member in listed
            .ascending_commit_files
            .iter_mut()
            .chain(listed.checkpoint_parts.iter_mut())
            .chain(listed.latest_commit_file.iter_mut())
        {
            control.checkpoint()?;
            let parsed = ParsedLogPath::try_from(member.location.clone())?
                .ok_or_else(|| refused("unrecognized selected recipe filename"))?;
            if &parsed != member {
                return Err(refused("parsed recipe identity mismatch"));
            }
            *member = parsed;
        }
        let selected =
            LogSegment::try_new(listed, log_segment.log_root.clone(), Some(version), None)?;
        if selected.end_version != version
            || selected.checkpoint_version != log_segment.checkpoint_version
        {
            return Err(refused("selected checkpoint/Version disagreement"));
        }
        let configuration = TableConfiguration::try_new(
            metadata.clone(),
            protocol.clone(),
            table_root.clone(),
            version,
        )?;
        let schema = configuration.logical_schema();
        // This is metadata admission, not admission of every physical scalar.
        // Preserve genuine writer-only identity metadata and unselected timestamp
        // fields. The eventual FileSource independently admits selected types.
        if schema.fields().next().is_none()
            || schema.fields().len() > 512
            || schema.fields().any(|f| {
                !matches!(f.data_type, DataType::Primitive(_))
                    || if mapped {
                        f.metadata.len() != 2
                            || f.metadata.keys().any(|key| {
                                !matches!(
                                    key.as_str(),
                                    "delta.columnMapping.id" | "delta.columnMapping.physicalName"
                                )
                            })
                    } else {
                        f.metadata
                            .keys()
                            .any(|key| key.starts_with("delta.columnMapping."))
                    }
            })
        {
            return Err(refused("flat primitive metadata profile"));
        }
        for name in metadata.partition_columns() {
            if schema
                .field(name)
                .is_none_or(|f| f.data_type != DataType::STRING)
            {
                return Err(refused("string partition profile"));
            }
        }
        if mapped {
            // Partition map keys are the genuine physical names. Resolve via
            // original configured schema, never by logical-name substitution.
            for add in active_adds {
                if add.partition_values.keys().any(|key| {
                    !metadata.partition_columns().iter().any(|logical| {
                        schema.field(logical).is_some_and(|field| {
                            field.physical_name(configuration.column_mapping_mode()) == key
                        })
                    })
                }) {
                    return Err(refused("complete physical partition key set"));
                }
            }
        }
        control.checkpoint()?;
        let inner = KernelSnapshot::try_new(selected, configuration)?;
        let mut snapshot = Self {
            inner: Arc::new(inner),
            materialized_files: None,
            reconciled: Some(Arc::new(ReconciledAdmission {
                control: Arc::clone(&control),
                _payment: payment,
            })),
        };
        let scan_schema = delta_kernel::scan::scan_row_schema();
        let mut rows = Vec::with_capacity(active_adds.len());
        for add in active_adds {
            control.checkpoint()?;
            let mut values = Vec::with_capacity(scan_schema.fields().len());
            for field in scan_schema.fields() {
                values.push(scan_value(field, add)?);
            }
            // Official field/type/nullability validation, not a copied kernel replay.
            rows.push(StructData::try_new(
                scan_schema.fields().cloned().collect(),
                values,
            )?);
        }
        let batch = if rows.is_empty() {
            vec![]
        } else {
            let values: Vec<_> = rows.iter().map(|row| row.values()).collect();
            control.enter_source_free_arrow_handler();
            let handler = std::sync::LazyLock::force(&ARROW_HANDLER);
            control.leave_source_free_arrow_handler();
            let data = handler.create_many(scan_schema, &values)?;
            vec![ArrowEngineData::try_from_engine_data(data)?.into()]
        };
        snapshot.materialized_files = Some(Arc::new(MaterializedFiles::full(&snapshot, batch)));
        control.checkpoint()?;
        Ok(snapshot)
    }

    /// Borrow-only process-local witness for the two genuine nested seed
    /// StructArray children Vecs. Requires the original Snapshot/permit alive;
    /// creates no owner, clone, scan, source check or constructor authority.
    /// Entries are (current columns pointer, logical children length), in
    /// deletionVector/fileConstantValues order. No allocation occurs here.
    #[doc(hidden)]
    pub fn reconciled_seed_child_array_references(&self) -> Option<[(usize, usize); 2]> {
        self.reconciled.as_ref()?;
        let materialized = self.materialized_files()?;
        if materialized.batches.len() != 1 {
            return None;
        }
        let batch = materialized.batches.first()?;
        let deletion = batch
            .column_by_name("deletionVector")?
            .as_any()
            .downcast_ref::<arrow_array::StructArray>()?;
        let constants = batch
            .column_by_name("fileConstantValues")?
            .as_any()
            .downcast_ref::<arrow_array::StructArray>()?;
        if deletion.columns().len() != 5 || constants.columns().len() != 5 {
            return None;
        }
        Some([
            (
                deletion.columns().as_ptr() as usize,
                deletion.columns().len(),
            ),
            (
                constants.columns().as_ptr() as usize,
                constants.columns().len(),
            ),
        ])
    }

    /// Borrow the actual canonical path in the original paid seed. This does
    /// not clone/decode/rebuild input or perform a scan/source operation.
    #[doc(hidden)]
    pub fn reconciled_seed_path(&self) -> Option<&str> {
        self.reconciled.as_ref()?;
        let files = self.materialized_files()?;
        let batch = files.batches.first()?;
        let paths = batch
            .column_by_name("path")?
            .as_any()
            .downcast_ref::<arrow_array::StringArray>()?;
        (paths.len() == 1).then(|| paths.value(0))
    }

    /// Borrow one original canonical seed path by its row ordinal. This does
    /// not clone, replay, scan, construct a URL, or grant source authority.
    /// A caller must independently match its held Add and real scan identity.
    #[doc(hidden)]
    pub fn reconciled_seed_path_at(&self, mut index: usize) -> Option<&str> {
        self.reconciled.as_ref()?;
        let files = self.materialized_files()?;
        for batch in files.batches.iter() {
            let paths = batch
                .column_by_name("path")?
                .as_any()
                .downcast_ref::<arrow_array::StringArray>()?;
            if paths.null_count() != 0 || paths.len() != batch.num_rows() {
                return None;
            }
            if index < paths.len() {
                return Some(paths.value(index));
            }
            index = index.checked_sub(paths.len())?;
        }
        None
    }

    /// Borrow-only cardinality of the complete process-local reconciled seed.
    /// Some(0) distinguishes its genuine empty batch list from a missing seed
    /// or stock Snapshot. No Stats, array/owner clone, scan or source grant is
    /// used; callers still bind the original admission and fixed source recipe.
    #[doc(hidden)]
    pub fn reconciled_seed_file_count(&self) -> Option<usize> {
        self.reconciled.as_ref()?;
        let files = self.materialized_files()?;
        files.batches.iter().try_fold(0usize, |count, batch| {
            let paths = batch
                .column_by_name("path")?
                .as_any()
                .downcast_ref::<arrow_array::StringArray>()?;
            if paths.null_count() != 0 || paths.len() != batch.num_rows() {
                return None;
            }
            count.checked_add(paths.len())
        })
    }

    pub(crate) fn reconciled_no_stats(&self) -> bool {
        self.reconciled.is_some()
    }

    pub(crate) fn check_reconciled_seed(&self) -> DeltaResult<()> {
        if let Some(admission) = &self.reconciled {
            admission.control.checkpoint()?;
            if self.materialized_files().is_none() {
                return Err(refused(
                    "required complete seed missing; replay fallback forbidden",
                ));
            }
        }
        Ok(())
    }
}
fn scan_value(field: &StructField, add: &Add) -> DeltaResult<Scalar> {
    Ok(match field.name.as_str() {
        "path" => Scalar::String(encode_path(&add.path)),
        "size" => Scalar::Long(add.size),
        "modificationTime" => Scalar::Long(add.modification_time),
        "stats" => add
            .stats
            .clone()
            .map(Scalar::String)
            .unwrap_or_else(|| Scalar::Null(field.data_type.clone())),
        "deletionVector" => match &add.deletion_vector {
            None => Scalar::Null(field.data_type.clone()),
            Some(vector) => {
                let DataType::Struct(fields) = &field.data_type else {
                    return Err(refused("canonical DV schema changed"));
                };
                let values = fields
                    .fields()
                    .map(|nested| match nested.name.as_str() {
                        "storageType" => {
                            Ok(Scalar::String(vector.storage_type.as_ref().to_owned()))
                        }
                        "pathOrInlineDv" => Ok(Scalar::String(vector.path_or_inline_dv.clone())),
                        "offset" => Ok(vector
                            .offset
                            .map(Scalar::Integer)
                            .unwrap_or_else(|| Scalar::Null(nested.data_type.clone()))),
                        "sizeInBytes" => Ok(Scalar::Integer(vector.size_in_bytes)),
                        "cardinality" => Ok(Scalar::Long(vector.cardinality)),
                        _ => Err(refused("canonical DV field changed")),
                    })
                    .collect::<DeltaResult<Vec<_>>>()?;
                Scalar::Struct(StructData::try_new(
                    fields.fields().cloned().collect(),
                    values,
                )?)
            }
        },
        "fileConstantValues" => {
            let DataType::Struct(fields) = &field.data_type else {
                return Err(refused("canonical constants schema changed"));
            };
            let values = fields
                .fields()
                .map(|nested| match nested.name.as_str() {
                    "partitionValues" => map_value(nested, Some(&add.partition_values)),
                    "tags" => map_value(nested, add.tags.as_ref()),
                    "baseRowId" | "defaultRowCommitVersion" | "clusteringProvider" => {
                        Ok(Scalar::Null(nested.data_type.clone()))
                    }
                    _ => Err(refused("canonical constant field changed")),
                })
                .collect::<DeltaResult<Vec<_>>>()?;
            Scalar::Struct(StructData::try_new(
                fields.fields().cloned().collect(),
                values,
            )?)
        }
        _ => return Err(refused("canonical scan field changed")),
    })
}
fn map_value(
    field: &StructField,
    values: Option<&std::collections::HashMap<String, Option<String>>>,
) -> DeltaResult<Scalar> {
    let Some(values) = values else {
        return Ok(Scalar::Null(field.data_type.clone()));
    };
    let DataType::Map(map_type) = &field.data_type else {
        return Err(refused("canonical map field changed"));
    };
    Ok(Scalar::Map(MapData::try_new(
        map_type.as_ref().clone(),
        values.iter().map(|(key, value)| {
            (
                Scalar::String(key.clone()),
                value
                    .clone()
                    .map(Scalar::String)
                    .unwrap_or(Scalar::Null(DataType::STRING)),
            )
        }),
    )?))
}
