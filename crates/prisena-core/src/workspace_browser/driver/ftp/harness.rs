//! Container harness entry points for the formal FTPS Driver.
//!
//! Ignored tests, driven by `spikes/storage-browser-ftp/harness/run.py
//! driver` against the WP11a-0 vsftpd/Pure-FTPd/ProFTPD cohort on
//! 127.0.0.1 (plus its `[::1]` truncation relay). They read the run's
//! throwaway configuration from `PRISENA_FTP_HARNESS_CONFIG` and write raw
//! JSON results to `PRISENA_FTP_HARNESS_OUT`; without them they do nothing.
//! Evidence class: protocol-library proof for that finite cohort, not native
//! application acceptance. Results carry codes, counts and TLS facts only;
//! the password is read from the run's secret file and never written out.

use std::collections::BTreeSet;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use serde::Deserialize;
use serde_json::{Value, json};

use super::control::{CleanupBudget, ControlSession, EstablishRecord};
use super::evidence;
use super::stop::Guard;
use super::tests::{StaticCredentials, TestAuthority, binding, demand, preparation};
use super::tls::{self, TlsFacts};
use super::transfer::{AbortFacts, ListingCommand, WindowCaps, WindowEnd, open_listing};
use super::*;
use crate::workspace_browser::contract::{
    DriverStep, FinishReason, HandleIncarnation, NamespaceOperation, SliceLimits, StopHandle,
    StopReason,
};
use crate::workspace_browser::wire::BrowserEntryKind;

#[derive(Deserialize, Clone)]
struct ServerEntry {
    name: String,
    explicit: u16,
    implicit: Option<u16>,
    plain: Option<u16>,
    mlsd: bool,
}

#[derive(Deserialize)]
struct HarnessConfig {
    tls_dir: PathBuf,
    server_name: String,
    password_file: PathBuf,
    small_manifest: PathBuf,
    skips_manifest: Option<PathBuf>,
    servers: Vec<ServerEntry>,
    /// Optional capture-only cohort; browsing keeps the original four.
    capture_servers: Option<Vec<ServerEntry>>,
    /// The `[::1]` truncation relay, when run.py started one.
    relay_host: Option<String>,
    /// WP12c's fixed fixture-only mtime mutator (no credential arguments).
    capture_change_helper: Option<PathBuf>,
    layout_count_helper: Option<PathBuf>,
}

struct Context {
    config: HarnessConfig,
    password: Vec<u8>,
    roots: Vec<CertificateDer<'static>>,
    other_roots: Vec<CertificateDer<'static>>,
    pin: [u8; 32],
}

fn load() -> Option<(Context, PathBuf)> {
    let config = std::env::var_os("PRISENA_FTP_HARNESS_CONFIG")?;
    let out = PathBuf::from(std::env::var_os("PRISENA_FTP_HARNESS_OUT")?);
    let config: HarnessConfig =
        serde_json::from_slice(&std::fs::read(config).expect("harness config")).expect("config");
    let password = std::fs::read(&config.password_file).expect("password file");
    let password = password.trim_ascii().to_vec();
    let certificates = |name: &str| {
        let pem = std::fs::read(config.tls_dir.join(name)).expect("certificate");
        CertificateDer::pem_slice_iter(&pem)
            .collect::<Result<Vec<_>, _>>()
            .expect("PEM certificate")
    };
    let roots = certificates("ca.pem");
    let other_roots = certificates("other-ca.pem");
    let pin_hex = std::fs::read_to_string(config.tls_dir.join("leaf.sha256")).expect("pin");
    let pin_hex = pin_hex.trim();
    let mut pin = [0u8; 32];
    for (index, byte) in pin.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&pin_hex[index * 2..index * 2 + 2], 16).expect("hex pin");
    }
    Some((
        Context {
            config,
            password,
            roots,
            other_roots,
            pin,
        },
        out,
    ))
}

fn open_sockets() -> Option<usize> {
    let mut sockets = 0;
    for entry in std::fs::read_dir("/dev/fd").ok()? {
        let entry = entry.ok()?;
        if std::fs::metadata(entry.path()).is_ok_and(|metadata| metadata.file_type().is_socket()) {
            sockets += 1;
        }
    }
    Some(sockets)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn manifest(path: &Path) -> Vec<(Vec<u8>, String)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (name, kind) = line.split_once(' ')?;
            let bytes = (0..name.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(&name[index..index + 2], 16).ok())
                .collect::<Option<Vec<u8>>>()?;
            Some((bytes, kind.to_string()))
        })
        .collect()
}

fn compare(path: &Path, listed: &[(Vec<u8>, BrowserEntryKind)]) -> Value {
    let truth = manifest(path);
    let truth_names: BTreeSet<&[u8]> = truth.iter().map(|(name, _)| name.as_slice()).collect();
    let listed_names: BTreeSet<&[u8]> = listed.iter().map(|(name, _)| name.as_slice()).collect();
    json!({
        "ground_truth_entries": truth.len(),
        "listed_entries": listed.len(),
        "missing_from_listing": truth
            .iter()
            .filter(|(name, _)| !listed_names.contains(name.as_slice()))
            .map(|(name, kind)| format!("{} ({kind})", name.escape_ascii()))
            .collect::<Vec<_>>(),
        "not_in_ground_truth": listed_names
            .iter()
            .filter(|name| !truth_names.contains(*name))
            .map(|name| name.escape_ascii().to_string())
            .collect::<Vec<_>>(),
        "kinds": listed
            .iter()
            .map(|(name, kind)| json!([name.escape_ascii().to_string(), format!("{kind:?}")]))
            .collect::<Vec<_>>(),
    })
}

fn tls_json(facts: Option<TlsFacts>) -> Value {
    facts.map_or(Value::Null, |facts| {
        json!({
            "version": facts.version.map(|version| format!("{version:?}")),
            "cipher": facts.cipher.map(|cipher| format!("{cipher:?}")),
            "handshake": facts.handshake.map(|kind| format!("{kind:?}")),
        })
    })
}

fn limits(wall: Duration) -> SliceLimits {
    SliceLimits {
        connect: std::time::Duration::from_secs(5),
        handshake_input_bytes: 8 * 1024 * 1024,
        logical_requests: 8,
        physical_attempts: 8,
        batches: 4_096,
        entries: 2_000_000,
        source_bytes: 1 << 30,
        retained_bytes: 16 * 1024 * 1024,
        wall,
    }
}

struct Target {
    host: String,
    port: u16,
    mode: FtpsMode,
    trust: FtpsTrust,
    tls_name: String,
    passive: PassivePolicy,
    tls: TlsProfile,
    /// WP11b: receives the leaf verifier's decisions.
    reporter: Option<Arc<dyn FtpsCertificateReporter>>,
    /// WP11b: the Mounted Root Check's Driver (MLST before MLSD).
    mlst: bool,
    /// WP13-M only; existing matrix/layout targets remain None.
    production_policy: Option<crate::workspace_browser::policy::Policy>,
}

/// Every leaf decision of one harness operation (WP11b certificate seam).
#[derive(Default)]
struct Recorder(std::sync::Mutex<Vec<(ObservedCertificate, CertificateDecision)>>);

impl FtpsCertificateReporter for Recorder {
    fn report_certificate(&self, observed: &ObservedCertificate, decision: CertificateDecision) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((observed.clone(), decision));
    }
}

impl Recorder {
    /// Decisions and the observed certificates' facts, never the DER.
    fn json(&self, pin: &[u8; 32]) -> Value {
        let reports = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Value::Array(
            reports
                .iter()
                .map(|(observed, decision)| {
                    json!({
                        "decision": format!("{decision:?}"),
                        "sha256_is_the_server_leaf": &observed.sha256 == pin,
                        "subject": observed.facts.subject,
                        "issuer": observed.facts.issuer,
                        "alternative_names": observed.facts.alternative_names,
                        "unshown_alternative_names": observed.facts.unshown_alternative_names,
                        "not_before": observed.facts.not_before,
                        "not_after": observed.facts.not_after,
                    })
                })
                .collect(),
        )
    }
}

