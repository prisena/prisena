//! Shared lifecycle mechanics for producing one immutable structure snapshot.
//!
//! This module deliberately knows nothing about Parquet, Paimon, or Sessions.
//! Format modules own their evidence and limits; this runtime owns the common
//! capture mechanics: bounded reservations, cancellation, cooperative
//! deadlines, task and open-subject permits, progress, drain, and the final
//! retained-resource audit.

use std::{
    fmt,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

use prisena_model::{
    DeltaResourceAxis, DeltaResourceVector, HudiResourceAxis, HudiResourceVector,
    IcebergResourceAxis, IcebergResourceVector, OpenBudgetPolicy, PaimonResourceAxis,
    PaimonResourceVector, TableFormatResourceAxis, TableFormatResourceError,
    TableFormatResourceVector,
};

/// Common adjustable limits frozen into one Open attempt.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureLimits {
    pub retained_bytes: u64,
    pub accounted_high_water_bytes: u64,
    pub metadata_source_read_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub deadline_millis: u64,
    pub max_blocking_tasks: u32,
    pub max_open_subjects: u32,
}

/// Paimon-specific limits layered under the common Session envelope.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonCaptureLimits {
    pub retained: PaimonResourceVector,
    pub physical_working_bytes: u64,
}

impl PaimonCaptureLimits {
    pub fn from_open_policy(policy: &OpenBudgetPolicy) -> Self {
        let paimon = &policy.paimon;
        Self {
            retained: PaimonResourceVector {
                current_revision_retained_bytes: paimon.current_revision.incremental_retained_bytes,
                data_file_identity_references: paimon
                    .current_revision
                    .data_file_identity_references,
                partition_identities: paimon.current_revision.partition_identities,
                bucket_coordinates: paimon.current_revision.bucket_coordinates,
                index_entry_occurrences: paimon.current_revision.index_entry_occurrences,
                deletion_vector_declarations: paimon.current_revision.deletion_vector_declarations,
                artifact_references: paimon.current_revision.artifact_references,
                history_retained_bytes: paimon.history.incremental_retained_bytes,
                history_raw_root_bytes: paimon.history.all_raw_root_bytes,
                history_branches: paimon.history.branches,
                history_snapshots: paimon.history.snapshots,
                history_schemas: paimon.history.schemas,
                history_tags: paimon.history.tags,
                history_gap_intervals: paimon.history.gap_intervals,
                history_selector_references: paimon.history.selector_references,
                remote_closure_retained_bytes: paimon.remote_closure.retained_bytes,
                positive_object_revisions: paimon.remote_closure.positive_object_revisions,
                negative_observations: paimon.remote_closure.negative_observations,
                closure_members: paimon.remote_closure.closure_members,
                physical_structure_retained_bytes: paimon.physical_structure.retained_bytes,
                orc_normalized_records: paimon.physical_structure.orc.normalized_records,
                avro_blocks: paimon.physical_structure.avro.blocks,
            },
            physical_working_bytes: paimon.physical_structure.working_high_water_bytes,
        }
    }

    fn validate(self, common: &CaptureLimits) -> Result<(), CaptureFailure> {
        if self.physical_working_bytes == 0 {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "Paimon physicalWorkingBytes must be greater than zero".to_string(),
            });
        }
        let retained = self.retained;
        if retained.current_revision_retained_bytes > common.retained_bytes
            || retained.history_retained_bytes > common.retained_bytes
            || retained.remote_closure_retained_bytes > common.retained_bytes
            || retained.physical_structure_retained_bytes > common.retained_bytes
            || self.physical_working_bytes > common.accounted_high_water_bytes
            || retained.positive_object_revisions > common.witnessed_subjects
            || retained.negative_observations > common.witnessed_subjects
            || retained.closure_members > common.witnessed_subjects
        {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "Paimon capture limits cannot enlarge the common Open envelope"
                    .to_string(),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergCaptureLimits {
    pub retained: IcebergResourceVector,
}

impl IcebergCaptureLimits {
    pub fn from_open_policy(policy: &OpenBudgetPolicy) -> Self {
        let iceberg = &policy.iceberg;
        Self {
            retained: IcebergResourceVector {
                metadata_bytes: iceberg.metadata_bytes,
                manifest_list_bytes: iceberg.manifest_list_bytes,
                manifest_bytes: iceberg.total_manifest_bytes,
                manifest_occurrences: iceberg.manifest_occurrences,
                manifest_artifacts: iceberg.manifest_artifacts,
                manifest_entries: iceberg.manifest_entries,
                file_identities: iceberg.file_identities,
                active_file_references: iceberg.active_file_references,
                retained_values: iceberg.retained_values,
                snapshot_summary_entries: iceberg.snapshot_summary_entries,
                schema_fields: iceberg.schema_fields,
                partition_specs: iceberg.partition_specs,
                partition_spec_fields: iceberg.partition_fields,
                sort_orders: iceberg.sort_orders,
                sort_fields: iceberg.sort_fields,
                remote_closure_retained_bytes: iceberg.remote_closure_retained_bytes,
                positive_object_revisions: iceberg.positive_object_revisions,
                negative_observations: iceberg.negative_observations,
                closure_members: iceberg.closure_members,
            },
        }
    }

    fn validate(self, common: &CaptureLimits) -> Result<(), CaptureFailure> {
        let retained = self.retained;
        let _raw_bytes = retained
            .metadata_bytes
            .checked_add(retained.manifest_list_bytes)
            .and_then(|value| value.checked_add(retained.manifest_bytes))
            .ok_or(CaptureFailure::ArithmeticOverflow {
                axis: ResourceAxis::Iceberg {
                    axis: IcebergResourceAxis::ManifestBytes,
                },
            })?;
        if retained.remote_closure_retained_bytes > common.retained_bytes
            || retained.positive_object_revisions > common.witnessed_subjects
            || retained.negative_observations > common.witnessed_subjects
            || retained.closure_members > common.witnessed_subjects
        {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "Iceberg remote closure limits cannot enlarge the common Open envelope"
                    .to_owned(),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaCaptureLimits {
    pub retained: DeltaResourceVector,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiCaptureLimits {
    pub retained: HudiResourceVector,
}

impl HudiCaptureLimits {
    pub fn from_open_policy(policy: &OpenBudgetPolicy) -> Self {
        let hudi = &policy.hudi;
        Self {
            retained: HudiResourceVector {
                retained_bytes: hudi.retained_bytes,
                retained_string_bytes: hudi.retained_string_bytes,
                collection_allocation_bytes: hudi.collection_allocation_bytes,
                raw_value_bytes: hudi.raw_value_bytes,
                witnessed_subjects: hudi.witnessed_subjects,
                provider_paths: hudi.provider_paths,
                opaque_handles: hudi.opaque_handles,
                timeline_occurrences: hudi.timeline_occurrences,
                file_slices: hudi.file_slices,
                log_blocks: hudi.log_blocks,
                active_base_files: hudi.active_base_files,
                remote_closure_retained_bytes: hudi.remote_closure_retained_bytes,
                positive_object_revisions: hudi.positive_object_revisions,
                negative_observations: hudi.negative_observations,
                closure_members: hudi.closure_members,
            },
        }
    }

    fn validate(self, common: &CaptureLimits) -> Result<(), CaptureFailure> {
        if self.retained.retained_bytes > common.retained_bytes
            || self.retained.witnessed_subjects > common.witnessed_subjects
            || self.retained.provider_paths > common.provider_paths
            || self.retained.opaque_handles > common.opaque_handles
        {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "Hudi capture limits cannot enlarge the common Open envelope".to_owned(),
            });
        }
        Ok(())
    }
}

impl DeltaCaptureLimits {
    pub fn from_open_policy(policy: &OpenBudgetPolicy) -> Self {
        let delta = &policy.delta;
        Self {
            retained: DeltaResourceVector {
                retained_bytes: delta.retained_bytes,
                log_artifacts: delta.log_artifacts,
                action_occurrences: delta.action_occurrences,
                active_files: delta.active_files,
                tombstones: delta.tombstones,
                deletion_vectors: delta.deletion_vectors,
                provider_inventory_entries: delta.provider_inventory_entries,
                provider_inventory_bytes: delta.provider_inventory_bytes,
                remote_closure_retained_bytes: delta.remote_closure_retained_bytes,
                positive_object_revisions: delta.positive_object_revisions,
                negative_observations: delta.negative_observations,
                closure_members: delta.closure_members,
            },
        }
    }

    fn validate(self, common: &CaptureLimits) -> Result<(), CaptureFailure> {
        if self.retained.remote_closure_retained_bytes > common.retained_bytes
            || self.retained.positive_object_revisions > common.witnessed_subjects
            || self.retained.negative_observations > common.witnessed_subjects
            || self.retained.closure_members > common.witnessed_subjects
        {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "Delta remote closure limits cannot enlarge the common Open envelope"
                    .to_owned(),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OptionalSectionScope {
    PaimonCurrentRevision,
    PaimonHistory,
    PaimonPhysicalStructure,
}

impl CaptureLimits {
    fn validate(&self) -> Result<(), CaptureFailure> {
        let positive = [
            ("retainedBytes", self.retained_bytes),
            ("accountedHighWaterBytes", self.accounted_high_water_bytes),
            ("metadataSourceReadBytes", self.metadata_source_read_bytes),
            ("witnessedSubjects", self.witnessed_subjects),
            ("providerPaths", self.provider_paths),
            ("opaqueHandles", self.opaque_handles),
            ("deadlineMillis", self.deadline_millis),
        ];
        if let Some((field, _)) = positive.into_iter().find(|(_, value)| *value == 0) {
            return Err(CaptureFailure::InvalidConfiguration {
                message: format!("{field} must be greater than zero"),
            });
        }
        if self.retained_bytes > self.accounted_high_water_bytes {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "retainedBytes cannot exceed accountedHighWaterBytes".to_string(),
            });
        }
        for (field, value) in [
            ("maxBlockingTasks", self.max_blocking_tasks),
            ("maxOpenSubjects", self.max_open_subjects),
        ] {
            if !(1..=32).contains(&value) {
                return Err(CaptureFailure::InvalidConfiguration {
                    message: format!("{field} must be between 1 and 32"),
                });
            }
        }
        Ok(())
    }

    fn deadline(&self) -> Duration {
        Duration::from_millis(self.deadline_millis)
    }
}

/// A bounded progress phase shared by every format capture.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CapturePhase {
    #[default]
    BindingRevision,
    CapturingMetadata,
    CapturingChildren,
    FinalValidation,
    Admission,
    Publishing,
    Canceling,
}

/// One monotonic phase checkpoint. It intentionally carries no path or value.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureCheckpoint {
    pub phase: CapturePhase,
    pub completed_units: u64,
    pub total_units: Option<u64>,
}

/// Constant-size, coalescible progress for an Open attempt.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureProgress {
    pub phase: CapturePhase,
    pub completed_units: u64,
    pub total_units: Option<u64>,
    pub cancel_requested: bool,
    pub deadline_exceeded: bool,
    pub sealed: bool,
    pub elapsed_millis: u64,
    pub retained_bytes: u64,
    pub reserved_retained_bytes: u64,
    pub working_bytes: u64,
    pub accounted_high_water_bytes: u64,
    pub metadata_source_read_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub paimon_retained: PaimonResourceVector,
    pub paimon_reserved: PaimonResourceVector,
    pub paimon_physical_working_bytes: u64,
    pub in_flight_blocking_tasks: u32,
    pub open_subjects: u32,
    pub outstanding_reservations: u32,
}

/// A format capture reserves these common resources transactionally.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDelta {
    pub retained_bytes: u64,
    pub working_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub paimon: PaimonResourceVector,
    #[serde(default, skip_serializing_if = "iceberg_resources_are_empty")]
    pub iceberg: IcebergResourceVector,
    #[serde(default, skip_serializing_if = "delta_resources_are_empty")]
    pub delta: DeltaResourceVector,
    #[serde(default, skip_serializing_if = "hudi_resources_are_empty")]
    pub hudi: HudiResourceVector,
    pub paimon_physical_working_bytes: u64,
}

impl ResourceDelta {
    pub fn retained_bytes(mut self, value: u64) -> Self {
        self.retained_bytes = value;
        self
    }

    pub fn working_bytes(mut self, value: u64) -> Self {
        self.working_bytes = value;
        self
    }

    pub fn witnessed_subjects(mut self, value: u64) -> Self {
        self.witnessed_subjects = value;
        self
    }

    pub fn provider_paths(mut self, value: u64) -> Self {
        self.provider_paths = value;
        self
    }

    pub fn opaque_handles(mut self, value: u64) -> Self {
        self.opaque_handles = value;
        self
    }

    pub fn paimon(mut self, value: PaimonResourceVector) -> Self {
        self.paimon = value;
        self
    }

