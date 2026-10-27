//! Shared lifecycle mechanics for producing one immutable structure snapshot.
//!
//! This module deliberately knows nothing about any file format or about
//! Sessions. Format modules own their evidence and limits; this runtime owns
//! the common capture mechanics: bounded reservations, cancellation,
//! cooperative deadlines, task and open-subject permits, progress, drain, and
//! the final retained-resource audit.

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

    /// The retained part of this delta, which is what commit moves from the
    /// reserved to the retained account.
    fn retained(self) -> RetainedAudit {
        RetainedAudit {
            retained_bytes: self.retained_bytes,
            witnessed_subjects: self.witnessed_subjects,
            provider_paths: self.provider_paths,
            opaque_handles: self.opaque_handles,
        }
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
    started: Instant,
    cancel_requested: AtomicBool,
    deadline_exceeded: AtomicBool,
    state: Mutex<RuntimeState>,
    changed: Notify,
    blocking_tasks: Arc<Semaphore>,
    open_subjects: Arc<Semaphore>,
}

#[derive(Debug)]
struct RuntimeState {
    checkpoint: CaptureCheckpoint,
    retained: RetainedAudit,
    reserved: RetainedAudit,
    working_bytes: u64,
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
            retained: RetainedAudit::default(),
            reserved: RetainedAudit::default(),
            working_bytes: 0,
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
        let policy_version = policy_version.into();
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
            in_flight_blocking_tasks: state.in_flight_blocking_tasks,
            open_subjects: state.open_subjects,
            outstanding_reservations: state.outstanding_reservations,
        }
    }

    pub fn reserve(&self, delta: ResourceDelta) -> Result<CaptureReservation, CaptureFailure> {
        self.ensure_live()?;
        let mut state = self.state();
        if state.sealed {
            return Err(CaptureFailure::RuntimeSealed);
        }

        let candidate = add_resources(state.retained, state.reserved)?;
        let candidate = add_resources(candidate, delta.retained())?;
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
        let outstanding_reservations = state.outstanding_reservations.checked_add(1).ok_or(
            CaptureFailure::ArithmeticOverflow {
                axis: ResourceAxis::AccountedHighWaterBytes,
            },
        )?;

        state.reserved = add_resources(state.reserved, delta.retained())?;
        state.working_bytes = working_bytes;
        state.peak_accounted_bytes = state.peak_accounted_bytes.max(accounted_bytes);
        state.outstanding_reservations = outstanding_reservations;
        drop(state);
        self.inner.changed.notify_waiters();
        Ok(CaptureReservation {
            runtime: self.clone(),
            delta: Some(delta),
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
        self.ensure_live()?;
        let mut state = self.state();
        if state.sealed {
            return Err(CaptureFailure::RuntimeSealed);
        }
        if state.in_flight_blocking_tasks != 0
            || state.open_subjects != 0
            || state.outstanding_reservations != 0
            || state.working_bytes != 0
        {
            return Err(CaptureFailure::NotDrained {
                in_flight_blocking_tasks: state.in_flight_blocking_tasks,
                open_subjects: state.open_subjects,
                outstanding_reservations: state.outstanding_reservations,
                working_bytes: state.working_bytes,
            });
        }
        let expected = state.retained;
        if expected != measured {
            return Err(CaptureFailure::RetainedAuditMismatch { expected, measured });
        }
        state.sealed = true;
        let account = RetainedAccount {
            policy_version: self.inner.policy_version.to_string(),
            retained: measured,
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
    /// Allocation identity of the original runtime while both owners are live.
    /// This creates no credit, liveness/source authority or seal capability.
    pub fn belongs_to(&self, runtime: &CaptureRuntime) -> bool {
        Arc::ptr_eq(&self.runtime.inner, &runtime.inner)
    }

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
        state.retained = add_resources(state.retained, delta.retained())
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
    left: RetainedAudit,
    right: RetainedAudit,
) -> Result<RetainedAudit, CaptureFailure> {
    Ok(RetainedAudit {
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
    })
}

fn release_working(state: &mut RuntimeState, delta: ResourceDelta) {
    state.working_bytes = state
        .working_bytes
        .checked_sub(delta.working_bytes)
        .expect("reservation working bytes must remain accounted");
}

fn subtract_delta(resources: &mut RetainedAudit, delta: ResourceDelta) {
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

    #[test]
    fn reservation_runtime_brand_is_pure_and_foreign_runtime_never_matches() {
        let runtime = runtime();
        let clone = runtime.clone();
        let foreign = CaptureRuntime::new("test-v1", limits()).unwrap();
        let payment = runtime
            .reserve(ResourceDelta::default().working_bytes(9))
            .unwrap();
        let before = runtime.progress();
        assert!(payment.belongs_to(&runtime));
        assert!(payment.belongs_to(&clone));
        assert!(!payment.belongs_to(&foreign));
        assert_eq!(runtime.progress().working_bytes, before.working_bytes);
        assert_eq!(
            runtime.progress().outstanding_reservations,
            before.outstanding_reservations
        );
        assert_eq!(foreign.progress().working_bytes, 0);
        drop(payment);
        assert_eq!(runtime.progress().working_bytes, 0);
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

    /// Progress, the sealed account and a reservation delta publish the common
    /// capture axes and nothing else.
    #[test]
    fn capture_wire_carries_only_the_common_axes() {
        let keys = |value: serde_json::Value| -> Vec<String> {
            let mut keys: Vec<String> = value
                .as_object()
                .expect("a capture record is a JSON object")
                .keys()
                .cloned()
                .collect();
            keys.sort_unstable();
            keys
        };
        let expected = |names: &[&str]| -> Vec<String> {
            let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
            names.sort_unstable();
            names
        };

        let runtime = runtime();
        assert_eq!(
            keys(serde_json::to_value(runtime.progress()).expect("serialize progress")),
            expected(&[
                "phase",
                "completedUnits",
                "totalUnits",
                "cancelRequested",
                "deadlineExceeded",
                "sealed",
                "elapsedMillis",
                "retainedBytes",
                "reservedRetainedBytes",
                "workingBytes",
                "accountedHighWaterBytes",
                "metadataSourceReadBytes",
                "witnessedSubjects",
                "providerPaths",
                "opaqueHandles",
                "inFlightBlockingTasks",
                "openSubjects",
                "outstandingReservations",
            ])
        );

        let account = runtime
            .seal(RetainedAudit::default())
            .expect("an empty audit seals");
        assert_eq!(
            keys(serde_json::to_value(account).expect("serialize retained account")),
            expected(&[
                "policyVersion",
                "retained",
                "peakAccountedBytes",
                "metadataSourceReadBytes",
                "peakBlockingTasks",
                "peakOpenSubjects",
                "elapsedMillis",
            ])
        );

        let delta = ResourceDelta::default().retained_bytes(1).working_bytes(2);
        let wire = serde_json::to_value(delta).expect("serialize delta");
        assert_eq!(wire["retainedBytes"], json!(1));
        assert_eq!(wire["workingBytes"], json!(2));
        assert_eq!(
            keys(wire),
            expected(&[
                "retainedBytes",
                "workingBytes",
                "witnessedSubjects",
                "providerPaths",
                "opaqueHandles",
            ])
        );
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
