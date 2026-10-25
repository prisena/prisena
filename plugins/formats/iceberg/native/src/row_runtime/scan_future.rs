//! Original-P return-future construction for the synchronous official scan.
//! No task or executor is scheduled. The native Query guard must own this
//! preallocated first-error slot through the real closed planning/settlement
//! path and explain its original typed refusal before releasing active owners.
use std::alloc::Layout;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::task::{Context, Poll};

use datafusion::error::{DataFusionError, Result};
use datafusion::physical_plan::ExecutionPlan;
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};

type Output = Result<Arc<dyn ExecutionPlan>>;
pub type ScanFuture<'a> = Pin<Box<dyn Future<Output = Output> + Send + 'a>>;
/// Inline field in the already-P-paid native guard/provider controls. It owns
/// no message, source, account, Task, runtime or unsized allocation. FundingError
/// is a Copy scalar; this keeps the actual first cause, not a numeric credit.
pub struct ScanFailureSlot(AtomicU8);
impl Default for ScanFailureSlot {
    fn default() -> Self {
        Self::new()
    }
}
impl ScanFailureSlot {
    pub const fn new() -> Self {
        Self(AtomicU8::new(0))
    }
    pub(super) fn record(&self, cause: FundingError) {
        let code = match cause {
            FundingError::ResourceContext => 1,
            FundingError::Capacity => 2,
            FundingError::Arithmetic => 3,
            FundingError::Accounting => 4,
            FundingError::ControlStorage => 5,
            FundingError::Platform => 6,
        };
        let _ = self
            .0
            .compare_exchange(0, code, Ordering::AcqRel, Ordering::Acquire);
    }
    pub fn first(&self) -> Option<FundingError> {
        match self.0.load(Ordering::Acquire) {
            1 => Some(FundingError::ResourceContext),
            2 => Some(FundingError::Capacity),
            3 => Some(FundingError::Arithmetic),
            4 => Some(FundingError::Accounting),
            5 => Some(FundingError::ControlStorage),
            6 => Some(FundingError::Platform),
            _ => None,
        }
    }
}
/// The whole failure future is genuinely zero-sized, not only its body F.
/// Empty String has capacity zero and owns no heap buffer. Its poll creates
/// the typed engine resource category without formatting/Arc/Anyhow/Backtrace.
/// Actionable detail comes from the same native guard's paid typed first slot;
/// the ordinary factory must not use this until that real explain path is wired.
struct Refused;
const _: () = assert!(size_of::<Refused>() == 0);
impl Future for Refused {
    type Output = Output;
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Output> {
        Poll::Ready(Err(DataFusionError::ResourcesExhausted(String::new())))
    }
}
struct Paid {
    // Payload is consumed/dropped before its original return-container debit.
    output: Option<Output>,
    _payment: PlanningLease,
}
impl Unpin for Paid {}
impl Future for Paid {
    type Output = Output;
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Output> {
        Poll::Ready(
            self.get_mut()
                .output
                .take()
                .expect("scan future polled after completion"),
        )
    }
}
pub fn future_bytes() -> usize {
    Layout::new::<Paid>().size()
}
/// Reserve this actual future's one Box before invoking even the synchronous
/// scan body. That body must separately pay its real source/plan/schema/metrics
/// constructors. Refusal invokes none of them; Box<Refused> is a std ZST Box.
pub fn paid_scan_future<'a, F>(
    original: &QueryPlanningOwner,
    first: &ScanFailureSlot,
    build: F,
) -> ScanFuture<'a>
where
    F: FnOnce() -> Output,
{
    let payment = match original.reserve(future_bytes()) {
        Ok(payment) => payment,
        Err(cause) => {
            first.record(cause);
            return Box::pin(Refused);
        }
    };
    let output = build();
    Box::pin(Paid {
        output: Some(output),
        _payment: payment,
    })
}