    pub fn iceberg(mut self, value: IcebergResourceVector) -> Self {
        self.iceberg = value;
        self
    }

    pub fn delta(mut self, value: DeltaResourceVector) -> Self {
        self.delta = value;
        self
    }

    pub fn hudi(mut self, value: HudiResourceVector) -> Self {
        self.hudi = value;
        self
    }

    pub fn paimon_physical_working_bytes(mut self, value: u64) -> Self {
        self.paimon_physical_working_bytes = value;
        self
    }

    fn tracked(self) -> Result<TrackedDelta, CaptureFailure> {
        let table_format = TableFormatResourceVector::paimon(self.paimon)
            .checked_add(TableFormatResourceVector::iceberg(self.iceberg))
            .and_then(|value| value.checked_add(TableFormatResourceVector::delta(self.delta)))
            .and_then(|value| value.checked_add(TableFormatResourceVector::hudi(self.hudi)))
            .map_err(table_format_arithmetic_failure)?;
        Ok(TrackedDelta {
            retained_bytes: self.retained_bytes,
            working_bytes: self.working_bytes,
            witnessed_subjects: self.witnessed_subjects,
            provider_paths: self.provider_paths,
            opaque_handles: self.opaque_handles,
            table_format,
            table_format_working: TableFormatWorkingBytes::paimon(
                self.paimon_physical_working_bytes,
            ),
        })
    }
}

fn iceberg_resources_are_empty(resources: &IcebergResourceVector) -> bool {
    *resources == IcebergResourceVector::default()
}

fn delta_resources_are_empty(resources: &DeltaResourceVector) -> bool {
    *resources == DeltaResourceVector::default()
}

fn hudi_resources_are_empty(resources: &HudiResourceVector) -> bool {
    *resources == HudiResourceVector::default()
}

/// Independently remeasured final resources used to audit a sealed arena.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetainedAudit {
    pub retained_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
}

/// The immutable accounting record attached to a published structure arena.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetainedAccount {
    pub policy_version: String,
    pub retained: RetainedAudit,
    pub paimon_retained: PaimonResourceVector,
    #[serde(default, skip_serializing_if = "iceberg_resources_are_empty")]
    pub iceberg_retained: IcebergResourceVector,
    #[serde(default, skip_serializing_if = "delta_resources_are_empty")]
    pub delta_retained: DeltaResourceVector,
    #[serde(default, skip_serializing_if = "hudi_resources_are_empty")]
    pub hudi_retained: HudiResourceVector,
    pub peak_accounted_bytes: u64,
    pub metadata_source_read_bytes: u64,
    pub peak_blocking_tasks: u32,
    pub peak_open_subjects: u32,
    pub elapsed_millis: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ResourceAxis {
    RetainedBytes,
    AccountedHighWaterBytes,
    MetadataSourceReadBytes,
    WitnessedSubjects,
    ProviderPaths,
    OpaqueHandles,
    Paimon { axis: PaimonResourceAxis },
    Iceberg { axis: IcebergResourceAxis },
    Delta { axis: DeltaResourceAxis },
    Hudi { axis: HudiResourceAxis },
    PaimonPhysicalWorkingBytes,
}

/// Failures from common capture mechanics. Format-specific failures remain in
/// their owning modules and should wrap or compose this type.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CaptureFailure {
    InvalidConfiguration {
        message: String,
    },
    InvalidCheckpoint {
        completed_units: u64,
        total_units: u64,
    },
    Canceled,
    DeadlineExceeded {
        limit_millis: u64,
    },
    LimitExceeded {
        axis: ResourceAxis,
        limit: u64,
        attempted: u64,
    },
    ArithmeticOverflow {
        axis: ResourceAxis,
    },
    WorkerFailed {
        message: String,
    },
    RuntimeSealed,
    NotDrained {
        in_flight_blocking_tasks: u32,
        open_subjects: u32,
        outstanding_reservations: u32,
        working_bytes: u64,
    },
    RetainedAuditMismatch {
        expected: RetainedAudit,
        measured: RetainedAudit,
    },
    PaimonRetainedAuditMismatch {
        expected: Box<PaimonResourceVector>,
        measured: Box<PaimonResourceVector>,
    },
    IcebergRetainedAuditMismatch {
        expected: Box<IcebergResourceVector>,
        measured: Box<IcebergResourceVector>,
    },
    DeltaRetainedAuditMismatch {
        expected: Box<DeltaResourceVector>,
        measured: Box<DeltaResourceVector>,
    },
    HudiRetainedAuditMismatch {
        expected: Box<HudiResourceVector>,
        measured: Box<HudiResourceVector>,
    },
    TableFormatKindMismatch,
}

impl fmt::Display for CaptureFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfiguration { message } => {
                write!(formatter, "invalid capture configuration: {message}")
            }
            Self::InvalidCheckpoint {
                completed_units,
                total_units,
            } => write!(
                formatter,
                "invalid capture checkpoint: completed {completed_units} exceeds total {total_units}"
            ),
            Self::Canceled => write!(formatter, "capture was canceled"),
            Self::DeadlineExceeded { limit_millis } => {
                write!(formatter, "capture exceeded its {limit_millis} ms deadline")
            }
            Self::LimitExceeded {
                axis,
                limit,
                attempted,
            } => write!(
                formatter,
                "capture limit {axis:?} exceeded: attempted {attempted}, limit {limit}"
            ),
            Self::ArithmeticOverflow { axis } => {
                write!(formatter, "capture accounting overflowed for {axis:?}")
            }
            Self::WorkerFailed { message } => write!(formatter, "capture worker failed: {message}"),
            Self::RuntimeSealed => write!(formatter, "capture runtime is already sealed"),
            Self::NotDrained {
                in_flight_blocking_tasks,
                open_subjects,
                outstanding_reservations,
                working_bytes,
            } => write!(
                formatter,
                "capture is not drained: {in_flight_blocking_tasks} tasks, {open_subjects} subjects, {outstanding_reservations} reservations, {working_bytes} working bytes"
            ),
            Self::RetainedAuditMismatch { expected, measured } => write!(
                formatter,
                "retained-resource audit mismatch: expected {expected:?}, measured {measured:?}"
            ),
            Self::PaimonRetainedAuditMismatch { expected, measured } => write!(
                formatter,
                "Paimon retained-resource audit mismatch: expected {expected:?}, measured {measured:?}"
            ),
            Self::IcebergRetainedAuditMismatch { expected, measured } => write!(
                formatter,
                "Iceberg retained-resource audit mismatch: expected {expected:?}, measured {measured:?}"
            ),
            Self::DeltaRetainedAuditMismatch { expected, measured } => write!(
                formatter,
                "Delta retained-resource audit mismatch: expected {expected:?}, measured {measured:?}"
            ),
            Self::HudiRetainedAuditMismatch { expected, measured } => write!(
                formatter,
                "Hudi retained-resource audit mismatch: expected {expected:?}, measured {measured:?}"
            ),
            Self::TableFormatKindMismatch => {
                write!(
                    formatter,
                    "capture mixed incompatible table-format resources"
                )
            }
        }
    }
}

impl std::error::Error for CaptureFailure {}

#[derive(Clone)]
pub struct CaptureRuntime {
    inner: Arc<RuntimeInner>,
}

struct RuntimeInner {
    policy_version: Arc<str>,
    limits: CaptureLimits,
    table_format_limits: TableFormatCaptureLimits,
    started: Instant,
    cancel_requested: AtomicBool,
    deadline_exceeded: AtomicBool,
    state: Mutex<RuntimeState>,
    changed: Notify,
    blocking_tasks: Arc<Semaphore>,
    open_subjects: Arc<Semaphore>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TrackedResources {
    retained_bytes: u64,
    witnessed_subjects: u64,
    provider_paths: u64,
    opaque_handles: u64,
    table_format: TableFormatResourceVector,
}

impl TrackedResources {
    fn audit(self) -> RetainedAudit {
        RetainedAudit {
            retained_bytes: self.retained_bytes,
            witnessed_subjects: self.witnessed_subjects,
            provider_paths: self.provider_paths,
            opaque_handles: self.opaque_handles,
        }
    }

