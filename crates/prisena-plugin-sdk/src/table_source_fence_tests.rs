//! Deterministic SDK mechanism tests. The listing fixture uses real filesystem
//! witnesses but is distinct from the Worker's public native/Job integration.
use super::super::super::{ObservationVerification, witness};
use super::super::{activity, verification};
use super::*;
use prisena_format_worker_runtime::{LocalSourceDirectoryEntry, LocalSourceEntryKind};
use std::sync::{Condvar, mpsc};
use std::time::Duration;

struct ListingFixture {
    files: Arc<Fixture>,
    lists: AtomicUsize,
    block: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
    panic: AtomicBool,
}
impl SourceAccess for ListingFixture {
    fn check(&self) -> Result<(), AdapterFailure> {
        self.files.check()
    }
    fn open(&self, path: &Path, check: Check<'_>) -> Result<LocalSource, AdapterFailure> {
        self.files.open(path, check)
    }
    fn retained_bytes(&self) -> u64 {
        self.files.retained_bytes() + size_of::<Self>() as u64
    }
    fn list(
        &self,
        directory: LocalSourceDirectory<'_>,
        limits: LocalSourceTreeLimits,
        check: Check<'_>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
        self.lists.fetch_add(1, Ordering::AcqRel);
        check()?;
        if let Some((entered, release)) = self.block.lock().unwrap().take() {
            entered.send(()).unwrap();
            release.recv().unwrap();
        }
        assert!(
            !self.panic.swap(false, Ordering::AcqRel),
            "trusted listing panic"
        );
        let path = match directory {
            LocalSourceDirectory::Root => self.files.root.clone(),
            LocalSourceDirectory::Descendant(path) => self.files.root.join(path),
        };
        let before = witness(&fs::metadata(&path).unwrap());
        let mut entries = Vec::new();
        for entry in fs::read_dir(&path).unwrap() {
            check()?;
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            entries.push(LocalSourceDirectoryEntry {
                name: entry.file_name().into_string().unwrap(),
                kind: if meta.is_dir() {
                    LocalSourceEntryKind::Directory
                } else {
                    LocalSourceEntryKind::File
                },
                witness: witness(&meta),
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let raw_entries = entries.len() + 2;
        let retained_bytes = entries.capacity() * size_of::<LocalSourceDirectoryEntry>()
            + entries.iter().map(|e| e.name.capacity()).sum::<usize>();
        if raw_entries > limits.raw_entries || retained_bytes > limits.retained_bytes {
            return Err(failure("sourceTreeByteLimit"));
        }
        Ok(LocalSourceDirectoryListing {
            witness: before,
            entries,
            raw_entries,
            retained_bytes,
        })
    }
}
fn listed(
    discovery: bool,
) -> (
    Arc<ListingFixture>,
    Arc<FrozenTableInput>,
    TableMemberId,
    CaptureRuntime,
) {
    let files = Fixture::new(b"held");
    fs::create_dir(files.root.join("required")).unwrap();
    fs::write(files.root.join("required/evidence"), b"v0").unwrap();
    let access = Arc::new(ListingFixture {
        files,
        lists: AtomicUsize::new(0),
        block: Mutex::new(None),
        panic: AtomicBool::new(false),
    });
    let runtime = CaptureRuntime::new(
        "source-fence",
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
        access.clone(),
        runtime.clone(),
        TableInputLimits::default(),
    )
    .unwrap();
    capture
        .list(
            LocalSourceDirectory::Descendant(Path::new("required")),
            if discovery {
                ObservationVerification::Discovery
            } else {
                ObservationVerification::Required
            },
            &mut || Ok(()),
        )
        .unwrap();
    let id = capture
        .observe_member(Path::new("member"), &mut || Ok(()))
        .unwrap();
    let input = Arc::new(capture.finish(&mut || Ok(())).unwrap());
    (access, input, id, runtime)
}
fn verify(reads: &QueryTableReads, input: &FrozenTableInput) -> Result<(), TableReadError> {
    let _activity = reads.register_activity()?;
    verification::verify(
        reads,
        input,
        JobGate::Scripted(&mut |_| Ok(())),
        activity::Phase::Open,
    )
}

#[test]
fn exact_listing_prior_refuses_one_less_before_listing_and_preserves_payload_counters() {
    let (access, input, _, _) = listed(false);
    let (_, current) = context(32 * 1024 * 1024);
    let listing = QueryTableReads::verification_listing_bytes(input.namespaces[0].limits).unwrap();
    let (attempt, quote_allocations) = crate::funding_test_alloc::measure(|| {
        QueryTableReads::required_verification_attempt_bytes(&input)
    });
    let attempt = attempt.unwrap();
    assert_eq!(
        quote_allocations.calls, 0,
        "sealed input dimensions are borrowed"
    );
    assert_eq!(
        attempt,
        QueryTableReads::verification_error_bytes().unwrap() + listing
    );
    let required = p_controls(&current) + QueryTableReads::control_bytes().unwrap() + attempt;
    for p in [required - 1, required] {
        let (_, reads) = scope(&input, &current, p, limits(100));
        let before = access.lists.load(Ordering::Acquire);
        let (result, allocations) = crate::funding_test_alloc::measure(|| verify(&reads, &input));
        if p < required {
            assert_eq!(
                result.unwrap_err().refusal(),
                Some(TableReadRefusal::Funding(FundingError::Capacity))
            );
            assert_eq!(access.lists.load(Ordering::Acquire), before);
            assert_eq!(
                allocations.calls, 0,
                "no native/listing owner before P admission"
            );
        } else {
            result.unwrap();
            assert_eq!(access.lists.load(Ordering::Acquire), before + 1);
            assert!(allocations.peak <= listing);
            eprintln!(
                "funded Required listing: exactP={} listingAndScratch={} errorOwnerOverlap={} actualRequested={} actualPeak={}",
                required,
                listing,
                QueryTableReads::verification_error_bytes().unwrap(),
                allocations.requested,
                allocations.peak
            );
        }
        assert_eq!(
            reads.snapshot(),
            QueryReadSnapshot::default(),
            "stat/list are not Metadata or Data payload"
        );
    }
}

#[test]
fn sealed_attempt_quote_excludes_discovery_and_reuses_sequential_listing_storage() {
    let (discovery, input, _, _) = listed(true);
    let (_, current) = context(32 * 1024 * 1024);
    let attempt = QueryTableReads::required_verification_attempt_bytes(&input).unwrap();
    assert_eq!(
        attempt,
        QueryTableReads::verification_error_bytes().unwrap()
    );
    let p = p_controls(&current) + QueryTableReads::control_bytes().unwrap() + attempt;
    let (_, reads) = scope(&input, &current, p, limits(100));
    let before = discovery.lists.load(Ordering::Acquire);
    verify(&reads, &input).unwrap();
    assert_eq!(discovery.lists.load(Ordering::Acquire), before);
    drop(reads);

    let (access, _old_input, _, runtime) = listed(false);
    fs::create_dir(access.files.root.join("second-required")).unwrap();
    fs::write(access.files.root.join("second-required/evidence"), b"v1").unwrap();
    let mut capture =
        TableInputCapture::from_access(access.clone(), runtime, TableInputLimits::default())
            .unwrap();
    for path in ["required", "second-required"] {
        capture
            .list(
                LocalSourceDirectory::Descendant(Path::new(path)),
                ObservationVerification::Required,
                &mut || Ok(()),
            )
            .unwrap();
    }
    let input = capture.finish(&mut || Ok(())).unwrap();
    let bodies = input
        .namespaces
        .iter()
        .map(|namespace| QueryTableReads::verification_listing_bytes(namespace.limits).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(bodies.len(), 2);
    let attempt = QueryTableReads::required_verification_attempt_bytes(&input).unwrap();
    let error = QueryTableReads::verification_error_bytes().unwrap();
    assert_eq!(attempt, error + bodies.iter().copied().max().unwrap());
    assert!(attempt < error + bodies.iter().sum::<usize>());
    let p = p_controls(&current) + QueryTableReads::control_bytes().unwrap() + attempt;
    let (_, reads) = scope(&input, &current, p, limits(100));
    let before = access.lists.load(Ordering::Acquire);
    verify(&reads, &input).unwrap();
    assert_eq!(access.lists.load(Ordering::Acquire), before + 2);
    assert_eq!(reads.snapshot(), QueryReadSnapshot::default());
}

#[test]
fn same_input_slot_serializes_independently_funded_and_legacy_verification() {
    let (access, input, _, runtime) = listed(false);
    let (_, current) = context(32 * 1024 * 1024);
    let (_, first) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let (_, second) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let (entered, observe) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    *access.block.lock().unwrap() = Some((entered, resume));
    let worker_input = input.clone();
    let handle = std::thread::spawn(move || verify(&first, &worker_input));
    observe.recv_timeout(Duration::from_secs(2)).unwrap();
    let before = access.lists.load(Ordering::Acquire);
    let (result, allocations) = crate::funding_test_alloc::measure(|| verify(&second, &input));
    assert_eq!(
        result.unwrap_err().refusal(),
        Some(TableReadRefusal::VerificationBusy)
    );
    assert_eq!(allocations.calls, 0);
    assert_eq!(
        input.verify(&runtime, &mut || Ok(())).unwrap_err().code,
        "tableInputDescriptorLimit"
    );
    assert_eq!(access.lists.load(Ordering::Acquire), before);
    release.send(()).unwrap();
    handle.join().unwrap().unwrap();
    input.verify(&runtime, &mut || Ok(())).unwrap();
    access.panic.store(true, Ordering::Release);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || input.verify(&runtime, &mut || Ok(()))
        ))
        .is_err()
    );
    input.verify(&runtime, &mut || Ok(())).unwrap();
}

#[tokio::test]
async fn final_required_fence_runs_after_activity_cleanup_but_safe_bytes_may_survive() {
    let (access, input, id, _) = listed(false);
    let (pool, current) = context(16 * 1024 * 1024);
    let (planning, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let bytes = scripted(
        &reads,
        &input,
        Funding::Planning(&planning),
        id,
        0..4,
        TableReadClass::Metadata,
    )
    .unwrap();
    let guard = reads.register_activity().unwrap();
    reads.request_close();
    reads.request_close();
    let closing = reads.close().unwrap();
    assert_eq!(
        reads.close().err().unwrap().refusal(),
        Some(TableReadRefusal::Closed)
    );
    assert_eq!(
        scripted(
            &reads,
            &input,
            Funding::Planning(&planning),
            id,
            0..4,
            TableReadClass::Metadata
        )
        .unwrap_err()
        .refusal(),
        Some(TableReadRefusal::Closed)
    );
    let mut waiting = Box::pin(closing.wait());
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut waiting)
            .await
            .is_err()
    );
    fs::write(access.files.root.join("required/new"), b"after-last-read").unwrap();
    drop(guard);
    let quiescent = waiting.await.unwrap();
    let failure = quiescent
        .verify_final_inner(&input, JobGate::Scripted(&mut |_| Ok(())))
        .err()
        .unwrap();
    assert_eq!(failure.adapter_failure().unwrap().code, "sourceChanged");
    let same = reads.first_failure().unwrap();
    assert!(Arc::ptr_eq(
        match &failure.0 {
            ErrorValue::Source(p) => p,
            _ => panic!(),
        },
        match &same.0 {
            ErrorValue::Source(p) => p,
            _ => panic!(),
        }
    ));
    drop((failure, same, reads, planning, current, input, access));
    assert_eq!(bytes.as_ref(), b"held");
    assert!(pool.reserved() > 0);
    drop(bytes);
    assert_eq!(pool.reserved(), 0);
}

