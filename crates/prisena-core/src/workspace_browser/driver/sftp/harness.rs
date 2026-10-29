//! Protocol-library harness: the formal SFTP Driver (russh transport, owned
//! codec, registering test authority) against the disposable OpenSSH 10.3p1
//! container of `spikes/storage-browser-sftp`.
//!
//! `spikes/storage-browser-sftp/run.sh --driver` starts the container,
//! generates every secret into a mktemp directory and runs each scenario
//! below as its own test process (so `maximum resident set size` from
//! `/usr/bin/time -l` is that scenario's peak), with:
//!
//! - `SB_ADDR`, `SB_WEAK_ADDR`, `SB_RSA_ADDR`: `127.0.0.1:<port>` endpoints
//!   (normal; `ssh-rsa` SHA-1 host key only; `rsa-sha2-*` host key only);
//! - `SB_USER`, `SB_SECRETS`, `SB_CONTAINER`, `SB_DOCKER`;
//! - `SB_DIR`/`SB_READAHEAD` (list), `SB_EVIL_USER` (evil),
//!   `SB_CANCEL_MODE` (cancel).
//!
//! Every scenario is `#[ignore]`: `cargo test` never needs a container. Each
//! prints one JSON object on a line starting `SFTP-DRIVER-HARNESS `. These
//! runs are protocol-library evidence, not native application acceptance.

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
    /// container's own process table.
    fn probe(&self) -> Value {
        let output = self.exec(&["python3", "/opt/harness/probe.py"]);
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| json!({ "error": "probe failed" }))
    }

    fn readdir_count(&self, path: &str) -> Value {
        let output = self.exec(&["python3", "/opt/harness/probe.py", "--readdir", path]);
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

fn server_counts(probe: &Value) -> Value {
    let servers = probe["sftpServers"].as_array().cloned().unwrap_or_default();
    json!({
        "sftpServerProcesses": servers.len(),
        "dataFds": servers.iter().filter_map(|server| server["dataFds"].as_u64()).sum::<u64>(),
        "dataDirFds": servers.iter().filter_map(|server| server["dataDirFds"].as_u64()).sum::<u64>(),
        "sshdSessionProcesses": probe["sshdSessionProcesses"],
    })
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

fn emit(scenario: &str, result: Value) {
    let line = json!({ "scenario": scenario, "evidence": "measured", "result": result });
    // A fresh line: the test runner may still be on its `test … ...` line.
    println!("\nSFTP-DRIVER-HARNESS {line}");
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
    let clock: Arc<dyn SftpClock> = Arc::new(MonotonicClock::new());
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
    tune(&mut authority);
    Setup {
        driver: Arc::new(driver),
        authority: Arc::new(authority),
    }
}

fn slice(entries: u64, wall: Duration) -> SliceLimits {
    SliceLimits {
        logical_requests: 200_000,
        physical_attempts: 200_000,
        batches: 200_000,
        entries,
        source_bytes: 768 * 1024 * 1024,
        retained_bytes: 64 * 1024 * 1024,
        wall,
    }
}

fn demand() -> BatchDemand {
    BatchDemand {
        entries: 500,
        retained_bytes: 4 * 1024 * 1024,
        backpressure_deadline: Tick(u64::MAX / 4),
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
        "maxOutOfOrder": stats.max_out_of_order,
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
        "retired": stats.retired.map(|retired| json!({
            "abandonedRequests": retired.abandoned_requests,
            "abandonedHandles": retired.abandoned_handles,
            "eofSent": retired.eof_sent,
            "serverCloseSeen": retired.server_close_seen,
            "forcedCloseSent": retired.forced_close_sent,
            "lateBytes": retired.late_bytes,
        })),
        "transportExited": stats.transport_exited,
        "networkBytesIn": stats.source_bytes,
        "engine": stats.engine.map(|engine| json!({
            "requests": engine.requests,
            "replies": engine.replies,
            "bytesIn": engine.bytes_in,
            "bytesOut": engine.bytes_out,
            "maxRxBuffer": engine.max_rx_buffer,
            "maxOutstanding": engine.max_outstanding,
        })),
    })
}

fn settlement_json(facts: &SettlementFacts, remaining: bool) -> Value {
    let cost = facts.cost;
    json!({
        "resources": format!("{:?}", facts.resources),
        "projection": format!("{:?}", facts.projection),
        "live": {
            "bytes": facts.live.bytes,
            "sockets": facts.live.sockets,
            "tasks": facts.live.tasks,
            "permits": facts.live.permits,
        },
        "remainingOwner": remaining,
        "cost": {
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
        },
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
    collect: bool,
    /// Runs after the first delivered batch (e.g. a mid-pass probe).
    after_first_batch: Option<Box<dyn FnOnce() -> Value + Send>>,
}

/// prepare → begin → next… → finish for one directory, as the core would
/// drive it (stop through the handle, never by dropping `next`).
async fn list(
    setup: &Setup,
    id: u64,
    locator: &[u8],
    limits: SliceLimits,
    mut options: ListOptions,
) -> Value {
    let started = Instant::now();
    let stop = setup.driver.new_stop_handle(OperationId(id));
    let prepared = match setup
        .driver
        .prepare(
            request(id, locator, NativeScope::Directory, limits),
            stop.clone(),
        )
        .await
    {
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
    json!({
        "terminal": label,
        "failure": failure.as_ref().map(failure_json),
        "end": end.as_ref().map(end_json),
        "tally": tally.json(),
        "names": if options.collect { Value::Array(names) } else { Value::Null },
        "firstBatchMs": first_batch_ms,
        "stopRequestedMs": stop_requested_ms,
        "terminalMs": terminal_ms,
        "settleMs": settle_ms,
        "midPass": mid_pass,
        "stats": stats_json(&stats),
        "settlement": settlement_json(&settlement.facts, settlement.remaining.is_some()),
        "authorityOutstandingDispatches": setup.authority.outstanding_dispatches(),
        "authorityInvalidTickets": setup.authority.invalid(),
    })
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
            request(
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
            DriverStep::Probe(result) => results.push(result),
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

// ---- scenarios -------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_baseline() {
    // The same test binary and runtime doing no SFTP work: the process peak
    // the other scenarios' maximum resident set size is compared against.
    emit("baseline", json!({ "client": client_resources() }));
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
    let (pin, first_contact) = confirmed_pin(&h, &h.addr, &h.user).await;
    let passphrase = || Some(h.secret("passphrase"));
    let cases: Vec<(&str, SftpSecret)> = vec![
        ("ed25519 key, passphrase", h.key("id_ed25519", passphrase())),
        (
            "ecdsa p256 key, passphrase",
            h.key("id_ecdsa", passphrase()),
        ),
        ("password", h.password()),
        (
            "ed25519 key, wrong passphrase",
            h.key(
                "id_ed25519",
                Some(Zeroizing::new("not-the-passphrase".into())),
            ),
        ),
        (
            "ed25519 key, passphrase withheld",
            h.key("id_ed25519", None),
        ),
        (
            "wrong password",
            SftpSecret::Password(Zeroizing::new("wrong".into())),
        ),
        (
            "rsa-3072 key (ssh-keygen), passphrase",
            h.key("id_rsa", passphrase()),
        ),
    ];
    let mut credentials = Vec::new();
    for (index, (label, secret)) in cases.into_iter().enumerate() {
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
        credentials.push(json!({
            "credential": label,
            "terminal": outcome["terminal"],
            "failure": outcome["failure"],
            "entries": outcome["tally"]["entries"],
            "connections": run.connects(),
            "authentications": outcome["settlement"]["cost"]["authentications"],
        }));
    }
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
        endpoints.insert(
            label.into(),
            json!({
                "terminal": outcome["terminal"],
                "failure": outcome["failure"],
                "hostKeyObserved": !run.reports().is_empty(),
            }),
        );
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    emit(
        "auth",
        json!({
            "firstContact": first_contact,
            "credentials": credentials,
            "endpoints": endpoints,
            "ambientDecoys": {
                "homeIsDecoyTree": std::env::var("HOME").is_ok_and(|home| home.ends_with("/decoy-home")),
                "agentSocketConfigured": agent_path.is_some(),
                "agentConnections": agent_hits.load(Ordering::SeqCst),
            },
        }),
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
        listings.insert(
            label.into(),
            json!({
                "groundTruthReaddirOnly": h.readdir_count(&path),
                "outcome": outcome,
            }),
        );
    }
    // Raw non-UTF-8 names round-trip as LSTAT probes by their exact bytes.
    let raw: [&[u8]; 4] = [b"\xff", b"\xfe", b"caf\xe9.parquet", b"ok.parquet"];
    let (results, summary) = probes(&run, 200, b"/data/nonutf8", &raw).await;
    let raw_names = json!({ "summary": summary, "findings": results.iter().map(finding_json).collect::<Vec<_>>() });
    // B22: NO_SUCH_FILE from a missing leaf, a file parent and a symlink-loop
    // parent; PERMISSION_DENIED from an unsearchable parent.
    let mut lookups = Vec::new();
    for (index, (label, locator, name)) in [
        ("existing", "/data/lookup", &b"regular.txt"[..]),
        ("ENOENT leaf", "/data/lookup", b"missing"),
        (
            "ENOTDIR parent is a file",
            "/data/lookup/regular.txt",
            b"child",
        ),
        (
            "ELOOP parent is a symlink loop",
            "/data/lookup/loop",
            b"child",
        ),
        ("EACCES parent not searchable", "/data/noexec", b"f00"),
    ]
    .into_iter()
    .enumerate()
    {
        let (results, summary) =
            probes(&run, 300 + index as u64, locator.as_bytes(), &[name]).await;
        lookups.push(json!({
            "case": label,
            "summary": summary,
            "findings": results.iter().map(finding_json).collect::<Vec<_>>(),
        }));
    }
    emit(
        "behaviors",
        json!({
            "listings": listings,
            "rawNameProbes": raw_names,
            "lookups": lookups,
            "serverAfter": server_counts(&h.probe()),
        }),
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the OpenSSH container: spikes/storage-browser-sftp/run.sh --driver"]
async fn harness_list() {
    let h = Harness::from_env();
    let directory_path = var("SB_DIR");
    let readahead: u32 = var("SB_READAHEAD").parse().expect("read-ahead");
    let (pin, _) = confirmed_pin(&h, &h.addr, &h.user).await;
    let protocol = ProtocolLimits {
        readahead,
        ..ProtocolLimits::PROTOTYPE
    };
    let run = setup(&h.addr, &h.user, h.password(), Some(pin), protocol, |_| {});
    let before = client_resources();
    let outcome = list(
        &run,
        2,
        directory_path.as_bytes(),
        slice(2_000_000, Duration::from_secs(240)),
        ListOptions::default(),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    emit(
        "list",
        json!({
            "dir": directory_path,
            "readahead": readahead,
            "outcome": outcome,
            "clientBefore": before,
            "clientAfter": client_resources(),
            "serverAfter": server_counts(&h.probe()),
        }),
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
            collect: true,
            ..ListOptions::default()
        },
    )
    .await;
    emit(
        "evil",
        json!({
            "fixtureUser": user,
            "outcome": outcome,
            "elapsedMs": ms(started),
            "clientAfter": client_resources(),
        }),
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
    let exhausted = mode == "exhausted";
    let run = setup(
        &h.addr,
        &h.user,
        h.password(),
        Some(pin),
        protocol,
        |authority| {
            if exhausted {
                authority.cleanup_allowance = Some(0);
            }
        },
    );
    let baseline = server_counts(&h.probe());
    let stalled = Arc::new(Mutex::new(None::<u64>));
    let options = if mode == "stalled" {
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
    emit(
        "cancel",
        json!({
            "mode": mode,
            "readahead": 8,
            "outcome": outcome,
            "serverBaseline": baseline,
            "serverAfterFinish": after_finish,
            "serverAfterContinue": after_continue,
            "serverAfterDisconnect": server_counts(&h.probe()),
            "clientAfter": client_resources(),
        }),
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
    emit(
        "cleanup",
        json!({
            "clientBefore": client_before,
            "serverBefore": server_before,
            "outcome": outcome,
            "clientAfterFinish": client_resources(),
            "serverAfterFinish": server_counts(&h.probe()),
        }),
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
            grant: &grant,
            limits: &limits,
            deadline,
            stop: &stop,
        })
        .await
    else {
        panic!("connect with the confirmed pin");
    };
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
        )
        .await;
    let exited = connection
        .close(true, Instant::now() + Duration::from_secs(5))
        .await
        .is_none();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let retired_json = |retired: Retired| {
        json!({
            "abandonedRequests": retired.abandoned_requests,
            "eofSent": retired.eof_sent,
            "serverCloseSeen": retired.server_close_seen,
            "forcedCloseSent": retired.forced_close_sent,
        })
    };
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
            "serverAfterDisconnect": server_counts(&h.probe()),
            "clientAfter": client_resources(),
        }),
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
    emit(
        "hostkey-change",
        json!({
            "pinnedBeforeRotation": pinned["terminal"],
            "afterRotation": {
                "terminal": changed["terminal"],
                "failure": changed["failure"],
                "authentications": changed["settlement"]["cost"]["authentications"],
                "decision": reports.first().map(|(_, decision)| format!("{decision:?}")),
                "observedIsNewKey": reports.first().map(|(observed, _)| rotated.contains(&observed.fingerprint)),
            },
        }),
    );
}
