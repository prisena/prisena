//! Arrow 59.3 custom allocation: even a raw sliced Buffer retains its original
//! managed data lease. Control allocations are separately retained, never
//! returned at a payload Drop before Arc has physically retired its node.

use crate::{ManagedBytes, Result};
use arrow_buffer::Buffer;
use std::sync::Arc;

/// Source-qualified conservative control quote for the selected Arrow 59.3
/// no-pool cohort and Rust 1.98 Arc: custom owner Arc (two atomic words + one
/// ManagedBytes pointer), and Arrow Bytes Arc (two atomic words + pointer,
/// length and three-word Deallocation). Each is aligned to one machine word.
/// Additional padding is retained; this is not reusable decoder W or native
/// heap/RSS credit. Feature-cohort gates must reject Arrow's `pool` feature.
const CONTROL_BYTES: usize = 16 * std::mem::size_of::<usize>();

impl ManagedBytes {
    /// Consume immutable admitted storage into Arrow without a data copy.
    /// Buffer clones, slices and array aliases all preserve the same lease.
    pub fn into_arrow_buffer(self) -> Result<Buffer> {
        self.retain_arrow_control(CONTROL_BYTES)?;
        let pointer = self.pointer();
        let len = self.as_slice().len();
        let owner = Arc::new(self);
        // SAFETY: the owner pins immutable original storage for the complete
        // region. Arrow's custom owner follows every Buffer alias and slice.
        Ok(unsafe { Buffer::from_custom_allocation(pointer, len, owner) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ManagedBudget;
    #[test]
    fn raw_arrow_alias_retains_the_original_data_debit_after_all_wrappers_drop() {
        let budget = ManagedBudget::new(4096).unwrap();
        let before = budget.snapshot().unwrap();
        let storage = budget.copy(b"abcdef").unwrap();
        let data_debit = budget.snapshot().unwrap().live_capacity;
        let arrow = storage.into_arrow_buffer().unwrap();
        let alias = arrow.slice_with_length(2, 2);
        drop(arrow);
        assert_eq!(alias.as_slice(), b"cd");
        assert_eq!(budget.snapshot().unwrap().live_capacity, data_debit);
        drop(alias);
        let after = budget.snapshot().unwrap();
        assert_eq!(after.live_capacity, 0);
        assert_eq!(after.live_allocations, 0);
        assert_eq!(
            after.retained_control_capacity,
            before.retained_control_capacity + CONTROL_BYTES
        );
    }
    #[test]
    fn arrow_control_refusal_retires_the_consumed_data_without_issuing_a_buffer() {
        let limit = ManagedBudget::control_bytes::<()>().unwrap()
            + ManagedBudget::allocation_bytes(1, 1).unwrap()
            + CONTROL_BYTES
            - 1;
        let budget = ManagedBudget::new(limit).unwrap();
        let bytes = budget.copy(b"x").unwrap();
        assert!(bytes.into_arrow_buffer().is_err());
        assert_eq!(budget.snapshot().unwrap().live_capacity, 0);
    }
}
