//! Finite original fixture account and real owned local descriptors only.
//! No production qualification, Reader process, source, credential or KDC.
use super::*;
use crate::hdfs_reader_startup::{
    ReaderProcessIdentityUnknown, ReaderProcessReaped, ReaderStartupLocalRetired, SpawnFault,
    TEST_DUPLICATES,
};
use prisena_format_plugin_contract::hdfs_reader::Correlation;
use std::os::fd::AsRawFd;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

// Finite test invoice only, never a production quote or Qualification factory.
const FIXTURE_CLAIM: usize = 1024 * 1024;
struct Account {
    limit: usize,
    used: AtomicUsize,
    reserves: AtomicUsize,
    locals: AtomicUsize,
    local_retired: AtomicUsize,
    unknown: AtomicUsize,
    actual_pid_reports: AtomicUsize,
    retired: AtomicBool,
    canceled: AtomicBool,
    fds: Mutex<[i32; 6]>,
}
struct Fixture(Arc<Account>);
struct OriginalPermit(Arc<Account>);
impl Drop for OriginalPermit {
    fn drop(&mut self) {
        if self.0.retired.load(Ordering::SeqCst) {
            assert_eq!(self.0.used.swap(0, Ordering::SeqCst), FIXTURE_CLAIM);
        }
        // No retirement fact means no invented refund in this fixture either.
    }
}
impl Fixture {
    fn new(limit: usize) -> Self {
        TEST_DUPLICATES.with(|cell| cell.set([-1; 3]));
        Self(Arc::new(Account {
            limit,
            used: AtomicUsize::new(0),
            reserves: AtomicUsize::new(0),
            locals: AtomicUsize::new(0),
            local_retired: AtomicUsize::new(0),
            unknown: AtomicUsize::new(0),
            actual_pid_reports: AtomicUsize::new(0),
            retired: AtomicBool::new(false),
            canceled: AtomicBool::new(false),
            fds: Mutex::new([-1; 6]),
        }))
    }
    fn paid(&self) {
        assert_eq!(self.0.used.load(Ordering::SeqCst), FIXTURE_CLAIM);
        assert_eq!(self.0.reserves.load(Ordering::SeqCst), 1);
    }
    fn closed_fds(&self) {
        let pairs = *self.0.fds.lock().unwrap();
        let duplicates = TEST_DUPLICATES.with(|cell| cell.get());
        for fd in pairs.into_iter().chain(duplicates).filter(|fd| *fd >= 0) {
            assert_eq!(
                unsafe { libc::fcntl(fd, libc::F_GETFD) },
                -1,
                "owned fd {fd} survived"
            );
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::EBADF)
            );
        }
    }
}
impl ReaderStartupAuthority for Fixture {
    type Permit = OriginalPermit;
    fn reserve_startup(&self, value: &Correlation) -> Result<Self::Permit> {
        assert_eq!(value, &correlation());
        if self.0.limit < FIXTURE_CLAIM
            || self
                .0
                .used
                .compare_exchange(0, FIXTURE_CLAIM, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        {
            return Err(ReaderStartupError::Funding);
        }
        self.0.reserves.fetch_add(1, Ordering::SeqCst);
        Ok(OriginalPermit(self.0.clone()))
    }
    fn checkpoint(&self, value: &Correlation) -> Result<()> {
        if value != &correlation() || self.0.canceled.load(Ordering::SeqCst) {
            Err(ReaderStartupError::Authority)
        } else {
            Ok(())
        }
    }
    fn record_startup_local_retired(&self, proof: ReaderStartupLocalRetired) {
        assert_eq!(proof.correlation(), &correlation());
        self.closed_fds();
        assert_eq!(
            self.0.locals.load(Ordering::SeqCst),
            0,
            "path/frame owner still live"
        );
        self.paid();
        assert!(!self.0.retired.swap(true, Ordering::SeqCst));
        self.0.local_retired.fetch_add(1, Ordering::SeqCst);
    }
    fn record_unresolved_process(&self, pid: i32) {
        self.0.actual_pid_reports.fetch_add(1, Ordering::SeqCst);
        assert!(pid > 0, "unknown identity must NEVER be reported as pid0");
        panic!("this fixture creates no native Reader process");
    }
    fn record_unknown_process_identity(&self, uncertainty: ReaderProcessIdentityUnknown) {
        assert_eq!(uncertainty.correlation(), &correlation());
        self.paid();
        self.0.unknown.fetch_add(1, Ordering::SeqCst);
    }
    fn record_process_reaped(&self, _: ReaderProcessReaped) {
        panic!("this fixture has no observed pid to reap");
    }
}
struct OtherLocal(Arc<Account>);
impl OtherLocal {
    fn new(fixture: &Fixture) -> Self {
        fixture.0.locals.fetch_add(1, Ordering::SeqCst);
        Self(fixture.0.clone())
    }
}
impl Drop for OtherLocal {
    fn drop(&mut self) {
        self.0.locals.fetch_sub(1, Ordering::SeqCst);
    }
}

fn correlation() -> Correlation {
    Correlation {
        launch_nonce: [1; 32],
        reader_epoch: [2; 32],
        format_worker_epoch: [3; 32],
        format_worker_readiness: [4; 32],
        job: [5; 32],
        connection: [6; 32],
        binding: [7; 32],
        source: [8; 32],
        source_readiness: [9; 32],
        witness_fingerprint: [10; 32],
        credential_generation: [11; 32],
        funding_partition: [12; 32],
        connection_revision: 1,
    }
}
fn deadline() -> u64 {
    crate::hdfs_reader_startup::monotonic_ns().unwrap() + 5_000_000_000
}

/// Tests script observations, not a selected native capacity proof. Pair/dup
/// ownership is real, and configuration uses the fixed actual syscall helper.
struct Scripted {
    account: Arc<Account>,
    calls: usize,
    fail: Option<usize>,
    panic: Option<usize>,
    cancel: Option<usize>,
    wrong_capacity: Option<usize>,
    reads: usize,
    pairs: usize,
    defaults: usize,
    settings: usize,
}
impl Scripted {
    fn new(fixture: &Fixture) -> Self {
        Self {
            account: fixture.0.clone(),
            calls: 0,
            fail: None,
            panic: None,
            cancel: None,
            wrong_capacity: None,
            reads: 0,
            pairs: 0,
            defaults: 0,
            settings: 0,
        }
    }
    fn step(&mut self) -> Result<()> {
        let index = self.calls;
        self.calls += 1;
        assert_ne!(self.panic, Some(index), "injected local setup panic");
        if self.cancel == Some(index) {
            self.account.canceled.store(true, Ordering::SeqCst);
        }
        if self.fail == Some(index) {
            Err(ReaderStartupError::Transport)
        } else {
            Ok(())
        }
    }
}
impl Platform for Scripted {
    fn cohort(&mut self) -> Result<()> {
        self.step()
    }
    fn defaults(&mut self) -> Result<()> {
        self.defaults += 1;
        self.step()
    }
    fn pair(&mut self) -> Result<(UnixStream, UnixStream)> {
        self.step()?;
        let pair = UnixStream::pair().map_err(|_| ReaderStartupError::Transport)?;
        let mut fds = self.account.fds.lock().unwrap();
        fds[2 * self.pairs] = pair.0.as_raw_fd();
        fds[2 * self.pairs + 1] = pair.1.as_raw_fd();
        self.pairs += 1;
        Ok(pair)
    }
    fn capacity(&mut self, _: &UnixStream, _: libc::c_int) -> Result<libc::c_int> {
        self.step()?;
        let index = self.reads;
        self.reads += 1;
        let expected = if index < 12 {
            platform::INITIAL_CAPACITY
        } else {
            platform::CONFIGURED_CAPACITY
        };
        Ok(expected + i32::from(self.wrong_capacity == Some(index)))
    }
    fn configure(&mut self, stream: &UnixStream, option: libc::c_int) -> Result<()> {
        self.step()?;
        self.settings += 1;
        platform::configure_capacity(stream, option)
    }
    fn nonblocking(&mut self, stream: &UnixStream) -> Result<()> {
        self.step()?;
        stream
            .set_nonblocking(true)
            .map_err(|_| ReaderStartupError::Transport)
    }
}

fn isolated(name: &str, mode: &str) -> bool {
    const KEY: &str = "PRISENA_HDFS_PAID_LANES_TEST";
    if let Some(value) = std::env::var_os(KEY) {
        assert_eq!(value, mode);
        return true;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(format!("hdfs_reader_startup::lanes::tests::{name}"))
        .arg("--test-threads=1")
        .arg("--nocapture")
        .env(KEY, mode)
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "{mode} child failed");
            break;
        }
        if Instant::now() >= until {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("{mode} child timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn creation_case(
    fail: Option<usize>,
    bad: Option<usize>,
    panic: Option<usize>,
    cancel: Option<usize>,
) -> usize {
    let fixture = Fixture::new(FIXTURE_CLAIM);
    let mut original = UnspawnedReader {
        correlation: correlation(),
        permit: Some(fixture.reserve_startup(&correlation()).unwrap()),
        authority: &fixture,
    };
    let local = OtherLocal::new(&fixture);
    let mut platform = Scripted::new(&fixture);
    platform.fail = fail;
    platform.wrong_capacity = bad;
    platform.panic = panic;
    platform.cancel = cancel;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ConfiguredStartupLanes::create_with(&mut original, deadline(), LaneUse::Read, &mut platform)
            .map(drop)
    }));
    if panic.is_some() {
        assert!(result.is_err());
    } else if fail.is_some() || bad.is_some() || cancel.is_some() {
        assert!(result.unwrap().is_err());
    } else {
        assert!(result.unwrap().is_ok());
        assert_eq!(platform.defaults, 7);
        assert_eq!(platform.reads, 24);
        assert_eq!(platform.settings, 12);
    }
    fixture.closed_fds();
    fixture.paid();
    assert_eq!(fixture.0.local_retired.load(Ordering::SeqCst), 0);
    drop(local);
    drop(original);
    assert_eq!(fixture.0.used.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.0.local_retired.load(Ordering::SeqCst), 1);
    platform.calls
}

