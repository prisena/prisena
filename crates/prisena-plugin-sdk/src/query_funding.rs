//! Actual Query-pool funding with one fixed atomic subdivision per prepayment.
//!
//! These owners bind resource context only: runtime, pool and the exact immutable
//! ConfigOptions allocation. They do not validate Session identity, source grants,
//! metadata/decoder admission or producer/consumer quiescence. In particular this
//! check must not replace the outer Delta execution/Session contract (ADR-0195).
//! Different Session IDs sharing these exact resources are not distinguished.
//! Ordinary engine task cells/type-erasure, global scheduler/thread bootstrap
//! and custom tracer bookkeeping are outside this source subdivision, not an
//! RSS bound. Source data/error payloads are not included in that exclusion:
//! their real owners must retain covering leases through every buffer alias.
//!
//! A caller admits planning P before its metadata constructors and shares that
//! owner across scans. The blocking producer and the explicit one-use
//! [`QueryEncodingScope`] mint execution W from an authenticated actual Task.
//! Existing P admission still proves resources only; the encoding scope separately
//! binds the exact Task allocation at its witnessed bind point. Each W also owns
//! P, so a retained working lease
//! keeps both real charges. No owner stores a TaskContext or strong RuntimeEnv.

pub use crate::encoding_scope::QueryEncodingScope;

use std::alloc::Layout;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use datafusion::common::config::ConfigOptions;
use datafusion::error::{DataFusionError, Result};
use datafusion::execution::TaskContext;
use datafusion::execution::memory_pool::{MemoryConsumer, MemoryPool, MemoryReservation};
use datafusion::execution::runtime_env::RuntimeEnv;

/// Allocation-free refusal from a logical subdivision or resource binding.
/// Its Display text is static; no caller value or unbounded String is retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FundingError {
    ResourceContext,
    Capacity,
    Arithmetic,
    Accounting,
    ControlStorage,
    Platform,
}
impl FundingError {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::ResourceContext => "Query funding resource context differs",
            Self::Capacity => "Query funding subdivision capacity exceeded",
            Self::Arithmetic => "Query funding subdivision arithmetic overflow",
            Self::Accounting => "Query funding subdivision accounting is unavailable",
            Self::ControlStorage => "Query funding cannot cover its fixed controls",
            Self::Platform => "Funded source controls require the checked macOS 64-bit profile",
        }
    }
    pub(crate) fn execution_error(self) -> DataFusionError {
        // The existing DataFusion error/stream boundary owns this bounded static
        // message allocation. Logical reserve/validation themselves allocate none.
        DataFusionError::Execution(self.message().to_owned())
    }
}
impl fmt::Display for FundingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}
impl std::error::Error for FundingError {}

pub(crate) fn arc_layout<T>() -> std::result::Result<usize, FundingError> {
    // Exact selected std ArcInner repr(C): two AtomicUsize then aligned data.
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| FundingError::ControlStorage)
}
fn fixed_controls<T>(name: &'static str) -> std::result::Result<usize, FundingError> {
    // DF55.1 SharedRegistration contains precisely pool Arc + MemoryConsumer.
    // Both align to usize, so the tuple has the same padded field extent.
    // MemoryConsumer::new(&str) owns one exact-length name String. This counts
    // retained registration storage; public DF register necessarily bootstraps
    // it (and pool framework bookkeeping) before try_grow. A refused admission
    // therefore is not claimed to allocate zero framework/error storage.
    arc_layout::<T>()?
        .checked_add(arc_layout::<(Arc<dyn MemoryPool>, MemoryConsumer)>()?)
        .and_then(|n| n.checked_add(name.len()))
        .ok_or(FundingError::ControlStorage)
}

