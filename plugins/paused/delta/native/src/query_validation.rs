//! Private one-use final-validation ownership, prepared before SQL begins.
//! This borrows the actual original P and grants no source/Task/row authority.
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll};

use prisena_format_worker_runtime::AdapterFailure;
use prisena_plugin_sdk::adapter::GuardFuture;
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};

struct Validation<F> {
    // The actual Future/source capture must drop before its Box debit refunds.
    future: F,
    _payment: Option<PlanningLease>,
}
impl<F: Future<Output = Result<(), AdapterFailure>>> Future for Validation<F> {
    type Output = Result<(), AdapterFailure>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: this field never moves after pinning, and default field Drop
        // order destroys the future before releasing the covering Box lease.
        unsafe { self.map_unchecked_mut(|this| &mut this.future) }.poll(cx)
    }
}
pub(super) fn prepaid_validation<F>(
    planning: &QueryPlanningOwner,
    future: F,
) -> Result<GuardFuture<'static>, FundingError>
where
    F: Future<Output = Result<(), AdapterFailure>> + Send + 'static,
{
    let mut value = Validation {
        future,
        _payment: None,
    };
    // Reflect the complete real instantiation, including every compiler async
    // state, the original lease field and padding. Do not guess from captures.
    let payment = planning.reserve(std::mem::size_of_val(&value))?;
    value._payment = Some(payment);
    Ok(Box::pin(value))
}
pub(super) fn take_validation(slot: &Mutex<Option<GuardFuture<'static>>>) -> GuardFuture<'static> {
    // Worker execute_table_query_with_lifecycle performs this once after its
    // sole source drain. A second internal call is an invariant violation;
    // malformed SQL/files cannot reopen it or cause an unpaid replacement Box.
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .expect("native Delta final validation called more than once")
}
#[cfg(test)]
fn validation_bytes<F>(_: &F) -> usize {
    std::mem::size_of::<Validation<F>>()
}
#[cfg(test)]
#[path = "query_validation_tests.rs"]
pub(in crate::checked_rows) mod tests;