#[test]
fn setup_failure_matrix_closes_real_fds_before_original_local_retirement() {
    if !isolated(
        "setup_failure_matrix_closes_real_fds_before_original_local_retirement",
        "setup",
    ) {
        return;
    }
    let calls = creation_case(None, None, None, None);
    for failure in 0..calls {
        creation_case(Some(failure), None, None, None);
    }
    for read in 0..24 {
        creation_case(None, Some(read), None, None);
    }
    creation_case(None, None, Some(5), None);
    creation_case(None, None, None, Some(5));
}

#[test]
fn missing_or_insufficient_original_payment_and_expired_deadline_create_nothing() {
    if !isolated(
        "missing_or_insufficient_original_payment_and_expired_deadline_create_nothing",
        "admission",
    ) {
        return;
    }
    let poor = Fixture::new(FIXTURE_CLAIM - 1);
    assert!(matches!(
        poor.reserve_startup(&correlation()),
        Err(ReaderStartupError::Funding)
    ));
    assert_eq!(poor.0.used.load(Ordering::SeqCst), 0);
    let mut absent = UnspawnedReader {
        correlation: correlation(),
        permit: None,
        authority: &poor,
    };
    let mut platform = Scripted::new(&poor);
    assert!(matches!(
        ConfiguredStartupLanes::create_with(&mut absent, deadline(), LaneUse::Read, &mut platform),
        Err(ReaderStartupError::Authority)
    ));
    assert_eq!(platform.calls, 0);
    let fixture = Fixture::new(FIXTURE_CLAIM);
    let mut original = UnspawnedReader {
        correlation: correlation(),
        permit: Some(fixture.reserve_startup(&correlation()).unwrap()),
        authority: &fixture,
    };
    let mut platform = Scripted::new(&fixture);
    assert!(matches!(
        ConfiguredStartupLanes::create_with(&mut original, 0, LaneUse::Read, &mut platform),
        Err(ReaderStartupError::Deadline)
    ));
    assert_eq!(platform.calls, 0);
    fixture.paid();
    drop(original);
    assert_eq!(fixture.0.used.load(Ordering::SeqCst), 0);
}

