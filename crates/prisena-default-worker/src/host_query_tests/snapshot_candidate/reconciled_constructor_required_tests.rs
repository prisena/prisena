//! Real original Required errors at three finite constructor prefixes. The
//! observer only holds execution; Host/source APIs cause each original failure.
use super::*;
use prisena_plugin_delta::logical_component_fixture::{
    ConstructorAllocationEvent as Event, ConstructorAllocationObserver, FixtureError,
};
use prisena_plugin_sdk::local_table::query_reads::TableReadError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RequiredInterruption {
    ChangedBeforeInputs,
    CanceledBeforeSeed,
    ReleasedAfterProvider,
}
impl RequiredInterruption {
    fn sdk_entry(self) -> Option<usize> {
        match self {
            // Current fixture:1 QueryTableReads;2 native's first Required;
            // 3 native commit;4 history JSON;5 Add-origin JSON;6 core initial;
            // 7/8 original recipe slots;9 Add;10 post-reserve;11 first reparse;
            // 12 second reparse;13 post-TC;14 seed Add;15 post-seed.
            // Thus2/11 genuinely precede inputs/seed. Provider creation is
            // observed by its actual named event, never another numeric entry.
            Self::ChangedBeforeInputs => Some(2),
            Self::CanceledBeforeSeed => Some(11),
            Self::ReleasedAfterProvider => None,
        }
    }
    fn code(self) -> &'static str {
        match self {
            Self::ChangedBeforeInputs => "sourceChanged",
            Self::CanceledBeforeSeed => "canceled",
            Self::ReleasedAfterProvider => "sourceReleased",
        }
    }
}
fn original_required_error(error: &FixtureError) -> &TableReadError {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    loop {
        let current = source.expect("original typed TableReadError required");
        if let Some(original) = current.downcast_ref::<TableReadError>() {
            return original;
        }
        source = current.source();
    }
}
// External synchronization belongs to the ordinary Host harness, like probe.
#[derive(Default)]
struct RequiredPrefixSignal {
    seen: AtomicUsize,
    ready: AtomicBool,
    proceed: AtomicBool,
    handler_accessed: AtomicBool,
    provider_created: AtomicBool,
    sdk_at_provider: AtomicUsize,
    boundary_hits: AtomicUsize,
}
struct RequiredPrefixObserver {
    mode: RequiredInterruption,
    signal: Arc<RequiredPrefixSignal>,
}
impl ConstructorAllocationObserver for RequiredPrefixObserver {
    fn allocation_scope(&self, event: Event) {
        if event == Event::EnterFixedArrowHandler {
            self.signal.handler_accessed.store(true, Ordering::Release);
        }
        let reached = if event == Event::EnterSdkOriginalP {
            let entry = self.signal.seen.fetch_add(1, Ordering::AcqRel) + 1;
            self.mode.sdk_entry() == Some(entry)
        } else if event == Event::ProviderCreated {
            self.signal.provider_created.store(true, Ordering::Release);
            self.signal
                .sdk_at_provider
                .store(self.signal.seen.load(Ordering::Acquire), Ordering::Release);
            self.mode == RequiredInterruption::ReleasedAfterProvider
        } else {
            false
        };
        if reached {
            assert_eq!(self.signal.boundary_hits.fetch_add(1, Ordering::AcqRel), 0);
            self.signal.ready.store(true, Ordering::Release);
            let until = Instant::now() + Duration::from_secs(10);
            while !self.signal.proceed.load(Ordering::Acquire) {
                assert!(
                    Instant::now() < until,
                    "Host must perform the real interruption"
                );
                std::thread::yield_now();
            }
        }
        trace::constructor_domain(event);
    }
}
struct ProceedRequiredOnDrop(Arc<RequiredPrefixSignal>);
impl Drop for ProceedRequiredOnDrop {
    fn drop(&mut self) {
        self.0.proceed.store(true, Ordering::Release);
    }
}
// Observe the existing real release callback after its delegate has completed.
// No source gate, Session lookup or retirement behavior is replaced.
struct ReleaseNotifiedAdapter {
    inner: Arc<dyn DefaultFormatAdapter>,
    released: Arc<AtomicBool>,
}
impl DefaultFormatAdapter for ReleaseNotifiedAdapter {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
        self.released.store(true, Ordering::Release);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
}
struct RequiredPrefixAdapter {
    delegate: LocalAdapter,
    held: Mutex<Option<HeldFixtureOpen>>,
    mode: RequiredInterruption,
    signal: Arc<RequiredPrefixSignal>,
    completed: AtomicBool,
    payment: Mutex<
        Option<std::sync::Weak<prisena_plugin_delta::logical_component_fixture::FixturePayment>>,
    >,
}
impl DefaultFormatAdapter for RequiredPrefixAdapter {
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
        let account = job
            .local_execution
            .as_ref()
            .expect("actual current local Job");
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        // The live Host retains this adapter. Transfer its single opaque hold
        // into this callback so it cannot retain a source FD after completion.
        let held = self
            .held
            .lock()
            .unwrap()
            .take()
            .expect("one actual constructor callback");
        let quoted = trace::capture_inspect(
            || held.constructor_candidate_c(),
            |_, getter, _| assert_eq!(getter.count, 0),
        )
        .unwrap();
        assert_eq!(
            quoted.required_error_box,
            std::alloc::Layout::new::<TableReadError>().size()
        );
        let source_headroom = held.constructor_source_planning().unwrap().total;
        // These two fixture owners are separate caller-paid scaffolding, not C.
        let observer_bytes = arc_bytes::<RequiredPrefixObserver>().unwrap();
        let alias_bytes = arc_bytes::<FixtureError>().unwrap();
        let total_p = QueryPlanningOwner::control_bytes()
            .unwrap()
            .checked_add(source_headroom)
            .unwrap()
            .checked_add(quoted.constructor_bytes)
            .unwrap()
            .checked_add(observer_bytes)
            .unwrap()
            .checked_add(alias_bytes)
            .unwrap();
        let p = QueryPlanningOwner::admit(actual.task_context, total_p).unwrap();
        let observer_lease = p.reserve(observer_bytes).unwrap();
        let observer = Arc::new(RequiredPrefixObserver {
            mode: self.mode,
            signal: self.signal.clone(),
        });
        let result = trace::capture_constructor_inspect(
            || {
                trace::capture_inspect(
                    || {
                        held.reconciled_no_stats_with_constructor_observer(
                            &actual,
                            p.clone(),
                            context.clone(),
                            &job,
                            source_headroom,
                            observer.clone(),
                        )
                    },
                    |result, requests, request_domains| {
                        let error = result
                            .as_ref()
                            .err()
                            .expect("real interrupted Required check must refuse");
                        let original = original_required_error(error);
                        let address = original as *const TableReadError as usize;
                        let layout = std::alloc::Layout::new::<TableReadError>();
                        assert!(
                            requests.requests[..requests.count]
                                .iter()
                                .enumerate()
                                .any(|(i, r)| r.address == address
                                    && r.size == layout.size()
                                    && r.align == layout.align()
                                    && request_domains[i] == 0),
                            "same outer typed Box must be one original C-domain request"
                        );
                    },
                )
            },
            |_, domains| {
                let layout = std::alloc::Layout::new::<TableReadError>();
                assert!(domains.sdk_original_p.requests > 0);
                assert!(domains.constructor.matching(layout) > 0);
                eprintln!(
                    "direct C Required prefix={:?} sdkEntry={} outerBox={:?} Crequests={} SDKrequests={} q={} totalComparedToQ=false",
                    self.mode,
                    self.signal.seen.load(Ordering::Acquire),
                    layout,
                    domains.constructor.requests,
                    domains.sdk_original_p.requests,
                    quoted.constructor_bytes
                );
            },
        );
        let error = match result {
            Err(error) => error,
            Ok(_) => panic!("real interrupted Required check must refuse"),
        };
        assert_eq!(self.signal.boundary_hits.load(Ordering::Acquire), 1);
        if let Some(expected) = self.mode.sdk_entry() {
            assert_eq!(self.signal.seen.load(Ordering::Acquire), expected);
        } else {
            assert!(self.signal.provider_created.load(Ordering::Acquire));
            assert_eq!(
                self.signal.seen.load(Ordering::Acquire),
                self.signal.sdk_at_provider.load(Ordering::Acquire) + 1,
                "the genuine native Required check immediately follows the actual provider Arc"
            );
        }
        assert_eq!(
            self.signal.provider_created.load(Ordering::Acquire),
            self.mode == RequiredInterruption::ReleasedAfterProvider
        );
        assert_eq!(
            self.signal.handler_accessed.load(Ordering::Acquire),
            self.mode == RequiredInterruption::ReleasedAfterProvider,
            "only the post-provider failure follows genuine seed materialization"
        );
        let FixtureError::Paid {
            _payment: payment, ..
        } = &error
        else {
            panic!("same original C must cover the owning Required error");
        };
        let payment = Arc::downgrade(payment);
        let original = original_required_error(&error);
        assert_eq!(original.adapter_failure().unwrap().code, self.mode.code());
        let address = original as *const TableReadError as usize;
        let alias_lease = p.reserve(alias_bytes).unwrap();
        let first = Arc::new(error);
        let last = first.clone();
        trace::watch([address, 0]);
        drop(first);
        assert!(!trace::watched_freed()[0]);
        assert!(payment.upgrade().is_some());
        assert!(actual.task_context.memory_pool().reserved() >= total_p);
        let usage = account.usage();
        assert!(usage.reserved >= u64::try_from(total_p).unwrap() && usage.registrations > 0);
        assert!(!usage.fault && !usage.overcommitted);
        drop(last);
        assert!(
            trace::watched_freed()[0],
            "last real error alias releases its original typed Box"
        );
        trace::clear_watch();
        assert!(
            payment.upgrade().is_some(),
            "actual Job escrow remains after error last Drop"
        );
        *self.payment.lock().unwrap() = Some(payment);
        drop(alias_lease);
        drop(observer);
        drop(observer_lease);
        drop(p);
        drop(held);
        self.completed.store(true, Ordering::Release);
        if self.mode == RequiredInterruption::CanceledBeforeSeed {
            context.check_cancelled().map(|_| unreachable!())
        } else {
            Err(AdapterFailure::new(
                "constructorRequiredComplete",
                "mechanism-only",
            ))
        }
    }
}
#[test]
fn original_required_first_errors_before_inside_and_after_direct_constructor_keep_c() {
    prepare_fixed_constructor_bootstrap();
    for mode in [
        RequiredInterruption::ChangedBeforeInputs,
        RequiredInterruption::CanceledBeforeSeed,
        RequiredInterruption::ReleasedAfterProvider,
    ] {
        let source = Source::new();
        let root = table(&source, 16, true, false, false);
        let data = root.join("part.parquet");
        let (inner, inbox) = create_strict_fixture_probe(
            Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
            &root,
        );
        let released = Arc::new(AtomicBool::new(false));
        let metadata_adapter = Arc::new(ReleaseNotifiedAdapter {
            inner,
            released: released.clone(),
        });
        let metadata_host = HostedPlugin::start_with_adapter("delta", move |_| metadata_adapter);
        let (metadata_session, _) =
            open_table(&metadata_host, &root, "required-original-open", b"{}").unwrap();
        let held = inbox.take().unwrap();
        let signal = Arc::new(RequiredPrefixSignal::default());
        let _proceed = ProceedRequiredOnDrop(signal.clone());
        let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
        let adapter = Arc::new(RequiredPrefixAdapter {
            delegate: LocalAdapter(probe.clone()),
            held: Mutex::new(Some(held.clone())),
            mode,
            signal: signal.clone(),
            completed: AtomicBool::new(false),
            payment: Mutex::new(None),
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
        let callback_source = Source::new();
        let session = open(&hosted, &callback_source);
        let job = submit_local(&hosted, &session);
        wait_flag(&signal.ready);
        assert_eq!(source_descriptor_count::<8>(&data), 1);
        match mode {
            RequiredInterruption::ChangedBeforeInputs => {
                use std::io::Write as _;
                std::fs::OpenOptions::new()
                    .append(true)
                    .open(&data)
                    .unwrap()
                    .write_all(&[0])
                    .unwrap();
            }
            RequiredInterruption::CanceledBeforeSeed => {
                hosted.workbench.cancel_job(&job).unwrap();
            }
            RequiredInterruption::ReleasedAfterProvider => {
                assert!(
                    metadata_host
                        .workbench
                        .release_session_reference(
                            &metadata_session,
                            prisena_core::SessionReferenceKind::File
                        )
                        .unwrap()
                );
                wait_flag(&released); // delegate completed the one real release, no verifier retry
            }
        }
        signal.proceed.store(true, Ordering::Release);
        let terminal = hosted.wait_terminal(&job);
        let expected = if mode == RequiredInterruption::CanceledBeforeSeed {
            JobState::Canceled
        } else {
            JobState::Failed
        };
        assert_eq!(state(&terminal), expected, "{terminal:?}");
        if expected == JobState::Failed {
            assert_eq!(
                failure_code(&terminal).as_deref(),
                Some("constructorRequiredComplete")
            );
        }
        assert!(adapter.completed.load(Ordering::Acquire));
        assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
        assert_zero(&probe);
        assert!(
            adapter
                .payment
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .upgrade()
                .is_none()
        );
        assert!(hosted.connection.is_live() && metadata_host.connection.is_live());
        assert_eq!(
            source_descriptor_count::<8>(&data),
            1,
            "opaque owner keeps FD independently of read grant"
        );
        if mode != RequiredInterruption::ReleasedAfterProvider {
            assert!(
                metadata_host
                    .workbench
                    .release_session_reference(
                        &metadata_session,
                        prisena_core::SessionReferenceKind::File
                    )
                    .unwrap()
            );
            wait_flag(&released);
        }
        assert!(
            adapter.held.lock().unwrap().is_none(),
            "callback consumed the adapter hold"
        );
        drop(held);
        wait_source_closed(&data);
        assert!(
            hosted.connection.is_live() && metadata_host.connection.is_live(),
            "source FD retirement does not depend on either Host shutting down"
        );
        drop(adapter);
    }
}