#[tokio::test]
async fn discovery_append_keeps_published_recipe_and_final_token_is_unique() {
    let (access, input, _, _) = listed(true);
    let (_, current) = context(16 * 1024 * 1024);
    let (_, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    fs::write(access.files.root.join("required/v1"), b"new discovery").unwrap();
    verify(&reads, &input).unwrap();
    let token = reads
        .close()
        .unwrap()
        .wait()
        .await
        .unwrap()
        .verify_final_inner(&input, JobGate::Scripted(&mut |_| Ok(())))
        .unwrap();
    assert!(token.matches_input(&input));
    assert_eq!(token.snapshot(), QueryReadSnapshot::default());
    assert!(reads.close().is_err());
    assert!(reads.register_activity().is_err());
}

#[test]
fn queued_activity_survives_dropped_awaiter_and_does_no_late_work() {
    let (_fixture, input, _, _) = held(b"abc");
    let (_, current) = context(16 * 1024 * 1024);
    let (_, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let block = Arc::new((Mutex::new(false), Condvar::new()));
    let blocker = block.clone();
    let (entered, observe) = mpsc::channel();
    runtime.spawn_blocking(move || {
        entered.send(()).unwrap();
        let (lock, wake) = &*blocker;
        let mut ready = lock.lock().unwrap();
        while !*ready {
            ready = wake.wait(ready).unwrap();
        }
    });
    observe.recv_timeout(Duration::from_secs(2)).unwrap();
    let guard = reads.register_activity().unwrap();
    let (finished, done) = mpsc::channel();
    let queued = runtime.spawn_blocking(move || {
        assert_eq!(
            guard.check().unwrap_err().refusal(),
            Some(TableReadRefusal::Closed)
        );
        drop(guard);
        finished.send(()).unwrap();
    });
    drop(queued);
    let closing = reads.close().unwrap();
    runtime.block_on(async {
        let mut waiting = Box::pin(closing.wait());
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut waiting)
                .await
                .is_err()
        );
        *block.0.lock().unwrap() = true;
        block.1.notify_all();
        tokio::time::timeout(Duration::from_secs(2), waiting)
            .await
            .unwrap()
            .unwrap();
    });
    done.recv_timeout(Duration::from_secs(2)).unwrap();
    runtime.shutdown_timeout(Duration::from_secs(2));
}

