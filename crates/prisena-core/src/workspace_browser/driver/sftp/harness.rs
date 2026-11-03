//! Protocol-library harness: the formal SFTP Driver (russh transport, owned
//! codec, registering test authority) against the disposable OpenSSH 10.3p1
//! container of `spikes/storage-browser-sftp`.
//!
//! `spikes/storage-browser-sftp/run.sh --driver` starts the container,
//! generates every secret into a mktemp directory and runs each scenario
//! below as its own test process (so `maximum resident set size` from
//! `/usr/bin/time -l` is that scenario's peak), with:
//!
//! - `SB_ADDR`, `SB_WEAK_ADDR`, `SB_RSA_ADDR`, `SB_REKEY_ADDR`:
//!   `127.0.0.1:<port>` endpoints (normal; `ssh-rsa` SHA-1 host key only;
//!   `rsa-sha2-*` host key only; the normal host keys re-keying every
//!   session after 1 MiB);
//! - `SB_USER`, `SB_SECRETS`, `SB_CONTAINER`, `SB_DOCKER`;
//! - `SB_DIR`/`SB_READAHEAD` (list), `SB_EVIL_USER` (evil),
//!   `SB_CANCEL_MODE` (cancel and capture-cancel), `SB_CHANGE`
//!   (capture-change), `SB_INFLIGHT`/`SB_NETEM_MS` (capture-throughput).
//!
//! The `capture-*` scenarios (WP12b, ADR-0242) run the SFTP captured-copy
//! transport (`capture.rs`) through the kernel's `capture` with the D8
//! proposals. WP12a0's sink keeps the copy in memory (the owner-only copy
//! store arrives with the rest of WP12a), so a capture's peak RSS includes
//! the whole copy and is no measure of the final design.
//!
//! Every scenario is `#[ignore]`: `cargo test` never needs a container. Each
//! prints one JSON object on a line starting `SFTP-DRIVER-HARNESS `, with its
//! semantic `checks`, and then asserts them: a scenario whose evidence is
//! wrong fails its process (and `run.sh` exits non-zero). These runs are
//! protocol-library evidence, not native application acceptance.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::{Instant, timeout, timeout_at};
use zeroize::Zeroizing;

use super::super::super::contract::*;
use super::super::super::wire::*;
use super::capture::{CaptureStats, SftpCaptureConfig, SftpCaptureSource, SftpCaptureTransport};
use super::credential::tests::binding;
use super::credential::{self, SftpEndpoint, SftpSecret};
use super::engine::{Engine, Op, Retired};
use super::operation::OperationStats;
use super::tests::{TestAuthority, copy_secret, directory, request};
use super::transport::{
    ConnectFailure, ConnectRequest, RusshTransport, SftpConnection, SftpTransport,
};
use super::trust::{HostKeyDecision, HostKeyPin, ObservedHostKey};
use super::wire;
use super::*;
use crate::captured_copy::tests_support::Harness as CaptureHarness;
use crate::captured_copy::{
    CaptureLimits, CaptureOutcome, CaptureProtocol, CaptureRequest, CaptureResources, CaptureTarget,
};
use crate::connection_registry::sftp_access::SftpAcquisitionError;

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is set by run.sh --driver"))
}

struct Harness {
    addr: String,
    weak_addr: String,
    rsa_addr: String,
    user: String,
    secrets: PathBuf,
    container: String,
    docker: String,
}

impl Harness {
    fn from_env() -> Self {
        Self {
            addr: var("SB_ADDR"),
            weak_addr: var("SB_WEAK_ADDR"),
            rsa_addr: var("SB_RSA_ADDR"),
            user: var("SB_USER"),
            secrets: PathBuf::from(var("SB_SECRETS")),
            container: var("SB_CONTAINER"),
            docker: var("SB_DOCKER"),
        }
    }

    /// Generated per run by run.sh; read into zeroizing owners, standing in
    /// for vault-supplied material.
    fn secret(&self, file: &str) -> Zeroizing<String> {
        let bytes = std::fs::read(self.secrets.join(file)).expect("harness secret");
        let text = String::from_utf8(bytes).expect("UTF-8 harness secret");
        Zeroizing::new(text.trim_end_matches('\n').to_owned())
    }

    fn private_key(&self, file: &str) -> Zeroizing<String> {
        let mut text = self.secret(file);
        text.push('\n');
        text
    }

    fn key(&self, file: &str, passphrase: Option<Zeroizing<String>>) -> SftpSecret {
        SftpSecret::PrivateKey {
            openssh: self.private_key(file),
            passphrase,
        }
    }

    fn password(&self) -> SftpSecret {
        SftpSecret::Password(self.secret("password"))
    }

    /// `ssh-keygen -lf` output for the main host keys, computed before the
    /// container started: the out-of-band truth a user compares against.
    fn fingerprints(&self) -> Vec<String> {
        self.secret("host_fingerprints")
            .lines()
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect()
    }

    fn exec(&self, arguments: &[&str]) -> std::process::Output {
        Command::new(&self.docker)
            .arg("exec")
            .arg(&self.container)
            .args(arguments)
            .output()
            .expect("docker exec")
    }

    /// sftp-server processes with their /data descriptors, read from the
    /// container's own process table. A failed probe (exit status, output)
    /// is reported as an error, never as an empty process table.
    fn probe(&self) -> Value {
        let output = self.exec(&["python3", "/opt/harness/probe.py"]);
        let parsed: Option<Value> = serde_json::from_slice(&output.stdout).ok();
        match parsed {
            Some(probe) if output.status.success() => probe,
            _ => json!({ "error": "probe failed", "status": output.status.code() }),
        }
    }

    fn readdir_count(&self, path: &str) -> Value {
        let output = self.exec(&["python3", "/opt/harness/probe.py", "--readdir", path]);
        if !output.status.success() {
            return Value::Null;
        }
        serde_json::from_slice(&output.stdout).unwrap_or(Value::Null)
    }

    fn sftp_server_pids(&self) -> Vec<u64> {
        self.probe()["sftpServers"]
            .as_array()
            .map(|servers| {
                servers
                    .iter()
                    .filter_map(|server| server["pid"].as_u64())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn signal(&self, pid: u64, signal: &str) {
        let output = self.exec(&["kill", &format!("-{signal}"), &pid.to_string()]);
        assert!(output.status.success(), "kill -{signal} {pid}");
    }

    fn rotate_host_keys(&self) -> Vec<String> {
        let output = self.exec(&["/bin/sh", "/opt/harness/rotate_host_keys.sh"]);
        assert!(output.status.success(), "rotate host keys");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| line.starts_with("SHA256:"))
            .map(str::to_owned)
            .collect()
    }
}

/// Server-side counts from one probe. Only a complete probe counts: an error,
/// a missing table or a server entry without its descriptor counts yields
/// `probeOk: false` and no numbers, so nothing can read it as zero.
fn server_counts(probe: &Value) -> Value {
    let servers = probe["sftpServers"].as_array();
    let sessions = probe["sshdSessionProcesses"].as_u64();
    let complete = probe.get("error").is_none()
        && sessions.is_some()
        && servers.is_some_and(|servers| {
            servers.iter().all(|server| {
                server["pid"].is_u64()
                    && server["dataFds"].is_u64()
                    && server["dataDirFds"].is_u64()
            })
        });
    let (Some(servers), Some(sessions), true) = (servers, sessions, complete) else {
        return json!({ "probeOk": false, "probe": probe });
    };
    let sum = |field: &str| {
        servers
            .iter()
            .filter_map(|server| server[field].as_u64())
            .sum::<u64>()
    };
    json!({
        "probeOk": true,
        "sftpServerProcesses": servers.len(),
        "dataFds": sum("dataFds"),
        "dataDirFds": sum("dataDirFds"),
        "sshdSessionProcesses": sessions,
    })
}

/// A complete probe showed no sftp-server process and no descriptor under
/// /data. A failed probe proves nothing.
fn server_idle(counts: &Value) -> bool {
    counts["probeOk"] == true
        && counts["sftpServerProcesses"] == 0
        && counts["dataFds"] == 0
        && counts["dataDirFds"] == 0
}

fn client_resources() -> Value {
    json!({
        "tokioAliveTasks": tokio::runtime::Handle::current().metrics().num_alive_tasks(),
        "openFds": std::fs::read_dir("/dev/fd").map_or(0, |entries| entries.count().saturating_sub(1)),
    })
}

fn endpoint(address: &str) -> SftpEndpoint {
    let (host, port) = address.rsplit_once(':').expect("host:port");
    SftpEndpoint {
        host: host.to_owned(),
        port: port.parse().expect("port"),
    }
}

/// Printable, lossless rendering of raw name bytes for reports.
fn escape(name: &[u8]) -> String {
    name.iter()
        .map(|byte| match *byte {
            b' '..=b'~' if *byte != b'\\' => (*byte as char).to_string(),
            other => format!("\\x{other:02x}"),
        })
        .collect()
}

/// A scenario's semantic checks: printed with its result, then asserted.
#[derive(Default)]
struct Checks(Vec<(String, bool)>);

impl Checks {
    fn check(&mut self, name: impl Into<String>, ok: bool) {
        self.0.push((name.into(), ok));
    }

    fn json(&self) -> Value {
        Value::Array(
            self.0
                .iter()
                .map(|(name, ok)| json!({ "check": name, "ok": ok }))
                .collect(),
        )
    }

    fn failed(&self) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(_, ok)| !ok)
            .map(|(name, _)| name.as_str())
            .collect()
    }
}

/// Print the result with its checks on a fresh line (the test runner may
/// still be on its `test … ...` line), then fail the scenario if any check
/// failed: the JSON is recorded either way.
fn emit(scenario: &str, result: Value, checks: &Checks) {
    // `run.sh --fail-check` proves the failure path end to end: every
    // scenario then carries one failing check, and the run must exit 1.
    let forced = std::env::var("SB_FAIL_CHECK").is_ok_and(|value| value == "1");
    let mut checks_json = checks.json();
    let mut failed = checks.failed();
    if forced {
        if let Value::Array(entries) = &mut checks_json {
            entries.push(json!({ "check": "forced failure (run.sh --fail-check)", "ok": false }));
        }
        failed.push("forced failure (run.sh --fail-check)");
    }
    let line = json!({
        "scenario": scenario,
        "evidence": "measured",
        "passed": failed.is_empty(),
        "checks": checks_json,
        "result": result,
    });
    println!("\nSFTP-DRIVER-HARNESS {line}");
    assert!(failed.is_empty(), "{scenario}: failed checks {failed:?}");
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// Vault stand-in: the run's generated material for one Binding.
struct HarnessSource {
    endpoint: SftpEndpoint,
    username: String,
    secret: SftpSecret,
    pin: Option<HostKeyPin>,
    reports: Mutex<Vec<(ObservedHostKey, HostKeyDecision)>>,
}

impl SftpBindingSource for HarnessSource {
    async fn acquire(&self, _binding: &BindingRevision) -> Result<SftpMaterial, BrowserFailure> {
        Ok(SftpMaterial {
            endpoint: self.endpoint.clone(),
            username: self.username.clone(),
            secret: copy_secret(&self.secret),
            host_key: self.pin.clone(),
        })
    }

    fn report_host_key(
        &self,
        _binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    ) {
        self.reports
            .lock()
            .unwrap()
            .push((observed.clone(), decision));
    }
}

/// The real transport, counting connection attempts.
struct Counting {
    inner: RusshTransport,
    connects: AtomicUsize,
}

impl SftpTransport for Counting {
    type Connection = <RusshTransport as SftpTransport>::Connection;

    async fn connect(
        &self,
        request: ConnectRequest<'_>,
    ) -> Result<Self::Connection, ConnectFailure> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        self.inner.connect(request).await
    }
}

type HarnessDriver = SftpDriver<HarnessSource, Counting>;

struct Setup {
    driver: Arc<HarnessDriver>,
    authority: Arc<TestAuthority>,
}

impl Setup {
    fn reports(&self) -> Vec<(ObservedHostKey, HostKeyDecision)> {
        self.driver.shared.source.reports.lock().unwrap().clone()
    }

    fn connects(&self) -> usize {
        self.driver.shared.transport.connects.load(Ordering::SeqCst)
    }
}

fn setup(
    address: &str,
    user: &str,
    secret: SftpSecret,
    pin: Option<HostKeyPin>,
    protocol: ProtocolLimits,
    tune: impl FnOnce(&mut TestAuthority),
) -> Setup {
    let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
    let mut config = SftpDriverConfig::prototype(binding(), CapabilityEpoch(1));
    config.protocol = protocol;
    let source = HarnessSource {
        endpoint: endpoint(address),
        username: user.to_owned(),
        secret,
        pin,
        reports: Mutex::default(),
    };
    let transport = Counting {
        inner: RusshTransport,
        connects: AtomicUsize::new(0),
    };
    let driver = SftpDriver::new(config, source, transport, Arc::clone(&clock)).unwrap();
    let mut authority = TestAuthority::new(clock);
    // Enough for every cleanup message of one operation; the tight cancel
    // modes narrow it.
    authority.ticket_allowance = CleanupAllowance {
        calls: 8,
        bytes: 4 * 1024 * 1024,
        tasks: 4,
        deadline: Tick(u64::MAX),
    };
    tune(&mut authority);
    Setup {
        driver: Arc::new(driver),
        authority: Arc::new(authority),
    }
}