#[test]
fn configured_owner_verifies_all_ends_and_preserves_each_callers_nonblocking_flags() {
    if !isolated(
        "configured_owner_verifies_all_ends_and_preserves_each_callers_nonblocking_flags",
        "flags",
    ) {
        return;
    }
    for usage in [LaneUse::StartupProbe, LaneUse::Read] {
        let fixture = Fixture::new(FIXTURE_CLAIM);
        let mut original = UnspawnedReader {
            correlation: correlation(),
            permit: Some(fixture.reserve_startup(&correlation()).unwrap()),
            authority: &fixture,
        };
        let mut platform = Scripted::new(&fixture);
        let lanes =
            ConfiguredStartupLanes::create_with(&mut original, deadline(), usage, &mut platform)
                .unwrap();
        assert_eq!(
            (
                platform.pairs,
                platform.defaults,
                platform.reads,
                platform.settings
            ),
            (3, 7, 24, 12)
        );
        let nonblocking = |fd| unsafe { libc::fcntl(fd, libc::F_GETFL) } & libc::O_NONBLOCK != 0;
        assert!(nonblocking(lanes.parent[0].as_raw_fd()));
        assert_eq!(
            nonblocking(lanes.parent[1].as_raw_fd()),
            matches!(usage, LaneUse::Read)
        );
        assert!(!nonblocking(lanes.parent[2].as_raw_fd()));
        assert!(lanes.child.iter().all(|s| !nonblocking(s.as_raw_fd())));
        fixture.paid();
        drop(lanes);
        fixture.closed_fds();
        fixture.paid();
        drop(original);
        assert_eq!(fixture.0.used.load(Ordering::SeqCst), 0);
    }
}

