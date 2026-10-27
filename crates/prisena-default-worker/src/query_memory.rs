//! Compose one actual engine pool with its authoritative Query or local account.

use std::sync::{Arc, Mutex, MutexGuard};

use datafusion::error::{DataFusionError, Result};
use datafusion::execution::memory_pool::{
    MemoryConsumer, MemoryLimit, MemoryPool, MemoryReservation,
};
use prisena_format_worker_runtime::{
    LocalExecutionError, LocalExecutionHandle, QueryMemoryAccount, QueryMemoryError,
};

/// A private bridge: each pool charges exactly one original runtime account.
/// This does not construct an account, own retirement, or borrow another cohort.
enum MemoryAccount {
    Query(QueryMemoryAccount),
    Local(LocalExecutionHandle),
}

impl MemoryAccount {
    fn local_error(error: LocalExecutionError) -> QueryMemoryError {
        match error {
            LocalExecutionError::Capacity => QueryMemoryError::Capacity,
            LocalExecutionError::Invariant => QueryMemoryError::Invariant,
        }
    }
    fn register(&self, consumer: u64) -> Result<(), QueryMemoryError> {
        match self {
            Self::Query(account) => account.register(consumer),
            Self::Local(account) => account.register(consumer).map_err(Self::local_error),
        }
    }
    fn unregister(&self, consumer: u64) -> Result<(), QueryMemoryError> {
        match self {
            Self::Query(account) => account.unregister(consumer),
            Self::Local(account) => account.unregister(consumer).map_err(Self::local_error),
        }
    }
    fn grow(&self, consumer: u64, bytes: u64, fallible: bool) -> Result<(), QueryMemoryError> {
        match self {
            Self::Query(account) => account.grow(consumer, bytes, fallible),
            Self::Local(account) => account
                .grow(consumer, bytes, fallible)
                .map_err(Self::local_error),
        }
    }
    fn shrink(&self, consumer: u64, bytes: u64) -> Result<(), QueryMemoryError> {
        match self {
            Self::Query(account) => account.shrink(consumer, bytes),
            Self::Local(account) => account.shrink(consumer, bytes).map_err(Self::local_error),
        }
    }
    fn reserved(&self) -> u64 {
        match self {
            Self::Query(account) => account.reserved(),
            Self::Local(account) => account.usage().reserved,
        }
    }
    fn limit(&self) -> Option<u64> {
        match self {
            Self::Query(account) => account.limit(),
            Self::Local(account) => Some(account.profile().memory_bytes()),
        }
    }
    fn poison(&self) {
        match self {
            Self::Query(account) => account.poison(),
            Self::Local(account) => account.poison(),
        }
    }
    fn name(&self) -> &'static str {
        match self {
            Self::Query(_) => "QueryMemoryPool",
            Self::Local(_) => "LocalLiveReadMemoryPool",
        }
    }
    fn capacity_error(&self) -> &'static str {
        match self {
            Self::Query(_) => "Worker Query memory reservation capacity is exhausted",
            Self::Local(_) => "Worker local LiveRead memory reservation capacity is exhausted",
        }
    }
    fn invariant_error(&self) -> &'static str {
        match self {
            Self::Query(_) => "Query resource accounting is unsafe",
            Self::Local(_) => "Local LiveRead resource accounting is unsafe",
        }
    }
}

pub(crate) struct QueryMemoryPool {
    local: Arc<dyn MemoryPool>,
    account: MemoryAccount,
    /// This gate is always outermost. Local pool methods release their locks
    /// before a ledger method is called; no local and shared lock is held
    /// together. Fallible growth is local-first with rollback, while
    /// infallible changes validate the account before touching the local pool.
    /// No runtime state, progress callback or I/O is entered under these locks.
    transaction: Mutex<()>,
}

impl std::fmt::Debug for QueryMemoryPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct(self.account.name())
            .field("reserved", &self.account.reserved())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Display for QueryMemoryPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}({})", self.account.name(), self.local)
    }
}

impl QueryMemoryPool {
    /// Only the concrete Worker pool can authenticate its original Query
    /// ledger/account. A matching name or current byte count is insufficient.
    pub(crate) fn is_query_account(&self, actual: &QueryMemoryAccount) -> bool {
        matches!(&self.account, MemoryAccount::Query(account) if account.is_same_account(actual))
    }