impl Target {
    fn new(context: &Context, host: &str, port: u16, mode: FtpsMode) -> Self {
        Self {
            host: host.to_string(),
            port,
            mode,
            trust: FtpsTrust::Roots(context.roots.clone()),
            tls_name: context.config.server_name.clone(),
            passive: PassivePolicy::EpsvThenPasv,
            tls: TlsProfile::default(),
            reporter: None,
            mlst: false,
            production_policy: None,
        }
    }

    fn endpoint(&self) -> FtpsEndpoint {
        let mut endpoint = FtpsEndpoint::new(&self.host, self.port, self.mode).expect("endpoint");
        endpoint.tls_name = ServerName::try_from(self.tls_name.clone()).expect("TLS name");
        endpoint
    }

    fn driver(&self, context: &Context) -> (FtpDriver<StaticCredentials>, Arc<dyn BrowserClock>) {
        let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
        let driver = FtpDriver::new(
            FtpDriverConfig {
                mlst_root_probe: self.mlst,
                endpoint: self.endpoint(),
                reporter: self.reporter.clone(),
                trust: self.trust.clone(),
                binding: binding(),
                capability_epoch: CapabilityEpoch(1),
                limits: if let Some(policy) = &self.production_policy {
                    FtpProtocolLimits::from_policy(policy).expect("production protocol")
                } else if self.mlst {
                    FtpProtocolLimits::prototype().for_mlst_probe()
                } else {
                    FtpProtocolLimits::prototype()
                },
                passive: self.passive,
                max_operations: 1,
                tls: self.tls,
            },
            StaticCredentials::new(&context.password),
            Arc::clone(&clock),
        )
        .expect("driver");
        (driver, clock)
    }
}

/// One formal operation: prepare → begin → next… → finish.
async fn listing(
    context: &Context,
    target: &Target,
    path: &[u8],
    stop_after_batches: Option<usize>,
    wall: Duration,
    keep_names: bool,
) -> (Value, Vec<(Vec<u8>, BrowserEntryKind)>) {
    listing_with_layout(
        context,
        target,
        path,
        stop_after_batches,
        wall,
        keep_names,
        None,
    )
    .await
}

async fn listing_with_layout(
    context: &Context,
    target: &Target,
    path: &[u8],
    stop_after_batches: Option<usize>,
    wall: Duration,
    keep_names: bool,
    mut layout: Option<crate::workspace_browser::projection::Projection>,
) -> (Value, Vec<(Vec<u8>, BrowserEntryKind)>) {
    let (driver, clock) = target.driver(context);
    let authority = TestAuthority::new(Arc::clone(&clock));
    let epoch_before = driver.capability_epoch();
    let mut request = preparation(
        1,
        path,
        epoch_before,
        target
            .production_policy
            .as_ref()
            .map_or_else(|| limits(wall), |p| p.slice),
    );
    if let Some(policy) = &target.production_policy {
        request.cleanup = policy.cleanup;
    }
    let started = Instant::now();
    let stop = driver.new_stop_handle(request.id);
    let prepared = match driver.prepare(request, stop.clone()).await {
        Ok(prepared) => prepared,
        Err(failure) => {
            return (
                json!({ "prepare_refused": format!("{:?}", failure.failure) }),
                Vec::new(),
            );
        }
    };
    let operation = driver.begin(
        prepared.into_operation().expect("operation"),
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
        stop.clone(),
        authority.clone(),
    );
    let mut operation = match operation {
        Ok(operation) => operation,
        Err(failure) => {
            return (
                json!({ "begin_refused": format!("{:?}", failure.failure) }),
                Vec::new(),
            );
        }
    };
    let diagnostics = operation.diagnostics();
    let mut names = Vec::new();
    let mut entries = 0u64;
    let mut batches = 0usize;
    let mut first_batch_ms = None;
    let (terminal, reason) = loop {
        match operation
            .next(demand(if target.production_policy.is_some() {
                500
            } else {
                1_024
            }))
            .await
        {
            DriverStep::Batch(batch) => {
                batches += 1;
                entries += batch.entries.len() as u64;
                if let Some(projection) = &mut layout {
                    for entry in &batch.entries {
                        projection
                            .apply(
                                entry.clone(),
                                batch.evidence.clone(),
                                None,
                                batch.evidence.interval.end,
                            )
                            .expect("layout projection");
                    }
                }
                first_batch_ms.get_or_insert(started.elapsed().as_secs_f64() * 1e3);
                if keep_names && names.len() < 10_000 {
                    names.extend(
                        batch
                            .entries
                            .iter()
                            .map(|entry| (entry.key.name.bytes().to_vec(), entry.kind)),
                    );
                }
                if stop_after_batches == Some(batches) {
                    stop.request_stop(StopReason::Cancelled);
                }
            }
            DriverStep::End(end) => {
                break (
                    json!({
                        "kind": "End",
                        "signal": format!("{:?}", end.signal),
                        "legal_protocol_end": end.legal_protocol_end,
                        "basis": format!("{:?}", end.basis),
                        "completed_basis": format!("{:?}", end.completed_basis()),
                        "omissions": format!("{:?}", end.omissions),
                        "interval_ms": end.interval.end.0.saturating_sub(end.interval.start.0),
                    }),
                    FinishReason::End,
                );
            }
            DriverStep::Failed(failure) => {
                break (
                    json!({
                        "kind": "Failed",
                        "code": format!("{:?}", failure.code),
                        "axis": format!("{:?}", failure.limiting_axis),
                        "recovery": format!("{:?}", failure.code.recovery()),
                    }),
                    FinishReason::Failed(failure),
                );
            }
            DriverStep::Stopped => {
                break (
                    json!({ "kind": "Stopped" }),
                    FinishReason::Stopped(StopReason::Cancelled),
                );
            }
            DriverStep::Directory(_)
            | DriverStep::Capability(_)
            | DriverStep::Probe { .. }
            | DriverStep::ProbesFinished { .. } => {
                break (
                    json!({ "kind": "unexpected probe step" }),
                    FinishReason::End,
                );
            }
        }
    };
    let elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
    let finish_started = Instant::now();
    let settlement = operation.finish(reason).await.settlement;
    let finish_ms = finish_started.elapsed().as_secs_f64() * 1e3;
    let facts = diagnostics.lock().expect("facts").clone();
    let traits = driver
        .source_traits(&super::tests::directory_binding(path))
        .ok();
    let cost = settlement.facts.cost;
    let transfer = facts.transfer;
    let remaining = match &settlement.remaining {
        _ if target.production_policy.is_none() => Value::Null,
        Some(owner) => {
            let started = Instant::now();
            while owner.live_resources() != LiveResources::default()
                && started.elapsed() < Duration::from_secs(15)
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let live = owner.live_resources();
            json!({ "bytes": live.bytes, "sockets": live.sockets, "tasks": live.tasks, "permits": live.permits,
                "actual_exit_wait_ms": started.elapsed().as_secs_f64() * 1000.0 })
        }
        None => Value::Null,
    };
    let summary = json!({
        "terminal": terminal,
        "remaining_after_actual_exit_wait": remaining,
        "layout_hint": layout.as_ref().and_then(|projection| projection.layout.hint()),
        "entries": entries,
        "batches": batches,
        "elapsed_ms": elapsed_ms,
        "first_batch_ms": first_batch_ms,
        "finish_ms": finish_ms,
        "failure_detail": facts.failure.map(|failure| format!("{failure:?}")),
        "establish": format!("{:?}", facts.establish),
        "control": {
            "greeting": facts.control.greeting,
            "auth_tls": facts.control.auth_tls,
            "login": facts.control.login,
            "tls": tls_json(Some(facts.control.control_tls)),
            "feat": format!("{:?}", facts.control.feat),
        },
        "transfer": {
            "passive": format!("{:?}", transfer.passive),
            "preliminary": transfer.preliminary,
            "data_tls": tls_json(transfer.data_tls),
            "tls_before_preliminary": transfer.tls_before_preliminary,
            "data_end": format!("{:?}", transfer.data_end),
            "completion": transfer.completion,
            "data_bytes": transfer.data_bytes,
        },
        "legal_end": format!("{:?}", facts.legal_end),
        "counters": format!("{:?}", facts.counters),
        "max_batch_retained": facts.max_batch_retained,
        "cleanup": {
            "finish_reason": format!("{:?}", facts.cleanup.finish_reason),
            "control_phase": format!("{:?}", facts.cleanup.control_phase),
            "abort_replies": facts.cleanup.abort.abort_replies,
            "sentinel_replies": facts.cleanup.abort.sentinel_replies,
            "synced": facts.cleanup.abort.synced,
            "quit_reply": facts.cleanup.quit_reply,
            "retired_without_quit": facts.cleanup.retired_without_quit,
            "refused_actions": format!("{:?}", facts.cleanup.refused_actions),
            "resolver_quarantined": facts.cleanup.resolver_quarantined,
        },
        "settlement": {
            "resources": format!("{:?}", settlement.facts.resources),
            "live": format!("{:?}", settlement.facts.live),
            "enumeration_recorded": settlement.facts.enumeration.is_some(),
            "cost": {
                "authentications": cost.authentications,
                "logical_requests": cost.logical_requests,
                "physical_attempts": cost.physical_attempts,
                "source_bytes": cost.source_bytes,
                "decoded_bytes": cost.decoded_bytes,
                "entries": cost.entries,
                "read_ahead": cost.read_ahead,
                "cleanup_calls": cost.cleanup_calls,
                "cleanup_bytes": cost.cleanup_bytes,
            },
        },
        "root_probe": driver.root_probe().map(|probe| format!("{probe:?}")),
        "qualification": {
            "finding": driver.qualification_finding().map(|finding| format!("{finding:?}")),
            "epoch_before": epoch_before.0,
            "epoch_after": driver.capability_epoch().0,
            "enumeration": traits.map(|traits| format!("{:?}", traits.enumeration)),
        },
        "permits_available_after": driver.shared.permits.available_permits(),
    });
    (summary, names)
}

