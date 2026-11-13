//! Consume one real original debit into two independently retired obligations.
//! No allocator, admission, new reservation, refund, or cumulative-counter edit.
use super::*;

impl Permit {
    /// Native accounting descendants only. The actual destination slots and
    /// this fixed arithmetic scratch must already be part of their original
    /// controller census; splitting credit does not pay new storage for them.
    /// NN permits are deliberately excluded: channel reservation bookkeeping
    /// has its own physical retirement owner and cannot follow Format values.
    pub(super) fn split_native_format(
        mut self,
        first: Live,
    ) -> Result<(Self, Self), (BudgetFailure, Self)> {
        if self.nn_unreserved != 0 || self.claim.nn_channels != 0 || self.operation.0.root.is_some()
        {
            return Err((BudgetFailure::InvalidClaim, self));
        }
        let original = self.claim.values();
        let selected = first.values();
        let mut rest = [0; 12];
        for index in 0..rest.len() {
            let Some(value) = original[index].checked_sub(selected[index]) else {
                return Err((BudgetFailure::InvalidClaim, self));
            };
            rest[index] = value;
        }
        let second = Live::from_values(rest);
        if first == Live::default() || second == Live::default() {
            return Err((BudgetFailure::InvalidClaim, self));
        }
        // Clone only this same account's reference count; no account or heap
        // allocation is created. Both drops sum to exactly the original debit.
        let other = Self {
            operation: self.operation.clone(),
            claim: second,
            nn_unreserved: 0,
        };
        self.claim = first;
        Ok((self, other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;

    #[test]
    fn native_split_conserves_every_dimension_and_retires_work_independently() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(10))
            .unwrap();
        let baseline = original.snapshot();
        let permit = original
            .reserve_live(
                Live {
                    bytes: 8192,
                    ipc_bytes: 4096,
                    tasks: 1,
                    queued_operations: 1,
                    ..Live::default()
                },
                Reservation::None,
            )
            .unwrap();
        let before = original.snapshot();
        let total = permit.claim();
        let work_claim = Live {
            bytes: 2048,
            ipc_bytes: 1024,
            tasks: 1,
            queued_operations: 1,
            ..Live::default()
        };
        let (work, values) = permit
            .split_native_format(work_claim)
            .unwrap_or_else(|_| panic!("same original split"));
        assert!(work.belongs_to(&original) && values.belongs_to(&original));
        assert_eq!(work.claim().add(values.claim()), Some(total));
        assert_eq!(original.snapshot().live, before.live);
        assert_eq!(original.snapshot().assigned, before.assigned);
        assert_eq!(original.snapshot().spent, before.spent);
        drop(work);
        assert_eq!(original.snapshot().live.tasks, baseline.live.tasks);
        assert_eq!(
            original.snapshot().live.queued_operations,
            baseline.live.queued_operations
        );
        assert!(original.snapshot().live.bytes > baseline.live.bytes);
        assert_eq!(values.claim().readers, 0);
        drop(values);
        assert_eq!(original.snapshot().live, baseline.live);
        assert_eq!(original.snapshot().assigned, before.assigned);
        assert_eq!(original.snapshot().spent, before.spent);
        assert!(!original.snapshot().accounting_fault);
    }

    #[test]
    fn invalid_split_returns_the_exact_original_permit_without_refund() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(10))
            .unwrap();
        let permit = original.reserve_owned(4096).unwrap();
        let before = original.snapshot();
        let claim = permit.claim();
        let (failure, permit) = permit
            .split_native_format(Live {
                tasks: 1,
                ..Live::default()
            })
            .err()
            .unwrap();
        assert_eq!(failure, BudgetFailure::InvalidClaim);
        assert_eq!(permit.claim(), claim);
        assert!(permit.belongs_to(&original));
        assert_eq!(original.snapshot().live, before.live);
        assert_eq!(original.snapshot().assigned, before.assigned);
        assert_eq!(original.snapshot().spent, before.spent);
        // This is retirement bookkeeping: cancellation prevents new work but
        // cannot prevent splitting already-paid physical retirement domains.
        original.close_admission();
        let (work, values) = permit
            .split_native_format(Live {
                bytes: 1024,
                ..Live::default()
            })
            .unwrap_or_else(|_| panic!("cleanup after admission closes"));
        assert_eq!(work.claim().add(values.claim()), Some(claim));
        drop((work, values));
        assert!(!original.snapshot().accounting_fault);
    }
}