#[test]
fn coupled_funded_source_registers_before_queue_and_plan_retention_does_not_block_final() {
    let (fixture, input, _, capture) = held(b"held");
    let (pool, current) = context(16 * 1024 * 1024);
    let (planning, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let source = funded_table_blocking_batch_source(
        Arc::new(Schema::empty()),
        256 * 1024,
        planning.clone(),
        reads.clone(),
        move |_, _, _| {
            count.fetch_add(1, Ordering::AcqRel);
            Ok(Box::new(std::iter::empty()))
        },
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let block = Arc::new((Mutex::new(false), Condvar::new()));
    let blocker = block.clone();
    let (entered, observe) = mpsc::channel();
    runtime.spawn_blocking(move || {
        entered.send(()).unwrap();
        let mut ready = blocker.0.lock().unwrap();
        while !*ready {
            ready = blocker.1.wait(ready).unwrap();
        }
    });
    observe.recv_timeout(Duration::from_secs(2)).unwrap();
    runtime.block_on(async {
        let mut stream = source.execute(current.task_ctx());
        reads.request_close();
        source.drain.request_close().unwrap();
        source.drain.request_close().unwrap();
        let closing = reads.close().unwrap();
        let mut waiting = Box::pin(async {
            let (quiescent, drained) = tokio::join!(closing.wait(), source.drain.close_and_wait());
            drained.unwrap();
            quiescent.unwrap()
        });
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut waiting)
                .await
                .is_err()
        );
        *block.0.lock().unwrap() = true;
        block.1.notify_all();
        let quiescent = tokio::time::timeout(Duration::from_secs(2), waiting)
            .await
            .unwrap();
        assert_eq!(
            calls.load(Ordering::Acquire),
            0,
            "closed queued work never invokes its factory"
        );
        assert!(stream.next().await.is_none());
        assert!(
            quiescent
                .verify_final_inner(&input, JobGate::Scripted(&mut |_| Ok(())))
                .unwrap()
                .matches_input(&input)
        );
        assert_eq!(reads.snapshot(), QueryReadSnapshot::default());
        assert_eq!(fixture.opens.load(Ordering::Acquire), 1);
        drop(stream);
    });
    runtime.shutdown_timeout(Duration::from_secs(2));
    drop((source, reads, planning, current, input, capture, fixture));
    assert_eq!(pool.reserved(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn coupled_running_held_read_drains_actual_factory_before_final_and_last_bytes_drop() {
    let (fixture, input, id, capture) = held(b"held");
    let (pool, current) = context(16 * 1024 * 1024);
    let (planning, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let block = release.clone();
    let retained = Arc::new(Mutex::new(None));
    drop(retained.lock().unwrap());
    let observer = retained.clone();
    let source_input = input.clone();
    let source_reads = reads.clone();
    let (entered, observe) = mpsc::channel();
    let entered = Arc::new(Mutex::new(Some(entered)));
    let source = funded_table_blocking_batch_source(
        Arc::new(Schema::empty()),
        256 * 1024,
        planning.clone(),
        reads.clone(),
        move |_, _, working| {
            let execution = source_reads.execution(working).unwrap();
            let bytes = scripted(
                &execution.scope,
                &source_input,
                Funding::Working(&execution.working),
                id,
                0..4,
                TableReadClass::Data,
            )
            .unwrap();
            *observer.lock().unwrap() = Some(bytes);
            entered.lock().unwrap().take().unwrap().send(()).unwrap();
            let mut ready = block.0.lock().unwrap();
            while !*ready {
                ready = block.1.wait(ready).unwrap();
            }
            Ok(Box::new(std::iter::empty()))
        },
    )
    .unwrap();
    let mut stream = source.execute(current.task_ctx());
    observe.recv_timeout(Duration::from_secs(2)).unwrap();
    let closing = reads.close().unwrap();
    let mut waiting = Box::pin(async {
        let (quiescent, drained) = tokio::join!(closing.wait(), source.drain.close_and_wait());
        drained.unwrap();
        quiescent.unwrap()
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut waiting)
            .await
            .is_err()
    );
    *release.0.lock().unwrap() = true;
    release.1.notify_all();
    let quiescent = tokio::time::timeout(Duration::from_secs(2), waiting)
        .await
        .unwrap();
    assert!(stream.next().await.is_none());
    assert_eq!(reads.snapshot().data_delivered, 4);
    assert_eq!(reads.snapshot().metadata_delivered, 0);
    quiescent
        .verify_final_inner(&input, JobGate::Scripted(&mut |_| Ok(())))
        .unwrap();
    let bytes = retained.lock().unwrap().take().unwrap();
    drop((
        stream, source, reads, planning, current, input, capture, fixture, retained,
    ));
    assert_eq!(bytes.as_ref(), b"held");
    assert_eq!(pool.reserved(), 8 * 1024 * 1024 + 256 * 1024);
    drop(bytes);
    assert_eq!(pool.reserved(), 0);
}

#[tokio::test]
async fn abandoned_ticket_and_panicking_actual_activity_refuse_quiescence() {
    let (_fixture, input, _, _capture) = held(b"held");
    let (_, current) = context(16 * 1024 * 1024);
    let (_, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    drop(ReadTicket::admit(&reads.0, TableReadClass::Data, 4).unwrap());
    let error = reads.close().unwrap().wait().await.err().unwrap();
    assert_eq!(error.refusal(), Some(TableReadRefusal::Accounting));
    assert_eq!(
        reads.snapshot().data_in_flight,
        4,
        "unknown delivery is never fabricated zero"
    );
    let (_, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let activity = reads.register_activity().unwrap();
    assert!(
        std::thread::spawn(move || {
            let _activity = activity;
            panic!("trusted activity panic");
        })
        .join()
        .is_err()
    );
    assert_eq!(
        reads.close().unwrap().wait().await.err().unwrap().refusal(),
        Some(TableReadRefusal::Accounting)
    );
}

#[tokio::test]
async fn synchronous_stop_after_dispatched_read_still_runs_its_completion_gate() {
    let (_fixture, input, id, _capture) = held(b"held");
    let (_, current) = context(16 * 1024 * 1024);
    let (planning, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let guard = reads.register_activity().unwrap();
    let completions = Cell::new(0usize);
    let mut job = |phase| {
        if matches!(phase, ReadPhase::Completion) {
            completions.set(completions.get() + 1);
        }
        Ok(())
    };
    let mut read = |reader: &mut crate::local_source::LocalSourceReader, output: &mut [u8]| {
        let result = reader.read(output);
        reads.request_close();
        result
    };
    let mut policy = QueryPolicy::new(
        &reads.0,
        Funding::Planning(&planning),
        TableReadClass::Metadata,
        &(0..4),
        usize::MAX,
        JobGate::Scripted(&mut job),
    )
    .unwrap();
    policy.read_hook = Some(&mut read);
    let error = input.read_scoped(id, 0..4, 4, &mut policy).unwrap_err();
    drop(policy);
    drop(guard);
    assert_eq!(error.refusal(), Some(TableReadRefusal::Closed));
    assert_eq!(reads.snapshot().metadata_delivered, 4);
    assert_eq!(reads.snapshot().metadata_in_flight, 0);
    assert!(
        completions.get() > 0,
        "stop does not erase actual dispatched-request completion checks"
    );
    reads
        .close()
        .unwrap()
        .wait()
        .await
        .unwrap()
        .verify_final_inner(&input, JobGate::Scripted(&mut |_| Ok(())))
        .unwrap();
}

#[tokio::test]
async fn synchronous_stop_after_dispatched_listing_still_runs_its_completion_gate() {
    let (_fixture, input, _, _capture) = listed(false);
    let (_, current) = context(16 * 1024 * 1024);
    let (_, reads) = scope(&input, &current, 8 * 1024 * 1024, limits(100));
    let completions = Cell::new(0usize);
    let mut job = |phase| {
        if matches!(phase, ReadPhase::Completion) {
            completions.set(completions.get() + 1);
            // Initial verification, listing start, then the one entry's last
            // traversal check. Stop immediately before the listing returns.
            if completions.get() == 3 {
                reads.request_close();
            }
        }
        Ok(())
    };
    let error = verification::verify(
        &reads,
        &input,
        JobGate::Scripted(&mut job),
        activity::Phase::Open,
    )
    .unwrap_err();
    assert_eq!(error.refusal(), Some(TableReadRefusal::Closed));
    assert_eq!(
        completions.get(),
        4,
        "whole-listing completion is distinct from traversal checkpoints"
    );
    assert_eq!(reads.snapshot(), QueryReadSnapshot::default());
    reads
        .close()
        .unwrap()
        .wait()
        .await
        .unwrap()
        .verify_final_inner(&input, JobGate::Scripted(&mut |_| Ok(())))
        .unwrap();
}
