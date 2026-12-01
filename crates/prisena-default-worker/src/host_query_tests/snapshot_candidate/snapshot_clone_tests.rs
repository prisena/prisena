//! Snapshot component regressions included by the shared Worker test suite.
//! Every engine context below is the existing central actual Host Job context.
use super::*;
use datafusion::common::alias::AliasGenerator;
use datafusion::dataframe::DataFrame;
use datafusion::execution::context::SessionState;
use datafusion::logical_expr::{LogicalPlan, LogicalPlanBuilder};
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;

#[path = "allocation_trace.rs"]
pub(in crate::host_query_tests) mod allocation_trace;
#[path = "snapshot_quote.rs"]
mod snapshot_quote;
use allocation_trace as trace;
use snapshot_quote::{
    DefaultFormatSet, SnapshotComponentQuote, arc_bytes, quote_fresh_snapshot_component,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Experiment {
    ColdWarm,
    OneLessLogical,
    OneLessPool,
    ErrorLastAlias,
    ActualReadTable,
    RejectOpaque,
    RejectMapHistory,
}
#[derive(Clone, Copy, Debug, Default)]
struct ComponentReport {
    quote_bytes: usize,
    clone_bytes: usize,
    mark_bytes: usize,
    box_bytes: usize,
    clone_requests: usize,
    clone_calls: usize,
    rounds: usize,
    reserved_after: usize,
    owner_drop_reserved: usize,
    watched_deallocations: [bool; 2],
    final_owner_drops: usize,
    full_read_table_bytes: usize,
}
struct SnapshotProbeAdapter {
    delegate: LocalAdapter,
    experiment: Experiment,
    report: Mutex<Option<ComponentReport>>,
}
impl DefaultFormatAdapter for SnapshotProbeAdapter {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.delegate.local_live_read_profile(operation)
    }
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.delegate.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.delegate.execute(job, context)
    }
    fn release_session(&self, id: &str) {
        self.delegate.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.delegate.release_owner(owner);
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        assert_eq!(job.operation_key, "parquet.preview.v1");
        context.check_cancelled()?;
        let account = job
            .local_execution
            .as_ref()
            .expect("actual local account")
            .clone();
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        assert!(
            job.query_memory.is_none()
                && job.query_settings.is_none()
                && job.query_resources.is_none()
        );
        assert_eq!(
            actual.task_context.memory_pool().name(),
            "LocalLiveReadMemoryPool"
        );
        let probe = &self.delegate.0;
        {
            let mut observed = probe.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        // TEST-ONLY observation of the ACTUAL DF library's two factory features.
        // This getter allocates its lowercase name: intentionally outside both
        // the pure census trace and the paid snapshot experiment. It does not
        // grant/replace the required compiler-artifact feature provenance gate.
        let formats = observed_test_formats(&actual);
        if matches!(
            self.experiment,
            Experiment::RejectOpaque | Experiment::RejectMapHistory
        ) {
            let handle = actual.session.state_ref();
            {
                let mut state = handle.write();
                if self.experiment == Experiment::RejectOpaque {
                    state
                        .table_options_mut()
                        .extensions
                        .insert(NeverCloneSnapshotExtension);
                } else {
                    state
                        .table_options_mut()
                        .parquet
                        .key_value_metadata
                        .insert("unproved-history".into(), Some("v".into()));
                }
            }
            let (result, trace) =
                trace::capture(|| quote_fresh_snapshot_component(&actual, formats));
            let expected = if self.experiment == Experiment::RejectOpaque {
                snapshot_quote::SnapshotError::OpaqueTableExtension
            } else {
                snapshot_quote::SnapshotError::UnprovedMapHistory
            };
            assert_eq!(result.unwrap_err(), expected);
            assert_eq!(trace.count, 0, "rejected census materialized a clone");
            assert_eq!(actual.task_context.memory_pool().reserved(), 0);
            // The trap is dropped with the actual central context without
            // cloning; that context is never published to another owner.
            *self.report.lock().unwrap() = Some(ComponentReport::default());
            return Err(AdapterFailure::new(
                "snapshotComponentProfileRefused",
                "mechanism-only",
            ));
        }
        let (quote, census_trace) =
            trace::capture(|| quote_fresh_snapshot_component(&actual, formats).unwrap());
        assert_eq!(
            census_trace.count, 0,
            "prior public borrowed census allocated"
        );
        assert_eq!(
            quote.requires.len(),
            4,
            "independent proof gates remain explicit"
        );
        let mut report = ComponentReport {
            quote_bytes: quote.total().unwrap(),
            ..Default::default()
        };
        match self.experiment {
            Experiment::ColdWarm => {
                for _ in 0..2 {
                    let (frame, owner, sample) = paid_component_frame(&actual, quote);
                    report.clone_bytes = sample.clone_bytes;
                    report.mark_bytes = sample.mark_bytes;
                    report.box_bytes = sample.box_bytes;
                    report.clone_requests = sample.clone_requests;
                    report.clone_calls += 1;
                    report.rounds += 1;
                    drop(frame);
                    drop(owner);
                    assert_eq!(actual.task_context.memory_pool().reserved(), 0);
                }
            }
            Experiment::OneLessLogical => {
                let component = quote.total().unwrap() + arc_bytes::<Payment>().unwrap();
                let controls = QueryPlanningOwner::control_bytes().unwrap();
                let planning =
                    QueryPlanningOwner::admit(actual.task_context, controls + component - 1)
                        .unwrap();
                let (reservation, before_clone) =
                    trace::capture(|| component_frame_from_prior(&actual, quote, planning, 0));
                assert!(
                    reservation.is_err(),
                    "one-less original subdivision accepted"
                );
                assert_eq!(
                    before_clone.count, 0,
                    "failed logical prepayment materialized a payload"
                );
                assert_eq!(report.clone_calls, 0);
                drop(reservation);
            }
            Experiment::OneLessPool => {
                let component = quote.total().unwrap() + arc_bytes::<Payment>().unwrap();
                let full = QueryPlanningOwner::control_bytes().unwrap() + component;
                let capacity = usize::try_from(account.profile().memory_bytes()).unwrap();
                let hog = MemoryConsumer::new("snapshot-component-one-less-actual-pool")
                    .register(actual.task_context.memory_pool());
                hog.try_grow(capacity.checked_sub(full).unwrap() + 1)
                    .unwrap();
                let refused = QueryPlanningOwner::admit(actual.task_context, full);
                assert!(
                    refused.is_err(),
                    "actual original pool accepted one-less remaining capacity"
                );
                assert_eq!(report.clone_calls, 0);
                drop(refused);
                drop(hog);
            }
            Experiment::ErrorLastAlias => {
                let extra = std::mem::size_of::<OwnedSnapshotFailure>()
                    + arc_bytes::<datafusion::error::DataFusionError>().unwrap();
                let expected_p = QueryPlanningOwner::control_bytes().unwrap()
                    + quote.total().unwrap()
                    + arc_bytes::<Payment>().unwrap()
                    + extra;
                let (frame, owner, sample) = paid_component_frame_with_extra(&actual, quote, extra);
                let tail_receipt = Arc::new(Mutex::new(TailReceipt::default()));
                trace::watch([sample.box_address, sample.alias_address]);
                let (failure, error_trace) = trace::capture(|| {
                    Arc::new(datafusion::error::DataFusionError::External(Box::new(
                        OwnedSnapshotFailure {
                            _frame: frame,
                            _tail: Tail {
                                pool: actual.task_context.memory_pool().clone(),
                                receipt: tail_receipt.clone(),
                            },
                            _payment: owner,
                        },
                    )))
                });
                assert_eq!(
                    error_trace.bytes, extra,
                    "error box/Arc adds an unquoted family"
                );
                let alias = datafusion::error::DataFusionError::Shared(failure.clone());
                let second_alias = datafusion::error::DataFusionError::Shared(failure.clone());
                drop(failure);
                assert_eq!(actual.task_context.memory_pool().reserved(), expected_p);
                drop(alias);
                assert_eq!(
                    actual.task_context.memory_pool().reserved(),
                    expected_p,
                    "first error alias refunded original P"
                );
                assert_eq!(trace::watched_freed(), [false, false]);
                drop(second_alias);
                let receipt = tail_receipt.lock().unwrap();
                assert_eq!(receipt.drops, 1);
                assert_eq!(
                    receipt.freed,
                    [true, true],
                    "snapshot Box or fresh alias survived tail"
                );
                assert_eq!(
                    receipt.reserved, expected_p,
                    "original P refunded before snapshot payloads died"
                );
                report.owner_drop_reserved = receipt.reserved;
                report.watched_deallocations = receipt.freed;
                report.final_owner_drops = receipt.drops;
                report.clone_calls = 1;
                report.rounds = 1;
                trace::clear_watch();
            }
            Experiment::RejectOpaque | Experiment::RejectMapHistory => {
                unreachable!("handled before census")
            }
            Experiment::ActualReadTable => {
                // The actual public route is preserved. Its whole trace also
                // contains LogicalPlan/TableSource/schema allocations outside
                // this Snapshot-only quote; never compare its total to Snapshot.
                let component = quote.total().unwrap() + arc_bytes::<Payment>().unwrap();
                let planning = QueryPlanningOwner::admit(
                    actual.task_context,
                    QueryPlanningOwner::control_bytes().unwrap() + component,
                )
                .unwrap();
                let lease = planning.reserve(component).unwrap();
                let owner = Arc::new(Payment {
                    _planning: planning,
                    _lease: lease,
                });
                let schema = Arc::new(Schema::new(vec![Field::new(
                    "component",
                    DataType::Int64,
                    true,
                )]));
                let provider = Arc::new(datafusion::catalog::empty::EmptyTable::new(schema));
                let original_alias = {
                    let handle = actual.session.state_ref();
                    let state = handle.try_read().unwrap();
                    Arc::as_ptr(&state.execution_props().alias_generator) as usize
                };
                let (frame, full_trace) =
                    trace::capture(|| actual.session.read_table(provider).unwrap());
                assert_eq!(
                    full_trace.matching(Layout::new::<SessionState>()),
                    1,
                    "actual read_table DataFrame Box missing"
                );
                let (snapshot, plan) = frame.into_parts();
                let alias_payload =
                    Arc::as_ptr(&snapshot.execution_props().alias_generator) as usize;
                assert_ne!(alias_payload, original_alias);
                let (alias_layout, alias_offset) = Layout::new::<[AtomicUsize; 2]>()
                    .extend(Layout::new::<AliasGenerator>())
                    .unwrap();
                let alias_layout = alias_layout.pad_to_align();
                assert!(
                    full_trace.requests[..full_trace.count].iter().any(|r| r
                        .address
                        .checked_add(alias_offset)
                        == Some(alias_payload)
                        && r.size == alias_layout.size()
                        && r.align == alias_layout.align()),
                    "actual read_table fresh AliasGenerator allocation missing"
                );
                report.box_bytes = quote.parts.data_frame_state_box;
                assert!(Arc::ptr_eq(
                    snapshot.runtime_env(),
                    &actual.task_context.runtime_env()
                ));
                assert!(Arc::ptr_eq(
                    snapshot.config_options(),
                    actual.task_context.session_config().options()
                ));
                assert_eq!(snapshot.optimizers().len(), 26);
                assert_eq!(snapshot.physical_optimizers().len(), 21);
                report.full_read_table_bytes = full_trace.bytes;
                report.clone_calls = 1;
                report.rounds = 1;
                drop(plan);
                drop(snapshot);
                drop(owner);
            }
        }
        report.reserved_after = actual.task_context.memory_pool().reserved();
        assert_eq!(report.reserved_after, 0);
        eprintln!(
            "snapshot-component {:?}: {:?}; parts={:?}; required={:?}",
            self.experiment, report, quote.parts, quote.requires
        );
        *self.report.lock().unwrap() = Some(report);
        // Deliberate bounded probe failure: Host seals the actual local account.
        // This is not a fabricated successful Preview or Delta row capability.
        Err(AdapterFailure::new(
            "snapshotComponentProbeComplete",
            "mechanism-only",
        ))
    }
}
fn observed_test_formats(actual: &LocalLiveReadContext<'_>) -> DefaultFormatSet {
    let handle = actual.session.state_ref();
    let state = handle.try_read().unwrap();
    let parquet = state.get_file_format_factory("parquet").is_some();
    let avro = state.get_file_format_factory("avro").is_some();
    match (parquet, avro) {
        (false, false) => DefaultFormatSet::JsonCsvArrow,
        (true, false) => DefaultFormatSet::WithParquet,
        (false, true) => DefaultFormatSet::WithAvro,
        (true, true) => DefaultFormatSet::WithParquetAndAvro,
    }
}
struct Payment {
    _planning: QueryPlanningOwner,
    _lease: PlanningLease,
}
#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    clone_bytes: usize,
    mark_bytes: usize,
    box_bytes: usize,
    clone_requests: usize,
    box_address: usize,
    alias_address: usize,
}
fn paid_component_frame(
    actual: &LocalLiveReadContext<'_>,
    quote: SnapshotComponentQuote,
) -> (DataFrame, Arc<Payment>, Sample) {
    paid_component_frame_with_extra(actual, quote, 0)
}
fn paid_component_frame_with_extra(
    actual: &LocalLiveReadContext<'_>,
    quote: SnapshotComponentQuote,
    extra: usize,
) -> (DataFrame, Arc<Payment>, Sample) {
    let component = quote.total().unwrap() + arc_bytes::<Payment>().unwrap() + extra;
    let planning = QueryPlanningOwner::admit(
        actual.task_context,
        QueryPlanningOwner::control_bytes().unwrap() + component,
    )
    .unwrap();
    component_frame_from_prior(actual, quote, planning, extra).unwrap()
}
fn component_frame_from_prior(
    actual: &LocalLiveReadContext<'_>,
    quote: SnapshotComponentQuote,
    planning: QueryPlanningOwner,
    extra: usize,
) -> std::result::Result<
    (DataFrame, Arc<Payment>, Sample),
    prisena_plugin_sdk::query_funding::FundingError,