fn slice(entries: u64, wall: Duration) -> SliceLimits {
    SliceLimits {
        connect: std::time::Duration::from_secs(5),
        handshake_input_bytes: 8 * 1024 * 1024,
        logical_requests: 200_000,
        physical_attempts: 200_000,
        batches: 200_000,
        entries,
        source_bytes: 768 * 1024 * 1024,
        retained_bytes: 64 * 1024 * 1024,
        wall,
    }
}

/// The preparation request with the harness's Slice cleanup allowance.
fn harness_request(
    id: u64,
    locator: &[u8],
    scope: NativeScope,
    limits: SliceLimits,
) -> PreparationRequest {
    let mut request = request(id, locator, scope, limits);
    request.cleanup = CleanupLimits {
        calls: 16,
        bytes: 16 * 1024 * 1024,
        tasks: 4,
        grace: Duration::from_secs(10),
    };
    request
}

fn demand() -> BatchDemand {
    BatchDemand {
        entries: 500,
        retained_bytes: 4 * 1024 * 1024,
        backpressure_budget: std::time::Duration::from_millis(u64::MAX / 4),
    }
}

fn failure_json(failure: &BrowserFailure) -> Value {
    json!({ "code": failure.code, "limitingAxis": failure.limiting_axis })
}

/// A bounded consumer standing in for the Browser projection: a 500-name
/// window and an order-independent FNV-1a sum of every raw name (the same
/// fingerprint as the prototype's `tally.rs`, so sets are comparable).
#[derive(Default)]
struct Tally {
    entries: u64,
    name_bytes: u64,
    set_hash: u64,
    sized: u64,
    window: VecDeque<Vec<u8>>,
}

impl Tally {
    fn add(&mut self, entry: &NativeEntry) {
        let name = entry.key.name.bytes();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in name {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        self.entries += 1;
        self.name_bytes += name.len() as u64;
        self.set_hash = self.set_hash.wrapping_add(hash);
        self.sized += u64::from(entry.size.is_some());
        if self.window.len() == 500 {
            self.window.pop_front();
        }
        self.window.push_back(name.to_vec());
    }

    fn json(&self) -> Value {
        json!({
            "entries": self.entries,
            "nameBytes": self.name_bytes,
            "setHash": format!("{:016x}", self.set_hash),
            "entriesWithSize": self.sized,
            "residentWindow": self.window.len(),
        })
    }
}

fn stats_json(stats: &OperationStats) -> Value {
    json!({
        "hostKey": stats.host_key.map(|decision| format!("{decision:?}")),
        "connected": stats.connected,
        "readdirRequests": stats.readdir_requests,
        "readAheadRequests": stats.read_ahead_requests,
        "probeRequests": stats.probe_requests,
        "maxInflight": stats.max_inflight,
        "maxWindow": stats.max_window,
        "maxOutOfOrder": stats.max_out_of_order,
        "maxHeldBytes": stats.max_held_bytes,
        "eofBeforeEarlierReply": stats.eof_before_earlier_reply,
        "namesAfterEof": stats.names_after_eof,
        "dotEntries": stats.dot_entries,
        "unrepresentable": stats.unrepresentable,
        "decodedEntries": stats.decoded_entries,
        "deliveredEntries": stats.delivered_entries,
        "batches": stats.batches,
        "refusedCompletions": stats.refused_completions,
        "stoppedWithInflight": stats.stopped_with_inflight,
        "lateReplies": stats.late_replies,
        "abandonedRequests": stats.abandoned_requests,
        "closeSent": stats.close_sent,
        "closeStatus": stats.close_status,
        "cleanupRefused": stats.cleanup_refused.iter().map(|action| format!("{action:?}")).collect::<Vec<_>>(),
        "cleanupShort": stats.cleanup_short.iter().map(|action| format!("{action:?}")).collect::<Vec<_>>(),
        "retired": stats.retired.map(|retired| json!({
            "abandonedRequests": retired.abandoned_requests,
            "abandonedHandles": retired.abandoned_handles,
            "messages": retired.messages,
            "eofSent": retired.eof_sent,
            "serverCloseSeen": retired.server_close_seen,
            "forcedCloseSent": retired.forced_close_sent,
            "lateBytes": retired.late_bytes,
        })),
        "disconnectSent": stats.disconnect_sent,
        "transportExited": stats.transport_exited,
        "networkBytesIn": stats.source_bytes,
        "engine": stats.engine.map(|engine| json!({
            "requests": engine.requests,
            "replies": engine.replies,
            "bytesIn": engine.bytes_in,
            "bytesOut": engine.bytes_out,
            "stderrBytes": engine.stderr_bytes,
            "maxRxBuffer": engine.max_rx_buffer,
            "maxOutstanding": engine.max_outstanding,
        })),
    })
}

fn cost_json(cost: &WorkCost) -> Value {
    json!({
        "authentications": cost.authentications,
        "logicalRequests": cost.logical_requests,
        "physicalAttempts": cost.physical_attempts,
        "readAhead": cost.read_ahead,
        "sourceBytes": cost.source_bytes,
        "lateBytes": cost.late_bytes,
        "decodedBytes": cost.decoded_bytes,
        "entries": cost.entries,
        "cleanupCalls": cost.cleanup_calls,
        "cleanupBytes": cost.cleanup_bytes,
    })
}

fn live_json(live: &LiveResources) -> Value {
    json!({
        "bytes": live.bytes,
        "sockets": live.sockets,
        "tasks": live.tasks,
        "permits": live.permits,
    })
}

/// What one operation added to an authority's running cost totals (several
/// operations of a scenario may share one authority).
fn cost_delta(after: WorkCost, before: WorkCost) -> WorkCost {
    WorkCost {
        authentications: after.authentications - before.authentications,
        logical_requests: after.logical_requests - before.logical_requests,
        physical_attempts: after.physical_attempts - before.physical_attempts,
        retries: after.retries - before.retries,
        read_ahead: after.read_ahead - before.read_ahead,
        source_bytes: after.source_bytes - before.source_bytes,
        late_bytes: after.late_bytes - before.late_bytes,
        decoded_bytes: after.decoded_bytes - before.decoded_bytes,
        entries: after.entries - before.entries,
        cleanup_calls: after.cleanup_calls - before.cleanup_calls,
        cleanup_bytes: after.cleanup_bytes - before.cleanup_bytes,
    }
}

fn settlement_json(facts: &SettlementFacts, remaining: bool) -> Value {
    json!({
        "resources": format!("{:?}", facts.resources),
        "projection": format!("{:?}", facts.projection),
        "live": live_json(&facts.live),
        "remainingOwner": remaining,
        "cost": cost_json(&facts.cost),
    })
}

fn end_json(end: &EnumerationEndEvidence) -> Value {
    json!({
        "signal": format!("{:?}", end.signal),
        "legalProtocolEnd": end.legal_protocol_end,
        "allDispatchedResultsProcessed": end.all_dispatched_results_processed,
        "basis": format!("{:?}", end.basis),
        "completedBasis": end.completed_basis().map(|basis| format!("{basis:?}")),
        "omissions": {
            "unrepresentable": end.omissions.unrepresentable,
            "clientSkipped": end.omissions.client_skipped,
            "serverSkipped": end.omissions.server_skipped,
        },
    })
}

#[derive(Default)]
struct ListOptions {
    stop_after: Option<u64>,
    /// Request a stop this long after `prepare` began, whatever is running.
    stop_at: Option<Duration>,
    collect: bool,
    /// WP13-M explicit production-Slice experiment only; other scenarios keep their original allowance.
    cleanup: Option<CleanupLimits>,
    /// WP14 protocol-only observation sink; no driver access.
    layout: Option<crate::workspace_browser::projection::Projection>,
    /// Runs after the first delivered batch (e.g. a mid-pass probe).
    after_first_batch: Option<Box<dyn FnOnce() -> Value + Send>>,
}

/// prepare → begin → next… → finish for one directory, as the core would
/// drive it (stop through the handle, never by dropping `next`). Unexited
/// work left by settlement is watched until it exits (at most 15 s).
async fn list(
    setup: &Setup,
    id: u64,
    locator: &[u8],
    limits: SliceLimits,
    mut options: ListOptions,
) -> Value {
    let started = Instant::now();
    let requests_before = setup.authority.request_cost();
    let cleanups_before = setup.authority.cleanup_cost();
    let stop = setup.driver.new_stop_handle(OperationId(id));
    let timer = options.stop_at.map(|after| {
        let stop = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            stop.request_stop(StopReason::Cancelled);
        })
    });
    let mut request = harness_request(id, locator, NativeScope::Directory, limits);
    if let Some(cleanup) = options.cleanup {
        request.cleanup = cleanup;
    }
    let prepared = match setup.driver.prepare(request, stop.clone()).await {
        Ok(prepared) => prepared,
        Err(failure) => {
            return json!({
                "terminal": "prepareFailed",
                "failure": failure_json(&failure.failure),
                "retainedOwner": failure.retained.is_some(),
            });
        }
    };
    let operation = setup.driver.begin(
        prepared.into_operation().expect("frozen deadlines"),
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
        stop.clone(),
        Arc::clone(&setup.authority) as Arc<dyn OperationAuthority>,
    );
    let mut operation = match operation {
        Ok(operation) => operation,
        Err(failure) => {
            return json!({ "terminal": "beginRefused", "failure": failure_json(&failure.failure) });
        }
    };
    let stats = operation.stats();
    let mut tally = Tally::default();
    let mut names = Vec::new();
    let mut first_batch_ms = None;
    let mut stop_requested_ms = None;
    let mut mid_pass = Value::Null;
    let terminal = loop {
        match operation.next(demand()).await {
            DriverStep::Batch(batch) => {
                first_batch_ms.get_or_insert_with(|| ms(started));
                for entry in &batch.entries {
                    tally.add(entry);
                    if let Some(projection) = &mut options.layout {
                        projection
                            .apply(
                                entry.clone(),
                                batch.evidence.clone(),
                                None,
                                batch.evidence.interval.end,
                            )
                            .expect("layout projection");
                    }
                    if options.collect {
                        names.push(json!({
                            "name": escape(entry.key.name.bytes()),
                            "kind": entry.kind,
                            "size": entry.size,
                        }));
                    }
                }
                drop(batch);
                if let Some(probe) = options.after_first_batch.take() {
                    mid_pass = probe();
                }
                if options
                    .stop_after
                    .is_some_and(|limit| tally.entries >= limit)
                    && stop_requested_ms.is_none()
                {
                    stop.request_stop(StopReason::Cancelled);
                    stop_requested_ms = Some(ms(started));
                }
            }
            step => break step,
        }
    };
    if let Some(timer) = timer {
        timer.abort();
    }
    let terminal_ms = ms(started);
    let (label, failure, end, reason) = match terminal {
        DriverStep::End(end) => ("end", None, Some(end), FinishReason::End),
        DriverStep::Failed(failure) => (
            "failed",
            Some(failure.clone()),
            None,
            FinishReason::Failed(failure),
        ),
        DriverStep::Stopped => (
            "stopped",
            None,
            None,
            FinishReason::Stopped(StopReason::Cancelled),
        ),
        _ => ("unexpected", None, None, FinishReason::End),
    };
    let settle_started = Instant::now();
    let settlement = operation.finish(reason).await.settlement;
    let settle_ms = ms(settle_started);
    let stats = stats.lock().unwrap().clone();
    // A Quarantined remainder must reach zero through actual exits only.
    let remainder = match &settlement.remaining {
        None => Value::Null,
        Some(owner) => {
            let watched = Instant::now();
            let at_settle = owner.live_resources();
            while owner.live_resources() != LiveResources::default()
                && watched.elapsed() < Duration::from_secs(15)
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            json!({
                "liveAtSettle": live_json(&at_settle),
                "releasedAfterMs": ms(watched),
                "liveAfter": live_json(&owner.live_resources()),
            })
        }
    };
    json!({
        "terminal": label,
        "failure": failure.as_ref().map(failure_json),
        "end": end.as_ref().map(end_json),
        "tally": tally.json(),
        "names": if options.collect { Value::Array(names) } else { Value::Null },
        "layoutHint": options.layout.as_ref().and_then(|projection| projection.layout.hint()),
        "firstBatchMs": first_batch_ms,
        "stopRequestedMs": stop_requested_ms,
        "terminalMs": terminal_ms,
        "settleMs": settle_ms,
        "midPass": mid_pass,
        "stats": stats_json(&stats),
        "settlement": settlement_json(&settlement.facts, settlement.remaining.is_some()),
        "remainder": remainder,
        "authorityOutstandingDispatches": setup.authority.outstanding_dispatches(),
        "authorityInvalidTickets": setup.authority.invalid(),
        "authorityRequestCost": cost_json(&cost_delta(setup.authority.request_cost(), requests_before)),
        "authorityCleanupCost": cost_json(&cost_delta(setup.authority.cleanup_cost(), cleanups_before)),
    })
}

