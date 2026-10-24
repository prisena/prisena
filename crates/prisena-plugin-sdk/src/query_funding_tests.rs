use super::*;
use datafusion::execution::config::SessionConfig;
use datafusion::execution::memory_pool::GreedyMemoryPool;
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use std::collections::HashMap;

#[derive(Debug)]
struct Pool {
    inner: GreedyMemoryPool,
    registrations: AtomicUsize,
}
impl fmt::Display for Pool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("funding-test-pool")
    }
}
impl MemoryPool for Pool {
    fn name(&self) -> &str {
        "funding-test-pool"
    }
    fn register(&self, _consumer: &MemoryConsumer) {
        self.registrations.fetch_add(1, Ordering::Relaxed);
    }
    fn unregister(&self, _consumer: &MemoryConsumer) {
        self.registrations.fetch_sub(1, Ordering::Relaxed);
    }
    fn grow(&self, r: &MemoryReservation, bytes: usize) {
        self.inner.grow(r, bytes);
    }
    fn shrink(&self, r: &MemoryReservation, bytes: usize) {
        self.inner.shrink(r, bytes);
    }
    fn try_grow(&self, r: &MemoryReservation, bytes: usize) -> Result<()> {
        self.inner.try_grow(r, bytes)
    }
    fn reserved(&self) -> usize {
        self.inner.reserved()
    }
}
fn new_pool(capacity: usize) -> Arc<Pool> {
    Arc::new(Pool {
        inner: GreedyMemoryPool::new(capacity),
        registrations: AtomicUsize::new(0),
    })
}
fn task(id: &str, config: SessionConfig, runtime: Arc<RuntimeEnv>) -> TaskContext {
    TaskContext::new(
        None,
        id.to_owned(),
        config,
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
        runtime,
    )
}
fn context(pool: &Arc<Pool>) -> TaskContext {
    let actual: Arc<dyn MemoryPool> = pool.clone();
    task(
        "query",
        SessionConfig::new(),
        RuntimeEnvBuilder::new()
            .with_memory_pool(actual)
            .build_arc()
            .unwrap(),
    )
}
fn p_controls() -> usize {
    fixed_controls::<PlanningEnvelope>(PLANNING_CONSUMER).unwrap()
}
fn w_controls() -> usize {
    fixed_controls::<WorkingEnvelope>(WORKING_CONSUMER).unwrap()
}

#[test]
fn planning_uses_the_actual_pool_before_controls_and_rolls_back_all_refusals() {
    let required = p_controls() + 500;
    let denied = new_pool(required - 1);
    let current = context(&denied);
    assert!(QueryPlanningOwner::admit(&current, required).is_err());
    assert_eq!(denied.reserved(), 0);
    assert_eq!(denied.registrations.load(Ordering::Relaxed), 0);
    assert!(QueryPlanningOwner::admit(&current, p_controls() - 1).is_err());
    assert_eq!(denied.reserved(), 0);
    assert_eq!(denied.registrations.load(Ordering::Relaxed), 0);
    let exact = new_pool(required);
    let current = context(&exact);
    let planning = QueryPlanningOwner::admit(&current, required).unwrap();
    assert_eq!(exact.reserved(), required);
    assert_eq!(exact.registrations.load(Ordering::Relaxed), 1);
    let all = planning.reserve(500).unwrap();
    assert!(matches!(planning.reserve(1), Err(FundingError::Capacity)));
    drop(planning);
    assert_eq!(exact.reserved(), required);
    drop(all);
    assert_eq!(exact.reserved(), 0);
    assert_eq!(exact.registrations.load(Ordering::Relaxed), 0);
}

#[test]
fn clones_share_one_original_fixed_ledger_and_never_reinitialize_capacity() {
    let p = p_controls() + 1;
    let w = w_controls() + 8;
    let pool = new_pool(p + w);
    let current = context(&pool);
    let planning = QueryPlanningOwner::admit(&current, p).unwrap();
    let original = QueryWorkingOwner::admit(&planning, &current, w).unwrap();
    let alias = original.clone();
    assert!(Arc::ptr_eq(&original.0, &alias.0));
    let five = original.reserve(5).unwrap();
    assert!(matches!(alias.reserve(4), Err(FundingError::Capacity)));
    assert_eq!(pool.reserved(), p + w);
    drop(five);
    let four = alias.reserve(4).unwrap();
    assert!(matches!(
        original.reserve(usize::MAX),
        Err(FundingError::Arithmetic)
    ));
    drop(planning);
    drop(original);
    drop(alias);
    assert_eq!(pool.reserved(), p + w);
    drop(four);
    assert_eq!(pool.reserved(), 0);
    assert_eq!(pool.registrations.load(Ordering::Relaxed), 0);
}