/// The internal transfer path with another verb, used only where the formal
/// Driver stops at NotQualified (vsftpd has no MLSD): it shows the same
/// control/data/TLS machinery interoperating with `require_ssl_reuse=YES`.
async fn raw_transfer(
    context: &Context,
    target: &Target,
    verb: &[u8],
    path: &[u8],
    stop_after_bytes: Option<u64>,
) -> Value {
    let clock = MonotonicBrowserClock::new();
    let stop = FtpStop::new(OperationId(1));
    let deadline = Tick(clock.now().0 + 120_000);
    let guard = Guard::operation(&stop, &clock, deadline);
    let limits = FtpProtocolLimits::prototype();
    let (base, leaf) =
        tls::base_config(&target.trust, target.tls, None).expect("TLS configuration");
    let config = tls::operation_config(&base, target.tls, leaf.as_ref());
    let mut record = EstablishRecord::default();
    let credentials = Some(FtpCredentials::new(
        b"spike".to_vec(),
        context.password.clone(),
    ));
    // Harness targets are IP literals; the Driver resolves host names itself.
    let address = std::net::SocketAddr::new(target.host.parse().expect("IP literal"), target.port);
    let started = Instant::now();
    let mut control = match ControlSession::establish(
        &target.endpoint(),
        &[address],
        config,
        credentials,
        &limits,
        u64::MAX,
        &guard,
        &mut record,
    )
    .await
    {
        Ok(control) => control,
        Err(error) => return json!({ "establish_error": format!("{error:?}") }),
    };
    let mut facts = super::transfer::TransferFacts::default();
    let command = ListingCommand {
        verb,
        path,
        passive: target.passive,
        incarnation: HandleIncarnation(1),
    };
    let mut transfer = match open_listing(
        &mut control,
        command,
        &limits,
        &guard,
        &mut facts,
        &mut None,
    )
    .await
    {
        Ok(transfer) => transfer,
        Err((error, phase)) => {
            return json!({
                "open_error": format!("{error:?}"),
                "phase": format!("{phase:?}"),
                "preliminary": facts.preliminary,
                "data_tls": tls_json(facts.data_tls),
            });
        }
    };
    let caps = WindowCaps {
        entries: 1_024,
        retained_bytes: 4 << 20,
        window_bytes: limits.window_bytes,
        total_entries: u64::MAX,
        total_data_bytes: u64::MAX,
    };
    let end = loop {
        if stop_after_bytes.is_some_and(|limit| transfer.data_bytes() >= limit) {
            break None;
        }
        match transfer.read_window(caps, &limits, &guard).await {
            Ok(window) => {
                if let WindowEnd::Ended(end) = window.end {
                    break Some(end);
                }
            }
            Err(error) => return json!({ "read_error": format!("{error:?}") }),
        }
    };
    let cleanup = Guard::cleanup(&clock, Tick(clock.now().0 + 10_000));
    // The same quote the Driver's fixture Slices use.
    let mut budget = CleanupBudget {
        calls: 8,
        bytes: 64 * 1024,
    };
    let mut out = json!({
        "command": String::from_utf8_lossy(verb),
        "establish": format!("{record:?}"),
        "control_tls": tls_json(Some(control.facts.control_tls)),
        "passive": format!("{:?}", transfer.facts.passive),
        "preliminary": transfer.facts.preliminary,
        "data_tls": tls_json(transfer.facts.data_tls),
        "data_bytes": transfer.data_bytes(),
    });
    match end {
        Some(end) => {
            transfer.close_after_end(&limits, &guard).await;
            let completion = control.read_reply(&guard, FtpStep::Completion).await;
            out["data_end"] = json!(format!("{end:?}"));
            match completion {
                Ok(reply) => {
                    out["completion"] = json!(reply.code);
                    out["classification"] = json!(format!("{:?}", evidence::classify(end, &reply)));
                    out["quit"] = json!(control.quit(&cleanup, &mut budget).await.0);
                }
                Err(error) => out["completion_error"] = json!(format!("{error:?}")),
            }
        }
        None => {
            out["discarded_read_ahead"] = json!(transfer.close_data());
            let settle = Instant::now();
            let mut abort = AbortFacts::default();
            let answered =
                super::transfer::send_abort(&mut control, &cleanup, &mut abort, &mut budget).await;
            let synced = answered
                && super::transfer::sentinel(&mut control, &cleanup, &mut abort, &mut budget).await;
            out["abort_replies"] = json!(abort.abort_replies);
            out["sentinel_replies"] = json!(abort.sentinel_replies);
            out["synced"] = json!(synced);
            out["settle_ms"] = json!(settle.elapsed().as_secs_f64() * 1e3);
            if synced {
                out["quit"] = json!(control.quit(&cleanup, &mut budget).await.0);
            } else {
                out["retired"] = json!(true);
            }
        }
    }
    out["elapsed_ms"] = json!(started.elapsed().as_secs_f64() * 1e3);
    out
}

const LOOPBACK: &str = "127.0.0.1";
const WALL: Duration = Duration::from_secs(120);

