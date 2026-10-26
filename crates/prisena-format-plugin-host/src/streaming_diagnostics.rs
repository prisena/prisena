//! Trusted socket bindings and finite Host-accepted Job associations.
use prisena_format_plugin_contract::OperationClassV1;
use prisena_worker_diagnostics::{Endpoint, Kind, Packet, Record};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
static TRANSITIONS: Mutex<()> = Mutex::new(());
static GENERATION: AtomicU64 = AtomicU64::new(0);
static STOPPING: AtomicBool = AtomicBool::new(false);
static BINDINGS: AtomicUsize = AtomicUsize::new(0);
static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
#[cfg(test)]
static PARK_SNAPSHOT_HOOK: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);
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
    process: String,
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
    binding: Weak<Binding>,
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
// Startup facts and authority are handed off without entering the diagnostic
// registry from a launch/availability/Job path. Only the diagnostic consumer
// waits for registry access; every producer queue uses one bounded try-lock.
static HANDOFF: Mutex<VecDeque<Registration>> = Mutex::new(VecDeque::new());
pub(crate) struct Binding {
    canonical: OnceLock<String>,
    jobs: Mutex<VecDeque<(u64, u64, Job)>>,
    unavailable: AtomicBool,
}
impl Drop for Binding {
    fn drop(&mut self) {
        BINDINGS.fetch_sub(1, Ordering::AcqRel);
    }
}
impl Binding {
    pub(crate) fn canonicalize(&self, canonical: &str) {
        if canonical.len() <= 192 {
            let _ = self.canonical.set(canonical.into());
        }
    }
}
struct Registration {
    endpoint: Weak<Endpoint>,
    provider: String,
    process: String,
    bootstrap: u64,
    binding: Arc<Binding>,
    startup: Vec<(NativeStartupStage, u64, u64)>,
}
fn collect_handoff(r: &mut Registry) {
    let registrations = HANDOFF
        .lock()
        .map(|mut q| q.drain(..).collect::<Vec<_>>())
        .unwrap_or_default();
    for registration in registrations {
        let Some(endpoint) = registration.endpoint.upgrade() else {
            continue;
        };
        r.entries.retain(|e| e.endpoint.strong_count() > 0);
        if r.entries.len() >= 32 {
            endpoint.unavailable();
            continue;
        }
        let generation = bootstrap_generation();
        let receiving_generation = if STOPPING.load(Ordering::Acquire) {
            0
        } else {
            generation
        };
        if registration.bootstrap != 0 && registration.bootstrap != receiving_generation {
            endpoint.stop_bootstrap(registration.bootstrap);
        }
        if endpoint.set_generation(receiving_generation) && receiving_generation != 0 {
            endpoint.probe();
        }
        let mut entry = Entry {
            endpoint: registration.endpoint,
            provider: registration.provider,
            process: registration.process.clone(),
            epoch: registration.process,
            jobs: BTreeMap::new(),
            pending: VecDeque::new(),
            overflow: 0,
            last_overflow: 0,
            proved: false,
            ready: false,
            closure_reported: false,
            uncertainty_us: None,
            scopes: BTreeMap::new(),
            binding: Arc::downgrade(&registration.binding),
        };
        refresh_binding(&mut entry, generation);
        if registration.bootstrap == generation && generation != 0 {
            for (stage, start, end) in registration.startup {
                if start == 0 || end < start || r.startup.len() + 2 > 128 {
                    continue;
                }
                for (edge, tick) in [
                    (prisena_worker_diagnostics::Edge::Begin, start),
                    (prisena_worker_diagnostics::Edge::End, end),
                ] {
                    r.startup.push_back(WorkerDiagnosticObservation {
                        generation,
                        owner: r.owner.clone(),
                        provider: entry.provider.clone(),
                        epoch: entry.epoch.clone(),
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
        }
        r.entries.push(entry);
    }
}
fn refresh_binding(entry: &mut Entry, generation: u64) {
    let Some(binding) = entry.binding.upgrade() else {
        return;
    };
    if binding.unavailable.load(Ordering::Acquire)
        && let Some(endpoint) = entry.endpoint.upgrade()
    {
        endpoint.unavailable();
    }
    if let Some(epoch) = binding.canonical.get() {
        entry.epoch.clone_from(epoch);
        entry.ready = true;
    }
    if let Ok(mut queue) = binding.jobs.try_lock() {
        for (g, id, job) in queue.drain(..) {
            if g != generation {
                continue;
            }
            entry
                .jobs
                .retain(|_, job| job.seen.elapsed() < Duration::from_secs(60));
            if entry.jobs.len() < 1024 || entry.jobs.contains_key(&id) {
                entry.jobs.insert(id, job);
            } else {
                // No record was dropped here: unassociated records are counted
                // once at the bounded association timeout, in record units.
            }
        }
    }
}
fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(|| Mutex::new(Registry::default()))
}
#[cfg(test)]
pub(crate) fn while_registry_locked(run: impl FnOnce()) {
    let _transition = TRANSITIONS.lock().unwrap();
    let _registry = registry().lock().unwrap();
    run();
}
pub(crate) fn bootstrap_generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Defaults to generation zero. No Worker or capture is started here.
pub fn set_worker_diagnostic_capture(
    owner: Option<&str>,
    generation: u64,
    revision: u64,
) -> Vec<WorkerDiagnosticObservation> {
    let Ok(_transition) = TRANSITIONS.lock() else {
        return vec![];
    };
    let Ok(mut r) = registry().lock() else {
        return vec![];
    };
    if revision < r.revision {
        return vec![];
    }
    if generation == 0 {
        STOPPING.store(true, Ordering::Release);
    }
    collect_handoff(&mut r);
    r.revision = revision;
    if GENERATION.load(Ordering::Acquire) == generation && r.owner == owner.unwrap_or("") {
        STOPPING.store(false, Ordering::Release);
        return vec![];
    }
    // Revision validation and acknowledged park/drain are one serialized
    // transition. An old Off cannot interrupt a newer enabled generation.
    let tail = if generation == 0 {
        drop(r);
        let tail = park_locked();
        r = match registry().lock() {
            Ok(r) => r,
            Err(_) => return tail,
        };
        tail
    } else {
        vec![]
    };
    GENERATION.store(generation, Ordering::Release);
    STOPPING.store(false, Ordering::Release);
    r.startup.clear();
    r.owner = owner.unwrap_or("").to_owned();
    // Retained Sessions/Runs can keep a closed endpoint alive. Its loss belongs
    // to the generation just drained, never to a subsequent Begin. Keep it
    // through Off's tail drain so that an unreported loss is still delivered.
    r.entries.retain(|e| {
        e.endpoint.upgrade().is_some_and(|endpoint| {
            if generation == 0 || endpoint.counters().open {
                true
            } else {
                // Business unavailability is atomic-only. The diagnostic
                // consumer closes its socket and wakes an Off-parked receiver.
                endpoint.retire();
                false
            }
        })
    });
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
    tail
}
pub(crate) fn register(
    endpoint: &Arc<Endpoint>,
    provider: &str,
    process: &str,
    bootstrap: u64,
    startup: Vec<(NativeStartupStage, u64, u64)>,
) -> Option<Arc<Binding>> {
    let mut previous = BINDINGS.load(Ordering::Acquire);
    let mut admitted = false;
    for _ in 0..32 {
        if previous >= 32 {
            break;
        }
        match BINDINGS.compare_exchange_weak(
            previous,
            previous + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => {
                admitted = true;
                break;
            }
            Err(n) => previous = n,
        }
    }
    if !admitted {
        endpoint.stop_bootstrap(bootstrap);
        endpoint.unavailable();
        return None;
    }
    let binding = Arc::new(Binding {
        canonical: OnceLock::new(),
        jobs: Mutex::new(VecDeque::new()),
        unavailable: AtomicBool::new(false),
    });
    if let Ok(mut q) = HANDOFF.try_lock()
        && q.len() < 32
    {
        q.push_back(Registration {
            endpoint: Arc::downgrade(endpoint),
            provider: provider.into(),
            process: process.into(),
            bootstrap,
            binding: binding.clone(),
            startup: startup.into_iter().take(2).collect(),
        });
        drop(q);
        if bootstrap != 0
            && (STOPPING.load(Ordering::Acquire) || bootstrap != bootstrap_generation())
        {
            endpoint.stop_bootstrap(bootstrap);
        }
        Some(binding)
    } else {
        endpoint.stop_bootstrap(bootstrap);
        endpoint.unavailable();
        None
    }
}
pub(crate) fn bind(
    binding: &Binding,
    worker_id: &str,
    owner: &str,
    host_id: &str,
    operation: OperationClassV1,
) {
    let generation = bootstrap_generation();
    if generation == 0 {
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
    if let Ok(mut q) = binding.jobs.try_lock()
        && q.len() < 1024
    {
        q.push_back((
            generation,
            id,
            Job {
                owner: owner.into(),
                id: host_id.into(),
                operation,
                seen: Instant::now(),
            },
        ));
    } else {
        // A refused authority handoff is not a record. Close diagnostics so
        // coverage reports unavailability instead of inventing a dropped count.
        binding.unavailable.store(true, Ordering::Release);
    }
}
// Called only within the revision-checked transition. No public unversioned
// park operation can interrupt an enabled capture.
fn park_locked() -> Vec<WorkerDiagnosticObservation> {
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
    #[cfg(test)]
    if let Some(hook) = PARK_SNAPSHOT_HOOK.lock().unwrap().clone() {
        hook();
    }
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
    collect_handoff(&mut registry);
    for entry in &mut registry.entries {
        refresh_binding(entry, generation);
    }
    // Startup facts can arrive before Ready publication. Translate their trusted
    // process binding only after that exact accepted launch is canonicalized.
    let canonical: BTreeMap<_, _> = registry
        .entries
        .iter()
        .filter(|e| e.ready)
        .map(|e| ((e.provider.clone(), e.process.clone()), e.epoch.clone()))
        .collect();
    for event in &mut registry.startup {
        if let Some(epoch) = canonical.get(&(event.provider.clone(), event.epoch.clone())) {
            event.epoch.clone_from(epoch);
        }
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
                // Packet loss belongs to the trusted capture/endpoint, not
                // whichever owner's Job happens to be first in this packet.
                e.overflow = e.overflow.saturating_add(p.dropped as u64);
                if e.pending.len() < 256 {
                    e.pending.push_back((Instant::now(), p, received));
                } else {
                    e.overflow = e.overflow.saturating_add(p.records.len() as u64);
                }
            }
        }
        let counters = endpoint.counters();
        let overflow = counters.queue_dropped.saturating_sub(e.last_overflow);
        e.last_overflow = counters.queue_dropped;
        e.overflow = e.overflow.saturating_add(overflow);
        if e.overflow > 0 {
            let dropped = std::mem::take(&mut e.overflow);
            out.push(coverage_marker(&owner, generation, e, false, dropped));
        }
        // Resolve ready/clock controls before consuming any record packet.
        // Otherwise an early Begin deferred for proof could be overtaken by
        // an End after the Clock packet in this same bounded batch.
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
            e.pending.push_back((at, p, received));
        }
        let n = e.pending.len();
        for _ in 0..n {
            let Some((at, p, received)) = e.pending.pop_front() else {
                break;
            };
            if p.kind != Kind::Records {
                continue;
            }
            if !e.proved && at.elapsed() < Duration::from_secs(1) {
                e.pending.push_back((at, p, received));
                continue;
            }
            // A batch can mix Jobs. Records of a Job the Host has not
            // associated yet wait, in order, for at most one second; only they
            // count as lost after it. The batch's other records proceed now.
            let (records, waiting): (Vec<Record>, Vec<Record>) = p
                .records
                .into_iter()
                .partition(|r| r.job == 0 || e.jobs.contains_key(&r.job));
            if !waiting.is_empty() {
                if at.elapsed() < Duration::from_secs(1) {
                    e.pending.push_back((
                        at,
                        Packet {
                            kind: p.kind,
                            generation: p.generation,
                            sequence: p.sequence,
                            // Packet loss was already counted when it arrived.
                            dropped: 0,
                            lease_ms: p.lease_ms,
                            records: waiting,
                        },
                        received,
                    ));
                } else {
                    e.overflow = e.overflow.saturating_add(waiting.len() as u64);
                }
            }
            if records.is_empty() {
                continue;
            }
            let coherent = records.iter().all(|r| {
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
            for record in records {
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
                    dropped: 0,
                    endpoint_closed: false,
                    native_startup: None,
                });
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
    static SERIAL: Mutex<()> = Mutex::new(());
    #[test]
    fn a_closed_off_endpoint_is_disposed_before_begin_excludes_it() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(None, 0, revision);
        let (a, peer) = prisena_worker_diagnostics::pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        let binding = register(&endpoint, "provider", "parked-process", 0, vec![]).unwrap();
        binding.canonicalize("entry:parked-process");
        endpoint.unavailable();
        set_worker_diagnostic_capture(Some("owner"), 451, revision + 1);
        let next = drain_worker_diagnostics();
        set_worker_diagnostic_capture(None, 0, revision + 2);
        assert!(next.is_empty());
        assert!(
            peer.send(b"probe").is_err(),
            "retained endpoint's socket is closed"
        );
    }
    #[test]
    fn off_drains_an_unreported_closure_before_the_next_begin_excludes_it() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _peer) = prisena_worker_diagnostics::pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        let binding = register(&endpoint, "provider", "off-process", 0, vec![]).unwrap();
        binding.canonicalize("entry:off-process");
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner"), 401, revision);
        endpoint.unavailable();
        let tail = set_worker_diagnostic_capture(None, 0, revision + 1);
        set_worker_diagnostic_capture(Some("owner"), 402, revision + 2);
        let next = drain_worker_diagnostics();
        set_worker_diagnostic_capture(None, 0, revision + 3);
        assert_eq!(tail.iter().filter(|o| o.endpoint_closed).count(), 1);
        assert!(next.is_empty());
    }
    #[test]
    fn retained_retired_endpoint_reports_loss_only_in_its_capture_generation() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _peer) = prisena_worker_diagnostics::pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        let binding = register(&endpoint, "provider", "retained-process", 0, vec![]).unwrap();
        binding.canonicalize("entry:retained-process");
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner"), 301, revision);
        assert!(drain_worker_diagnostics().is_empty());

        // A retained Session/Run can outlive its Worker's diagnostic endpoint.
        endpoint.retire();
        let loss = drain_worker_diagnostics();
        let repeated_loss = drain_worker_diagnostics();
        set_worker_diagnostic_capture(None, 0, revision + 1);
        set_worker_diagnostic_capture(Some("owner"), 302, revision + 2);
        let next = drain_worker_diagnostics();
        set_worker_diagnostic_capture(None, 0, revision + 3);
        set_worker_diagnostic_capture(Some("owner"), 303, revision + 4);
        let later = drain_worker_diagnostics();
        set_worker_diagnostic_capture(None, 0, revision + 5);

        assert_eq!(loss.iter().filter(|o| o.endpoint_closed).count(), 1);
        assert!(
            repeated_loss.is_empty(),
            "loss is reported once per endpoint"
        );
        assert!(
            next.is_empty(),
            "the next capture must exclude the retired endpoint"
        );
        assert!(
            later.is_empty(),
            "later captures must exclude the retained endpoint"
        );
        assert!(!endpoint.counters().open);
    }
    #[test]
    fn handoff_contention_and_total_admission_bound_close_only_diagnostics() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _b) = prisena_worker_diagnostics::pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        let handoff = HANDOFF.lock().unwrap();
        let (send, recv) = std::sync::mpsc::channel();
        let other = endpoint.clone();
        let thread = std::thread::spawn(move || {
            send.send(register(&other, "provider", "process", 0, vec![]).is_none())
                .unwrap();
        });
        let completed = recv.recv_timeout(Duration::from_secs(1)).ok();
        drop(handoff);
        thread.join().unwrap();
        assert_eq!(completed, Some(true));
        assert!(!endpoint.counters().open);
        let mut endpoints = vec![];
        let mut bindings = vec![];
        for n in 0..32 {
            let (a, b) = prisena_worker_diagnostics::pair().unwrap();
            let host = Endpoint::host(a).unwrap();
            bindings.push(register(&host, "provider", &format!("process-{n}"), 0, vec![]).unwrap());
            endpoints.push((host, b));
        }
        let (a, _b) = prisena_worker_diagnostics::pair().unwrap();
        let excess = Endpoint::host(a).unwrap();
        assert!(register(&excess, "provider", "excess", 0, vec![]).is_none());
        assert!(!excess.counters().open);
        assert_eq!(BINDINGS.load(Ordering::Acquire), 32);
        // Consumption changes pending to registered without changing the total cap.
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(None, 0, revision);
        assert_eq!(BINDINGS.load(Ordering::Acquire), 32);
        drop(bindings);
        drop(endpoints);
        assert_eq!(BINDINGS.load(Ordering::Acquire), 0);
    }
    #[test]
    fn authority_handoff_refusal_is_unavailable_and_never_a_fabricated_record_loss() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _b) = prisena_worker_diagnostics::pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        let binding = register(&endpoint, "provider-bind", "process-bind", 0, vec![]).unwrap();
        binding.canonicalize("entry-bind:process-bind");
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner"), 108, revision);
        let held = binding.jobs.lock().unwrap();
        bind(
            &binding,
            "job-1",
            "owner",
            "accepted-job",
            OperationClassV1::Open,
        );
        drop(held);
        let observations = drain_worker_diagnostics();
        assert_eq!(observations.iter().map(|o| o.dropped).sum::<u64>(), 0);
        assert!(observations.iter().any(|o| o.endpoint_closed));
        set_worker_diagnostic_capture(None, 0, revision + 1);
    }
    #[test]
    fn registration_after_off_stops_bootstrap_without_reopening_host_reads() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner"), 109, revision);
        let (a, b) = prisena_worker_diagnostics::pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 109).unwrap();
        set_worker_diagnostic_capture(None, 0, revision + 1);
        let binding = register(&host, "provider-late", "process-late", 109, vec![]).unwrap();
        binding.canonicalize("entry-late:process-late");
        until(|| worker.sampler().generation() == 0);
        assert!(host.counters().parked);
        let before = host.counters();
        assert_eq!(host.counters().received, before.received);
        assert_eq!(host.counters().clocks, before.clocks);
        // A retired/replaced epoch's cell cannot rewrite the new connection.
        let (a, _b) = prisena_worker_diagnostics::pair().unwrap();
        let replacement = Endpoint::host(a).unwrap();
        let fresh = register(&replacement, "provider-late", "new-process", 0, vec![]).unwrap();
        fresh.canonicalize("entry:new-process");
        binding.canonicalize("stale:new-process");
        assert_eq!(fresh.canonical.get().unwrap(), "entry:new-process");
        set_worker_diagnostic_capture(None, 0, revision + 2);
    }
    #[test]
    fn registration_during_off_ack_is_parked_without_any_diagnostic_reads() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner-during"), 110, revision);
        let captured = Arc::new(std::sync::Barrier::new(2));
        let resume = Arc::new(std::sync::Barrier::new(2));
        let hook = {
            let captured = captured.clone();
            let resume = resume.clone();
            Arc::new(move || {
                captured.wait();
                resume.wait();
            }) as Arc<dyn Fn() + Send + Sync>
        };
        *PARK_SNAPSHOT_HOOK.lock().unwrap() = Some(hook);
        let thread =
            std::thread::spawn(move || set_worker_diagnostic_capture(None, 0, revision + 1));
        captured.wait();
        let (a, b) = prisena_worker_diagnostics::pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 110).unwrap();
        let binding = register(&host, "provider-during", "process-during", 110, vec![]).unwrap();
        binding.canonicalize("entry-during:process-during");
        resume.wait();
        thread.join().unwrap();
        *PARK_SNAPSHOT_HOOK.lock().unwrap() = None;
        until(|| worker.sampler().generation() == 0);
        assert!(host.counters().parked);
        assert_eq!(host.counters().received, 0);
        assert_eq!(host.counters().clocks, 0);
    }
    fn until(mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !predicate() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }
    fn drain_until(
        predicate: impl Fn(&[WorkerDiagnosticObservation]) -> bool,
    ) -> Vec<WorkerDiagnosticObservation> {
        let mut observations = Vec::new();
        until(|| {
            observations.extend(drain_worker_diagnostics());
            predicate(&observations)
        });
        observations
    }
    #[test]
    fn real_receiver_overflow_is_repairable_loss_not_endpoint_retirement() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = prisena_worker_diagnostics::pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let binding = register(&host, "provider-test", "process-test", 0, vec![]).unwrap();
        binding.canonicalize("entry-test:process-test");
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
            &binding,
            "job-1",
            "owner-test",
            "accepted-host-job",
            OperationClassV1::EngineExecution,
        );
        drain_worker_diagnostics();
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
        // The receiver increments `received` before enqueuing the packet, so
        // that counter cannot fence an observation from a subsequent drain.
        let begin = drain_until(|out| {
            out.iter().any(|o| {
                o.record.edge == Edge::Begin && o.job.as_deref() == Some("accepted-host-job")
            })
        });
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
        until(|| {
            let counters = host.counters();
            counters.received == 54 && counters.queue_dropped > 0
        });
        let loss = drain_until(|out| {
            out.iter()
                .any(|o| o.record.edge == Edge::Partial && o.record.tick == 0)
        });
        let marker = loss
            .iter()
            .find(|o| o.record.edge == Edge::Partial && o.record.tick == 0)
            .unwrap();
        assert!(marker.dropped > 0);
        assert!(!marker.endpoint_closed);
        assert!(host.counters().open);
        send(55, vec![record(1, 1, Stage::Job, Edge::End)]);
        let end = drain_until(|out| {
            out.iter().any(|o| {
                o.record.edge == Edge::End
                    && o.job.as_deref() == Some("accepted-host-job")
                    && !o.endpoint_closed
            })
        });
        assert!(end.iter().any(|o| o.record.edge == Edge::End
            && o.job.as_deref() == Some("accepted-host-job")
            && !o.endpoint_closed));
        host.retire();
        let retired = drain_worker_diagnostics();
        assert!(retired.iter().any(|o| o.endpoint_closed));
    }
    #[test]
    fn clock_reply_between_scope_edges_does_not_reorder_deferred_records() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = prisena_worker_diagnostics::pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        let binding = register(&endpoint, "provider-order", "process-order", 0, vec![]).unwrap();
        binding.canonicalize("entry-order:process-order");
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner-order"), 119, revision);
        bind(
            &binding,
            "job-1",
            "owner-order",
            "accepted-order",
            OperationClassV1::Open,
        );
        drain_worker_diagnostics();
        let mut bytes = [0; MAX_PACKET];
        let mut probe = None;
        until(|| {
            if let Ok(n) = b.recv(&mut bytes) {
                let p = Packet::decode(&bytes[..n]).unwrap();
                if p.kind == Kind::Probe {
                    probe = p.records.first().copied();
                }
            }
            probe.is_some()
        });
        let ticket = probe.unwrap().tick;
        let now = monotonic_ns();
        let record = |edge| Record {
            job: 1,
            scope: 7,
            tick: now,
            value: 0,
            auxiliary: 0,
            stage: Stage::Job,
            edge,
            flags: 0,
        };
        let packet = |kind, sequence, records| Packet {
            kind,
            generation: 119,
            sequence,
            dropped: 0,
            lease_ms: 0,
            records,
        };
        {
            let mut r = registry().lock().unwrap();
            let e = r
                .entries
                .iter_mut()
                .find(|e| e.process == "process-order")
                .unwrap();
            assert!(!e.proved);
            e.pending.push_back((
                Instant::now(),
                packet(Kind::Records, 1, vec![record(Edge::Begin)]),
                now,
            ));
            e.pending.push_back((
                Instant::now(),
                packet(
                    Kind::Clock,
                    2,
                    vec![Record {
                        job: 0,
                        scope: 0,
                        tick: ticket,
                        value: now,
                        auxiliary: now,
                        stage: Stage::Lanes,
                        edge: Edge::Summary,
                        flags: 0,
                    }],
                ),
                now,
            ));
            e.pending.push_back((
                Instant::now(),
                packet(Kind::Records, 3, vec![record(Edge::End)]),
                now,
            ));
        }
        let mut out = drain_worker_diagnostics();
        out.extend(drain_worker_diagnostics());
        let edges: Vec<_> = out
            .iter()
            .filter(|o| o.job.as_deref() == Some("accepted-order"))
            .map(|o| o.record.edge)
            .collect();
        assert_eq!(
            edges,
            [Edge::Begin, Edge::End],
            "clock proof cannot let a later End overtake an earlier Begin"
        );
        assert!(
            out.iter()
                .filter(|o| o.job.is_some())
                .all(|o| o.clock_proved)
        );
        assert!(endpoint.counters().open);
        set_worker_diagnostic_capture(None, 0, revision + 1);
    }
    #[test]
    fn stale_off_cannot_park_a_new_generation_and_current_off_is_acknowledged() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = prisena_worker_diagnostics::pair().unwrap();
        let host = Endpoint::host(a).unwrap();
        let worker = Endpoint::worker(b, 0).unwrap();
        let binding = register(&host, "provider-race", "process-race", 0, vec![]).unwrap();
        binding.canonicalize("entry-race:process-race");
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner-race"), 101, revision);
        until(|| worker.sampler().generation() == 101);
        let captured = Arc::new(std::sync::Barrier::new(2));
        let resume = Arc::new(std::sync::Barrier::new(2));
        let thread = {
            let captured = captured.clone();
            let resume = resume.clone();
            std::thread::spawn(move || {
                captured.wait();
                resume.wait();
                set_worker_diagnostic_capture(None, 0, revision)
            })
        };
        captured.wait();
        set_worker_diagnostic_capture(Some("owner-race"), 102, revision + 1);
        until(|| worker.sampler().generation() == 102);
        resume.wait();
        assert!(thread.join().unwrap().is_empty());
        assert_eq!(bootstrap_generation(), 102);
        assert!(!host.counters().parked);
        assert_eq!(worker.sampler().generation(), 102);
        set_worker_diagnostic_capture(None, 0, revision + 2);
        assert!(host.counters().parked);
        until(|| worker.sampler().generation() == 0);
    }
    #[test]
    fn ready_authority_and_job_handoff_never_wait_for_registry_or_transitions() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, _b) = prisena_worker_diagnostics::pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner-ready"), 103, revision);
        let registry_guard = registry().lock().unwrap();
        let transition_guard = TRANSITIONS.lock().unwrap();
        let (send, recv) = std::sync::mpsc::channel();
        let endpoint2 = endpoint.clone();
        let thread = std::thread::spawn(move || {
            let binding = register(
                &endpoint2,
                "provider-ready",
                "process-ready",
                103,
                vec![(NativeStartupStage::PosixSpawn, 1, 2)],
            )
            .unwrap();
            binding.canonicalize("entry-ready:process-ready");
            bind(
                &binding,
                "job-1",
                "owner-ready",
                "host-job-ready",
                OperationClassV1::Open,
            );
            send.send(()).unwrap();
        });
        let completed = recv.recv_timeout(Duration::from_secs(1)).is_ok();
        drop(transition_guard);
        drop(registry_guard);
        thread.join().unwrap();
        assert!(
            completed,
            "Ready publication must finish while diagnostic locks remain held"
        );
        let facts = drain_worker_diagnostics();
        assert!(
            facts
                .iter()
                .any(|o| o.native_startup.is_some() && o.epoch == "entry-ready:process-ready")
        );
        let guard = registry().lock().unwrap();
        let entry = guard
            .entries
            .iter()
            .find(|e| e.process == "process-ready")
            .unwrap();
        assert_eq!(entry.jobs[&1].id, "host-job-ready");
        drop(guard);
        set_worker_diagnostic_capture(None, 0, revision + 1);
    }
    #[test]
    fn packet_and_association_loss_is_once_per_capture_and_independent_of_first_owner() {
        let _serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (a, b) = prisena_worker_diagnostics::pair().unwrap();
        let endpoint = Endpoint::host(a).unwrap();
        let binding = register(&endpoint, "provider-loss", "process-loss", 0, vec![]).unwrap();
        binding.canonicalize("entry-loss:process-loss");
        let revision = registry().lock().unwrap().revision + 1;
        set_worker_diagnostic_capture(Some("owner-A"), 104, revision);
        bind(
            &binding,
            "job-1",
            "owner-B",
            "host-B",
            OperationClassV1::EngineExecution,
        );
        bind(
            &binding,
            "job-2",
            "owner-A",
            "host-A",
            OperationClassV1::EngineExecution,
        );
        drain_worker_diagnostics();
        {
            let mut r = registry().lock().unwrap();
            r.entries
                .iter_mut()
                .find(|e| e.process == "process-loss")
                .unwrap()
                .proved = true;
        }
        let record = |job| Record {
            job,
            scope: 0,
            tick: monotonic_ns(),
            value: 7,
            auxiliary: 0,
            stage: Stage::SpillRows,
            edge: Edge::Summary,
            flags: 0,
        };
        let packet = |sequence, records, dropped| Packet {
            kind: Kind::Records,
            generation: 104,
            sequence,
            dropped,
            lease_ms: 0,
            records,
        };
        let send = |packet: Packet| {
            let mut bytes = [0; MAX_PACKET];
            let n = packet.encode(&mut bytes).unwrap();
            until(|| b.send(&bytes[..n]).is_ok());
        };
        send(packet(1, vec![record(1), record(2)], 7));
        until(|| endpoint.counters().received == 1);
        let out = drain_worker_diagnostics();
        assert_eq!(out.iter().map(|o| o.dropped).sum::<u64>(), 7);
        assert_eq!(out[0].owner, "owner-A");
        assert_eq!(out[0].record.tick, 0);
        assert!(out.iter().any(|o| o.owner == "owner-B" && o.dropped == 0));
        assert!(
            out.iter().any(|o| o.owner == "owner-A"
                && o.job.as_deref() == Some("host-A")
                && o.dropped == 0)
        );
        assert_eq!(
            drain_worker_diagnostics()
                .iter()
                .map(|o| o.dropped)
                .sum::<u64>(),
            0
        );
        send(packet(2, vec![record(99)], 11));
        until(|| endpoint.counters().received == 2);
        let first = drain_worker_diagnostics();
        assert_eq!(first.iter().map(|o| o.dropped).sum::<u64>(), 11);
        {
            let mut r = registry().lock().unwrap();
            let e = r
                .entries
                .iter_mut()
                .find(|e| e.process == "process-loss")
                .unwrap();
            e.pending.front_mut().unwrap().0 = Instant::now() - Duration::from_secs(2);
        }
        assert_eq!(
            drain_worker_diagnostics()
                .iter()
                .map(|o| o.dropped)
                .sum::<u64>(),
            1
        );
        // A batch mixing an associated Job with one never associated: the
        // associated record is delivered at once; only the other waits and,
        // past its one-second bound, is the only loss.
        send(packet(3, vec![record(2), record(99)], 0));
        until(|| endpoint.counters().received == 3);
        let mixed = drain_worker_diagnostics();
        assert!(
            mixed
                .iter()
                .any(|o| o.job.as_deref() == Some("host-A") && o.dropped == 0)
        );
        assert!(mixed.iter().all(|o| o.dropped == 0));
        {
            let mut r = registry().lock().unwrap();
            let e = r
                .entries
                .iter_mut()
                .find(|e| e.process == "process-loss")
                .unwrap();
            assert_eq!(e.pending.len(), 1);
            assert_eq!(e.pending.front().unwrap().1.records.len(), 1);
            e.pending.front_mut().unwrap().0 = Instant::now() - Duration::from_secs(2);
        }
        assert_eq!(
            drain_worker_diagnostics()
                .iter()
                .map(|o| o.dropped)
                .sum::<u64>(),
            1
        );
        // Pending capacity rejects a real packet but still accounts its source loss.
        {
            let mut r = registry().lock().unwrap();
            let e = r
                .entries
                .iter_mut()
                .find(|e| e.process == "process-loss")
                .unwrap();
            for n in 0..256 {
                e.pending.push_back((
                    Instant::now(),
                    packet(3 + n, vec![record(99)], 0),
                    monotonic_ns(),
                ));
            }
        }
        send(packet(4, vec![record(2)], 13));
        until(|| endpoint.counters().received == 4);
        assert_eq!(
            drain_worker_diagnostics()
                .iter()
                .map(|o| o.dropped)
                .sum::<u64>(),
            14
        );
        set_worker_diagnostic_capture(None, 0, revision + 1);
    }
}