    pub(crate) fn new(local: Arc<dyn MemoryPool>, account: QueryMemoryAccount) -> Self {
        Self {
            local,
            account: MemoryAccount::Query(account),
            transaction: Mutex::new(()),
        }
    }

    pub(crate) fn for_local(local: Arc<dyn MemoryPool>, account: LocalExecutionHandle) -> Self {
        Self {
            local,
            account: MemoryAccount::Local(account),
            transaction: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.transaction.lock().unwrap_or_else(|poison| {
            self.account.poison();
            poison.into_inner()
        })
    }

    fn invariant_error(&self) -> DataFusionError {
        DataFusionError::Internal(self.account.invariant_error().into())
    }
}

impl MemoryPool for QueryMemoryPool {
    fn name(&self) -> &str {
        self.account.name()
    }
    fn register(&self, consumer: &MemoryConsumer) {
        let _transaction = self.lock();
        if self.account.register(consumer.id() as u64).is_ok() {
            self.local.register(consumer);
        }
    }

    fn unregister(&self, consumer: &MemoryConsumer) {
        let _transaction = self.lock();
        self.local.unregister(consumer);
        let _ = self.account.unregister(consumer.id() as u64);
    }

    fn grow(&self, reservation: &MemoryReservation, additional: usize) {
        let _transaction = self.lock();
        // MemoryPool::grow cannot reject capacity. Record growth before
        // touching the inner pool, including local profile overrun (Ok plus
        // epoch fault). Query overcommit keeps its existing separate policy.
        if self
            .account
            .grow(reservation.consumer().id() as u64, additional as u64, false)
            .is_ok()
        {
            self.local.grow(reservation, additional);
        }
    }

    fn try_grow(&self, reservation: &MemoryReservation, additional: usize) -> Result<()> {
        let _transaction = self.lock();
        self.local.try_grow(reservation, additional)?;
        match self
            .account
            .grow(reservation.consumer().id() as u64, additional as u64, true)
        {
            Ok(()) => Ok(()),
            Err(error) => {
                // The local pool is private to this Query and serialized by
                // this gate. Failed shared admission changes neither ledger.
                self.local.shrink(reservation, additional);
                match error {
                    QueryMemoryError::Capacity => Err(DataFusionError::ResourcesExhausted(
                        self.account.capacity_error().into(),
                    )),
                    QueryMemoryError::Invariant => Err(self.invariant_error()),
                }
            }
        }
    }

    fn shrink(&self, reservation: &MemoryReservation, shrink: usize) {
        let _transaction = self.lock();
        if self
            .account
            .shrink(reservation.consumer().id() as u64, shrink as u64)
            .is_ok()
        {
            self.local.shrink(reservation, shrink);
        }
    }

    fn reserved(&self) -> usize {
        usize::try_from(self.account.reserved()).unwrap_or(usize::MAX)
    }

