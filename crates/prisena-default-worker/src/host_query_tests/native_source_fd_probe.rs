//! Actual Darwin descriptor inventory at unchanged NativeAccess checkpoints.
//! Instrumentation is fixed stack/test-owned storage and opens no descriptor.
//! It is separate from source payload/requested-Layout and RSS accounting.
use super::*;
use std::os::unix::ffi::OsStrExt;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Case {
    Complete,
    Invalidated,
    Panic,
}
#[derive(Clone, Copy, Debug, Default)]
struct Descriptor {
    fd: i32,
    device: u64,
    inode: u64,
}
#[derive(Clone, Copy, Debug, Default)]
struct Inventory {
    count: usize,
    descriptors: [Descriptor; 32],
}
fn inventory(root: &std::path::Path) -> Inventory {
    let mut descriptors = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 512];
    let capacity = std::mem::size_of_val(&descriptors);
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            descriptors.as_mut_ptr().cast(),
            capacity as i32,
        )
    };
    assert!(
        bytes > 0 && (bytes as usize) < capacity,
        "complete bounded process FD inventory"
    );
    let mut observed = Inventory::default();
    let root = root.as_os_str().as_bytes();
    for descriptor in descriptors
        .iter()
        .take(bytes as usize / std::mem::size_of::<libc::proc_fdinfo>())
    {
        if descriptor.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
            continue;
        }
        let mut path = [0_i8; libc::MAXPATHLEN as usize];
        if unsafe { libc::fcntl(descriptor.proc_fd, libc::F_GETPATH, path.as_mut_ptr()) } != 0 {
            continue;
        }
        let path = unsafe { std::ffi::CStr::from_ptr(path.as_ptr()) }.to_bytes();
        if !path.starts_with(root)
            || (path.len() != root.len() && path.get(root.len()) != Some(&b'/'))
        {
            continue;
        }
        let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstat(descriptor.proc_fd, metadata.as_mut_ptr()) } != 0 {
            continue;
        }
        let metadata = unsafe { metadata.assume_init() };
        assert!(
            observed.count < observed.descriptors.len(),
            "source-only FD inventory ceiling"
        );
        observed.descriptors[observed.count] = Descriptor {
            fd: descriptor.proc_fd,
            device: metadata.st_dev as u64,
            inode: metadata.st_ino,
        };
        observed.count += 1;
    }
    observed
}
// Fixed-stack inventory for ownership/reclamation assertions in the adjacent
// covered Session release cases. `path` may name the exact held member.
pub(super) fn descriptor_count(path: &std::path::Path) -> usize {
    inventory(path).count
}

