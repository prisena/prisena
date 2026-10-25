//! Actual-task, same-W execution of the admitted ready-only official reader.
//!
//! This is an explicit callable source implementation, not installed by the
//! ordinary plugin factory. It creates no second runtime or physical plan.
//! General transformations/deletes and complete P/W qualification remain open.
use std::alloc::Layout;
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::Arc;

use datafusion::error::DataFusionError;
use prisena_plugin_sdk::blocking_source::{
    BlockingBatchSource, funded_task_table_blocking_batch_source,
};
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease};

use super::bootstrap::{PaidProvider, PreparedScanError};
use super::inline_read::ReadyReadError;
use super::planning_quote::PaidPlanError;
use super::ranges::{QuerySource, RangeError, WeakCheckpoint};
use super::schema_escrow::RegisteredExpected;
use crate::official_quote::layout_math as m;

struct Controls {
    _payment: PlanningLease,
}
struct ProviderOwner {
    provider: PaidProvider,
    _controls: Arc<Controls>,
}
struct FundingFailure {
    cause: FundingError,
    _controls: Arc<Controls>,
}
impl fmt::Debug for FundingFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for FundingFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for FundingFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
#[derive(Debug)]
enum Cause {
    Source(RangeError),
    Scan(PreparedScanError),
    Plan(PaidPlanError),
    Read(ReadyReadError),
}
struct Failure {
    cause: Cause,
    _provider: Arc<ProviderOwner>,
    _payment: PlanningLease,
}
impl fmt::Debug for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            Cause::Source(e) => e.fmt(f),
            Cause::Scan(e) => e.fmt(f),
            Cause::Plan(e) => e.fmt(f),
            Cause::Read(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            Cause::Source(e) => Some(e),
            Cause::Scan(e) => Some(e),
            Cause::Plan(e) => Some(e),
            Cause::Read(e) => Some(e),
        }
    }
}
const FUNDING: [FundingError; 6] = [
    FundingError::ResourceContext,
    FundingError::Capacity,
    FundingError::Arithmetic,
    FundingError::Accounting,
    FundingError::ControlStorage,
    FundingError::Platform,
];
fn index(cause: FundingError) -> usize {
    match cause {
        FundingError::ResourceContext => 0,
        FundingError::Capacity => 1,
        FundingError::Arithmetic => 2,
        FundingError::Accounting => 3,
        FundingError::ControlStorage => 4,
        FundingError::Platform => 5,
    }
}
fn controls_bytes() -> Result<usize, FundingError> {
    m::sum(&[
        m::arc(Layout::new::<Controls>()).map_err(|_| FundingError::Arithmetic)?,
        m::arc(Layout::new::<ProviderOwner>()).map_err(|_| FundingError::Arithmetic)?,
        m::mul(
            FUNDING.len(),
            m::add(
                m::arc(Layout::new::<DataFusionError>()).map_err(|_| FundingError::Arithmetic)?,
                Layout::new::<FundingFailure>().size(),
            )
            .map_err(|_| FundingError::Arithmetic)?,
        )
        .map_err(|_| FundingError::Arithmetic)?,
    ])
    .map_err(|_| FundingError::Arithmetic)
}
fn own(
    cause: Cause,
    provider: &Arc<ProviderOwner>,
    payment: PlanningLease,
    source: &QuerySource,
    checkpoint: &WeakCheckpoint,
) -> DataFusionError {
    let error: &(dyn std::error::Error + 'static) = match &cause {
        Cause::Source(error) => error,
        Cause::Scan(error) => error,
        Cause::Plan(error) => error,
        Cause::Read(error) => error,
    };
    if let Some(original) = source.cooperative_error(checkpoint, error) {
        drop(cause);
        return original;
    }
    DataFusionError::External(Box::new(Failure {
        cause,
        _provider: provider.clone(),
        _payment: payment,
    }))
}
/// Full projection or a sealed registered zero-column projection on the first
/// checked identity family. The concrete provider and errors pay their P before
/// Arcs/Boxes; SDK separately pays its exact declaration and execution controls.
/// `working_bytes` is the caller's original enforced subdivision, not a claim
/// that every legal Iceberg working family has been quoted by this subtotal.
pub fn funded_ready_source(
    provider: PaidProvider,
    expected: RegisteredExpected,
    working_bytes: usize,
) -> Result<BlockingBatchSource, SourceBuildError> {
    let source = provider.payment().query_source().clone();
    if !expected.matches(&source) {
        return Err(SourceBuildError::Before(RangeError::Refused(
            "Different registered Query schema source",
        )));
    }
    let payment = source
        .planning()
        .reserve(controls_bytes().map_err(SourceBuildError::Funding)?)
        .map_err(SourceBuildError::Funding)?;
    let controls = Arc::new(Controls { _payment: payment });
    let provider = Arc::new(ProviderOwner {
        provider,
        _controls: controls.clone(),
    });
    let failures: [Arc<DataFusionError>; 6] = std::array::from_fn(|i| {
        Arc::new(DataFusionError::External(Box::new(FundingFailure {
            cause: FUNDING[i],
            _controls: controls.clone(),
        })))
    });
    let schema = expected.schema().clone();
    let factory_source: QuerySource = source.clone();
    let factory = move |rows: usize,
                        checkpoint: prisena_plugin_sdk::blocking_source::ScanCheckpoint,
                        working: prisena_plugin_sdk::query_funding::QueryWorkingOwner,
                        task: &Arc<datafusion::execution::TaskContext>| {
        // Each real invocation obtains its own failure shell before any native
        // planning/reader construction. Re-entry cannot reuse numeric credit.
        let payment = factory_source
            .planning()
            .reserve(Layout::new::<Failure>().size())
            .map_err(|cause| DataFusionError::Shared(failures[index(cause)].clone()))?;
        // Stack-only Weak marker. The SDK SourceProducer remains the original
        // strong checkpoint owner; no delivered payload keeps its Sender.
        let driver = Arc::downgrade(&checkpoint);
        let execution = match factory_source.execution(task, working, checkpoint) {
            Ok(execution) => execution,
            Err(cause) => {
                return Err(own(
                    Cause::Source(cause),
                    &provider,
                    payment,
                    &factory_source,
                    &driver,
                ));
            }
        };
        let projection = expected.schema().fields().is_empty().then_some(&[][..]);
        let scan = match provider
            .provider
            .prepare_scan(projection, NonZeroUsize::MIN)
        {
            Ok(scan) => scan,
            Err(cause) => {
                return Err(own(
                    Cause::Scan(cause),
                    &provider,
                    payment,
                    &factory_source,
                    &driver,
                ));
            }
        };
        let planned = match scan.plan(execution) {
            Ok(planned) => planned,
            Err(cause) => {
                return Err(own(
                    Cause::Plan(cause),
                    &provider,
                    payment,
                    &factory_source,
                    &driver,
                ));
            }
        };
        match planned.into_ready_batches(expected.clone(), rows) {
            Ok(read) => Ok(read.batches),
            Err(cause) => Err(own(
                Cause::Read(cause),
                &provider,
                payment,
                &factory_source,
                &driver,
            )),
        }
    };
    funded_task_table_blocking_batch_source(
        schema,
        working_bytes,
        source.planning(),
        source.reads(),
        factory,
    )
    .map_err(SourceBuildError::Framework)
}
#[derive(Debug)]
pub enum SourceBuildError {
    Before(RangeError),
    Funding(FundingError),
    Framework(DataFusionError),
}
impl fmt::Display for SourceBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Before(e) => e.fmt(f),
            Self::Funding(e) => e.fmt(f),
            Self::Framework(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for SourceBuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Before(e) => Some(e),
            Self::Funding(e) => Some(e),
            Self::Framework(e) => Some(e),
        }
    }
}
