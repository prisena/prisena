//! One CPU/output encoding W admission on an already authenticated actual Task
//! and original P. This token is not source/Job/account or row authority.
//! Native ordinary/Local witnesses must authenticate those before binding it.
use crate::query_funding::{
    FundingError, QueryPlanningOwner, QueryWorkingOwner, working_control_bytes,
};
use datafusion::error::Result;
use datafusion::execution::TaskContext;
use std::sync::{Arc, Weak};

/// A stack-owned one-use binding to the caller's actual Task allocation and
/// original P owner. No new runtime/thread/pool/account or heap is constructed.
/// Existing planning admission still proves resources only; the exact Task
/// identity here comes from this explicit bind point and the native witness.
pub struct QueryEncodingScope {
    planning: QueryPlanningOwner,
    actual: Weak<TaskContext>,
    capacity: usize,
    entered: bool,
}
impl QueryEncodingScope {
    /// Bind only after actual ordinary-Job or LocalLiveRead witness validation.
    /// Capacity is the caller's frozen source policy, never an observed invoice.
    /// Actual encoder scratch requests still reserve subleases before allocation.
    pub fn bind(
        original: &QueryPlanningOwner,
        actual: &Arc<TaskContext>,
        frozen_working_bytes: usize,
    ) -> std::result::Result<Self, FundingError> {
        original.validate_resource_context(actual)?;
        if frozen_working_bytes > isize::MAX as usize {
            return Err(FundingError::Arithmetic);
        }
        if frozen_working_bytes < working_control_bytes(0)? {
            return Err(FundingError::ControlStorage);
        }
        Ok(Self {
            planning: original.clone(),
            actual: Arc::downgrade(actual),
            capacity: frozen_working_bytes,
            entered: false,
        })
    }
    /// Admit from the SAME original P/pool/account and exact Task. An attempted
    /// entry consumes this private one-use token even on a refusal; no retry,
    /// foreign P, resource-equivalent Task or replacement successful scope is
    /// fabricated. This is a CPU-only W scope, with zero source-driver bytes.
    pub fn enter(
        &mut self,
        current: &QueryPlanningOwner,
        actual: &Arc<TaskContext>,
    ) -> Result<QueryWorkingOwner> {
        if self.entered {
            return Err(FundingError::ResourceContext.execution_error());
        }
        self.entered = true;
        if !self.planning.shares_owner(current)
            || !Weak::ptr_eq(&self.actual, &Arc::downgrade(actual))
        {
            return Err(FundingError::ResourceContext.execution_error());
        }
        self.planning
            .validate_resource_context(actual)
            .map_err(FundingError::execution_error)?;
        // Reuse the actual source working admission: a MemoryConsumer on the
        // actual Task pool, existing envelope/ledger controls and original P.
        // It starts no source factory, producer, queued activity or executor.
        QueryWorkingOwner::admit_with_driver(&self.planning, actual, self.capacity, 0)
    }
    /// Whether the token has consumed its single entry attempt. Outstanding
    /// W leases can still legitimately retain the original account until their
    /// last actual alias drops; this flag is not account-zero or source drain.
    pub fn is_finalized(&self) -> bool {
        self.entered
    }
}

