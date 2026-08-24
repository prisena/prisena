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

use prisena_model::{OpenBudgetPolicy, PaimonResourceAxis, PaimonResourceVector};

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

    pub fn paimon_physical_working_bytes(mut self, value: u64) -> Self {
        self.paimon_physical_working_bytes = value;
        self
    }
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
    paimon_limits: Option<PaimonCaptureLimits>,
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
    paimon: PaimonResourceVector,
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

    fn paimon_audit(self) -> PaimonResourceVector {
        self.paimon
    }
}

#[derive(Debug)]
struct RuntimeState {
    checkpoint: CaptureCheckpoint,
    retained: TrackedResources,
    reserved: TrackedResources,
    working_bytes: u64,
    paimon_physical_working_bytes: u64,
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
            paimon_physical_working_bytes: 0,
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
        Self::new_inner(policy_version.into(), limits, None)
    }

    pub fn new_with_paimon(
        policy_version: impl Into<String>,
        limits: CaptureLimits,
        paimon_limits: PaimonCaptureLimits,
    ) -> Result<Self, CaptureFailure> {
        paimon_limits.validate(&limits)?;
        Self::new_inner(policy_version.into(), limits, Some(paimon_limits))
    }

    fn new_inner(
        policy_version: String,
        limits: CaptureLimits,
        paimon_limits: Option<PaimonCaptureLimits>,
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
                paimon_limits,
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
        self.inner.paimon_limits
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
            paimon_retained: state.retained.paimon,
            paimon_reserved: state.reserved.paimon,
            paimon_physical_working_bytes: state.paimon_physical_working_bytes,
            in_flight_blocking_tasks: state.in_flight_blocking_tasks,
            open_subjects: state.open_subjects,
            outstanding_reservations: state.outstanding_reservations,
        }
    }

    pub fn reserve(&self, delta: ResourceDelta) -> Result<CaptureReservation, CaptureFailure> {
        self.reserve_delta(delta, true)?;
        Ok(CaptureReservation {
            runtime: self.clone(),
            delta: Some(delta),
        })
    }

    fn reserve_delta(
        &self,
        delta: ResourceDelta,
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
        check_paimon_candidate(
            candidate.paimon,
            candidate.retained_bytes,
            self.inner.paimon_limits,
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
        let paimon_physical_working_bytes = checked_add(
            ResourceAxis::PaimonPhysicalWorkingBytes,
            state.paimon_physical_working_bytes,
            delta.paimon_physical_working_bytes,
        )?;
        if paimon_physical_working_bytes > working_bytes {
            return Err(CaptureFailure::InvalidConfiguration {
                message: "Paimon physical working bytes must be part of common working bytes"
                    .to_string(),
            });
        }
        if let Some(limits) = self.inner.paimon_limits {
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
        state.paimon_physical_working_bytes = paimon_physical_working_bytes;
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
            delta: Some(ResourceDelta::default()),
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
        drop(state);
        self.inner.changed.notify_waiters();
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
        let result = tokio::task::spawn_blocking(work).await;
        drop(guard);
        drop(permit);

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
        self.seal_with_paimon(measured, PaimonResourceVector::default())
    }

    /// Seals common and Paimon-namespaced accounting after both owning arenas
    /// independently remeasure their final retained representation.
    pub fn seal_with_paimon(
        &self,
        measured: RetainedAudit,
        measured_paimon: PaimonResourceVector,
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
            || state.paimon_physical_working_bytes != 0
        {
            return Err(CaptureFailure::NotDrained {
                in_flight_blocking_tasks: state.in_flight_blocking_tasks,
                open_subjects: state.open_subjects,
                outstanding_reservations: state.outstanding_reservations,
                working_bytes: state.working_bytes,
            });
        }
        let expected = state.retained.audit();
        let expected_paimon = state.retained.paimon_audit();
        if expected != measured {
            return Err(CaptureFailure::RetainedAuditMismatch { expected, measured });
        }
        if expected_paimon != measured_paimon {
            return Err(CaptureFailure::PaimonRetainedAuditMismatch {
                expected: Box::new(expected_paimon),
                measured: Box::new(measured_paimon),
            });
        }
        state.sealed = true;
        let account = RetainedAccount {
            policy_version: self.inner.policy_version.to_string(),
            retained: measured,
            paimon_retained: measured_paimon,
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
    delta: Option<ResourceDelta>,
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
        state.working_bytes = state
            .working_bytes
            .checked_sub(delta.working_bytes)
            .expect("reservation working bytes must remain accounted");
        state.paimon_physical_working_bytes = state
            .paimon_physical_working_bytes
            .checked_sub(delta.paimon_physical_working_bytes)
            .expect("reservation Paimon physical working bytes must remain accounted");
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
        state.working_bytes = state
            .working_bytes
            .checked_sub(delta.working_bytes)
            .expect("reservation working bytes must remain accounted");
        state.paimon_physical_working_bytes = state
            .paimon_physical_working_bytes
            .checked_sub(delta.paimon_physical_working_bytes)
            .expect("reservation Paimon physical working bytes must remain accounted");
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
    delta: Option<ResourceDelta>,
}

/// A fully validated optional representation transaction. The original
/// reservation remains rollback-owned by this handle until [`Self::commit`].
/// Commit has no fallible external work: every check belongs to prepare.
#[must_use = "dropping a prepared optional capture section rolls it back"]
pub struct PreparedOptionalCaptureSection {
    runtime: CaptureRuntime,
    scope: OptionalSectionScope,
    reserved: Option<ResourceDelta>,
    committed: ResourceDelta,
    account: OptionalSectionAccount,
}

impl OptionalCaptureSection {
    pub fn reserve(&mut self, delta: ResourceDelta) -> Result<(), CaptureFailure> {
        validate_optional_scope(self.scope, delta.paimon)?;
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
        if delta.paimon != measured_paimon {
            return Err(CaptureFailure::PaimonRetainedAuditMismatch {
                expected: Box::new(delta.paimon),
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
        validate_optional_scope(self.scope, measured_paimon)?;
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
        committed: ResourceDelta,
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
) -> ResourceDelta {
    ResourceDelta::default()
        .retained_bytes(measured.retained_bytes)
        .witnessed_subjects(measured.witnessed_subjects)
        .provider_paths(measured.provider_paths)
        .opaque_handles(measured.opaque_handles)
        .paimon(measured_paimon)
}

fn ensure_delta_fits_reservation(
    measured: ResourceDelta,
    reserved: ResourceDelta,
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
            measured.paimon_physical_working_bytes,
            reserved.paimon_physical_working_bytes,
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
    if let Some((axis, attempted, limit)) = measured.paimon.first_exceeded(reserved.paimon) {
        return Err(CaptureFailure::LimitExceeded {
            axis: ResourceAxis::Paimon { axis },
            limit,
            attempted,
        });
    }
    Ok(())
}

fn validate_optional_scope(
    scope: OptionalSectionScope,
    resources: PaimonResourceVector,
) -> Result<(), CaptureFailure> {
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
        paimon: left.paimon.checked_add(right.paimon).map_err(|axis| {
            CaptureFailure::ArithmeticOverflow {
                axis: ResourceAxis::Paimon { axis },
            }
        })?,
    })
}

fn add_delta(
    resources: TrackedResources,
    delta: ResourceDelta,
) -> Result<TrackedResources, CaptureFailure> {
    add_resources(
        resources,
        TrackedResources {
            retained_bytes: delta.retained_bytes,
            witnessed_subjects: delta.witnessed_subjects,
            provider_paths: delta.provider_paths,
            opaque_handles: delta.opaque_handles,
            paimon: delta.paimon,
        },
    )
}

fn add_resource_deltas(
    left: ResourceDelta,
    right: ResourceDelta,
) -> Result<ResourceDelta, CaptureFailure> {
    Ok(ResourceDelta {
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
        paimon: left.paimon.checked_add(right.paimon).map_err(|axis| {
            CaptureFailure::ArithmeticOverflow {
                axis: ResourceAxis::Paimon { axis },
            }
        })?,
        paimon_physical_working_bytes: checked_add(
            ResourceAxis::PaimonPhysicalWorkingBytes,
            left.paimon_physical_working_bytes,
            right.paimon_physical_working_bytes,
        )?,
    })
}

fn retained_audit_from_delta(delta: ResourceDelta) -> RetainedAudit {
    RetainedAudit {
        retained_bytes: delta.retained_bytes,
        witnessed_subjects: delta.witnessed_subjects,
        provider_paths: delta.provider_paths,
        opaque_handles: delta.opaque_handles,
    }
}

fn release_working(state: &mut RuntimeState, delta: ResourceDelta) {
    state.working_bytes = state
        .working_bytes
        .checked_sub(delta.working_bytes)
        .expect("reservation working bytes must remain accounted");
    state.paimon_physical_working_bytes = state
        .paimon_physical_working_bytes
        .checked_sub(delta.paimon_physical_working_bytes)
        .expect("reservation Paimon physical working bytes must remain accounted");
}

fn subtract_delta(resources: &mut TrackedResources, delta: ResourceDelta) {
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
    resources.paimon = resources
        .paimon
        .checked_sub(delta.paimon)
        .expect("reserved Paimon resources must remain accounted");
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
