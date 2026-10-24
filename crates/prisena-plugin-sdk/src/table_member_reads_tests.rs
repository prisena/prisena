//! Real held descriptors + real P/W pools. Job/short-syscall hooks are explicitly
//! scripted. Public Job/native descriptor tests are separate in the Worker's
//! existing Host harness; these hooks grant no credential-expiry authority.
use super::super::{Check, SourceAccess, TableInputCapture, TableInputLimits, failure};
use super::*;
use crate::blocking_source::{BlockingBatches, funded_table_blocking_batch_source};
use crate::local_source::LocalSource;
use datafusion::arrow::array::{ArrayRef, UInt8Array};
use datafusion::arrow::buffer::{Buffer, ScalarBuffer};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::error::Result as EngineResult;
use datafusion::execution::config::SessionConfig;
use datafusion::execution::context::SessionContext;
use datafusion::execution::memory_pool::{
    GreedyMemoryPool, MemoryConsumer, MemoryPool, MemoryReservation,
};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use futures_util::StreamExt;
use prisena_capture::{CaptureLimits, CaptureRuntime};
use prisena_format_worker_runtime::{
    LocalSourceDirectory, LocalSourceDirectoryListing, LocalSourceTreeLimits,
};
use std::cell::Cell;
use std::fs::{self, File};
use std::io::Read;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "table_source_fence_tests.rs"]
mod source_fences;