struct Hook {
    armed: bool,
    blocked: bool,
    release: bool,
    calls: usize,
    baseline: Inventory,
    peak: Inventory,
}
pub(super) struct Observer {
    root: PathBuf,
    case: Case,
    state: Mutex<Hook>,
    changed: Condvar,
    // A separately owned legacy operation scope, created before any Query P.
    // It only competes for the ORIGINAL input slot; it pays no Query verifier.
    legacy: CaptureRuntime,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Proof {
    pub baseline: usize,
    pub blocked: usize,
    pub peak: usize,
    pub after: usize,
    pub checkpoint_calls: usize,
    pub independently_funded_busy: bool,
    pub legacy_busy: bool,
    pub slot_reused: bool,
}
struct NativeVerifyActivity {
    session: Arc<CoveredSession<NativeSession>>,
    reads: QueryTableReads,
    job: JobExecutionContext,
    lease: PlanningLease,
    activity: TableActivity,
}
impl NativeVerifyActivity {
    fn run(self) -> Result<(), TableReadError> {
        let activity = self.activity;
        let Self {
            session,
            reads,
            job,
            lease,
            ..
        } = self;
        let result = reads.verify_required(&session.input, &job);
        drop(job);
        drop(session);
        drop(reads);
        drop(lease);
        drop(activity);
        result
    }
}
impl Observer {
    pub fn new(source: &Source, case: Case) -> Arc<Self> {
        let value = Arc::new(Self {
            root: source.root.clone(),
            case,
            state: Mutex::new(Hook {
                armed: false,
                blocked: false,
                release: false,
                calls: 0,
                baseline: Inventory::default(),
                peak: Inventory::default(),
            }),
            changed: Condvar::new(),
            legacy: CaptureRuntime::new(
                "native-slot-legacy-competitor",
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
            .unwrap(),
        });
        drop(value.state.lock().unwrap());
        value
    }
    pub fn checkpoint(&self) {
        let mut state = self.state.lock().unwrap();
        if !state.armed {
            return;
        }
        let current = inventory(&self.root);
        state.calls += 1;
        if current.count > state.peak.count {
            state.peak = current;
        }
        if !state.blocked && current.count > state.baseline.count {
            state.blocked = true;
            self.changed.notify_all();
            while !state.release {
                state = self.changed.wait(state).unwrap();
            }
            let panic = self.case == Case::Panic;
            drop(state);
            assert!(!panic, "trusted NativeAccess checkpoint panic");
        }
    }
    pub fn prove(
        &self,
        session: &Arc<CoveredSession<NativeSession>>,
        context: &JobExecutionContext,
        scan: &SessionContext,
    ) -> (Proof, Result<(), TableReadError>) {
        let baseline = inventory(&self.root);
        // Exact source inventory: one delivered root and one held member. The
        // Host's transient sending descriptor has already gone after Open.
        assert_eq!(baseline.count, 2, "{baseline:?}");
        let a = QueryPlanningOwner::admit(&scan.task_ctx(), P).unwrap();
        let b = QueryPlanningOwner::admit(&scan.task_ctx(), P).unwrap();
        let limits = QueryReadLimits {
            metadata_bytes: 0,
            data_bytes: 0,
            total_bytes: 0,
        };
        let first =
            QueryTableReads::new(&session.input, a.clone(), &scan.task_ctx(), limits).unwrap();
        let second =
            QueryTableReads::new(&session.input, b.clone(), &scan.task_ctx(), limits).unwrap();
        let activity = first.register_activity().unwrap();
        let lease = a
            .reserve(std::mem::size_of::<NativeVerifyActivity>())
            .unwrap();
        let work = NativeVerifyActivity {
            session: session.clone(),
            reads: first.clone(),
            job: context.clone(),
            lease,
            activity,
        };
        {
            let mut state = self.state.lock().unwrap();
            state.armed = true;
            state.baseline = baseline;
            state.peak = baseline;
        }
        let runtime = tokio::runtime::Handle::current();
        let task = runtime.spawn_blocking(move || work.run());
        let (before, blocked) = {
            let mut state = self.state.lock().unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            while !state.blocked {
                let remaining = until
                    .checked_duration_since(Instant::now())
                    .expect("real NativeAccess did not reach live temporary FD checkpoint");
                state = self.changed.wait_timeout(state, remaining).unwrap().0;
            }
            (state.calls, inventory(&self.root))
        };
        assert!(blocked.count > baseline.count && blocked.count <= baseline.count + 4);
        let busy = second.verify_required(&session.input, context).unwrap_err();
        assert_eq!(
            busy.refusal(),
            Some(prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::VerificationBusy)
        );
        let legacy_error_payment = b.reserve(2 * 96).unwrap();
        let legacy = session
            .input
            .verify(&self.legacy, &mut || context.authorize_read_attempt())
            .unwrap_err();
        assert_eq!(legacy.code, "tableInputDescriptorLimit");
        drop(legacy);
        drop(legacy_error_payment);
        assert_eq!(
            self.state.lock().unwrap().calls,
            before,
            "busy attempts reach no second native listing"
        );
        assert_eq!(
            inventory(&self.root).count,
            blocked.count,
            "busy scopes open no descriptor"
        );
        if self.case == Case::Invalidated {
            std::fs::write(
                self.root.join("required/new-after-slot"),
                b"required mutation",
            )
            .unwrap();
        }
        {
            let mut state = self.state.lock().unwrap();
            state.release = true;
            self.changed.notify_all();
        }
        let completed = runtime.block_on(task);
        let result = match self.case {
            Case::Complete => {
                completed.unwrap().unwrap();
                Ok(())
            }
            Case::Invalidated => {
                let error = completed.unwrap().unwrap_err();
                assert_eq!(error.adapter_failure().unwrap().code, "sourceChanged");
                Err(error)
            }
            Case::Panic => {
                assert!(completed.unwrap_err().is_panic());
                let error = runtime
                    .block_on(first.close().unwrap().wait())
                    .err()
                    .unwrap();
                assert_eq!(
                    error.refusal(),
                    Some(
                        prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::Accounting
                    )
                );
                Err(error)
            }
        };
        let (peak, calls) = {
            let mut state = self.state.lock().unwrap();
            state.armed = false;
            (state.peak, state.calls)
        };
        let after = inventory(&self.root);
        assert_eq!(
            after.count, baseline.count,
            "native temporary descriptors actually closed"
        );
        assert!(peak.count <= baseline.count + 4, "{peak:?}");
        let reused = second.verify_required(&session.input, context);
        if self.case == Case::Invalidated {
            assert_eq!(
                reused.unwrap_err().adapter_failure().unwrap().code,
                "sourceChanged"
            );
        } else {
            reused.unwrap();
        }
        assert_eq!(inventory(&self.root).count, baseline.count);
        // Read all recorded FD identity fields; raw FD numbers alone are not a
        // source identity and are never used as application authority.
        assert!(
            baseline.descriptors[..baseline.count]
                .iter()
                .all(|d| d.fd >= 0 && d.inode > 0)
        );
        assert!(
            peak.descriptors[..peak.count]
                .iter()
                .all(|d| d.device == baseline.descriptors[0].device)
        );
        let proof = Proof {
            baseline: baseline.count,
            blocked: blocked.count,
            peak: peak.count,
            after: after.count,
            checkpoint_calls: calls,
            independently_funded_busy: true,
            legacy_busy: true,
            slot_reused: true,
        };
        eprintln!(
            "actual NativeAccess {:?}: {:?}; baseline={:?}; peak={:?}",
            self.case,
            proof,
            &baseline.descriptors[..baseline.count],
            &peak.descriptors[..peak.count]
        );
        drop((first, second, a, b));
        (proof, result)
    }
}

#[test]
fn real_native_input_slot_bounds_independent_queries_and_returns_after_error_or_panic() {
    for case in [Case::Complete, Case::Invalidated, Case::Panic] {
        let source = Source::new();
        let observer = Observer::new(&source, case);
        let (hosted, probe, _, fenced) = hosted_with_observer(Some(observer));
        let session = open(&hosted, &source);
        let job = hosted.submit_function_query("parquet.query", &session, "SELECT * FROM data");
        fenced.recv_timeout(Duration::from_secs(10)).unwrap();
        let receipt = probe.receipt.lock().unwrap();
        let proof = receipt.native_fds.unwrap();
        assert_eq!(proof.baseline, 2);
        assert_eq!(proof.after, 2);
        assert!(proof.blocked > 2 && proof.peak <= 6 && proof.checkpoint_calls > 0);
        assert!(proof.independently_funded_busy && proof.legacy_busy && proof.slot_reused);
        assert_eq!(receipt.finalized, case == Case::Complete);
        assert_eq!(receipt.snapshot.unwrap().metadata_delivered, 4);
        assert_eq!(receipt.snapshot.unwrap().data_delivered, 0);
        assert_eq!(receipt.bytes.as_ref().unwrap().as_ref(), b"held");
        drop(receipt);
        finish(&probe);
        assert_eq!(
            state(&hosted.wait_terminal(&job)),
            JobState::Failed,
            "test probe publishes no rows"
        );
    }
}