async fn server_matrix(context: &Context, server: &ServerEntry) -> Value {
    let explicit = Target::new(context, LOOPBACK, server.explicit, FtpsMode::Explicit);
    let mut out = json!({ "mlsd_expected": server.mlsd });
    let (small, names) = listing(context, &explicit, b"/small", None, WALL, true).await;
    out["small"] = small;
    out["small"]["manifest"] = compare(&context.config.small_manifest, &names);
    let mut tls12 = Target::new(context, LOOPBACK, server.explicit, FtpsMode::Explicit);
    tls12.tls = TlsProfile::for_test(true, true);
    out["small_tls12"] = listing(context, &tls12, b"/small", None, WALL, false)
        .await
        .0;
    let mut no_reuse = Target::new(context, LOOPBACK, server.explicit, FtpsMode::Explicit);
    no_reuse.tls = TlsProfile::for_test(false, false);
    out["small_without_session_resumption"] =
        listing(context, &no_reuse, b"/small", None, WALL, false)
            .await
            .0;
    if let Some(port) = server.implicit {
        let implicit = Target::new(context, LOOPBACK, port, FtpsMode::Implicit);
        out["implicit_small"] = listing(context, &implicit, b"/small", None, WALL, false)
            .await
            .0;
    }
    let mut pasv = Target::new(context, LOOPBACK, server.explicit, FtpsMode::Explicit);
    pasv.passive = PassivePolicy::PasvOnly;
    out["pasv_only_small"] = listing(context, &pasv, b"/small", None, WALL, false)
        .await
        .0;
    if let Some(path) = &context.config.skips_manifest {
        let (skips, names) = listing(context, &explicit, b"/skips", None, WALL, true).await;
        out["skips"] = skips;
        out["skips"]["manifest"] = compare(path, &names);
    }
    if server.mlsd {
        out["n100k"] = listing(context, &explicit, b"/n100k", None, WALL, false)
            .await
            .0;
        let mut cancels = Vec::new();
        for _ in 0..5 {
            let (run, _) = listing(context, &explicit, b"/n1m", Some(5), WALL, false).await;
            cancels.push(json!({
                "terminal": run["terminal"]["kind"],
                "entries_before_stop": run["entries"],
                "cleanup": run["cleanup"],
                "finish_ms": run["finish_ms"],
                "settlement": run["settlement"]["resources"],
                "permits_available_after": run["permits_available_after"],
            }));
        }
        out["cancel_after_five_batches_n1m"] = json!(cancels);
    } else {
        // The formal Driver stops at NotQualified; the same internal
        // transfer path shows the data channel against require_ssl_reuse.
        out["raw_list_small"] = raw_transfer(context, &explicit, b"LIST", b"/small", None).await;
        out["raw_list_small_without_session_resumption"] =
            raw_transfer(context, &no_reuse, b"LIST", b"/small", None).await;
        let mut cancels = Vec::new();
        for _ in 0..5 {
            cancels
                .push(raw_transfer(context, &explicit, b"LIST", b"/n100k", Some(512 * 1024)).await);
        }
        out["raw_list_cancel_after_512k"] = json!(cancels);
    }
    if let Some(host) = &context.config.relay_host {
        let mut relay = json!({});
        let mut cases = vec![("explicit", server.explicit, FtpsMode::Explicit, false)];
        cases.push(("explicit_tls12", server.explicit, FtpsMode::Explicit, true));
        if let Some(port) = server.implicit {
            cases.push(("implicit", port, FtpsMode::Implicit, false));
        }
        for (label, port, mode, tls12_only) in cases {
            let mut target = Target::new(context, host, port, mode);
            target.tls = TlsProfile::for_test(tls12_only, true);
            relay[label] = if server.mlsd {
                listing(context, &target, b"/small", None, WALL, false)
                    .await
                    .0
            } else {
                raw_transfer(context, &target, b"LIST", b"/small", None).await
            };
        }
        out["relay_fin_without_close_notify"] = relay;
    }
    out
}

async fn trust_matrix(context: &Context, server: &ServerEntry) -> Value {
    let mut out = json!({ "server": server.name });
    let cases = [
        (
            "unrelated_ca",
            FtpsTrust::Roots(context.other_roots.clone()),
            None,
        ),
        (
            "wrong_host_name",
            FtpsTrust::Roots(context.roots.clone()),
            Some("not-the-server.test"),
        ),
        ("wrong_pin", FtpsTrust::PinnedLeafSha256([0x5a; 32]), None),
        (
            "pinned_leaf",
            FtpsTrust::PinnedLeafSha256(context.pin),
            None,
        ),
    ];
    for (label, trust, name) in cases {
        let mut target = Target::new(context, LOOPBACK, server.explicit, FtpsMode::Explicit);
        target.trust = trust;
        if let Some(name) = name {
            target.tls_name = name.to_string();
        }
        out[label] = listing(context, &target, b"/small", None, WALL, false)
            .await
            .0;
    }
    // WP11b: the certificate seam against a real server. First contact
    // (unpinned) and a pin of another certificate (what a rotation or
    // renewal looks like to the Driver) stop before USER/PASS and report the
    // server's actual leaf with its facts; the exact pin reports a match.
    let reported = [
        ("first_contact_unpinned", FtpsTrust::Unpinned),
        (
            "rotated_certificate_changed",
            FtpsTrust::PinnedLeafSha256([0x5a; 32]),
        ),
        (
            "pinned_leaf_matched",
            FtpsTrust::PinnedLeafSha256(context.pin),
        ),
    ];
    for (label, trust) in reported {
        for (mode, port) in [
            ("explicit", Some(server.explicit)),
            ("implicit", server.implicit),
        ] {
            let Some(port) = port else { continue };
            let recorder = Arc::new(Recorder::default());
            let mode_value = if mode == "explicit" {
                FtpsMode::Explicit
            } else {
                FtpsMode::Implicit
            };
            let mut target = Target::new(context, LOOPBACK, port, mode_value);
            target.trust = trust.clone();
            target.reporter = Some(recorder.clone());
            let mut result = listing(context, &target, b"/small", None, WALL, false)
                .await
                .0;
            result["reported"] = recorder.json(&context.pin);
            out[format!("{label}_{mode}")] = result;
        }
    }
    out
}

#[tokio::test]
#[ignore = "needs the WP11a container cohort; run spikes/storage-browser-ftp/run.sh"]
async fn container_matrix() {
    let Some((context, out)) = load() else {
        eprintln!("skipped: PRISENA_FTP_HARNESS_CONFIG/OUT not set");
        return;
    };
    let sockets_before = open_sockets();
    let started = Instant::now();
    let mut servers = json!({});
    for server in &context.config.servers {
        eprintln!("formal driver matrix: {}", server.name);
        servers[&server.name] = server_matrix(&context, server).await;
    }
    let trust = match context.config.servers.iter().find(|server| server.mlsd) {
        Some(server) => trust_matrix(&context, server).await,
        None => Value::Null,
    };
    let mut seam = json!({});
    let mut mlst = json!({});
    for server in &context.config.servers {
        eprintln!("certificate seam and MLST: {}", server.name);
        seam_matrix(&context, server, &mut seam).await;
        mlst[&server.name] = mlst_matrix(&context, server).await;
    }
    let refused = match context
        .config
        .servers
        .iter()
        .find_map(|server| server.plain)
    {
        Some(port) => {
            let target = Target::new(&context, LOOPBACK, port, FtpsMode::Explicit);
            listing(&context, &target, b"/small", None, WALL, false)
                .await
                .0
        }
        None => Value::Null,
    };
    tokio::time::sleep(Duration::from_millis(500)).await;
    let report = json!({
        "driver": "prisena-core workspace_browser::driver::ftp (formal)",
        "servers": servers,
        "trust": trust,
        "certificate_seam": seam,
        "mlst_root_probe": mlst,
        "auth_tls_refused_by_tls_disabled_listener": refused,
        "client_sockets": { "before": sockets_before, "after": open_sockets() },
        "wall_seconds": started.elapsed().as_secs_f64(),
        "relay_host": context.config.relay_host,
    });
    std::fs::write(out, serde_json::to_vec_pretty(&report).expect("json")).expect("write report");
}

