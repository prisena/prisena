//! Real excluded provider/seed path. Caller-owned recording is not native P/W.
use super::*;
use crate::allocation_probe::{self, Request, Trace};
use deltalake_core::delta_datafusion::native_layout::{self, NativeLayoutError};
use std::cell::Cell;
use std::mem::align_of;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    None,
    Main,
    Dv,
    Producer,
}
thread_local! {static PHASE:Cell<Phase>=const{Cell::new(Phase::None)};}
struct TraceScope;
impl Drop for TraceScope {
    fn drop(&mut self) {
        allocation_probe::cancel_trace();
        let _ = PHASE.try_with(|phase| phase.set(Phase::None));
    }
}
#[derive(Debug, Default)]
pub(super) struct Probe {
    main: Mutex<Option<Trace>>,
    producer: Mutex<Option<Trace>>,
    dv: Mutex<Option<Trace>>,
    main_starts: AtomicUsize,
    producer_starts: AtomicUsize,
    pub(super) dv_calls: AtomicUsize,
}
impl Probe {
    pub(super) fn begin_main(&self) {
        self.main_starts.fetch_add(1, Ordering::SeqCst);
        PHASE.with(|p| assert_eq!(p.replace(Phase::Main) as u8, Phase::None as u8));
        allocation_probe::begin_trace();
    }
    pub(super) fn finish_main(&self) {
        match PHASE.with(|p| p.get()) {
            Phase::Main => {
                let trace = allocation_probe::end_trace();
                PHASE.with(|p| p.set(Phase::None));
                eprintln!("control requested Layout phase complete: {trace:?}");
                assert!(
                    self.main.lock().unwrap().replace(trace).is_none(),
                    "only one real scan per probe"
                );
                PHASE.with(|p| p.set(Phase::Dv));
                allocation_probe::begin_trace();
            }
            Phase::Dv => {
                let trace = allocation_probe::end_trace();
                PHASE.with(|p| p.set(Phase::None));
                eprintln!("control requested Layout phase complete: {trace:?}");
                assert!(self.dv.lock().unwrap().replace(trace).is_none());
            }
            _ => {}
        }
    }
    pub(super) fn begin_producer(&self) {
        self.producer_starts.fetch_add(1, Ordering::SeqCst);
        PHASE.with(|p| assert_eq!(p.replace(Phase::Producer) as u8, Phase::None as u8));
        allocation_probe::begin_trace();
    }
    pub(super) fn finish_producer(&self) {
        if PHASE.with(|p| p.get()) != Phase::Producer {
            return;
        }
        let trace = allocation_probe::end_trace();
        PHASE.with(|p| p.set(Phase::None));
        eprintln!("control producer requested Layout phase complete: {trace:?}");
        assert!(self.producer.lock().unwrap().replace(trace).is_none());
    }
}