fn spawn_case(fault: SpawnFault, unknown: bool, panic: bool) {
    let fixture = Fixture::new(FIXTURE_CLAIM);
    let mut original = UnspawnedReader {
        correlation: correlation(),
        permit: Some(fixture.reserve_startup(&correlation()).unwrap()),
        authority: &fixture,
    };
    let local = OtherLocal::new(&fixture);
    let mut platform = Scripted::new(&fixture);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let lanes = ConfiguredStartupLanes::create_with(
            &mut original,
            deadline(),
            LaneUse::Read,
            &mut platform,
        )?;
        lanes
            .spawn_inner(c"/never-executed-by-this-fixture", fault)
            .map(drop)
    }));
    if panic {
        assert!(result.is_err());
    } else {
        assert!(result.unwrap().is_err());
    }
    fixture.closed_fds();
    fixture.paid();
    drop(local);
    drop(original);
    assert_eq!(fixture.0.actual_pid_reports.load(Ordering::SeqCst), 0);
    assert_eq!(
        fixture.0.unknown.load(Ordering::SeqCst),
        usize::from(unknown)
    );
    assert_eq!(
        fixture.0.local_retired.load(Ordering::SeqCst),
        usize::from(!unknown)
    );
    assert_eq!(
        fixture.0.used.load(Ordering::SeqCst),
        if unknown { FIXTURE_CLAIM } else { 0 }
    );
}

#[test]
fn each_dup_and_action_failure_closes_actual_descriptors_without_a_child() {
    if !isolated(
        "each_dup_and_action_failure_closes_actual_descriptors_without_a_child",
        "spawn-preparation",
    ) {
        return;
    }
    for index in 0..3 {
        spawn_case(SpawnFault::Dup(index), false, false);
    }
    spawn_case(SpawnFault::ActionsInit, false, false);
    for index in 0..10 {
        spawn_case(SpawnFault::Action(index), false, false);
    }
    for fault in [
        SpawnFault::AttributesInit,
        SpawnFault::AttributesFlags,
        SpawnFault::AttributesGroup,
        SpawnFault::KnownNoChild,
    ] {
        spawn_case(fault, false, false);
    }
}

#[test]
fn unknown_spawn_retains_original_debt_and_never_reports_an_invented_pid() {
    if !isolated(
        "unknown_spawn_retains_original_debt_and_never_reports_an_invented_pid",
        "unknown",
    ) {
        return;
    }
    spawn_case(SpawnFault::Unknown, true, false);
    spawn_case(SpawnFault::PanicUnknown, true, true);
}

#[test]
#[ignore = "requires a separately authorized native six-end readback under fixture payment; no Reader spawn"]
fn native_darwin27_all_six_end_readback_under_original_fixture_payment() {
    let fixture = Fixture::new(FIXTURE_CLAIM);
    let mut original = UnspawnedReader {
        correlation: correlation(),
        permit: Some(fixture.reserve_startup(&correlation()).unwrap()),
        authority: &fixture,
    };
    let local = OtherLocal::new(&fixture);
    let lanes = ConfiguredStartupLanes::create(&mut original, deadline(), LaneUse::Read).unwrap();
    for (slot, stream) in lanes.parent.iter().chain(lanes.child.iter()).enumerate() {
        fixture.0.fds.lock().unwrap()[slot] = stream.as_raw_fd();
    }
    fixture.paid();
    drop(lanes);
    fixture.closed_fds();
    fixture.paid();
    drop(local);
    drop(original);
    assert_eq!(fixture.0.used.load(Ordering::SeqCst), 0);
}
