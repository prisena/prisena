//! Trusted socket bindings and finite Host-accepted Job associations.
use prisena_format_plugin_contract::OperationClassV1;
use prisena_worker_diagnostics::{Endpoint, Kind, Packet, Record};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
static TRANSITIONS: Mutex<()> = Mutex::new(());
static GENERATION: AtomicU64 = AtomicU64::new(0);
static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
#[derive(Default)]
struct Registry {
    revision: u64,
    owner: String,
    entries: Vec<Entry>,
    startup: VecDeque<WorkerDiagnosticObservation>,
}
struct Entry {
    endpoint: Weak<Endpoint>,
    provider: String,
    epoch: String,
    jobs: BTreeMap<u64, Job>,
    pending: VecDeque<(Instant, Packet, u64)>,
    overflow: u64,
    last_overflow: u64,
    proved: bool,
    ready: bool,
    closure_reported: bool,
    uncertainty_us: Option<u64>,
    scopes: BTreeMap<(u64, u64), prisena_worker_diagnostics::Stage>,
}
#[derive(Clone)]
struct Job {
    owner: String,
    id: String,
    operation: OperationClassV1,
    seen: Instant,
}
/// Strings below come only from Host authorization, never from diagnostic wire.
pub struct WorkerDiagnosticObservation {
    pub generation: u64,
    pub owner: String,
    pub provider: String,
    pub epoch: String,
    pub job: Option<String>,
    pub operation: Option<OperationClassV1>,
    pub record: Record,
    pub clock_proved: bool,
    pub clock_uncertainty_us: Option<u64>,
    pub dropped: u64,
    /// Trusted Host endpoint state, never supplied by the Worker packet.
    pub endpoint_closed: bool,
    pub native_startup: Option<NativeStartupStage>,
}
#[derive(Clone, Copy)]
pub enum NativeStartupStage {
    PosixSpawn,
    LaneConnect,
}
pub(crate) fn record_startup(
    generation: u64,
    provider: &str,
    epoch: &str,
    stage: NativeStartupStage,
    start: u64,
    end: u64,
) {
    if generation == 0 || start == 0 || end < start {
        return;
    }
    let Ok(mut registry) = registry().lock() else {
        return;
    };
    if generation != bootstrap_generation() || registry.startup.len() + 2 > 128 {
        return;
    }
    let owner = registry.owner.clone();
    for (edge, tick) in [
        (prisena_worker_diagnostics::Edge::Begin, start),
        (prisena_worker_diagnostics::Edge::End, end),
    ] {
        registry.startup.push_back(WorkerDiagnosticObservation {
            generation,
            owner: owner.clone(),
            provider: provider.into(),
            epoch: epoch.into(),
            job: None,
            operation: None,
            record: Record {
                job: 0,
                scope: match stage {
                    NativeStartupStage::PosixSpawn => u64::MAX - 1,
                    NativeStartupStage::LaneConnect => u64::MAX,
                },
                tick,
                value: 0,
                auxiliary: 0,
                stage: prisena_worker_diagnostics::Stage::Lanes,
                edge,
                flags: 0,
            },
            clock_proved: true,
            clock_uncertainty_us: Some(0),
            dropped: 0,
            endpoint_closed: false,
            native_startup: Some(stage),
        });
    }
}
pub(crate) fn canonicalize_epoch(process: &str, canonical: &str) {
    if canonical.len() > 192 {
        return;
    }
    let Ok(mut r) = registry().lock() else {
        return;
    };
    for e in r.entries.iter_mut().filter(|e| e.epoch == process) {
        e.epoch = canonical.into();
        e.ready = true;
    }
    for event in r.startup.iter_mut().filter(|e| e.epoch == process) {
        event.epoch = canonical.into();
    }
}
fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(|| Mutex::new(Registry::default()))
}
pub(crate) fn bootstrap_generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Defaults to generation zero. No Worker or capture is started here.
pub fn set_worker_diagnostic_capture(owner: Option<&str>, generation: u64, revision: u64) {
    let Ok(_transition) = TRANSITIONS.lock() else {
        return;
    };
    let Ok(mut r) = registry().lock() else { return };
    if revision < r.revision {
        return;
    }
    r.revision = revision;
    if GENERATION.load(Ordering::Acquire) == generation && r.owner == owner.unwrap_or("") {
        return;
    }
    GENERATION.store(generation, Ordering::Release);
    r.startup.clear();
    r.owner = owner.unwrap_or("").to_owned();
    r.entries.retain(|e| e.endpoint.strong_count() > 0);
    let endpoints = r
        .entries
        .iter_mut()
        .filter_map(|e| {
            e.jobs.clear();
            e.pending.clear();
            e.proved = false;
            e.closure_reported = false;
            e.uncertainty_us = None;
            e.scopes.clear();
            e.overflow = 0;
            e.last_overflow = e
                .endpoint
                .upgrade()
                .map_or(0, |e| e.counters().queue_dropped);
            e.endpoint.upgrade()
        })
        .collect::<Vec<_>>();
    drop(r);
    for e in endpoints {
        if e.set_generation(generation) && generation != 0 {
            e.probe();
        }
    }
}
pub(crate) fn register(endpoint: &Arc<Endpoint>, provider: &str, epoch: &str, bootstrap: u64) {
    let Ok(_transition) = TRANSITIONS.lock() else {
        return;
    };
    let Ok(mut r) = registry().lock() else { return };
    r.entries.retain(|e| e.endpoint.strong_count() > 0);
    if r.entries.len() >= 32 {
        return;
    }
    r.entries.push(Entry {
        endpoint: Arc::downgrade(endpoint),
        provider: provider.into(),
        epoch: epoch.into(),
        jobs: BTreeMap::new(),
        pending: VecDeque::new(),
        overflow: 0,
        last_overflow: 0,
        proved: false,
        ready: false,
        closure_reported: false,
        uncertainty_us: None,
        scopes: BTreeMap::new(),
    });
    let generation = bootstrap_generation();
    drop(r);
    if bootstrap != 0 && bootstrap != generation {
        endpoint.stop_bootstrap(bootstrap);
    }
    if endpoint.set_generation(generation) && generation != 0 {
        endpoint.probe();
    }
}
pub(crate) fn bind(
    endpoint: &Arc<Endpoint>,
    worker_id: &str,
    owner: &str,
    host_id: &str,
    operation: OperationClassV1,
) {
    if bootstrap_generation() == 0 {
        return;
    }
    let Some(id) = worker_id
        .strip_prefix("job-")
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|id| *id > 0 && format!("job-{id}") == worker_id)
    else {
        return;
    };
    if owner.len() > 96 || host_id.len() > 96 {
        return;
    }
    let Ok(mut r) = registry().lock() else { return };
    let Some(entry) = r
        .entries
        .iter_mut()
        .find(|e| e.endpoint.ptr_eq(&Arc::downgrade(endpoint)))
    else {
        return;
    };
    entry
        .jobs
        .retain(|_, job| job.seen.elapsed() < Duration::from_secs(60));
    if entry.jobs.len() >= 1024 && !entry.jobs.contains_key(&id) {
        entry.overflow = entry.overflow.saturating_add(1);
        return;
    }
    entry
        .jobs
        .entry(id)
        .and_modify(|j| j.seen = Instant::now())
        .or_insert_with(|| Job {
            owner: owner.into(),
            id: host_id.into(),
            operation,
            seen: Instant::now(),
        });
}
/// Park every receiver before taking its already-received tail. No reads or
/// retries occur after acknowledgement; in-flight sender loss remains partial.
pub fn park_worker_diagnostics() -> Vec<WorkerDiagnosticObservation> {
    let Ok(_transition) = TRANSITIONS.lock() else {
        return vec![];
    };
    if bootstrap_generation() == 0 {
        return vec![];
    }
    let endpoints = registry()
        .lock()
        .map(|r| {
            r.entries
                .iter()
                .filter_map(|e| e.endpoint.upgrade())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for endpoint in endpoints {
        endpoint.set_generation(0);
    }
    drain_worker_diagnostics()
}
fn coverage_marker(
    owner: &str,
    generation: u64,
    e: &Entry,
    closed: bool,
    dropped: u64,
) -> WorkerDiagnosticObservation {
    WorkerDiagnosticObservation {
        generation,
        owner: owner.into(),
        provider: e.provider.clone(),
        epoch: e.epoch.clone(),
        job: None,
        operation: None,
        record: Record {
            job: 0,
            scope: 0,
            tick: 0,
            value: 0,
            auxiliary: 0,
            stage: prisena_worker_diagnostics::Stage::Lanes,
            edge: prisena_worker_diagnostics::Edge::Partial,
            flags: 0,
        },
        clock_proved: false,
        clock_uncertainty_us: None,
        dropped,
        endpoint_closed: closed,
        native_startup: None,
    }
}
/// At most 32 endpoints / 2048 records each and 256 early packets per endpoint.
/// The consumer never runs on receiver threads or under business locks.
pub fn drain_worker_diagnostics() -> Vec<WorkerDiagnosticObservation> {
    let Ok(mut registry) = registry().lock() else {
        return vec![];
    };
    let generation = bootstrap_generation();
    if generation == 0 {
        return vec![];
    }
    let owner = registry.owner.clone();
    let ready: std::collections::BTreeSet<_> = registry
        .entries
        .iter()
        .filter(|e| e.ready)
        .map(|e| e.epoch.clone())
        .collect();
    let mut out = vec![];
    registry.startup.retain(|event| {
        if event.generation != generation {
            false
        } else if ready.contains(&event.epoch) {
            out.push(WorkerDiagnosticObservation {
                generation: event.generation,
                owner: event.owner.clone(),
                provider: event.provider.clone(),
                epoch: event.epoch.clone(),
                job: None,
                operation: None,
                record: event.record,
                clock_proved: event.clock_proved,
                clock_uncertainty_us: event.clock_uncertainty_us,
                dropped: event.dropped,
                endpoint_closed: false,
                native_startup: event.native_startup,
            });
            false
        } else {
            true
        }
    });
    for e in &mut registry.entries {
        if !e.ready {
            continue;
        }
        let Some(endpoint) = e.endpoint.upgrade() else {
            if !e.closure_reported {
                out.push(coverage_marker(&owner, generation, e, true, e.overflow));
                e.closure_reported = true;
            }
            continue;
        };
        for (p, received) in endpoint.drain_received() {
            if p.generation == generation {
                if e.pending.len() < 256 {
                    e.pending.push_back((Instant::now(), p, received));
                } else {
                    e.overflow = e.overflow.saturating_add(p.records.len().max(1) as u64);
                }
            }
        }
        let counters = endpoint.counters();
        let overflow = counters.queue_dropped.saturating_sub(e.last_overflow);
        e.last_overflow = counters.queue_dropped;
        e.overflow = e.overflow.saturating_add(overflow);
        let n = e.pending.len();
        for _ in 0..n {
            let Some((at, p, received)) = e.pending.pop_front() else {
                break;
            };
            if p.kind == Kind::Ready {
                endpoint.probe();
                continue;
            }
            if p.kind == Kind::Clock {
                if let Some(r) = p.records.first() {
                    if let Some(roundtrip) = endpoint.verify_clock_reply(generation, *r, received) {
                        e.proved = true;
                        e.uncertainty_us = Some(roundtrip.div_ceil(1000));
                    } else {
                        endpoint.retire();
                        e.pending.clear();
                        break;
                    }
                }
                continue;
            }
            if p.kind != Kind::Records {
                continue;
            }
            if !e.proved && at.elapsed() < Duration::from_secs(1) {
                e.pending.push_back((at, p, received));
                continue;
            }
            if p.records
                .iter()
                .any(|r| r.job != 0 && !e.jobs.contains_key(&r.job))
            {
                if at.elapsed() < Duration::from_secs(1) {
                    e.pending.push_back((at, p, received));
                } else {
                    e.overflow = e.overflow.saturating_add(p.records.len() as u64);
                }
                continue;
            }
            let coherent = p.records.iter().all(|r| {
                use prisena_worker_diagnostics::Edge;
                let key = (r.job, r.scope);
                match r.edge {
                    Edge::Begin => {
                        if e.scopes.contains_key(&key) || e.scopes.len() >= 10000 {
                            false
                        } else {
                            e.scopes.insert(key, r.stage);
                            true
                        }
                    }
                    Edge::End => e.scopes.remove(&key).is_none_or(|stage| stage == r.stage),
                    _ => true,
                }
            });
            if !coherent {
                endpoint.retire();
                e.pending.clear();
                break;
            }
            let mut loss = p.dropped as u64 + e.overflow;
            e.overflow = 0;
            for record in p.records {
                let job = e.jobs.get(&record.job);
                out.push(WorkerDiagnosticObservation {
                    generation,
                    owner: job.map_or_else(|| owner.clone(), |j| j.owner.clone()),
                    provider: e.provider.clone(),
                    epoch: e.epoch.clone(),
                    job: job.map(|j| j.id.clone()),
                    operation: job.map(|j| j.operation),
                    record,
                    clock_proved: e.proved,
                    clock_uncertainty_us: e.uncertainty_us,
                    dropped: loss,
                    endpoint_closed: false,
                    native_startup: None,
                });
                loss = 0;
            }
        }
        if (!endpoint.counters().open && !e.closure_reported) || e.overflow > 0 {
            e.closure_reported |= !endpoint.counters().open;
            let dropped = std::mem::take(&mut e.overflow);
            out.push(coverage_marker(
                &owner,
                generation,
                e,
                !endpoint.counters().open,
                dropped,
            ));
        }
    }
    registry.entries.retain(|e| e.endpoint.strong_count() > 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_worker_diagnostics::{Edge, MAX_PACKET, Stage, monotonic_ns};
    fn until(mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !predicate() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }
    #[test]
    fn real_receiver_overflow_is_repairable_loss_not_endpoint_retirement() {
        let (a, b) = prisena_worker_diagnostics::pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        register(&host, "provider-test", "process-test", 0);
        canonicalize_epoch("process-test", "entry-test:process-test");
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner-test"), 77, revision);
        struct Reset(u64);
        impl Drop for Reset {
            fn drop(&mut self) {
                set_worker_diagnostic_capture(None, 0, self.0);
            }
        }
        let _reset = Reset(revision + 1);
        bind(
            &host,
            "job-1",
            "owner-test",
            "accepted-host-job",
            OperationClassV1::EngineExecution,
        );
        // Proof behavior has its own ticket/actual-clock tests; isolate real
        // queue overflow and trusted marker semantics here.
        registry()
            .lock()
            .unwrap()
            .entries
            .iter_mut()
            .find(|e| e.epoch == "entry-test:process-test")
            .unwrap()
            .proved = true;
        let record = |job, scope, stage, edge| Record {
            job,
            scope,
            tick: monotonic_ns(),
            value: 0,
            auxiliary: 0,
            stage,
            edge,
            flags: 0,
        };
        let send = |sequence, records| {
            let packet = Packet {
                kind: Kind::Records,
                generation: 77,
                sequence,
                dropped: 0,
                lease_ms: 0,
                records,
            };
            let mut bytes = [0; MAX_PACKET];
            let size = packet.encode(&mut bytes).unwrap();
            until(|| b.send(&bytes[..size]).is_ok());
        };
        send(1, vec![record(1, 1, Stage::Job, Edge::Begin)]);
        until(|| host.counters().received == 1);
        let begin = drain_worker_diagnostics();
        assert!(
            begin
                .iter()
                .any(|o| o.record.edge == Edge::Begin
                    && o.job.as_deref() == Some("accepted-host-job"))
        );
        // Unassociated early records stay bounded pending while the real
        // receiver's 2048-record queue overflows.
        for sequence in 2..=54 {
            send(
                sequence,
                vec![record(2, 0, Stage::SpillRows, Edge::Summary); 42],
            );
        }
        until(|| host.counters().received == 54);
        let loss = drain_worker_diagnostics();
        let marker = loss
            .iter()
            .find(|o| o.record.edge == Edge::Partial && o.record.tick == 0)
            .unwrap();
        assert!(marker.dropped > 0);
        assert!(!marker.endpoint_closed);
        assert!(host.counters().open);
        send(55, vec![record(1, 1, Stage::Job, Edge::End)]);
        until(|| host.counters().received == 55);
        let end = drain_worker_diagnostics();
        assert!(end.iter().any(|o| o.record.edge == Edge::End
            && o.job.as_deref() == Some("accepted-host-job")
            && !o.endpoint_closed));
        host.retire();
        let retired = drain_worker_diagnostics();
        assert!(retired.iter().any(|o| o.endpoint_closed));
    }
}
