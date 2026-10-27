//! Kernel observations of actual native source gates. Paimon Required members
//! use held fstat/read: Query opens no temporary FD. Open has bounded native
//! traversal/listing temporaries. Test-owned observation opens no descriptor and
//! captures no source, Task, Job or runtime. This is not allocator/RSS evidence.
use super::*;
use std::sync::atomic::{AtomicU8, AtomicUsize};
use std::sync::{Condvar, Mutex};

struct Observer {
    root: PathBuf,
    phase: AtomicUsize,
    calls: [AtomicUsize; 2],
    peaks: [AtomicUsize; 2],
    mode: AtomicU8,
    blocked: Mutex<(bool, bool)>,
    changed: Condvar,
}
impl Observer {
    fn new(source: &Source) -> Arc<Self> {
        Arc::new(Self {
            root: source.0.clone(),
            phase: AtomicUsize::new(0),
            calls: [AtomicUsize::new(0), AtomicUsize::new(0)],
            peaks: [AtomicUsize::new(0), AtomicUsize::new(0)],
            mode: AtomicU8::new(0),
            blocked: Mutex::new((false, false)),
            changed: Condvar::new(),
        })
    }
    fn checkpoint(&self) {
        let phase = self.phase.load(Ordering::SeqCst);
        let count = probe::source_fds(&self.root);
        self.calls[phase].fetch_add(1, Ordering::SeqCst);
        self.peaks[phase].fetch_max(count, Ordering::SeqCst);
        match self.mode.swap(0, Ordering::SeqCst) {
            0 => {}
            1 => {
                let mut blocked = self.blocked.lock().unwrap();
                blocked.0 = true;
                self.changed.notify_all();
                while !blocked.1 {
                    blocked = self.changed.wait(blocked).unwrap();
                }
            }
            2 => panic!("trusted Paimon native source-gate fault"),
            mode => panic!("unknown trusted source observer mode {mode}"),
        }
    }
    fn wait_blocked(&self) {
        let until = Instant::now() + Duration::from_secs(10);
        let mut blocked = self.blocked.lock().unwrap();
        while !blocked.0 {
            let remaining = until
                .checked_duration_since(Instant::now())
                .expect("actual Paimon source gate did not enter");
            blocked = self.changed.wait_timeout(blocked, remaining).unwrap().0;
        }
    }
    fn release(&self) {
        self.blocked.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}
struct Release(Arc<Observer>);
impl Drop for Release {
    fn drop(&mut self) {
        self.0.release();
    }
}
fn hosted_observed(observer: &Arc<Observer>) -> (HostedPlugin, Arc<QueryMemoryLedger>) {
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|plugin| plugin.manifest.id == "paimon")
        .unwrap();
    let target = Arc::clone(observer);
    let adapter = prisena_plugin_paimon::create_with_native_access_observer(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        Arc::new(move || target.checkpoint()),
    );
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter, Some(&compiled.manifest))
            .unwrap();
    let ledger = assembly.runtime_adapter().query_memory_ledger().unwrap();
    (
        HostedPlugin::serve("paimon", compiled.manifest.provider_id(), assembly, None),
        ledger,
    )
}
fn release_session(hosted: &HostedPlugin, source: &Source, session: &str) {
    let presentation = hosted.workbench.session_presentation(session).unwrap();
    for _ in 0..presentation.run_references {
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::Run)
            .unwrap();
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
    let until = Instant::now() + Duration::from_secs(10);
    while probe::source_fds(&source.0) != 0 {
        assert!(
            Instant::now() < until,
            "last covered Session still holds source FDs"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn paimon_actual_open_peak_and_every_query_source_checkpoint_keep_kernel_fd_bounds() {
    let source = Source::from_corpus("paimon-append-read-v1", "partitioned");
    assert_eq!(probe::source_fds(&source.0), 0);
    let observed = Observer::new(&source);
    let (hosted, ledger) = hosted_observed(&observed);
    let (session, _) = open(&hosted, &source, "fd-peak").unwrap();
    let held = probe::source_fds(&source.0);
    let open_peak = observed.peaks[0].load(Ordering::SeqCst);
    assert!(held > 0 && observed.calls[0].load(Ordering::SeqCst) > 0);
    assert!(
        open_peak > held && open_peak <= held + 4,
        "held={held} peak={open_peak}"
    );
    observed.phase.store(1, Ordering::SeqCst);
    let all = claimed(&hosted, &ledger, &session, "SELECT * FROM data", "collect");
    assert_eq!(
        canonical(result_rows(&all)),
        canonical(oracle("partitioned"))
    );
    let count = claimed(
        &hosted,
        &ledger,
        &session,
        "SELECT COUNT(*) FROM data",
        "off",
    );
    assert_eq!(result_rows(&count), vec![vec![json!(6)]]);
    let calls = observed.calls[1].load(Ordering::SeqCst);
    let peak = observed.peaks[1].load(Ordering::SeqCst);
    assert!(calls > 0, "real Required/read source gates were observed");
    assert_eq!(peak, held, "held fstat/range reads open no FD");
    assert_eq!(probe::source_fds(&source.0), held);
    eprintln!(
        "Paimon real kernel FDs: held={held} OpenPeak={open_peak} QueryPeak={peak} QueryCheckpoints={calls}"
    );
    drop((all, count));
    release_session(&hosted, &source, &session);
    zero(&ledger);
}

#[test]
fn paimon_actual_source_gate_cancel_and_panic_release_then_recover_without_fd_growth() {
    for mode in [1, 2] {
        let source = Source::new("append");
        let observed = Observer::new(&source);
        let _release = Release(Arc::clone(&observed));
        let (hosted, ledger) = hosted_observed(&observed);
        let (session, _) = open(&hosted, &source, "fd-failure").unwrap();
        let held = probe::source_fds(&source.0);
        observed.phase.store(1, Ordering::SeqCst);
        observed.mode.store(mode, Ordering::SeqCst);
        let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
        if mode == 1 {
            observed.wait_blocked();
            assert_eq!(probe::source_fds(&source.0), held);
            hosted.workbench.cancel_job(&job).unwrap();
            observed.release();
        }
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(
            state(&terminal),
            if mode == 1 {
                JobState::Canceled
            } else {
                JobState::Failed
            },
            "{terminal:?}"
        );
        no_results(&hosted, &job, &terminal);
        zero(&ledger);
        assert_eq!(probe::source_fds(&source.0), held);
        let recovered = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) FROM data",
            "off",
        );
        assert_eq!(result_rows(&recovered), vec![vec![json!(4)]]);
        assert_eq!(observed.peaks[1].load(Ordering::SeqCst), held);
        drop(recovered);
        release_session(&hosted, &source, &session);
        zero(&ledger);
    }
}