#[tokio::test]
#[ignore = "needs the WP11a container cohort; run spikes/storage-browser-ftp/run.sh"]
async fn container_perf_pass() {
    let Some((context, out)) = load() else {
        eprintln!("skipped: PRISENA_FTP_HARNESS_CONFIG/OUT not set");
        return;
    };
    let server_name = std::env::var("PRISENA_FTP_HARNESS_SERVER").expect("server");
    let path = std::env::var("PRISENA_FTP_HARNESS_PATH").expect("path");
    let server = context
        .config
        .servers
        .iter()
        .find(|server| server.name == server_name)
        .expect("configured server")
        .clone();
    let sockets_before = open_sockets();
    let mode = std::env::var("PRISENA_FTP_HARNESS_PERF_MODE").unwrap_or_else(|_| "complete".into());
    assert!(matches!(mode.as_str(), "complete" | "production-slice"));
    let mut target = Target::new(&context, LOOPBACK, server.explicit, FtpsMode::Explicit);
    if mode == "production-slice" {
        target.production_policy = Some(
            crate::workspace_browser::policy::Policy::resolve(
                &crate::workspace_browser::contract::BrowserPolicy::proposed_v1(
                    crate::workspace_browser::contract::PolicyEpoch(1),
                ),
            )
            .unwrap(),
        );
    }
    let (mut run, _) = listing(
        &context,
        &target,
        path.as_bytes(),
        None,
        Duration::from_secs(300),
        false,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    run["mode"] = json!(mode);
    run["evidence_scope"] = json!(if target.production_policy.is_some() {
        "production Slice/protocol/cleanup bounds; TestAuthority, no application scheduler/class rate or resident projection"
    } else {
        "widened complete Driver traversal; no production Slice or application scheduler"
    });
    run["production_slice"] = target.production_policy.as_ref().map(|p| json!({
        "wall_ms": p.slice.wall.as_millis(), "entries": p.slice.entries, "batches": p.slice.batches,
        "logical_requests": p.slice.logical_requests, "physical_attempts": p.slice.physical_attempts,
        "source_bytes": p.slice.source_bytes, "retained_bytes": p.slice.retained_bytes,
        "batch_rows": 500, "cleanup_calls": p.cleanup.calls, "cleanup_bytes": p.cleanup.bytes,
        "cleanup_grace_ms": p.cleanup.grace.as_millis() })).unwrap_or(Value::Null);
    run["server"] = json!(server_name);
    run["path"] = json!(path);
    run["client_sockets_before"] = json!(sockets_before);
    run["client_sockets_after"] = json!(open_sockets());
    run["profile"] = json!(if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    });
    std::fs::write(out, serde_json::to_vec_pretty(&run).expect("json")).expect("write result");
    if let Some(policy) = &target.production_policy {
        assert!(
            run["terminal"]["kind"] == "End"
                || (run["terminal"]["kind"] == "Failed"
                    && matches!(
                        run["terminal"]["code"].as_str(),
                        Some("Limit" | "OperationExpired")
                    )),
            "production Slice must report a typed bound or end: {}",
            run["terminal"]
        );
        assert!(
            run["entries"]
                .as_u64()
                .is_some_and(|n| n <= policy.slice.entries)
        );
        assert!(
            run["batches"]
                .as_u64()
                .is_some_and(|n| n <= policy.slice.batches)
        );
        assert_eq!(run["permits_available_after"], 1);
        assert!(
            run["remaining_after_actual_exit_wait"].is_null()
                || ["bytes", "sockets", "tasks", "permits"]
                    .iter()
                    .all(|key| run["remaining_after_actual_exit_wait"][*key] == 0),
            "actual retained owners must exit"
        );
    }
}

/// WP11b review fixes: the certificate seam against every server and TLS
/// mode of the cohort (the reviewers' matrix, now part of the formal run):
/// first contact, the exact pin, and the exact pin without resumption (every
/// data connection then performs a full handshake that the data role of the
/// verifier decides silently), on TLS 1.3 and 1.2. Only control connections
/// may appear in `reported`.
async fn seam_matrix(context: &Context, server: &ServerEntry, out: &mut Value) {
    let mut modes = vec![("explicit", server.explicit, FtpsMode::Explicit)];
    if let Some(port) = server.implicit {
        modes.push(("implicit", port, FtpsMode::Implicit));
    }
    for (mode_label, port, mode) in modes {
        let mut cases = json!({});
        for (label, trust, tls) in [
            (
                "first_contact_unpinned",
                FtpsTrust::Unpinned,
                TlsProfile::default(),
            ),
            (
                "pinned_leaf",
                FtpsTrust::PinnedLeafSha256(context.pin),
                TlsProfile::default(),
            ),
            (
                "pinned_leaf_without_resumption",
                FtpsTrust::PinnedLeafSha256(context.pin),
                TlsProfile::for_test(false, false),
            ),
            (
                "pinned_leaf_tls12_without_resumption",
                FtpsTrust::PinnedLeafSha256(context.pin),
                TlsProfile::for_test(true, false),
            ),
        ] {
            let recorder = Arc::new(Recorder::default());
            let mut target = Target::new(context, LOOPBACK, port, mode);
            target.trust = trust;
            target.tls = tls;
            target.reporter = Some(recorder.clone());
            let mut result = listing(context, &target, b"/small", None, WALL, false)
                .await
                .0;
            result["reported"] = recorder.json(&context.pin);
            cases[label] = result;
        }
        out[format!("{}_{mode_label}", server.name)] = cases;
    }
}

/// WP11b review ruling on deviation 4: the Mounted Root Check's MLST probe
/// against real servers — a directory, a file, a symbolic link to a
/// directory, a missing path, a child of a directory the user cannot search
/// (MLST 550) and a directory it cannot read (typed, then MLSD 550). A
/// server without MLST/MLSD (vsftpd) stays not qualified.
async fn mlst_matrix(context: &Context, server: &ServerEntry) -> Value {
    let paths: &[(&str, &[u8])] = if server.mlsd {
        &[
            ("directory", b"/small/subdir"),
            ("file", b"/small/regular.parquet"),
            ("symlink_to_directory", b"/small/link-to-subdir"),
            ("missing", b"/nope"),
            ("no_permission", b"/locked/child.txt"),
            ("unreadable_directory", b"/locked"),
        ]
    } else {
        &[("directory", b"/small/subdir")]
    };
    let mut out = json!({});
    for (label, path) in paths {
        let mut target = Target::new(context, LOOPBACK, server.explicit, FtpsMode::Explicit);
        target.trust = FtpsTrust::PinnedLeafSha256(context.pin);
        target.mlst = true;
        let result = listing(context, &target, path, None, WALL, false).await.0;
        out[*label] = json!({
            "terminal": result["terminal"],
            "failure_detail": result["failure_detail"],
            "root_probe": result["root_probe"],
            "entries": result["entries"],
            "preliminary": result["transfer"]["preliminary"],
            "finding": result["qualification"]["finding"],
            "feat": result["control"]["feat"],
        });
    }
    out
}

/// One operation against one server, for checking what the server's own
/// logs record for it (LOCAL_ACCEPTANCE FTPS step 3, measured by the WP11b
/// review). Env: PRISENA_FTP_HARNESS_SERVER, PRISENA_FTP_SINGLE_MODE
/// (explicit|implicit), PRISENA_FTP_SINGLE_TRUST (unpinned|pinned).
#[tokio::test]
#[ignore = "needs the WP11a container cohort (harness/run.py up)"]
async fn container_single_operation() {
    let Some((context, out)) = load() else {
        eprintln!("skipped: PRISENA_FTP_HARNESS_CONFIG/OUT not set");
        return;
    };
    let server_name = std::env::var("PRISENA_FTP_HARNESS_SERVER").expect("server");
    let server = context
        .config
        .servers
        .iter()
        .find(|server| server.name == server_name)
        .expect("configured server")
        .clone();
    let (port, mode) = match std::env::var("PRISENA_FTP_SINGLE_MODE").as_deref() {
        Ok("implicit") => (server.implicit.expect("implicit port"), FtpsMode::Implicit),
        _ => (server.explicit, FtpsMode::Explicit),
    };
    let recorder = Arc::new(Recorder::default());
    let mut target = Target::new(&context, LOOPBACK, port, mode);
    target.trust = match std::env::var("PRISENA_FTP_SINGLE_TRUST").as_deref() {
        Ok("pinned") => FtpsTrust::PinnedLeafSha256(context.pin),
        _ => FtpsTrust::Unpinned,
    };
    target.reporter = Some(recorder.clone());
    let mut result = listing(&context, &target, b"/skips", None, WALL, false)
        .await
        .0;
    result["reported"] = recorder.json(&context.pin);
    std::fs::write(out, serde_json::to_vec_pretty(&result).expect("json")).expect("write result");
}