    fn table_format_audit(self) -> TableFormatResourceVector {
        self.table_format
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TableFormatCaptureLimits {
    #[default]
    None,
    Paimon(PaimonCaptureLimits),
    Iceberg(IcebergCaptureLimits),
    Delta(DeltaCaptureLimits),
    Hudi(HudiCaptureLimits),
}

impl TableFormatCaptureLimits {
    fn paimon(self) -> Option<PaimonCaptureLimits> {
        match self {
            Self::None => None,
            Self::Paimon(limits) => Some(limits),
            Self::Iceberg(_) | Self::Delta(_) | Self::Hudi(_) => None,
        }
    }

    fn iceberg(self) -> Option<IcebergCaptureLimits> {
        match self {
            Self::Iceberg(limits) => Some(limits),
            Self::None | Self::Paimon(_) | Self::Delta(_) | Self::Hudi(_) => None,
        }
    }

    fn delta(self) -> Option<DeltaCaptureLimits> {
        match self {
            Self::Delta(limits) => Some(limits),
            Self::None | Self::Paimon(_) | Self::Iceberg(_) | Self::Hudi(_) => None,
        }
    }

    fn hudi(self) -> Option<HudiCaptureLimits> {
        match self {
            Self::Hudi(limits) => Some(limits),
            Self::None | Self::Paimon(_) | Self::Iceberg(_) | Self::Delta(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TableFormatWorkingBytes {
    #[default]
    None,
    Paimon(u64),
}

impl TableFormatWorkingBytes {
    fn paimon(bytes: u64) -> Self {
        if bytes == 0 {
            Self::None
        } else {
            Self::Paimon(bytes)
        }
    }

    fn paimon_or_zero(self) -> u64 {
        match self {
            Self::None => 0,
            Self::Paimon(bytes) => bytes,
        }
    }

    fn checked_add(self, other: Self) -> Result<Self, CaptureFailure> {
        match (self, other) {
            (Self::None, value) | (value, Self::None) => Ok(value),
            (Self::Paimon(left), Self::Paimon(right)) => {
                checked_add(ResourceAxis::PaimonPhysicalWorkingBytes, left, right).map(Self::paimon)
            }
        }
    }

    fn checked_sub(self, other: Self) -> Result<Self, CaptureFailure> {
        match (self, other) {
            (value, Self::None) => Ok(value),
            (Self::Paimon(left), Self::Paimon(right)) => left
                .checked_sub(right)
                .map(Self::paimon)
                .ok_or(CaptureFailure::ArithmeticOverflow {
                    axis: ResourceAxis::PaimonPhysicalWorkingBytes,
                }),
            (Self::None, Self::Paimon(_)) => Err(CaptureFailure::ArithmeticOverflow {
                axis: ResourceAxis::PaimonPhysicalWorkingBytes,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TrackedDelta {
    retained_bytes: u64,
    working_bytes: u64,
    witnessed_subjects: u64,
    provider_paths: u64,
    opaque_handles: u64,
    table_format: TableFormatResourceVector,
    table_format_working: TableFormatWorkingBytes,
}

#[derive(Debug)]
struct RuntimeState {
    checkpoint: CaptureCheckpoint,
    retained: TrackedResources,
    reserved: TrackedResources,
    working_bytes: u64,
    table_format_working: TableFormatWorkingBytes,
    peak_accounted_bytes: u64,
    metadata_source_read_bytes: u64,
    in_flight_blocking_tasks: u32,
    peak_blocking_tasks: u32,
    open_subjects: u32,
    peak_open_subjects: u32,
    outstanding_reservations: u32,
    sealed: bool,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            checkpoint: CaptureCheckpoint {
                phase: CapturePhase::BindingRevision,
                completed_units: 0,
                total_units: None,
            },
            retained: TrackedResources::default(),
            reserved: TrackedResources::default(),
            working_bytes: 0,
            table_format_working: TableFormatWorkingBytes::None,
            peak_accounted_bytes: 0,
            metadata_source_read_bytes: 0,
            in_flight_blocking_tasks: 0,
            peak_blocking_tasks: 0,
            open_subjects: 0,
            peak_open_subjects: 0,
            outstanding_reservations: 0,
            sealed: false,
        }
    }
}

impl CaptureRuntime {
    pub fn new(
        policy_version: impl Into<String>,
        limits: CaptureLimits,
    ) -> Result<Self, CaptureFailure> {
        Self::new_inner(
            policy_version.into(),
            limits,
            TableFormatCaptureLimits::None,
        )
    }

    pub fn new_with_paimon(
        policy_version: impl Into<String>,
        limits: CaptureLimits,
        paimon_limits: PaimonCaptureLimits,
    ) -> Result<Self, CaptureFailure> {
        paimon_limits.validate(&limits)?;
        Self::new_inner(
            policy_version.into(),
            limits,
            TableFormatCaptureLimits::Paimon(paimon_limits),
        )
    }

    pub fn new_with_iceberg(
        policy_version: impl Into<String>,
        limits: CaptureLimits,
        iceberg_limits: IcebergCaptureLimits,
    ) -> Result<Self, CaptureFailure> {
        iceberg_limits.validate(&limits)?;
        Self::new_inner(
            policy_version.into(),
            limits,
            TableFormatCaptureLimits::Iceberg(iceberg_limits),
        )
    }

    pub fn new_with_delta(
        policy_version: impl Into<String>,
        limits: CaptureLimits,
        delta_limits: DeltaCaptureLimits,
    ) -> Result<Self, CaptureFailure> {
        delta_limits.validate(&limits)?;
        Self::new_inner(
            policy_version.into(),
            limits,
            TableFormatCaptureLimits::Delta(delta_limits),
        )
    }

    pub fn new_with_hudi(
        policy_version: impl Into<String>,
        limits: CaptureLimits,
        hudi_limits: HudiCaptureLimits,
    ) -> Result<Self, CaptureFailure> {
        hudi_limits.validate(&limits)?;
        Self::new_inner(
            policy_version.into(),
            limits,
            TableFormatCaptureLimits::Hudi(hudi_limits),
        )
    }

    fn new_inner(
        policy_version: String,
        limits: CaptureLimits,
        table_format_limits: TableFormatCaptureLimits,
    ) -> Result<Self, CaptureFailure> {
        limits.validate()?;
        if policy_version.trim().is_empty() {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "policyVersion must not be empty".to_string(),
            });
        }
        Ok(Self {
            inner: Arc::new(RuntimeInner {
                policy_version: Arc::from(policy_version),
                blocking_tasks: Arc::new(Semaphore::new(limits.max_blocking_tasks as usize)),
                open_subjects: Arc::new(Semaphore::new(limits.max_open_subjects as usize)),
                limits,
                table_format_limits,
                started: Instant::now(),
                cancel_requested: AtomicBool::new(false),
                deadline_exceeded: AtomicBool::new(false),
                state: Mutex::new(RuntimeState::default()),
                changed: Notify::new(),
            }),
        })
    }

    pub fn limits(&self) -> &CaptureLimits {
        &self.inner.limits
    }

    pub fn paimon_limits(&self) -> Option<PaimonCaptureLimits> {
        self.inner.table_format_limits.paimon()
    }

    pub fn iceberg_limits(&self) -> Option<IcebergCaptureLimits> {
        self.inner.table_format_limits.iceberg()
    }

    pub fn delta_limits(&self) -> Option<DeltaCaptureLimits> {
        self.inner.table_format_limits.delta()
    }

    pub fn hudi_limits(&self) -> Option<HudiCaptureLimits> {
        self.inner.table_format_limits.hudi()
    }

    /// Check cancellation and the cooperative deadline without publishing a
    /// progress snapshot or taking the accounting lock on the successful path.
    pub fn check_live(&self) -> Result<(), CaptureFailure> {
        self.ensure_live()
    }

    pub fn checkpoint(&self, checkpoint: CaptureCheckpoint) -> Result<(), CaptureFailure> {
        self.ensure_live()?;
        if let Some(total) = checkpoint.total_units
            && checkpoint.completed_units > total
        {
            return Err(CaptureFailure::InvalidCheckpoint {
                completed_units: checkpoint.completed_units,
                total_units: total,
            });
        }
        let mut state = self.state();
        state.checkpoint = checkpoint;
        drop(state);
        self.inner.changed.notify_waiters();
        Ok(())
    }

    pub fn progress(&self) -> CaptureProgress {
        let state = self.state();
        CaptureProgress {
            phase: if self.inner.cancel_requested.load(Ordering::Acquire) {
                CapturePhase::Canceling
            } else {
                state.checkpoint.phase
            },
            completed_units: state.checkpoint.completed_units,
            total_units: state.checkpoint.total_units,
            cancel_requested: self.inner.cancel_requested.load(Ordering::Acquire),
            deadline_exceeded: self.inner.deadline_exceeded.load(Ordering::Acquire),
            sealed: state.sealed,
            elapsed_millis: duration_millis(self.inner.started.elapsed()),
            retained_bytes: state.retained.retained_bytes,
            reserved_retained_bytes: state.reserved.retained_bytes,
            working_bytes: state.working_bytes,
            accounted_high_water_bytes: state.peak_accounted_bytes,
            metadata_source_read_bytes: state.metadata_source_read_bytes,
            witnessed_subjects: state
                .retained
                .witnessed_subjects
                .saturating_add(state.reserved.witnessed_subjects),
            provider_paths: state
                .retained
                .provider_paths
                .saturating_add(state.reserved.provider_paths),
            opaque_handles: state
                .retained
                .opaque_handles
                .saturating_add(state.reserved.opaque_handles),
            paimon_retained: state.retained.table_format.paimon_or_default(),
            paimon_reserved: state.reserved.table_format.paimon_or_default(),
            paimon_physical_working_bytes: state.table_format_working.paimon_or_zero(),
            in_flight_blocking_tasks: state.in_flight_blocking_tasks,
            open_subjects: state.open_subjects,
            outstanding_reservations: state.outstanding_reservations,
        }
    }

    pub fn reserve(&self, delta: ResourceDelta) -> Result<CaptureReservation, CaptureFailure> {
        let delta = delta.tracked()?;
        self.reserve_delta(delta, true)?;
        Ok(CaptureReservation {
            runtime: self.clone(),
            delta: Some(delta),
        })
    }

    fn reserve_delta(
        &self,
        delta: TrackedDelta,
        add_outstanding_reservation: bool,
    ) -> Result<(), CaptureFailure> {
        self.ensure_live()?;
        let mut state = self.state();
        if state.sealed {
            return Err(CaptureFailure::RuntimeSealed);
        }

        let candidate = add_resources(state.retained, state.reserved)?;
        let candidate = add_delta(candidate, delta)?;
        check_limit(
            ResourceAxis::RetainedBytes,
            candidate.retained_bytes,
            self.inner.limits.retained_bytes,
        )?;
        check_limit(
            ResourceAxis::WitnessedSubjects,
            candidate.witnessed_subjects,
            self.inner.limits.witnessed_subjects,
        )?;
        check_limit(
            ResourceAxis::ProviderPaths,
            candidate.provider_paths,
            self.inner.limits.provider_paths,
        )?;
        check_limit(
            ResourceAxis::OpaqueHandles,
            candidate.opaque_handles,
            self.inner.limits.opaque_handles,
        )?;
        check_table_format_candidate(
            candidate.table_format,
            candidate.retained_bytes,
            self.inner.table_format_limits,
        )?;

        let working_bytes = checked_add(
            ResourceAxis::AccountedHighWaterBytes,
            state.working_bytes,
            delta.working_bytes,
        )?;
        let accounted_bytes = checked_add(
            ResourceAxis::AccountedHighWaterBytes,
            candidate.retained_bytes,
            working_bytes,
        )?;
        check_limit(
            ResourceAxis::AccountedHighWaterBytes,
            accounted_bytes,
            self.inner.limits.accounted_high_water_bytes,
        )?;
        let table_format_working = state
            .table_format_working
            .checked_add(delta.table_format_working)?;
        let paimon_physical_working_bytes = table_format_working.paimon_or_zero();
        if paimon_physical_working_bytes > working_bytes {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "Paimon physical working bytes must be part of common working bytes"
                    .to_string(),
            });
        }
        if let Some(limits) = self.inner.table_format_limits.paimon() {
            check_limit(
                ResourceAxis::PaimonPhysicalWorkingBytes,
                paimon_physical_working_bytes,
                limits.physical_working_bytes,
            )?;
        } else if paimon_physical_working_bytes != 0 {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "Paimon resources require Paimon capture limits".to_string(),
            });
        }
        let outstanding_reservations = if add_outstanding_reservation {
            state.outstanding_reservations.checked_add(1).ok_or(
                CaptureFailure::ArithmeticOverflow {
                    axis: ResourceAxis::AccountedHighWaterBytes,
                },
            )?
        } else {
            state.outstanding_reservations
        };

        state.reserved = add_delta(state.reserved, delta)?;
        state.working_bytes = working_bytes;
        state.table_format_working = table_format_working;
        state.peak_accounted_bytes = state.peak_accounted_bytes.max(accounted_bytes);
        state.outstanding_reservations = outstanding_reservations;
        drop(state);
        self.inner.changed.notify_waiters();
        Ok(())
    }

    pub fn begin_optional_section(
        &self,
        scope: OptionalSectionScope,
    ) -> Result<OptionalCaptureSection, CaptureFailure> {
        self.ensure_live()?;
        let mut state = self.state();
        if state.sealed {
            return Err(CaptureFailure::RuntimeSealed);
        }
        state.outstanding_reservations = state.outstanding_reservations.checked_add(1).ok_or(
            CaptureFailure::ArithmeticOverflow {
                axis: ResourceAxis::AccountedHighWaterBytes,
            },
        )?;
        drop(state);
        self.inner.changed.notify_waiters();
        Ok(OptionalCaptureSection {
            runtime: self.clone(),
            scope,
            delta: Some(TrackedDelta::default()),
        })
    }

    /// Accounts bytes before the corresponding metadata source read begins.
    pub fn charge_metadata_source_read(&self, bytes: u64) -> Result<(), CaptureFailure> {
        self.ensure_live()?;
        let mut state = self.state();
        if state.sealed {
            return Err(CaptureFailure::RuntimeSealed);
        }
        let attempted = checked_add(
            ResourceAxis::MetadataSourceReadBytes,
            state.metadata_source_read_bytes,
            bytes,
        )?;
        check_limit(
            ResourceAxis::MetadataSourceReadBytes,
            attempted,
            self.inner.limits.metadata_source_read_bytes,
        )?;
        state.metadata_source_read_bytes = attempted;
        // Source-byte accounting cannot make a task/subject/reservation drain
        // or release a semaphore. Readers of progress poll the current value;
        // lifecycle notifications remain at cancellation and permit release.
        Ok(())
    }

    /// Settle one previously charged read, returning bytes that a short or
    /// failed read did not deliver. Call exactly once after the read, including
    /// after cancellation; cancellation must not prevent its accounting cleanup.
    /// In-flight reads keep their requested allowance until this settlement.
    pub fn finish_metadata_source_read(
        &self,
        requested: u64,
        delivered: u64,
    ) -> Result<(), CaptureFailure> {
        let unused = requested.checked_sub(delivered).ok_or_else(|| {
            CaptureFailure::InvalidConfiguration {
                message: "metadata read delivered more than its admitted request".to_string(),
            }
        })?;
        if unused == 0 {
            return Ok(());
        }
        let mut state = self.state();
        if state.sealed {
            return Err(CaptureFailure::RuntimeSealed);
        }
        state.metadata_source_read_bytes = state
            .metadata_source_read_bytes
            .checked_sub(unused)
            .ok_or(CaptureFailure::ArithmeticOverflow {
                axis: ResourceAxis::MetadataSourceReadBytes,
            })?;
        Ok(())
    }

    /// Runs blocking decode work under the per-attempt semaphore. A result
    /// produced after cancellation or deadline is discarded.
    pub async fn run_blocking<T, Work>(&self, work: Work) -> Result<T, CaptureFailure>
    where
        T: Send + 'static,
        Work: FnOnce() -> Result<T, String> + Send + 'static,
    {
        let permit = self
            .acquire_permit(Arc::clone(&self.inner.blocking_tasks))
            .await?;
        let guard = ActiveGuard::blocking_task(self.clone())?;
        // The worker owns its permits even if the awaiting future is dropped.
        // A detached blocking decoder must still participate in Open drain.
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let _guard = guard;
            work()
        })
        .await;

        self.ensure_live()?;
        match result {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(message)) => Err(CaptureFailure::WorkerFailed { message }),
            Err(error) => Err(CaptureFailure::WorkerFailed {
                message: error.to_string(),
            }),
        }
    }

    /// Acquires one bounded open-reader/descriptor slot. Dropping the returned
    /// permit participates in cancellation drain.
    pub async fn open_subject(&self) -> Result<OpenSubjectPermit, CaptureFailure> {
        let permit = self
            .acquire_permit(Arc::clone(&self.inner.open_subjects))
            .await?;
        let guard = ActiveGuard::open_subject(self.clone())?;
        Ok(OpenSubjectPermit {
            _permit: permit,
            _guard: guard,
        })
    }

    /// Requests cooperative cancellation. Accounting seal is deliberately not
    /// the Session Publication Point: core may still accept cancellation after
    /// the final retained audit and before its atomic publication claim.
    /// Returns true only for the first request.
    pub fn request_cancel(&self) -> bool {
        let first = !self.inner.cancel_requested.swap(true, Ordering::AcqRel);
        self.inner.changed.notify_waiters();
        first
    }

