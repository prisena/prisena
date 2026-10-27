//! Genuine constructor prerequisite probes, using the one existing TLS tracer.
use super::*;
use prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap;

#[test]
fn fixed_constructor_bootstrap_cold_then_warm_on_fresh_test_process() {
    const CHILD: &str = "PRISENA_FIXED_CTOR_BOOTSTRAP_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::fixed_constructor_bootstrap_cold_then_warm_on_fresh_test_process"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fresh bootstrap child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "fresh bootstrap child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    // These invocations use no source, fake Snapshot, callback P or user input.
    let (_, cold) = trace::capture(prepare_fixed_constructor_bootstrap);
    let (_, warm) = trace::capture(prepare_fixed_constructor_bootstrap);
    assert!(
        cold.count > 0,
        "fresh process must actually observe accessible fixed cache initialization"
    );
    assert_eq!(
        warm.count, 0,
        "same compiled schema/name cache force must allocate0 when warm"
    );
    eprintln!(
        "fixed constructor accessible cache cold {} requests/{} bytes {:?}; warm {} requests/{} bytes",
        cold.count,
        cold.bytes,
        &cold.requests[..cold.count],
        warm.count,
        warm.bytes
    );
    // Private core ARROW_HANDLER is not forceable; no fabricated table is used.
    // Its first genuine constructor access stays separately inventoried, not
    // inferred by subtracting arbitrary cold/warm constructor totals.
}