/// Checks every settled outcome must pass: each ticket completed once and
/// validly; nothing left paid once its remainder (if any) was released;
/// fixed costs charged for exactly the requests sent (P0-4): one
/// Authenticate dispatch plus every SFTP request except the cleanup CLOSE,
/// and read-ahead for every read-ahead READDIR sent.
fn settled_checks(checks: &mut Checks, label: &str, outcome: &Value) {
    checks.check(
        format!("{label}: every dispatch ticket completed once"),
        outcome["authorityOutstandingDispatches"] == 0 && outcome["authorityInvalidTickets"] == 0,
    );
    let live_zero = |live: &Value| {
        live["bytes"] == 0 && live["sockets"] == 0 && live["tasks"] == 0 && live["permits"] == 0
    };
    let released = match outcome["settlement"]["resources"].as_str() {
        Some("Released") => live_zero(&outcome["settlement"]["live"]),
        Some("Quarantined") => live_zero(&outcome["remainder"]["liveAfter"]),
        _ => false,
    };
    checks.check(
        format!("{label}: every owner released by actual exit"),
        released,
    );
    let stats = &outcome["stats"];
    if let Some(engine) = stats["engine"].as_object() {
        let requests = engine["requests"].as_u64().unwrap_or(0);
        let close = u64::from(stats["closeSent"] == true);
        let cost = &outcome["settlement"]["cost"];
        checks.check(
            format!("{label}: logical requests = sent requests + authentication"),
            cost["logicalRequests"].as_u64() == Some(requests - close + 1)
                && cost["physicalAttempts"] == cost["logicalRequests"],
        );
        checks.check(
            format!("{label}: read-ahead charged = read-ahead sent"),
            cost["readAhead"] == stats["readAheadRequests"],
        );
        checks.check(
            format!("{label}: the authority debited the same requests"),
            outcome["authorityRequestCost"]["logicalRequests"] == cost["logicalRequests"]
                && outcome["authorityRequestCost"]["readAhead"] == cost["readAhead"],
        );
    }
}

/// One NameBinding probe batch in `locator`.
async fn probes(
    setup: &Setup,
    id: u64,
    locator: &[u8],
    names: &[&[u8]],
) -> (Vec<NameBindingProbeResult>, Value) {
    let batch = NameBindingProbeBatch::new(
        names
            .iter()
            .map(|name| NameBindingProbe {
                directory: directory(locator),
                key: RawKey {
                    name: RawName::new(name.to_vec(), 1024).unwrap(),
                    comparator: BrowserComparator::NoGlobalOrder,
                    facet: BrowserFacet::Name,
                },
                kind: ProbeKind::PathResolvable,
                expected_observation: ObservationGeneration(1),
            })
            .collect(),
        ProbeLimits {
            per_operation: CountAndBytes {
                count: 64,
                bytes: 1024 * 1024,
            },
        },
    )
    .unwrap();
    let stop = setup.driver.new_stop_handle(OperationId(id));
    let prepared = setup
        .driver
        .prepare(
            harness_request(
                id,
                locator,
                batch.scope(),
                slice(64, Duration::from_secs(30)),
            ),
            stop.clone(),
        )
        .await
        .expect("prepare");
    let mut operation = setup
        .driver
        .begin(
            prepared.into_operation().expect("frozen deadlines"),
            NamespaceWork::Probes(batch),
            stop,
            Arc::clone(&setup.authority) as Arc<dyn OperationAuthority>,
        )
        .expect("begin");
    let mut results = Vec::new();
    let terminal = loop {
        match operation.next(demand()).await {
            DriverStep::Probe { result, .. } => results.push(result),
            DriverStep::ProbesFinished { completed } => {
                break json!({ "probesFinished": completed });
            }
            DriverStep::Failed(failure) => break json!({ "failed": failure_json(&failure) }),
            _ => break json!("unexpected"),
        }
    };
    let settlement = operation.finish(FinishReason::End).await.settlement;
    let summary = json!({
        "terminal": terminal,
        "settlement": settlement_json(&settlement.facts, settlement.remaining.is_some()),
    });
    (results, summary)
}

fn finding_json(result: &NameBindingProbeResult) -> Value {
    // Every other condition of `proves_name_absence` is made to hold here
    // (matching generations, epochs and a strictly earlier current
    // observation); the probe kind and finding alone decide.
    let mut favourable = result.clone();
    favourable.evidence.entry_generation = Some(ObservationGeneration(1));
    let current = ObservationEvidence {
        interval: ObservationInterval {
            start: Tick(0),
            end: Tick(0),
        },
        native_sequence: NativeObservationSequence(0),
        entry_generation: Some(ObservationGeneration(1)),
        directory_epoch: result.evidence.directory_epoch,
        capability_epoch: result.evidence.capability_epoch,
    };
    let finding = match &result.finding {
        ProbeFinding::PresentAt { entry, .. } => {
            json!({ "presentAt": { "kind": entry.kind, "size": entry.size } })
        }
        ProbeFinding::AbsentInAuthorizedViewAt => json!("absentInAuthorizedViewAt"),
        ProbeFinding::Indeterminate { failure } => {
            json!({ "indeterminate": failure.as_ref().map(failure_json) })
        }
    };
    json!({
        "name": escape(result.probe.key.name.bytes()),
        "kind": format!("{:?}", result.probe.kind),
        "finding": finding,
        "provesNameAbsence": favourable.proves_name_absence(&current),
    })
}

/// First contact without a pin, then the confirmation a user gives after
/// comparing the reported fingerprint with the out-of-band one.
async fn confirmed_pin(h: &Harness, address: &str, user: &str) -> (HostKeyPin, Value) {
    let first = setup(
        address,
        user,
        h.password(),
        None,
        ProtocolLimits::PROTOTYPE,
        |_| {},
    );
    let outcome = list(
        &first,
        1,
        b"/",
        slice(10, Duration::from_secs(30)),
        ListOptions::default(),
    )
    .await;
    let reports = first.reports();
    let (observed, decision) = reports.first().cloned().expect("a reported host key");
    let out_of_band = h.fingerprints();
    let matches = out_of_band.contains(&observed.fingerprint);
    assert!(
        matches,
        "the observed fingerprint is one ssh-keygen printed"
    );
    let report = json!({
        "outcome": outcome,
        "decision": format!("{decision:?}"),
        "observedAlgorithm": observed.algorithm,
        "observedFingerprintMatchesOutOfBand": matches,
        "connections": first.connects(),
    });
    (HostKeyPin::confirm(&observed), report)
}

fn failed_with(outcome: &Value, code: &str, axis: Option<&str>) -> bool {
    outcome["terminal"] == "failed"
        && outcome["failure"]["code"] == code
        && match axis {
            Some(axis) => outcome["failure"]["limitingAxis"] == axis,
            None => true,
        }
}