    fn memory_limit(&self) -> MemoryLimit {
        match (self.local.memory_limit(), self.account.limit()) {
            (MemoryLimit::Finite(local), Some(shared)) => {
                MemoryLimit::Finite(local.min(usize::try_from(shared).unwrap_or(usize::MAX)))
            }
            (_, Some(shared)) => MemoryLimit::Finite(usize::try_from(shared).unwrap_or(usize::MAX)),
            (local, None) => local,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::execution::memory_pool::GreedyMemoryPool;
    use prisena_format_worker_runtime::QueryMemoryLedger;

    fn pool(
        ledger: &Arc<QueryMemoryLedger>,
        job: &str,
        capacity: usize,
    ) -> (Arc<dyn MemoryPool>, Arc<dyn MemoryPool>, QueryMemoryAccount) {
        let account = ledger.open(job).unwrap();
        let local: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(capacity));
        (
            Arc::new(QueryMemoryPool::new(Arc::clone(&local), account.clone())),
            local,
            account,
        )
    }

    #[test]
    fn actual_reservations_roll_back_local_on_shared_refusal_and_preserve_local_refusal() {
        let ledger = Arc::new(QueryMemoryLedger::default());
        ledger.activate(Some(100)).unwrap();
        let (first, first_local, a) = pool(&ledger, "a", 200);
        let (second, second_local, b) = pool(&ledger, "b", 20);
        let first_reservation = MemoryConsumer::new("same-name").register(&first);
        let second_reservation = MemoryConsumer::new("same-name").register(&second);
        first_reservation.try_grow(90).unwrap();
        assert!(matches!(
            second_reservation.try_grow(25),
            Err(DataFusionError::ResourcesExhausted(_))
        ));
        assert_eq!(second_local.reserved(), 0);
        // Local success followed by shared refusal must not leave 15 locally.
        assert!(matches!(
            second_reservation.try_grow(15),
            Err(DataFusionError::ResourcesExhausted(_))
        ));
        assert_eq!(second_local.reserved(), 0);
        assert_eq!(b.reserved(), 0);
        assert_eq!(ledger.usage().reserved, 90);
        assert_eq!(first_local.reserved(), 90);
        assert!(matches!(second.memory_limit(), MemoryLimit::Finite(20)));
        drop(first_reservation);
        drop(second_reservation);
        a.verify_zero().unwrap();
        b.verify_zero().unwrap();
        a.close().unwrap();
        b.close().unwrap();
        assert_eq!(ledger.usage().reserved, 0);
    }

    #[test]
    fn splits_share_one_registration_and_infallible_growth_is_not_silently_limited() {
        let ledger = Arc::new(QueryMemoryLedger::default());
        ledger.activate(Some(100)).unwrap();
        let (pool, local, account) = pool(&ledger, "a", 100);
        let reservation = MemoryConsumer::new("build").register(&pool);
        reservation.try_grow(80).unwrap();
        let split = reservation.split(30);
        let empty = reservation.new_empty();
        assert_eq!(ledger.usage().registrations, 1);
        empty.grow(50);
        assert_eq!(ledger.usage().reserved, 130);
        assert_eq!(local.reserved(), 130);
        assert!(ledger.usage().overcommitted);
        drop(split);
        drop(empty);
        drop(reservation);
        account.verify_zero().unwrap();
        account.close().unwrap();
        assert_eq!(ledger.usage().registrations, 0);
        assert!(!ledger.usage().overcommitted);
    }

    #[tokio::test]
    async fn actual_hash_join_plan_holds_a_reservation_after_stream_and_context_exit() {
        use datafusion::arrow::array::UInt64Array;
        use datafusion::arrow::datatypes::{DataType, Field, Schema};
        use datafusion::arrow::record_batch::RecordBatch;
        use datafusion::execution::runtime_env::RuntimeEnvBuilder;
        use datafusion::physical_plan::{collect, displayable};
        use datafusion::prelude::{SessionConfig, SessionContext};

        for retain_plan in [false, true] {
            let ledger = Arc::new(QueryMemoryLedger::default());
            ledger.activate(Some(1024 * 1024)).unwrap();
            let (pool, _, account) = pool(&ledger, "hash-join", 1024 * 1024);
            let context = SessionContext::new_with_config_rt(
                SessionConfig::new().with_target_partitions(1),
                Arc::new(
                    RuntimeEnvBuilder::new()
                        .with_memory_pool(pool)
                        .build()
                        .unwrap(),
                ),
            );
            let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
            let batch = RecordBatch::try_new(
                schema,
                vec![Arc::new(UInt64Array::from_iter_values(0..1000))],
            )
            .unwrap();
            context.register_batch("data", batch).unwrap();
            let frame = context
                .sql("SELECT COUNT(*) FROM data a JOIN data b ON a.id=b.id")
                .await
                .unwrap();
            let plan = frame.create_physical_plan().await.unwrap();
            assert!(
                displayable(plan.as_ref())
                    .indent(false)
                    .to_string()
                    .contains("HashJoinExec")
            );
            let rows = collect(Arc::clone(&plan), context.task_ctx())
                .await
                .unwrap();
            assert_eq!(rows[0].num_rows(), 1);
            drop(rows);
            drop(frame);
            drop(context);
            assert!(
                account.reserved() > 0,
                "real cached HashJoin build reservation survives through the plan Arc"
            );
            if retain_plan {
                // Mutation: leaving the actual executed plan retained must
                // trip the independent cleanup guard, not fake a counter.
                assert_eq!(account.verify_zero(), Err(QueryMemoryError::Invariant));
                assert!(ledger.usage().fault);
                assert!(ledger.usage().reserved > 0);
                drop(plan);
                assert!(
                    ledger.usage().fault,
                    "dropping later cannot unpoison the epoch"
                );
            } else {
                drop(plan);
                account.verify_zero().unwrap();
                account.close().unwrap();
                assert_eq!(ledger.usage().reserved, 0);
                assert_eq!(ledger.usage().registrations, 0);
            }
        }
    }

    #[cfg(all(target_os = "macos", target_pointer_width = "64"))]
    #[tokio::test]
    async fn actual_sdk_funding_composes_planning_and_execution_in_the_worker_cohort() {
        use datafusion::arrow::datatypes::{DataType, Field, Schema};
        use datafusion::execution::runtime_env::RuntimeEnvBuilder;
        use datafusion::prelude::{SessionConfig, SessionContext};
        use futures_util::StreamExt;
        use prisena_plugin_sdk::blocking_source::funded_blocking_batch_source;
        use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
        use std::sync::atomic::{AtomicUsize, Ordering};
        const MIB: usize = 1024 * 1024;
        for (capacity, p, w, admitted) in [
            (12 * MIB, 4 * MIB, 8 * MIB, true),
            (16 * MIB, 6 * MIB, 11 * MIB, false),
        ] {
            let ledger = Arc::new(QueryMemoryLedger::default());
            ledger.activate(Some(capacity as u64)).unwrap();
            let (pool, local, account) = pool(&ledger, "sdk-funded", capacity);
            let context = SessionContext::new_with_config_rt(
                SessionConfig::new(),
                RuntimeEnvBuilder::new()
                    .with_memory_pool(Arc::clone(&pool))
                    .build_arc()
                    .unwrap(),
            );
            let planning = QueryPlanningOwner::admit(&context.task_ctx(), p).unwrap();
            let held = Arc::new(Mutex::new(None));
            drop(held.lock().unwrap());
            let outside = Arc::clone(&held);
            let calls = Arc::new(AtomicUsize::new(0));
            let observed = Arc::clone(&calls);
            let schema = Arc::new(Schema::new(vec![Field::new(
                "value",
                DataType::Int64,
                false,
            )]));
            let source =
                funded_blocking_batch_source(schema, w, planning.clone(), move |_, _, working| {
                    observed.fetch_add(1, Ordering::Relaxed);
                    *outside.lock().unwrap() = Some(working);
                    Ok(Box::new(std::iter::empty()))
                })
                .unwrap();
            let mut stream = source.execute(context.task_ctx());
            let result = stream.next().await;
            if admitted {
                assert!(result.is_none());
                assert_eq!(calls.load(Ordering::Relaxed), 1);
                assert_eq!(local.reserved(), p + w);
                assert_eq!(ledger.usage().reserved, (p + w) as u64);
                let mut second = source.execute(context.task_ctx());
                assert!(second.next().await.unwrap().is_err());
                drop(second);
                assert_eq!(calls.load(Ordering::Relaxed), 1);
                assert_eq!(ledger.usage().registrations, 2);
            } else {
                assert!(result.unwrap().is_err());
                assert_eq!(calls.load(Ordering::Relaxed), 0);
                assert_eq!(local.reserved(), p);
                assert_eq!(ledger.usage().reserved, p as u64);
                assert_eq!(ledger.usage().registrations, 1);
            }
            let drain = source.drain.clone();
            drain.close_and_wait().await.unwrap();
            drop(stream);
            drop(source);
            drop(planning);
            drop(context);
            if admitted {
                assert_eq!(pool.reserved(), p + w);
                drop(held.lock().unwrap().take());
            }
            assert_eq!(pool.reserved(), p, "last declaration/drain clone retains P");
            drop(drain);
            assert_eq!(local.reserved(), 0);
            assert_eq!(ledger.usage().reserved, 0);
            assert_eq!(ledger.usage().registrations, 0);
            account.verify_zero().unwrap();
            account.close().unwrap();
        }
    }
}