#[test]
fn real_borrowed_constructor_keeps_source_for_encoded_root_and_schema_8192() {
    let source = Source::new();
    let old = table(&source, 1, false, false, false);
    let commit = old.join("_delta_log/00000000000000000000.json");
    let lines = std::fs::read_to_string(&commit).unwrap();
    let mut actions = lines
        .lines()
        .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
        .collect::<Vec<_>>();
    let schema = actions[1]["metaData"]["schemaString"].as_str().unwrap();
    let mut padded = schema.to_owned();
    padded.extend(std::iter::repeat_n(' ', 8192 - padded.len()));
    actions[1]["metaData"]["schemaString"] = serde_json::Value::String(padded);
    let bytes = actions
        .into_iter()
        .map(|v| v.to_string() + "\n")
        .collect::<String>();
    assert!(bytes.len() <= 32768);
    std::fs::write(&commit, bytes).unwrap();
    // This same combined root previously failed native token-shape admission.
    // Exercise the actual submitted Open and constructor after the encoding fix;
    // preserve the original read-only source and prior-payment requirements.
    let root = source.root.join("reconciled %2F #? 列");
    std::fs::rename(old, &root).unwrap();
    let root = root.canonicalize().unwrap();
    let (adapter, inbox) = create_strict_fixture_probe(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
    );
    let metadata_host = HostedPlugin::start_with_adapter("delta", move |_| adapter);
    let (session, _) =
        open_table(&metadata_host, &root, "encoded-constructor-root", b"{}").unwrap();
    let held = inbox.take().unwrap();
    for offset in [0, (1_u64 << 53) - 1] {
        assert_eq!(run_held(held.clone(), offset).rounds, 2);
    }
    let data = root.join("part.parquet");
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    assert!(
        metadata_host
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    drop(held);
    wait_source_closed(&data);
    assert!(metadata_host.connection.is_live());
}

// Candidate-only actual Host/central Job test. Source setup/headroom is trusted
// original P; the direct C amount is always the source-derived private quote.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ConstructorTraceMode {
    WholeEntry,
    SourceSeparated {
        expected_fixed_arrow_requests: usize,
    },
}
struct SourceConstructorObserver;
impl prisena_plugin_delta::logical_component_fixture::ConstructorAllocationObserver
    for SourceConstructorObserver
{
    fn allocation_scope(
        &self,
        event: prisena_plugin_delta::logical_component_fixture::ConstructorAllocationEvent,
    ) {
        trace::constructor_domain(event);
    }
}
struct PaidConstructorObserver {
    _observer: Arc<SourceConstructorObserver>,
    _lease: prisena_plugin_sdk::query_funding::PlanningLease,
}
struct ConstructorQuoteAdapter {
    delegate: LocalAdapter,
    held: HeldFixtureOpen,
    one_less: bool,
    // Observation only: three small-source cases use the existing exact Trace.
    // High-cardinality maxima retain FamilyTrace's nontruncating observer.
    trace_seed_owners: bool,
    trace_mode: ConstructorTraceMode,
    expected_seed_path: Option<String>,
    completed: AtomicBool,
    quoted: AtomicUsize,
    payment: Mutex<
        Option<std::sync::Weak<prisena_plugin_delta::logical_component_fixture::FixturePayment>>,
    >,
}
impl DefaultFormatAdapter for ConstructorQuoteAdapter {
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
            .expect("actual original local Job account");
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let quoted = trace::capture_inspect(
            || self.held.constructor_candidate_c(),
            |_, log, _| {
                assert_eq!(
                    log.count, 0,
                    "original borrowed dimensions + warm pure Layout getter"
                )
            },
        )
        .unwrap();
        assert!(quoted.constructor_bytes > quoted.native_controls + quoted.required_error_box);
        self.quoted
            .store(quoted.constructor_bytes, Ordering::Release);
        // Fresh source controls and sequential Required attempts borrow their
        // limits from the same sealed input; no fixed128MiB fixture headroom.
        // This subdivision still does not supply full Query planning/W.
        let source_headroom = self.held.constructor_source_planning().unwrap().total;
        let observer_bytes = if !self.one_less
            && matches!(
                self.trace_mode,
                ConstructorTraceMode::SourceSeparated { .. }
            ) {
            arc_bytes::<SourceConstructorObserver>().unwrap()
        } else {
            0
        };
        let total_p = QueryPlanningOwner::control_bytes()
            .unwrap()
            .checked_add(source_headroom)
            .unwrap()
            .checked_add(quoted.constructor_bytes)
            .unwrap()
            .checked_add(observer_bytes)
            .unwrap()
            .checked_sub(usize::from(self.one_less))
            .unwrap();
        let p = QueryPlanningOwner::admit(actual.task_context, total_p).unwrap();
        let mut observation_setup = None;
        if self.one_less {
            let result = trace::capture_inspect(
                || {
                    self.held.reconciled_no_stats_with_constructor_candidate(
                        &actual,
                        p.clone(),
                        context,
                        &job,
                        source_headroom,
                    )
                },
                |_, refused, _| {
                    assert_eq!(
                        refused.count, 0,
                        "q-1 must refuse before original typed/URL/core/Arrow copies"
                    );
                },
            );
            assert!(matches!(
                result,
                Err(
                    prisena_plugin_delta::logical_component_fixture::FixtureError::Funding(
                        prisena_plugin_sdk::query_funding::FundingError::Capacity
                    )
                )
            ));
        } else {
            let result = if let ConstructorTraceMode::SourceSeparated {
                expected_fixed_arrow_requests,
            } = self.trace_mode
            {
                let lease = p.reserve(observer_bytes).unwrap();
                let observer = Arc::new(SourceConstructorObserver);
                let witness = self.held.constructor_source_layout_witness().unwrap();
                verify_partition_set_backend(&p, &witness);
                let result = trace::capture_constructor_inspect(
                    || {
                        self.held.reconciled_no_stats_with_constructor_observer(
                            &actual,
                            p.clone(),
                            context,
                            &job,
                            source_headroom,
                            observer.clone(),
                        )
                    },
                    |_, recorded| {
                        verify_constructor_source_domains(
                            recorded,
                            &witness,
                            expected_fixed_arrow_requests,
                        )
                    },
                );
                observation_setup = Some(PaidConstructorObserver {
                    _observer: observer,
                    _lease: lease,
                });
                result
            } else {
                let run = || {
                    self.held.reconciled_no_stats_with_constructor_candidate(
                        &actual,
                        p.clone(),
                        context,
                        &job,
                        source_headroom,
                    )
                };
                if self.trace_seed_owners {
                    trace::capture_families_inspect(
                        || {
                            trace::capture_inspect(run, |result, requests, _| {
                                verify_genuine_nested_array_owners(
                                    result.as_ref().unwrap(),
                                    requests,
                                );
                            })
                        },
                        |_, families| {
                            observe_genuine_constructor_layout_families(
                                families,
                                quoted.constructor_bytes,
                            )
                        },
                    )
                } else {
                    trace::capture_families_inspect(run, |_, families| {
                        observe_genuine_constructor_layout_families(
                            families,
                            quoted.constructor_bytes,
                        )
                    })
                }
            };
            let fixture = result.unwrap();
            if let Some(expected) = &self.expected_seed_path {
                assert_eq!(
                    fixture.constructor_seed_path(),
                    Some(expected.as_str()),
                    "real canonical seed re-encodes the once-decoded original Add path exactly once"
                );
            }
            assert_eq!(fixture.reserve_calls(), 1);
            fixture.final_required().unwrap();
            *self.payment.lock().unwrap() = Some(fixture.payment_weak());
            let provider = fixture.provider();
            fixture.validate_provider_origin(&provider).unwrap();
            let schema = provider.schema();
            assert!(!schema.fields().is_empty());
            drop(schema);
            drop(provider);
            drop(fixture);
            assert!(
                self.payment
                    .lock()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .upgrade()
                    .is_some(),
                "actual Job escrow retains the original q through callback outcome"
            );
        }
        drop(observation_setup);
        drop(p);
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "constructorCandidateComplete",
            "mechanism-only",
        ))
    }
}
fn verify_genuine_nested_array_owners(
    fixture: &prisena_plugin_delta::logical_component_fixture::HeldFixtureProvider,
    requests: &trace::Trace,
) {
    let owners = fixture
        .constructor_nested_array_reference_witness()
        .expect("same genuine held Snapshot has two nested seed StructArrays");
    assert_ne!(owners[0].0, owners[1].0, "distinct live Vec owners");
    assert!(
        fixture.payment_weak().upgrade().is_some(),
        "original C is live throughout the borrowed pointer witness"
    );
    for (address, children) in owners {
        assert_eq!(children, 5);
        let layout =
            std::alloc::Layout::array::<datafusion::arrow::array::ArrayRef>(children).unwrap();
        assert!(
            requests.requests[..requests.count]
                .iter()
                .any(|request| request.address == address
                    && request.size == layout.size()
                    && request.align == layout.align()),
            "the live nested columns Vec must match its own current constructor request"
        );
    }
}