// ---- scenarios -------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_baseline() {
    // The same test binary and runtime doing no SFTP work: the process peak
    // the other scenarios' maximum resident set size is compared against.
    emit(
        "baseline",
        json!({ "client": client_resources() }),
        &Checks::default(),
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_auth() {
    let h = Harness::from_env();
    // run.sh points HOME at a decoy ~/.ssh and SSH_AUTH_SOCK at this
    // counting listener: the Driver must use neither.
    let agent_hits = Arc::new(AtomicU64::new(0));
    let agent_path = std::env::var("SSH_AUTH_SOCK").ok();
    if let Some(path) = &agent_path {
        let _ = std::fs::remove_file(path);
        let listener = tokio::net::UnixListener::bind(path).expect("decoy agent socket");
        let hits = Arc::clone(&agent_hits);
        tokio::spawn(async move {
            while listener.accept().await.is_ok() {
                hits.fetch_add(1, Ordering::SeqCst);
            }
        });
    }
    let mut checks = Checks::default();
    let (pin, first_contact) = confirmed_pin(&h, &h.addr, &h.user).await;
    checks.check(
        "first contact stops as TrustChanged with the out-of-band fingerprint",
        first_contact["decision"] == "FirstContact"
            && first_contact["observedFingerprintMatchesOutOfBand"] == true
            && failed_with(&first_contact["outcome"], "trustChanged", None)
            && first_contact["outcome"]["settlement"]["cost"]["authentications"] == 0,
    );
    let passphrase = || Some(h.secret("passphrase"));
    let cases: Vec<(&str, SftpSecret, &str)> = vec![
        (
            "ed25519 key, passphrase",
            h.key("id_ed25519", passphrase()),
            "end",
        ),
        (
            "ecdsa p256 key, passphrase",
            h.key("id_ecdsa", passphrase()),
            "end",
        ),
        ("password", h.password(), "end"),
        (
            "ed25519 key, wrong passphrase",
            h.key(
                "id_ed25519",
                Some(Zeroizing::new("not-the-passphrase".into())),
            ),
            "unauthorized",
        ),
        (
            "ed25519 key, passphrase withheld",
            h.key("id_ed25519", None),
            "unauthorized",
        ),
        (
            "wrong password",
            SftpSecret::Password(Zeroizing::new("wrong".into())),
            "unauthorized",
        ),
        (
            "rsa-3072 key (ssh-keygen), passphrase",
            h.key("id_rsa", passphrase()),
            "prepareRefused",
        ),
    ];
    let mut credentials = Vec::new();
    for (index, (label, secret, expected)) in cases.into_iter().enumerate() {
        let run = setup(
            &h.addr,
            &h.user,
            secret,
            Some(pin.clone()),
            ProtocolLimits::PROTOTYPE,
            |_| {},
        );
        let outcome = list(
            &run,
            10 + index as u64,
            b"/data/small",
            slice(1000, Duration::from_secs(30)),
            ListOptions::default(),
        )
        .await;
        let ok = match expected {
            "end" => outcome["terminal"] == "end" && outcome["tally"]["entries"] == 8,
            "unauthorized" => failed_with(&outcome, "unauthorized", None),
            _ => {
                outcome["terminal"] == "prepareFailed"
                    && outcome["failure"]["code"] == "unsupportedPath"
                    && run.connects() == 0
            }
        };
        checks.check(format!("{label}: {expected}"), ok);
        if outcome["terminal"] != "prepareFailed" {
            settled_checks(&mut checks, label, &outcome);
        }
        credentials.push(json!({
            "credential": label,
            "terminal": outcome["terminal"],
            "failure": outcome["failure"],
            "entries": outcome["tally"]["entries"],
            "connections": run.connects(),
            "authentications": outcome["settlement"]["cost"]["authentications"],
        }));
    }
    // A key decryption cut off by stop (128 bcrypt rounds: ~0.9 s of one
    // core) keeps the task, its secret copies and the connection permit paid
    // until it actually ends, never zeroed with the connection (P0-2).
    let slow = setup(
        &h.addr,
        &h.user,
        h.key("id_ed25519_slow", passphrase()),
        Some(pin.clone()),
        ProtocolLimits::PROTOTYPE,
        |_| {},
    );
    let decode = list(
        &slow,
        20,
        b"/data/small",
        slice(1000, Duration::from_secs(30)),
        ListOptions {
            stop_at: Some(Duration::from_millis(300)),
            ..ListOptions::default()
        },
    )
    .await;
    let at_settle = &decode["remainder"]["liveAtSettle"];
    checks.check(
        "a stopped key decryption stays paid until it ends",
        decode["terminal"] == "stopped"
            && decode["settlement"]["resources"] == "Quarantined"
            && at_settle["tasks"].as_u64() >= Some(1)
            && at_settle["bytes"].as_u64() > Some(0)
            && at_settle["permits"] == 1,
    );
    settled_checks(&mut checks, "stopped key decryption", &decode);
    let mut endpoints = serde_json::Map::new();
    for (label, address) in [
        ("sshRsaSha1Only", &h.weak_addr),
        ("rsaSha2Only", &h.rsa_addr),
    ] {
        let run = setup(
            address,
            &h.user,
            h.password(),
            None,
            ProtocolLimits::PROTOTYPE,
            |_| {},
        );
        let outcome = list(
            &run,
            30,
            b"/data/small",
            slice(10, Duration::from_secs(30)),
            ListOptions::default(),
        )
        .await;
        let observed = !run.reports().is_empty();
        checks.check(
            format!("{label}: refused at negotiation, no host key observed"),
            failed_with(&outcome, "unsupportedPath", None) && !observed,
        );
        endpoints.insert(
            label.into(),
            json!({
                "terminal": outcome["terminal"],
                "failure": outcome["failure"],
                "hostKeyObserved": observed,
            }),
        );
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let home_is_decoy = std::env::var("HOME").is_ok_and(|home| home.ends_with("/decoy-home"));
    let agent_connections = agent_hits.load(Ordering::SeqCst);
    checks.check(
        "decoy ~/.ssh and agent socket unused",
        home_is_decoy && agent_path.is_some() && agent_connections == 0,
    );
    emit(
        "auth",
        json!({
            "firstContact": first_contact,
            "credentials": credentials,
            "stoppedKeyDecryption": {
                "terminal": decode["terminal"],
                "stopRequestedMs": 300,
                "settleMs": decode["settleMs"],
                "settlement": decode["settlement"],
                "remainder": decode["remainder"],
            },
            "endpoints": endpoints,
            "ambientDecoys": {
                "homeIsDecoyTree": home_is_decoy,
                "agentSocketConfigured": agent_path.is_some(),
                "agentConnections": agent_connections,
            },
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_behaviors() {
    let h = Harness::from_env();
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    let run = setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin),
        ProtocolLimits::PROTOTYPE,
        |_| {},
    );
    let mut checks = Checks::default();
    let deep = h.secret("deep_path").to_string();
    let mut listings = serde_json::Map::new();
    for (index, (label, path)) in [
        ("noexec", "/data/noexec".to_owned()),
        ("deep", deep.clone()),
        ("nonutf8", "/data/nonutf8".to_owned()),
        ("small", "/data/small".to_owned()),
    ]
    .into_iter()
    .enumerate()
    {
        let outcome = list(
            &run,
            100 + index as u64,
            path.as_bytes(),
            slice(10_000, Duration::from_secs(30)),
            ListOptions {
                collect: true,
                ..ListOptions::default()
            },
        )
        .await;
        let truth = h.readdir_count(&path);
        let readdir = truth["readdirEntries"].as_u64().unwrap_or(0);
        let entries = outcome["tally"]["entries"].as_u64().unwrap_or(0);
        let reported = outcome["terminal"] == "end"
            && outcome["end"]["basis"] == "ServerReported"
            && outcome["end"]["completedBasis"] == "ServerReported";
        let expected = match label {
            // B21: every lstat fails, OpenSSH skips the names, EOF still ends.
            "noexec" => readdir > 0 && entries == 0,
            // B21: one name skipped (sftp-server's PATH_MAX buffer).
            "deep" => entries > 0 && entries < readdir,
            _ => entries == readdir,
        };
        checks.check(
            format!("{label}: ServerReported, never Qualified ({entries} of {readdir})"),
            reported && expected,
        );
        settled_checks(&mut checks, label, &outcome);
        listings.insert(
            label.into(),
            json!({
                "groundTruthReaddirOnly": truth,
                "outcome": outcome,
            }),
        );
    }
    // Raw non-UTF-8 names round-trip as LSTAT probes by their exact bytes.
    let raw: [&[u8]; 4] = [b"\xff", b"\xfe", b"caf\xe9.parquet", b"ok.parquet"];
    let (results, summary) = probes(&run, 200, b"/data/nonutf8", &raw).await;
    let raw_findings: Vec<Value> = results.iter().map(finding_json).collect();
    checks.check(
        "raw non-UTF-8 names probe as PresentAt",
        raw_findings.len() == 4
            && raw_findings
                .iter()
                .all(|finding| finding["finding"]["presentAt"].is_object()),
    );
    let raw_names = json!({ "summary": summary, "findings": raw_findings });
    // B22: NO_SUCH_FILE from a missing leaf, a file parent and a symlink-loop
    // parent; PERMISSION_DENIED from an unsearchable parent.
    let mut lookups = Vec::new();
    for (index, (label, locator, name, expected)) in [
        ("existing", "/data/lookup", &b"regular.txt"[..], "presentAt"),
        ("ENOENT leaf", "/data/lookup", b"missing", "unknownCause"),
        (
            "ENOTDIR parent is a file",
            "/data/lookup/regular.txt",
            b"child",
            "unknownCause",
        ),
        (
            "ELOOP parent is a symlink loop",
            "/data/lookup/loop",
            b"child",
            "unknownCause",
        ),
        (
            "EACCES parent not searchable",
            "/data/noexec",
            b"f00",
            "permissionDenied",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (results, summary) =
            probes(&run, 300 + index as u64, locator.as_bytes(), &[name]).await;
        let findings: Vec<Value> = results.iter().map(finding_json).collect();
        let finding = findings.first().map(|finding| &finding["finding"]);
        let ok = match expected {
            "presentAt" => finding.is_some_and(|finding| finding["presentAt"].is_object()),
            code => finding.is_some_and(|finding| finding["indeterminate"]["code"] == code),
        };
        checks.check(
            format!("B22 {label}: {expected}, never absence"),
            ok && findings
                .iter()
                .all(|finding| finding["provesNameAbsence"] == false),
        );
        lookups.push(json!({
            "case": label,
            "summary": summary,
            "findings": findings,
        }));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let server_after = server_counts(&h.probe());
    checks.check("server idle afterwards", server_idle(&server_after));
    emit(
        "behaviors",
        json!({
            "listings": listings,
            "rawNameProbes": raw_names,
            "lookups": lookups,
            "serverAfter": server_after,
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_list() {
    let h = Harness::from_env();
    let directory_path = var("SB_DIR");
    let readahead: u32 = var("SB_READAHEAD").parse().expect("read-ahead");
    let mode = std::env::var("SB_LIST_MODE").unwrap_or_else(|_| "complete".into());
    assert!(matches!(mode.as_str(), "complete" | "production-slice"));
    let policy = crate::workspace_browser::policy::Policy::resolve(
        &crate::workspace_browser::contract::BrowserPolicy::proposed_v1(PolicyEpoch(1)),
    )
    .unwrap();
    let production = mode == "production-slice";
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    let protocol = ProtocolLimits {
        readahead,
        ..ProtocolLimits::PROTOTYPE
    };
    let protocol = if production {
        let narrowed = protocol.within(&policy.protocol).unwrap();
        assert_eq!(
            narrowed.readahead, readahead,
            "production mode cannot widen read-ahead"
        );
        narrowed
    } else {
        protocol
    };
    let run = setup(&h.addr, &h.user, h.password(), Some(pin), protocol, |_| {});
    let before = client_resources();
    // WP-P: run.sh may raise the wall for injected RTT (default 240 s).
    let wall = std::env::var("SB_LIST_WALL_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(240);
    let outcome = list(
        &run,
        2,
        directory_path.as_bytes(),
        if production {
            policy.slice
        } else {
            slice(2_000_000, Duration::from_secs(wall))
        },
        ListOptions {
            cleanup: production.then_some(policy.cleanup),
            ..ListOptions::default()
        },
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let expected: u64 = match directory_path.as_str() {
        "/data/d100k" => 100_000,
        "/data/d1m" => 1_000_000,
        _ => 0,
    };
    let server_after = server_counts(&h.probe());
    let client_after = client_resources();
    let mut checks = Checks::default();
    if production {
        checks.check(
            "production Slice ends or reports its actual typed budget/deadline limit",
            (outcome["terminal"] == "end"
                && outcome["tally"]["entries"] == expected
                && outcome["end"]["completedBasis"] == "ServerReported")
                || (outcome["terminal"] == "failed"
                    && matches!(
                        outcome["failure"]["code"].as_str(),
                        Some("limit" | "operationExpired")
                    )),
        );
        checks.check(
            "production Slice entry and batch ceilings retained",
            outcome["tally"]["entries"]
                .as_u64()
                .is_some_and(|n| n <= policy.slice.entries)
                && outcome["stats"]["batches"]
                    .as_u64()
                    .is_some_and(|n| n <= policy.slice.batches),
        );
    } else {
        checks.check(
            format!("one pass ends with all {expected} entries, ServerReported"),
            outcome["terminal"] == "end"
                && outcome["tally"]["entries"] == expected
                && outcome["end"]["completedBasis"] == "ServerReported"
                && outcome["end"]["allDispatchedResultsProcessed"] == true,
        );
    }
    checks.check(
        "the read-ahead window never exceeds its bound",
        outcome["stats"]["maxWindow"].as_u64() <= Some(u64::from(readahead)),
    );
    settled_checks(&mut checks, "list", &outcome);
    checks.check("server idle afterwards", server_idle(&server_after));
    checks.check(
        "client tasks back to zero",
        client_after["tokioAliveTasks"] == 0,
    );
    emit(
        "list",
        json!({
            "dir": directory_path,
            "mode": mode,
            "evidence_scope": if production { "production Slice/protocol/cleanup bounds; TestAuthority, no application scheduler/class rate or resident projection" }
                else { "widened complete Driver traversal; no production Slice or application scheduler" },
            "production_slice": production.then(|| json!({ "wall_ms": policy.slice.wall.as_millis(),
                "entries": policy.slice.entries, "batches": policy.slice.batches,
                "logical_requests": policy.slice.logical_requests, "physical_attempts": policy.slice.physical_attempts,
                "source_bytes": policy.slice.source_bytes, "retained_bytes": policy.slice.retained_bytes,
                "cleanup_calls": policy.cleanup.calls, "cleanup_bytes": policy.cleanup.bytes,
                "cleanup_grace_ms": policy.cleanup.grace.as_millis() })),
            "readahead": readahead,
            "outcome": outcome,
            "clientBefore": before,
            "clientAfter": client_after,
            "serverAfter": server_after,
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_evil() {
    let h = Harness::from_env();
    let user = var("SB_EVIL_USER");
    let (pin, _) = confirmed_pin(&h, &h.addr, &user).await;
    // Read-ahead 2: the evilorder fixture answers once two READDIRs wait.
    let protocol = ProtocolLimits {
        readahead: 2,
        ..ProtocolLimits::PROTOTYPE
    };
    let run = setup(&h.addr, &user, h.password(), Some(pin), protocol, |_| {});
    let started = Instant::now();
    let outcome = list(
        &run,
        2,
        b"/x",
        slice(10_000, Duration::from_secs(60)),
        ListOptions {
            collect: user != "evilskew",
            ..ListOptions::default()
        },
    )
    .await;
    let elapsed = ms(started);
    let mut checks = Checks::default();
    let stats = &outcome["stats"];
    let (label, ok) = match user.as_str() {
        "evilbig" | "evilcount" => (
            "a hostile declaration fails before allocation (ProtocolInput)",
            failed_with(&outcome, "protocol", Some("protocolInput")),
        ),
        "evilhandle" => (
            "raw handle bytes round-trip: 2 entries",
            outcome["terminal"] == "end" && outcome["tally"]["entries"] == 2,
        ),
        "evilorder" => (
            "B06: an overtaking EOF does not end the pass early",
            outcome["terminal"] == "end"
                && outcome["tally"]["entries"] == 3
                && stats["eofBeforeEarlierReply"].as_u64() >= Some(1)
                && outcome["end"]["allDispatchedResultsProcessed"] == true,
        ),
        "evilskew" => (
            "P0-1: overtaking replies never widen the window (200 entries)",
            outcome["terminal"] == "end"
                && outcome["tally"]["entries"] == 200
                && stats["maxWindow"].as_u64() <= Some(2)
                && stats["maxOutOfOrder"].as_u64() <= Some(1),
        ),
        _ => ("known hostile fixture", false),
    };
    checks.check(label, ok);
    settled_checks(&mut checks, &user, &outcome);
    emit(
        "evil",
        json!({
            "fixtureUser": user,
            "outcome": outcome,
            "elapsedMs": elapsed,
            "clientAfter": client_resources(),
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_cancel() {
    let h = Harness::from_env();
    let mode = var("SB_CANCEL_MODE");
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    let protocol = ProtocolLimits {
        readahead: 8,
        ..ProtocolLimits::PROTOTYPE
    };
    let run = setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin),
        protocol,
        |authority| match mode.as_str() {
            "exhausted" => authority.cleanup_allowance = Some(0),
            // 64 bytes per cleanup ticket. Late READDIR replies are charged
            // to their own dispatches (ADR-0238 ruling 11), so only the
            // cleanup exchange is bounded: no SSH-framed CLOSE fits, and
            // the channel retires locally.
            "tight-bytes" => authority.ticket_allowance.bytes = 64,
            // Every cleanup ticket ends 200 ms after admission, well before
            // the configured 5 s settle and 2 s retire waits.
            "tight-deadline" => authority.ticket_wait = Some(Duration::from_millis(200)),
            _ => {}
        },
    );
    let baseline = server_counts(&h.probe());
    let stalled = Arc::new(Mutex::new(None::<u64>));
    let options = if matches!(mode.as_str(), "stalled" | "tight-deadline") {
        // After the first batch, stop the session's sftp-server with
        // read-ahead in flight: its replies never come.
        let h2 = Harness::from_env();
        let stalled = Arc::clone(&stalled);
        ListOptions {
            stop_after: Some(1),
            after_first_batch: Some(Box::new(move || {
                let pid = h2.sftp_server_pids().first().copied();
                if let Some(pid) = pid {
                    h2.signal(pid, "STOP");
                }
                *stalled.lock().unwrap() = pid;
                json!({ "stoppedSftpServerPid": pid })
            })),
            ..ListOptions::default()
        }
    } else {
        ListOptions {
            stop_after: Some(5_000),
            ..ListOptions::default()
        }
    };
    let outcome = list(
        &run,
        2,
        b"/data/d1m",
        slice(2_000_000, Duration::from_secs(60)),
        options,
    )
    .await;
    let after_finish = server_counts(&h.probe());
    let mut after_continue = Value::Null;
    let stopped_pid = *stalled.lock().unwrap();
    if let Some(pid) = stopped_pid {
        h.signal(pid, "CONT");
        tokio::time::sleep(Duration::from_millis(800)).await;
        after_continue = server_counts(&h.probe());
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let after_disconnect = server_counts(&h.probe());
    let mut checks = Checks::default();
    let stats = &outcome["stats"];
    let in_flight = stats["stoppedWithInflight"].as_u64().unwrap_or(0);
    checks.check(
        "stopped with read-ahead in flight",
        outcome["terminal"] == "stopped" && in_flight > 0,
    );
    let settle_ms = outcome["settleMs"].as_f64().unwrap_or(f64::MAX);
    match mode.as_str() {
        "slow" => {
            checks.check(
                "every late reply collected, then CLOSE OK and EOF-first retirement",
                stats["lateReplies"] == in_flight
                    && stats["closeStatus"] == 0
                    && stats["retired"]["serverCloseSeen"] == true,
            );
            checks.check("server idle after finish", server_idle(&after_finish));
        }
        "exhausted" => {
            checks.check(
                "no cleanup ticket: no CLOSE, EOF or DISCONNECT, unanswered requests abandoned",
                stats["closeSent"] == false
                    && stats["retired"].is_null()
                    && stats["disconnectSent"] == false
                    && stats["abandonedRequests"] == in_flight
                    && outcome["settlement"]["cost"]["cleanupCalls"] == 0,
            );
        }
        "stalled" => {
            checks.check(
                "silent server: CLOSE abandoned after the settle wait, channel force-closed",
                stats["closeSent"] == true
                    && stats["closeStatus"].is_null()
                    && stats["retired"]["forcedCloseSent"] == true
                    && settle_ms < 9_000.0,
            );
        }
        "tight-bytes" => {
            checks.check(
                "late replies are charged to their dispatches, never to cleanup",
                outcome["authorityCleanupCost"]["lateBytes"] == 0,
            );
            checks.check(
                "a CLOSE that does not fit the ticket's bytes is not sent: local retirement",
                stats["closeSent"] == false,
            );
            checks.check(
                "nothing is sent past the bound: no EOF, forced CLOSE or DISCONNECT, no cleanup call",
                (stats["retired"].is_null()
                    || (stats["retired"]["eofSent"] == false
                        && stats["retired"]["forcedCloseSent"] == false
                        && stats["retired"]["messages"] == 0))
                    && stats["disconnectSent"] == false
                    && outcome["settlement"]["cost"]["cleanupCalls"] == 0,
            );
            checks.check(
                "cleanup traffic stayed within the tickets' bytes",
                outcome["authorityCleanupCost"]["cleanupBytes"].as_u64() <= Some(3 * 64),
            );
        }
        "tight-deadline" => {
            checks.check(
                "every cleanup wait ends at its ticket deadline (200 ms), not the 5 s/2 s waits",
                stats["closeSent"] == true && settle_ms < 2_000.0,
            );
        }
        _ => checks.check("known cancel mode", false),
    }
    settled_checks(&mut checks, &mode, &outcome);
    checks.check(
        "server idle once the connection is gone",
        server_idle(&after_disconnect),
    );
    emit(
        "cancel",
        json!({
            "mode": mode,
            "readahead": 8,
            "outcome": outcome,
            "serverBaseline": baseline,
            "serverAfterFinish": after_finish,
            "serverAfterContinue": after_continue,
            "serverAfterDisconnect": after_disconnect,
            "clientAfter": client_resources(),
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_cleanup() {
    let h = Harness::from_env();
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let client_before = client_resources();
    let server_before = server_counts(&h.probe());
    let run = setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin),
        ProtocolLimits::PROTOTYPE,
        |_| {},
    );
    let h2 = Harness::from_env();
    let outcome = list(
        &run,
        2,
        b"/data/d100k",
        slice(2_000_000, Duration::from_secs(60)),
        ListOptions {
            // Mid-pass: one session, its sftp-server holding the directory.
            after_first_batch: Some(Box::new(move || {
                json!({ "server": server_counts(&h2.probe()), "client": client_resources() })
            })),
            ..ListOptions::default()
        },
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let client_after = client_resources();
    let server_after = server_counts(&h.probe());
    let mut checks = Checks::default();
    checks.check(
        "mid-pass: one sftp-server holds the directory",
        outcome["midPass"]["server"]["sftpServerProcesses"] == 1
            && outcome["midPass"]["server"]["dataDirFds"] == 1,
    );
    checks.check(
        "client descriptors and tasks back to their baseline",
        client_after["openFds"] == client_before["openFds"] && client_after["tokioAliveTasks"] == 0,
    );
    checks.check(
        "server handles, processes and channels back to zero",
        server_idle(&server_after),
    );
    checks.check("the pass ended", outcome["terminal"] == "end");
    settled_checks(&mut checks, "cleanup", &outcome);
    emit(
        "cleanup",
        json!({
            "clientBefore": client_before,
            "serverBefore": server_before,
            "outcome": outcome,
            "clientAfterFinish": client_after,
            "serverAfterFinish": server_after,
        }),
        &checks,
    );
}

/// OPENDIR, READDIR to EOF and CLOSE on one raw engine; returns the entry
/// count (dots excluded) or the first failure.
async fn raw_list(
    engine: &mut Engine<super::transport::RusshPipe>,
    path: &[u8],
    deadline: Instant,
) -> Result<u64, String> {
    let limits = *engine.limits();
    engine
        .send(Op::OpenDir, None, Some(path), deadline)
        .await
        .map_err(|error| format!("{error:?}"))?;
    let reply = timeout_at(deadline, engine.next_reply())
        .await
        .map_err(|_| "deadline".to_owned())?
        .map_err(|error| format!("{error:?}"))?;
    let handle = engine
        .adopt_handle(&reply.payload)
        .map_err(|error| format!("{error:?}"))?;
    let mut entries = 0;
    loop {
        engine
            .send(Op::ReadDir, Some(handle), None, deadline)
            .await
            .map_err(|error| format!("{error:?}"))?;
        let reply = timeout_at(deadline, engine.next_reply())
            .await
            .map_err(|_| "deadline".to_owned())?
            .map_err(|error| format!("{error:?}"))?;
        if reply.kind == wire::FXP_STATUS {
            break;
        }
        wire::visit_names(&reply.payload, &limits, |entry| {
            if entry.filename != b"." && entry.filename != b".." {
                entries += 1;
            }
        })
        .map_err(|error| format!("{error:?}"))?;
    }
    engine
        .close(handle, deadline)
        .await
        .map_err(|error| format!("{error:?}"))?;
    timeout_at(deadline, engine.next_reply())
        .await
        .map_err(|_| "deadline".to_owned())?
        .map_err(|error| format!("{error:?}"))?;
    Ok(entries)
}

async fn raw_lstat(
    engine: &mut Engine<super::transport::RusshPipe>,
    path: &[u8],
    wait: Duration,
) -> String {
    let deadline = Instant::now() + wait;
    if let Err(error) = engine.send(Op::Lstat, None, Some(path), deadline).await {
        return format!("{error:?}");
    }
    match timeout(wait, engine.next_reply()).await {
        Ok(Ok(reply)) if reply.kind == wire::FXP_ATTRS => "attrs".into(),
        Ok(Ok(reply)) => format!("kind {}", reply.kind),
        Ok(Err(error)) => format!("{error:?}"),
        Err(_) => "no reply before the deadline".into(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_channels() {
    // Browse and any other SFTP use (WP12 reads) keep separate channels:
    // their request ids, handles and retirement are independent. Two
    // channels of one formal connection; one channel's server is stopped.
    let h = Harness::from_env();
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    let material = SftpMaterial {
        endpoint: endpoint(&h.addr),
        username: h.user.clone(),
        secret: h.password(),
        host_key: Some(pin),
    };
    let grant = credential::admit(material, &binding()).expect("grant");
    let stop = SftpStop::new();
    let deadline = Instant::now() + Duration::from_secs(60);
    let transport = RusshTransport;
    let limits = TransportLimits::PROTOTYPE;
    let Ok(mut connection) = transport
        .connect(ConnectRequest {
            connect_deadline: Instant::now() + TransportLimits::PROTOTYPE.connect,
            grant: &grant,
            limits: &limits,
            deadline,
            stop: &stop,
            input_limit: 64 * 1024,
        })
        .await
    else {
        panic!("connect with the confirmed pin");
    };
    // Raw engines (not an operation) drive this connection: they grant
    // themselves the whole listing's input.
    connection.set_input_limit(u64::MAX);
    let before = h.sftp_server_pids();
    let mut other = Engine::start(
        connection.open_sftp(deadline).await.unwrap(),
        ProtocolLimits::PROTOTYPE,
        deadline,
    )
    .await
    .expect("other channel");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let other_pid = h
        .sftp_server_pids()
        .into_iter()
        .find(|pid| !before.contains(pid))
        .expect("the other channel's sftp-server");
    let mut browse = Engine::start(
        connection.open_sftp(deadline).await.unwrap(),
        ProtocolLimits::PROTOTYPE,
        deadline,
    )
    .await
    .expect("browse channel");
    let with_both = server_counts(&h.probe());
    h.signal(other_pid, "STOP");
    let started = Instant::now();
    let other_stalled = raw_lstat(&mut other, b"/data", Duration::from_secs(2)).await;
    let other_stalled_ms = ms(started);
    let browse_while_stalled = raw_list(&mut browse, b"/data/d100k", deadline).await;
    let other_retired = other
        .retire(
            Instant::now() + Duration::from_secs(2),
            Instant::now() + Duration::from_secs(3),
            2,
        )
        .await;
    let browse_after_retire = raw_lstat(&mut browse, b"/data", Duration::from_secs(5)).await;
    let server_while_stopped = server_counts(&h.probe());
    h.signal(other_pid, "CONT");
    tokio::time::sleep(Duration::from_millis(800)).await;
    let server_after_continue = server_counts(&h.probe());
    let browse_retired = browse
        .retire(
            Instant::now() + Duration::from_secs(2),
            Instant::now() + Duration::from_secs(3),
            2,
        )
        .await;
    let closed = connection
        .close(Some(Instant::now() + Duration::from_secs(5)))
        .await;
    let exited = match closed.unexited {
        None => true,
        Some(watch) => timeout(Duration::from_secs(5), watch.wait()).await.is_ok(),
    };
    tokio::time::sleep(Duration::from_millis(500)).await;
    let server_after = server_counts(&h.probe());
    let retired_json = |retired: Retired| {
        json!({
            "abandonedRequests": retired.abandoned_requests,
            "eofSent": retired.eof_sent,
            "serverCloseSeen": retired.server_close_seen,
            "forcedCloseSent": retired.forced_close_sent,
        })
    };
    let mut checks = Checks::default();
    checks.check(
        "the stopped channel's LSTAT gets no reply",
        other_stalled == "no reply before the deadline",
    );
    checks.check(
        "the browse channel lists all 100,000 entries meanwhile",
        browse_while_stalled == Ok(100_000),
    );
    checks.check(
        "the browse channel answers after the other is retired",
        browse_after_retire == "attrs",
    );
    checks.check(
        "connection exited and the server is idle",
        exited && server_idle(&server_after),
    );
    emit(
        "channels",
        json!({
            "serverWithBothChannels": with_both,
            "otherChannelWhileStopped": other_stalled,
            "otherChannelWaitMs": other_stalled_ms,
            "browseListD100kWhileOtherStopped": browse_while_stalled,
            "otherRetired": retired_json(other_retired),
            "browseLstatAfterOtherRetired": browse_after_retire,
            "serverWhileOtherStopped": server_while_stopped,
            "serverAfterOtherContinued": server_after_continue,
            "browseRetired": retired_json(browse_retired),
            "connectionExited": exited,
            "serverAfterDisconnect": server_after,
            "clientAfter": client_resources(),
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_hostkey_change() {
    // Destructive for later scenarios: run.sh runs it last.
    let h = Harness::from_env();
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    let before = setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin.clone()),
        ProtocolLimits::PROTOTYPE,
        |_| {},
    );
    let pinned = list(
        &before,
        2,
        b"/data/small",
        slice(1000, Duration::from_secs(30)),
        ListOptions::default(),
    )
    .await;
    let rotated = h.rotate_host_keys();
    let after = setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin),
        ProtocolLimits::PROTOTYPE,
        |_| {},
    );
    let changed = list(
        &after,
        3,
        b"/data/small",
        slice(1000, Duration::from_secs(30)),
        ListOptions::default(),
    )
    .await;
    let reports = after.reports();
    let decision = reports.first().map(|(_, decision)| format!("{decision:?}"));
    let observed_new = reports
        .first()
        .map(|(observed, _)| rotated.contains(&observed.fingerprint));
    let mut checks = Checks::default();
    checks.check("the pinned key lists", pinned["terminal"] == "end");
    checks.check(
        "a rotated key stops before authentication (Changed, TrustChanged)",
        decision.as_deref() == Some("Changed")
            && observed_new == Some(true)
            && failed_with(&changed, "trustChanged", None)
            && changed["settlement"]["cost"]["authentications"] == 0,
    );
    emit(
        "hostkey-change",
        json!({
            "pinnedBeforeRotation": pinned["terminal"],
            "afterRotation": {
                "terminal": changed["terminal"],
                "failure": changed["failure"],
                "authentications": changed["settlement"]["cost"]["authentications"],
                "decision": decision,
                "observedIsNewKey": observed_new,
            },
        }),
        &checks,
    );
}

// ---- captured copies (WP12b, ADR-0242) -------------------------------------------

/// Vault stand-in for captures: the run's generated material for one Binding.
struct CaptureSource {
    endpoint: SftpEndpoint,
    username: String,
    secret: SftpSecret,
    pin: Option<HostKeyPin>,
    reports: Mutex<Vec<(ObservedHostKey, HostKeyDecision)>>,
}

impl SftpCaptureSource for Arc<CaptureSource> {
    async fn acquire(
        &self,
        _binding: &BindingRevision,
    ) -> Result<SftpMaterial, SftpAcquisitionError> {
        Ok(SftpMaterial {
            endpoint: self.endpoint.clone(),
            username: self.username.clone(),
            secret: copy_secret(&self.secret),
            host_key: self.pin.clone(),
        })
    }

    fn report_host_key(
        &self,
        _binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    ) {
        self.reports
            .lock()
            .unwrap()
            .push((observed.clone(), decision));
    }
}

/// The real transport, counting connections where the caller can read them.
struct SharedCounting {
    inner: RusshTransport,
    connects: Arc<AtomicUsize>,
}

impl SftpTransport for SharedCounting {
    type Connection = <RusshTransport as SftpTransport>::Connection;

    async fn connect(
        &self,
        request: ConnectRequest<'_>,
    ) -> Result<Self::Connection, ConnectFailure> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        self.inner.connect(request).await
    }
}

/// One capture transport over the real russh transport.
struct CaptureSetup {
    transport: SftpCaptureTransport<Arc<CaptureSource>, SharedCounting>,
    source: Arc<CaptureSource>,
    connects: Arc<AtomicUsize>,
}

fn capture_setup(
    address: &str,
    user: &str,
    secret: SftpSecret,
    pin: Option<HostKeyPin>,
    config: SftpCaptureConfig,
) -> CaptureSetup {
    let source = Arc::new(CaptureSource {
        endpoint: endpoint(address),
        username: user.to_owned(),
        secret,
        pin,
        reports: Mutex::default(),
    });
    let connects = Arc::new(AtomicUsize::new(0));
    let transport = SftpCaptureTransport::new(
        config,
        Arc::clone(&source),
        SharedCounting {
            inner: RusshTransport,
            connects: Arc::clone(&connects),
        },
    )
    .expect("a coherent capture configuration");
    CaptureSetup {
        transport,
        source,
        connects,
    }
}

/// The ADR-0242 D8 proposals for one copy (512 MiB, a 10-minute wall, 8 MiB
/// of paid memory, an `FSTAT` every 64 MiB), with a 2 MiB reorder budget
/// (the SSH window) and 256 KiB writes (research §6.7): harness values,
/// adopted under the owner's 2026-10-31 delegation, revisable by WP-P.
fn d8_capture_limits() -> CaptureLimits {
    CaptureLimits {
        max_bytes: 512 * 1024 * 1024,
        wall: Duration::from_secs(600),
        connect: Duration::from_secs(10),
        handshake_input_bytes: 64 * 1024,
        max_write_bytes: 256 * 1024,
        reorder_bytes: 2 * 1024 * 1024,
        memory_bytes: 8 * 1024 * 1024,
        revalidation_bytes: 64 * 1024 * 1024,
        cleanup: CleanupLimits {
            calls: 8,
            bytes: 1024 * 1024,
            tasks: 4,
            grace: Duration::from_secs(10),
        },
    }
}

fn capture_request(id: u64, relative: &[u8], limits: CaptureLimits) -> CaptureRequest {
    CaptureRequest::new(
        OperationId(id),
        CaptureProtocol::Sftp,
        binding(),
        "mount-harness".to_owned(),
        CaptureTarget::new(b"/data", relative).expect("a valid target"),
        None,
        limits,
    )
    .expect("a valid request")
}

impl Harness {
    /// Runs a shell command in the container as root and requires success.
    fn sh(&self, command: &str) -> String {
        let output = self.exec(&["/bin/sh", "-c", command]);
        assert!(
            output.status.success(),
            "container command failed: {command}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// A world-readable file of `mib` MiB of random bytes, created once.
    fn ensure_file(&self, path: &str, mib: u64) {
        self.sh(&format!(
            "mkdir -p /data/capture && chmod 755 /data/capture && \
             {{ test -f {path} || dd if=/dev/urandom of={path} bs=1048576 count={mib} 2>/dev/null; }} && \
             chmod 644 {path}"
        ));
    }

    /// The server's own SHA-256 of a file (hex).
    fn sha256sum(&self, path: &str) -> String {
        self.sh(&format!("sha256sum {path}"))
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned()
    }

    /// The qdisc in effect on the container's interface, as `tc` reports
    /// it; none when `tc` itself fails.
    fn qdisc(&self) -> Option<String> {
        let output = self.exec(&["tc", "qdisc", "show", "dev", "eth0"]);
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

/// Whether `qdisc` is exactly the server-egress delay a measurement claims:
/// a netem qdisc with `delay <ms>ms`, or no netem qdisc at all for 0. A
/// failed `tc`, a delay that was never applied or one left over from an
/// earlier scenario never passes.
fn netem_applied(qdisc: Option<&str>, delay_ms: u64) -> bool {
    let Some(qdisc) = qdisc else {
        return false;
    };
    if delay_ms == 0 {
        return !qdisc.contains("netem");
    }
    let wanted = format!("{delay_ms}ms");
    qdisc.contains("netem")
        && qdisc
            .split_whitespace()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|pair| pair[0] == "delay" && pair[1] == wanted)
}

fn capture_stats_json(stats: &CaptureStats) -> Value {
    json!({
        "hostKey": stats.host_key.map(|decision| format!("{decision:?}")),
        "connected": stats.connected,
        "serverLimits": stats.server_limits.map(|limits| json!({
            "maxPacketLength": limits.max_packet_length,
            "maxReadLength": limits.max_read_length,
            "maxWriteLength": limits.max_write_length,
            "maxOpenHandles": limits.max_open_handles,
        })),
        "chunk": stats.chunk,
        "requests": {
            "limits": stats.requests.limits,
            "lstat": stats.requests.lstat,
            "open": stats.requests.open,
            "fstat": stats.requests.fstat,
            "read": stats.requests.read,
            "readAtSize": stats.requests.read_at_size,
            "close": stats.requests.close,
        },
        "maxInflightReads": stats.max_inflight_reads,
        "maxInflightReplyBytes": stats.max_inflight_reply_bytes,
        "maxInflightBytes": stats.max_inflight_bytes,
        "maxReorderCharge": stats.max_reorder_charge,
        "maxWindowLead": stats.max_window_lead,
        "shortReads": stats.short_reads,
        "revalidations": stats.revalidations,
        "completed": stats.completed,
        "stoppedWithInflight": stats.stopped_with_inflight,
        "lateReplies": stats.late_replies,
        "abandonedRequests": stats.abandoned_requests,
        "closeSent": stats.close_sent,
        "closeStatus": stats.close_status,
        "cleanupRefused": stats.cleanup_refused.iter().map(|action| format!("{action:?}")).collect::<Vec<_>>(),
        "cleanupShort": stats.cleanup_short.iter().map(|action| format!("{action:?}")).collect::<Vec<_>>(),
        "retired": stats.retired.map(|retired| json!({
            "abandonedRequests": retired.abandoned_requests,
            "messages": retired.messages,
            "eofSent": retired.eof_sent,
            "serverCloseSeen": retired.server_close_seen,
            "forcedCloseSent": retired.forced_close_sent,
            "lateBytes": retired.late_bytes,
        })),
        "disconnectSent": stats.disconnect_sent,
        "transportExited": stats.transport_exited,
        "networkBytesIn": stats.source_bytes,
    })
}

/// One capture outcome, with no copy location, credential or pin.
fn capture_json(
    outcome: &CaptureOutcome,
    stats: Option<&CaptureStats>,
    elapsed: Duration,
) -> Value {
    let result = match &outcome.result {
        Ok(copy) => {
            let witness = &copy.witness;
            json!({
                "ok": true,
                "length": witness.length(),
                "sha256": hex::encode(witness.sha256()),
                "revision": witness.revision(),
                "basis": format!("{:?}", witness.basis()),
                "checks": format!("{:?}", witness.checks()),
                "revalidations": witness.revalidations(),
                "requests": witness.counters().requests,
                "shortReads": witness.counters().short_reads,
                "dataConnections": witness.data_connections(),
                "before": format!("{:?}", witness.before()),
                "after": format!("{:?}", witness.after()),
            })
        }
        Err(failure) => json!({
            "ok": false,
            "code": failure.code().as_str(),
            "detail": format!("{:?}", failure.detail()),
        }),
    };
    let seconds = elapsed.as_secs_f64();
    let bytes = outcome
        .result
        .as_ref()
        .map_or(0, |copy| copy.witness.length());
    json!({
        "result": result,
        "elapsedMs": seconds * 1000.0,
        "mibPerSecond": if seconds > 0.0 { bytes as f64 / 1_048_576.0 / seconds } else { 0.0 },
        "settlement": {
            "resources": match outcome.settlement.resources {
                CaptureResources::Released => "Released",
                CaptureResources::Quarantined(_) => "Quarantined",
            },
            "faults": format!("{:?}", outcome.settlement.faults),
            "live": live_json(&outcome.settlement.live()),
            "cost": cost_json(&outcome.settlement.cost),
        },
        "stats": stats.map(capture_stats_json),
    })
}

/// A capture settled with nothing left paid (quarantined work watched until
/// it exits, at most 15 s).
async fn capture_released(outcome: &CaptureOutcome) -> bool {
    let started = Instant::now();
    loop {
        let live = outcome.settlement.live();
        if live == LiveResources::default() && !outcome.settlement.faults.any() {
            return true;
        }
        if started.elapsed() > Duration::from_secs(15) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A probe after the connection ended: sshd and sftp-server are gone.
async fn server_idle_soon(h: &Harness) -> Value {
    for _ in 0..20 {
        let counts = server_counts(&h.probe());
        if server_idle(&counts) {
            return counts;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    server_counts(&h.probe())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_capture_ok() {
    // B-R1 (protocol side), B-R6, B-R17: one 96 MiB file through one
    // pinned connection, its SHA-256 equal to the server's sha256sum; a
    // directory and symlinks refused before OPEN; a changed pin refused
    // before authentication.
    let h = Harness::from_env();
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    h.ensure_file("/data/capture/ok.bin", 96);
    let server_sha = h.sha256sum("/data/capture/ok.bin");
    let setup = capture_setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin.clone()),
        SftpCaptureConfig::prototype(),
    );
    let limits = d8_capture_limits();
    let harness = CaptureHarness::new(
        &setup.transport,
        capture_request(1, b"capture/ok.bin", limits),
    );
    let started = Instant::now();
    let outcome = harness.run(&setup.transport).await;
    let elapsed = started.elapsed();
    let stats = setup.transport.stats(OperationId(1));
    let released = capture_released(&outcome).await;
    let idle = server_idle_soon(&h).await;
    let mut checks = Checks::default();
    let copy = outcome.result.as_ref().ok();
    checks.check(
        "the copy's SHA-256 is the server's sha256sum",
        copy.is_some_and(|copy| hex::encode(copy.witness.sha256()) == server_sha),
    );
    checks.check(
        "exactly the file's 96 MiB, exact length basis, one revalidation (64 MiB)",
        copy.is_some_and(|copy| {
            copy.witness.length() == 96 * 1024 * 1024 && copy.witness.revalidations() == 1
        }),
    );
    checks.check(
        "one connection attempt, one connection, one acquisition-free login",
        harness.attempts.used() == 1
            && setup.connects.load(Ordering::SeqCst) == 1
            && outcome.settlement.cost.authentications == 1,
    );
    let window = SftpCaptureConfig::prototype().reply_window();
    checks.check(
        "32 READs of 32 KiB in flight, their replies within the window and the channel queue",
        stats.as_ref().is_some_and(|stats| {
            stats.chunk == 32 * 1024
                && stats.max_inflight_reads <= 32
                && stats.max_inflight_reply_bytes <= window
                && stats.max_window_lead <= limits.reorder_bytes
                && stats.max_reorder_charge <= limits.reorder_bytes
        }),
    );
    checks.check(
        "CLOSE answered OK, the channel retired EOF-first, the server closed it",
        stats.as_ref().is_some_and(|stats| {
            stats.close_status == Some(0)
                && stats
                    .retired
                    .is_some_and(|retired| retired.eof_sent && retired.server_close_seen)
        }),
    );
    checks.check("released by actual exit", released);
    checks.check("server idle afterwards", server_idle(&idle));

    // Refusals before OPEN (B-R6), on fresh connections.
    let mut refusals = serde_json::Map::new();
    for (id, relative) in [
        (2u64, &b"small/sub"[..]),
        (3, b"small/link-to-sub"),
        (4, b"small/dangling"),
    ] {
        let refused = capture_setup(
            &h.addr,
            &h.user,
            h.password(),
            Some(pin.clone()),
            SftpCaptureConfig::prototype(),
        );
        let harness =
            CaptureHarness::new(&refused.transport, capture_request(id, relative, limits));
        let outcome = harness.run(&refused.transport).await;
        let stats = refused.transport.stats(OperationId(id));
        let name = String::from_utf8_lossy(relative).into_owned();
        checks.check(
            format!("{name}: refused as not a regular file, never opened"),
            outcome
                .result
                .as_ref()
                .err()
                .is_some_and(|failure| failure.code().as_str() == "captureNotRegularFile")
                && stats.as_ref().is_some_and(|stats| stats.requests.open == 0),
        );
        refusals.insert(name, capture_json(&outcome, stats.as_ref(), Duration::ZERO));
    }
    // A small regular file.
    let small = capture_setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin.clone()),
        SftpCaptureConfig::prototype(),
    );
    let harness = CaptureHarness::new(
        &small.transport,
        capture_request(5, b"lookup/regular.txt", limits),
    );
    let small_outcome = harness.run(&small.transport).await;
    let small_sha = h.sha256sum("/data/lookup/regular.txt");
    checks.check(
        "a 5-byte file copies exactly",
        small_outcome.result.as_ref().is_ok_and(|copy| {
            copy.witness.length() == 5 && hex::encode(copy.witness.sha256()) == small_sha
        }),
    );
    // A changed pin (B-R17): refused before any user name or secret.
    let wrong = HostKeyPin::new(pin.algorithm(), [0x5a; 32]).expect("a pin");
    let mistrusted = capture_setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(wrong),
        SftpCaptureConfig::prototype(),
    );
    let harness = CaptureHarness::new(
        &mistrusted.transport,
        capture_request(6, b"capture/ok.bin", limits),
    );
    let mistrusted_outcome = harness.run(&mistrusted.transport).await;
    let decisions: Vec<String> = mistrusted
        .source
        .reports
        .lock()
        .unwrap()
        .iter()
        .map(|(_, decision)| format!("{decision:?}"))
        .collect();
    checks.check(
        "a changed host key stops as trustChanged before authentication",
        mistrusted_outcome
            .result
            .as_ref()
            .err()
            .is_some_and(|failure| failure.code().as_str() == "trustChanged")
            && mistrusted_outcome.settlement.cost.authentications == 0
            && decisions == ["Changed"],
    );
    emit(
        "capture-ok",
        json!({
            "file": "/data/capture/ok.bin",
            "serverSha256": server_sha,
            "limits": format!("{limits:?}"),
            "outcome": capture_json(&outcome, stats.as_ref(), elapsed),
            "refusals": refusals,
            "smallFile": capture_json(&small_outcome, small.transport.stats(OperationId(5)).as_ref(), Duration::ZERO),
            "changedPin": {
                "outcome": capture_json(&mistrusted_outcome, mistrusted.transport.stats(OperationId(6)).as_ref(), Duration::ZERO),
                "decisions": decisions,
            },
            "serverAfter": idle,
            "clientAfter": client_resources(),
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_capture_change() {
    // B-R3 and B-R4 against OpenSSH: the file changes while it is copied
    // (once 16 MiB were accepted; the capture task waits for the change).
    let h = Harness::from_env();
    let change = var("SB_CHANGE");
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    let path = "/data/capture/change.bin";
    h.sh(&format!("rm -f {path} /data/capture/other.bin"));
    h.ensure_file(path, 96);
    h.ensure_file("/data/capture/other.bin", 80);
    // The file's mtime is set in the past so a change within the same
    // second still moves it (SFTP v3 mtimes are whole seconds).
    h.sh(&format!("touch -t 202601010000 {path}"));
    let before_sha = h.sha256sum(path);
    let command = match change.as_str() {
        "append" => format!("head -c 4096 /dev/urandom >> {path}"),
        "truncate" => format!("truncate -s {} {path}", 48 * 1024 * 1024),
        "touch" => format!("touch -t 202602020000 {path}"),
        "rename" => format!("mv /data/capture/other.bin {path}"),
        // Same size, in place at 78 MiB, mtime restored (B-R4).
        "rewrite-restore" => format!(
            "touch -r {path} /tmp/reference && \
             dd if=/dev/zero of={path} bs=4096 count=1 seek=19968 conv=notrunc 2>/dev/null && \
             touch -r /tmp/reference {path}"
        ),
        other => panic!("unknown change {other}"),
    };
    let setup = capture_setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin),
        SftpCaptureConfig::prototype(),
    );
    let limits = d8_capture_limits();
    let harness = CaptureHarness::new(
        &setup.transport,
        capture_request(1, b"capture/change.bin", limits),
    );
    server_idle_soon(&h).await;
    let applied = Arc::new(Mutex::new(None::<u64>));
    {
        let h2 = Harness::from_env();
        let applied = Arc::clone(&applied);
        harness.progress.on_report(move |report| {
            let mut applied = applied.lock().unwrap();
            if applied.is_none() && report.copied >= 16 * 1024 * 1024 {
                // Runs on the capture task: the copy waits for the change.
                h2.sh(&command);
                *applied = Some(report.copied);
            }
        });
    }
    let started = Instant::now();
    let outcome = harness.run(&setup.transport).await;
    let elapsed = started.elapsed();
    let after_sha = h.sha256sum(path);
    let stats = setup.transport.stats(OperationId(1));
    let released = capture_released(&outcome).await;
    let idle = server_idle_soon(&h).await;
    let mut checks = Checks::default();
    checks.check(
        "the change was applied mid-transfer",
        applied.lock().unwrap().is_some(),
    );
    let code = outcome
        .result
        .as_ref()
        .err()
        .map(|failure| failure.code().as_str());
    if change == "rewrite-restore" {
        checks.check(
            "a same-size rewrite with a restored mtime is not detected (observational evidence)",
            outcome.result.as_ref().is_ok_and(|copy| {
                let sha = hex::encode(copy.witness.sha256());
                sha == after_sha
                    && sha != before_sha
                    && copy.witness.before() == copy.witness.after()
            }),
        );
    } else {
        checks.check(
            "sourceChangedDuringCapture, no copy",
            code == Some("sourceChangedDuringCapture"),
        );
    }
    checks.check("released by actual exit", released);
    checks.check("server idle afterwards", server_idle(&idle));
    h.sh(&format!("rm -f {path} /data/capture/other.bin"));
    emit(
        "capture-change",
        json!({
            "change": change,
            "appliedAtCopiedBytes": *applied.lock().unwrap(),
            "serverSha256Before": before_sha,
            "serverSha256After": after_sha,
            "outcome": capture_json(&outcome, stats.as_ref(), elapsed),
            "serverAfter": idle,
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_capture_cancel() {
    // B-R12 against OpenSSH: a stop once 8 MiB were accepted, under netem
    // delay (`slow`, set by run.sh) or with the session's sftp-server
    // stopped (`stalled`).
    let h = Harness::from_env();
    let mode = var("SB_CANCEL_MODE");
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    h.ensure_file("/data/capture/ok.bin", 96);
    let setup = capture_setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin),
        SftpCaptureConfig::prototype(),
    );
    let limits = d8_capture_limits();
    let harness = CaptureHarness::new(
        &setup.transport,
        capture_request(1, b"capture/ok.bin", limits),
    );
    // No earlier session's sftp-server may linger: the stalled mode stops
    // this capture's own.
    let idle_before = server_idle_soon(&h).await;
    // `slow` runs under the 25 ms netem delay run.sh applied: read back here.
    let qdisc_before = h.qdisc();
    let stopped_pid = Arc::new(Mutex::new(None::<u64>));
    let stopped_at = Arc::new(Mutex::new(None::<u64>));
    {
        let stopper = harness.control.stopper();
        let h2 = Harness::from_env();
        let stall = mode == "stalled";
        let stopped_pid = Arc::clone(&stopped_pid);
        let stopped_at = Arc::clone(&stopped_at);
        harness.progress.on_report(move |report| {
            let mut at = stopped_at.lock().unwrap();
            if at.is_none() && report.copied >= 8 * 1024 * 1024 {
                if stall {
                    let pid = h2.sftp_server_pids().into_iter().max();
                    if let Some(pid) = pid {
                        h2.signal(pid, "STOP");
                    }
                    *stopped_pid.lock().unwrap() = pid;
                }
                *at = Some(report.copied);
                stopper(StopReason::Cancelled);
            }
        });
    }
    let started = Instant::now();
    let outcome = harness.run(&setup.transport).await;
    let settle_ms = ms(started);
    let stats = setup.transport.stats(OperationId(1));
    let released = capture_released(&outcome).await;
    let after_finish = server_counts(&h.probe());
    let pid = *stopped_pid.lock().unwrap();
    if let Some(pid) = pid {
        h.signal(pid, "CONT");
    }
    let idle = server_idle_soon(&h).await;
    let mut checks = Checks::default();
    checks.check(
        "canceled, no copy",
        outcome
            .result
            .as_ref()
            .err()
            .is_some_and(|failure| failure.code().as_str() == "canceled"),
    );
    let stats_ok = |test: &dyn Fn(&CaptureStats) -> bool| stats.as_ref().is_some_and(test);
    checks.check(
        "stopped with READs in flight",
        stats_ok(&|stats| stats.stopped_with_inflight > 0),
    );
    match mode.as_str() {
        "slow" => {
            checks.check(
                "the server's qdisc is netem delay 25ms",
                netem_applied(qdisc_before.as_deref(), 25),
            );
            checks.check(
                "every late reply collected, then CLOSE OK and EOF-first retirement",
                stats_ok(&|stats| {
                    stats.late_replies as usize == stats.stopped_with_inflight
                        && stats.close_status == Some(0)
                        && stats
                            .retired
                            .is_some_and(|retired| retired.eof_sent && retired.server_close_seen)
                }),
            );
            checks.check("server idle after finish", server_idle(&after_finish));
        }
        "stalled" => {
            checks.check("the session's sftp-server was stopped", pid.is_some());
            checks.check(
                "a silent server: no CLOSE status, EOF sent, no forced CLOSE, within the grace",
                stats_ok(&|stats| {
                    stats.close_status.is_none()
                        && stats
                            .retired
                            .is_some_and(|retired| retired.eof_sent && !retired.forced_close_sent)
                }) && settle_ms < limits.cleanup.grace.as_secs_f64() * 1000.0 + 2_000.0,
            );
        }
        other => checks.check(format!("known cancel mode {other}"), false),
    }
    checks.check("released by actual exit", released);
    checks.check(
        "server idle once the connection is gone",
        server_idle(&idle),
    );
    emit(
        "capture-cancel",
        json!({
            "mode": mode,
            "stoppedAtCopiedBytes": *stopped_at.lock().unwrap(),
            "stoppedSftpServerPid": pid,
            "serverBefore": idle_before,
            "qdisc": qdisc_before,
            "settleMs": settle_ms,
            "outcome": capture_json(&outcome, stats.as_ref(), Duration::from_secs_f64(settle_ms / 1000.0)),
            "serverAfterFinish": after_finish,
            "serverAfterContinue": idle,
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_capture_rekey() {
    // B-R22 against OpenSSH: the port-2225 sshd (the main host keys,
    // `RekeyLimit 1M`) re-keys after 1 MiB; the client refuses the
    // re-exchange (R4) and the capture fails as protocol, with no copy.
    let h = Harness::from_env();
    let rekey_addr = var("SB_REKEY_ADDR");
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    h.ensure_file("/data/capture/rekey.bin", 16);
    let setup = capture_setup(
        &rekey_addr,
        &h.user,
        h.password(),
        Some(pin),
        SftpCaptureConfig::prototype(),
    );
    let limits = d8_capture_limits();
    let harness = CaptureHarness::new(
        &setup.transport,
        capture_request(1, b"capture/rekey.bin", limits),
    );
    let started = Instant::now();
    let outcome = harness.run(&setup.transport).await;
    let elapsed = started.elapsed();
    let stats = setup.transport.stats(OperationId(1));
    let released = capture_released(&outcome).await;
    let idle = server_idle_soon(&h).await;
    let mut checks = Checks::default();
    checks.check(
        "the capture connected and authenticated",
        stats.as_ref().is_some_and(|stats| stats.connected),
    );
    checks.check(
        "a server re-key ends the capture as protocol, no copy",
        outcome
            .result
            .as_ref()
            .err()
            .is_some_and(|failure| failure.code().as_str() == "protocol"),
    );
    checks.check(
        "nothing more is sent on the ended session",
        stats
            .as_ref()
            .is_some_and(|stats| stats.retired.is_none() && stats.close_status.is_none()),
    );
    checks.check("released by actual exit", released);
    checks.check("server idle afterwards", server_idle(&idle));
    emit(
        "capture-rekey",
        json!({
            "file": "/data/capture/rekey.bin",
            "endpoint": "port 2225, RekeyLimit 1M",
            "outcome": capture_json(&outcome, stats.as_ref(), elapsed),
            "serverAfter": idle,
        }),
        &checks,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_capture_throughput() {
    // M2 (part): one 96 MiB copy with `SB_INFLIGHT` 32 KiB READs in flight
    // under the netem delay run.sh applied (`SB_NETEM_MS`), read back before
    // and after the copy: a measurement whose delay was not in effect never
    // passes. 64 in flight needs a wider window and queue than the D8
    // transport.
    let h = Harness::from_env();
    let inflight: u32 = var("SB_INFLIGHT").parse().expect("SB_INFLIGHT");
    let netem_ms: u64 = var("SB_NETEM_MS").parse().expect("SB_NETEM_MS");
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    h.ensure_file("/data/capture/ok.bin", 96);
    let server_sha = h.sha256sum("/data/capture/ok.bin");
    let mut config = SftpCaptureConfig::prototype();
    config.read.inflight = inflight;
    let mut limits = d8_capture_limits();
    if inflight > 32 {
        // Not the D8 transport: a window, queue and outstanding bound that
        // 64 READs and their control requests fit.
        config.transport.window_size = 4 * 1024 * 1024;
        config.transport.channel_buffer_messages = 160;
        config.protocol.max_outstanding = inflight + 2;
        limits.reorder_bytes = 4 * 1024 * 1024;
    }
    let setup = capture_setup(&h.addr, &h.user, h.password(), Some(pin), config);
    let harness = CaptureHarness::new(
        &setup.transport,
        capture_request(1, b"capture/ok.bin", limits),
    );
    let qdisc_before = h.qdisc();
    let started = Instant::now();
    let outcome = harness.run(&setup.transport).await;
    let elapsed = started.elapsed();
    let qdisc_after = h.qdisc();
    let stats = setup.transport.stats(OperationId(1));
    let released = capture_released(&outcome).await;
    let mut checks = Checks::default();
    checks.check(
        format!("the server's qdisc was netem delay {netem_ms}ms (none for 0) before and after"),
        netem_applied(qdisc_before.as_deref(), netem_ms)
            && netem_applied(qdisc_after.as_deref(), netem_ms),
    );
    checks.check(
        "the copy's SHA-256 is the server's sha256sum",
        outcome
            .result
            .as_ref()
            .is_ok_and(|copy| hex::encode(copy.witness.sha256()) == server_sha),
    );
    checks.check(
        "in-flight reply bytes within the window and the channel queue",
        stats.as_ref().is_some_and(|stats| {
            stats.max_inflight_reads <= inflight as usize
                && stats.max_inflight_reply_bytes <= config.reply_window()
        }),
    );
    checks.check("released by actual exit", released);
    emit(
        "capture-throughput",
        json!({
            "inflight": inflight,
            "chunk": config.read.chunk,
            "netemDelayMs": netem_ms,
            "qdiscBefore": qdisc_before,
            "qdiscAfter": qdisc_after,
            "windowBytes": config.transport.window_size,
            "channelQueueMessages": config.transport.channel_buffer_messages,
            "maxOutstanding": config.protocol.max_outstanding,
            "outcome": capture_json(&outcome, stats.as_ref(), elapsed),
        }),
        &checks,
    );
}

// ---- harness self-checks (no container) -------------------------------------------

#[test]
fn a_delay_measurement_needs_its_netem_qdisc_in_effect() {
    // Review regression: a failed `tc qdisc add` or `del` used to leave a
    // throughput result labelled with a delay it never had.
    let netem = "qdisc netem 8004: root refcnt 13 limit 1000 delay 25ms seed 9623218418566695366";
    let plain = "qdisc noqueue 0: root refcnt 2";
    assert!(netem_applied(Some(netem), 25));
    assert!(!netem_applied(Some(netem), 50), "another delay");
    assert!(
        !netem_applied(Some(netem), 0),
        "a leftover delay is not 0 ms"
    );
    assert!(!netem_applied(Some(plain), 25), "the add failed");
    assert!(netem_applied(Some(plain), 0));
    assert!(!netem_applied(None, 0), "tc itself failed");
    assert!(!netem_applied(None, 25));
    assert!(
        !netem_applied(Some("qdisc netem 8004: root delay 250ms"), 25),
        "250 ms is not 25 ms"
    );
}

#[test]
fn a_failed_server_probe_never_reads_as_idle() {
    // Review regression: a probe error used to become three zeros and pass
    // every "server idle" check.
    for failed in [
        json!({ "error": "probe failed", "status": 1 }),
        json!({}),
        json!({ "sftpServers": [], "sshdSessionProcesses": null }),
        json!({ "sftpServers": [{ "pid": 7 }], "sshdSessionProcesses": 0 }),
    ] {
        let counts = server_counts(&failed);
        assert_eq!(counts["probeOk"], false, "{failed}");
        assert!(!server_idle(&counts), "{failed}");
        assert!(
            counts["sftpServerProcesses"].is_null(),
            "no number is made up"
        );
    }
    let idle = server_counts(&json!({ "sftpServers": [], "sshdSessionProcesses": 0 }));
    assert!(server_idle(&idle));
    let busy = server_counts(&json!({
        "sftpServers": [{ "pid": 7, "dataFds": 1, "dataDirFds": 1 }],
        "sshdSessionProcesses": 2,
    }));
    assert_eq!(busy["probeOk"], true);
    assert!(!server_idle(&busy));
}

// The same finite rules are used only in protocol tests; production rules still
// come exclusively from the admitted catalog. Projection consumes actual Driver
// rows, never a reconstructed name/type mirror.
fn layout_projection(
    path: &[u8],
    enabled: bool,
) -> crate::workspace_browser::projection::Projection {
    use crate::workspace_browser::{
        browser::layout::LayoutEvidence, core_tests::fixture_policy, policy::Policy,
        projection::Projection,
    };
    use prisena_format_plugin_contract::{
        RecognitionMarkerKindV1, RecognitionMarkerV1, SourceMode,
    };
    use prisena_format_plugin_host::DirectoryLayoutRule;
    let mut projection =
        Projection::new(directory(path), Policy::resolve(&fixture_policy()).unwrap());
    if enabled {
        let markers = ["_delta_log", "metadata", "schema", ".hoodie"].map(|path| {
            [RecognitionMarkerV1 {
                path: path.into(),
                kind: RecognitionMarkerKindV1::Directory,
            }]
        });
        let rules = ["delta", "iceberg", "paimon", "hudi"]
            .iter()
            .zip(&markers)
            .map(|(format_id, markers)| DirectoryLayoutRule {
                format_id,
                source_modes: &[SourceMode::LocalFd],
                markers,
            })
            .collect::<Vec<_>>();
        projection.layout =
            LayoutEvidence::test_rules(&rules, EndpointKind::Sftp, CapabilityEpoch(1));
    }
    projection
}

fn layout_counts(h: &Harness) -> Value {
    // Bound this newly added counter subprocess as well as the polling loop.
    let output = Command::new("perl")
        .args(["-e", "alarm shift; exec @ARGV or die \"exec failed\"", "10"])
        .arg(&h.docker)
        .arg("exec")
        .arg(&h.container)
        .args(["python3", "/opt/harness/probe.py", "--layout-requests"])
        .output()
        .expect("bounded layout counter process");
    assert!(
        output.status.success(),
        "layout server counter must be readable"
    );
    serde_json::from_slice(&output.stdout).expect("layout counter JSON")
}

// Driver completion/settlement happened before this call. Observe its terminal
// server event and then three equal numeric snapshots; timeout is a failure,
// not permission to assume that logs flushed. Real cohort execution must still
// qualify this ordered-log fence and its exclusive-traffic precondition.
async fn layout_settled_counts(h: &Harness, before: &Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut previous = Value::Null;
    let mut stable = 0;
    loop {
        let current = layout_counts(h);
        let complete = current["closedSessions"].as_u64().unwrap()
            > before["closedSessions"].as_u64().unwrap()
            && current["requests"].as_u64().unwrap() > before["requests"].as_u64().unwrap();
        stable = if complete && current == previous {
            stable + 1
        } else {
            0
        };
        if stable >= 2 {
            return current;
        }
        assert!(
            Instant::now() < deadline,
            "server completion/quiet counter fence unavailable"
        );
        previous = current;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "WP14: run.sh --driver --only layout; exclusive container slot"]
async fn harness_layout() {
    let h = Harness::from_env();
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    let run = setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin),
        ProtocolLimits::PROTOTYPE,
        |_| {},
    );
    let mut checks = Checks::default();
    let mut cases = Vec::new();
    for (index, path) in ["/data/t", "/data/s", "/data/u", "/data/f"]
        .into_iter()
        .enumerate()
    {
        let mut modes = Vec::new();
        for enabled in [false, true] {
            let before = layout_counts(&h);
            let connects_before = run.connects();
            let result = list(
                &run,
                800 + 2 * index as u64 + u64::from(enabled),
                path.as_bytes(),
                slice(100, Duration::from_secs(30)),
                ListOptions {
                    collect: true,
                    layout: Some(layout_projection(path.as_bytes(), enabled)),
                    ..ListOptions::default()
                },
            )
            .await;
            let after = layout_settled_counts(&h, &before).await;
            let counters = before
                .as_object()
                .expect("server counts")
                .iter()
                .map(|(key, value)| {
                    let delta = after[key]
                        .as_u64()
                        .expect("counter")
                        .checked_sub(value.as_u64().expect("counter"))
                        .expect("monotonic counter");
                    (key.clone(), json!(delta))
                })
                .collect::<serde_json::Map<_, _>>();
            let actual = result["layoutHint"]["formats"]
                .as_array()
                .map(|formats| {
                    formats
                        .iter()
                        .map(|format| format["formatId"].as_str().unwrap())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let expected = if enabled && path.ends_with("/t") {
                vec!["delta", "hudi", "iceberg", "paimon"]
            } else {
                vec![]
            };
            checks.check(
                format!("{path} hints={enabled}: exact positive formats"),
                actual == expected,
            );
            checks.check(
                format!("{path}: server-reported completion"),
                result["terminal"] == "end",
            );
            let expected_kind = if path.ends_with("/s") {
                "symlink"
            } else if path.ends_with("/f") {
                "file"
            } else {
                "directory"
            };
            let expected_names = if path.ends_with("/t") {
                vec!["_delta_log", "metadata", "schema", ".hoodie"]
            } else if path.ends_with("/u") {
                vec!["_DELTA_LOG"]
            } else {
                vec!["_delta_log"]
            };
            let names = result["names"].as_array().expect("collected raw names");
            checks.check(
                format!("{path}: actual raw names and kinds"),
                names.len() == expected_names.len()
                    && expected_names.iter().all(|name| {
                        names
                            .iter()
                            .any(|entry| entry["name"] == *name && entry["kind"] == expected_kind)
                    }),
            );
            settled_checks(&mut checks, path, &result);
            checks.check(
                format!("{path}: server request identities equal Driver sends"),
                counters["requests"] == result["stats"]["engine"]["requests"],
            );
            modes.push(json!({"enabled": enabled, "serverRequests": counters,
                "connects": run.connects() - connects_before, "result": result}));
        }
        checks.check(
            format!("{path}: zero extra server requests"),
            modes[0]["serverRequests"] == modes[1]["serverRequests"]
                && modes[0]["serverRequests"]["requests"]
                    .as_u64()
                    .is_some_and(|n| n > 0),
        );
        checks.check(
            format!("{path}: zero extra transport/auth/Driver requests"),
            modes[0]["connects"] == modes[1]["connects"]
                && [
                    "authentications",
                    "logicalRequests",
                    "physicalAttempts",
                    "readAhead",
                ]
                .iter()
                .all(|axis| {
                    modes[0]["result"]["authorityRequestCost"][*axis]
                        == modes[1]["result"]["authorityRequestCost"][*axis]
                })
                && modes[0]["result"]["stats"]["probeRequests"] == 0
                && modes[1]["result"]["stats"]["probeRequests"] == 0,
        );
        cases.push(json!({"path": path, "modes": modes}));
    }
    emit(
        "layout",
        json!({"evidenceClass":"protocol-library", "cases":cases}),
        &checks,
    );
}