#[cfg(all(test, target_os = "macos", target_pointer_width = "64"))]
mod tests {
    use super::*;
    use crate::query_funding::WorkingLease;
    use datafusion::execution::{
        config::SessionConfig,
        context::SessionContext,
        memory_pool::{GreedyMemoryPool, MemoryPool},
        runtime_env::RuntimeEnvBuilder,
    };
    fn context(capacity: usize) -> (Arc<dyn MemoryPool>, SessionContext) {
        let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(capacity));
        let runtime = RuntimeEnvBuilder::new()
            .with_memory_pool(pool.clone())
            .build_arc()
            .unwrap();
        (
            pool,
            SessionContext::new_with_config_rt(SessionConfig::new(), runtime),
        )
    }
    #[test]
    fn bind_is_allocation_free_and_never_admits_working_bytes_or_changes_old_resource_identity() {
        let (pool, current) = context(128 * 1024);
        let task = current.task_ctx();
        let p = QueryPlanningOwner::admit(&task, 32 * 1024).unwrap();
        let equivalent = current.task_ctx();
        assert!(p.validate_resource_context(&equivalent).is_ok());
        assert!(!Arc::ptr_eq(&task, &equivalent));
        let (scope, sample) =
            crate::funding_test_alloc::measure(|| QueryEncodingScope::bind(&p, &task, 16 * 1024));
        assert_eq!(sample.calls, 0);
        assert!(!scope.unwrap().is_finalized());
        assert_eq!(pool.reserved(), 32 * 1024);
        drop(p);
        assert_eq!(pool.reserved(), 0);
    }
    #[test]
    fn equivalent_foreign_task_and_foreign_p_both_refuse_without_a_working_admission() {
        let (pool, current) = context(128 * 1024);
        let task = current.task_ctx();
        let other = current.task_ctx();
        let p = QueryPlanningOwner::admit(&task, 32 * 1024).unwrap();
        let foreign = QueryPlanningOwner::admit(&task, 32 * 1024).unwrap();
        assert!(p.validate_resource_context(&other).is_ok());
        let mut task_scope = QueryEncodingScope::bind(&p, &task, 16 * 1024).unwrap();
        assert!(task_scope.enter(&p, &other).is_err());
        assert!(task_scope.is_finalized());
        assert!(task_scope.enter(&p, &task).is_err());
        let mut p_scope = QueryEncodingScope::bind(&p, &task, 16 * 1024).unwrap();
        assert!(p_scope.enter(&foreign, &task).is_err());
        assert!(p_scope.is_finalized());
        assert_eq!(pool.reserved(), 64 * 1024);
        drop(task_scope);
        drop(p_scope);
        drop(foreign);
        drop(p);
        assert_eq!(pool.reserved(), 0);
    }
    #[test]
    fn overflow_and_too_small_controls_refuse_before_any_new_scope_allocation() {
        let (pool, current) = context(128 * 1024);
        let task = current.task_ctx();
        let p = QueryPlanningOwner::admit(&task, 32 * 1024).unwrap();
        for (bytes, reason) in [
            (usize::MAX, FundingError::Arithmetic),
            (
                working_control_bytes(0).unwrap() - 1,
                FundingError::ControlStorage,
            ),
        ] {
            let (result, sample) =
                crate::funding_test_alloc::measure(|| QueryEncodingScope::bind(&p, &task, bytes));
            assert!(matches!(result,Err(e) if e==reason));
            assert_eq!(sample.calls, 0);
        }
        assert_eq!(pool.reserved(), 32 * 1024);
        drop(p);
        assert_eq!(pool.reserved(), 0);
    }
    #[test]
    fn actual_pool_capacity_refusal_finalizes_attempt_without_new_allowance_or_account() {
        let (pool, current) = context(32 * 1024);
        let task = current.task_ctx();
        let p = QueryPlanningOwner::admit(&task, 24 * 1024).unwrap();
        let mut scope = QueryEncodingScope::bind(&p, &task, 16 * 1024).unwrap();
        assert!(scope.enter(&p, &task).is_err());
        assert!(scope.is_finalized());
        assert_eq!(pool.reserved(), 24 * 1024);
        drop(scope);
        drop(p);
        assert_eq!(pool.reserved(), 0);
    }
    struct Bytes {
        data: Vec<u8>,
        _fee: WorkingLease,
    }
    #[test]
    fn actual_original_w_payload_and_lease_aliases_keep_p_after_token_and_context_drop_until_last_alias()
     {
        let (pool, current) = context(128 * 1024);
        let task = current.task_ctx();
        let pbytes = 16 * 1024;
        let p = QueryPlanningOwner::admit(&task, pbytes).unwrap();
        let payload = 4096;
        let arc = std::alloc::Layout::new::<[usize; 2]>()
            .extend(std::alloc::Layout::new::<Bytes>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        let quote = payload + arc;
        let wbytes = working_control_bytes(0).unwrap() + quote;
        let mut scope = QueryEncodingScope::bind(&p, &task, wbytes).unwrap();
        let work = scope.enter(&p, &task).unwrap();
        assert!(scope.is_finalized());
        assert!(scope.enter(&p, &task).is_err());
        assert!(matches!(
            work.reserve(quote + 1),
            Err(FundingError::Capacity)
        ));
        let fee = work.reserve(quote).unwrap();
        let original = Arc::new(Bytes {
            data: vec![7; payload],
            _fee: fee,
        });
        let alias = original.clone();
        drop(original);
        drop(work);
        drop(scope);
        drop(p);
        drop(task);
        drop(current);
        assert_eq!(pool.reserved(), pbytes + wbytes);
        assert_eq!(alias.data.len(), payload);
        drop(alias);
        assert_eq!(pool.reserved(), 0);
    }
}