struct ResourceBinding {
    runtime: Weak<RuntimeEnv>,
    pool: Weak<dyn MemoryPool>,
    options: Weak<ConfigOptions>,
}
impl ResourceBinding {
    fn capture(context: &TaskContext) -> Self {
        Self {
            runtime: Arc::downgrade(&context.runtime_env()),
            pool: Arc::downgrade(context.memory_pool()),
            options: Arc::downgrade(context.session_config().options()),
        }
    }
    fn validate(&self, context: &TaskContext) -> std::result::Result<(), FundingError> {
        if !Weak::ptr_eq(&self.runtime, &Arc::downgrade(&context.runtime_env()))
            || !Weak::ptr_eq(&self.pool, &Arc::downgrade(context.memory_pool()))
            || !Weak::ptr_eq(
                &self.options,
                &Arc::downgrade(context.session_config().options()),
            )
        {
            return Err(FundingError::ResourceContext);
        }
        Ok(())
    }
}
struct Ledger {
    capacity: usize,
    live: AtomicUsize,
    fault: AtomicBool,
}
impl Ledger {
    fn new(capacity: usize, controls: usize) -> Self {
        Self {
            capacity,
            live: AtomicUsize::new(controls),
            fault: AtomicBool::new(false),
        }
    }
    fn reserve(&self, bytes: usize) -> std::result::Result<(), FundingError> {
        if self.fault.load(Ordering::Acquire) {
            return Err(FundingError::Accounting);
        }
        let mut old = self.live.load(Ordering::Acquire);
        loop {
            let next = old.checked_add(bytes).ok_or(FundingError::Arithmetic)?;
            if next > self.capacity {
                return Err(FundingError::Capacity);
            }
            match self
                .live
                .compare_exchange_weak(old, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return Ok(()),
                Err(current) => old = current,
            }
        }
    }
    fn release(&self, bytes: usize) {
        if self
            .live
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                n.checked_sub(bytes)
            })
            .is_err()
        {
            self.fault.store(true, Ordering::Release);
        }
    }
}
struct PlanningEnvelope {
    binding: ResourceBinding,
    ledger: Ledger,
    // Last: private bookkeeping drains before the actual pool registration.
    _reservation: MemoryReservation,
}
struct WorkingEnvelope {
    ledger: Ledger,
    _reservation: MemoryReservation,
    // P outlives this W charge as well as every W logical lease.
    planning: QueryPlanningOwner,
}

/// One real planning charge. Clones share its single fixed atomic subdivision.
#[derive(Clone)]
pub struct QueryPlanningOwner(Arc<PlanningEnvelope>);
/// One actual source or witnessed output-encoding execution charge.
/// Only the corresponding SDK admission path mints it.
#[derive(Clone)]
pub struct QueryWorkingOwner(Arc<WorkingEnvelope>);
impl fmt::Debug for QueryPlanningOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueryPlanningOwner").finish_non_exhaustive()
    }
}
impl fmt::Debug for QueryWorkingOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueryWorkingOwner").finish_non_exhaustive()
    }
}
const PLANNING_CONSUMER: &str = "SourcePlanningP";
const WORKING_CONSUMER: &str = "SourceExecutionW";
pub(crate) fn working_control_bytes(
    driver_bytes: usize,
) -> std::result::Result<usize, FundingError> {
    fixed_controls::<WorkingEnvelope>(WORKING_CONSUMER)?
        .checked_add(driver_bytes)
        .ok_or(FundingError::ControlStorage)
}
impl QueryPlanningOwner {
    /// Exact selected source-control storage withheld by `admit` itself.
    /// Pure Layout arithmetic; creates no registration, source or credit.
    pub fn control_bytes() -> std::result::Result<usize, FundingError> {
        fixed_controls::<PlanningEnvelope>(PLANNING_CONSUMER)
    }