#[test]
fn harness_helpers_parse_manifests_and_hex() {
    assert_eq!(hex(b"\x00\xff"), "00ff");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manifest");
    std::fs::write(&path, "612e747874 file\n7375 dir\nzz bad\n").unwrap();
    let parsed = manifest(&path);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0], (b"a.txt".to_vec(), "file".to_string()));
    let comparison = compare(&path, &[(b"a.txt".to_vec(), BrowserEntryKind::File)]);
    assert_eq!(comparison["missing_from_listing"], json!(["su (dir)"]));
}

/// WP12c exercises the capture seam, not NamespaceDriver or the application.
/// This module keeps CaptureTransport out of the listing harness's method
/// resolution (the Driver intentionally implements both separate traits).
mod capture_cases {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::captured_copy::tests_support::{Harness, test_limits};
    use crate::captured_copy::{
        CaptureDetail, CaptureFailureCode, CaptureRequest, CaptureTarget, LengthBasis,
        ObservedField,
    };
    use crate::workspace_browser::contract::{CleanupAction, CleanupLimits};
    use crate::workspace_browser::driver::ftp::retrieve::CaptureCleanupFacts;
    use crate::workspace_browser::driver::ftp::retrieve_tests;

    const FIXTURE_BYTES: usize = 1024 * 1024;

    #[derive(Clone, Copy, Eq, PartialEq)]
    enum Scenario {
        Ok,
        Change,
        Cancel,
    }

    fn canceled_capture_passes(
        code: CaptureFailureCode,
        cost: WorkCost,
        limits: CleanupLimits,
        facts: &CaptureCleanupFacts,
    ) -> bool {
        // Cancellation is not transfer completion. A control connection
        // that no longer yields replies must be retired, not made to send
        // three commands. Still require bounded spending and each protocol
        // step unless the authority refused it or its stream actually failed.
        if code != CaptureFailureCode::Canceled
            || cost.cleanup_calls > limits.calls
            || cost.cleanup_bytes > limits.bytes
            || !facts.data_closed_before_control
            || !facts.control_retired
            || facts.phase != Some(super::super::transfer::ControlPhase::TransferOpen)
        {
            return false;
        }
        if !facts.abort_attempted {
            return facts
                .refused_actions
                .contains(&CleanupAction::AbortOwnedTransfer)
                && !facts.sentinel_attempted
                && !facts.quit_attempted;
        }
        if !facts.abort_answered {
            return facts.abort.abort_failure.is_some()
                && !facts.sentinel_attempted
                && !facts.quit_attempted;
        }
        if !facts.sentinel_attempted {
            return facts
                .refused_actions
                .contains(&CleanupAction::ConsumeFinalControlReply)
                && !facts.quit_attempted;
        }
        if !facts.abort.synced {
            return facts.abort.sentinel_failure.is_some() && !facts.quit_attempted;
        }
        facts.quit_attempted
            || facts
                .refused_actions
                .contains(&CleanupAction::CloseOwnedChannel)
    }

    fn cleanup_json(facts: &CaptureCleanupFacts) -> Value {
        json!({
            "phase": facts.phase.map(|phase| format!("{phase:?}")),
            "data_closed_before_control": facts.data_closed_before_control,
            "abort_attempted": facts.abort_attempted,
            "abort_sent": facts.abort.abort_sent,
            "abort_answered": facts.abort_answered,
            "abort_replies": facts.abort.abort_replies,
            "abort_failure": facts.abort.abort_failure.map(|error| format!("{error:?}")),
            "sentinel_attempted": facts.sentinel_attempted,
            "noop_sent": facts.abort.noop_sent,
            "sentinel_replies": facts.abort.sentinel_replies,
            "sentinel_failure": facts.abort.sentinel_failure.map(|error| format!("{error:?}")),
            "synced": facts.abort.synced,
            "quit_attempted": facts.quit_attempted,
            "quit_reply": facts.quit_reply,
            "control_retired": facts.control_retired,
            "refused_actions": facts.refused_actions.iter().map(|action| format!("{action:?}")).collect::<Vec<_>>(),
            "control_received_bytes": facts.control_received_bytes,
            "control_sent_bytes": facts.control_sent_bytes,
        })
    }

    fn closed_control_witness() -> CaptureCleanupFacts {
        CaptureCleanupFacts {
            phase: Some(super::super::transfer::ControlPhase::TransferOpen),
            data_closed_before_control: true,
            control_retired: true,
            abort_attempted: true,
            abort: AbortFacts {
                abort_sent: true,
                abort_failure: Some(FtpError::new(
                    BrowserErrorCode::EndpointUnavailable,
                    FtpDetail::ControlClosed(FtpStep::Abort),
                )),
                ..AbortFacts::default()
            },
            ..CaptureCleanupFacts::default()
        }
    }

    #[test]
    fn recorded_proftpd_cancel_is_not_rejected_for_one_cleanup_call() {
        // Sanitized replay of proftpd:capture-cancel from wp12c-review.json.
        // The old report has no reply trace. Pair its aggregate with a
        // compatible closed-control witness, verified independently over
        // real TLS in the fake-server test below, not a claimed real trace.
        assert!(canceled_capture_passes(
            CaptureFailureCode::Canceled,
            WorkCost {
                cleanup_calls: 1,
                cleanup_bytes: 52,
                ..WorkCost::default()
            },
            test_limits().cleanup,
            &closed_control_witness()
        ));
    }

    #[test]
    fn cancel_criterion_keeps_budget_retirement_and_protocol_guards() {
        let cost = WorkCost {
            cleanup_calls: 1,
            cleanup_bytes: 52,
            ..WorkCost::default()
        };
        let limits = test_limits().cleanup;
        let facts = closed_control_witness();
        assert!(!canceled_capture_passes(
            CaptureFailureCode::Incomplete,
            cost,
            limits,
            &facts
        ));
        assert!(!canceled_capture_passes(
            CaptureFailureCode::Canceled,
            WorkCost {
                cleanup_calls: limits.calls + 1,
                ..cost
            },
            limits,
            &facts
        ));
        assert!(!canceled_capture_passes(
            CaptureFailureCode::Canceled,
            WorkCost {
                cleanup_bytes: limits.bytes + 1,
                ..cost
            },
            limits,
            &facts
        ));
        for (closed, retired, attempted) in [
            (false, true, true),
            (true, false, true),
            (true, true, false),
        ] {
            let invalid = CaptureCleanupFacts {
                data_closed_before_control: closed,
                control_retired: retired,
                abort_attempted: attempted,
                ..facts.clone()
            };
            assert!(!canceled_capture_passes(
                CaptureFailureCode::Canceled,
                cost,
                limits,
                &invalid
            ));
        }
        let skipped_sentinel = CaptureCleanupFacts {
            abort_answered: true,
            ..facts
        };
        assert!(!canceled_capture_passes(
            CaptureFailureCode::Canceled,
            cost,
            limits,
            &skipped_sentinel
        ));
    }