    /// Requests cancellation and waits until workers, open subjects, and
    /// transactional reservations have all drained.
    pub async fn cancel_and_drain(&self) -> CaptureProgress {
        self.request_cancel();
        loop {
            let changed = self.inner.changed.notified();
            if self.is_drained() {
                return self.progress();
            }
            changed.await;
        }
    }

    /// Seals common accounting only after the format module independently
    /// remeasures its normalized final arena.
    pub fn seal(&self, measured: RetainedAudit) -> Result<RetainedAccount, CaptureFailure> {
        self.seal_with_table_format(measured, TableFormatResourceVector::None)
    }

    /// Seals common and Paimon-namespaced accounting after both owning arenas
    /// independently remeasure their final retained representation.
    pub fn seal_with_paimon(
        &self,
        measured: RetainedAudit,
        measured_paimon: PaimonResourceVector,
    ) -> Result<RetainedAccount, CaptureFailure> {
        self.seal_with_table_format(measured, TableFormatResourceVector::paimon(measured_paimon))
    }

    pub fn seal_with_iceberg(
        &self,
        measured: RetainedAudit,
        measured_iceberg: IcebergResourceVector,
    ) -> Result<RetainedAccount, CaptureFailure> {
        self.seal_with_table_format(
            measured,
            TableFormatResourceVector::iceberg(measured_iceberg),
        )
    }

    pub fn seal_with_delta(
        &self,
        measured: RetainedAudit,
        measured_delta: DeltaResourceVector,
    ) -> Result<RetainedAccount, CaptureFailure> {
        self.seal_with_table_format(measured, TableFormatResourceVector::delta(measured_delta))
    }

    pub fn seal_with_hudi(
        &self,
        measured: RetainedAudit,
        measured_hudi: HudiResourceVector,
    ) -> Result<RetainedAccount, CaptureFailure> {
        self.seal_with_table_format(measured, TableFormatResourceVector::hudi(measured_hudi))
    }

    fn seal_with_table_format(
        &self,
        measured: RetainedAudit,
        measured_table_format: TableFormatResourceVector,
    ) -> Result<RetainedAccount, CaptureFailure> {
        self.ensure_live()?;
        let mut state = self.state();
        if state.sealed {
            return Err(CaptureFailure::RuntimeSealed);
        }
        if state.in_flight_blocking_tasks != 0
            || state.open_subjects != 0
            || state.outstanding_reservations != 0
            || state.working_bytes != 0
            || state.table_format_working != TableFormatWorkingBytes::None
        {
            return Err(CaptureFailure::NotDrained {
                in_flight_blocking_tasks: state.in_flight_blocking_tasks,
                open_subjects: state.open_subjects,
                outstanding_reservations: state.outstanding_reservations,
                working_bytes: state.working_bytes,
            });
        }
        let expected = state.retained.audit();
        let expected_table_format = state.retained.table_format_audit();
        if expected != measured {
            return Err(CaptureFailure::RetainedAuditMismatch { expected, measured });
        }
        if expected_table_format != measured_table_format {
            return Err(table_format_retained_audit_mismatch(
                expected_table_format,
                measured_table_format,
            ));
        }
        let measured_paimon = measured_table_format.paimon_or_default();
        let measured_iceberg = measured_table_format.iceberg_or_default();
        let measured_delta = measured_table_format.delta_or_default();
        let measured_hudi = measured_table_format.hudi_or_default();
        state.sealed = true;
        let account = RetainedAccount {
            policy_version: self.inner.policy_version.to_string(),
            retained: measured,
            paimon_retained: measured_paimon,
            iceberg_retained: measured_iceberg,
            delta_retained: measured_delta,
            hudi_retained: measured_hudi,
            peak_accounted_bytes: state.peak_accounted_bytes,
            metadata_source_read_bytes: state.metadata_source_read_bytes,
            peak_blocking_tasks: state.peak_blocking_tasks,
            peak_open_subjects: state.peak_open_subjects,
            elapsed_millis: duration_millis(self.inner.started.elapsed()),
        };
        drop(state);
        self.inner.changed.notify_waiters();
        Ok(account)
    }

    fn ensure_live(&self) -> Result<(), CaptureFailure> {
        if self.inner.cancel_requested.load(Ordering::Acquire) {
            return Err(CaptureFailure::Canceled);
        }
        if self.inner.deadline_exceeded.load(Ordering::Acquire) {
            return Err(CaptureFailure::DeadlineExceeded {
                limit_millis: self.inner.limits.deadline_millis,
            });
        }
        if self.inner.started.elapsed() >= self.inner.limits.deadline() {
            self.inner.deadline_exceeded.store(true, Ordering::Release);
            self.inner.changed.notify_waiters();
            if self.inner.cancel_requested.load(Ordering::Acquire) {
                Err(CaptureFailure::Canceled)
            } else {
                Err(CaptureFailure::DeadlineExceeded {
                    limit_millis: self.inner.limits.deadline_millis,
                })
            }
        } else {
            Ok(())
        }
    }

    async fn acquire_permit(
        &self,
        semaphore: Arc<Semaphore>,
    ) -> Result<OwnedSemaphorePermit, CaptureFailure> {
        loop {
            let changed = self.inner.changed.notified();
            self.ensure_live()?;
            let elapsed = self.inner.started.elapsed();
            let remaining = self.inner.limits.deadline().saturating_sub(elapsed);
            tokio::select! {
                biased;
                _ = changed => continue,
                _ = tokio::time::sleep(remaining) => {
                    self.inner.deadline_exceeded.store(true, Ordering::Release);
                    self.inner.changed.notify_waiters();
                    self.ensure_live()?;
                    unreachable!("deadline transition must fail liveness")
                }
                permit = Arc::clone(&semaphore).acquire_owned() => {
                    let permit = permit.map_err(|error| CaptureFailure::WorkerFailed {
                        message: format!("capture semaphore closed: {error}"),
                    })?;
                    self.ensure_live()?;
                    return Ok(permit);
                }
            }
        }
    }

    fn is_drained(&self) -> bool {
        let state = self.state();
        state.in_flight_blocking_tasks == 0
            && state.open_subjects == 0
            && state.outstanding_reservations == 0
            && state.working_bytes == 0
    }