> {
    let component = quote.total().unwrap() + arc_bytes::<Payment>().unwrap() + extra;
    // Shared by exact and one-less experiments: failed prior payment returns
    // before the payment Arc, plan fixture, borrow, or actual snapshot clone.
    let lease = planning.reserve(component)?;
    let payment = Arc::new(Payment {
        _planning: planning,
        _lease: lease,
    });
    // The synthetic empty logical plan is a component-test fixture, created
    // outside the snapshot trace. It does not replace production read_table.
    let plan: LogicalPlan = LogicalPlanBuilder::empty(false).build().unwrap();
    let handle = actual.session.state_ref();
    let guard = handle.try_read().unwrap();
    let state: &SessionState = &guard;
    let original_alias = Arc::as_ptr(&state.execution_props().alias_generator) as usize;
    let mut sample = Sample::default();
    // Inspect each TLS trace in place so the real callback does not carry
    // three copies of the fixed allocation-record array on its stack.
    let mut snapshot = trace::capture_inspect(
        || std::hint::black_box(state.clone()),
        |_, observed, _| {
            sample.clone_bytes = observed.bytes;
            sample.clone_requests = observed.count;
        },
    );
    assert!(Arc::ptr_eq(state.query_planner(), snapshot.query_planner()));
    assert!(Arc::ptr_eq(state.runtime_env(), snapshot.runtime_env()));
    assert!(Arc::ptr_eq(
        state.config_options(),
        snapshot.config_options()
    ));
    for (left, right) in state.optimizers().iter().zip(snapshot.optimizers()) {
        assert!(Arc::ptr_eq(left, right));
    }
    for (left, right) in state
        .physical_optimizers()
        .iter()
        .zip(snapshot.physical_optimizers())
    {
        assert!(Arc::ptr_eq(left, right));
    }
    trace::capture_inspect(
        || snapshot.mark_start_execution(),
        |_, observed, _| {
            assert_eq!(observed.bytes, quote.parts.new_execution_alias_generator);
            assert_eq!(
                observed.count, 1,
                "mark_start_execution has an unquoted new family"
            );
            sample.mark_bytes = observed.bytes;
            sample.alias_address = observed.requests[0].address;
        },
    );
    assert_ne!(
        Arc::as_ptr(&snapshot.execution_props().alias_generator) as usize,
        original_alias
    );
    drop(guard);
    let frame = trace::capture_inspect(
        || std::hint::black_box(DataFrame::new(snapshot, plan)),
        |_, observed, _| {
            assert_eq!(observed.count, 1);
            assert_eq!(observed.matching(Layout::new::<SessionState>()), 1);
            assert_eq!(observed.bytes, quote.parts.data_frame_state_box);
            sample.box_bytes = observed.bytes;
            sample.box_address = observed
                .unique_address(Layout::new::<SessionState>())
                .unwrap();
        },
    );
    let expected_clone = quote.total().unwrap()
        - quote.parts.new_execution_alias_generator
        - quote.parts.data_frame_state_box;
    assert!(
        sample.clone_bytes <= expected_clone,
        "derived SessionState.clone requested {} exceeds named {}",
        sample.clone_bytes,
        expected_clone
    );
    let total = sample.clone_bytes + sample.mark_bytes + sample.box_bytes;
    assert!(total <= quote.total().unwrap());
    Ok((frame, payment, sample))
}
#[derive(Default)]
struct TailReceipt {
    drops: usize,
    freed: [bool; 2],
    reserved: usize,
}
struct Tail {
    pool: Arc<dyn MemoryPool>,
    receipt: Arc<Mutex<TailReceipt>>,
}
impl Drop for Tail {
    fn drop(&mut self) {
        let mut receipt = self.receipt.lock().unwrap();
        receipt.drops += 1;
        receipt.freed = trace::watched_freed();
        receipt.reserved = self.pool.reserved();
    }
}
struct OwnedSnapshotFailure {
    _frame: DataFrame,
    _tail: Tail,
    _payment: Arc<Payment>,
}
impl std::fmt::Debug for OwnedSnapshotFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalPaidSnapshotComponentFailure")
    }
}
impl std::fmt::Display for OwnedSnapshotFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("snapshot component failure")
    }
}
impl std::error::Error for OwnedSnapshotFailure {}