#[test]
fn metadata_control_getters_are_pure_and_backend_shape_refusals_are_explicit() {
    let _trace_scope = TraceScope;
    eprintln!(
        "unfinished native public gate={}, Scalar align={}, StructField align={}, ArrayData align={}, Notify bytes={}, Semaphore bytes={}",
        native_layout::public_layout_supported(),
        align_of::<delta_kernel::expressions::Scalar>(),
        align_of::<delta_kernel::schema::StructField>(),
        align_of::<datafusion::arrow::array::ArrayData>(),
        std::mem::size_of::<tokio::sync::Notify>(),
        std::mem::size_of::<tokio::sync::Semaphore>()
    );
    let (controls, calls) = allocation_probe::calls(|| native_layout::core_controls().unwrap());
    eprintln!("pure reflected controls: {controls:?}; allocation calls={calls}");
    assert_eq!(
        calls, 0,
        "a prior-layout getter cannot construct controls or caches"
    );
    let transport = controls.metadata_transport;
    assert_eq!(
        transport.total_upper,
        2 * transport.channel_arc_upper
            + transport.metadata_block
            + transport.dv_block
            + 2 * transport.native_mutexes_per_channel
    );
    assert_eq!(
        native_layout::metadata_transport_native_mutex_bytes(40, 48),
        Ok(64)
    );
    assert_eq!(
        native_layout::metadata_transport_native_mutex_bytes(32, 40),
        Ok(0)
    );
    for shape in [(0, 0), (40, 40), (32, 48), (48, 56), (41, 48), (32, 41)] {
        assert_eq!(
            native_layout::metadata_transport_native_mutex_bytes(shape.0, shape.1),
            Err(NativeLayoutError::Platform)
        );
    }
    fn align(n: usize, a: usize) -> usize {
        n.div_ceil(a) * a
    }
    fn permutations(fields: &[(usize, usize); 7], used: u8, offset: usize, peak: &mut usize) {
        if used == 127 {
            *peak = (*peak).max(align(offset, 128));
            return;
        }
        for (j, (bytes, alignment)) in fields.iter().enumerate() {
            if used & (1 << j) == 0 {
                permutations(
                    fields,
                    used | (1 << j),
                    align(offset, *alignment) + bytes,
                    peak,
                );
            }
        }
    }
    for (notify, bounded_semaphore) in [(40, 56), (32, 48)] {
        let mut peak = 0;
        permutations(
            &[
                (128, 128),
                (128, 128),
                (notify, 8),
                (bounded_semaphore, 8),
                (8, 8),
                (8, 8),
                (32, 8),
            ],
            0,
            0,
            &mut peak,
        );
        assert!(
            align(16, 128) + peak <= transport.channel_arc_upper,
            "all seven-field orders are upper-bounded"
        );
    }
}

fn contains_exact(trace: &Trace, bytes: usize, align: usize) -> bool {
    trace.count_layout(bytes, align) > 0
}

// Same selected public BaselineMetrics constructor used by DeltaScanStream,
// isolated from child executor allocations. Caller-paid observer/setup is
// outside each capture; this validates the source formula, never derives it
// by subtracting an opaque executor total.
fn check_execution_metric_requests(exec: &deltalake_core::delta_datafusion::DeltaScanExec) {
    assert_eq!(
        exec.native_original_execution_dv_parts(1),
        exec.native_execution_parts(1),
        "a selected NoDV scan keeps the exact old quote and guard"
    );
    use datafusion::physical_plan::metrics::{
        BaselineMetrics, ExecutionPlanMetricsSet, Metric, MetricBuilder,
    };
    let metrics = ExecutionPlanMetricsSet::new();
    let _gauge = MetricBuilder::new(&metrics).global_gauge("count_files_scanned");
    for ordinal in 1..=16 {
        let (parts, calls) =
            allocation_probe::calls(|| exec.native_execution_parts(ordinal).unwrap());
        assert_eq!(calls, 0, "prior source quote cannot build work");
        assert_eq!(
            parts.stream_box,
            native_layout::core_controls().unwrap().exec_stream_box
        );
        assert_eq!(parts.file_id_string, "__delta_rs_file_id__".len());
        assert_eq!(
            parts.total,
            parts.stream_box
                + parts.file_id_string
                + parts.metric_records
                + parts.metric_slots
                + parts.schema_factories
        );
        allocation_probe::begin_trace();
        let baseline = BaselineMetrics::new(&metrics, ordinal - 1);
        let trace = allocation_probe::end_trace();
        assert_eq!(
            trace.count_layout(
                native_layout::arc_bytes::<Metric>().unwrap(),
                align_of::<Metric>()
            ),
            6,
            "six actual Delta baseline Metric owners: {trace:?}"
        );
        let bytes: usize = trace.requests[..trace.count]
            .iter()
            .map(|request| request.size)
            .sum();
        assert!(
            bytes <= parts.metric_records + parts.metric_slots,
            "isolated source family exceeded its prior quote: {trace:?}; {parts:?}"
        );
        assert_eq!(metrics.clone_inner().iter().count(), 1 + ordinal * 6);
        drop(baseline);
    }
    assert_eq!(
        exec.native_execution_parts(0),
        Err(NativeLayoutError::Profile)
    );
    assert_eq!(
        exec.native_execution_parts(usize::MAX),
        Err(NativeLayoutError::Arithmetic)
    );
}