    fn state(&self) -> MutexGuard<'_, RuntimeState> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Transactional reservation. Dropping without commit rolls back every charge.
#[must_use = "dropping a capture reservation rolls it back"]
pub struct CaptureReservation {
    runtime: CaptureRuntime,
    delta: Option<TrackedDelta>,
}

impl CaptureReservation {
    pub fn commit(mut self) -> Result<(), CaptureFailure> {
        self.runtime.ensure_live()?;
        let delta = self
            .delta
            .take()
            .expect("a capture reservation can be resolved only once");
        let mut state = self.runtime.state();
        if state.sealed {
            self.delta = Some(delta);
            return Err(CaptureFailure::RuntimeSealed);
        }
        subtract_delta(&mut state.reserved, delta);
        state.retained = add_delta(state.retained, delta)
            .expect("committing an already-accounted reservation cannot overflow");
        release_working(&mut state, delta);
        state.outstanding_reservations = state
            .outstanding_reservations
            .checked_sub(1)
            .expect("reservation count must remain accounted");
        drop(state);
        self.runtime.inner.changed.notify_waiters();
        Ok(())
    }
}

impl Drop for CaptureReservation {
    fn drop(&mut self) {
        let Some(delta) = self.delta.take() else {
            return;
        };
        let mut state = self.runtime.state();
        subtract_delta(&mut state.reserved, delta);
        release_working(&mut state, delta);
        state.outstanding_reservations = state
            .outstanding_reservations
            .checked_sub(1)
            .expect("reservation count must remain accounted");
        drop(state);
        self.runtime.inner.changed.notify_waiters();
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionalSectionAccount {
    pub scope: OptionalSectionScope,
    pub retained: RetainedAudit,
    pub paimon_retained: PaimonResourceVector,
}

/// One all-or-nothing optional Open section. Reservations may be accumulated
/// before source-controlled allocations. Dropping the section rolls every one
/// of them back; committing compares an independently remeasured final audit
/// and makes the complete section retained atomically.
#[must_use = "dropping an optional capture section rolls it back"]
pub struct OptionalCaptureSection {
    runtime: CaptureRuntime,
    scope: OptionalSectionScope,
    delta: Option<TrackedDelta>,
}

/// A fully validated optional representation transaction. The original
/// reservation remains rollback-owned by this handle until [`Self::commit`].
/// Commit has no fallible external work: every check belongs to prepare.
#[must_use = "dropping a prepared optional capture section rolls it back"]
pub struct PreparedOptionalCaptureSection {
    runtime: CaptureRuntime,
    scope: OptionalSectionScope,
    reserved: Option<TrackedDelta>,
    committed: TrackedDelta,
    account: OptionalSectionAccount,
}

impl OptionalCaptureSection {
    pub fn reserve(&mut self, delta: ResourceDelta) -> Result<(), CaptureFailure> {
        let delta = delta.tracked()?;
        validate_optional_scope(self.scope, delta.table_format)?;
        let accumulated = add_resource_deltas(
            self.delta
                .expect("an optional capture section can be resolved only once"),
            delta,
        )?;
        self.runtime.reserve_delta(delta, false)?;
        self.delta = Some(accumulated);
        Ok(())
    }

    pub fn prepare(
        self,
        measured: RetainedAudit,
        measured_paimon: PaimonResourceVector,
    ) -> Result<PreparedOptionalCaptureSection, CaptureFailure> {
        self.runtime.ensure_live()?;
        let delta = self
            .delta
            .expect("an optional capture section can be resolved only once");
        let expected = retained_audit_from_delta(delta);
        if expected != measured {
            return Err(CaptureFailure::RetainedAuditMismatch { expected, measured });
        }
        let measured_table_format = TableFormatResourceVector::paimon(measured_paimon);
        if delta.table_format != measured_table_format {
            return Err(CaptureFailure::PaimonRetainedAuditMismatch {
                expected: Box::new(delta.table_format.paimon_or_default()),
                measured: Box::new(measured_paimon),
            });
        }
        let committed = resource_delta_from_audit(measured, measured_paimon);
        self.prepare_candidate(committed, measured, measured_paimon)
    }

    pub fn commit(
        self,
        measured: RetainedAudit,
        measured_paimon: PaimonResourceVector,
    ) -> Result<OptionalSectionAccount, CaptureFailure> {
        self.prepare(measured, measured_paimon)
            .map(PreparedOptionalCaptureSection::commit)
    }

    /// Commits an independently remeasured candidate that fits inside a
    /// conservative reservation made before allocation. The unused portion is
    /// released atomically with the commit; no unmeasured byte or count enters
    /// the retained account.
    pub fn prepare_within_reservation(
        self,
        measured: RetainedAudit,
        measured_paimon: PaimonResourceVector,
    ) -> Result<PreparedOptionalCaptureSection, CaptureFailure> {
        self.runtime.ensure_live()?;
        let reserved = self
            .delta
            .expect("an optional capture section can be resolved only once");
        let committed = resource_delta_from_audit(measured, measured_paimon);
        ensure_delta_fits_reservation(committed, reserved)?;
        validate_optional_scope(
            self.scope,
            TableFormatResourceVector::paimon(measured_paimon),
        )?;
        self.prepare_candidate(committed, measured, measured_paimon)
    }

    pub fn commit_within_reservation(
        self,
        measured: RetainedAudit,
        measured_paimon: PaimonResourceVector,
    ) -> Result<OptionalSectionAccount, CaptureFailure> {
        self.prepare_within_reservation(measured, measured_paimon)
            .map(PreparedOptionalCaptureSection::commit)
    }

    fn prepare_candidate(
        mut self,
        committed: TrackedDelta,
        measured: RetainedAudit,
        measured_paimon: PaimonResourceVector,
    ) -> Result<PreparedOptionalCaptureSection, CaptureFailure> {
        self.runtime.ensure_live()?;
        let state = self.runtime.state();
        if state.sealed {
            return Err(CaptureFailure::RuntimeSealed);
        }
        drop(state);
        let reserved = self
            .delta
            .take()
            .expect("an optional capture section can be resolved only once");
        Ok(PreparedOptionalCaptureSection {
            runtime: self.runtime.clone(),
            scope: self.scope,
            reserved: Some(reserved),
            committed,
            account: OptionalSectionAccount {
                scope: self.scope,
                retained: measured,
                paimon_retained: measured_paimon,
            },
        })
    }
}

impl PreparedOptionalCaptureSection {
    pub fn commit(mut self) -> OptionalSectionAccount {
        let reserved = self
            .reserved
            .take()
            .expect("a prepared optional section can commit only once");
        let mut state = self.runtime.state();
        assert!(
            !state.sealed,
            "an outstanding prepared reservation prevents runtime seal"
        );
        subtract_delta(&mut state.reserved, reserved);
        state.retained = add_delta(state.retained, self.committed)
            .expect("a prepared measured subset cannot overflow at commit");
        release_working(&mut state, reserved);
        state.outstanding_reservations = state
            .outstanding_reservations
            .checked_sub(1)
            .expect("prepared optional section count must remain accounted");
        drop(state);
        self.runtime.inner.changed.notify_waiters();
        self.account.clone()
    }

    pub fn scope(&self) -> OptionalSectionScope {
        self.scope
    }
}

impl Drop for PreparedOptionalCaptureSection {
    fn drop(&mut self) {
        let Some(reserved) = self.reserved.take() else {
            return;
        };
        let mut state = self.runtime.state();
        subtract_delta(&mut state.reserved, reserved);
        release_working(&mut state, reserved);
        state.outstanding_reservations = state
            .outstanding_reservations
            .checked_sub(1)
            .expect("prepared optional section count must remain accounted");
        drop(state);
        self.runtime.inner.changed.notify_waiters();
    }
}

fn resource_delta_from_audit(
    measured: RetainedAudit,
    measured_paimon: PaimonResourceVector,
) -> TrackedDelta {
    ResourceDelta::default()
        .retained_bytes(measured.retained_bytes)
        .witnessed_subjects(measured.witnessed_subjects)
        .provider_paths(measured.provider_paths)
        .opaque_handles(measured.opaque_handles)
        .paimon(measured_paimon)
        .tracked()
        .expect("a Paimon audit cannot mix table-format resource kinds")
}

fn ensure_delta_fits_reservation(
    measured: TrackedDelta,
    reserved: TrackedDelta,
) -> Result<(), CaptureFailure> {
    for (axis, attempted, limit) in [
        (
            ResourceAxis::RetainedBytes,
            measured.retained_bytes,
            reserved.retained_bytes,
        ),
        (
            ResourceAxis::WitnessedSubjects,
            measured.witnessed_subjects,
            reserved.witnessed_subjects,
        ),
        (
            ResourceAxis::ProviderPaths,
            measured.provider_paths,
            reserved.provider_paths,
        ),
        (
            ResourceAxis::OpaqueHandles,
            measured.opaque_handles,
            reserved.opaque_handles,
        ),
        (
            ResourceAxis::AccountedHighWaterBytes,
            measured.working_bytes,
            reserved.working_bytes,
        ),
        (
            ResourceAxis::PaimonPhysicalWorkingBytes,
            measured.table_format_working.paimon_or_zero(),
            reserved.table_format_working.paimon_or_zero(),
        ),
    ] {
        if attempted > limit {
            return Err(CaptureFailure::LimitExceeded {
                axis,
                limit,
                attempted,
            });
        }
    }
    if let Some((axis, attempted, limit)) =
        measured.table_format.first_exceeded(reserved.table_format)
    {
        let axis = match axis {
            TableFormatResourceAxis::Paimon(axis) => ResourceAxis::Paimon { axis },
            TableFormatResourceAxis::Iceberg(axis) => ResourceAxis::Iceberg { axis },
            TableFormatResourceAxis::Delta(axis) => ResourceAxis::Delta { axis },
            TableFormatResourceAxis::Hudi(axis) => ResourceAxis::Hudi { axis },
        };
        return Err(CaptureFailure::LimitExceeded {
            axis,
            limit,
            attempted,
        });
    }
    Ok(())
}

fn validate_optional_scope(
    scope: OptionalSectionScope,
    table_format: TableFormatResourceVector,
) -> Result<(), CaptureFailure> {
    let resources = match table_format {
        TableFormatResourceVector::None => PaimonResourceVector::default(),
        TableFormatResourceVector::Paimon(resources) => resources,
        TableFormatResourceVector::Iceberg(_) => {
            return Err(CaptureFailure::TableFormatKindMismatch);
        }
        TableFormatResourceVector::Delta(_) => {
            return Err(CaptureFailure::TableFormatKindMismatch);
        }
        TableFormatResourceVector::Hudi(_) => {
            return Err(CaptureFailure::TableFormatKindMismatch);
        }
    };
    let allowed = match scope {
        OptionalSectionScope::PaimonCurrentRevision => PaimonResourceVector {
            current_revision_retained_bytes: resources.current_revision_retained_bytes,
            data_file_identity_references: resources.data_file_identity_references,
            partition_identities: resources.partition_identities,
            bucket_coordinates: resources.bucket_coordinates,
            index_entry_occurrences: resources.index_entry_occurrences,
            deletion_vector_declarations: resources.deletion_vector_declarations,
            artifact_references: resources.artifact_references,
            ..PaimonResourceVector::default()
        },
        OptionalSectionScope::PaimonHistory => PaimonResourceVector {
            history_retained_bytes: resources.history_retained_bytes,
            history_raw_root_bytes: resources.history_raw_root_bytes,
            history_branches: resources.history_branches,
            history_snapshots: resources.history_snapshots,
            history_schemas: resources.history_schemas,
            history_tags: resources.history_tags,
            history_gap_intervals: resources.history_gap_intervals,
            history_selector_references: resources.history_selector_references,
            remote_closure_retained_bytes: resources.remote_closure_retained_bytes,
            positive_object_revisions: resources.positive_object_revisions,
            negative_observations: resources.negative_observations,
            closure_members: resources.closure_members,
            ..PaimonResourceVector::default()
        },
        OptionalSectionScope::PaimonPhysicalStructure => PaimonResourceVector {
            remote_closure_retained_bytes: resources.remote_closure_retained_bytes,
            positive_object_revisions: resources.positive_object_revisions,
            negative_observations: resources.negative_observations,
            closure_members: resources.closure_members,
            physical_structure_retained_bytes: resources.physical_structure_retained_bytes,
            orc_normalized_records: resources.orc_normalized_records,
            avro_blocks: resources.avro_blocks,
            ..PaimonResourceVector::default()
        },
    };
    if allowed != resources {
        return Err(CaptureFailure::InvalidConfiguration {
            message: format!("resources do not belong to optional section {scope:?}"),
        });
    }
    Ok(())
}

impl Drop for OptionalCaptureSection {
    fn drop(&mut self) {
        let Some(delta) = self.delta.take() else {
            return;
        };
        let mut state = self.runtime.state();
        subtract_delta(&mut state.reserved, delta);
        release_working(&mut state, delta);
        state.outstanding_reservations = state
            .outstanding_reservations
            .checked_sub(1)
            .expect("optional section reservation count must remain accounted");
        drop(state);
        self.runtime.inner.changed.notify_waiters();
    }
}

/// RAII proof that one open source subject is covered by the runtime limits.
pub struct OpenSubjectPermit {
    _permit: OwnedSemaphorePermit,
    _guard: ActiveGuard,
}

enum ActiveKind {
    BlockingTask,
    OpenSubject,
}

struct ActiveGuard {
    runtime: CaptureRuntime,
    kind: ActiveKind,
}

impl ActiveGuard {
    fn blocking_task(runtime: CaptureRuntime) -> Result<Self, CaptureFailure> {
        runtime.ensure_live()?;
        {
            let mut state = runtime.state();
            if state.sealed {
                return Err(CaptureFailure::RuntimeSealed);
            }
            state.in_flight_blocking_tasks = state.in_flight_blocking_tasks.checked_add(1).ok_or(
                CaptureFailure::ArithmeticOverflow {
                    axis: ResourceAxis::AccountedHighWaterBytes,
                },
            )?;
            state.peak_blocking_tasks = state
                .peak_blocking_tasks
                .max(state.in_flight_blocking_tasks);
        }
        runtime.inner.changed.notify_waiters();
        Ok(Self {
            runtime,
            kind: ActiveKind::BlockingTask,
        })
    }

    fn open_subject(runtime: CaptureRuntime) -> Result<Self, CaptureFailure> {
        runtime.ensure_live()?;
        {
            let mut state = runtime.state();
            if state.sealed {
                return Err(CaptureFailure::RuntimeSealed);
            }
            state.open_subjects =
                state
                    .open_subjects
                    .checked_add(1)
                    .ok_or(CaptureFailure::ArithmeticOverflow {
                        axis: ResourceAxis::AccountedHighWaterBytes,
                    })?;
            state.peak_open_subjects = state.peak_open_subjects.max(state.open_subjects);
        }
        runtime.inner.changed.notify_waiters();
        Ok(Self {
            runtime,
            kind: ActiveKind::OpenSubject,
        })
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        let mut state = self.runtime.state();
        match self.kind {
            ActiveKind::BlockingTask => {
                state.in_flight_blocking_tasks = state
                    .in_flight_blocking_tasks
                    .checked_sub(1)
                    .expect("blocking task count must remain accounted");
            }
            ActiveKind::OpenSubject => {
                state.open_subjects = state
                    .open_subjects
                    .checked_sub(1)
                    .expect("open subject count must remain accounted");
            }
        }
        drop(state);
        self.runtime.inner.changed.notify_waiters();
    }
}

fn add_resources(
    left: TrackedResources,
    right: TrackedResources,
) -> Result<TrackedResources, CaptureFailure> {
    Ok(TrackedResources {
        retained_bytes: checked_add(
            ResourceAxis::RetainedBytes,
            left.retained_bytes,
            right.retained_bytes,
        )?,
        witnessed_subjects: checked_add(
            ResourceAxis::WitnessedSubjects,
            left.witnessed_subjects,
            right.witnessed_subjects,
        )?,
        provider_paths: checked_add(
            ResourceAxis::ProviderPaths,
            left.provider_paths,
            right.provider_paths,
        )?,
        opaque_handles: checked_add(
            ResourceAxis::OpaqueHandles,
            left.opaque_handles,
            right.opaque_handles,
        )?,
        table_format: left
            .table_format
            .checked_add(right.table_format)
            .map_err(table_format_arithmetic_failure)?,
    })
}

fn add_delta(
    resources: TrackedResources,
    delta: TrackedDelta,
) -> Result<TrackedResources, CaptureFailure> {
    add_resources(
        resources,
        TrackedResources {
            retained_bytes: delta.retained_bytes,
            witnessed_subjects: delta.witnessed_subjects,
            provider_paths: delta.provider_paths,
            opaque_handles: delta.opaque_handles,
            table_format: delta.table_format,
        },
    )
}

fn add_resource_deltas(
    left: TrackedDelta,
    right: TrackedDelta,
) -> Result<TrackedDelta, CaptureFailure> {
    Ok(TrackedDelta {
        retained_bytes: checked_add(
            ResourceAxis::RetainedBytes,
            left.retained_bytes,
            right.retained_bytes,
        )?,
        working_bytes: checked_add(
            ResourceAxis::AccountedHighWaterBytes,
            left.working_bytes,
            right.working_bytes,
        )?,
        witnessed_subjects: checked_add(
            ResourceAxis::WitnessedSubjects,
            left.witnessed_subjects,
            right.witnessed_subjects,
        )?,
        provider_paths: checked_add(
            ResourceAxis::ProviderPaths,
            left.provider_paths,
            right.provider_paths,
        )?,
        opaque_handles: checked_add(
            ResourceAxis::OpaqueHandles,
            left.opaque_handles,
            right.opaque_handles,
        )?,
        table_format: left
            .table_format
            .checked_add(right.table_format)
            .map_err(table_format_arithmetic_failure)?,
        table_format_working: left
            .table_format_working
            .checked_add(right.table_format_working)?,
    })
}

fn retained_audit_from_delta(delta: TrackedDelta) -> RetainedAudit {
    RetainedAudit {
        retained_bytes: delta.retained_bytes,
        witnessed_subjects: delta.witnessed_subjects,
        provider_paths: delta.provider_paths,
        opaque_handles: delta.opaque_handles,
    }
}

fn release_working(state: &mut RuntimeState, delta: TrackedDelta) {
    state.working_bytes = state
        .working_bytes
        .checked_sub(delta.working_bytes)
        .expect("reservation working bytes must remain accounted");
    state.table_format_working = state
        .table_format_working
        .checked_sub(delta.table_format_working)
        .expect("reservation table-format working bytes must remain accounted");
}

fn subtract_delta(resources: &mut TrackedResources, delta: TrackedDelta) {
    resources.retained_bytes = resources
        .retained_bytes
        .checked_sub(delta.retained_bytes)
        .expect("reserved retained bytes must remain accounted");
    resources.witnessed_subjects = resources
        .witnessed_subjects
        .checked_sub(delta.witnessed_subjects)
        .expect("reserved witness count must remain accounted");
    resources.provider_paths = resources
        .provider_paths
        .checked_sub(delta.provider_paths)
        .expect("reserved provider path count must remain accounted");
    resources.opaque_handles = resources
        .opaque_handles
        .checked_sub(delta.opaque_handles)
        .expect("reserved opaque handle count must remain accounted");
    resources.table_format = resources
        .table_format
        .checked_sub(delta.table_format)
        .expect("reserved table-format resources must remain accounted");
}

fn table_format_arithmetic_failure(error: TableFormatResourceError) -> CaptureFailure {
    match error {
        TableFormatResourceError::Paimon { axis } => CaptureFailure::ArithmeticOverflow {
            axis: ResourceAxis::Paimon { axis },
        },
        TableFormatResourceError::Iceberg { axis } => CaptureFailure::ArithmeticOverflow {
            axis: ResourceAxis::Iceberg { axis },
        },
        TableFormatResourceError::Delta { axis } => CaptureFailure::ArithmeticOverflow {
            axis: ResourceAxis::Delta { axis },
        },
        TableFormatResourceError::Hudi { axis } => CaptureFailure::ArithmeticOverflow {
            axis: ResourceAxis::Hudi { axis },
        },
        TableFormatResourceError::MixedFormats => CaptureFailure::TableFormatKindMismatch,
    }
}

fn table_format_retained_audit_mismatch(
    expected: TableFormatResourceVector,
    measured: TableFormatResourceVector,
) -> CaptureFailure {
    match (expected, measured) {
        (
            TableFormatResourceVector::None | TableFormatResourceVector::Paimon(_),
            TableFormatResourceVector::None | TableFormatResourceVector::Paimon(_),
        ) => CaptureFailure::PaimonRetainedAuditMismatch {
            expected: Box::new(expected.paimon_or_default()),
            measured: Box::new(measured.paimon_or_default()),
        },
        (
            TableFormatResourceVector::None | TableFormatResourceVector::Iceberg(_),
            TableFormatResourceVector::None | TableFormatResourceVector::Iceberg(_),
        ) => CaptureFailure::IcebergRetainedAuditMismatch {
            expected: Box::new(expected.iceberg_or_default()),
            measured: Box::new(measured.iceberg_or_default()),
        },
        (
            TableFormatResourceVector::None | TableFormatResourceVector::Delta(_),
            TableFormatResourceVector::None | TableFormatResourceVector::Delta(_),
        ) => CaptureFailure::DeltaRetainedAuditMismatch {
            expected: Box::new(expected.delta_or_default()),
            measured: Box::new(measured.delta_or_default()),
        },
        (
            TableFormatResourceVector::None | TableFormatResourceVector::Hudi(_),
            TableFormatResourceVector::None | TableFormatResourceVector::Hudi(_),
        ) => CaptureFailure::HudiRetainedAuditMismatch {
            expected: Box::new(expected.hudi_or_default()),
            measured: Box::new(measured.hudi_or_default()),
        },
        _ => CaptureFailure::TableFormatKindMismatch,
    }
}

fn checked_add(axis: ResourceAxis, left: u64, right: u64) -> Result<u64, CaptureFailure> {
    left.checked_add(right)
        .ok_or(CaptureFailure::ArithmeticOverflow { axis })
}

fn check_limit(axis: ResourceAxis, attempted: u64, limit: u64) -> Result<(), CaptureFailure> {
    if attempted > limit {
        Err(CaptureFailure::LimitExceeded {
            axis,
            limit,
            attempted,
        })
    } else {
        Ok(())
    }
}

fn check_table_format_candidate(
    candidate: TableFormatResourceVector,
    common_retained_bytes: u64,
    limits: TableFormatCaptureLimits,
) -> Result<(), CaptureFailure> {
    match (candidate, limits) {
        (TableFormatResourceVector::None, _) => Ok(()),
        (
            TableFormatResourceVector::Paimon(candidate),
            TableFormatCaptureLimits::Paimon(limits),
        ) => check_paimon_candidate(candidate, common_retained_bytes, Some(limits)),
        (TableFormatResourceVector::Paimon(candidate), TableFormatCaptureLimits::None) => {
            check_paimon_candidate(candidate, common_retained_bytes, None)
        }
        (
            TableFormatResourceVector::Iceberg(candidate),
            TableFormatCaptureLimits::Iceberg(limits),
        ) => check_iceberg_candidate(candidate, common_retained_bytes, Some(limits)),
        (TableFormatResourceVector::Iceberg(candidate), TableFormatCaptureLimits::None) => {
            check_iceberg_candidate(candidate, common_retained_bytes, None)
        }
        (TableFormatResourceVector::Delta(candidate), TableFormatCaptureLimits::Delta(limits)) => {
            check_delta_candidate(candidate, common_retained_bytes, Some(limits))
        }
        (TableFormatResourceVector::Delta(candidate), TableFormatCaptureLimits::None) => {
            check_delta_candidate(candidate, common_retained_bytes, None)
        }
        (TableFormatResourceVector::Hudi(candidate), TableFormatCaptureLimits::Hudi(limits)) => {
            check_hudi_candidate(candidate, common_retained_bytes, Some(limits))
        }
        (TableFormatResourceVector::Hudi(candidate), TableFormatCaptureLimits::None) => {
            check_hudi_candidate(candidate, common_retained_bytes, None)
        }
        _ => Err(CaptureFailure::TableFormatKindMismatch),
    }
}

fn check_hudi_candidate(
    candidate: HudiResourceVector,
    common_retained_bytes: u64,
    limits: Option<HudiCaptureLimits>,
) -> Result<(), CaptureFailure> {
    if candidate == HudiResourceVector::default() {
        return Ok(());
    }
    let limits = limits.ok_or_else(|| CaptureFailure::InvalidConfiguration {
        message: "Hudi resources require Hudi capture limits".to_owned(),
    })?;
    if let Some((axis, attempted, limit)) = candidate.first_exceeded(limits.retained) {
        return Err(CaptureFailure::LimitExceeded {
            axis: ResourceAxis::Hudi { axis },
            limit,
            attempted,
        });
    }
    if candidate.retained_bytes > common_retained_bytes {
        return Err(CaptureFailure::InvalidConfiguration {
            message: "Hudi retained bytes must be part of common retained bytes".to_owned(),
        });
    }
    if candidate
        .positive_object_revisions
        .checked_add(candidate.negative_observations)
        != Some(candidate.closure_members)
    {
        return Err(CaptureFailure::InvalidConfiguration {
            message: "Hudi positive and negative observations must equal closure members"
                .to_owned(),
        });
    }
    if candidate
        .retained_bytes
        .checked_add(candidate.remote_closure_retained_bytes)
        .is_none_or(|bytes| bytes > common_retained_bytes)
    {
        return Err(CaptureFailure::InvalidConfiguration {
            message: "Hudi namespaced retained bytes exceed common retained bytes".to_owned(),
        });
    }
    Ok(())
}

fn check_delta_candidate(
    candidate: DeltaResourceVector,
    common_retained_bytes: u64,
    limits: Option<DeltaCaptureLimits>,
) -> Result<(), CaptureFailure> {
    if candidate == DeltaResourceVector::default() {
        return Ok(());
    }
    let limits = limits.ok_or_else(|| CaptureFailure::InvalidConfiguration {
        message: "Delta resources require Delta capture limits".to_owned(),
    })?;
    if let Some((axis, attempted, limit)) = candidate.first_exceeded(limits.retained) {
        return Err(CaptureFailure::LimitExceeded {
            axis: ResourceAxis::Delta { axis },
            limit,
            attempted,
        });
    }
    if candidate.retained_bytes > common_retained_bytes {
        return Err(CaptureFailure::InvalidConfiguration {
            message: "Delta retained bytes must be part of common retained bytes".to_owned(),
        });
    }
    Ok(())
}

fn check_iceberg_candidate(
    candidate: IcebergResourceVector,
    common_retained_bytes: u64,
    limits: Option<IcebergCaptureLimits>,
) -> Result<(), CaptureFailure> {
    if candidate == IcebergResourceVector::default() {
        return Ok(());
    }
    let limits = limits.ok_or_else(|| CaptureFailure::InvalidConfiguration {
        message: "Iceberg resources require Iceberg capture limits".to_owned(),
    })?;
    if let Some((axis, attempted, limit)) = candidate.first_exceeded(limits.retained) {
        return Err(CaptureFailure::LimitExceeded {
            axis: ResourceAxis::Iceberg { axis },
            limit,
            attempted,
        });
    }
    let raw_bytes = candidate
        .metadata_bytes
        .checked_add(candidate.manifest_list_bytes)
        .and_then(|value| value.checked_add(candidate.manifest_bytes))
        .ok_or(CaptureFailure::ArithmeticOverflow {
            axis: ResourceAxis::Iceberg {
                axis: IcebergResourceAxis::ManifestBytes,
            },
        })?;
    if raw_bytes > common_retained_bytes {
        return Err(CaptureFailure::InvalidConfiguration {
            message: "Iceberg retained raw bytes exceed common retained bytes".to_owned(),
        });
    }
    if candidate.remote_closure_retained_bytes > common_retained_bytes {
        return Err(CaptureFailure::InvalidConfiguration {
            message: "Iceberg remote closure retained bytes exceed common retained bytes"
                .to_owned(),
        });
    }
    Ok(())
}

fn check_paimon_candidate(
    candidate: PaimonResourceVector,
    common_retained_bytes: u64,
    limits: Option<PaimonCaptureLimits>,
) -> Result<(), CaptureFailure> {
    if candidate == PaimonResourceVector::default() {
        return Ok(());
    }
    let limits = limits.ok_or_else(|| CaptureFailure::InvalidConfiguration {
        message: "Paimon resources require Paimon capture limits".to_string(),
    })?;
    if let Some((axis, attempted, limit)) = candidate.first_exceeded(limits.retained) {
        return Err(CaptureFailure::LimitExceeded {
            axis: ResourceAxis::Paimon { axis },
            limit,
            attempted,
        });
    }
    let closure_members = candidate
        .positive_object_revisions
        .checked_add(candidate.negative_observations)
        .ok_or(CaptureFailure::ArithmeticOverflow {
            axis: ResourceAxis::Paimon {
                axis: PaimonResourceAxis::ClosureMembers,
            },
        })?;
    if closure_members != candidate.closure_members {
        return Err(CaptureFailure::InvalidConfiguration {
            message:
                "Paimon positive and negative closure counts must equal combined closure members"
                    .to_string(),
        });
    }
    let namespaced_retained = candidate
        .current_revision_retained_bytes
        .checked_add(candidate.history_retained_bytes)
        .and_then(|value| value.checked_add(candidate.remote_closure_retained_bytes))
        .and_then(|value| value.checked_add(candidate.physical_structure_retained_bytes))
        .ok_or(CaptureFailure::ArithmeticOverflow {
            axis: ResourceAxis::RetainedBytes,
        })?;
    if namespaced_retained > common_retained_bytes {
        return Err(CaptureFailure::InvalidConfiguration {
            message: "Paimon namespaced retained bytes must be part of common retained bytes"
                .to_string(),
        });
    }
    Ok(())
}

fn duration_millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };

