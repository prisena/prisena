//! Requested capacity invoices for the two retained per-commit action vectors.

use crate::DeltaError;
use crate::budget::{DeltaLimit, Meter, limit};
use std::mem::size_of;

/// Prepay the complete new requested block, while the old block remains paid,
/// before each bounded geometric `try_reserve_exact`. No old per-action or
/// per-commit margin funds these newly retained owners.
pub(crate) fn reserve_next<T, E>(
    values: &mut Vec<T>,
    meter: &mut Meter<'_>,
) -> Result<(), DeltaError<E>> {
    let required = values.len().checked_add(1).ok_or(DeltaError::Allocation)?;
    limit(DeltaLimit::Actions, required, meter.budget.max_actions)?;
    if required <= values.capacity() {
        return Ok(());
    }
    let requested = values
        .capacity()
        .checked_mul(2)
        .ok_or(DeltaError::Allocation)?
        .max(1)
        .min(meter.budget.max_actions);
    let bytes = requested
        .checked_mul(size_of::<T>())
        .and_then(|n| u64::try_from(n).ok())
        .ok_or(DeltaError::Allocation)?;
    meter.retain(bytes)?;
    values
        .try_reserve_exact(requested - values.len())
        .map_err(|_| DeltaError::Allocation)
}