#[test]
fn simultaneous_alias_reservations_cannot_duplicate_the_original_grant() {
    let p = p_controls();
    let w = w_controls() + 8;
    let pool = new_pool(p + w);
    let current = context(&pool);
    let planning = QueryPlanningOwner::admit(&current, p).unwrap();
    let working = QueryWorkingOwner::admit(&planning, &current, w).unwrap();
    let start = std::sync::Barrier::new(3);
    let finish = std::sync::Barrier::new(3);
    let successes = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            let owner = working.clone();
            let start = &start;
            let finish = &finish;
            let successes = &successes;
            scope.spawn(move || {
                start.wait();
                let lease = owner.reserve(5);
                if lease.is_ok() {
                    successes.fetch_add(1, Ordering::Relaxed);
                }
                finish.wait();
                drop(lease);
            });
        }
        start.wait();
        finish.wait();
    });
    assert_eq!(successes.load(Ordering::Relaxed), 1);
    assert_eq!(working.0.ledger.live.load(Ordering::Relaxed), w_controls());
    drop(working);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn planning_plus_every_live_execution_uses_one_actual_pool() {
    let p = 4 * 1024;
    let w = 8 * 1024;
    let pool = new_pool(p + w);
    let current = context(&pool);
    let planning = QueryPlanningOwner::admit(&current, p).unwrap();
    let working = QueryWorkingOwner::admit(&planning, &current, w).unwrap();
    assert_eq!(pool.reserved(), p + w);
    assert!(QueryWorkingOwner::admit(&planning, &current, w).is_err());
    assert_eq!(pool.reserved(), p + w);
    assert_eq!(pool.registrations.load(Ordering::Relaxed), 2);
    drop(working);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
    assert_eq!(pool.registrations.load(Ordering::Relaxed), 0);
    let pool = new_pool(16 * 1024);
    let current = context(&pool);
    let planning = QueryPlanningOwner::admit(&current, 6 * 1024).unwrap();
    assert!(QueryWorkingOwner::admit(&planning, &current, 11 * 1024).is_err());
    assert_eq!(pool.reserved(), 6 * 1024);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn resource_context_checks_runtime_pool_and_exact_options_without_session_identity_claim() {
    let pool = new_pool(64 * 1024);
    let current = context(&pool);
    let planning = QueryPlanningOwner::admit(&current, 4096).unwrap();
    let different_id = task(
        "different-session",
        current.session_config().clone(),
        current.runtime_env(),
    );
    assert_ne!(current.session_id(), different_id.session_id());
    // Deliberate documented limit: this is resource funding, not ADR-0195's
    // complete Session/execution/source binding. No production ID getter used.
    assert_eq!(planning.validate_resource_context(&different_id), Ok(()));
    let working = QueryWorkingOwner::admit(&planning, &different_id, 4096).unwrap();
    assert_eq!(working.validate_resource_context(&current), Ok(()));
    drop(working);
    let foreign_runtime = context(&pool);
    assert_eq!(
        planning.validate_resource_context(&foreign_runtime),
        Err(FundingError::ResourceContext)
    );
    let foreign_pool = new_pool(64 * 1024);
    let foreign = context(&foreign_pool);
    assert_eq!(
        planning.validate_resource_context(&foreign),
        Err(FundingError::ResourceContext)
    );
    let changed = task(
        "query",
        current.session_config().clone().with_batch_size(1),
        current.runtime_env(),
    );
    assert_eq!(
        planning.validate_resource_context(&changed),
        Err(FundingError::ResourceContext)
    );
    let before = pool.reserved();
    assert!(QueryWorkingOwner::admit(&planning, &changed, 4096).is_err());
    assert_eq!(pool.reserved(), before);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
    assert_eq!(foreign_pool.reserved(), 0);
}

struct LeasedBytes {
    bytes: Vec<u8>,
    _lease: WorkingLease,
}
impl AsRef<[u8]> for LeasedBytes {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
#[test]
fn real_bytes_alias_keeps_both_charges_after_source_owners_and_runtime_are_gone() {
    let pool = new_pool(32 * 1024);
    let current = context(&pool);
    let weak = Arc::downgrade(&current.runtime_env());
    let planning = QueryPlanningOwner::admit(&current, 4096).unwrap();
    let metadata = planning.reserve(100).unwrap();
    let working = QueryWorkingOwner::admit(&planning, &current, 4096).unwrap();
    // Bytes::from_owner stores one AtomicUsize plus owner (source bytes1.12.1).
    let owner_layout = Layout::new::<AtomicUsize>()
        .extend(Layout::new::<LeasedBytes>())
        .unwrap()
        .0
        .pad_to_align()
        .size();
    let lease = working.reserve(32 + owner_layout).unwrap();
    let bytes = bytes::Bytes::from_owner(LeasedBytes {
        bytes: vec![7; 32],
        _lease: lease,
    });
    let alias = bytes.clone();
    drop(bytes);
    drop(working);
    drop(planning);
    drop(current);
    assert!(
        weak.upgrade().is_none(),
        "funding cannot retain runtime/store cycles"
    );
    assert_eq!(pool.reserved(), 8192);
    assert_eq!(&alias[..], &[7; 32]);
    drop(alias);
    assert_eq!(pool.reserved(), 4096, "independent metadata alias keeps P");
    drop(metadata);
    assert_eq!(pool.reserved(), 0);
    assert_eq!(pool.registrations.load(Ordering::Relaxed), 0);
}

#[test]
fn zero_logical_leases_hold_only_the_original_charge_and_grant_no_capacity() {
    let pool = new_pool(p_controls());
    let current = context(&pool);
    let planning = QueryPlanningOwner::admit(&current, p_controls()).unwrap();
    let zero = planning.reserve(0).unwrap();
    assert!(matches!(planning.reserve(1), Err(FundingError::Capacity)));
    drop(planning);
    assert_eq!(pool.reserved(), p_controls());
    drop(zero);
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn logical_clone_reserve_refusal_release_and_resource_validation_allocate_no_heap() {
    let pool = new_pool(16 * 1024);
    let current = context(&pool);
    let planning = QueryPlanningOwner::admit(&current, 4096).unwrap();
    let working = QueryWorkingOwner::admit(&planning, &current, 4096).unwrap();
    let (_, stats) = crate::funding_test_alloc::measure(|| {
        let alias = working.clone();
        let lease = alias.reserve(100).unwrap();
        assert_eq!(alias.validate_resource_context(&current), Ok(()));
        assert!(matches!(
            working.reserve(usize::MAX),
            Err(FundingError::Arithmetic)
        ));
        drop(lease);
        drop(alias);
    });
    assert_eq!(stats.calls, 0, "{stats:?}");
    assert_eq!(stats.live, 0);
    drop(working);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn actual_sdk_owner_layouts_fit_the_prepaid_controls_beyond_framework_registration() {
    // Each public admission necessarily registers DF framework control first.
    // This epoch measures those allocations too, so it must fit the retained
    // name/registration/SDK owner source terms, not an unexplained margin.
    let pool = new_pool(16 * 1024);
    let current = context(&pool);
    let (quoted, quote_measure) =
        crate::funding_test_alloc::measure(|| QueryPlanningOwner::control_bytes().unwrap());
    assert_eq!(
        quote_measure.calls, 0,
        "the owner quote precedes constructors"
    );
    let (planning, measured) =
        crate::funding_test_alloc::measure(|| QueryPlanningOwner::admit(&current, 4096).unwrap());
    assert_eq!(
        quoted,
        planning.logical_live(),
        "actual initial subdivision equals its pure quote"
    );
    assert!(measured.calls > 0);
    assert!(
        measured.peak <= p_controls(),
        "{measured:?}; controls {}",
        p_controls()
    );
    let (working, measured) = crate::funding_test_alloc::measure(|| {
        QueryWorkingOwner::admit(&planning, &current, 4096).unwrap()
    });
    assert!(measured.calls > 0);
    assert!(
        measured.peak <= w_controls(),
        "{measured:?}; controls {}",
        w_controls()
    );
    drop(working);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}