    use serde_json::json;

    use super::*;

    fn limits() -> CaptureLimits {
        CaptureLimits {
            retained_bytes: 100,
            accounted_high_water_bytes: 150,
            metadata_source_read_bytes: 200,
            witnessed_subjects: 10,
            provider_paths: 10,
            opaque_handles: 10,
            deadline_millis: 2_000,
            max_blocking_tasks: 2,
            max_open_subjects: 2,
        }
    }

    fn runtime() -> CaptureRuntime {
        CaptureRuntime::new("test-v1", limits()).expect("valid runtime")
    }

    #[tokio::test]
    async fn abandoned_blocking_waiter_keeps_work_in_the_cancellation_drain() {
        let runtime = runtime();
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let worker = {
            let runtime = runtime.clone();
            tokio::spawn(async move {
                runtime
                    .run_blocking(move || {
                        let _ = entered.send(());
                        wait.recv().map_err(|e| e.to_string())?;
                        Ok(())
                    })
                    .await
            })
        };
        started.await.unwrap();
        worker.abort();
        let _ = worker.await;
        assert_eq!(runtime.progress().in_flight_blocking_tasks, 1);
        let drain = runtime.cancel_and_drain();
        tokio::pin!(drain);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), &mut drain)
                .await
                .is_err()
        );
        release.send(()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), drain)
            .await
            .unwrap();
        assert_eq!(runtime.progress().in_flight_blocking_tasks, 0);
    }

    fn paimon_runtime() -> CaptureRuntime {
        CaptureRuntime::new_with_paimon(
            "test-open-v2",
            limits(),
            PaimonCaptureLimits {
                retained: PaimonResourceVector {
                    current_revision_retained_bytes: 50,
                    data_file_identity_references: 10,
                    partition_identities: 10,
                    bucket_coordinates: 10,
                    index_entry_occurrences: 10,
                    deletion_vector_declarations: 10,
                    artifact_references: 10,
                    history_retained_bytes: 50,
                    history_raw_root_bytes: 50,
                    history_branches: 10,
                    history_snapshots: 10,
                    history_schemas: 10,
                    history_tags: 10,
                    history_gap_intervals: 10,
                    history_selector_references: 30,
                    remote_closure_retained_bytes: 50,
                    positive_object_revisions: 10,
                    negative_observations: 10,
                    closure_members: 10,
                    physical_structure_retained_bytes: 50,
                    orc_normalized_records: 10,
                    avro_blocks: 10,
                },
                physical_working_bytes: 50,
            },
        )
        .expect("valid Paimon runtime")
    }

    #[test]
    fn accepted_open_v2_maps_once_into_namespaced_capture_limits() {
        let policy = OpenBudgetPolicy::default();
        let limits = PaimonCaptureLimits::from_open_policy(&policy);
        assert_eq!(
            limits.retained.current_revision_retained_bytes,
            policy.paimon.current_revision.incremental_retained_bytes
        );
        assert_eq!(
            limits.retained.negative_observations,
            policy.paimon.remote_closure.negative_observations
        );
        assert_eq!(
            limits.retained.orc_normalized_records,
            policy.paimon.physical_structure.orc.normalized_records
        );
        assert_eq!(
            limits.physical_working_bytes,
            policy.paimon.physical_structure.working_high_water_bytes
        );
    }

    #[test]
    fn paimon_capture_limits_cannot_enlarge_the_common_envelope() {
        let mut paimon = PaimonCaptureLimits::from_open_policy(&OpenBudgetPolicy::default());
        paimon.physical_working_bytes = limits().accounted_high_water_bytes + 1;
        assert!(matches!(
            CaptureRuntime::new_with_paimon("test-open-v2", limits(), paimon),
            Err(CaptureFailure::InvalidConfiguration { .. })
        ));
    }

    #[test]
    fn rejects_invalid_limits_and_policy_version() {
        let mut invalid = limits();
        invalid.max_blocking_tasks = 0;
        assert!(matches!(
            CaptureRuntime::new("test-v1", invalid),
            Err(CaptureFailure::InvalidConfiguration { .. })
        ));
        assert!(matches!(
            CaptureRuntime::new("  ", limits()),
            Err(CaptureFailure::InvalidConfiguration { .. })
        ));
    }

    #[test]
    fn commits_and_audits_retained_resources() {
        let runtime = runtime();
        let reservation = runtime
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(40)
                    .working_bytes(20)
                    .witnessed_subjects(2)
                    .provider_paths(3)
                    .opaque_handles(1),
            )
            .expect("reservation");
        let progress = runtime.progress();
        assert_eq!(progress.reserved_retained_bytes, 40);
        assert_eq!(progress.working_bytes, 20);
        assert_eq!(progress.accounted_high_water_bytes, 60);

        reservation.commit().expect("commit");
        let measured = RetainedAudit {
            retained_bytes: 40,
            witnessed_subjects: 2,
            provider_paths: 3,
            opaque_handles: 1,
        };
        let account = runtime.seal(measured).expect("seal");
        assert_eq!(account.retained, measured);
        assert_eq!(account.peak_accounted_bytes, 60);
        assert!(runtime.progress().sealed);
    }

    #[test]
    fn tagged_paimon_reserve_rollback_commit_and_seal_remain_exact() {
        let runtime = paimon_runtime();
        let paimon = PaimonResourceVector {
            current_revision_retained_bytes: 7,
            data_file_identity_references: 1,
            ..PaimonResourceVector::default()
        };
        let delta = ResourceDelta::default().retained_bytes(7).paimon(paimon);

        let rollback = runtime.reserve(delta).expect("tagged reservation");
        assert_eq!(runtime.progress().paimon_reserved, paimon);
        drop(rollback);
        assert_eq!(
            runtime.progress().paimon_reserved,
            PaimonResourceVector::default()
        );

        runtime
            .reserve(delta)
            .expect("second tagged reservation")
            .commit()
            .expect("commit");
        let measured = RetainedAudit {
            retained_bytes: 7,
            ..RetainedAudit::default()
        };
        let account = runtime
            .seal_with_paimon(measured, paimon)
            .expect("exact tagged seal");
        assert_eq!(account.retained, measured);
        assert_eq!(account.paimon_retained, paimon);
    }

    #[test]
    fn tagged_iceberg_reserve_and_independent_seal_are_exact() {
        let policy = OpenBudgetPolicy::default();
        let runtime = CaptureRuntime::new_with_iceberg(
            policy.policy_version.clone(),
            CaptureLimits {
                retained_bytes: policy.common.session_retained_bytes,
                accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
                metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
                witnessed_subjects: policy.common.witnessed_subjects,
                provider_paths: policy.common.provider_paths,
                opaque_handles: policy.common.opaque_handles,
                deadline_millis: policy.common.deadline_millis,
                max_blocking_tasks: policy.common.max_blocking_tasks,
                max_open_subjects: policy.common.max_open_subjects,
            },
            IcebergCaptureLimits::from_open_policy(&policy),
        )
        .expect("Iceberg capture runtime");
        let iceberg = IcebergResourceVector {
            metadata_bytes: 17,
            manifest_list_bytes: 19,
            manifest_bytes: 23,
            manifest_occurrences: 1,
            manifest_artifacts: 1,
            manifest_entries: 2,
            file_identities: 2,
            active_file_references: 2,
            retained_values: 3,
            schema_fields: 2,
            ..IcebergResourceVector::default()
        };
        let measured = RetainedAudit {
            retained_bytes: 59,
            witnessed_subjects: 8,
            provider_paths: 2,
            opaque_handles: 9,
        };
        runtime
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(measured.retained_bytes)
                    .witnessed_subjects(measured.witnessed_subjects)
                    .provider_paths(measured.provider_paths)
                    .opaque_handles(measured.opaque_handles)
                    .iceberg(iceberg),
            )
            .expect("Iceberg reservation")
            .commit()
            .expect("Iceberg commit");
        let account = runtime
            .seal_with_iceberg(measured, iceberg)
            .expect("exact independent seal");
        assert_eq!(account.iceberg_retained, iceberg);
        assert_eq!(account.paimon_retained, PaimonResourceVector::default());
    }

    #[test]
    fn tagged_delta_reserve_and_independent_seal_are_exact() {
        let policy = OpenBudgetPolicy::default();
        let runtime = CaptureRuntime::new_with_delta(
            policy.policy_version.clone(),
            CaptureLimits {
                retained_bytes: policy.common.session_retained_bytes,
                accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
                metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
                witnessed_subjects: policy.common.witnessed_subjects,
                provider_paths: policy.common.provider_paths,
                opaque_handles: policy.common.opaque_handles,
                deadline_millis: policy.common.deadline_millis,
                max_blocking_tasks: policy.common.max_blocking_tasks,
                max_open_subjects: policy.common.max_open_subjects,
            },
            DeltaCaptureLimits::from_open_policy(&policy),
        )
        .expect("Delta capture runtime");
        let delta = DeltaResourceVector {
            retained_bytes: 71,
            log_artifacts: 2,
            action_occurrences: 6,
            active_files: 1,
            tombstones: 1,
            deletion_vectors: 1,
            provider_inventory_entries: 4,
            provider_inventory_bytes: 2_560,
            remote_closure_retained_bytes: 0,
            positive_object_revisions: 0,
            negative_observations: 0,
            closure_members: 0,
        };
        let measured = RetainedAudit {
            retained_bytes: 71,
            witnessed_subjects: 1,
            provider_paths: 4,
            opaque_handles: 10,
        };
        runtime
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(measured.retained_bytes)
                    .witnessed_subjects(measured.witnessed_subjects)
                    .provider_paths(measured.provider_paths)
                    .opaque_handles(measured.opaque_handles)
                    .delta(delta),
            )
            .expect("Delta reservation")
            .commit()
            .expect("Delta commit");
        let account = runtime
            .seal_with_delta(measured, delta)
            .expect("exact Delta seal");
        assert_eq!(account.delta_retained, delta);
        assert_eq!(account.paimon_retained, PaimonResourceVector::default());
        assert_eq!(account.iceberg_retained, IcebergResourceVector::default());

        let mixed = ResourceDelta::default()
            .delta(delta)
            .iceberg(IcebergResourceVector {
                manifest_entries: 1,
                ..IcebergResourceVector::default()
            })
            .tracked();
        assert!(matches!(
            mixed,
            Err(CaptureFailure::TableFormatKindMismatch)
        ));
    }

    #[test]
    fn tagged_hudi_reserve_rollback_and_independent_seal_are_exact() {
        let policy = OpenBudgetPolicy::default();
        let runtime = CaptureRuntime::new_with_hudi(
            policy.policy_version.clone(),
            CaptureLimits {
                retained_bytes: policy.common.session_retained_bytes,
                accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
                metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
                witnessed_subjects: policy.common.witnessed_subjects,
                provider_paths: policy.common.provider_paths,
                opaque_handles: policy.common.opaque_handles,
                deadline_millis: policy.common.deadline_millis,
                max_blocking_tasks: policy.common.max_blocking_tasks,
                max_open_subjects: policy.common.max_open_subjects,
            },
            HudiCaptureLimits::from_open_policy(&policy),
        )
        .expect("Hudi capture runtime");
        let hudi = HudiResourceVector {
            retained_bytes: 71,
            retained_string_bytes: 31,
            collection_allocation_bytes: 40,
            raw_value_bytes: 11,
            witnessed_subjects: 6,
            provider_paths: 4,
            opaque_handles: 10,
            timeline_occurrences: 2,
            file_slices: 1,
            log_blocks: 1,
            active_base_files: 1,
            remote_closure_retained_bytes: 0,
            positive_object_revisions: 0,
            negative_observations: 0,
            closure_members: 0,
        };
        let measured = RetainedAudit {
            retained_bytes: hudi.retained_bytes,
            witnessed_subjects: hudi.witnessed_subjects,
            provider_paths: hudi.provider_paths,
            opaque_handles: hudi.opaque_handles,
        };
        let delta = ResourceDelta::default()
            .retained_bytes(measured.retained_bytes)
            .witnessed_subjects(measured.witnessed_subjects)
            .provider_paths(measured.provider_paths)
            .opaque_handles(measured.opaque_handles)
            .hudi(hudi);
        let rollback = runtime.reserve(delta).expect("Hudi reservation");
        drop(rollback);
        runtime
            .reserve(delta)
            .expect("second Hudi reservation")
            .commit()
            .expect("Hudi commit");
        let account = runtime
            .seal_with_hudi(measured, hudi)
            .expect("exact Hudi seal");
        assert_eq!(account.hudi_retained, hudi);
        assert_eq!(account.paimon_retained, PaimonResourceVector::default());
        assert_eq!(account.iceberg_retained, IcebergResourceVector::default());
        assert_eq!(account.delta_retained, DeltaResourceVector::default());

        let mixed = ResourceDelta::default()
            .hudi(hudi)
            .delta(DeltaResourceVector {
                active_files: 1,
                ..DeltaResourceVector::default()
            })
            .tracked();
        assert!(matches!(
            mixed,
            Err(CaptureFailure::TableFormatKindMismatch)
        ));
    }

    #[test]
    fn compatibility_wire_keeps_the_existing_paimon_fields() {
        let runtime = paimon_runtime();
        let progress = serde_json::to_value(runtime.progress()).expect("serialize progress");
        let progress = progress.as_object().expect("progress object");
        assert_eq!(
            progress.get("paimonRetained"),
            Some(&json!(PaimonResourceVector::default()))
        );
        assert_eq!(
            progress.get("paimonReserved"),
            Some(&json!(PaimonResourceVector::default()))
        );
        assert_eq!(progress.get("paimonPhysicalWorkingBytes"), Some(&json!(0)));
        assert!(progress.get("deltaRetained").is_none());
        assert!(!progress.keys().any(|key| key.contains("tableFormat")));

        let account = runtime
            .seal_with_paimon(RetainedAudit::default(), PaimonResourceVector::default())
            .expect("empty Paimon account");
        let account = serde_json::to_value(account).expect("serialize retained account");
        let account = account.as_object().expect("retained account object");
        assert_eq!(
            account.get("paimonRetained"),
            Some(&json!(PaimonResourceVector::default()))
        );
        assert!(!account.keys().any(|key| key.contains("tableFormat")));
        assert!(account.get("deltaRetained").is_none());

        let delta = serde_json::to_value(ResourceDelta::default().paimon(PaimonResourceVector {
            history_snapshots: 1,
            ..PaimonResourceVector::default()
        }))
        .expect("serialize compatibility delta");
        assert_eq!(delta["paimon"]["historySnapshots"], json!(1));
        assert!(delta.get("tableFormat").is_none());
    }

    #[test]
    fn optional_paimon_section_is_scope_checked_transactional_and_independently_sealed() {
        let runtime = paimon_runtime();
        let mut wrong_scope = runtime
            .begin_optional_section(OptionalSectionScope::PaimonCurrentRevision)
            .expect("section");
        let wrong = wrong_scope.reserve(ResourceDelta::default().retained_bytes(1).paimon(
            PaimonResourceVector {
                history_retained_bytes: 1,
                ..PaimonResourceVector::default()
            },
        ));
        assert!(matches!(
            wrong,
            Err(CaptureFailure::InvalidConfiguration { .. })
        ));
        drop(wrong_scope);
        assert_eq!(runtime.progress().outstanding_reservations, 0);

        let expected_paimon = PaimonResourceVector {
            history_retained_bytes: 25,
            history_raw_root_bytes: 5,
            history_branches: 2,
            history_selector_references: 2,
            ..PaimonResourceVector::default()
        };
        let expected = RetainedAudit {
            retained_bytes: 25,
            ..RetainedAudit::default()
        };
        let mut mismatched = runtime
            .begin_optional_section(OptionalSectionScope::PaimonHistory)
            .expect("section");
        mismatched
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(20)
                    .paimon(PaimonResourceVector {
                        history_retained_bytes: 20,
                        history_branches: 2,
                        ..PaimonResourceVector::default()
                    }),
            )
            .expect("first reservation");
        mismatched
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(5)
                    .paimon(PaimonResourceVector {
                        history_retained_bytes: 5,
                        history_raw_root_bytes: 5,
                        history_selector_references: 2,
                        ..PaimonResourceVector::default()
                    }),
            )
            .expect("second reservation");
        let mut wrong_audit = expected_paimon;
        wrong_audit.history_retained_bytes = 24;
        assert!(matches!(
            mismatched.commit(expected, wrong_audit),
            Err(CaptureFailure::PaimonRetainedAuditMismatch { .. })
        ));
        assert_eq!(runtime.progress().reserved_retained_bytes, 0);
        assert_eq!(
            runtime.progress().paimon_reserved,
            PaimonResourceVector::default()
        );

        let mut section = runtime
            .begin_optional_section(OptionalSectionScope::PaimonHistory)
            .expect("section");
        section
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(25)
                    .paimon(expected_paimon),
            )
            .expect("complete section reservation");
        let account = section
            .commit(expected, expected_paimon)
            .expect("matching independent section audit");
        assert_eq!(account.scope, OptionalSectionScope::PaimonHistory);
        assert_eq!(runtime.progress().paimon_retained, expected_paimon);

        let sealed = runtime
            .seal_with_paimon(expected, expected_paimon)
            .expect("matching final audit");
        assert_eq!(sealed.paimon_retained, expected_paimon);
    }

    #[test]
    fn optional_section_commits_exact_subset_of_preallocation_reservation() {
        let runtime = paimon_runtime();
        let reserved_paimon = PaimonResourceVector {
            current_revision_retained_bytes: 50,
            data_file_identity_references: 10,
            ..PaimonResourceVector::default()
        };
        let mut section = runtime
            .begin_optional_section(OptionalSectionScope::PaimonCurrentRevision)
            .expect("section");
        section
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(50)
                    .working_bytes(15)
                    .paimon(reserved_paimon),
            )
            .expect("conservative reservation");
        let measured_paimon = PaimonResourceVector {
            current_revision_retained_bytes: 31,
            data_file_identity_references: 7,
            ..PaimonResourceVector::default()
        };
        let measured = RetainedAudit {
            retained_bytes: 31,
            ..RetainedAudit::default()
        };
        section
            .commit_within_reservation(measured, measured_paimon)
            .expect("exact measured subset");
        let progress = runtime.progress();
        assert_eq!(progress.retained_bytes, 31);
        assert_eq!(progress.reserved_retained_bytes, 0);
        assert_eq!(progress.working_bytes, 0);
        assert_eq!(progress.paimon_retained, measured_paimon);
        assert_eq!(progress.paimon_reserved, PaimonResourceVector::default());
        runtime
            .seal_with_paimon(measured, measured_paimon)
            .expect("final audit matches exact committed subset");
    }

    #[test]
    fn prepared_optional_section_keeps_rollback_live_until_infallible_commit() {
        let runtime = paimon_runtime();
        let expected_paimon = PaimonResourceVector {
            history_retained_bytes: 10,
            history_branches: 1,
            history_selector_references: 1,
            ..PaimonResourceVector::default()
        };
        let expected = RetainedAudit {
            retained_bytes: 10,
            ..RetainedAudit::default()
        };

        let mut section = runtime
            .begin_optional_section(OptionalSectionScope::PaimonHistory)
            .expect("section");
        section
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(20)
                    .paimon(PaimonResourceVector {
                        history_retained_bytes: 20,
                        history_branches: 2,
                        history_selector_references: 2,
                        ..PaimonResourceVector::default()
                    }),
            )
            .expect("conservative reservation");
        let prepared = section
            .prepare_within_reservation(expected, expected_paimon)
            .expect("prepare measured subset");
        assert_eq!(runtime.progress().reserved_retained_bytes, 20);
        assert_eq!(runtime.progress().retained_bytes, 0);
        drop(prepared);
        assert_eq!(runtime.progress().reserved_retained_bytes, 0);
        assert_eq!(runtime.progress().outstanding_reservations, 0);

        let mut section = runtime
            .begin_optional_section(OptionalSectionScope::PaimonHistory)
            .expect("section");
        section
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(20)
                    .paimon(PaimonResourceVector {
                        history_retained_bytes: 20,
                        history_branches: 2,
                        history_selector_references: 2,
                        ..PaimonResourceVector::default()
                    }),
            )
            .expect("conservative reservation");
        let prepared = section
            .prepare_within_reservation(expected, expected_paimon)
            .expect("prepare measured subset");
        let account = prepared.commit();
        assert_eq!(account.retained, expected);
        assert_eq!(runtime.progress().retained_bytes, 10);
        assert_eq!(runtime.progress().outstanding_reservations, 0);
    }

    #[test]
    fn accounting_seal_does_not_preempt_the_core_publication_race() {
        let runtime = runtime();
        runtime
            .seal(RetainedAudit::default())
            .expect("empty audit should seal");
        runtime
            .checkpoint(CaptureCheckpoint {
                phase: CapturePhase::Publishing,
                completed_units: 1,
                total_units: Some(1),
            })
            .expect("core may advance transport progress after accounting seal");

        assert!(runtime.request_cancel());
        assert_eq!(runtime.progress().phase, CapturePhase::Canceling);
    }

    #[test]
    fn rolls_back_dropped_reservations_and_rejects_joint_peak_overflow() {
        let runtime = runtime();
        {
            let _reservation = runtime
                .reserve(
                    ResourceDelta::default()
                        .retained_bytes(40)
                        .working_bytes(20),
                )
                .expect("reservation");
        }
        let progress = runtime.progress();
        assert_eq!(progress.retained_bytes, 0);
        assert_eq!(progress.reserved_retained_bytes, 0);
        assert_eq!(progress.working_bytes, 0);

        let mut tight = limits();
        tight.retained_bytes = 50;
        tight.accounted_high_water_bytes = 50;
        let runtime = CaptureRuntime::new("test-v1", tight).expect("valid runtime");
        assert!(matches!(
            runtime.reserve(
                ResourceDelta::default()
                    .retained_bytes(40)
                    .working_bytes(20)
            ),
            Err(CaptureFailure::LimitExceeded {
                axis: ResourceAxis::AccountedHighWaterBytes,
                attempted: 60,
                limit: 50
            })
        ));
        assert_eq!(runtime.progress().accounted_high_water_bytes, 0);
    }

    #[test]
    fn charges_metadata_reads_before_crossing_the_limit() {
        let runtime = runtime();
        runtime
            .charge_metadata_source_read(150)
            .expect("first read");
        assert!(matches!(
            runtime.charge_metadata_source_read(51),
            Err(CaptureFailure::LimitExceeded {
                axis: ResourceAxis::MetadataSourceReadBytes,
                attempted: 201,
                limit: 200
            })
        ));
        assert_eq!(runtime.progress().metadata_source_read_bytes, 150);
    }

    #[test]
    fn short_and_failed_reads_release_only_their_unused_allowance() {
        let runtime = runtime();
        runtime
            .charge_metadata_source_read(150)
            .expect("first read");
        runtime
            .finish_metadata_source_read(150, 100)
            .expect("settle a short read");
        runtime
            .charge_metadata_source_read(100)
            .expect("reuse allowance");
        assert_eq!(runtime.progress().metadata_source_read_bytes, 200);
        assert!(runtime.request_cancel());
        runtime
            .finish_metadata_source_read(100, 0)
            .expect("a failed read still settles after cancellation");
        assert_eq!(runtime.progress().metadata_source_read_bytes, 100);
        assert!(runtime.finish_metadata_source_read(1, 2).is_err());
        assert_eq!(runtime.progress().metadata_source_read_bytes, 100);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn bounds_blocking_work_and_records_peak_concurrency() {
        let runtime = runtime();
        let active = Arc::new(AtomicU32::new(0));
        let observed = Arc::new(AtomicU32::new(0));

        let make = || {
            let runtime = runtime.clone();
            let active = Arc::clone(&active);
            let observed = Arc::clone(&observed);
            async move {
                runtime
                    .run_blocking(move || {
                        let now = active.fetch_add(1, Ordering::AcqRel) + 1;
                        observed.fetch_max(now, Ordering::AcqRel);
                        std::thread::sleep(Duration::from_millis(30));
                        active.fetch_sub(1, Ordering::AcqRel);
                        Ok(())
                    })
                    .await
            }
        };
        let (a, b, c, d) = tokio::join!(make(), make(), make(), make());
        for result in [a, b, c, d] {
            result.expect("bounded worker");
        }
        assert_eq!(observed.load(Ordering::Acquire), 2);
        let account = runtime
            .seal(RetainedAudit::default())
            .expect("drained seal");
        assert_eq!(account.peak_blocking_tasks, 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancellation_discards_worker_output_and_waits_for_drain() {
        let runtime = runtime();
        let worker_runtime = runtime.clone();
        let worker = tokio::spawn(async move {
            worker_runtime
                .run_blocking(|| {
                    std::thread::sleep(Duration::from_millis(40));
                    Ok(42_u8)
                })
                .await
        });
        while runtime.progress().in_flight_blocking_tasks == 0 {
            tokio::task::yield_now().await;
        }
        assert!(runtime.request_cancel());
        assert!(!runtime.request_cancel());
        let drained = runtime.cancel_and_drain().await;
        assert_eq!(drained.in_flight_blocking_tasks, 0);
        assert!(matches!(
            worker.await.expect("worker task"),
            Err(CaptureFailure::Canceled)
        ));
    }

    #[tokio::test]
    async fn open_subjects_participate_in_cancel_drain() {
        let runtime = runtime();
        let first = runtime.open_subject().await.expect("first subject");
        let second = runtime.open_subject().await.expect("second subject");
        assert_eq!(runtime.progress().open_subjects, 2);
        runtime.request_cancel();
        drop(first);
        drop(second);
        let drained = runtime.cancel_and_drain().await;
        assert_eq!(drained.open_subjects, 0);
    }

    #[tokio::test]
    async fn deadline_is_cooperative_and_terminal() {
        let mut short = limits();
        short.deadline_millis = 5;
        let runtime = CaptureRuntime::new("test-v1", short).expect("runtime");
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(matches!(
            runtime.checkpoint(CaptureCheckpoint {
                phase: CapturePhase::FinalValidation,
                completed_units: 1,
                total_units: Some(1),
            }),
            Err(CaptureFailure::DeadlineExceeded { limit_millis: 5 })
        ));
        assert!(runtime.progress().deadline_exceeded);
    }

    #[test]
    fn seal_requires_drain_and_an_exact_final_measurement() {
        let runtime = runtime();
        let reservation = runtime
            .reserve(ResourceDelta::default().retained_bytes(7))
            .expect("reservation");
        assert!(matches!(
            runtime.seal(RetainedAudit::default()),
            Err(CaptureFailure::NotDrained { .. })
        ));
        reservation.commit().expect("commit");
        assert!(matches!(
            runtime.seal(RetainedAudit::default()),
            Err(CaptureFailure::RetainedAuditMismatch { .. })
        ));
        runtime
            .seal(RetainedAudit {
                retained_bytes: 7,
                ..RetainedAudit::default()
            })
            .expect("matching audit");
    }
}