    pub(crate) fn shares_owner(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    /// Use the actual scan Session's TaskContext before metadata/source work.
    /// No production P ceiling is chosen here; caller policy must prove it.
    pub fn admit(context: &TaskContext, total_bytes: usize) -> Result<Self> {
        let controls = fixed_controls::<PlanningEnvelope>(PLANNING_CONSUMER)
            .map_err(FundingError::execution_error)?;
        if total_bytes < controls {
            return Err(FundingError::ControlStorage.execution_error());
        }
        let reservation = MemoryConsumer::new(PLANNING_CONSUMER).register(context.memory_pool());
        reservation.try_grow(total_bytes)?;
        // Only already-funded SDK controls are constructed after real admission.
        let binding = ResourceBinding::capture(context);
        Ok(Self(Arc::new(PlanningEnvelope {
            binding,
            ledger: Ledger::new(total_bytes, controls),
            _reservation: reservation,
        })))
    }
    /// Resource funding identity only. This intentionally does not compare
    /// Session IDs and cannot replace the official Delta execution validation.
    pub fn validate_resource_context(
        &self,
        context: &TaskContext,
    ) -> std::result::Result<(), FundingError> {
        self.0.binding.validate(context)
    }
    pub fn reserve(&self, bytes: usize) -> std::result::Result<PlanningLease, FundingError> {
        self.0.ledger.reserve(bytes)?;
        Ok(PlanningLease {
            bytes,
            owner: self.clone(),
        })
    }
    #[cfg(test)]
    pub(crate) fn logical_live(&self) -> usize {
        self.0.ledger.live.load(Ordering::Acquire)
    }
}
impl QueryWorkingOwner {
    /// Resource identity alone does not identify an original planning payment.
    /// Kept private so source views cannot combine two independently admitted P's.
    pub(crate) fn shares_planning(&self, planning: &QueryPlanningOwner) -> bool {
        Arc::ptr_eq(&self.0.planning.0, &planning.0)
    }
    #[cfg(test)]
    pub(crate) fn admit(
        planning: &QueryPlanningOwner,
        context: &TaskContext,
        total_bytes: usize,
    ) -> Result<Self> {
        Self::admit_with_driver(planning, context, total_bytes, 0)
    }
    pub(crate) fn admit_with_driver(
        planning: &QueryPlanningOwner,
        context: &TaskContext,
        total_bytes: usize,
        driver_bytes: usize,
    ) -> Result<Self> {
        planning
            .validate_resource_context(context)
            .map_err(FundingError::execution_error)?;
        let controls =
            working_control_bytes(driver_bytes).map_err(FundingError::execution_error)?;
        if total_bytes < controls {
            return Err(FundingError::ControlStorage.execution_error());
        }
        let reservation = MemoryConsumer::new(WORKING_CONSUMER).register(context.memory_pool());
        reservation.try_grow(total_bytes)?;
        Ok(Self(Arc::new(WorkingEnvelope {
            ledger: Ledger::new(total_bytes, controls),
            _reservation: reservation,
            planning: planning.clone(),
        })))
    }
    pub fn reserve(&self, bytes: usize) -> std::result::Result<WorkingLease, FundingError> {
        self.0.ledger.reserve(bytes)?;
        Ok(WorkingLease {
            bytes,
            owner: self.clone(),
        })
    }
    /// This owner retains P; resource validation has the same narrow scope.
    pub fn validate_resource_context(
        &self,
        context: &TaskContext,
    ) -> std::result::Result<(), FundingError> {
        self.0.planning.validate_resource_context(context)
    }
    #[cfg(test)]
    pub(crate) fn logical_live(&self) -> usize {
        self.0.ledger.live.load(Ordering::Acquire)
    }
}

/// One non-cloneable subdivision. An outer Arc/Bytes owner retains it for aliases.
pub struct PlanningLease {
    bytes: usize,
    owner: QueryPlanningOwner,
}
impl Drop for PlanningLease {
    fn drop(&mut self) {
        self.owner.0.ledger.release(self.bytes);
    }
}
/// Keeps this W and its P alive until the real leased value/last alias drops.
pub struct WorkingLease {
    bytes: usize,
    owner: QueryWorkingOwner,
}
impl fmt::Debug for WorkingLease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkingLease").finish_non_exhaustive()
    }
}
impl Drop for WorkingLease {
    fn drop(&mut self) {
        self.owner.0.ledger.release(self.bytes);
    }
}

#[cfg(test)]
#[path = "query_funding_tests.rs"]
mod tests;