fn run_actual_component_probe(experiment: Experiment) -> ComponentReport {
    let source = Source::new();
    let mut probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .batch_size = 100;
    let adapter = Arc::new(SnapshotProbeAdapter {
        delegate: LocalAdapter(probe.clone()),
        experiment,
        report: Mutex::new(None),
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter.clone(), None).unwrap();
    let hosted = HostedPlugin::serve(
        "parquet",
        "prisena.format.parquet.v1".into(),
        assembly,
        None,
    );
    let _unblock = Unblock(probe.clone());
    let session = open(&hosted, &source);
    let job = submit_local(&hosted, &session);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_zero(&probe);
    let report = adapter
        .report
        .lock()
        .unwrap()
        .take()
        .expect("actual central callback ran");
    assert!(hosted.connection.is_live());
    report
}
#[test]
fn snapshot_component_exact_original_payment_covers_cold_and_warm_actual_clone_mark_and_box() {
    let report = run_actual_component_probe(Experiment::ColdWarm);
    assert_eq!(report.rounds, 2);
    assert_eq!(report.clone_calls, 2);
    // DataFusion 56 keeps SessionState's body behind one Arc, so with no
    // variable providers its clone requests nothing. The quote, derived for
    // 55.1's deep clone, still covers it.
    assert_eq!(report.clone_requests, 0);
    assert!(report.clone_bytes + report.mark_bytes + report.box_bytes <= report.quote_bytes);
}
#[test]
fn snapshot_component_one_less_logical_p_refuses_before_any_clone() {
    let report = run_actual_component_probe(Experiment::OneLessLogical);
    assert_eq!(report.clone_calls, 0);
}
#[test]
fn snapshot_component_one_less_actual_pool_refuses_before_any_clone() {
    let report = run_actual_component_probe(Experiment::OneLessPool);
    assert_eq!(report.clone_calls, 0);
}
#[test]
fn snapshot_component_error_last_alias_keeps_original_payment_through_snapshot_and_fresh_alias_deallocation()
 {
    let report = run_actual_component_probe(Experiment::ErrorLastAlias);
    assert_eq!(report.final_owner_drops, 1);
    assert_eq!(report.watched_deallocations, [true, true]);
    assert!(report.owner_drop_reserved > 0);
    assert_eq!(report.reserved_after, 0);
}
#[test]
fn snapshot_component_witness_uses_existing_actual_read_table_without_replacing_the_session_or_rules()
 {
    let report = run_actual_component_probe(Experiment::ActualReadTable);
    assert_eq!(report.clone_calls, 1);
    assert!(report.full_read_table_bytes >= report.box_bytes);
}

#[test]
fn snapshot_component_insert_only_map_clone_matches_actual_requested_layout_and_key_utf8_lengths() {
    let mut map = std::collections::HashMap::<String, Arc<()>>::new();
    map.reserve(100);
    let mut wide_capacity_key = String::with_capacity(4096);
    wide_capacity_key.push('é');
    map.insert(wide_capacity_key, Arc::new(()));
    map.insert("second".into(), Arc::new(()));
    let quote = snapshot_quote::map_clone_bytes(&map).unwrap();
    let (cloned, measured) = trace::capture(|| std::hint::black_box(map.clone()));
    assert_eq!(measured.bytes, quote);
    assert_eq!(cloned.capacity(), map.capacity());
    for (key, value) in &map {
        assert!(Arc::ptr_eq(value, &cloned[key]));
    }
}

#[derive(Default)]
struct ConstantHasher;
impl std::hash::Hasher for ConstantHasher {
    fn finish(&self) -> u64 {
        0
    }
    fn write(&mut self, _: &[u8]) {}
}
#[test]
fn snapshot_component_deleted_tombstone_capacity_is_not_a_generic_bucket_census() {
    use std::hash::BuildHasherDefault;
    // A bounded actual counterexample. This map's deletion history is NOT an
    // admitted fresh-constructor map; no native payment uses this false quote.
    let mut map =
        std::collections::HashMap::<String, Arc<()>, BuildHasherDefault<ConstantHasher>>::default();
    for n in 0..56 {
        map.insert(format!("key_{n}"), Arc::new(()));
    }
    let original_capacity = map.capacity();
    assert_eq!(original_capacity, 56, "selected std/hash profile differs");
    for n in 0..28 {
        map.remove(&format!("key_{n}"));
    }
    // Some source-selected erase patterns can produce a noncanonical lower
    // capacity, which our arithmetic rejects. A canonical-looking capacity is
    // still insufficient when its original bucket allocation was larger.
    let candidate = snapshot_quote::map_clone_bytes(&map);
    let (cloned, measured) = trace::capture(|| std::hint::black_box(map.clone()));
    assert!(
        map.capacity() < original_capacity,
        "tombstone witness shape differs"
    );
    match candidate {
        Err(snapshot_quote::SnapshotError::UnknownMapCapacity) => {}
        Ok(bytes) => assert!(
            measured.bytes > bytes,
            "deletion must invalidate capacity-only inference"
        ),
        Err(other) => panic!("unexpected source geometry refusal: {other:?}"),
    }
    assert_eq!(cloned.len(), map.len());
}

#[derive(Debug)]
struct NeverCloneSnapshotExtension;
impl datafusion::common::config::ConfigExtension for NeverCloneSnapshotExtension {
    const PREFIX: &'static str = "snapshot_actual_census_trap";
}
impl datafusion::common::config::ExtensionOptions for NeverCloneSnapshotExtension {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn cloned(&self) -> Box<dyn datafusion::common::config::ExtensionOptions> {
        panic!("unpaid opaque clone")
    }
    fn set(&mut self, _: &str, _: &str) -> datafusion::common::Result<()> {
        panic!("opaque setter")
    }
    fn entries(&self) -> Vec<datafusion::common::config::ConfigEntry> {
        panic!("opaque entries")
    }
}
#[test]
fn snapshot_component_actual_nonempty_opaque_options_refuse_before_clone_callback() {
    let report = run_actual_component_probe(Experiment::RejectOpaque);
    assert_eq!(report.clone_calls, 0);
}
#[test]
fn snapshot_component_actual_mutated_table_map_refuses_unproved_allocation_history() {
    let report = run_actual_component_probe(Experiment::RejectMapHistory);
    assert_eq!(report.clone_calls, 0);
}

// Logical component probes reuse this module's single requested-Layout allocator.
#[path = "logical_tests.rs"]
mod logical_quote_candidate_tests;

#[path = "origin_tests.rs"]
mod current_default_origin_tests;