type MetadataItem = deltalake_core::DeltaResult<delta_kernel::scan::ScanMetadata>;
type DvItem = deltalake_core::DeltaResult<(Url, Option<Vec<bool>>, Option<u64>, i64)>;
type RefusalStream = futures::stream::Once<futures::future::Ready<MetadataItem>>;
fn block_alignment<T>() -> usize {
    align_of::<T>().max(align_of::<[usize; 4]>())
}
fn observed_join_set_request() -> Request {
    // Exact production JoinSet output type; this is an isolated real Tokio
    // dependency witness, not a source factory substitute or P allowance.
    allocation_probe::begin_trace();
    let join_set = tokio::task::JoinSet::<deltalake_core::DeltaResult<()>>::new();
    let trace = allocation_probe::end_trace();
    eprintln!("actual empty JoinSet constructor requested Layout: {trace:?}");
    assert_eq!(
        trace.count, 1,
        "IdleNotifiedSet::new creates exactly its one Arc"
    );
    assert!(join_set.is_empty());
    drop(join_set);
    trace.requests[0]
}

#[test]
fn exact_tokio_metadata_payload_channels_request_the_source_derived_block_and_control_upper() {
    let _trace_scope = TraceScope;
    fn channel<T: Send + 'static>(block: usize, c: native_layout::ClosedNoDvMetadataTransport) {
        // This is the actual locked Tokio constructor used by the core, not a
        // reimplemented channel or a core/Job/source authority witness.
        allocation_probe::begin_trace();
        let (sender, mut receiver) = tokio::sync::mpsc::channel::<T>(100);
        let trace = allocation_probe::end_trace();
        eprintln!("actual Tokio channel requested Layout: {trace:?}");
        assert_eq!(trace.count, 2, "initial real Block and Chan Arc; {trace:?}");
        assert_eq!(
            trace.count_layout(block, block_alignment::<T>()),
            1,
            "{trace:?}"
        );
        let controls = trace.requests[..trace.count]
            .iter()
            .filter(|r| r.align == 128 && r.size <= c.channel_arc_upper)
            .count();
        assert_eq!(
            controls, 1,
            "actual Chan request fits source-field UPPER; {trace:?}"
        );
        allocation_probe::begin_trace();
        receiver.close();
        drop(sender);
        drop(receiver);
        let closing = allocation_probe::end_trace();
        eprintln!("actual Tokio channel close requested Layout: {closing:?}");
        assert!(
            closing.requests[..closing.count]
                .iter()
                .all(|r| r.size == 64 && r.align == 8),
            "only selected native lock Boxes can initialize; {closing:?}"
        );
        assert_eq!(
            closing.count * 64,
            c.native_mutexes_per_channel,
            "actual compiled lock backend; {closing:?}"
        );
    }
    let c = native_layout::closed_nodv_metadata_transport_upper().unwrap();
    channel::<deltalake_core::DeltaResult<delta_kernel::scan::ScanMetadata>>(c.metadata_block, c);
    channel::<deltalake_core::DeltaResult<(Url, Option<Vec<bool>>, Option<u64>, i64)>>(
        c.dv_block, c,
    );
}