#[test]
fn direct_constructor_candidate_q_and_q_minus_one_use_original_actual_job() {
    const CHILD: &str = "PRISENA_DIRECT_C_CANDIDATE_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::direct_constructor_candidate_q_and_q_minus_one_use_original_actual_job"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fresh candidate child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "candidate child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    prepare_fixed_constructor_bootstrap();
    use prisena_plugin_delta::logical_component_fixture::{
        constructor_candidate_diagnostics_off, constructor_candidate_layout_witness,
    };
    assert!(constructor_candidate_diagnostics_off());
    let prisena_plugin_delta::logical_component_fixture::ConstructorCandidateLayoutWitness {
        logical_vectors: vectors,
        constants_requests,
        pairs,
        global_supported: global,
    } = constructor_candidate_layout_witness().unwrap();
    assert!(!global, "global Scalar<=8 refusal is preserved");
    assert!(vectors.iter().all(|l| l.align() == 16));
    assert!(constants_requests.iter().all(|l| l.align() == 16));
    let scalar_bytes = vectors[3].size() / 5; // logical constants length, not capacity
    assert_eq!(constants_requests[0].size(), 4 * scalar_bytes);
    assert_eq!(constants_requests[1].size(), 8 * scalar_bytes);
    assert_eq!(pairs.align(), 16);
    for (fields, partition, binary) in [(1, false, false), (1, false, true), (16, true, false)] {
        let source = Source::new();
        let (metadata_host, metadata_session, held) = held(&source, fields, partition, binary);
        let data = source.root.join("reconciled-fixture/part.parquet");
        let q = held.constructor_candidate_c().unwrap().constructor_bytes;
        for one_less in [true, false] {
            let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
            let adapter = Arc::new(ConstructorQuoteAdapter {
                delegate: LocalAdapter(probe.clone()),
                held: held.clone(),
                one_less,
                trace_seed_owners: true,
                trace_mode: ConstructorTraceMode::WholeEntry,
                expected_seed_path: None,
                completed: AtomicBool::new(false),
                quoted: AtomicUsize::new(0),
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
            let terminal = hosted.wait_terminal(&job);
            assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
            assert_eq!(
                failure_code(&terminal).as_deref(),
                Some("constructorCandidateComplete")
            );
            assert!(adapter.completed.load(Ordering::Acquire));
            assert_eq!(adapter.quoted.load(Ordering::Acquire), q);
            assert_zero(&probe);
            if let Some(payment) = adapter.payment.lock().unwrap().as_ref() {
                assert!(
                    payment.upgrade().is_none(),
                    "actual terminal cleanup releases original q"
                );
            }
            assert!(hosted.connection.is_live());
        }
        assert_eq!(source_descriptor_count::<8>(&data), 1);
        assert!(
            metadata_host
                .workbench
                .release_session_reference(
                    &metadata_session,
                    prisena_core::SessionReferenceKind::File,
                )
                .unwrap()
        );
        drop(held);
        wait_source_closed(&data);
        assert!(metadata_host.connection.is_live());
    }
    assert!(constructor_candidate_diagnostics_off());
}

// Supplements the unchanged normal-root constructor positives. This uses a
// genuine strict submitted Open below an ancestor named _delta_log, never a
// fabricated kernel error or a permanently failing constructor implementation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RecipeErrorOutcome {
    OneLess,
    OrdinaryFailure,
    OriginalPanic,
}
#[derive(Default)]
struct RecipeErrorObservation {
    payment: Mutex<
        Option<std::sync::Weak<prisena_plugin_delta::logical_component_fixture::FixturePayment>>,
    >,
    final_owner_drops: AtomicUsize,
    first_alias_drop_kept_error: AtomicBool,
    box_freed: AtomicBool,
    string_freed: AtomicBool,
    payment_live_before_error_drop: AtomicBool,
    payment_live_after_error_drop: AtomicBool,
    original_pool_prepaid_before_error_drop: AtomicBool,
    original_pool_prepaid_after_error_drop: AtomicBool,
    original_account_prepaid_at_error_drop: AtomicBool,
}
// Field order keeps the first original error ahead of this wrapper's lease.
// The wrapper is test scaffolding, funded separately from the trusted SDK P
// allowance; its bytes are NOT silently added to native constructor C.
struct RetainedRecipeError {
    error: Option<prisena_plugin_delta::logical_component_fixture::FixtureError>,
    payment: std::sync::Weak<prisena_plugin_delta::logical_component_fixture::FixturePayment>,
    pool: std::sync::Weak<dyn datafusion::execution::memory_pool::MemoryPool>,
    account: prisena_format_worker_runtime::LocalExecutionHandle,
    total_p: usize,
    observed: Arc<RecipeErrorObservation>,
    _alias_lease: prisena_plugin_sdk::query_funding::PlanningLease,
}
impl Drop for RetainedRecipeError {
    fn drop(&mut self) {
        // Do not assert/panic in an original panic payload destructor. Watch on
        // THIS final-Drop thread: the existing allocator watch is thread-local.
        self.observed
            .payment_live_before_error_drop
            .store(self.payment.upgrade().is_some(), Ordering::Release);
        self.observed.original_pool_prepaid_before_error_drop.store(
            self.pool
                .upgrade()
                .is_some_and(|p| p.reserved() >= self.total_p),
            Ordering::Release,
        );
        let usage = self.account.usage();
        self.observed.original_account_prepaid_at_error_drop.store(
            u64::try_from(self.total_p).is_ok_and(|p| usage.reserved >= p)
                && usage.registrations > 0
                && !usage.fault
                && !usage.overcommitted,
            Ordering::Release,
        );
        if let Some(witness) = self
            .error
            .as_ref()
            .and_then(|e| e.constructor_recipe_error_witness())
        {
            trace::watch([witness.error_box_address, witness.string_address]);
            drop(self.error.take());
            let freed = trace::watched_freed();
            trace::clear_watch();
            self.observed.box_freed.store(freed[0], Ordering::Release);
            self.observed
                .string_freed
                .store(freed[1], Ordering::Release);
        } else {
            drop(self.error.take());
        }
        // No strong C owner remains in this error/wrapper. Only the current
        // actual Job escrow must still keep the original FixturePayment alive.
        self.observed
            .payment_live_after_error_drop
            .store(self.payment.upgrade().is_some(), Ordering::Release);
        self.observed.original_pool_prepaid_after_error_drop.store(
            self.pool
                .upgrade()
                .is_some_and(|p| p.reserved() >= self.total_p),
            Ordering::Release,
        );
        self.observed
            .final_owner_drops
            .fetch_add(1, Ordering::AcqRel);
    }
}
// panic_any boxes this ORIGINAL payload; pay its exact typed Box first. Field
// order drops the last real error alias before refunding the payload Box lease.
struct OriginalRecipeErrorPanic {
    _error: Arc<RetainedRecipeError>,
    _payload_lease: prisena_plugin_sdk::query_funding::PlanningLease,
}
struct ConstructorRecipeErrorAdapter {
    delegate: LocalAdapter,
    held: HeldFixtureOpen,
    outcome: RecipeErrorOutcome,
    completed: AtomicBool,
    quoted: AtomicUsize,
    observed: Arc<RecipeErrorObservation>,
}
impl DefaultFormatAdapter for ConstructorRecipeErrorAdapter {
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
        use prisena_plugin_delta::logical_component_fixture::FixtureError;
        use prisena_plugin_sdk::query_funding::FundingError;
        let account = job
            .local_execution
            .as_ref()
            .expect("actual original local Job account");
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        assert!(
            job.query_memory.is_none()
                && job.query_settings.is_none()
                && job.query_resources.is_none()
        );
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let quoted = trace::capture_inspect(
            || self.held.constructor_candidate_c(),
            |_, log, _| {
                assert_eq!(
                    log.count, 0,
                    "quote uses original borrowed values and warm pure Layouts"
                )
            },
        )
        .unwrap();
        assert_eq!(
            quoted.kernel_recipe_error_string,
            "ascending_commit_files contains non-commit file".len()
        );
        self.quoted
            .store(quoted.constructor_bytes, Ordering::Release);
        let one_less = self.outcome == RecipeErrorOutcome::OneLess;
        let source_headroom = self.held.constructor_source_planning().unwrap().total;
        let total_p = QueryPlanningOwner::control_bytes()
            .unwrap()
            .checked_add(source_headroom)
            .unwrap()
            .checked_add(quoted.constructor_bytes)
            .unwrap()
            .checked_sub(usize::from(one_less))
            .unwrap();
        let p = QueryPlanningOwner::admit(actual.task_context, total_p).unwrap();
        let result = trace::capture_inspect(
            || {
                self.held.reconciled_no_stats_with_constructor_candidate(
                    &actual,
                    p.clone(),
                    context,
                    &job,
                    source_headroom,
                )
            },
            |result, allocations, _| {
                if one_less {
                    assert_eq!(
                        allocations.count, 0,
                        "nested-root q-1 refuses before payment/control/URL or owning error allocations"
                    );
                } else {
                    let witness = result
                        .as_ref()
                        .err()
                        .expect("same original recipe error")
                        .constructor_recipe_error_witness()
                        .expect("same Paid first kernel Generic cause");
                    assert!(
                        allocations.requests[..allocations.count]
                            .iter()
                            .any(|r| r.address == witness.error_box_address
                                && r.size == witness.error_box_layout.size()
                                && r.align == witness.error_box_layout.align()),
                        "actual kernel Box request must match the prepaid typed Layout and original cause address"
                    );
                    assert!(
                        allocations.requests[..allocations.count]
                            .iter()
                            .any(|r| r.address == witness.string_address
                                && r.size == witness.string_bytes
                                && r.align == 1),
                        "actual first-error String request must match its fixed prepaid extent"
                    );
                }
            },
        );
        if one_less {
            assert!(matches!(
                result,
                Err(FixtureError::Funding(FundingError::Capacity))
            ));
            drop(p);
            self.completed.store(true, Ordering::Release);
            return Err(AdapterFailure::new(
                "constructorRecipeFirstErrorComplete",
                "mechanism-only",
            ));
        }
        let error = match result {
            Err(error) => error,
            Ok(_) => {
                panic!("genuine _delta_log ancestor must take the first kernel recipe refusal")
            }
        };
        let witness = error
            .constructor_recipe_error_witness()
            .expect("same Paid GenericError box holds the exact first kernel Generic cause");
        assert_eq!(
            witness.error_box_layout.size(),
            quoted.kernel_recipe_error_box
        );
        assert_eq!(witness.string_bytes, quoted.kernel_recipe_error_string);
        *self.observed.payment.lock().unwrap() = Some(witness.payment.clone());
        assert!(witness.payment.upgrade().is_some());
        // Same selected std ArcInner witness as the existing snapshot alias
        // tests. Pay this extra TEST wrapper before Arc::new, from original P.
        let (alias_layout, _) = std::alloc::Layout::new::<[AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<RetainedRecipeError>())
            .unwrap();
        let alias_lease = p.reserve(alias_layout.pad_to_align().size()).unwrap();
        let owner = Arc::new(RetainedRecipeError {
            error: Some(error),
            payment: witness.payment.clone(),
            pool: Arc::downgrade(actual.task_context.memory_pool()),
            account: account.clone(),
            total_p,
            observed: self.observed.clone(),
            _alias_lease: alias_lease,
        });
        let last_alias = owner.clone();
        drop(owner);
        let kept = self.observed.final_owner_drops.load(Ordering::Acquire) == 0
            && last_alias.error.as_ref().is_some_and(|e| {
                e.constructor_recipe_error_witness().is_some_and(|w| {
                    w.error_box_address == witness.error_box_address
                        && w.string_address == witness.string_address
                })
            })
            && witness.payment.upgrade().is_some();
        self.observed
            .first_alias_drop_kept_error
            .store(kept, Ordering::Release);
        assert!(
            kept,
            "first alias Drop cannot destroy/refund the actual first error"
        );
        if self.outcome == RecipeErrorOutcome::OriginalPanic {
            let payload_lease = p
                .reserve(std::alloc::Layout::new::<OriginalRecipeErrorPanic>().size())
                .unwrap();
            drop(p);
            self.completed.store(true, Ordering::Release);
            std::panic::panic_any(OriginalRecipeErrorPanic {
                _error: last_alias,
                _payload_lease: payload_lease,
            });
        }
        drop(last_alias);
        assert!(
            witness.payment.upgrade().is_some(),
            "actual Job escrow still owns the same C after error's last alias dies"
        );
        drop(p);
        assert!(
            witness.payment.upgrade().is_some(),
            "caller P handle Drop cannot release the current Job's escrow payment"
        );
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "constructorRecipeFirstErrorComplete",
            "mechanism-only",
        ))
    }
}
#[test]
fn direct_constructor_nested_root_first_error_keeps_original_payment_through_last_alias_and_job() {
    const CHILD: &str = "PRISENA_DIRECT_C_RECIPE_ERROR_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::direct_constructor_nested_root_first_error_keeps_original_payment_through_last_alias_and_job"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fresh nested-root child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "nested-root child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    prepare_fixed_constructor_bootstrap();
    assert!(
        prisena_plugin_delta::logical_component_fixture::constructor_candidate_diagnostics_off()
    );
    let source = Source::new();
    let old = table(&source, 1, false, false, false);
    let parent = source.root.join("_delta_log");
    std::fs::create_dir_all(&parent).unwrap();
    let root = parent.join("table");
    std::fs::rename(old, &root).unwrap();
    let root = root.canonicalize().unwrap();
    let (adapter, inbox) = create_strict_fixture_probe(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
    );
    let metadata_host = HostedPlugin::start_with_adapter("delta", move |_| adapter);
    let (metadata_session, _) =
        open_table(&metadata_host, &root, "nested-root-first-error", b"{}").unwrap();
    let held = inbox.take().unwrap();
    let data = root.join("part.parquet");
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    let q = held.constructor_candidate_c().unwrap().constructor_bytes;
    for outcome in [
        RecipeErrorOutcome::OneLess,
        RecipeErrorOutcome::OrdinaryFailure,
        RecipeErrorOutcome::OriginalPanic,
    ] {
        let observed = Arc::new(RecipeErrorObservation::default());
        let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
        let adapter = Arc::new(ConstructorRecipeErrorAdapter {
            delegate: LocalAdapter(probe.clone()),
            held: held.clone(),
            outcome,
            completed: AtomicBool::new(false),
            quoted: AtomicUsize::new(0),
            observed: observed.clone(),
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
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(
            state(&terminal),
            JobState::Failed,
            "{outcome:?}: {terminal:?}"
        );
        let expected = if outcome == RecipeErrorOutcome::OriginalPanic {
            "adapterPanic"
        } else {
            "constructorRecipeFirstErrorComplete"
        };
        assert_eq!(failure_code(&terminal).as_deref(), Some(expected));
        assert!(adapter.completed.load(Ordering::Acquire));
        assert_eq!(adapter.quoted.load(Ordering::Acquire), q);
        assert_zero(&probe);
        if outcome == RecipeErrorOutcome::OneLess {
            assert_eq!(observed.final_owner_drops.load(Ordering::Acquire), 0);
            assert!(observed.payment.lock().unwrap().is_none());
        } else {
            assert_eq!(observed.final_owner_drops.load(Ordering::Acquire), 1);
            assert!(observed.first_alias_drop_kept_error.load(Ordering::Acquire));
            assert!(observed.box_freed.load(Ordering::Acquire));
            assert!(observed.string_freed.load(Ordering::Acquire));
            assert!(
                observed
                    .payment_live_before_error_drop
                    .load(Ordering::Acquire)
            );
            assert!(
                observed
                    .payment_live_after_error_drop
                    .load(Ordering::Acquire)
            );
            assert!(
                observed
                    .original_pool_prepaid_before_error_drop
                    .load(Ordering::Acquire)
            );
            assert!(
                observed
                    .original_pool_prepaid_after_error_drop
                    .load(Ordering::Acquire)
            );
            assert!(
                observed
                    .original_account_prepaid_at_error_drop
                    .load(Ordering::Acquire)
            );
            assert!(
                observed
                    .payment
                    .lock()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .upgrade()
                    .is_none(),
                "terminal cleanup releases original C only after real first-error Drop"
            );
        }
        assert!(hosted.connection.is_live());
    }
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    assert!(
        metadata_host
            .workbench
            .release_session_reference(&metadata_session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
    drop(held);
    wait_source_closed(&data);
    assert!(metadata_host.connection.is_live());
}

#[path = "reconciled_constructor_maximum_tests.rs"]
mod maximum_tests;

#[path = "reconciled_constructor_required_tests.rs"]
mod required_prefix_tests;

fn observe_genuine_constructor_layout_families(families: &trace::FamilyTrace, q: usize) {
    use std::alloc::Layout;
    let witness =
        prisena_plugin_delta::logical_component_fixture::constructor_candidate_layout_witness()
            .unwrap();
    assert!(!witness.global_supported);
    assert!(witness.logical_vectors.iter().all(|l| l.align() == 16));
    for request in witness.constants_requests {
        assert_eq!(request.align(), 16);
        assert!(
            families.matching(request) > 0,
            "actual Scalar constants cap4/cap8 request missing: {request:?}"
        );
    }
    assert!(
        families.matching(witness.logical_vectors[0]) > 0,
        "actual Metadata Scalar8 request missing"
    );
    // Exact selected std ArcInner representation, matching the existing alias
    // tests: two AtomicUsize controls followed by the typed Arrow Field payload.
    let (field_arc, _) = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<datafusion::arrow::datatypes::Field>())
        .unwrap();
    let field_arc = field_arc.pad_to_align();
    let (two_fields, _) = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::array::<datafusion::arrow::datatypes::FieldRef>(2).unwrap())
        .unwrap();
    let two_fields = two_fields.pad_to_align();
    assert!(
        families.matching(field_arc) >= 2,
        "expected new Field Arc request family absent"
    );
    assert!(
        families.matching(two_fields) >= 2,
        "expected two-Field slice Arc request family absent"
    );
    // Only a matching family/cohort lower bound: provider/schema clones and SDK
    // work may request identical Layouts. This does not identify the two map
    // producers, their ownership, resident peak or complete C by subtraction.
    eprintln!(
        "actual entry Layout-family census: q={q} requests={} bytes={} unique={} ScalarConstants={:?} counts={:?} logicalScalarCounts={:?} FieldArc={field_arc:?}/{} twoFieldsArc={two_fields:?}/{} includesSDK=true includesSourceFreeColdAccess=true sourceAttribution=false",
        families.requests,
        families.requested_bytes,
        families.family_count,
        witness.constants_requests,
        witness.constants_requests.map(|l| families.matching(l)),
        witness.logical_vectors.map(|l| families.matching(l)),
        families.matching(field_arc),
        families.matching(two_fields)
    );
    eprintln!(
        "actual request families(size,align,count)={:?}",
        &families.families[..families.family_count]
    );
}

// Source call-tree coverage is the proof. These observations validate its
// requested families/cohort; equal Layouts can still have multiple C producers.
// No observed constructor total is compared to q or formed by subtracting SDK.
fn verify_constructor_source_domains(
    recorded: &trace::ConstructorTrace,
    witness: &prisena_plugin_delta::logical_component_fixture::ConstructorSourceLayoutWitness,
    expected_fixed_arrow_requests: usize,
) {
    let c = &recorded.constructor;
    assert!(c.requests > 0);
    assert!(
        recorded.sdk_original_p.requests > 0,
        "real SDK work has its own directly marked original-P region"
    );
    assert_eq!(
        recorded.fixed_arrow_handler.requests,
        expected_fixed_arrow_requests
    );
    assert_eq!(
        recorded
            .fixed_arrow_handler
            .matching(witness.fixed_arrow_handler),
        expected_fixed_arrow_requests
    );
    if witness.partition_columns == 1 {
        for layout in witness.partition_sets {
            assert!(
                c.matching(layout) > 0,
                "missing distinct TC partition set family {layout:?}"
            );
        }
    }
    for layout in witness.physical_path {
        assert!(
            c.matching(layout) > 0,
            "missing physical rewrite path/stack family {layout:?}"
        );
    }
    assert!(c.matching(witness.physical_cow_fields) > 0);
    assert!(c.matching(witness.default_path) > 0);
    assert!(c.matching(witness.canonical_fields[0]) > 0);
    assert!(c.matching(witness.canonical_fields[1]) >= 2);
    eprintln!(
        "direct constructor source domains: fields={} partitions={} Crequests={} Cfamilies={} SDKrequests={} fixedArrowRequests={} sourceAttribution=direct-regions totalComparedToQ=false",
        witness.fields,
        witness.partition_columns,
        c.requests,
        c.family_count,
        recorded.sdk_original_p.requests,
        recorded.fixed_arrow_handler.requests
    );
    eprintln!(
        "direct constructor C(size,align,count)={:?}",
        &c.families[..c.family_count]
    );
}

fn verify_partition_set_backend(
    planning: &QueryPlanningOwner,
    witness: &prisena_plugin_delta::logical_component_fixture::ConstructorSourceLayoutWitness,
) {
    use std::collections::HashSet;
    if witness.partition_columns == 0 {
        return;
    }
    const NAME: &str = "partition-source-layout";
    // Separate caller-paid backend fixture, released before original C. It is
    // neither an uncharged constructor call nor a subtraction from its trace.
    let bytes = witness
        .partition_sets
        .iter()
        .map(std::alloc::Layout::size)
        .sum::<usize>()
        + NAME.len();
    let setup = planning.reserve(bytes).unwrap();
    let name = NAME.to_owned();
    let membership = trace::capture_inspect(
        || [name.as_str()].into_iter().collect::<HashSet<&str>>(),
        |_, first, _| {
            assert_eq!(first.count, 1);
            assert_eq!(
                first.matching(witness.partition_sets[0]),
                1,
                "selected std/hashbrown borrowed-str set Layout"
            );
        },
    );
    let validation = trace::capture_inspect(
        || {
            let mut seen = HashSet::<&String>::new();
            seen.insert(&name);
            seen
        },
        |_, second, _| {
            assert_eq!(second.count, 1);
            assert_eq!(
                second.matching(witness.partition_sets[1]),
                1,
                "distinct selected borrowed-String validation set Layout"
            );
        },
    );
    drop(membership);
    drop(validation);
    drop(name);
    drop(setup);
}

// Reuse the same actual central-Job adapter and source-owned C tracer for new
// admitted recipe shapes. This helper changes no constructor/budget semantics.
pub(in crate::host_query_tests) fn assert_current_job_constructor_q_for_held(
    held: &HeldFixtureOpen,
) {
    let q = held.constructor_candidate_c().unwrap().constructor_bytes;
    for one_less in [true, false] {
        let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
        let adapter = Arc::new(ConstructorQuoteAdapter {
            delegate: LocalAdapter(probe.clone()),
            held: held.clone(),
            one_less,
            trace_seed_owners: true,
            trace_mode: ConstructorTraceMode::WholeEntry,
            expected_seed_path: None,
            completed: AtomicBool::new(false),
            quoted: AtomicUsize::new(0),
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
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("constructorCandidateComplete")
        );
        assert!(adapter.completed.load(Ordering::Acquire));
        assert_eq!(adapter.quoted.load(Ordering::Acquire), q);
        assert_zero(&probe);
        if let Some(payment) = adapter.payment.lock().unwrap().as_ref() {
            assert!(
                payment.upgrade().is_none(),
                "terminal cleanup releases original recipe q"
            );
        }
        assert!(hosted.connection.is_live());
    }
}