    #[tokio::test]
    async fn cancel_criterion_replays_tls_close_and_proftpd_browsing_reply_order() {
        for close in [true, false] {
            let server = super::super::fake_server::start(super::super::fake_server::Script {
                slow: true,
                body: vec![0; 512 * 1024],
                mlst_reply: retrieve_tests::mlst(b"type=file;size=524288;modify=20261029101112;"),
                size_reply: b"213 524288\r\n".to_vec(),
                feat_reply: b"211-Features\r\n MLST\r\n SIZE\r\n211 End\r\n".to_vec(),
                close_control_after_abort: close,
                abort_replies: if close {
                    b""
                } else {
                    b"226 abort accepted\r\n426 transfer failed\r\n"
                },
                ..super::super::fake_server::Script::default()
            })
            .await;
            let endpoint =
                FtpsEndpoint::new("127.0.0.1", server.addr.port(), FtpsMode::Explicit).unwrap();
            let request = retrieve_tests::request(&endpoint, test_limits());
            let driver = Arc::new(retrieve_tests::driver(
                endpoint,
                FtpsTrust::PinnedLeafSha256(tls::sha256(server.pki.leaf.as_ref())),
                &request,
                super::super::fake_server::PASSWORD,
                TlsProfile::default(),
            ));
            let transport = retrieve_tests::capture_transport(Arc::clone(&driver)).await;
            let diagnostics = transport.cleanup_diagnostics();
            let h = Harness::new(&transport, request);
            let stop = h.control.clone();
            h.progress.on_report(move |progress| {
                if progress.copied > 0 {
                    stop.request_stop(StopReason::Cancelled);
                }
            });
            let outcome = h.run(&transport).await;
            let facts = diagnostics.lock().unwrap().clone();
            let error = outcome.result.unwrap_err();
            assert!(canceled_capture_passes(
                error.code(),
                outcome.settlement.cost,
                h.request.limits().cleanup,
                &facts
            ));
            assert_eq!(outcome.settlement.live(), LiveResources::default());
            assert!(!outcome.settlement.faults.any());
            assert_eq!(driver.shared.permits.available_permits(), 2);
            assert!(server.wait_idle().await);
            if close {
                assert_eq!(outcome.settlement.cost.cleanup_calls, 1);
                assert_eq!(outcome.settlement.cost.cleanup_bytes, 52);
                assert_eq!(cleanup_json(&facts)["abort_replies"], json!([]));
            } else {
                assert_eq!(outcome.settlement.cost.cleanup_calls, 3);
                assert_eq!(cleanup_json(&facts)["abort_replies"], json!([226]));
                assert_eq!(cleanup_json(&facts)["sentinel_replies"], json!([426, 200]));
                assert_eq!(facts.quit_reply, Some(221));
            }
        }
    }

    async fn mutate(helper: PathBuf, action: &'static str) -> bool {
        tokio::task::spawn_blocking(move || {
            std::process::Command::new("sh")
                .arg(helper)
                .arg(action)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        })
        .await
        .unwrap_or(false)
    }

    async fn capture_case(
        context: &Context,
        server: &ServerEntry,
        scenario: Scenario,
        tls12: bool,
    ) -> Value {
        let target = Target::new(context, LOOPBACK, server.explicit, FtpsMode::Explicit);
        let endpoint = target.endpoint();
        let seed = retrieve_tests::request(&endpoint, test_limits());
        let name: &[u8] = match scenario {
            Scenario::Ok => b"ok.bin",
            Scenario::Change => b"change.bin",
            Scenario::Cancel => b"cancel.bin",
        };
        let request = CaptureRequest::new(
            seed.id(),
            seed.protocol(),
            seed.binding().clone(),
            "capture-harness".into(),
            CaptureTarget::new(b"/capture", name).expect("fixture target"),
            None,
            *seed.limits(),
        )
        .expect("request");
        let driver = Arc::new(retrieve_tests::driver(
            endpoint,
            FtpsTrust::PinnedLeafSha256(context.pin),
            &request,
            &context.password,
            TlsProfile::for_test(tls12, true),
        ));
        let permits_before = driver.shared.permits.available_permits();
        let mut transport = retrieve_tests::capture_transport(Arc::clone(&driver)).await;
        let diagnostics = transport.cleanup_diagnostics();
        let h = Harness::new(&transport, request);
        let changed = Arc::new(AtomicBool::new(false));
        let helper_ok = Arc::new(AtomicBool::new(true));
        let mut reset = true;
        let finished = Arc::new(tokio::sync::Notify::new());
        let mut mutator = None;
        if scenario == Scenario::Change {
            let helper = context
                .config
                .capture_change_helper
                .clone()
                .expect("capture_change_helper (run up again)");
            reset = mutate(helper.clone(), "reset").await;
            let changed = Arc::clone(&changed);
            let helper_ok = Arc::clone(&helper_ok);
            let ready = Arc::new(tokio::sync::Notify::new());
            let trigger = Arc::clone(&ready);
            h.progress.on_report(move |progress| {
                if progress.copied > 0 {
                    trigger.notify_one();
                }
            });
            let (gate, receiver) = tokio::sync::oneshot::channel();
            transport = transport.with_final_observation_gate(receiver);
            let finished = Arc::clone(&finished);
            mutator = Some(tokio::spawn(async move {
                tokio::select! {
                    () = ready.notified() => {},
                    () = finished.notified() => return,
                }
                let ok = mutate(helper, "change").await;
                changed.store(ok, Ordering::SeqCst);
                helper_ok.store(ok, Ordering::SeqCst);
                let _ = gate.send(());
            }));
        } else if scenario == Scenario::Cancel {
            let stop = h.control.clone();
            h.progress.on_report(move |progress| {
                if progress.copied > 0 {
                    stop.request_stop(StopReason::Cancelled);
                }
            });
        }
        let started = Instant::now();
        let outcome = h.run(&transport).await;
        drop(transport);
        let cleanup = diagnostics.lock().unwrap().clone();
        let permits_restored = driver.shared.permits.available_permits() == permits_before;
        finished.notify_one();
        if let Some(mutator) = mutator {
            reset &= mutator.await.is_ok();
        }
        if scenario == Scenario::Change {
            reset &= mutate(
                context
                    .config
                    .capture_change_helper
                    .as_ref()
                    .expect("helper")
                    .clone(),
                "reset",
            )
            .await;
        }
        let released = outcome.settlement.live() == LiveResources::default()
            && !outcome.settlement.faults.any();
        let attempts = h.attempts.used();
        let data_connections = h.authority.data_connections();
        let acquisitions = driver.credentials.acquisitions.load(Ordering::SeqCst);
        let mut out = json!({
            "attempts": attempts, "data_connections": data_connections, "acquisitions": acquisitions,
            "released": released, "elapsed_ms": started.elapsed().as_secs_f64() * 1e3,
            "cleanup_calls": outcome.settlement.cost.cleanup_calls,
            "cleanup_bytes": outcome.settlement.cost.cleanup_bytes,
            "cleanup": cleanup_json(&cleanup),
            "cleanup_call_limit": h.request.limits().cleanup.calls,
            "cleanup_byte_limit": h.request.limits().cleanup.bytes,
            "permits_restored": permits_restored,
            "source_bytes": outcome.settlement.cost.source_bytes,
            "decoded_bytes": outcome.settlement.cost.decoded_bytes,
            "fixture_mutated": changed.load(Ordering::SeqCst),
            "fixture_helper_ok": helper_ok.load(Ordering::SeqCst) && reset,
        });
        let expected_basis = if server.name == "pure-ftpd-no-size" {
            LengthBasis::StreamEnd
        } else {
            LengthBasis::Exact
        };
        let passed = match outcome.result {
            Ok(copy) => {
                let hash_matches = copy.content.sha256() == tls::sha256(&vec![0; FIXTURE_BYTES]);
                out["terminal"] = json!("completed");
                out["length"] = json!(copy.content.length());
                out["length_basis"] = json!(format!("{:?}", copy.witness.basis()));
                out["sha256_matches_fixture"] = json!(hash_matches);
                out["checks"] = json!(format!("{:?}", copy.witness.checks()));
                out["unique_check"] = json!(format!("{:?}", copy.witness.unique()));
                server.mlsd
                    && scenario == Scenario::Ok
                    && hash_matches
                    && copy.content.length() == FIXTURE_BYTES as u64
                    && copy.witness.basis() == expected_basis
            }
            Err(failure) => {
                out["terminal"] = json!(failure.code().as_str());
                if !server.mlsd {
                    data_connections == 0
                        && failure.detail()
                            == CaptureDetail::Transport {
                                step: "ftps.mlstUnavailable",
                                code: None,
                            }
                } else {
                    match scenario {
                        Scenario::Change => {
                            failure.code() == CaptureFailureCode::SourceChanged
                                && failure.detail()
                                    == CaptureDetail::Changed(ObservedField::Modified)
                        }
                        Scenario::Cancel => canceled_capture_passes(
                            failure.code(),
                            outcome.settlement.cost,
                            h.request.limits().cleanup,
                            &cleanup,
                        ),
                        Scenario::Ok => false,
                    }
                }
            }
        };
        out["pass"] = json!(
            passed
                && released
                && permits_restored
                && attempts == 1
                && acquisitions == 1
                && data_connections == u32::from(server.mlsd)
                && (scenario != Scenario::Change
                    || (changed.load(Ordering::SeqCst)
                        && helper_ok.load(Ordering::SeqCst)
                        && reset))
        );
        out
    }