#[tokio::test(flavor = "current_thread")]
async fn actual_registration_refusal_allocates_the_reflected_map_ready_error_and_empty_dv_controls()
-> TestResult {
    let _trace_scope = TraceScope;
    let opened = open("simple_table_with_checkpoint", 0, Mutation::None).await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 0).await?;
    let typed = import(&input, &input.adds, control.clone())?;
    let probe = Arc::new(Probe::default());
    let mut route = SeedContext::new(&opened, control.clone());
    route.control_probe = Some(probe.clone());
    let identity = Arc::new(());
    let dropped = Arc::new(AtomicBool::new(false));
    *route.activities.registration_failure.lock().unwrap() = Some(OriginalMetadataError {
        identity: identity.clone(),
        dropped: dropped.clone(),
        _credit: control.payment.0.lock().unwrap().split(ERROR_CREDIT),
    });
    let route = Arc::new(route);
    let provider = DeltaScanNext::new(typed, config())?.with_read_context(route.clone());
    let error = provider
        .scan(&session.state(), None, &[], None)
        .await
        .expect_err("real registration refusal");
    let trace = probe
        .main
        .lock()
        .unwrap()
        .take()
        .expect("real consumer checkpoint ends main phase");
    let c = native_layout::core_controls()?;
    assert_eq!(probe.main_starts.load(Ordering::SeqCst), 1);
    assert_eq!(probe.producer_starts.load(Ordering::SeqCst), 0);
    // Each exact layout comes from the actual factory reflected in production.
    // Full trace is retained on failure; a same-sized allocation alone is not
    // claimed as unique attribution. The whole known branch count also binds it.
    assert!(
        contains_exact(&trace, c.metadata_producer_error_box, 8),
        "{trace:?}"
    );
    assert!(
        contains_exact(&trace, c.metadata_refusal_box, align_of::<RefusalStream>()),
        "{trace:?}"
    );
    assert!(contains_exact(&trace, c.metadata_map_box, 8), "{trace:?}");
    // Core error Box, once-ready Box and map Box precede execution_plan's
    // actual first checkpoint. That callback then arms the exact DV window.
    assert_eq!(
        trace.count, 3,
        "unexpected owned allocation needs source attribution; {trace:?}"
    );
    let dv = probe
        .dv
        .lock()
        .unwrap()
        .take()
        .expect("real first ScanFileStream checkpoint");
    let join_set = observed_join_set_request();
    assert_eq!(
        dv.count, 4,
        "Block, Chan Arc, actual JoinSet control and root URL clone; {dv:?}"
    );
    assert_eq!(
        dv.count_layout(join_set.size, join_set.align),
        1,
        "the extra constructor request is the isolated real JoinSet allocation; {dv:?}"
    );
    assert!(
        contains_exact(
            &dv,
            c.metadata_transport.dv_block,
            block_alignment::<DvItem>()
        ),
        "{dv:?}"
    );
    assert!(
        contains_exact(&dv, Url::parse("memory:///")?.as_str().len(), 1),
        "{dv:?}"
    );
    let channels = dv.requests[..dv.count]
        .iter()
        .filter(|r| r.align == 128 && r.size <= c.metadata_transport.channel_arc_upper)
        .count();
    assert_eq!(channels, 1, "actual DV channel Arc; {dv:?}");
    assert_eq!(route.activities.starts.load(Ordering::SeqCst), 0);
    assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
    assert_eq!(probe.dv_calls.load(Ordering::SeqCst), 0);
    assert!(original_error_in_chain(&error, &identity));
    drop(provider);
    drop(input);
    drop(route);
    drop(control);
    assert!(!dropped.load(Ordering::SeqCst));
    assert_eq!(session.runtime_env().memory_pool.reserved(), ERROR_CREDIT);
    drop(error);
    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(session.runtime_env().memory_pool.reserved(), 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn genuine_zero_or_one_seed_replay_constructs_two_channels_one_rc_and_sends_no_dv()
-> TestResult {
    let _trace_scope = TraceScope;
    for empty in [true, false] {
        let opened = if empty {
            open_generated_empty().await?
        } else {
            open("simple_table_with_checkpoint", 0, Mutation::None).await?
        };
        let session = session(&opened, 2, 1, false)?;
        let control = SeedControl::new(&session)?;
        let input = inputs(&opened, &session, 0).await?;
        assert!(input.adds.len() <= 16);
        assert_eq!(input.adds.is_empty(), empty);
        assert!(input.adds.iter().all(|a| a.deletion_vector.is_none()));
        let typed = import(&input, &input.adds, control.clone())?;
        let probe = Arc::new(Probe::default());
        let mut route = SeedContext::new(&opened, control.clone());
        route.control_probe = Some(probe.clone());
        let route = Arc::new(route);
        let provider = DeltaScanNext::new(typed, config())?.with_read_context(route.clone());
        let plan = provider.scan(&session.state(), None, &[], None).await?;
        assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
        // First producer checkpoint, then exactly one per actual metadata item.
        // Successful scan consumes the stream to EOF; no dropped receiver can
        // make a failed send look like a completed metadata replay.
        assert_eq!(
            route.activities.starts.load(Ordering::SeqCst),
            1 + usize::from(!empty)
        );
        assert_eq!(probe.main_starts.load(Ordering::SeqCst), 1);
        assert_eq!(probe.producer_starts.load(Ordering::SeqCst), 1);
        let main = probe.main.lock().unwrap().take().expect("main trace");
        let producer = probe
            .producer
            .lock()
            .unwrap()
            .take()
            .expect("actual producer trace");
        let c = native_layout::core_controls()?;
        if !empty {
            check_execution_metric_requests(
                plan.downcast_ref::<deltalake_core::delta_datafusion::DeltaScanExec>()
                    .expect("real nonempty official DeltaScanExec"),
            );
        }
        assert_eq!(
            producer.count, 2,
            "only actual Rc and erased seed adapter precede evaluation_handler; {producer:?}"
        );
        assert!(
            contains_exact(
                &producer,
                c.metadata_error_slot_rc,
                align_of::<std::cell::RefCell<Option<deltalake_core::DeltaTableError>>>()
                    .max(align_of::<[Cell<usize>; 2]>())
            ),
            "{producer:?}"
        );
        assert!(
            contains_exact(&producer, c.seed_adapter_box, 8),
            "{producer:?}"
        );
        assert!(
            contains_exact(
                &main,
                c.metadata_transport.metadata_block,
                block_alignment::<MetadataItem>()
            ),
            "{main:?}"
        );
        assert!(contains_exact(&main, c.metadata_map_box, 8), "{main:?}");
        let channels = main.requests[..main.count]
            .iter()
            .filter(|r| r.align == 128 && r.size <= c.metadata_transport.channel_arc_upper)
            .count();
        assert!(
            channels >= 1,
            "metadata channel request is present; {main:?}"
        );
        // This broad main-thread phase also contains an opaque Tokio task cell,
        // which can share128 alignment. Do not use that shape to claim unique
        // Chan attribution. The dependency test below isolates the exact real
        // Tokio constructor, while the provider test establishes actual route.
        let dv = probe
            .dv
            .lock()
            .unwrap()
            .take()
            .expect("separate actual DV constructor window");
        let join_set = observed_join_set_request();
        assert_eq!(
            dv.count, 4,
            "Block, Chan Arc, actual JoinSet control and root URL clone; {dv:?}"
        );
        assert_eq!(dv.count_layout(join_set.size, join_set.align), 1, "{dv:?}");
        assert!(
            contains_exact(
                &dv,
                c.metadata_transport.dv_block,
                block_alignment::<DvItem>()
            ),
            "{dv:?}"
        );
        assert!(
            contains_exact(&dv, Url::parse("memory:///")?.as_str().len(), 1),
            "{dv:?}"
        );
        assert_eq!(
            dv.requests[..dv.count]
                .iter()
                .filter(|r| r.align == 128 && r.size <= c.metadata_transport.channel_arc_upper)
                .count(),
            1,
            "{dv:?}"
        );
        assert_eq!(
            probe.dv_calls.load(Ordering::SeqCst),
            0,
            "every real DV task must visit this admission before a send"
        );
        assert_eq!(route.forbidden_io.load(Ordering::SeqCst), 0);
        if empty {
            assert!(format!("{plan:?}").contains("EmptyExec"));
        } else {
            assert!(contains_delta(&plan));
        }
        drop(plan);
        drop(provider);
        drop(input);
        drop(route);
        drop(control);
        assert_eq!(session.runtime_env().memory_pool.reserved(), 0);
    }
    Ok(())
}

#[tokio::test]
async fn original_execution_dv_prefix_quote_preserves_the_old_no_dv_and_stock_refusals()
-> TestResult {
    // Version 1 is the fixture snapshot that contains the deletion vector.
    let opened = open("table-with-dv-small", 1, Mutation::None).await?;
    let session = session(&opened, 2, 1, false)?;
    let mut original = RoutingContext::new(&opened, Refusal::None);
    original.original_execution_dv = true;
    let original = Arc::new(original);
    let original_provider = provider(&opened, original.clone()).await?;
    let plan = original_provider
        .scan(&session.state(), None, &[], None)
        .await?;
    let node = delta_node(&plan);
    let exec = node
        .downcast_ref::<deltalake_core::delta_datafusion::DeltaScanExec>()
        .unwrap();
    assert_eq!(
        exec.native_execution_parts(1),
        Err(NativeLayoutError::Profile)
    );
    assert!(
        !original
            .snapshot_events()
            .iter()
            .any(|event| matches!(event, Event::DvFooter(_)))
    );
    let (_, calls) = allocation_probe::calls(|| {
        for ordinal in 1..=16 {
            let parts = exec.native_original_execution_dv_parts(ordinal).unwrap();
            assert_eq!(
                parts.stream_box,
                native_layout::core_controls().unwrap().exec_stream_box
            );
            assert_eq!(parts.file_id_string, "__delta_rs_file_id__".len());
            assert_eq!(
                parts.total,
                parts.stream_box
                    + parts.file_id_string
                    + parts.metric_records
                    + parts.metric_slots
                    + parts.schema_factories
            );
        }
    });
    assert_eq!(calls, 0, "quote only borrows the original core state");
    assert_eq!(
        exec.native_original_execution_dv_parts(0),
        Err(NativeLayoutError::Profile)
    );
    assert_eq!(
        exec.native_original_execution_dv_parts(usize::MAX),
        Err(NativeLayoutError::Arithmetic)
    );

    // Stock planning-time physical masks keep the existing refusal. This test
    // scans trusted fixture metadata only; it grants no native mask authority.
    let stock = provider(
        &opened,
        Arc::new(RoutingContext::new(&opened, Refusal::None)),
    )
    .await?;
    let stock_plan = stock.scan(&session.state(), None, &[], None).await?;
    let stock_node = delta_node(&stock_plan);
    let stock = stock_node
        .downcast_ref::<deltalake_core::delta_datafusion::DeltaScanExec>()
        .unwrap();
    assert_eq!(
        stock.native_execution_parts(1),
        Err(NativeLayoutError::Profile)
    );
    assert_eq!(
        stock.native_original_execution_dv_parts(1),
        Err(NativeLayoutError::Profile)
    );

    // OriginalExecution does not admit the public file-ID projection family.
    let named = opened
        .table
        .table_provider()
        .with_file_column("public_source_file")
        .with_read_context(original)
        .build()
        .await?;
    let named_plan = named.scan(&session.state(), None, &[], None).await?;
    let named_node = delta_node(&named_plan);
    let named = named_node
        .downcast_ref::<deltalake_core::delta_datafusion::DeltaScanExec>()
        .unwrap();
    assert_eq!(
        named.native_original_execution_dv_parts(1),
        Err(NativeLayoutError::Profile)
    );
    Ok(())
}