struct Fixture {
    root: PathBuf,
    live: AtomicBool,
    opens: AtomicUsize,
}
impl Fixture {
    fn new(bytes: &[u8]) -> Arc<Self> {
        let id = super::super::NEXT_INPUT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("prisena-funded-member-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("member"), bytes).unwrap();
        Arc::new(Self {
            root,
            live: AtomicBool::new(true),
            opens: AtomicUsize::new(0),
        })
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl SourceAccess for Fixture {
    fn check(&self) -> Result<(), AdapterFailure> {
        if self.live.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(failure("sourceReleased"))
        }
    }
    fn open(&self, path: &Path, check: Check<'_>) -> Result<LocalSource, AdapterFailure> {
        self.check()?;
        check()?;
        self.opens.fetch_add(1, Ordering::Relaxed);
        Ok(LocalSource::for_tests(
            File::open(self.root.join(path)).unwrap(),
            self.root.join(path),
        ))
    }
    fn list(
        &self,
        _: LocalSourceDirectory<'_>,
        _: LocalSourceTreeLimits,
        _: Check<'_>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
        Err(failure("unexpectedListing"))
    }
    fn retained_bytes(&self) -> u64 {
        (size_of::<Self>() + self.root.capacity() + 2 * size_of::<usize>()) as u64
    }
}
fn held(
    bytes: &[u8],
) -> (
    Arc<Fixture>,
    Arc<FrozenTableInput>,
    TableMemberId,
    CaptureRuntime,
) {
    let fixture = Fixture::new(bytes);
    let runtime = CaptureRuntime::new(
        "funded-read-fixture",
        CaptureLimits {
            retained_bytes: 8 * 1024 * 1024,
            accounted_high_water_bytes: 16 * 1024 * 1024,
            metadata_source_read_bytes: 1024 * 1024,
            witnessed_subjects: 2048,
            provider_paths: 2048,
            opaque_handles: 1024,
            deadline_millis: 60_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap();
    let mut capture = TableInputCapture::from_access(
        fixture.clone(),
        runtime.clone(),
        TableInputLimits::default(),
    )
    .unwrap();
    let id = capture
        .observe_member(Path::new("member"), &mut || Ok(()))
        .unwrap();
    let input = Arc::new(capture.finish(&mut || Ok(())).unwrap());
    (fixture, input, id, runtime)
}
#[derive(Debug)]
struct RegisteredPool {
    actual: GreedyMemoryPool,
    registrations: AtomicUsize,
}
impl fmt::Display for RegisteredPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("funded-member-test-pool")
    }
}
impl MemoryPool for RegisteredPool {
    fn name(&self) -> &str {
        "funded-member-test-pool"
    }
    fn register(&self, c: &MemoryConsumer) {
        self.actual.register(c);
        self.registrations.fetch_add(1, Ordering::AcqRel);
    }
    fn unregister(&self, c: &MemoryConsumer) {
        self.actual.unregister(c);
        self.registrations.fetch_sub(1, Ordering::AcqRel);
    }
    fn grow(&self, r: &MemoryReservation, n: usize) {
        self.actual.grow(r, n);
    }
    fn shrink(&self, r: &MemoryReservation, n: usize) {
        self.actual.shrink(r, n);
    }
    fn try_grow(&self, r: &MemoryReservation, n: usize) -> EngineResult<()> {
        self.actual.try_grow(r, n)
    }
    fn reserved(&self) -> usize {
        self.actual.reserved()
    }
}
fn context(capacity: usize) -> (Arc<RegisteredPool>, SessionContext) {
    let pool = Arc::new(RegisteredPool {
        actual: GreedyMemoryPool::new(capacity),
        registrations: AtomicUsize::new(0),
    });
    let erased: Arc<dyn MemoryPool> = pool.clone();
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(erased)
        .build_arc()
        .unwrap();
    (
        pool,
        SessionContext::new_with_config_rt(SessionConfig::new(), runtime),
    )
}
fn limits(n: u64) -> QueryReadLimits {
    QueryReadLimits {
        metadata_bytes: n,
        data_bytes: n,
        total_bytes: n,
    }
}
fn scope(
    input: &FrozenTableInput,
    current: &SessionContext,
    p: usize,
    limits: QueryReadLimits,
) -> (QueryPlanningOwner, QueryTableReads) {
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
    let reads = QueryTableReads::new(input, planning.clone(), &current.task_ctx(), limits).unwrap();
    (planning, reads)
}
fn scripted(
    scope: &QueryTableReads,
    input: &FrozenTableInput,
    funding: Funding<'_>,
    id: TableMemberId,
    range: Range<u64>,
    class: TableReadClass,
) -> Result<Bytes, TableReadError> {
    read_member(
        scope,
        funding,
        CurrentMemberRead {
            input,
            id,
            range,
            class,
            scratch_bytes: usize::MAX,
            job: JobGate::Scripted(&mut |_| Ok(())),
        },
    )
}
fn p_controls(current: &SessionContext) -> usize {
    let p = QueryPlanningOwner::admit(&current.task_ctx(), 1024 * 1024).unwrap();
    p.logical_live()
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn prior_state_layout_and_eager_native_lock_are_paid_at_exact_boundary() {
    let (_fixture, input, _, _) = held(b"abc");
    let (pool, current) = context(1024 * 1024);
    let control = QueryTableReads::control_bytes().unwrap();
    let required = p_controls(&current) + control;
    let actual_context = current.task_ctx();
    for p in [required - 1, required] {
        let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
        let (result, measured) = crate::funding_test_alloc::measure(|| {
            QueryTableReads::new(&input, planning.clone(), &actual_context, limits(10))
        });
        if p < required {
            assert!(matches!(
                result.unwrap_err().refusal(),
                Some(TableReadRefusal::Funding(FundingError::Capacity))
            ));
            assert_eq!(
                measured.calls, 0,
                "refusal precedes State/Arc/native-lock constructor"
            );
        } else {
            let reads = result.unwrap();
            assert_eq!(
                measured.requested, control,
                "independent actual requested Layouts"
            );
            assert_eq!(measured.peak, control);
            eprintln!(
                "funded table source controls: Shared={} Arc={} native={} requested={} peak={}",
                size_of::<Shared>(),
                arc_layout::<Shared>().unwrap(),
                NATIVE_MUTEX_BYTES
                    + 2 * crate::query_funding_driver::notify_native_bytes().unwrap(),
                measured.requested,
                measured.peak
            );
            assert!(matches!(planning.reserve(1), Err(FundingError::Capacity)));
            let (_, reuse) = crate::funding_test_alloc::measure(|| {
                let clone = reads.clone();
                assert_eq!(clone.snapshot(), QueryReadSnapshot::default());
            });
            assert_eq!(reuse.calls, 0);
            drop(reads);
        }
        drop(planning);
        assert_eq!(pool.reserved(), 0);
        assert_eq!(pool.registrations.load(Ordering::Acquire), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn exact_read_storage_and_scratch_one_less_refuse_before_allocation_or_gate() {
    let (fixture, input, id, _) = held(b"1234");
    let (pool, current) = context(1024 * 1024);
    let required = p_controls(&current)
        + QueryTableReads::control_bytes().unwrap()
        + QueryTableReads::read_storage_bytes(4).unwrap();
    for p in [required - 1, required] {
        let (planning, reads) = scope(&input, &current, p, limits(4));
        let before = planning.logical_live();
        let (result, allocations) = crate::funding_test_alloc::measure(|| {
            scripted(
                &reads,
                &input,
                Funding::Planning(&planning),
                id,
                0..4,
                TableReadClass::Metadata,
            )
        });
        if p < required {
            assert_eq!(
                result.unwrap_err().refusal(),
                Some(TableReadRefusal::Funding(FundingError::Capacity))
            );
            assert_eq!(
                allocations.calls, 0,
                "failed buffer grant precedes Vec/Bytes constructors"
            );
            assert_eq!(reads.snapshot().metadata_delivered, 0);
        } else {
            let bytes = result.unwrap();
            assert_eq!(bytes.as_ref(), b"1234");
            assert_eq!(allocations.requested, buffer_storage(4).unwrap());
            assert_eq!(planning.logical_live(), before + buffer_storage(4).unwrap());
            drop(bytes);
            assert_eq!(planning.logical_live(), before);
        }
        let calls = Cell::new(0);
        let mut gate = |_| {
            calls.set(calls.get() + 1);
            Ok(())
        };
        let (result, allocations) = crate::funding_test_alloc::measure(|| {
            read_member(
                &reads,
                Funding::Planning(&planning),
                CurrentMemberRead {
                    input: &input,
                    id,
                    range: 0..4,
                    class: TableReadClass::Metadata,
                    scratch_bytes: QueryTableReads::read_storage_bytes(4).unwrap() - 1,
                    job: JobGate::Scripted(&mut gate),
                },
            )
        });
        assert_eq!(
            result.unwrap_err().refusal(),
            Some(TableReadRefusal::ScratchLimit)
        );
        assert_eq!(allocations.calls, 0);
        assert_eq!(calls.get(), 0);
        drop(reads);
        drop(planning);
        assert_eq!(pool.reserved(), 0);
    }
    assert_eq!(fixture.opens.load(Ordering::Acquire), 1);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn metadata_and_data_share_one_class_and_total_account_without_charging_open_capture() {
    let (fixture, input, id, capture) = held(b"abcdef");
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(
        &input,
        &current,
        256 * 1024,
        QueryReadLimits {
            metadata_bytes: 2,
            data_bytes: 4,
            total_bytes: 5,
        },
    );
    let working = QueryWorkingOwner::admit(&planning, &current.task_ctx(), 256 * 1024).unwrap();
    let execution = reads.execution(working.clone()).unwrap();
    let a = scripted(
        &reads,
        &input,
        Funding::Planning(&planning),
        id,
        0..2,
        TableReadClass::Metadata,
    )
    .unwrap();
    let b = scripted(
        &execution.scope,
        &input,
        Funding::Working(&execution.working),
        id,
        2..5,
        TableReadClass::Data,
    )
    .unwrap();
    assert_eq!(a.as_ref(), b"ab");
    assert_eq!(b.as_ref(), b"cde");
    assert_eq!(
        reads.snapshot(),
        QueryReadSnapshot {
            metadata_delivered: 2,
            data_delivered: 3,
            ..Default::default()
        }
    );
    let error = scripted(
        &reads,
        &input,
        Funding::Planning(&planning),
        id,
        0..1,
        TableReadClass::Metadata,
    )
    .unwrap_err();
    assert_eq!(
        error.refusal(),
        Some(TableReadRefusal::ByteLimit(ReadByteAxis::Metadata))
    );
    let error = scripted(
        &execution.scope,
        &input,
        Funding::Working(&execution.working),
        id,
        0..1,
        TableReadClass::Data,
    )
    .unwrap_err();
    assert_eq!(
        error.refusal(),
        Some(TableReadRefusal::ByteLimit(ReadByteAxis::Total))
    );
    assert_eq!(capture.progress().metadata_source_read_bytes, 0);
    assert_eq!(capture.progress().working_bytes, 0);
    assert_eq!(fixture.opens.load(Ordering::Acquire), 1);
    drop((a, b, execution, working, reads, planning));
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn planning_data_and_foreign_original_p_or_resource_binding_are_refused() {
    let (_, input, id, _) = held(b"ab");
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(&input, &current, 64 * 1024, limits(10));
    assert_eq!(
        scripted(
            &reads,
            &input,
            Funding::Planning(&planning),
            id,
            0..1,
            TableReadClass::Data
        )
        .unwrap_err()
        .refusal(),
        Some(TableReadRefusal::PlanningDataRead)
    );
    let another_p = QueryPlanningOwner::admit(&current.task_ctx(), 64 * 1024).unwrap();
    let foreign = QueryWorkingOwner::admit(&another_p, &current.task_ctx(), 64 * 1024).unwrap();
    assert_eq!(
        reads.execution(foreign).unwrap_err().refusal(),
        Some(TableReadRefusal::DifferentPlanningOwner)
    );
    let (_, other_context) = context(1024 * 1024);
    assert_eq!(
        QueryTableReads::new(
            &input,
            planning.clone(),
            &other_context.task_ctx(),
            limits(10)
        )
        .unwrap_err()
        .refusal(),
        Some(TableReadRefusal::Funding(FundingError::ResourceContext))
    );
    assert_eq!(reads.snapshot(), QueryReadSnapshot::default());
    drop((reads, planning, another_p));
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn cloned_views_cannot_multiply_original_planning_storage() {
    let (_, input, id, _) = held(b"abcd");
    let (pool, current) = context(1024 * 1024);
    let p = p_controls(&current)
        + QueryTableReads::control_bytes().unwrap()
        + QueryTableReads::read_storage_bytes(4).unwrap()
        + buffer_storage(4).unwrap();
    let (planning, reads) = scope(&input, &current, p, limits(20));
    let clone = reads.clone();
    let a = scripted(
        &reads,
        &input,
        Funding::Planning(&planning),
        id,
        0..4,
        TableReadClass::Metadata,
    )
    .unwrap();
    let b = scripted(
        &clone,
        &input,
        Funding::Planning(&planning),
        id,
        0..4,
        TableReadClass::Metadata,
    )
    .unwrap();
    assert_eq!(
        scripted(
            &clone,
            &input,
            Funding::Planning(&planning),
            id,
            0..4,
            TableReadClass::Metadata
        )
        .unwrap_err()
        .refusal(),
        Some(TableReadRefusal::Funding(FundingError::Capacity))
    );
    assert_eq!(reads.snapshot().metadata_delivered, 8);
    drop(a);
    let c = scripted(
        &clone,
        &input,
        Funding::Planning(&planning),
        id,
        0..4,
        TableReadClass::Metadata,
    )
    .unwrap();
    assert_eq!(c.as_ref(), b"abcd");
    assert_eq!(pool.reserved(), p);
    drop((b, c, reads, clone, planning));
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn concurrent_clones_charge_in_flight_requests_against_the_shared_total() {
    let (_, input, id, _) = held(b"abcd");
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(&input, &current, 128 * 1024, limits(3));
    let entered = Arc::new(std::sync::Barrier::new(2));
    let release = Arc::new(std::sync::Barrier::new(2));
    let worker = {
        let (scope, p, entered, release, input) = (
            reads.clone(),
            planning.clone(),
            entered.clone(),
            release.clone(),
            input.clone(),
        );
        std::thread::spawn(move || {
            let mut gate = |_| Ok(());
            let mut hook = move |reader: &mut crate::local_source::LocalSourceReader,
                                 output: &mut [u8]| {
                entered.wait();
                release.wait();
                reader.read(output)
            };
            let mut policy = QueryPolicy::new(
                &scope.0,
                Funding::Planning(&p),
                TableReadClass::Metadata,
                &(0..2),
                usize::MAX,
                JobGate::Scripted(&mut gate),
            )
            .unwrap();
            policy.read_hook = Some(&mut hook);
            input.read_scoped(id, 0..2, 2, &mut policy).unwrap()
        })
    };
    entered.wait();
    assert_eq!(reads.snapshot().metadata_in_flight, 2);
    let error = scripted(
        &reads,
        &input,
        Funding::Planning(&planning),
        id,
        2..4,
        TableReadClass::Metadata,
    )
    .unwrap_err();
    assert_eq!(
        error.refusal(),
        Some(TableReadRefusal::ByteLimit(ReadByteAxis::Metadata))
    );
    release.wait();
    assert_eq!(worker.join().unwrap().as_ref(), b"ab");
    assert_eq!(reads.snapshot().metadata_delivered, 2);
    assert_eq!(reads.snapshot().metadata_in_flight, 0);
    drop((reads, planning));
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn partial_syscall_delivery_settles_before_scripted_completion_cancellation() {
    let (_, input, id, _) = held(b"abcdef");
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(&input, &current, 128 * 1024, limits(20));
    let mut gate = |phase| {
        if matches!(phase, ReadPhase::Completion) {
            Err(AdapterFailure::canceled())
        } else {
            Ok(())
        }
    };
    let mut hook = |reader: &mut crate::local_source::LocalSourceReader, output: &mut [u8]| {
        reader.read(&mut output[..2])
    };
    let mut policy = QueryPolicy::new(
        &reads.0,
        Funding::Planning(&planning),
        TableReadClass::Metadata,
        &(0..6),
        usize::MAX,
        JobGate::Scripted(&mut gate),
    )
    .unwrap();
    policy.read_hook = Some(&mut hook);
    let (result, allocations) =
        crate::funding_test_alloc::measure(|| input.read_scoped(id, 0..6, 6, &mut policy));
    let error = result.unwrap_err();
    assert_eq!(error.adapter_failure().unwrap().code, "canceled");
    assert!(allocations.peak <= QueryTableReads::read_storage_bytes(6).unwrap());
    assert_eq!(reads.snapshot().metadata_delivered, 2);
    assert_eq!(reads.snapshot().metadata_in_flight, 0);
    let repeated = reads.first_failure().unwrap();
    let (_, allocations) = crate::funding_test_alloc::measure(|| error.clone());
    assert_eq!(allocations.calls, 0);
    drop(policy);
    drop(reads);
    drop(planning);
    drop(current);
    assert_eq!(
        pool.reserved(),
        128 * 1024,
        "original cause grant survives scope/context"
    );
    drop(error);
    assert_eq!(pool.reserved(), 128 * 1024);
    drop(repeated);
    assert_eq!(pool.reserved(), 0);
    assert_eq!(pool.registrations.load(Ordering::Acquire), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn a_short_read_then_original_os_error_keeps_delivery_and_error_cause() {
    let (_, input, id, _) = held(b"abcdef");
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(&input, &current, 128 * 1024, limits(20));
    let mut gate = |_| Ok(());
    let mut n = 0;
    let mut hook = |reader: &mut crate::local_source::LocalSourceReader, output: &mut [u8]| {
        n += 1;
        if n == 1 {
            reader.read(&mut output[..2])
        } else {
            Err(std::io::Error::from_raw_os_error(5))
        }
    };
    let mut policy = QueryPolicy::new(
        &reads.0,
        Funding::Planning(&planning),
        TableReadClass::Metadata,
        &(0..6),
        usize::MAX,
        JobGate::Scripted(&mut gate),
    )
    .unwrap();
    policy.read_hook = Some(&mut hook);
    let error = input.read_scoped(id, 0..6, 6, &mut policy).unwrap_err();
    assert_eq!(error.io_error().unwrap().raw_os_error(), Some(5));
    assert!(std::error::Error::source(&error).is_some());
    assert_eq!(reads.snapshot().metadata_delivered, 2);
    assert_eq!(reads.snapshot().metadata_in_flight, 0);
    drop(policy);
    drop((error, reads, planning));
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn abandoned_or_impossible_delivery_tickets_never_become_successful_zero_reads() {
    for impossible in [false, true] {
        let (_, input, _, _) = held(b"abc");
        let (_, current) = context(1024 * 1024);
        let (_, reads) = scope(&input, &current, 64 * 1024, limits(20));
        let ticket = ReadTicket::admit(&reads.0, TableReadClass::Data, 3).unwrap();
        if impossible {
            assert_eq!(
                ticket.finish(4).unwrap_err().refusal(),
                Some(TableReadRefusal::Accounting)
            );
        } else {
            drop(ticket);
        }
        assert_eq!(reads.snapshot().data_delivered, 0);
        assert_eq!(reads.snapshot().data_in_flight, 3);
        assert!(reads.snapshot().accounting_incomplete);
        assert_eq!(
            ReadTicket::admit(&reads.0, TableReadClass::Data, 1)
                .unwrap_err()
                .refusal(),
            Some(TableReadRefusal::Accounting)
        );
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn held_member_id_revision_release_and_no_reopen_are_preserved() {
    for released in [false, true] {
        let (fixture, input, id, _) = held(b"old!");
        let (_, current) = context(1024 * 1024);
        let (planning, reads) = scope(&input, &current, 128 * 1024, limits(20));
        let (_, _, foreign, _) = held(b"other");
        let error = scripted(
            &reads,
            &input,
            Funding::Planning(&planning),
            foreign,
            0..1,
            TableReadClass::Metadata,
        )
        .unwrap_err();
        assert_eq!(error.adapter_failure().unwrap().code, "unknownTableMember");
        fs::write(fixture.root.join("replacement"), b"new!").unwrap();
        fs::rename(
            fixture.root.join("replacement"),
            fixture.root.join("member"),
        )
        .unwrap();
        if released {
            fixture.live.store(false, Ordering::Release);
        }
        match scripted(
            &reads,
            &input,
            Funding::Planning(&planning),
            id,
            0..4,
            TableReadClass::Metadata,
        ) {
            Ok(bytes) => {
                assert!(!released);
                assert_eq!(bytes.as_ref(), b"old!");
            }
            Err(error) => assert_eq!(
                error.adapter_failure().unwrap().code,
                if released {
                    "sourceReleased"
                } else {
                    "sourceChanged"
                }
            ),
        }
        assert_eq!(fixture.opens.load(Ordering::Acquire), 1);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn actual_funded_execute_keeps_raw_bytes_and_arrow_aliases_after_producer_eof() {
    struct ArrowOwner {
        bytes: Bytes,
        _lease: WorkingLease,
    }
    impl AsRef<[u8]> for ArrowOwner {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    let (fixture, input, id, capture) = held(&[11, 22, 33, 44]);
    let p = 256 * 1024;
    let w = 256 * 1024;
    let (pool, current) = context(p + w);
    let weak_runtime = Arc::downgrade(&current.runtime_env());
    let (planning, reads) = scope(&input, &current, p, limits(20));
    // Existing caller-owned schema/test observers are built outside factory/P
    // accounting. This gate proves real read+Arrow alias ownership, not a new
    // complete Arrow/schema allocator-admission profile.
    let schema = Arc::new(Schema::new(vec![Field::new(
        "byte",
        DataType::UInt8,
        false,
    )]));
    let fields = schema.clone();
    let outside_raw = Arc::new(Mutex::new(None));
    drop(outside_raw.lock().unwrap());
    let observe = outside_raw.clone();
    let inner = reads.clone();
    let factory_input = input.clone();
    let source = funded_table_blocking_batch_source(
        schema,
        w,
        planning.clone(),
        reads.clone(),
        move |_, _, working| -> EngineResult<BlockingBatches> {
            let execution = inner.execution(working.clone()).unwrap();
            let raw = scripted(
                &execution.scope,
                &factory_input,
                Funding::Working(&execution.working),
                id,
                0..4,
                TableReadClass::Data,
            )
            .unwrap();
            *observe.lock().unwrap() = Some(raw.clone());
            let arrow_bytes_upper =
                arc_layout::<([usize; 6], Mutex<Option<Arc<dyn MemoryPool>>>)>().unwrap();
            let owner_layout = Layout::new::<AtomicUsize>()
                .extend(Layout::new::<ArrowOwner>())
                .unwrap()
                .0
                .pad_to_align()
                .size();
            let bytes = arrow_bytes_upper
                + owner_layout
                + arc_layout::<Bytes>().unwrap()
                + 2 * arc_layout::<UInt8Array>().unwrap()
                + size_of::<ArrayRef>()
                + size_of::<std::iter::Once<EngineResult<RecordBatch>>>();
            let lease = working
                .reserve(bytes)
                .map_err(FundingError::execution_error)?;
            let address = raw.as_ptr();
            let owned = Bytes::from_owner(ArrowOwner {
                bytes: raw,
                _lease: lease,
            });
            let buffer = Buffer::from(owned);
            assert_eq!(
                buffer.as_ptr(),
                address,
                "source Bytes ownership is not copied away"
            );
            let column: ArrayRef = Arc::new(UInt8Array::new(ScalarBuffer::new(buffer, 0, 4), None));
            Ok(Box::new(std::iter::once(Ok(RecordBatch::try_new(
                fields.clone(),
                vec![column],
            )?))))
        },
    )
    .unwrap();
    let drain = source.drain.clone();
    let mut stream = source.execute(current.task_ctx());
    let batch = stream.next().await.unwrap().unwrap();
    let column = batch.column(0).clone();
    let slice = column.slice(1, 2);
    let last = slice.clone();
    let raw = outside_raw.lock().unwrap().take().unwrap();
    let raw_slice = raw.slice(1..3);
    drop(batch);
    assert!(stream.next().await.is_none());
    drain.close_and_wait().await.unwrap();
    let final_fence = reads
        .close()
        .unwrap()
        .wait()
        .await
        .unwrap()
        .verify_final_inner(&input, JobGate::Scripted(&mut |_| Ok(())))
        .unwrap();
    assert!(final_fence.matches_input(&input));
    assert_eq!(reads.snapshot().data_delivered, 4);
    assert_eq!(capture.progress().metadata_source_read_bytes, 0);
    assert_eq!(fixture.opens.load(Ordering::Acquire), 1);
    drop((
        stream,
        source,
        drain,
        reads,
        planning,
        current,
        input,
        capture,
        fixture,
        outside_raw,
    ));
    assert!(weak_runtime.upgrade().is_none());
    assert_eq!(
        column
            .as_any()
            .downcast_ref::<UInt8Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[11, 22, 33, 44]
    );
    assert_eq!(raw.as_ref(), &[11, 22, 33, 44]);
    assert_eq!(pool.reserved(), p + w);
    assert_eq!(pool.registrations.load(Ordering::Acquire), 2);
    drop(raw);
    assert_eq!(raw_slice.as_ref(), &[22, 33]);
    drop(raw_slice);
    assert_eq!(pool.reserved(), p + w);
    drop(column);
    assert_eq!(pool.reserved(), p + w);
    drop(slice);
    assert_eq!(
        last.as_any()
            .downcast_ref::<UInt8Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[22, 33]
    );
    assert_eq!(pool.reserved(), p + w);
    drop(last);
    assert_eq!(pool.reserved(), 0);
    assert_eq!(pool.registrations.load(Ordering::Acquire), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn each_class_exact_limit_and_one_less_refuses_before_the_syscall() {
    for class in [TableReadClass::Metadata, TableReadClass::Data] {
        for limit in [3, 4] {
            let (_, input, id, _) = held(b"abcd");
            let (pool, current) = context(1024 * 1024);
            let (planning, reads) = scope(
                &input,
                &current,
                128 * 1024,
                QueryReadLimits {
                    metadata_bytes: limit,
                    data_bytes: limit,
                    total_bytes: 8,
                },
            );
            let working =
                QueryWorkingOwner::admit(&planning, &current.task_ctx(), 128 * 1024).unwrap();
            let mut gate = |_| Ok(());
            let syscalls = Cell::new(0);
            let mut hook = |reader: &mut crate::local_source::LocalSourceReader,
                            output: &mut [u8]| {
                syscalls.set(syscalls.get() + 1);
                reader.read(output)
            };
            let mut policy = QueryPolicy::new(
                &reads.0,
                Funding::Working(&working),
                class,
                &(0..4),
                usize::MAX,
                JobGate::Scripted(&mut gate),
            )
            .unwrap();
            policy.read_hook = Some(&mut hook);
            let result = input.read_scoped(id, 0..4, 4, &mut policy);
            if limit < 4 {
                assert_eq!(syscalls.get(), 0);
                assert_eq!(
                    result.unwrap_err().refusal(),
                    Some(TableReadRefusal::ByteLimit(match class {
                        TableReadClass::Metadata => ReadByteAxis::Metadata,
                        TableReadClass::Data => ReadByteAxis::Data,
                    }))
                );
                assert_eq!(reads.snapshot(), QueryReadSnapshot::default());
            } else {
                assert_eq!(result.unwrap().as_ref(), b"abcd");
                assert_eq!(syscalls.get(), 1);
                let snapshot = reads.snapshot();
                assert_eq!(snapshot.metadata_delivered + snapshot.data_delivered, 4);
            }
            drop(policy);
            drop((reads, working, planning));
            assert_eq!(pool.reserved(), 0);
        }
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn empty_ranges_need_live_gates_but_no_syscall_or_source_delivery() {
    let (_, input, id, _) = held(b"abcd");
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(&input, &current, 64 * 1024, limits(0));
    let gates = Cell::new(0);
    let mut gate = |_| {
        gates.set(gates.get() + 1);
        Ok(())
    };
    let mut hook =
        |_: &mut crate::local_source::LocalSourceReader, _: &mut [u8]| -> std::io::Result<usize> {
            panic!("empty range must not issue a syscall")
        };
    let mut policy = QueryPolicy::new(
        &reads.0,
        Funding::Planning(&planning),
        TableReadClass::Metadata,
        &(2..2),
        usize::MAX,
        JobGate::Scripted(&mut gate),
    )
    .unwrap();
    policy.read_hook = Some(&mut hook);
    assert!(
        input
            .read_scoped(id, 2..2, 0, &mut policy)
            .unwrap()
            .is_empty()
    );
    assert_eq!(gates.get(), 2);
    assert_eq!(reads.snapshot(), QueryReadSnapshot::default());
    assert_eq!(
        QueryTableReads::read_storage_bytes(usize::MAX)
            .unwrap_err()
            .refusal(),
        Some(TableReadRefusal::Arithmetic)
    );
    drop(policy);
    drop((reads, planning));
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn scripted_expiry_refuses_new_quantum_after_settled_prior_completion() {
    let quantum = super::super::TABLE_READ_QUANTUM;
    let (_, input, id, _) = held(&vec![b'x'; quantum + 1]);
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(&input, &current, 512 * 1024, limits((quantum + 1) as u64));
    let attempts = Cell::new(0);
    let completions = Cell::new(0);
    let mut gate = |phase| match phase {
        ReadPhase::Attempt => {
            attempts.set(attempts.get() + 1);
            if attempts.get() == 3 {
                Err(AdapterFailure::new("credentialExpired", "credential"))
            } else {
                Ok(())
            }
        }
        ReadPhase::Completion => {
            completions.set(completions.get() + 1);
            Ok(())
        }
    };
    let syscalls = Cell::new(0);
    let mut hook = |reader: &mut crate::local_source::LocalSourceReader, output: &mut [u8]| {
        syscalls.set(syscalls.get() + 1);
        reader.read(output)
    };
    let range = 0..(quantum + 1) as u64;
    let mut policy = QueryPolicy::new(
        &reads.0,
        Funding::Planning(&planning),
        TableReadClass::Metadata,
        &range,
        usize::MAX,
        JobGate::Scripted(&mut gate),
    )
    .unwrap();
    policy.read_hook = Some(&mut hook);
    let error = input
        .read_scoped(id, range, quantum + 1, &mut policy)
        .unwrap_err();
    assert_eq!(error.adapter_failure().unwrap().code, "credentialExpired");
    assert_eq!(attempts.get(), 3);
    assert_eq!(completions.get(), 1);
    assert_eq!(syscalls.get(), 1);
    assert_eq!(reads.snapshot().metadata_delivered, quantum as u64);
    assert_eq!(reads.snapshot().metadata_in_flight, 0);
    drop(policy);
    drop((error, reads, planning));
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn scope_borrows_input_identity_and_never_loans_bare_open_retention() {
    let (_fixture, input, id, _) = held(b"abcd");
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(&input, &current, 128 * 1024, limits(20));
    let weak = Arc::downgrade(&input);
    let (_other_fixture, other, _, _) = held(b"other");
    let calls = Cell::new(0);
    let mut gate = |_| {
        calls.set(calls.get() + 1);
        Ok(())
    };
    let error = read_member(
        &reads,
        Funding::Planning(&planning),
        CurrentMemberRead {
            input: &other,
            id,
            range: 0..1,
            class: TableReadClass::Metadata,
            scratch_bytes: usize::MAX,
            job: JobGate::Scripted(&mut gate),
        },
    )
    .unwrap_err();
    assert_eq!(error.refusal(), Some(TableReadRefusal::DifferentInput));
    assert_eq!(calls.get(), 0);
    drop(input);
    assert!(
        weak.upgrade().is_none(),
        "scope retains no bare FrozenTableInput/metadata/FD after outer owner drops"
    );
    assert_eq!(reads.snapshot(), QueryReadSnapshot::default());
    assert_eq!(
        pool.reserved(),
        128 * 1024,
        "only original P and scope controls remain"
    );
    drop((reads, planning));
    assert_eq!(pool.reserved(), 0);
}

fn combined_io_and_completion_failure(code: &'static str) {
    let (_, input, id, _) = held(b"abcd");
    let (pool, current) = context(1024 * 1024);
    let (planning, reads) = scope(&input, &current, 128 * 1024, limits(20));
    let completions = Cell::new(0);
    let mut gate = |phase| {
        if matches!(phase, ReadPhase::Completion) {
            completions.set(completions.get() + 1);
            Err(AdapterFailure::new(code, "scripted-completion"))
        } else {
            Ok(())
        }
    };
    let mut hook = |_: &mut crate::local_source::LocalSourceReader, _: &mut [u8]| {
        Err(std::io::Error::from_raw_os_error(5))
    };
    let mut policy = QueryPolicy::new(
        &reads.0,
        Funding::Planning(&planning),
        TableReadClass::Metadata,
        &(0..4),
        usize::MAX,
        JobGate::Scripted(&mut gate),
    )
    .unwrap();
    policy.read_hook = Some(&mut hook);
    let (result, allocations) =
        crate::funding_test_alloc::measure(|| input.read_scoped(id, 0..4, 4, &mut policy));
    let error = result.unwrap_err();
    assert_eq!(
        error.io_error().and_then(std::io::Error::raw_os_error),
        Some(5),
        "the later {code} gate must not replace the original errno"
    );
    assert_eq!(
        completions.get(),
        1,
        "the post-read gate still executes under prior scratch"
    );
    assert_eq!(reads.snapshot().metadata_delivered, 0);
    assert_eq!(reads.snapshot().metadata_in_flight, 0);
    assert_eq!(
        reads
            .first_failure()
            .unwrap()
            .io_error()
            .and_then(std::io::Error::raw_os_error),
        Some(5)
    );
    assert!(
        allocations.peak <= QueryTableReads::read_storage_bytes(4).unwrap(),
        "first I/O owner and later gate String overlap: {allocations:?}"
    );
    drop(policy);
    drop((error, reads, planning));
    assert_eq!(pool.reserved(), 0);
}
#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn original_errno_precedes_scripted_completion_cancellation() {
    combined_io_and_completion_failure("canceled");
}
#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn original_errno_precedes_scripted_completion_revocation() {
    combined_io_and_completion_failure("connectionRevisionRevoked");
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn classified_u64_admission_overflow_preserves_the_original_account() {
    // Synthetic near-u64 counter states exercise impossible-to-create fixture
    // extents. They are arithmetic/refusal evidence, not observed source I/O.
    for (metadata, data, class) in [
        (
            Count {
                delivered: u64::MAX,
                in_flight: 0,
            },
            Count::default(),
            TableReadClass::Metadata,
        ),
        (
            Count {
                delivered: 0,
                in_flight: u64::MAX,
            },
            Count::default(),
            TableReadClass::Metadata,
        ),
        (
            Count {
                delivered: u64::MAX - 1,
                in_flight: 0,
            },
            Count {
                delivered: 1,
                in_flight: 0,
            },
            TableReadClass::Metadata,
        ),
        (
            Count {
                delivered: u64::MAX,
                in_flight: 0,
            },
            Count::default(),
            TableReadClass::Data,
        ),
        (
            Count::default(),
            Count {
                delivered: u64::MAX,
                in_flight: 0,
            },
            TableReadClass::Data,
        ),
        (
            Count::default(),
            Count {
                delivered: 0,
                in_flight: u64::MAX,
            },
            TableReadClass::Data,
        ),
    ] {
        let (_, input, _, _) = held(b"a");
        let (pool, current) = context(1024 * 1024);
        let (planning, reads) = scope(&input, &current, 128 * 1024, limits(u64::MAX));
        {
            let mut account = reads.0.account();
            account.metadata = metadata;
            account.data = data;
        }
        let before = reads.snapshot();
        let (result, allocations) =
            crate::funding_test_alloc::measure(|| ReadTicket::admit(&reads.0, class, 1));
        assert_eq!(
            result.unwrap_err().refusal(),
            Some(TableReadRefusal::Arithmetic)
        );
        assert_eq!(
            reads.snapshot(),
            before,
            "refused admission changes no counter"
        );
        assert_eq!(allocations.calls, 0);
        assert_eq!(allocations.peak, 0);
        drop((reads, planning));
        assert_eq!(pool.reserved(), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn the_last_u64_byte_settles_but_completion_overflow_faults_conservatively() {
    for corrupted_completion in [false, true] {
        let (_, input, _, _) = held(b"a");
        let (pool, current) = context(1024 * 1024);
        let (planning, reads) = scope(&input, &current, 128 * 1024, limits(u64::MAX));
        reads.0.account().metadata.delivered = u64::MAX - 1;
        let ticket = ReadTicket::admit(&reads.0, TableReadClass::Metadata, 1).unwrap();
        assert_eq!(reads.snapshot().metadata_in_flight, 1);
        if corrupted_completion {
            // Inject an inconsistent state after admission to exercise the
            // defensive completion branch, not a real delivered-byte claim.
            reads.0.account().metadata.delivered = u64::MAX;
            assert_eq!(
                ticket.finish(1).unwrap_err().refusal(),
                Some(TableReadRefusal::Accounting)
            );
            assert!(reads.snapshot().accounting_incomplete);
            assert_eq!(reads.snapshot().metadata_delivered, u64::MAX);
            assert_eq!(reads.snapshot().metadata_in_flight, 1);
            assert_eq!(
                ReadTicket::admit(&reads.0, TableReadClass::Data, 0)
                    .unwrap_err()
                    .refusal(),
                Some(TableReadRefusal::Accounting),
            );
        } else {
            ticket.finish(1).unwrap();
            assert_eq!(reads.snapshot().metadata_delivered, u64::MAX);
            assert_eq!(reads.snapshot().metadata_in_flight, 0);
            assert!(!reads.snapshot().accounting_incomplete);
        }
        drop((reads, planning));
        assert_eq!(pool.reserved(), 0);
    }
}