    #[tokio::test]
    #[ignore = "WP12c container cohort; run harness/run.py capture (exclusive container slot)"]
    async fn container_capture_matrix() {
        let Some((context, path)) = load() else {
            return;
        };
        let mut cases = serde_json::Map::new();
        for server in context
            .config
            .capture_servers
            .as_ref()
            .unwrap_or(&context.config.servers)
        {
            for (label, scenario, tls12) in [
                ("capture-ok", Scenario::Ok, false),
                ("capture-ok-tls12", Scenario::Ok, true),
                ("capture-change", Scenario::Change, false),
                ("capture-cancel", Scenario::Cancel, false),
            ] {
                if !server.mlsd && label != "capture-ok" {
                    continue;
                }
                let label = if !server.mlsd {
                    "capture-not-qualified"
                } else if server.name == "pure-ftpd-no-size" && label == "capture-ok" {
                    "capture-no-size"
                } else {
                    label
                };
                eprintln!("WP12c: {} {label}", server.name);
                cases.insert(
                    format!("{}:{label}", server.name),
                    capture_case(&context, server, scenario, tls12).await,
                );
            }
        }
        let passed = !cases.is_empty() && cases.values().all(|case| case["pass"] == true);
        let report = json!({
            "evidence_class": "protocol-library proof; no application/native acceptance",
            "work_package": "WP12c", "pass": passed, "cases": cases,
        });
        std::fs::write(path, serde_json::to_vec_pretty(&report).expect("report"))
            .expect("write report");
        assert!(
            passed,
            "WP12c capture matrix failed; inspect driver-capture.json"
        );
    }
}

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
    let mut projection = Projection::new(
        super::tests::directory_binding(path),
        Policy::resolve(&fixture_policy()).unwrap(),
    );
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
            LayoutEvidence::test_rules(&rules, EndpointKind::Ftps, CapabilityEpoch(1));
    }
    projection
}

fn layout_counts(context: &Context, server: &ServerEntry) -> Value {
    let helper = context
        .config
        .layout_count_helper
        .as_ref()
        .expect("layout count helper");
    let output = std::process::Command::new("python3")
        .arg("-I")
        .arg(helper)
        .arg(&server.name)
        .output()
        .expect("layout server count helper");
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
async fn layout_settled_counts(context: &Context, server: &ServerEntry, before: &Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut previous = Value::Null;
    let mut stable = 0;
    loop {
        let current = layout_counts(context, server);
        let complete = current["quit"].as_u64().unwrap() > before["quit"].as_u64().unwrap()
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

#[tokio::test]
#[ignore = "WP14: harness/run.py layout-all; exclusive container slot"]
async fn container_layout() {
    let (context, out) = load().expect("WP14 harness configuration");
    let mut cases = Vec::new();
    let mut passed = true;
    for server in &context.config.servers {
        let target = Target::new(&context, LOOPBACK, server.explicit, FtpsMode::Explicit);
        if !server.mlsd {
            let (result, names) = listing_with_layout(
                &context,
                &target,
                b"/t",
                None,
                WALL,
                true,
                Some(layout_projection(b"/t", true)),
            )
            .await;
            let ok = result["terminal"]["code"] == "UnsupportedPath"
                && result["qualification"]["finding"] == "MachineListingUnavailable"
                && names.is_empty()
                && result["layout_hint"].is_null();
            passed &= ok;
            cases.push(json!({"server":server.name,"pass":ok,"noMlsdNegative":result}));
            continue;
        }
        for path in ["/t", "/s", "/u", "/f"] {
            let mut modes = Vec::new();
            for enabled in [false, true] {
                let before = layout_counts(&context, server);
                let (result, names) = listing_with_layout(
                    &context,
                    &target,
                    path.as_bytes(),
                    None,
                    WALL,
                    true,
                    Some(layout_projection(path.as_bytes(), enabled)),
                )
                .await;
                assert_eq!(
                    result["cleanup"]["quit_reply"], 221,
                    "count boundary requires completed QUIT, not just an elapsed sleep"
                );
                let after = layout_settled_counts(&context, server, &before).await;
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
                let actual = result["layout_hint"]["formats"]
                    .as_array()
                    .map(|formats| {
                        formats
                            .iter()
                            .map(|format| format["formatId"].as_str().unwrap())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let expected = if enabled && path == "/t" {
                    vec!["delta", "hudi", "iceberg", "paimon"]
                } else {
                    vec![]
                };
                let expected_kind = match path {
                    "/s" => BrowserEntryKind::Symlink,
                    "/f" => BrowserEntryKind::File,
                    _ => BrowserEntryKind::Directory,
                };
                let expected_names: &[&[u8]] = match path {
                    "/t" => &[b"_delta_log", b"metadata", b"schema", b".hoodie"],
                    "/u" => &[b"_DELTA_LOG"],
                    _ => &[b"_delta_log"],
                };
                let raw_kinds = names.len() == expected_names.len()
                    && expected_names.iter().all(|expected| {
                        names.iter().any(|(name, kind)| {
                            name.as_slice() == *expected && *kind == expected_kind
                        })
                    });
                let ok = actual == expected && result["terminal"]["kind"] == "End" && raw_kinds;
                passed &= ok;
                modes.push(json!({"enabled":enabled,"pass":ok,"serverRequests":counters,
                    "names":names.iter().map(|(name,kind)|json!({"rawHex":hex(name),"kind":kind})).collect::<Vec<_>>(),
                    "result":result}));
            }
            let counts_equal = modes[0]["serverRequests"] == modes[1]["serverRequests"]
                && modes[0]["serverRequests"]["mlsd"]
                    .as_u64()
                    .is_some_and(|n| n > 0)
                && ["authentications", "logical_requests", "physical_attempts"]
                    .iter()
                    .all(|axis| {
                        modes[0]["result"]["settlement"]["cost"][*axis]
                            == modes[1]["result"]["settlement"]["cost"][*axis]
                    });
            passed &= counts_equal;
            cases.push(json!({"server":server.name,"path":path,"zeroExtraRequests":counts_equal,"modes":modes}));
        }
    }
    let report = json!({"pass":passed,"evidenceClass":"protocol-library","cases":cases});
    std::fs::write(out, serde_json::to_vec_pretty(&report).unwrap()).expect("layout report");
    assert!(
        passed,
        "WP14 layout protocol assertions failed; inspect numeric report"
    );
}
