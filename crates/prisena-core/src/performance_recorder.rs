//! Bounded Host recorder. Diagnostic input never enters the Workbench's authority state.
use crate::host_api::{PluginPerformanceRealm as Realm, PluginPerformanceRecord};
use crate::performance_capture::*;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex},
    time::Instant,
};

pub trait PerformanceClock: Send + Sync {
    fn now_us(&self) -> u64;
}
pub struct MonotonicPerformanceClock(Instant);
impl Default for MonotonicPerformanceClock {
    fn default() -> Self {
        Self(Instant::now())
    }
}
impl PerformanceClock for MonotonicPerformanceClock {
    fn now_us(&self) -> u64 {
        self.0.elapsed().as_micros().min(u64::MAX as u128) as u64
    }
}
const HOST: usize = 64;
const WORKER: usize = 65;
const SOURCES: usize = 66;
const WATCH_US: u64 = 30_000_000;
const RECORD_US: u64 = 60_000_000;
const EXTEND_US: u64 = 600_000_000;
const STOP_US: u64 = 1_000_000;
const FROZEN_US: u64 = 600_000_000;
const CLOCK_SLOP_US: f64 = 5000.0;
#[derive(Clone, Copy)]
struct Bucket {
    tokens: f64,
    last: u64,
    burst: f64,
    rate: f64,
}
impl Bucket {
    fn new(now: u64, burst: f64, rate: f64) -> Self {
        Self {
            tokens: burst,
            last: now,
            burst,
            rate,
        }
    }
    fn take(&mut self, now: u64) -> bool {
        self.tokens = (self.tokens + (now.saturating_sub(self.last) as f64 / 1e6) * self.rate)
            .min(self.burst);
        self.last = now;
        if self.tokens < 1.0 {
            false
        } else {
            self.tokens -= 1.0;
            true
        }
    }
}
#[derive(Default)]
struct Ids {
    values: BTreeMap<String, u32>,
    next: u32,
    limit: usize,
}
impl Ids {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            ..Self::default()
        }
    }
    fn get(&mut self, value: Option<&str>, coverage: &mut PerformanceCoverageV1) -> u32 {
        let Some(value) = value else { return 0 };
        if let Some(n) = self.values.get(value) {
            return *n;
        }
        if value.len() > 96 || self.values.len() == self.limit {
            coverage.identity_overflow += 1;
            return 0;
        }
        self.next += 1;
        self.values.insert(value.to_owned(), self.next);
        self.next
    }
}
struct Identities {
    windows: Ids,
    attempts: Ids,
    jobs: Ids,
    epochs: Ids,
    providers: Ids,
}
impl Default for Identities {
    fn default() -> Self {
        Self {
            windows: Ids::new(16),
            attempts: Ids::new(4096),
            jobs: Ids::new(4096),
            epochs: Ids::new(64),
            providers: Ids::new(16),
        }
    }
}
struct RealmState {
    skipped_entries: u64,
    clock: u16,
    label: String,
    instance: String,
    last: u32,
    closed: bool,
    finalized: bool,
    bucket: Bucket,
    probe_bucket: Bucket,
    alignment: Option<(f64, f64)>,
    tickets: VecDeque<(u32, u64, u64)>,
}
#[derive(Clone)]
struct Stored {
    stream_id: u32,
    stream_open: bool,
    local_clock: bool,
    record: PerformanceCaptureRecordV1,
    at: u64,
    source: usize,
    bulk: bool,
}
struct WatchParticipant {
    instance: Option<String>,
    finalized: bool,
}
struct WatchSnapshot {
    sequence: u32,
    cutoff: u64,
    participants: BTreeMap<String, WatchParticipant>,
}
struct Active {
    owner: String,
    environment: Option<PerformanceCaptureEnvironmentV1>,
    generation: u64,
    phase: PerformanceCapturePhaseV1,
    origin: u64,
    cutoff: Option<u64>,
    stop_started: Option<u64>,
    extend: bool,
    extended: bool,
    records: VecDeque<Stored>,
    occupied: [usize; SOURCES],
    bulk: [usize; SOURCES],
    realms: Vec<RealmState>,
    ids: Identities,
    host_rate: Bucket,
    worker_rate: Bucket,
    worker_stream_seen: bool,
    coverage: PerformanceCoverageV1,
    end_reason: PerformanceCaptureEndReasonV1,
    jobs_started: u32,
    jobs: BTreeSet<String>,
    worker_seen: BTreeMap<(u32, u8), u64>,
    worker_scopes: BTreeMap<(u16, u32, u64, u8), (u32, u64)>,
    next_stream_id: u32,
    ticket: u32,
    clocks: Vec<PerformanceClockWindowV1>,
    retired_realms: BTreeSet<String>,
    snapshot_sequence: u32,
    watch_snapshot: Option<WatchSnapshot>,
}
impl Active {
    fn new(
        owner: &str,
        generation: u64,
        phase: PerformanceCapturePhaseV1,
        now: u64,
        extend: bool,
    ) -> Self {
        let mut ids = Identities::default();
        ids.windows
            .get(Some(owner), &mut PerformanceCoverageV1::default());
        Self {
            owner: owner.into(),
            environment: None,
            generation,
            phase,
            origin: now,
            cutoff: None,
            stop_started: None,
            extend,
            extended: false,
            records: VecDeque::with_capacity(if phase == PerformanceCapturePhaseV1::Watching {
                20000
            } else {
                40000
            }),
            occupied: [0; SOURCES],
            bulk: [0; SOURCES],
            realms: Vec::new(),
            ids,
            host_rate: Bucket::new(now, 1000.0, 200.0),
            worker_rate: Bucket::new(now, 1000.0, 200.0),
            worker_stream_seen: false,
            coverage: PerformanceCoverageV1::default(),
            end_reason: PerformanceCaptureEndReasonV1::Deadline,
            jobs_started: 0,
            jobs: BTreeSet::new(),
            worker_seen: BTreeMap::new(),
            worker_scopes: BTreeMap::new(),
            next_stream_id: 0,
            ticket: 0,
            clocks: Vec::new(),
            retired_realms: BTreeSet::new(),
            snapshot_sequence: 0,
            watch_snapshot: None,
        }
    }
    fn facts(&self, now: u64, watch: bool) -> PerformanceCaptureFactsV1 {
        PerformanceCaptureFactsV1 {
            mode: if watch {
                PerformanceCaptureModeV1::Watching
            } else {
                PerformanceCaptureModeV1::Recording
            },
            end_reason: if watch {
                PerformanceCaptureEndReasonV1::WatchingSnapshot
            } else {
                self.end_reason
            },
            duration_us: if watch {
                now.saturating_sub(self.origin).min(WATCH_US)
            } else {
                self.cutoff.unwrap_or(now).saturating_sub(self.origin)
            },
            extended: self.extended,
            eligible_jobs_started: self.jobs_started,
            eligible_jobs_pending: self.jobs.len() as u32,
        }
    }
    fn clock_windows(&self) -> Vec<PerformanceClockWindowV1> {
        self.clocks.clone()
    }
    fn new_clock(&mut self, label: &str) -> u16 {
        let clock = self.clocks.len() as u16 + 2;
        let window = self.ids.windows.get(Some(label), &mut self.coverage) as u16;
        self.clocks.push(PerformanceClockWindowV1 {
            clock,
            window,
            aligned: false,
            uncertainty_us: None,
            environment: None,
        });
        clock
    }
    fn prune(&mut self, now: u64) {
        if self.phase != PerformanceCapturePhaseV1::Watching {
            return;
        }
        let now = self
            .watch_snapshot
            .as_ref()
            .map_or(now, |snapshot| snapshot.cutoff.min(now));
        self.records.retain(|r| {
            if r.at
                .saturating_add(if r.stream_open { EXTEND_US } else { WATCH_US })
                < now
            {
                self.occupied[r.source] -= 1;
                if r.bulk {
                    self.bulk[r.source] -= 1;
                }
                false
            } else {
                true
            }
        });
        self.worker_seen
            .retain(|_, at| at.saturating_add(WATCH_US) >= now);
        let open: BTreeSet<_> = self
            .records
            .iter()
            .filter(|r| r.stream_open)
            .map(|r| r.stream_id)
            .collect();
        self.worker_scopes
            .retain(|_, (id, at)| at.saturating_add(WATCH_US) >= now || open.contains(id));
        // Identity tables have fixed capacity even across unlimited churn. Full tables
        // yield ordinal zero until the next generation; this is explicit coverage.
    }
    fn realm(&mut self, label: &str, instance: &str, now: u64) -> Option<usize> {
        if let Some(i) = self
            .realms
            .iter()
            .position(|r| r.label == label && r.instance == instance)
        {
            return Some(i);
        }
        if self.retired_realms.contains(instance) {
            return None;
        }
        // Registration comes only through a clock probe, never a submitted segment.
        // Retired realm identities cannot be resurrected by late delivery.
        if let Some(i) = self.realms.iter().position(|r| r.label == label) {
            if self.realms[i].closed || self.retired_realms.len() == 64 {
                return None;
            }
            self.retired_realms.insert(self.realms[i].instance.clone());
            let bucket = self.realms[i].bucket;
            let probe_bucket = self.realms[i].probe_bucket;
            let clock = self.new_clock(label);
            self.realms[i] = RealmState {
                skipped_entries: 0,
                clock,
                label: label.into(),
                instance: instance.into(),
                last: 0,
                closed: false,
                finalized: false,
                bucket,
                probe_bucket,
                alignment: None,
                tickets: VecDeque::new(),
            };
            return Some(i);
        }
        if self.realms.len() == HOST {
            self.coverage.quota_exceeded += 1;
            return None;
        }
        let clock = self.new_clock(label);
        self.realms.push(RealmState {
            skipped_entries: 0,
            clock,
            label: label.into(),
            instance: instance.into(),
            last: 0,
            closed: false,
            finalized: false,
            bucket: Bucket::new(now, 4.0, 1.0),
            probe_bucket: Bucket::new(now, 8.0, 1.0),
            alignment: None,
            tickets: VecDeque::new(),
        });
        Some(self.realms.len() - 1)
    }
    fn insert(
        &mut self,
        record: PerformanceCaptureRecordV1,
        source: usize,
        now: u64,
        event_at: u64,
        total_limit: usize,
    ) -> bool {
        self.prune(now);
        let Some(profile) = plugin_performance_stage_profile(record.stage) else {
            return false;
        };
        let bulk = profile.class == PerformanceClass::Bulk;
        let quota = if source < HOST { 8000 } else { 10000 };
        let webview_total: usize = self.occupied[..HOST].iter().sum();
        if self.records.len() >= total_limit
            || self.occupied[source] >= quota
            || (source < HOST && webview_total >= 20000)
            || (bulk && self.bulk[source] >= quota / 2)
        {
            self.coverage.quota_exceeded += 1;
            return false;
        }
        if self.phase == PerformanceCapturePhaseV1::Watching
            && event_at.saturating_add(WATCH_US) < now
        {
            self.coverage.outside_window += 1;
            return false;
        }
        if record.provider != 0
            && record.epoch != 0
            && let Some(e) = self.environment.as_mut()
            && let Some(p) = e
                .selected_plugins
                .iter_mut()
                .find(|p| p.provider == record.provider)
            && !p.epochs.contains(&record.epoch)
            && p.epochs.len() < 64
        {
            p.epochs.push(record.epoch);
        }
        self.occupied[source] += 1;
        if bulk {
            self.bulk[source] += 1;
        }
        let local_clock = source < HOST && self.realms[source].alignment.is_none();
        self.records.push_back(Stored {
            stream_id: 0,
            stream_open: false,
            local_clock,
            record,
            source,
            at: event_at,
            bulk,
        });
        true
    }
}
#[derive(Clone)]
pub struct FrozenPerformanceCapture {
    pub facts: PerformanceCaptureFactsV1,
    pub environment: Option<PerformanceCaptureEnvironmentV1>,
    pub clocks: Vec<PerformanceClockWindowV1>,
    pub owner: String,
    pub token: String,
    pub expires: u64,
    pub records: Arc<Vec<PerformanceCaptureRecordV1>>,
    pub preview: PerformanceCapturePreviewV1,
}
struct StderrRealm {
    owner: String,
    label: String,
    instance: String,
    last: u32,
    bucket: Bucket,
    probe_bucket: Bucket,
}
struct State {
    stderr: Vec<StderrRealm>,
    stderr_retired: BTreeSet<(String, String)>,
    ingress_saturated: bool,
    sequence: u64,
    generation: u64,
    active: Option<Active>,
    frozen: Option<FrozenPerformanceCapture>,
    flush: Option<(String, PerformanceCaptureFlushV1)>,
    blocked: BTreeSet<String>,
}
pub struct PerformanceRecorder {
    clock: Arc<dyn PerformanceClock>,
    state: Mutex<State>,
}
impl PerformanceRecorder {
    pub fn new(clock: Arc<dyn PerformanceClock>) -> Self {
        Self {
            clock,
            state: Mutex::new(State {
                stderr: Vec::new(),
                stderr_retired: BTreeSet::new(),
                ingress_saturated: false,
                sequence: 1,
                generation: 0,
                active: None,
                frozen: None,
                flush: None,
                blocked: BTreeSet::new(),
            }),
        }
    }
    pub fn now_us(&self) -> u64 {
        self.clock.now_us()
    }
    pub fn has_deadlines(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|s| s.active.is_some() || s.frozen.is_some())
    }
    pub fn collecting(&self) -> bool {
        self.state.lock().is_ok_and(|s| s.active.is_some())
    }
    pub fn active_identity(&self) -> Option<(String, u64)> {
        self.state
            .lock()
            .ok()?
            .active
            .as_ref()
            .map(|a| (a.owner.clone(), a.generation))
    }
    pub fn note_worker_tail_unavailable(&self) {
        if let Ok(mut s) = self.state.lock()
            && let Some(a) = &mut s.active
        {
            a.coverage.worker_tail_unavailable =
                a.coverage.worker_tail_unavailable.saturating_add(1);
        }
    }
    pub fn worker_gate_view(&self) -> (u64, Option<(String, u64)>) {
        self.state
            .lock()
            .map(|s| {
                (
                    s.sequence,
                    s.active
                        .as_ref()
                        .filter(|a| a.phase != PerformanceCapturePhaseV1::Stopping)
                        .map(|a| (a.owner.clone(), a.generation)),
                )
            })
            .unwrap_or((u64::MAX, None))
    }
    pub fn sequence(&self) -> u64 {
        self.state.lock().map_or(0, |s| s.sequence)
    }
    pub fn view(&self, owner: &str, stderr: bool) -> PerformanceCaptureStateView {
        let Ok(s) = self.state.lock() else {
            return empty_view(stderr);
        };
        let active = s.active.as_ref();
        let frozen = s.frozen.as_ref().filter(|f| f.owner == owner);
        PerformanceCaptureStateView {
            state_sequence: s.sequence,
            capture_generation: active.map_or(0, |a| a.generation),
            phase: active.map_or(PerformanceCapturePhaseV1::Off, |a| a.phase),
            stderr_mode: stderr,
            recorded_here: active.is_some_and(|a| a.owner == owner),
            extend_until_jobs_settle: active.is_some_and(|a| a.extend),
            recording_available: true,
            watching_available: true,
            frozen_records: frozen.map_or(0, |f| f.records.len() as u32),
            capture_token: frozen.map(|f| f.token.clone()),
            end_reason: frozen.map(|f| f.facts.end_reason),
        }
    }
    pub fn control(
        &self,
        owner: &str,
        request: PerformanceCaptureControlRequestV1,
    ) -> Result<(), &'static str> {
        self.control_with_targets(owner, request, &[])?;
        self.tick();
        Ok(())
    }
    pub fn control_with_targets(
        &self,
        owner: &str,
        request: PerformanceCaptureControlRequestV1,
        targets: &[String],
    ) -> Result<(), &'static str> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| "performanceCaptureUnavailable")?;
        // A control timestamp belongs to the generation protected by this lock.
        let now = self.now_us();
        match request {
            PerformanceCaptureControlRequestV1::Record { .. }
            | PerformanceCaptureControlRequestV1::Watch => {
                if s.active
                    .as_ref()
                    .is_some_and(|a| a.phase != PerformanceCapturePhaseV1::Watching)
                {
                    return Err("performanceCaptureBusy");
                }
                if s.active.as_ref().is_some_and(|a| a.owner != owner) {
                    return Err("performanceCaptureOutOfScope");
                }
                let (phase, extend) = match request {
                    PerformanceCaptureControlRequestV1::Record {
                        extend_until_jobs_settle,
                    } => (
                        PerformanceCapturePhaseV1::Recording,
                        extend_until_jobs_settle,
                    ),
                    _ => (PerformanceCapturePhaseV1::Watching, false),
                };
                if phase == PerformanceCapturePhaseV1::Recording
                    && s.frozen
                        .as_ref()
                        .is_some_and(|f| f.owner != owner && f.expires > now)
                {
                    return Err("performanceCaptureOutOfScope");
                }
                if phase == PerformanceCapturePhaseV1::Recording {
                    s.frozen = None
                }
                s.generation = s
                    .generation
                    .checked_add(1)
                    .filter(|g| *g <= MAX_CAPTURE_GENERATION)
                    .ok_or("performanceGenerationExhausted")?;
                s.active = Some(Active::new(owner, s.generation, phase, now, extend));
                s.flush = None;
                s.blocked.remove(owner);
                s.ingress_saturated = false;
                s.stderr.retain(|r| r.owner != owner);
                s.stderr_retired.retain(|(o, _)| o != owner);
                s.sequence += 1;
            }
            PerformanceCaptureControlRequestV1::Stop => {
                let Some(a) = s.active.as_mut() else {
                    return Ok(());
                };
                if a.owner != owner {
                    return Err("performanceCaptureOutOfScope");
                }
                if a.phase == PerformanceCapturePhaseV1::Watching {
                    s.active = None;
                    s.flush = None;
                    s.sequence += 1
                } else if a.phase == PerformanceCapturePhaseV1::Recording {
                    if now < a.origin {
                        return Err("performanceCaptureUnavailable");
                    }
                    a.end_reason = PerformanceCaptureEndReasonV1::Manual;
                    a.phase = PerformanceCapturePhaseV1::Stopping;
                    a.cutoff = Some(now);
                    a.stop_started = Some(now);
                    for r in &mut a.realms {
                        r.finalized = false;
                        r.bucket = Bucket::new(now, 4.0, 1.0);
                    }
                    s.flush = Some((
                        owner.into(),
                        PerformanceCaptureFlushV1 {
                            capture_generation: a.generation,
                            snapshot_sequence: None,
                        },
                    ));
                    s.sequence += 1
                }
            }
            PerformanceCaptureControlRequestV1::SaveWatch { capture_generation } => {
                if s.frozen
                    .as_ref()
                    .is_some_and(|f| f.owner != owner && f.expires > now)
                {
                    return Err("performanceCaptureOutOfScope");
                }
                let Some(a) = s.active.as_mut() else {
                    return Err("performanceCaptureInactive");
                };
                if a.owner != owner
                    || a.generation != capture_generation
                    || a.phase != PerformanceCapturePhaseV1::Watching
                {
                    return Err("performanceCaptureOutOfScope");
                }
                if a.watch_snapshot.is_some() {
                    return Err("performanceCaptureBusy");
                }
                if now < a.origin {
                    return Err("performanceCaptureUnavailable");
                }
                a.prune(now);
                a.snapshot_sequence = a
                    .snapshot_sequence
                    .checked_add(1)
                    .ok_or("performanceCaptureUnavailable")?;
                let mut participants = BTreeMap::new();
                for label in targets
                    .iter()
                    .chain(a.realms.iter().filter(|r| !r.closed).map(|r| &r.label))
                {
                    if participants.len() >= 64 && !participants.contains_key(label) {
                        a.coverage.quota_exceeded += 1;
                        continue;
                    }
                    let instance = a
                        .realms
                        .iter()
                        .find(|r| r.label == *label && !r.closed)
                        .map(|r| r.instance.clone());
                    participants
                        .entry(label.clone())
                        .or_insert(WatchParticipant {
                            instance,
                            finalized: false,
                        });
                }
                a.watch_snapshot = Some(WatchSnapshot {
                    sequence: a.snapshot_sequence,
                    cutoff: now,
                    participants,
                });
                s.flush = Some((
                    owner.into(),
                    PerformanceCaptureFlushV1 {
                        capture_generation: a.generation,
                        snapshot_sequence: Some(a.snapshot_sequence),
                    },
                ));
                s.sequence += 1;
            }
            PerformanceCaptureControlRequestV1::Discard { capture_token } => {
                if !s
                    .frozen
                    .as_ref()
                    .is_some_and(|f| f.owner == owner && f.token == capture_token)
                {
                    return Err("performanceCaptureExpired");
                };
                s.frozen = None;
                s.sequence += 1
            }
        }
        Ok(())
    }
    pub fn set_environment(
        &self,
        owner: &str,
        mut environment: PerformanceCaptureEnvironmentV1,
        identities: Vec<PerformanceProviderIdentity>,
    ) {
        if let Ok(mut s) = self.state.lock()
            && let Some(a) = s.active.as_mut().filter(|a| a.owner == owner)
        {
            for identity in identities.into_iter().take(32) {
                if let Some(p) = environment
                    .selected_plugins
                    .iter_mut()
                    .find(|p| p.plugin_id == identity.plugin_id)
                {
                    p.provider = a
                        .ids
                        .providers
                        .get(Some(&identity.provider_id), &mut a.coverage)
                        as u16;
                    let epoch = a
                        .ids
                        .epochs
                        .get(identity.epoch_reference.as_deref(), &mut a.coverage)
                        as u16;
                    if epoch != 0 {
                        p.epochs.push(epoch)
                    }
                }
            }
            a.environment = Some(environment);
        }
    }
    pub fn tick(&self) {
        let now = self.now_us();
        let Ok(mut s) = self.state.lock() else { return };
        if s.frozen.as_ref().is_some_and(|f| f.expires <= now) {
            s.frozen = None;
            s.sequence += 1
        }
        let Some(a) = s.active.as_mut() else { return };
        a.prune(now);
        if a.watch_snapshot.as_ref().is_some_and(|snapshot| {
            now >= snapshot.cutoff.saturating_add(STOP_US)
                || (!a.worker_stream_seen && snapshot.participants.values().all(|r| r.finalized))
        }) {
            let snapshot = a.watch_snapshot.take().expect("checked snapshot");
            let mut coverage = a.coverage;
            coverage.missing_final += snapshot
                .participants
                .values()
                .filter(|r| !r.finalized)
                .count() as u64;
            let records = a
                .records
                .iter()
                .filter(|r| {
                    (r.at >= snapshot.cutoff.saturating_sub(WATCH_US) && r.at <= snapshot.cutoff)
                        || (r.stream_id != 0
                            && r.record.start_us.is_some_and(|start| {
                                start as i128 + a.origin as i128 <= snapshot.cutoff as i128
                            })
                            && (r.stream_open || r.at >= snapshot.cutoff.saturating_sub(WATCH_US)))
                })
                .cloned()
                .collect();
            let frozen = freeze(
                &a.owner,
                records,
                coverage,
                now,
                Some(
                    snapshot
                        .cutoff
                        .saturating_sub(a.origin)
                        .saturating_sub(WATCH_US) as i64,
                ),
                FreezeMetadata {
                    environment: a.environment.clone(),
                    clocks: a.clock_windows(),
                    facts: a.facts(snapshot.cutoff, true),
                },
            )
            .ok();
            a.prune(now);
            s.frozen = frozen;
            s.sequence += 1;
        }
        let Some(a) = s.active.as_mut() else { return };
        if a.phase == PerformanceCapturePhaseV1::Recording
            && a.extend
            && !a.jobs.is_empty()
            && now >= a.origin.saturating_add(RECORD_US)
        {
            a.extended = true;
        }
        if a.phase == PerformanceCapturePhaseV1::Recording
            && (now >= a.origin.saturating_add(EXTEND_US)
                || (now >= a.origin.saturating_add(RECORD_US) && (!a.extend || a.jobs.is_empty())))
        {
            let cutoff = if now >= a.origin.saturating_add(EXTEND_US) {
                a.origin.saturating_add(EXTEND_US)
            } else if !a.extended {
                a.origin.saturating_add(RECORD_US).min(now)
            } else {
                now
            };
            a.end_reason = if cutoff == a.origin.saturating_add(EXTEND_US) {
                PerformanceCaptureEndReasonV1::ExtensionLimit
            } else if a.extended {
                PerformanceCaptureEndReasonV1::JobsSettled
            } else {
                PerformanceCaptureEndReasonV1::Deadline
            };
            a.phase = PerformanceCapturePhaseV1::Stopping;
            a.cutoff = Some(cutoff);
            a.stop_started = Some(now);
            for r in &mut a.realms {
                r.finalized = false;
                r.bucket = Bucket::new(now, 4.0, 1.0);
            }
            let flush = (
                a.owner.clone(),
                PerformanceCaptureFlushV1 {
                    capture_generation: a.generation,
                    snapshot_sequence: None,
                },
            );
            s.flush = Some(flush);
            s.sequence += 1;
        }
        if s.active.as_ref().is_some_and(|a| {
            a.phase == PerformanceCapturePhaseV1::Stopping
                && (a
                    .stop_started
                    .is_some_and(|started| now >= started.saturating_add(STOP_US))
                    || (!a.worker_stream_seen
                        && !a.realms.is_empty()
                        && a.realms.iter().all(|r| r.finalized || r.closed)))
        }) && let Some(mut a) = s.active.take()
        {
            a.coverage.missing_final += a
                .realms
                .iter()
                .filter(|r| !r.finalized && !r.closed)
                .count() as u64;
            let facts = a.facts(now, false);
            let owner = a.owner.clone();
            let coverage = a.coverage;
            let environment = a.environment.take();
            let clocks = a.clock_windows();
            let stored = std::mem::take(&mut a.records);
            drop(a);
            s.frozen = freeze(
                &owner,
                stored.into_iter().collect(),
                coverage,
                now,
                None,
                FreezeMetadata {
                    environment,
                    clocks,
                    facts,
                },
            )
            .ok();
            s.sequence += 1;
        }
    }
    pub fn take_flush(&self) -> Option<(String, PerformanceCaptureFlushV1)> {
        self.state.lock().ok()?.flush.take()
    }
    pub fn frozen(&self, owner: &str, token: &str) -> Option<FrozenPerformanceCapture> {
        self.state
            .lock()
            .ok()?
            .frozen
            .as_ref()
            .filter(|f| f.owner == owner && f.token == token && f.expires > self.now_us())
            .cloned()
    }
    pub fn retire_owner(&self, owner: &str) {
        let Ok(mut s) = self.state.lock() else { return };
        s.stderr.retain(|r| r.owner != owner && r.label != owner);
        if let Some(a) = s.active.as_mut() {
            for realm in a.realms.iter_mut().filter(|r| r.label == owner) {
                realm.closed = true;
            }
        }
        s.stderr_retired.retain(|(o, _)| o != owner);
        s.blocked.remove(owner);
        if s.active.as_ref().is_some_and(|a| a.owner == owner) {
            s.active = None;
            s.sequence += 1;
            s.blocked.remove(owner);
        }
        if s.frozen.as_ref().is_some_and(|f| f.owner == owner) {
            s.frozen = None;
            s.sequence += 1
        }
    }
    pub fn job_started(&self, owner: &str, job: &str) {
        if !self.collecting() {
            return;
        }
        let now = self.now_us();
        let Ok(mut s) = self.state.lock() else { return };
        if let Some(a) = s.active.as_mut().filter(|a| {
            a.owner == owner
                && a.extend
                && a.phase == PerformanceCapturePhaseV1::Recording
                && now < a.origin.saturating_add(RECORD_US)
        }) {
            if a.jobs.len() < 4096 && job.len() <= 96 {
                if a.jobs.insert(job.into()) {
                    a.jobs_started += 1;
                }
            } else {
                a.coverage.identity_overflow += 1;
            }
        }
    }
    pub fn job_settled(&self, owner: &str, job: &str) {
        if !self.collecting() {
            return;
        }
        self.tick();
        if let Ok(mut s) = self.state.lock()
            && let Some(a) = s.active.as_mut().filter(|a| a.owner == owner)
        {
            a.jobs.remove(job);
        }
        self.tick()
    }
    /// Oversized/unparseable ingress cannot identify a trusted realm. Disable this
    /// owner's diagnostic endpoint until a new capture generation; never fence it.
    pub fn close_input(&self, owner: &str) {
        if let Ok(mut s) = self.state.lock() {
            if s.blocked.len() < 64 || s.blocked.contains(owner) {
                s.blocked.insert(owner.into());
            } else {
                s.ingress_saturated = true;
            }
            if let Some(a) = s.active.as_mut().filter(|a| a.owner == owner) {
                a.coverage.invalid += 1;
                a.coverage.closed_realms += 1;
                for r in &mut a.realms {
                    r.closed = true
                }
            }
        }
    }
    pub fn clock_probe(
        &self,
        owner: &str,
        label: &str,
        request: PerformanceClockProbeRequestV1,
    ) -> Option<PerformanceClockProbeReplyV1> {
        let receive = self.now_us();
        let mut s = self.state.lock().ok()?;
        if s.ingress_saturated || s.blocked.contains(owner) {
            return None;
        }
        if request.capture_generation == 0 {
            let i = if let Some(i) = s
                .stderr
                .iter()
                .position(|r| r.owner == owner && r.label == label)
            {
                if s.stderr[i].instance != request.realm_instance {
                    if s.stderr_retired
                        .contains(&(owner.to_owned(), request.realm_instance.clone()))
                        || s.stderr_retired.len() >= 64
                    {
                        return None;
                    }
                    let previous = s.stderr[i].instance.clone();
                    s.stderr_retired.insert((owner.into(), previous));
                    s.stderr[i].instance = request.realm_instance;
                    s.stderr[i].last = 0;
                }
                i
            } else {
                if s.stderr.len() >= 64 {
                    return None;
                }
                s.stderr.push(StderrRealm {
                    owner: owner.into(),
                    label: label.into(),
                    instance: request.realm_instance,
                    last: 0,
                    bucket: Bucket::new(receive, 4.0, 1.0),
                    probe_bucket: Bucket::new(receive, 8.0, 1.0),
                });
                s.stderr.len() - 1
            };
            if !s.stderr[i].probe_bucket.take(receive) {
                return None;
            }
            return Some(PerformanceClockProbeReplyV1 {
                capture_generation: 0,
                ticket: 0,
                host_receive_us: 0,
                host_send_us: 0,
            });
        }
        let a = s
            .active
            .as_mut()
            .filter(|a| a.owner == owner && a.generation == request.capture_generation)?;
        let receive_offset = receive.checked_sub(a.origin)?;
        let i = a.realm(label, &request.realm_instance, receive)?;
        if a.realms[i].closed || !a.realms[i].probe_bucket.take(receive) {
            return None;
        }
        a.ticket = a.ticket.checked_add(1)?;
        let send = self.now_us();
        let send_offset = send
            .checked_sub(a.origin)
            .filter(|send| *send >= receive_offset)?;
        let realm = &mut a.realms[i];
        if realm.tickets.len() == 8 {
            realm.tickets.pop_front();
        }
        realm
            .tickets
            .push_back((a.ticket, receive_offset, send_offset));
        Some(PerformanceClockProbeReplyV1 {
            capture_generation: a.generation,
            ticket: a.ticket,
            host_receive_us: receive_offset,
            host_send_us: send_offset,
        })
    }
    pub fn stderr_segment(
        &self,
        owner: &str,
        label: &str,
        request: &PerformanceSegmentRequestV1,
    ) -> PerformanceSegmentDispositionV1 {
        let now = self.now_us();
        let Ok(mut s) = self.state.lock() else {
            return PerformanceSegmentDispositionV1::Closed;
        };
        if s.ingress_saturated || s.blocked.contains(owner) {
            return PerformanceSegmentDispositionV1::Closed;
        }
        if request.environment.is_some_and(|e| !e.valid())
            || request.skipped_entries > MAX_EXPORT_COUNT
            || (request.skipped_entries_saturated && request.skipped_entries != MAX_EXPORT_COUNT)
            || !request
                .records
                .iter()
                .all(PerformanceSegmentRecordV1::valid)
        {
            if s.blocked.len() < 64 || s.blocked.contains(owner) {
                s.blocked.insert(owner.into());
            } else {
                s.ingress_saturated = true;
            }
            return PerformanceSegmentDispositionV1::Invalid;
        }
        let Some(r) = s
            .stderr
            .iter_mut()
            .find(|r| r.owner == owner && r.label == label && r.instance == request.realm_instance)
        else {
            return PerformanceSegmentDispositionV1::Inactive;
        };
        if request.sequence <= r.last {
            return PerformanceSegmentDispositionV1::Duplicate;
        }
        if !r.bucket.take(now) {
            return PerformanceSegmentDispositionV1::RateLimited;
        }
        r.last = request.sequence;
        PerformanceSegmentDispositionV1::Accepted
    }
    pub fn segment(
        &self,
        owner: &str,
        label: &str,
        request: PerformanceSegmentRequestV1,
    ) -> PerformanceSegmentReceiptV1 {
        self.tick();
        let total = request.records.len() as u32;
        let receipt = |disposition, accepted| PerformanceSegmentReceiptV1 {
            disposition,
            accepted_records: accepted,
            dropped_records: total.saturating_sub(accepted),
        };
        let now = self.now_us();
        let Ok(mut s) = self.state.lock() else {
            return receipt(PerformanceSegmentDispositionV1::Closed, 0);
        };
        if s.ingress_saturated || s.blocked.contains(owner) {
            return receipt(PerformanceSegmentDispositionV1::Closed, 0);
        }
        let frozen_len = s.frozen.as_ref().map_or(0, |f| f.records.len());
        let Some(a) = s.active.as_mut() else {
            return receipt(PerformanceSegmentDispositionV1::Inactive, 0);
        };
        if a.owner != owner {
            a.coverage.other_owner_records += total as u64;
            return receipt(PerformanceSegmentDispositionV1::OutOfScope, 0);
        }
        if a.generation != request.capture_generation {
            return receipt(PerformanceSegmentDispositionV1::Inactive, 0);
        }
        let Some(i) = a
            .realms
            .iter()
            .position(|r| r.label == label && r.instance == request.realm_instance)
        else {
            return receipt(PerformanceSegmentDispositionV1::Inactive, 0);
        };
        if a.realms[i].closed {
            return receipt(PerformanceSegmentDispositionV1::Closed, 0);
        }
        if request.sequence == 0
            || request.snapshot_sequence == Some(0)
            || request.dropped > 1_000_000
            || request.skipped_entries > MAX_EXPORT_COUNT
            || (request.skipped_entries_saturated && request.skipped_entries != MAX_EXPORT_COUNT)
            || request.records.len() > 256
            || request.clock_probes.len() > 8
            || request.environment.is_some_and(|e| !e.valid())
            || !request
                .records
                .iter()
                .all(PerformanceSegmentRecordV1::valid)
        {
            a.realms[i].closed = true;
            a.coverage.invalid += 1;
            a.coverage.closed_realms += 1;
            return receipt(PerformanceSegmentDispositionV1::Invalid, 0);
        }
        if request.sequence <= a.realms[i].last {
            a.coverage.duplicate += total as u64;
            return receipt(PerformanceSegmentDispositionV1::Duplicate, 0);
        }
        if request.skipped_entries < a.realms[i].skipped_entries {
            a.realms[i].closed = true;
            a.coverage.invalid += 1;
            a.coverage.closed_realms += 1;
            return receipt(PerformanceSegmentDispositionV1::Invalid, 0);
        }
        if request.final_segment
            && let Some(snapshot) = a
                .watch_snapshot
                .as_mut()
                .filter(|snapshot| Some(snapshot.sequence) == request.snapshot_sequence)
            && let Some(participant) = snapshot.participants.get_mut(label)
            && participant
                .instance
                .as_deref()
                .is_none_or(|instance| instance == request.realm_instance)
        {
            participant
                .instance
                .get_or_insert_with(|| request.realm_instance.clone());
            participant.finalized = true;
        }
        a.coverage.missing_segments += (request.sequence - a.realms[i].last - 1) as u64;
        a.realms[i].last = request.sequence;
        a.coverage.local_overflow += request.dropped as u64;
        let skipped = a
            .coverage
            .skipped_entries
            .saturating_add(request.skipped_entries - a.realms[i].skipped_entries);
        a.realms[i].skipped_entries = request.skipped_entries;
        a.coverage.skipped_entries_saturated |=
            request.skipped_entries_saturated || skipped > MAX_EXPORT_COUNT;
        a.coverage.skipped_entries = skipped.min(MAX_EXPORT_COUNT);
        if !a.realms[i].bucket.take(now) {
            a.coverage.rate_limited += total as u64;
            return receipt(PerformanceSegmentDispositionV1::RateLimited, 0);
        }
        a.realms[i].finalized |=
            request.final_segment && a.phase == PerformanceCapturePhaseV1::Stopping;
        if let Some(environment) = request.environment {
            a.clocks[(a.realms[i].clock - 2) as usize].environment = Some(environment);
        }
        for p in request.clock_probes {
            let realm = &mut a.realms[i];
            if !realm
                .tickets
                .iter()
                .any(|t| *t == (p.ticket, p.host_receive_us, p.host_send_us))
            {
                continue;
            }
            let [send, receive] = [p.client_send_ms * 1000.0, p.client_receive_ms * 1000.0];
            let low = p.host_send_us as f64 - receive;
            let high = p.host_receive_us as f64 - send;
            if !send.is_finite()
                || !receive.is_finite()
                || receive < send
                || send.abs() > 9e15
                || receive.abs() > 9e15
                || p.host_send_us < p.host_receive_us
                || high < low
            {
                continue;
            }
            let uncertainty = (high - low) / 2.0 + 500.0;
            if uncertainty <= 5000.0 && realm.alignment.is_none_or(|(_, u)| uncertainty < u) {
                realm.alignment = Some(((high + low) / 2.0, uncertainty))
            }
        }
        if let Some((_, uncertainty)) = a.realms[i].alignment {
            let c = &mut a.clocks[(a.realms[i].clock - 2) as usize];
            c.aligned = true;
            c.uncertainty_us = Some(uncertainty.ceil() as u32);
        }
        let mut accepted = 0;
        for input in request.records {
            let end = input.end_offset_ms * 1000.0;
            let alignment = a.realms[i].alignment;
            if alignment.is_none() {
                // No proof means no trust in an alleged relative calendar value.
                // The client starts its local origin after this Host generation.
                let elapsed = now.saturating_sub(a.origin) as f64;
                // Receipt latency can vary between batches; it is not a clock proof.
                let plausible = end >= -CLOCK_SLOP_US && end <= elapsed + CLOCK_SLOP_US;
                if !plausible {
                    a.coverage.invalid += 1;
                    continue;
                }
            }
            let event_at = match alignment {
                Some((offset, uncertainty)) => {
                    let end_absolute = a.origin as f64 + end + offset;
                    if end_absolute < 0.0 || end_absolute > now as f64 + uncertainty {
                        a.coverage.invalid += 1;
                        continue;
                    }
                    end_absolute.round() as u64
                }
                None if a.phase == PerformanceCapturePhaseV1::Watching => {
                    a.coverage.unaligned_window += 1;
                    now
                }
                None => now,
            };
            if a.cutoff.is_some_and(|cut| {
                alignment
                    .is_none_or(|(offset, _)| end + offset > cut.saturating_sub(a.origin) as f64)
            }) {
                a.coverage.after_cutoff += 1;
                continue;
            }
            let profile = plugin_performance_stage_profile(input.stage).expect("validated stage");
            let start = if profile.kind == PerformanceKind::Span {
                end - input.duration_ms * 1000.0
            } else {
                end
            };
            let (start, placement) = match alignment {
                Some((offset, _)) => {
                    let n = (start + offset).round() as i64;
                    (
                        Some(n),
                        if n < 0 {
                            PerformancePlacementV1::BeforeCapture
                        } else {
                            PerformancePlacementV1::Placed
                        },
                    )
                }
                None => (
                    Some(start.round() as i64),
                    if start < 0.0 {
                        PerformancePlacementV1::BeforeCapture
                    } else {
                        PerformancePlacementV1::Unaligned
                    },
                ),
            };
            let record = PerformanceCaptureRecordV1 {
                seq: 0,
                realm: Realm::Webview,
                operation: input.operation,
                stage: input.stage,
                kind: profile.kind,
                placement,
                start_us: start,
                dur_us: (input.duration_ms * 1000.0).round() as u64,
                clock: a.realms[i].clock,
                window: a.ids.windows.get(Some(label), &mut a.coverage) as u16,
                attempt: a
                    .ids
                    .attempts
                    .get(input.attempt_id.as_deref(), &mut a.coverage),
                job: a.ids.jobs.get(input.job_id.as_deref(), &mut a.coverage),
                epoch: a
                    .ids
                    .epochs
                    .get(input.epoch_reference.as_deref(), &mut a.coverage)
                    as u16,
                provider: a
                    .ids
                    .providers
                    .get(input.provider_id.as_deref(), &mut a.coverage)
                    as u16,
                outcome: input.outcome,
                code: input.safe_code,
                bytes: performance_count(input.bytes, profile.bytes).0,
                calls: performance_count(input.calls, profile.calls).0,
                bytes_log2: performance_count(input.bytes, profile.bytes).1,
                calls_log2: performance_count(input.calls, profile.calls).1,
                lane_partial: None,
            };
            let limit = if a.phase == PerformanceCapturePhaseV1::Watching {
                20000
            } else {
                MAX_CAPTURE_RECORDS
            };
            if a.insert(
                record,
                i,
                now,
                event_at,
                limit.min(MAX_CAPTURE_RECORDS.saturating_sub(frozen_len)),
            ) {
                accepted += 1
            }
        }
        receipt(PerformanceSegmentDispositionV1::Accepted, accepted)
    }
    /// Streaming ingress has genuine native-clock starts and distinct scopes;
    /// terminal-only Worker observations retain their unplaced semantics.
    pub fn ingest_worker_stream(
        &self,
        input: prisena_format_plugin_host::WorkerDiagnosticObservation,
        native_now_ns: u64,
        anchor_recorder_us: u64,
    ) {
        use crate::host_api::{
            PluginPerformanceOperation as O, PluginPerformanceOutcome as Outcome,
            PluginPerformanceStage as S,
        };
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        let now = self.now_us();
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let frozen_len = state.frozen.as_ref().map_or(0, |f| f.records.len());
        let Some(a) = state.active.as_mut() else {
            return;
        };
        if a.generation != input.generation {
            return;
        }
        if a.owner != input.owner {
            a.coverage.other_owner_records += 1;
            return;
        }
        a.worker_stream_seen = true;
        a.coverage.local_overflow = a.coverage.local_overflow.saturating_add(input.dropped);
        // Loss/retirement invalidates inference about open scopes in this epoch.
        // Keep the genuine start, but never extend it to a later cutoff.
        let marker = input.record.edge == Edge::Partial && input.record.tick == 0;
        let closed = input.endpoint_closed;
        if (input.dropped > 0 || closed)
            && let Some(epoch) = a.ids.epochs.values.get(&input.epoch).copied()
        {
            for stored in a
                .records
                .iter_mut()
                .filter(|s| s.stream_open && s.record.epoch as u32 == epoch && s.source == WORKER)
            {
                stored.stream_open = !closed;
                stored.record.code = Some(PluginPerformanceCode::MissingEnd);
                stored.record.lane_partial = Some(true);
                if closed {
                    stored.at = now;
                }
            }
            if closed {
                for ((e, _, _, _), (_, at)) in &mut a.worker_scopes {
                    if *e as u32 == epoch {
                        *at = now;
                    }
                }
            }
        }
        if marker {
            if closed {
                a.coverage.closed_realms = a.coverage.closed_realms.saturating_add(1);
            }
            return;
        }
        if !(if input.native_startup.is_some() {
            a.host_rate.take(now)
        } else {
            a.worker_rate.take(now)
        }) {
            a.coverage.rate_limited += 1;
            return;
        }
        a.prune(now);
        if input.clock_proved
            && let Some(uncertainty) = input.clock_uncertainty_us
        {
            let uncertainty = uncertainty.min(u32::MAX as u64) as u32;
            if let Some(clock) = a.clocks.iter_mut().find(|c| c.clock == 1) {
                clock.uncertainty_us = Some(clock.uncertainty_us.unwrap_or(0).max(uncertainty));
            } else {
                a.clocks.push(PerformanceClockWindowV1 {
                    clock: 1,
                    window: 1,
                    aligned: true,
                    uncertainty_us: Some(uncertainty),
                    environment: None,
                });
            }
        }
        let r = input.record;
        let outcome = if r.flags & prisena_format_plugin_contract::worker_diagnostics::CANCELED != 0
        {
            Outcome::Canceled
        } else if r.flags & prisena_format_plugin_contract::worker_diagnostics::FAILED != 0 {
            Outcome::Failed
        } else {
            Outcome::Observed
        };
        let (stage, duration, bytes, calls, code) = match r.stage {
            D::Sandbox => (S::WorkerSandboxInit, 0, None, None, None),
            D::Hello => (S::WorkerHello, 0, None, None, None),
            D::Lanes => (S::WorkerLaneConnect, 0, None, None, None),
            D::Job => (S::WorkerPhaseExecute, 0, None, None, None),
            D::Finalize => (S::WorkerPhaseFinalize, 0, None, None, None),
            D::OpenSource => (S::WorkerPhaseOpenSource, 0, None, None, None),
            D::OpenCapture => (S::WorkerPhaseOpenCapture, 0, None, None, None),
            D::OpenDocument => (S::WorkerPhaseOpenDocument, 0, None, None, None),
            D::OpenRead => (S::WorkerOpenRead, r.value, None, None, None),
            D::OpenDecode => (S::WorkerOpenDecode, r.value, None, None, None),
            D::QueryPlan => (S::WorkerPhaseQueryPlan, 0, None, None, None),
            D::QueryExecute => (S::WorkerPhaseQueryExecute, 0, None, None, None),
            D::QueryEncode => (S::WorkerPhaseQueryEncode, 0, None, None, None),
            D::QueryMetrics => (S::WorkerPhaseQueryMetrics, 0, None, None, None),
            D::Queue if r.edge != Edge::Summary => (S::WorkerQueueInterval, 0, None, None, None),
            D::Queue => (
                S::WorkerQueueReasons,
                0,
                None,
                None,
                Some(match r.value {
                    1 => PluginPerformanceCode::QueueClassLimit,
                    2 => PluginPerformanceCode::QueueExecutionPermit,
                    3 => PluginPerformanceCode::QueueWeightedUnits,
                    4 => PluginPerformanceCode::QueueMemoryOvercommit,
                    5 => PluginPerformanceCode::QueueWindowRotation,
                    6 => PluginPerformanceCode::QueueProtectedHead,
                    _ => {
                        a.coverage.invalid += 1;
                        return;
                    }
                }),
            ),
            D::QueryReservation => (S::QueryReservationPeak, 0, Some(r.value), None, None),
            D::CohortReservation => (S::WorkerCohortReservationPeak, 0, Some(r.value), None, None),
            D::Spill if r.edge == Edge::Partial => (
                S::QuerySpill,
                0,
                None,
                None,
                Some(PluginPerformanceCode::NotObserved),
            ),
            D::Spill => (S::QuerySpill, 0, Some(r.auxiliary), Some(r.value), None),
            D::SpillRows => (S::QuerySpilledRows, 0, None, Some(r.value), None),
        };
        let stage = match input.native_startup {
            Some(prisena_format_plugin_host::NativeStartupStage::PosixSpawn) => S::NativePosixSpawn,
            Some(prisena_format_plugin_host::NativeStartupStage::LaneConnect) => {
                S::NativeLaneConnect
            }
            None => stage,
        };
        let source = if input.native_startup.is_some() {
            HOST
        } else {
            WORKER
        };
        if duration > 3_600_000_000
            || bytes.is_some_and(|n| n > MAX_EXPORT_COUNT)
            || calls.is_some_and(|n| n > MAX_EXPORT_COUNT)
        {
            a.coverage.invalid += 1;
            return;
        }
        let offset = r.tick as i128 - native_now_ns as i128;
        let placed =
            input.clock_proved && r.tick > 0 && (-3_600_000_000_000..=1_000_000).contains(&offset);
        let absolute = (anchor_recorder_us as i128 + offset / 1000)
            .max(0)
            .min(u64::MAX as i128) as u64;
        let event_at = if placed { absolute } else { now };
        if a.cutoff.is_some_and(|cut| event_at > cut) {
            a.coverage.after_cutoff += 1;
            return;
        }
        let start = placed.then_some(absolute as i64 - a.origin as i64);
        let epoch = a.ids.epochs.get(Some(&input.epoch), &mut a.coverage) as u16;
        let job = a.ids.jobs.get(input.job.as_deref(), &mut a.coverage);
        if matches!(stage, S::WorkerOpenRead | S::WorkerOpenDecode) {
            let key = (job, stage as u8);
            if a.worker_seen.contains_key(&key) {
                a.coverage.duplicate += 1;
                return;
            }
            if a.worker_seen.len() < 8192 {
                a.worker_seen.insert(key, now);
            } else {
                a.coverage.quota_exceeded += 1;
                return;
            }
        }
        if epoch == 0 || (input.job.is_some() && job == 0) {
            return;
        }
        let key = (epoch, job, r.scope, stage as u8);
        let stream_id = a.worker_scopes.get(&key).map_or(0, |(id, _)| *id);
        if r.edge == Edge::End {
            if let Some(stored) = a
                .records
                .iter_mut()
                .find(|s| stream_id != 0 && s.stream_id == stream_id)
            {
                if !stored.stream_open {
                    a.coverage.duplicate += 1;
                    return;
                }
                if let (Some(begin), Some(end)) = (stored.record.start_us, start) {
                    if end < begin {
                        a.coverage.invalid += 1;
                        return;
                    }
                    stored.record.outcome = Some(outcome);
                    stored.record.dur_us = (end - begin) as u64;
                    stored.record.code = Some(
                        if r.flags & 1 != 0 || stored.record.lane_partial == Some(true) {
                            PluginPerformanceCode::Partial
                        } else {
                            PluginPerformanceCode::Available
                        },
                    );
                    stored.at = event_at;
                    stored.stream_open = false;
                    a.worker_scopes.insert(key, (stream_id, event_at));
                } else {
                    stored.record.outcome = Some(outcome);
                    stored.record.code = Some(PluginPerformanceCode::MissingBegin);
                    stored.stream_open = false;
                    stored.at = event_at;
                    stored.record.start_us = None;
                    stored.record.placement = PerformancePlacementV1::Unplaced;
                    stored.record.clock = 0;
                    a.worker_scopes.insert(key, (stream_id, event_at));
                }
                return;
            }
            if a.worker_scopes.contains_key(&key) {
                a.coverage.duplicate += 1;
                return;
            }
        }
        if r.edge == Edge::Begin && a.worker_scopes.contains_key(&key) {
            a.coverage.duplicate += 1;
            return;
        }
        if r.edge == Edge::Begin && a.worker_scopes.len() >= 10000 {
            a.coverage.quota_exceeded += 1;
            return;
        }
        let profile = plugin_performance_stage_profile(stage).expect("closed Worker stage");
        let (calls, calls_log2) = performance_count(calls, profile.calls);
        let operation = match input.operation {
            Some(prisena_format_plugin_contract::OperationClassV1::Open) => O::Open,
            Some(prisena_format_plugin_contract::OperationClassV1::EngineExecution) => O::Query,
            Some(prisena_format_plugin_contract::OperationClassV1::Generation) => O::Generate,
            _ => O::Job,
        };
        let mut record = PerformanceCaptureRecordV1 {
            seq: 0,
            realm: if source == HOST {
                Realm::NativeHost
            } else {
                Realm::Worker
            },
            operation,
            stage,
            kind: profile.kind,
            placement: if !placed {
                PerformancePlacementV1::Unplaced
            } else if start.is_some_and(|n| n < 0) {
                PerformancePlacementV1::BeforeCapture
            } else {
                PerformancePlacementV1::Placed
            },
            start_us: start,
            dur_us: duration,
            clock: u16::from(placed),
            window: a.ids.windows.get(Some(&input.owner), &mut a.coverage) as u16,
            attempt: a.ids.attempts.get(input.job.as_deref(), &mut a.coverage),
            job,
            epoch,
            provider: a.ids.providers.get(Some(&input.provider), &mut a.coverage) as u16,
            outcome: Some(outcome),
            code: code.or(Some(if r.edge == Edge::Begin || r.flags & 1 != 0 {
                PluginPerformanceCode::Partial
            } else if r.edge == Edge::End {
                PluginPerformanceCode::MissingBegin
            } else {
                PluginPerformanceCode::Available
            })),
            bytes,
            calls,
            bytes_log2: None,
            calls_log2,
            lane_partial: (r.flags & 1 != 0).then_some(true),
        };
        if r.edge == Edge::End {
            record.start_us = None;
            record.placement = PerformancePlacementV1::Unplaced;
            record.clock = 0;
        }
        let limit = if a.phase == PerformanceCapturePhaseV1::Watching {
            20000
        } else {
            MAX_CAPTURE_RECORDS
        };
        if a.insert(
            record,
            source,
            now,
            event_at,
            limit.min(MAX_CAPTURE_RECORDS.saturating_sub(frozen_len)),
        ) && r.edge == Edge::Begin
        {
            a.next_stream_id = a.next_stream_id.saturating_add(1);
            let id = a.next_stream_id;
            a.worker_scopes.insert(key, (id, event_at));
            if let Some(s) = a.records.back_mut() {
                s.stream_id = id;
                s.stream_open = true;
            }
        }
    }

    pub fn ingest(
        &self,
        owner: &str,
        record: &PluginPerformanceRecord,
        start_absolute_us: Option<u64>,
        lane_partial: bool,
    ) {
        self.tick();
        let now = self.now_us();
        let Ok(mut s) = self.state.lock() else { return };
        let frozen_len = s.frozen.as_ref().map_or(0, |f| f.records.len());
        let Some(a) = s.active.as_mut() else { return };
        if a.owner != owner {
            a.coverage.other_owner_records += 1;
            return;
        }
        let event_at = if record.realm == Realm::NativeHost {
            start_absolute_us
                .map(|start| start.saturating_add((record.duration_ms * 1000.0).max(0.0) as u64))
                .unwrap_or(now)
        } else {
            now
        };
        if a.cutoff.is_some_and(|cut| event_at > cut) {
            a.coverage.after_cutoff += 1;
            return;
        }
        let Some(profile) = plugin_performance_stage_profile(record.stage)
            .filter(|p| p.realm == record.realm && p.realm != Realm::Webview)
        else {
            a.coverage.invalid += 1;
            return;
        };
        if !record.duration_ms.is_finite() || !(0.0..=3600000.0).contains(&record.duration_ms) {
            a.coverage.invalid += 1;
            return;
        }
        a.prune(now);
        let source = if record.realm == Realm::Worker {
            WORKER
        } else {
            HOST
        };
        let rate = if source == WORKER {
            &mut a.worker_rate
        } else {
            &mut a.host_rate
        };
        if !rate.take(now) {
            a.coverage.rate_limited += 1;
            return;
        }
        if source == WORKER {
            let Some(job) = record.job_id.as_deref().filter(|id| id.len() <= 96) else {
                return;
            };
            let job_ordinal = a.ids.jobs.get(Some(job), &mut a.coverage);
            let key = (job_ordinal, record.stage as u8);
            if job_ordinal != 0 && a.worker_seen.contains_key(&key) {
                a.coverage.duplicate += 1;
                return;
            }
            if a.worker_seen.len() >= 10000 {
                a.coverage.quota_exceeded += 1;
                return;
            }
            if job_ordinal != 0 {
                a.worker_seen.insert(key, now);
            }
        }
        let start = if source == WORKER {
            None
        } else {
            start_absolute_us.map(|start| start as i64 - a.origin as i64)
        };
        let placement = match start {
            None => PerformancePlacementV1::Unplaced,
            Some(n) if n < 0 => PerformancePlacementV1::BeforeCapture,
            _ => PerformancePlacementV1::Placed,
        };
        if (!lane_partial && record.bytes.is_some_and(|n| n > MAX_EXPORT_COUNT))
            || record.calls.is_some_and(|n| n > MAX_EXPORT_COUNT)
        {
            a.coverage.invalid += 1;
        }
        let code = record.safe_code;
        let record = PerformanceCaptureRecordV1 {
            seq: 0,
            realm: record.realm,
            operation: record.operation,
            stage: record.stage,
            kind: profile.kind,
            placement,
            start_us: start,
            dur_us: (record.duration_ms * 1000.0).round() as u64,
            clock: if source == WORKER { 0 } else { 1 },
            window: a.ids.windows.get(Some(owner), &mut a.coverage) as u16,
            attempt: a
                .ids
                .attempts
                .get(record.attempt_id.as_deref(), &mut a.coverage),
            job: a.ids.jobs.get(record.job_id.as_deref(), &mut a.coverage),
            epoch: a
                .ids
                .epochs
                .get(record.epoch_reference.as_deref(), &mut a.coverage) as u16,
            provider: a
                .ids
                .providers
                .get(record.provider_id.as_deref(), &mut a.coverage) as u16,
            outcome: record.outcome,
            code,
            bytes: if lane_partial {
                None
            } else {
                performance_count(
                    record.bytes.filter(|n| *n <= MAX_EXPORT_COUNT),
                    profile.bytes,
                )
                .0
            },
            calls: performance_count(
                record.calls.filter(|n| *n <= MAX_EXPORT_COUNT),
                profile.calls,
            )
            .0,
            bytes_log2: if lane_partial {
                None
            } else {
                performance_count(
                    record.bytes.filter(|n| *n <= MAX_EXPORT_COUNT),
                    profile.bytes,
                )
                .1
            },
            calls_log2: performance_count(
                record.calls.filter(|n| *n <= MAX_EXPORT_COUNT),
                profile.calls,
            )
            .1,
            lane_partial: lane_partial.then_some(true),
        };
        let limit = if a.phase == PerformanceCapturePhaseV1::Watching {
            20000
        } else {
            MAX_CAPTURE_RECORDS
        };
        a.insert(
            record,
            source,
            now,
            event_at,
            limit.min(MAX_CAPTURE_RECORDS.saturating_sub(frozen_len)),
        );
    }
}
fn empty_view(stderr: bool) -> PerformanceCaptureStateView {
    PerformanceCaptureStateView {
        state_sequence: 0,
        capture_generation: 0,
        phase: PerformanceCapturePhaseV1::Off,
        stderr_mode: stderr,
        recorded_here: false,
        extend_until_jobs_settle: false,
        recording_available: true,
        watching_available: true,
        frozen_records: 0,
        capture_token: None,
        end_reason: None,
    }
}
struct FreezeMetadata {
    environment: Option<PerformanceCaptureEnvironmentV1>,
    clocks: Vec<PerformanceClockWindowV1>,
    facts: PerformanceCaptureFactsV1,
}
fn freeze(
    owner: &str,
    mut observations: Vec<Stored>,
    coverage: PerformanceCoverageV1,
    now: u64,
    watch_origin: Option<i64>,
    metadata: FreezeMetadata,
) -> Result<FrozenPerformanceCapture, &'static str> {
    let FreezeMetadata {
        mut environment,
        mut clocks,
        facts,
    } = metadata;
    let origin = watch_origin.unwrap_or(0);
    let mut unaligned_origins: BTreeMap<u16, i64> = BTreeMap::new();
    for stored in &observations {
        let r = &stored.record;
        if stored.local_clock
            && let Some(start) = r.start_us
        {
            unaligned_origins
                .entry(r.clock)
                .and_modify(|n| *n = (*n).min(start.max(0)))
                .or_insert(start.max(0));
        }
    }
    let mut maps: [BTreeMap<u32, u32>; 6] = std::array::from_fn(|_| BTreeMap::new());
    maps[0].insert(1, 1);
    fn dense(map: &mut BTreeMap<u32, u32>, old: u32) -> u32 {
        if old == 0 {
            return 0;
        }
        let next = map.len() as u32 + 1;
        *map.entry(old).or_insert(next)
    }
    for (i, stored) in observations.iter_mut().enumerate() {
        let r = &mut stored.record;
        r.seq = (i + 1) as u32;
        if stored.stream_open {
            r.code = Some(PluginPerformanceCode::MissingEnd);
            r.lane_partial = Some(true);
        } else if stored.stream_id != 0
            && r.start_us.is_some_and(|start| {
                start as i128 + r.dur_us as i128 > origin as i128 + facts.duration_us as i128
            })
        {
            r.code = Some(PluginPerformanceCode::StillRunningAtCutoff);
            if let Some(start) = r.start_us {
                r.dur_us = (origin as i128 + facts.duration_us as i128 - start as i128)
                    .max(0)
                    .min(u64::MAX as i128) as u64;
            }
        }
        if let Some(start) = r.start_us {
            let anchor = if stored.local_clock {
                unaligned_origins.get(&r.clock).copied().unwrap_or(0)
            } else {
                origin
            };
            r.start_us = Some(start - anchor);
            if r.placement == PerformancePlacementV1::Placed && start < anchor {
                r.placement = PerformancePlacementV1::BeforeCapture;
            }
        }
        r.clock = if r.clock <= 1 {
            r.clock
        } else {
            dense(&mut maps[5], r.clock as u32) as u16 + 1
        };
        r.window = dense(&mut maps[0], r.window as u32) as u16;
        r.attempt = dense(&mut maps[1], r.attempt);
        r.job = dense(&mut maps[2], r.job);
        r.epoch = dense(&mut maps[3], r.epoch as u32) as u16;
        r.provider = dense(&mut maps[4], r.provider as u32) as u16;
    }
    // Capability/build facts belong to a registered bounded realm lifetime,
    // not the rolling record window. Keep them even in an empty Watching snapshot.
    for clock in clocks.iter().filter(|c| c.environment.is_some()) {
        dense(&mut maps[0], clock.window as u32);
        dense(&mut maps[5], clock.clock as u32);
    }
    for clock in &mut clocks {
        // Clock one is the proved shared native clock, reserved independently
        // from the WebView clock table. Its error bound survives empty snapshots.
        if clock.clock != 1 {
            clock.clock = maps[5]
                .get(&(clock.clock as u32))
                .copied()
                .map_or(0, |n| n as u16 + 1);
        }
        clock.window = maps[0].get(&(clock.window as u32)).copied().unwrap_or(0) as u16;
    }
    clocks.retain(|c| c.window != 0 && c.clock != 0);
    if let Some(e) = environment.as_mut() {
        for p in &mut e.selected_plugins {
            p.provider = maps[4].get(&(p.provider as u32)).copied().unwrap_or(0) as u16;
            for epoch in &mut p.epochs {
                *epoch = maps[3].get(&(*epoch as u32)).copied().unwrap_or(0) as u16;
            }
            p.epochs.retain(|n| *n != 0);
        }
    }
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| "performanceCaptureUnavailable")?;
    let records: Vec<_> = observations.into_iter().map(|r| r.record).collect();
    let preview = crate::performance_capture_file::preview_with_clocks(&records, coverage, &clocks);
    Ok(FrozenPerformanceCapture {
        facts,
        environment,
        clocks,
        owner: owner.into(),
        token: hex::encode(random),
        expires: now.saturating_add(FROZEN_US),
        records: Arc::new(records),
        preview,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_api::{
        PluginPerformanceOperation as Operation, PluginPerformanceOutcome as Outcome,
        PluginPerformanceStage as Stage,
    };
    use std::sync::atomic::{AtomicU64, Ordering};
    #[derive(Default)]
    struct FakeClock(AtomicU64);
    impl PerformanceClock for FakeClock {
        fn now_us(&self) -> u64 {
            self.0.load(Ordering::Relaxed)
        }
    }
    impl FakeClock {
        fn set(&self, t: u64) {
            self.0.store(t, Ordering::Relaxed)
        }
    }
    fn setup(watch: bool, extend: bool) -> (Arc<FakeClock>, PerformanceRecorder) {
        let c = Arc::new(FakeClock::default());
        let r = PerformanceRecorder::new(c.clone());
        r.control(
            "owner",
            if watch {
                PerformanceCaptureControlRequestV1::Watch
            } else {
                PerformanceCaptureControlRequestV1::Record {
                    extend_until_jobs_settle: extend,
                }
            },
        )
        .unwrap();
        (c, r)
    }
    fn native(stage: Stage) -> PluginPerformanceRecord {
        PluginPerformanceRecord {
            schema_version: "prisena-plugin-performance-v1".into(),
            realm: Realm::NativeHost,
            operation: Operation::Query,
            stage,
            duration_ms: 1.0,
            provider_id: None,
            epoch_reference: None,
            attempt_id: None,
            job_id: Some("job.Secret20261006".into()),
            bytes: Some(47),
            calls: Some(1),
            outcome: Some(Outcome::Observed),
            safe_code: None,
        }
    }
    fn input() -> PerformanceSegmentRecordV1 {
        serde_json::from_value(serde_json::json!({"operation":"query","stage":"jsonDecode","endOffsetMs":0,"durationMs":0})).unwrap()
    }
    fn request(
        generation: u64,
        sequence: u32,
        realm: &str,
        records: Vec<PerformanceSegmentRecordV1>,
    ) -> PerformanceSegmentRequestV1 {
        PerformanceSegmentRequestV1 {
            schema_version: PerformanceSegmentSchemaV1::V1,
            capture_generation: generation,
            realm_instance: realm.into(),
            sequence,
            presentation: PerformancePresentationV1::Owner,
            environment: None,
            final_segment: false,
            snapshot_sequence: None,
            dropped: 0,
            skipped_entries: 0,
            skipped_entries_saturated: false,
            clock_probes: Vec::new(),
            records,
        }
    }
    #[test]
    fn storage_browse_segment_roundtrip_preserves_success_and_canceled_attempts() {
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        c.set(100_000);
        let mut raw = serde_json::to_value(request(1, 1, "0000000000000001", vec![])).unwrap();
        raw["records"] = serde_json::json!([
            {"operation":"storageBrowse","stage":"firstFrameOpportunity","endOffsetMs":80,
             "durationMs":70,"attemptId":"browse:roundtrip:1","outcome":"observed"},
            {"operation":"storageBrowse","stage":"renderProbeExpired","endOffsetMs":90,
             "durationMs":80,"attemptId":"browse:roundtrip:2","outcome":"canceled","safeCode":"replaced"},
            {"operation":"storageBrowse","stage":"renderProbeExpired","endOffsetMs":100,
             "durationMs":90,"attemptId":"browse:roundtrip:3","outcome":"failed","safeCode":"notVisible"}
        ]);
        let incoming = serde_json::to_vec(&raw).unwrap();
        let typed: PerformanceSegmentRequestV1 = serde_json::from_slice(&incoming).unwrap();
        let receipt = r.segment("owner", "owner", typed);
        assert_eq!(
            receipt.disposition,
            PerformanceSegmentDispositionV1::Accepted
        );
        assert_eq!(receipt.accepted_records, 3);
        assert_eq!(receipt.dropped_records, 0);
        let frozen = stop(&c, &r);
        assert_eq!(frozen.records.len(), 3);
        assert!(frozen.records.iter().all(|record| {
            record.operation == Operation::StorageBrowse && record.job == 0 && record.provider == 0
        }));
        let frame = frozen
            .preview
            .report
            .iter()
            .find(|row| row.stage == Stage::FirstFrameOpportunity)
            .unwrap();
        assert_eq!(frame.operation, Operation::StorageBrowse);
        assert_eq!(frame.count, 1);
        assert_eq!(frame.median_us, Some(70_000));
        assert_eq!(frame.p95_us, None);
        let expired = frozen
            .preview
            .report
            .iter()
            .find(|row| row.stage == Stage::RenderProbeExpired)
            .unwrap();
        assert_eq!((expired.count, expired.canceled, expired.failed), (0, 1, 1));
        let export = crate::performance_capture_file::encode(
            &frozen.records,
            &frozen.preview,
            frozen.environment,
            frozen.clocks,
            frozen.facts,
        )
        .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&export).unwrap();
        let records = body["prisena"]["records"].as_array().unwrap();
        assert_eq!(records.len(), 3);
        assert!(
            records
                .iter()
                .all(|record| record["operation"] == "storageBrowse")
        );
        assert!(records.iter().any(|record| record["code"] == "replaced"));
        assert!(records.iter().any(|record| record["code"] == "notVisible"));
        assert!(
            !String::from_utf8(export)
                .unwrap()
                .contains("browse:roundtrip:")
        );
    }

    #[test]
    fn independent_ui_incarnations_export_distinct_attempts_but_projection_links_remain_shared() {
        let (c, r) = setup(false, false);
        let raw = [
            format!("ui:{}:1", "a".repeat(32)),
            format!("ui:{}:1", "b".repeat(32)),
            format!("ui:{}:1", "c".repeat(32)),
        ];
        let submit = |label: &str, realm: &str, sequence: u32, stage, attempt: &str| {
            let mut record = input();
            record.stage = stage;
            record.attempt_id = Some(attempt.into());
            let mut q = request(1, sequence, realm, vec![record]);
            if label != "owner" {
                q.presentation = PerformancePresentationV1::Editor {
                    native_label: label.into(),
                };
            }
            assert_eq!(r.segment("owner", label, q).accepted_records, 1);
        };
        probe(&r, 1, "owner", "0000000000000001");
        probe(&r, 1, "editor", "0000000000000002");
        submit(
            "owner",
            "0000000000000001",
            1,
            Stage::ActionHandler,
            &raw[0],
        );
        submit(
            "editor",
            "0000000000000002",
            1,
            Stage::ActionHandler,
            &raw[1],
        );
        submit(
            "owner",
            "0000000000000001",
            2,
            Stage::EditorProjectionBuild,
            "projection:1:1",
        );
        submit(
            "editor",
            "0000000000000002",
            2,
            Stage::EditorProjectionCommit,
            "projection:1:1",
        );
        probe(&r, 1, "owner", "0000000000000003");
        submit(
            "owner",
            "0000000000000003",
            1,
            Stage::ActionHandler,
            &raw[2],
        );
        c.set(60_000_000);
        r.tick();
        c.set(61_000_000);
        r.tick();
        let token = r.view("owner", false).capture_token.unwrap();
        let f = r.frozen("owner", &token).unwrap();
        let bytes = crate::performance_capture_file::encode(
            &f.records,
            &f.preview,
            f.environment,
            f.clocks,
            f.facts,
        )
        .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let records = body["prisena"]["records"].as_array().unwrap();
        let actions: Vec<_> = records
            .iter()
            .filter(|r| r["stage"] == "actionHandler")
            .collect();
        let attempts: BTreeSet<_> = actions
            .iter()
            .map(|r| r["attempt"].as_u64().unwrap())
            .collect();
        assert_eq!(attempts.len(), 3);
        assert!(!attempts.contains(&0));
        assert_eq!(actions[0]["window"], actions[2]["window"]);
        let projection: Vec<_> = records
            .iter()
            .filter(|r| {
                r["stage"] == "editorProjectionBuild" || r["stage"] == "editorProjectionCommit"
            })
            .collect();
        assert_eq!(projection.len(), 2);
        assert_eq!(projection[0]["attempt"], projection[1]["attempt"]);
        let text = String::from_utf8(bytes).unwrap();
        for value in raw.iter().map(String::as_str).chain([
            "projection:1:1",
            "0000000000000001",
            "0000000000000002",
            "0000000000000003",
        ]) {
            assert!(!text.contains(value));
            assert!(!f.preview.summary.contains(value));
        }
    }
    #[test]
    fn skipped_entries_are_cumulative_per_realm_even_for_rate_refusals_replay_and_reload() {
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        let mut q = request(1, 1, "0000000000000001", vec![]);
        q.skipped_entries = 36;
        q.dropped = 96;
        assert_eq!(r.segment("owner", "owner", q).accepted_records, 0);
        for seq in 2..=8 {
            let mut q = request(1, seq, "0000000000000001", vec![]);
            q.skipped_entries = 36;
            let receipt = r.segment("owner", "owner", q);
            if seq == 8 {
                assert_eq!(
                    receipt.disposition,
                    PerformanceSegmentDispositionV1::RateLimited
                );
            }
        }
        // An older duplicate legitimately carries a lower cumulative total.
        // It must be ignored before counter-regression admission checks.
        let mut replay = request(1, 1, "0000000000000001", vec![]);
        replay.skipped_entries = 0;
        assert_eq!(
            r.segment("owner", "owner", replay).disposition,
            PerformanceSegmentDispositionV1::Duplicate
        );
        probe(&r, 1, "editor", "0000000000000002");
        let mut editor = request(1, 1, "0000000000000002", vec![]);
        editor.skipped_entries = 5;
        r.segment("owner", "editor", editor);
        probe(&r, 1, "owner", "0000000000000003");
        let mut reload = request(1, 1, "0000000000000003", vec![]);
        reload.skipped_entries = 2;
        r.segment("owner", "owner", reload);
        c.set(60_000_000);
        r.tick();
        c.set(61_000_000);
        r.tick();
        let token = r.view("owner", false).capture_token.unwrap();
        let f = r.frozen("owner", &token).unwrap();
        let bytes = crate::performance_capture_file::encode(
            &f.records,
            &f.preview,
            f.environment,
            f.clocks,
            f.facts,
        )
        .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["skippedEntries"],
            43
        );
        assert_eq!(body["prisena"]["manifest"]["coverage"]["localOverflow"], 96);
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["skippedEntriesSaturated"],
            false
        );
        assert!(f.preview.summary.contains("43 (entries, not records)"));
    }
    #[test]
    fn regressing_or_oversized_entry_counters_close_only_diagnostic_realm_and_saturation_is_visible()
     {
        for invalid in [2, MAX_EXPORT_COUNT + 1] {
            let (_, r) = setup(false, false);
            probe(&r, 1, "owner", "0000000000000001");
            let mut q = request(1, 1, "0000000000000001", vec![]);
            q.skipped_entries = 3;
            r.segment("owner", "owner", q);
            let mut q = request(1, 2, "0000000000000001", vec![]);
            q.skipped_entries = invalid;
            assert_eq!(
                r.segment("owner", "owner", q).disposition,
                PerformanceSegmentDispositionV1::Invalid
            );
        }
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        let mut q = request(1, 1, "0000000000000001", vec![]);
        q.skipped_entries = MAX_EXPORT_COUNT;
        q.skipped_entries_saturated = true;
        r.segment("owner", "owner", q);
        c.set(60_000_000);
        r.tick();
        c.set(61_000_000);
        r.tick();
        let token = r.view("owner", false).capture_token.unwrap();
        let f = r.frozen("owner", &token).unwrap();
        assert_eq!(f.preview.coverage.skipped_entries, MAX_EXPORT_COUNT);
        assert!(f.preview.coverage.skipped_entries_saturated);
        assert!(f.preview.summary.contains("lower bound: counter saturated"));
    }
    #[test]
    fn valid_three_segment_capture_exports_exact_report_and_summary_omission_units() {
        use PluginPerformanceCode as C;
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        let stages = [
            Stage::EventTimingDuration,
            Stage::EventTimingInputDelay,
            Stage::InputHandlerDelay,
            Stage::ActionHandler,
            Stage::ReactRenderActual,
            Stage::ReactRenderBase,
        ];
        let operations = [
            Operation::Job,
            Operation::Open,
            Operation::Query,
            Operation::Generate,
            Operation::DataPreview,
            Operation::MetadataPreview,
        ];
        let codes = [
            C::ProfilerWorkbenchMount,
            C::ProfilerWorkbenchUpdate,
            C::ProfilerWorkbenchNestedUpdate,
            C::ProfilerDocumentMount,
            C::ProfilerDocumentUpdate,
            C::ProfilerDocumentNestedUpdate,
            C::ProfilerResultGridMount,
            C::ProfilerResultGridUpdate,
            C::ProfilerResultGridNestedUpdate,
            C::ProfilerToolsMount,
            C::ProfilerToolsUpdate,
            C::ProfilerToolsNestedUpdate,
            C::ProfilerEditorProjectionMount,
            C::ProfilerEditorProjectionUpdate,
            C::ProfilerEditorProjectionNestedUpdate,
        ];
        let mut records = vec![];
        for stage in stages {
            for operation in operations {
                for code in codes {
                    let mut record = input();
                    record.stage = stage;
                    record.operation = operation;
                    record.safe_code = Some(code);
                    record.duration_ms = 1.0;
                    assert!(record.valid());
                    records.push(record);
                }
            }
        }
        assert_eq!(records.len(), 540);
        for (i, chunk) in records.chunks(180).enumerate() {
            let q = request(1, i as u32 + 1, "0000000000000001", chunk.to_vec());
            let bytes = serde_json::to_vec(&q).unwrap();
            assert!(bytes.len() < 64 * 1024);
            let decoded: PerformanceSegmentRequestV1 = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(r.segment("owner", "owner", decoded).accepted_records, 180);
        }
        c.set(60_000_000);
        r.tick();
        c.set(61_000_000);
        r.tick();
        let token = r.view("owner", false).capture_token.unwrap();
        let f = r.frozen("owner", &token).unwrap();
        let bytes = crate::performance_capture_file::encode(
            &f.records,
            &f.preview,
            f.environment.clone(),
            f.clocks.clone(),
            f.facts,
        )
        .unwrap();
        assert!(bytes.len() <= 16 * 1024 * 1024);
        assert!(serde_json::to_vec(&f.preview).unwrap().len() <= 256 * 1024);
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["prisena"]["records"].as_array().unwrap().len(), 540);
        assert_eq!(body["prisena"]["report"].as_array().unwrap().len(), 512);
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["reportOmittedRows"],
            28
        );
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["summaryOmittedRows"]
                .as_u64()
                .unwrap(),
            540 - (f
                .preview
                .summary
                .lines()
                .filter(|l| l.starts_with("webview/"))
                .count() as u64)
        );
        assert_eq!(body["prisena"]["manifest"]["coverage"]["exportOmitted"], 0);
        assert_eq!(
            body["prisena"]["manifest"]["coverage"]["projectionOmitted"],
            0
        );
        assert!(f.preview.summary.len() <= 16384);
        assert!(f.preview.summary.lines().count() <= 120);
        assert_eq!(
            bytes,
            crate::performance_capture_file::encode(
                &f.records,
                &f.preview,
                f.environment,
                f.clocks,
                f.facts
            )
            .unwrap()
        );
    }
    fn probe(
        r: &PerformanceRecorder,
        generation: u64,
        label: &str,
        realm: &str,
    ) -> PerformanceClockProbeReplyV1 {
        r.clock_probe(
            "owner",
            label,
            PerformanceClockProbeRequestV1 {
                capture_generation: generation,
                realm_instance: realm.into(),
                presentation: PerformancePresentationV1::Owner,
            },
        )
        .unwrap()
    }
    fn stop(c: &FakeClock, r: &PerformanceRecorder) -> FrozenPerformanceCapture {
        r.control("owner", PerformanceCaptureControlRequestV1::Stop)
            .unwrap();
        c.set(c.now_us() + STOP_US);
        r.tick();
        let token = r.view("owner", false).capture_token.unwrap();
        r.frozen("owner", &token).unwrap()
    }
    #[test]
    fn webview_capabilities_survive_empty_and_expired_watching_records_with_dense_ids() {
        let (c, r) = setup(true, false);
        probe(&r, 1, "owner", "realm.1");
        let environment = PerformanceWebviewEnvironmentV1 {
            build: PerformanceFrontendBuildV1::Profiling,
            event_timing: PerformanceFeatureAvailabilityV1::Available,
            occlusion: PerformanceFeatureAvailabilityV1::Unavailable,
            refresh_interval_us: Some(16667),
        };
        let mut req = request(1, 1, "realm.1", Vec::new());
        req.environment = Some(environment);
        assert_eq!(
            r.segment("owner", "owner", req).disposition,
            PerformanceSegmentDispositionV1::Accepted
        );
        for (index, expiry) in [0, WATCH_US + 1].into_iter().enumerate() {
            c.set(expiry);
            r.control(
                "owner",
                PerformanceCaptureControlRequestV1::SaveWatch {
                    capture_generation: 1,
                },
            )
            .unwrap();
            let (_, flush) = r.take_flush().unwrap();
            let mut final_segment = request(1, index as u32 + 2, "realm.1", Vec::new());
            final_segment.final_segment = true;
            final_segment.snapshot_sequence = flush.snapshot_sequence;
            r.segment("owner", "owner", final_segment);
            r.tick();
            let token = r.view("owner", false).capture_token.unwrap();
            let frozen = r.frozen("owner", &token).unwrap();
            assert_eq!(frozen.preview.coverage.missing_final, 0);
            assert!(frozen.records.is_empty());
            assert_eq!(frozen.clocks.len(), 1);
            assert_eq!(frozen.clocks[0].window, 1);
            assert_eq!(frozen.clocks[0].clock, 2);
            assert_eq!(
                frozen.clocks[0].environment.unwrap().build,
                PerformanceFrontendBuildV1::Profiling
            );
            let bytes = crate::performance_capture_file::encode(
                &frozen.records,
                &frozen.preview,
                None,
                frozen.clocks,
                frozen.facts,
            )
            .unwrap();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(json["prisena"]["manifest"]["frontendBuild"], "profiling");
            assert!(
                !json["prisena"]["manifest"]["unavailable"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == "eventTiming" || v == "refreshInterval")
            );
            assert!(!String::from_utf8(bytes).unwrap().contains("realm.1"));
        }
    }
    #[test]
    fn impossible_webview_capability_closes_only_that_endpoint_and_leaves_jobs_alone() {
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "realm.1");
        probe(&r, 1, "editor", "realm.2");
        let mut req = request(1, 1, "realm.1", Vec::new());
        req.environment = Some(PerformanceWebviewEnvironmentV1 {
            build: PerformanceFrontendBuildV1::Mixed,
            event_timing: PerformanceFeatureAvailabilityV1::Available,
            occlusion: PerformanceFeatureAvailabilityV1::Unavailable,
            refresh_interval_us: Some(16667),
        });
        assert_eq!(
            r.segment("owner", "owner", req).disposition,
            PerformanceSegmentDispositionV1::Invalid
        );
        assert_eq!(
            r.segment("owner", "editor", request(1, 1, "realm.2", vec![input()]))
                .disposition,
            PerformanceSegmentDispositionV1::Accepted
        );
        assert_eq!(
            r.view("owner", false).phase,
            PerformanceCapturePhaseV1::Recording
        );
        let f = stop(&c, &r);
        assert_eq!(f.preview.coverage.closed_realms, 1);
        assert_eq!(f.records.len(), 1);
    }
    #[test]
    fn all_freezes_rebase_each_unaligned_clock_and_reject_numeric_calendar_sentinels() {
        for watch in [false, true] {
            let (c, r) = setup(watch, false);
            c.set(1_000_000);
            for (label, realm) in [
                ("owner", "0000000000000001"),
                ("editor", "0000000000000002"),
                ("owner", "0000000000000003"),
            ] {
                probe(&r, 1, label, realm);
                let mut relative = input();
                relative.end_offset_ms = 100.0;
                assert_eq!(
                    r.segment("owner", label, request(1, 1, realm, vec![relative]))
                        .accepted_records,
                    1
                );
                let mut calendar = input();
                calendar.end_offset_ms = 1_791_244_800_000.0;
                let mut negative = input();
                negative.end_offset_ms = -1_791_244_800_000.0;
                assert_eq!(
                    r.segment(
                        "owner",
                        label,
                        request(1, 2, realm, vec![calendar, negative])
                    )
                    .accepted_records,
                    0
                );
            }
            let f = if watch {
                r.control(
                    "owner",
                    PerformanceCaptureControlRequestV1::SaveWatch {
                        capture_generation: 1,
                    },
                )
                .unwrap();
                c.set(c.now_us() + STOP_US);
                r.tick();
                r.frozen("owner", &r.view("owner", false).capture_token.unwrap())
                    .unwrap()
            } else {
                stop(&c, &r)
            };
            assert!(f.records.iter().all(|v| v.start_us == Some(0)));
            let bytes = crate::performance_capture_file::encode(
                &f.records,
                &f.preview,
                f.environment,
                f.clocks,
                f.facts,
            )
            .unwrap();
            let all = String::from_utf8(bytes).unwrap() + &f.preview.summary;
            for sentinel in ["1791244800000", "1791244800000000"] {
                assert!(!all.contains(sentinel));
            }
            assert_eq!(f.preview.coverage.invalid, 6);
        }
    }
    #[test]
    fn unaligned_records_allow_variable_delivery_latency_without_calendar_values() {
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        for (sequence, received, end) in [(1, 1_000_000, 10.0), (2, 2_000_000, 1500.0)] {
            c.set(received);
            let mut v = input();
            v.end_offset_ms = end;
            assert_eq!(
                r.segment(
                    "owner",
                    "owner",
                    request(1, sequence, "0000000000000001", vec![v])
                )
                .accepted_records,
                1
            );
        }
        let f = stop(&c, &r);
        assert_eq!(f.records.len(), 2);
        assert_eq!(
            f.records[1].start_us.unwrap() - f.records[0].start_us.unwrap(),
            1_490_000
        );
    }
    #[test]
    fn late_clock_proof_does_not_move_an_earlier_unaligned_negative_start() {
        let (c, r) = setup(true, false);
        c.set(31_000_000);
        let proof = probe(&r, 1, "editor", "0000000000000001");
        let mut v = input();
        v.end_offset_ms = 0.0;
        v.duration_ms = 10.0;
        assert_eq!(
            r.segment(
                "owner",
                "editor",
                request(1, 1, "0000000000000001", vec![v])
            )
            .accepted_records,
            1
        );
        r.segment(
            "owner",
            "editor",
            aligned_segment(1, 2, "0000000000000001", &proof, &[], None),
        );
        c.set(32_000_000);
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
        c.set(32_000_000 + STOP_US);
        r.tick();
        let f = r
            .frozen("owner", &r.view("owner", false).capture_token.unwrap())
            .unwrap();
        assert_eq!(
            f.records[0].placement,
            PerformancePlacementV1::BeforeCapture
        );
        assert_eq!(f.records[0].start_us, Some(-10_000));
        assert_eq!(f.preview.before_capture_count, 1);
    }
    #[test]
    fn stop_samples_its_cutoff_under_the_lock_before_a_new_recording() {
        use std::sync::{Weak, atomic::AtomicBool, mpsc};
        struct PausedControlClock {
            time: AtomicU64,
            armed: AtomicBool,
            recorder: Mutex<Option<Weak<PerformanceRecorder>>>,
            entered: mpsc::Sender<bool>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl PerformanceClock for PausedControlClock {
            fn now_us(&self) -> u64 {
                let saved = self.time.load(Ordering::SeqCst);
                if self.armed.swap(false, Ordering::SeqCst) {
                    let r = self
                        .recorder
                        .lock()
                        .unwrap()
                        .as_ref()
                        .unwrap()
                        .upgrade()
                        .unwrap();
                    let held =
                        matches!(r.state.try_lock(), Err(std::sync::TryLockError::WouldBlock));
                    self.entered.send(held).unwrap();
                    self.release
                        .lock()
                        .unwrap()
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
                saved
            }
        }
        let (entered, wait) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let c = Arc::new(PausedControlClock {
            time: AtomicU64::new(100),
            armed: AtomicBool::new(false),
            recorder: Mutex::new(None),
            entered,
            release: Mutex::new(resume),
        });
        let r = Arc::new(PerformanceRecorder::new(c.clone()));
        *c.recorder.lock().unwrap() = Some(Arc::downgrade(&r));
        r.control("owner", PerformanceCaptureControlRequestV1::Watch)
            .unwrap();
        c.armed.store(true, Ordering::SeqCst);
        let stop_recorder = r.clone();
        let stopped = std::thread::spawn(move || {
            stop_recorder.control("owner", PerformanceCaptureControlRequestV1::Stop)
        });
        let held = wait
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        c.time.store(200, Ordering::SeqCst);
        let start_recorder = r.clone();
        let started = std::thread::spawn(move || {
            start_recorder.control(
                "owner",
                PerformanceCaptureControlRequestV1::Record {
                    extend_until_jobs_settle: false,
                },
            )
        });
        release.send(()).unwrap();
        stopped.join().unwrap().unwrap();
        started.join().unwrap().unwrap();
        assert!(
            held,
            "control cutoff must be sampled under the same generation lock"
        );
        assert!(!r.state.is_poisoned());
        assert_eq!(r.view("owner", false).capture_generation, 2);
        r.control("owner", PerformanceCaptureControlRequestV1::Stop)
            .unwrap();
        c.time.store(200 + STOP_US, Ordering::SeqCst);
        r.tick();
        assert!(r.view("owner", false).capture_token.is_some());
    }
    #[test]
    fn next_generation_probe_cannot_underflow_or_poison_the_recorder() {
        use std::sync::{atomic::AtomicBool, mpsc};
        struct PausedClock {
            time: AtomicU64,
            armed: AtomicBool,
            entered: mpsc::Sender<()>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl PerformanceClock for PausedClock {
            fn now_us(&self) -> u64 {
                let saved = self.time.load(Ordering::SeqCst);
                if self.armed.swap(false, Ordering::SeqCst) {
                    self.entered.send(()).unwrap();
                    self.release
                        .lock()
                        .unwrap()
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
                saved
            }
        }
        let (entered, wait) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let c = Arc::new(PausedClock {
            time: AtomicU64::new(100),
            armed: AtomicBool::new(false),
            entered,
            release: Mutex::new(resume),
        });
        let r = Arc::new(PerformanceRecorder::new(c.clone()));
        r.control("owner", PerformanceCaptureControlRequestV1::Watch)
            .unwrap();
        c.armed.store(true, Ordering::SeqCst);
        let worker = r.clone();
        let thread = std::thread::spawn(move || {
            worker.clock_probe(
                "owner",
                "owner",
                PerformanceClockProbeRequestV1 {
                    capture_generation: 2,
                    realm_instance: "0000000000000001".into(),
                    presentation: PerformancePresentationV1::Owner,
                },
            )
        });
        wait.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        c.time.store(200, Ordering::SeqCst);
        let changed = r.control(
            "owner",
            PerformanceCaptureControlRequestV1::Record {
                extend_until_jobs_settle: false,
            },
        );
        release.send(()).unwrap();
        changed.unwrap();
        assert!(
            thread
                .join()
                .expect("diagnostic probe must never panic")
                .is_none()
        );
        assert!(!r.state.is_poisoned());
        probe(&r, 2, "owner", "0000000000000002");
        assert_eq!(
            r.segment(
                "owner",
                "owner",
                request(2, 1, "0000000000000002", vec![input()])
            )
            .accepted_records,
            1
        );
        r.control("owner", PerformanceCaptureControlRequestV1::Stop)
            .unwrap();
        c.time.store(200 + STOP_US, Ordering::SeqCst);
        r.tick();
        assert!(r.view("owner", false).capture_token.is_some());
    }
    fn aligned_segment(
        generation: u64,
        sequence: u32,
        realm: &str,
        proof: &PerformanceClockProbeReplyV1,
        ends_ms: &[f64],
        snapshot: Option<u32>,
    ) -> PerformanceSegmentRequestV1 {
        let mut q = request(
            generation,
            sequence,
            realm,
            ends_ms
                .iter()
                .map(|end| {
                    let mut v = input();
                    v.end_offset_ms = *end;
                    v
                })
                .collect(),
        );
        q.clock_probes.push(PerformanceClockProbeV1 {
            ticket: proof.ticket,
            host_receive_us: proof.host_receive_us,
            host_send_us: proof.host_send_us,
            client_send_ms: proof.host_receive_us as f64 / 1000.0,
            client_receive_ms: proof.host_send_us as f64 / 1000.0,
        });
        q.snapshot_sequence = snapshot;
        q.final_segment = snapshot.is_some();
        q
    }
    #[test]
    fn watching_snapshot_drains_owner_editor_inflight_and_excludes_later_records() {
        let (c, r) = setup(true, false);
        c.set(5_000);
        let owner = probe(&r, 1, "owner", "0000000000000001");
        let editor = probe(&r, 1, "editor", "0000000000000002");
        c.set(20_000);
        r.control_with_targets(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
            &["owner".into(), "editor".into()],
        )
        .unwrap();
        assert!(r.view("owner", false).capture_token.is_none());
        assert_eq!(
            r.view("owner", false).phase,
            PerformanceCapturePhaseV1::Watching
        );
        let (_, flush) = r.take_flush().unwrap();
        let id = flush.snapshot_sequence.unwrap();
        assert!(
            r.control(
                "owner",
                PerformanceCaptureControlRequestV1::SaveWatch {
                    capture_generation: 1
                }
            )
            .is_err()
        );
        c.set(40_000);
        assert_eq!(
            r.segment(
                "owner",
                "owner",
                aligned_segment(1, 1, "0000000000000001", &owner, &[10.0, 30.0], Some(id))
            )
            .accepted_records,
            2
        );
        c.set(45_000);
        assert_eq!(
            r.segment(
                "owner",
                "editor",
                aligned_segment(1, 1, "0000000000000002", &editor, &[18.0], None)
            )
            .accepted_records,
            1
        );
        assert!(r.view("owner", false).capture_token.is_none());
        r.segment(
            "owner",
            "editor",
            aligned_segment(1, 2, "0000000000000002", &editor, &[], Some(id)),
        );
        r.tick();
        let token = r.view("owner", false).capture_token.unwrap();
        let f = r.frozen("owner", &token).unwrap();
        assert_eq!(f.records.len(), 2);
        assert_eq!(f.facts.duration_us, 20_000);
        assert_eq!(f.preview.coverage.missing_final, 0);
        assert_eq!(
            r.state
                .lock()
                .unwrap()
                .active
                .as_ref()
                .unwrap()
                .records
                .len(),
            3
        );
        c.set(50_000);
        r.control_with_targets(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
            &["owner".into(), "editor".into(), "not-registered".into()],
        )
        .unwrap();
        let (_, next) = r.take_flush().unwrap();
        let next = next.snapshot_sequence.unwrap();
        assert_ne!(next, id);
        // An old snapshot final and a reloaded Editor cannot acknowledge this cutoff.
        r.segment(
            "owner",
            "owner",
            aligned_segment(1, 2, "0000000000000001", &owner, &[], Some(id)),
        );
        probe(&r, 1, "editor", "0000000000000003");
        let mut reloaded = request(1, 1, "0000000000000003", vec![input()]);
        reloaded.final_segment = true;
        reloaded.snapshot_sequence = Some(next);
        c.set(60_000);
        r.segment("owner", "editor", reloaded);
        r.segment(
            "owner",
            "owner",
            aligned_segment(1, 3, "0000000000000001", &owner, &[], Some(next)),
        );
        assert_eq!(
            r.view("owner", false).capture_token.as_deref(),
            Some(token.as_str())
        );
        c.set(50_000 + STOP_US);
        r.tick();
        let next_token = r.view("owner", false).capture_token.unwrap();
        let f = r.frozen("owner", &next_token).unwrap();
        assert_ne!(next_token, token);
        assert_eq!(f.records.len(), 3);
        assert_eq!(f.preview.coverage.missing_final, 2);
        assert!(f.preview.coverage.unaligned_window >= 1);
        assert!(r.collecting());
    }
    #[test]
    fn watching_snapshot_final_rejection_is_counted_once_and_does_not_refill_rates() {
        let (c, r) = setup(true, false);
        let proof = probe(&r, 1, "owner", "0000000000000001");
        for sequence in 1..=4 {
            r.segment(
                "owner",
                "owner",
                aligned_segment(1, sequence, "0000000000000001", &proof, &[], None),
            );
        }
        for (sequence, expected) in [(5, 1), (6, 2)] {
            r.control_with_targets(
                "owner",
                PerformanceCaptureControlRequestV1::SaveWatch {
                    capture_generation: 1,
                },
                &["owner".into()],
            )
            .unwrap();
            let (_, flush) = r.take_flush().unwrap();
            let mut q = aligned_segment(
                1,
                sequence,
                "0000000000000001",
                &proof,
                &[0.0],
                flush.snapshot_sequence,
            );
            if sequence == 5 {
                q.dropped = 7;
            }
            let replay = serde_json::from_value(serde_json::to_value(&q).unwrap()).unwrap();
            let receipt = r.segment("owner", "owner", replay);
            assert_eq!(
                r.segment("owner", "owner", q).disposition,
                PerformanceSegmentDispositionV1::Duplicate
            );
            assert_eq!(
                receipt.disposition,
                PerformanceSegmentDispositionV1::RateLimited
            );
            r.tick();
            let f = r
                .frozen("owner", &r.view("owner", false).capture_token.unwrap())
                .unwrap();
            assert_eq!(f.preview.coverage.rate_limited, expected);
            assert_eq!(f.preview.coverage.local_overflow, 7);
            assert_eq!(f.preview.coverage.missing_final, 0);
            assert_eq!(f.preview.coverage.missing_segments, 0);
        }
        c.set(1);
        assert!(r.collecting());
    }
    #[test]
    fn watching_snapshot_holds_cutoff_window_during_timeout_without_new_realms_settling_it() {
        let (c, r) = setup(true, false);
        c.set(1_500_000);
        r.ingest(
            "owner",
            &native(Stage::NativeDispatch),
            Some(1_499_000),
            false,
        );
        c.set(31_000_000);
        r.control_with_targets(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
            &["owner".into()],
        )
        .unwrap();
        c.set(31_800_000);
        r.tick();
        assert_eq!(
            r.state
                .lock()
                .unwrap()
                .active
                .as_ref()
                .unwrap()
                .records
                .len(),
            1
        );
        c.set(32_000_000);
        r.tick();
        let f = r
            .frozen("owner", &r.view("owner", false).capture_token.unwrap())
            .unwrap();
        assert_eq!(f.records.len(), 1);
        assert_eq!(f.facts.duration_us, WATCH_US);
        assert_eq!(f.preview.coverage.missing_final, 1);
        assert_eq!(
            r.state
                .lock()
                .unwrap()
                .active
                .as_ref()
                .unwrap()
                .records
                .len(),
            0
        );
        assert!(r.collecting());
    }
    #[test]
    fn before_capture_spans_survive_all_freeze_modes_without_becoming_complete_trace_spans() {
        for watch in [false, true] {
            let c = Arc::new(FakeClock::default());
            c.set(1000);
            let r = PerformanceRecorder::new(c.clone());
            r.control(
                "owner",
                if watch {
                    PerformanceCaptureControlRequestV1::Watch
                } else {
                    PerformanceCaptureControlRequestV1::Record {
                        extend_until_jobs_settle: false,
                    }
                },
            )
            .unwrap();
            let mut span = native(Stage::NativeDispatch);
            span.duration_ms = 2.0;
            let start = if watch { 1_001_000 } else { 0 };
            c.set(start + 2000);
            r.ingest("owner", &span, Some(start), false);
            let f = if watch {
                c.set(31_002_000);
                r.control(
                    "owner",
                    PerformanceCaptureControlRequestV1::SaveWatch {
                        capture_generation: 1,
                    },
                )
                .unwrap();
                r.frozen("owner", &r.view("owner", false).capture_token.unwrap())
                    .unwrap()
            } else {
                stop(&c, &r)
            };
            assert_eq!(f.records.len(), 1);
            assert_eq!(
                f.records[0].placement,
                PerformancePlacementV1::BeforeCapture
            );
            assert_eq!(f.records[0].start_us, Some(-1000));
            assert_eq!(f.preview.before_capture_count, 1);
            let bytes = crate::performance_capture_file::encode(
                &f.records,
                &f.preview,
                f.environment,
                f.clocks,
                f.facts,
            )
            .unwrap();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert!(
                json["traceEvents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|e| e["ph"] != "X")
            );
        }
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        let mut span = input();
        span.duration_ms = 10.0;
        span.end_offset_ms = 0.0;
        r.segment(
            "owner",
            "owner",
            request(1, 1, "0000000000000001", vec![span]),
        );
        let f = stop(&c, &r);
        assert_eq!(
            f.records[0].placement,
            PerformancePlacementV1::BeforeCapture
        );
        assert_eq!(f.records[0].start_us, Some(-10_000));
        assert_eq!(f.preview.before_capture_count, 1);
    }
    #[test]
    fn frozen_state_pairs_the_owner_token_with_its_exact_end_reason() {
        let (c, r) = setup(false, false);
        let initial = serde_json::to_value(r.view("owner", false)).unwrap();
        assert!(initial.get("captureToken").is_none());
        assert!(initial.get("endReason").is_none());
        r.control("owner", PerformanceCaptureControlRequestV1::Stop)
            .unwrap();
        c.set(STOP_US);
        r.tick();
        let view = r.view("owner", false);
        assert!(matches!(
            view.end_reason,
            Some(PerformanceCaptureEndReasonV1::Manual)
        ));
        let frozen = r
            .frozen("owner", view.capture_token.as_ref().unwrap())
            .unwrap();
        let value = serde_json::to_value(&view).unwrap();
        assert_eq!(
            value["endReason"],
            serde_json::to_value(frozen.facts.end_reason).unwrap()
        );
        let other = serde_json::to_value(r.view("stranger", false)).unwrap();
        assert!(other.get("captureToken").is_none());
        assert!(other.get("endReason").is_none());
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::Discard {
                capture_token: view.capture_token.unwrap(),
            },
        )
        .unwrap();
        assert!(r.view("owner", false).end_reason.is_none());
    }
    #[test]
    fn deadlines_extension_and_cap() {
        let (c, r) = setup(false, false);
        c.set(RECORD_US - 1);
        r.tick();
        assert_eq!(
            r.view("owner", false).phase,
            PerformanceCapturePhaseV1::Recording
        );
        c.set(RECORD_US);
        r.tick();
        assert_eq!(
            r.view("owner", false).phase,
            PerformanceCapturePhaseV1::Stopping
        );
        c.set(RECORD_US + STOP_US);
        r.tick();
        assert!(r.view("owner", false).capture_token.is_some());
        assert!(matches!(
            r.view("owner", false).end_reason,
            Some(PerformanceCaptureEndReasonV1::Deadline)
        ));
        let (c, r) = setup(false, true);
        r.job_started("owner", "early");
        c.set(RECORD_US);
        r.job_started("owner", "late");
        r.tick();
        assert_eq!(
            r.view("owner", false).phase,
            PerformanceCapturePhaseV1::Recording
        );
        c.set(RECORD_US + 20);
        r.job_settled("owner", "early");
        assert_eq!(
            r.view("owner", false).phase,
            PerformanceCapturePhaseV1::Stopping
        );
        c.set(RECORD_US + 20 + STOP_US);
        r.tick();
        let s = r.state.lock().unwrap();
        let f = s.frozen.as_ref().unwrap();
        assert!(f.facts.extended);
        assert_eq!(f.facts.duration_us, RECORD_US + 20);
        assert_eq!(f.facts.eligible_jobs_started, 1);
        drop(s);
        assert!(matches!(
            r.view("owner", false).end_reason,
            Some(PerformanceCaptureEndReasonV1::JobsSettled)
        ));
        let (c, r) = setup(false, true);
        r.job_started("owner", "hung");
        c.set(EXTEND_US + 10);
        r.tick();
        c.set(EXTEND_US + 10 + STOP_US);
        r.tick();
        let s = r.state.lock().unwrap();
        assert_eq!(s.frozen.as_ref().unwrap().facts.duration_us, EXTEND_US);
        drop(s);
        assert!(matches!(
            r.view("owner", false).end_reason,
            Some(PerformanceCaptureEndReasonV1::ExtensionLimit)
        ));
    }
    #[test]
    fn delayed_tick_keeps_real_cutoff_and_one_second_drain() {
        let (c, r) = setup(false, false);
        c.set(RECORD_US + 500_000);
        r.tick();
        let mut n = native(Stage::NativeDispatch);
        n.duration_ms = 1.0;
        r.ingest("owner", &n, Some(RECORD_US - 1000), false);
        r.ingest("owner", &n, Some(RECORD_US), false);
        assert!(r.view("owner", false).capture_token.is_none());
        c.set(RECORD_US + 1_500_000);
        r.tick();
        let s = r.state.lock().unwrap();
        let f = s.frozen.as_ref().unwrap();
        assert_eq!(f.records.len(), 1);
        assert_eq!(f.preview.coverage.after_cutoff, 1);
        assert_eq!(f.facts.duration_us, RECORD_US);
    }
    #[test]
    fn watching_frozen_ttl_discard_and_ownership_are_independent() {
        let (c, r) = setup(true, false);
        r.ingest("owner", &native(Stage::NativeDispatch), Some(0), false);
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
        let token = r.view("owner", false).capture_token.unwrap();
        assert!(r.frozen("stranger", &token).is_none());
        assert!(matches!(
            r.view("owner", false).end_reason,
            Some(PerformanceCaptureEndReasonV1::WatchingSnapshot)
        ));
        assert!(
            r.control("stranger", PerformanceCaptureControlRequestV1::Stop)
                .is_err()
        );
        c.set(FROZEN_US);
        r.tick();
        assert!(r.view("owner", false).capture_token.is_none());
        assert!(r.view("owner", false).end_reason.is_none());
        assert_eq!(
            r.view("owner", false).phase,
            PerformanceCapturePhaseV1::Watching
        );
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
        let token = r.view("owner", false).capture_token.unwrap();
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::Discard {
                capture_token: token,
            },
        )
        .unwrap();
        assert!(r.collecting());
        r.retire_owner("owner");
        assert!(!r.collecting());
    }
    #[test]
    fn another_owner_can_watch_but_cannot_replace_an_unexpired_frozen_capture() {
        let (c, r) = setup(true, false);
        r.ingest("owner", &native(Stage::NativeDispatch), Some(0), false);
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
        let token = r.view("owner", false).capture_token.unwrap();
        r.control("owner", PerformanceCaptureControlRequestV1::Stop)
            .unwrap();
        assert!(
            r.control(
                "stranger",
                PerformanceCaptureControlRequestV1::Record {
                    extend_until_jobs_settle: false
                }
            )
            .is_err()
        );
        r.control("stranger", PerformanceCaptureControlRequestV1::Watch)
            .unwrap();
        assert!(
            r.control(
                "stranger",
                PerformanceCaptureControlRequestV1::SaveWatch {
                    capture_generation: 2
                }
            )
            .is_err()
        );
        assert!(r.frozen("owner", &token).is_some());
        c.set(FROZEN_US);
        // Expiry is checked under control's lock, even before the maintenance tick.
        r.control(
            "stranger",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 2,
            },
        )
        .unwrap();
        assert!(r.view("stranger", false).capture_token.is_some());
        r.retire_owner("stranger");
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::Record {
                extend_until_jobs_settle: false,
            },
        )
        .unwrap();
    }
    #[test]
    fn destroyed_editor_keeps_evidence_but_is_not_a_missing_live_final() {
        let (_c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        probe(&r, 1, "editor", "0000000000000002");
        probe(&r, 0, "editor", "0000000000000003");
        assert_eq!(
            r.segment(
                "owner",
                "editor",
                request(1, 1, "0000000000000002", vec![input()])
            )
            .accepted_records,
            1
        );
        r.retire_owner("editor");
        assert!(
            r.state
                .lock()
                .unwrap()
                .stderr
                .iter()
                .all(|realm| realm.label != "editor")
        );
        r.control("owner", PerformanceCaptureControlRequestV1::Stop)
            .unwrap();
        let mut final_segment = request(1, 1, "0000000000000001", vec![]);
        final_segment.final_segment = true;
        r.segment("owner", "owner", final_segment);
        r.tick();
        let token = r.view("owner", false).capture_token.unwrap();
        let frozen = r.frozen("owner", &token).unwrap();
        assert_eq!(frozen.records.len(), 1);
        assert_eq!(frozen.clocks.len(), 1);
        assert_eq!(frozen.clocks[0].window, frozen.records[0].window);
        assert_eq!(frozen.preview.coverage.missing_final, 0);
        assert_eq!(frozen.preview.coverage.invalid, 0);
    }
    #[test]
    fn cutoff_final_and_multiple_realms() {
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        probe(&r, 1, "editor", "0000000000000002");
        let mut early = request(1, 1, "0000000000000001", vec![]);
        early.final_segment = true;
        r.segment("owner", "owner", early);
        r.control("owner", PerformanceCaptureControlRequestV1::Stop)
            .unwrap();
        let mut final_one = request(1, 2, "0000000000000001", vec![]);
        final_one.final_segment = true;
        r.segment("owner", "owner", final_one);
        r.tick();
        assert!(r.view("owner", false).capture_token.is_none());
        c.set(STOP_US);
        r.tick();
        let s = r.state.lock().unwrap();
        assert_eq!(s.frozen.as_ref().unwrap().preview.coverage.missing_final, 1);
    }
    #[test]
    fn reload_isolates_clock_and_preserves_rate_generation_recovers_closure() {
        let (c, r) = setup(false, false);
        probe(&r, 1, "owner", "0000000000000001");
        for sequence in 1..=4 {
            assert_eq!(
                r.segment(
                    "owner",
                    "owner",
                    request(1, sequence, "0000000000000001", vec![input()])
                )
                .accepted_records,
                1
            );
        }
        probe(&r, 1, "owner", "0000000000000002");
        assert_eq!(
            r.segment(
                "owner",
                "owner",
                request(1, 1, "0000000000000002", vec![input()])
            )
            .disposition,
            PerformanceSegmentDispositionV1::RateLimited
        );
        assert!(
            r.clock_probe(
                "owner",
                "owner",
                PerformanceClockProbeRequestV1 {
                    capture_generation: 1,
                    realm_instance: "0000000000000001".into(),
                    presentation: PerformancePresentationV1::Owner
                }
            )
            .is_none()
        );
        c.set(1_000_000);
        assert_eq!(
            r.segment(
                "owner",
                "owner",
                request(1, 2, "0000000000000002", vec![input()])
            )
            .accepted_records,
            1
        );
        let mut invalid = input();
        invalid.stage = Stage::NativeDispatch;
        assert_eq!(
            r.segment(
                "owner",
                "owner",
                request(1, 3, "0000000000000002", vec![invalid])
            )
            .disposition,
            PerformanceSegmentDispositionV1::Invalid
        );
        assert_eq!(
            r.segment(
                "owner",
                "owner",
                request(1, 4, "0000000000000002", vec![input()])
            )
            .disposition,
            PerformanceSegmentDispositionV1::Closed
        );
        let f = stop(&c, &r);
        assert_ne!(f.records[0].clock, f.records[4].clock);
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::Record {
                extend_until_jobs_settle: false,
            },
        )
        .unwrap();
        probe(&r, 2, "owner", "0000000000000002");
        assert_eq!(
            r.segment(
                "owner",
                "owner",
                request(1, 1, "0000000000000002", vec![input()])
            )
            .disposition,
            PerformanceSegmentDispositionV1::Inactive
        );
        assert_eq!(
            r.segment(
                "owner",
                "owner",
                request(2, 1, "0000000000000002", vec![input()])
            )
            .accepted_records,
            1
        );
    }
    #[test]
    fn four_timestamps_alignment_and_unobserved_worker_start() {
        let (c, r) = setup(false, false);
        c.set(2000);
        let p = probe(&r, 1, "owner", "0000000000000001");
        let mut q = request(1, 1, "0000000000000001", vec![input()]);
        q.clock_probes.push(PerformanceClockProbeV1 {
            ticket: p.ticket,
            client_send_ms: 1.0,
            host_receive_us: p.host_receive_us,
            host_send_us: p.host_send_us,
            client_receive_ms: 2.0,
        });
        assert_eq!(r.segment("owner", "owner", q).accepted_records, 1);
        let mut worker = native(Stage::WorkerExecute);
        worker.realm = Realm::Worker;
        r.ingest("owner", &worker, Some(1000), false);
        r.ingest("owner", &worker, None, false);
        let f = stop(&c, &r);
        assert_eq!(f.records[0].placement, PerformancePlacementV1::Placed);
        assert_eq!(f.records[1].placement, PerformancePlacementV1::Unplaced);
        assert_eq!(f.records[1].start_us, None);
        assert_eq!(f.preview.coverage.duplicate, 1);
    }
    #[test]
    fn watching_eviction_releases_source_bulk_and_worker_dedup() {
        let (c, r) = setup(true, false);
        r.ingest("owner", &native(Stage::ControlReadTotal), Some(0), false);
        let mut worker = native(Stage::WorkerExecute);
        worker.realm = Realm::Worker;
        r.ingest("owner", &worker, None, false);
        c.set(WATCH_US);
        r.tick();
        {
            let s = r.state.lock().unwrap();
            assert_eq!(s.active.as_ref().unwrap().records.len(), 2);
        }
        c.set(WATCH_US + 1001);
        r.tick();
        {
            let s = r.state.lock().unwrap();
            let a = s.active.as_ref().unwrap();
            assert_eq!(a.records.len(), 0);
            assert_eq!(a.occupied[HOST], 0);
            assert_eq!(a.bulk[HOST], 0);
            assert!(a.worker_seen.is_empty());
        }
        r.ingest("owner", &worker, None, false);
        assert_eq!(
            r.state
                .lock()
                .unwrap()
                .active
                .as_ref()
                .unwrap()
                .records
                .len(),
            1
        );
    }
    #[test]
    fn cumulative_native_structural_counts_stay_exact_above_legacy_v1_bounds() {
        let (c, r) = setup(true, false);
        c.set(1000);
        let mut sample = native(Stage::ControlReadTotal);
        sample.bytes = Some(8 * 1024 * 1024 * 1024);
        sample.calls = Some(2_000_000);
        r.ingest("owner", &sample, Some(0), false);
        sample.bytes = Some(MAX_EXPORT_COUNT);
        r.ingest("owner", &sample, Some(0), false);
        sample.bytes = Some(MAX_EXPORT_COUNT + 1);
        r.ingest("owner", &sample, Some(0), false);
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
        let token = r.view("owner", false).capture_token.unwrap();
        let frozen = r.frozen("owner", &token).unwrap();
        assert_eq!(frozen.records[0].bytes, Some(8 * 1024 * 1024 * 1024));
        assert_eq!(frozen.records[0].calls, Some(2_000_000));
        assert_eq!(frozen.records[1].bytes, Some(MAX_EXPORT_COUNT));
        assert_eq!(frozen.records[2].bytes, None);
        assert_eq!(frozen.preview.coverage.invalid, 1);
        let bytes = crate::performance_capture_file::encode(
            &frozen.records,
            &frozen.preview,
            frozen.environment,
            frozen.clocks,
            frozen.facts,
        )
        .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            json["prisena"]["records"][0]["bytes"].as_u64(),
            Some(8 * 1024 * 1024 * 1024)
        );
        assert_eq!(
            json["prisena"]["records"][1]["bytes"].as_u64(),
            Some(MAX_EXPORT_COUNT)
        );
    }
    #[test]
    fn source_bulk_global_capacity_and_identity_limits() {
        let (c, r) = setup(false, false);
        r.ingest("owner", &native(Stage::ControlReadTotal), Some(0), false);
        let mut s = r.state.lock().unwrap();
        let a = s.active.as_mut().unwrap();
        let record = a.records.front().unwrap().record.clone();
        a.records.clear();
        a.occupied = [0; SOURCES];
        a.bulk = [0; SOURCES];
        for _ in 0..5000 {
            assert!(a.insert(record.clone(), HOST, 0, 0, MAX_CAPTURE_RECORDS));
        }
        assert!(!a.insert(record.clone(), HOST, 0, 0, MAX_CAPTURE_RECORDS));
        let mut span = record.clone();
        span.stage = Stage::NativeDispatch;
        span.kind = PerformanceKind::Span;
        for _ in 0..5000 {
            assert!(a.insert(span.clone(), HOST, 0, 0, MAX_CAPTURE_RECORDS));
        }
        assert!(!a.insert(span, HOST, 0, 0, MAX_CAPTURE_RECORDS));
        let mut ids = Ids::new(1);
        assert_eq!(ids.get(Some("first"), &mut a.coverage), 1);
        assert_eq!(ids.get(Some("second"), &mut a.coverage), 0);
        assert_eq!(a.coverage.identity_overflow, 1);
        drop(s);
        c.set(1);
    }
    #[test]
    fn stderr_ingress_has_registration_dedup_rate_and_endpoint_closure() {
        let r = PerformanceRecorder::new(Arc::new(FakeClock::default()));
        probe(&r, 0, "owner", "0000000000000001");
        let q = request(0, 1, "0000000000000001", vec![input()]);
        assert_eq!(
            r.stderr_segment("owner", "owner", &q),
            PerformanceSegmentDispositionV1::Accepted
        );
        assert_eq!(
            r.stderr_segment("owner", "owner", &q),
            PerformanceSegmentDispositionV1::Duplicate
        );
        for seq in 2..=4 {
            assert_eq!(
                r.stderr_segment(
                    "owner",
                    "owner",
                    &request(0, seq, "0000000000000001", vec![])
                ),
                PerformanceSegmentDispositionV1::Accepted
            );
        }
        assert_eq!(
            r.stderr_segment("owner", "owner", &request(0, 5, "0000000000000001", vec![])),
            PerformanceSegmentDispositionV1::RateLimited
        );
        r.close_input("owner");
        assert_eq!(
            r.stderr_segment("owner", "owner", &q),
            PerformanceSegmentDispositionV1::Closed
        );
    }
    #[test]
    fn widest_ingress_is_bounded_before_retention() {
        let base = serde_json::to_value(request(1, 1, "0000000000000001", vec![input()])).unwrap();
        for (field, value) in [
            (
                "records",
                serde_json::json!(vec![serde_json::to_value(input()).unwrap(); 257]),
            ),
            (
                "clockProbes",
                serde_json::json!(vec![
                    serde_json::json!({"ticket":1,"clientSendMs":0,"hostReceiveUs":0,"hostSendUs":0,"clientReceiveMs":0});
                    9
                ]),
            ),
            ("realmInstance", serde_json::json!("a".repeat(17))),
        ] {
            let mut v = base.clone();
            v[field] = value;
            assert!(serde_json::from_value::<PerformanceSegmentRequestV1>(v).is_err());
        }
        let mut v = base.clone();
        v["records"][0]["attemptId"] = serde_json::json!("a".repeat(97));
        assert!(serde_json::from_value::<PerformanceSegmentRequestV1>(v).is_err());
        let mut v = base;
        v["records"][0]["safeCode"] = serde_json::json!("arbitrarySafeLookingCode");
        assert!(serde_json::from_value::<PerformanceSegmentRequestV1>(v).is_err());
    }
    #[test]
    fn privacy_sentinels_never_reach_export_or_summary() {
        let (c, r) = setup(false, false);
        let mut n = native(Stage::NativeDispatch);
        n.provider_id = Some("ProviderSecret99999".into());
        n.epoch_reference = Some("EpochSecret20261006".into());
        n.attempt_id = Some("AttemptSecret1712345678901".into());
        n.safe_code = Some(PluginPerformanceCode::OtherFailure);
        r.ingest("owner", &n, Some(0), false);
        probe(&r, 1, "EditorLabelSecret", "0000000000000001");
        let mut q = input();
        q.job_id = Some("JobSecret99999".into());
        q.provider_id = n.provider_id.clone();
        q.attempt_id = n.attempt_id.clone();
        r.segment(
            "owner",
            "EditorLabelSecret",
            request(1, 1, "0000000000000001", vec![q]),
        );
        let f = stop(&c, &r);
        let bytes = crate::performance_capture_file::encode(
            &f.records,
            &f.preview,
            f.environment,
            f.clocks,
            f.facts,
        )
        .unwrap();
        let text = String::from_utf8(bytes).unwrap();
        for sentinel in [
            "ProviderSecret99999",
            "EpochSecret20261006",
            "AttemptSecret1712345678901",
            "JobSecret99999",
            "Secret20261006",
            "EditorLabelSecret",
            "/private/error",
            "SELECT",
            "secret-value",
            "1712345678901",
        ] {
            assert!(!text.contains(sentinel), "{sentinel}");
            assert!(!f.preview.summary.contains(sentinel));
        }
        assert!(!text.contains("0000000000000001"));
    }
    #[test]
    fn closure_saturation_fails_closed_and_another_owners_capture_preserves_stderr() {
        let r = PerformanceRecorder::new(Arc::new(FakeClock::default()));
        let req = PerformanceClockProbeRequestV1 {
            capture_generation: 0,
            realm_instance: "0000000000000001".into(),
            presentation: PerformancePresentationV1::Owner,
        };
        r.clock_probe("B", "B", req.clone()).unwrap();
        r.control("A", PerformanceCaptureControlRequestV1::Watch)
            .unwrap();
        assert_eq!(
            r.stderr_segment("B", "B", &request(0, 1, "0000000000000001", vec![input()])),
            PerformanceSegmentDispositionV1::Accepted
        );
        for i in 0..65 {
            r.close_input(&format!("blocked{i}"));
        }
        assert!(r.clock_probe("new", "new", req).is_none());
        assert_eq!(
            r.stderr_segment("B", "B", &request(0, 2, "0000000000000001", vec![input()])),
            PerformanceSegmentDispositionV1::Closed
        );
        r.control("A", PerformanceCaptureControlRequestV1::Watch)
            .unwrap();
        assert_eq!(
            r.stderr_segment("B", "B", &request(0, 2, "0000000000000001", vec![input()])),
            PerformanceSegmentDispositionV1::Accepted
        );
    }

    #[test]
    fn fixed_record_arenas_have_explicit_eight_mib_conversion_budget() {
        assert!(
            (std::mem::size_of::<Stored>() + std::mem::size_of::<PerformanceCaptureRecordV1>())
                * MAX_CAPTURE_RECORDS
                <= 8 * 1024 * 1024
        );
    }
    fn stream(
        generation: u64,
        stage: prisena_format_plugin_contract::worker_diagnostics::Stage,
        edge: prisena_format_plugin_contract::worker_diagnostics::Edge,
        scope: u64,
        at: u64,
        proved: bool,
    ) -> prisena_format_plugin_host::WorkerDiagnosticObservation {
        prisena_format_plugin_host::WorkerDiagnosticObservation {
            generation,
            owner: "owner".into(),
            provider: "provider.SENTINEL".into(),
            epoch: "PID1791244800000.SENTINEL".into(),
            job: Some("/secret/SELECT_value_raw_error_label.SENTINEL".into()),
            operation: Some(prisena_format_plugin_contract::OperationClassV1::EngineExecution),
            clock_proved: proved,
            clock_uncertainty_us: proved.then_some(100),
            dropped: 0,
            endpoint_closed: false,
            native_startup: None,
            record: prisena_format_plugin_contract::worker_diagnostics::Record {
                job: 7,
                scope,
                tick: 1791244800000000000 + at * 1000,
                value: 0,
                auxiliary: 0,
                stage,
                edge,
                flags: 0,
            },
        }
    }
    fn feed_stream(
        r: &PerformanceRecorder,
        c: &FakeClock,
        input: prisena_format_plugin_host::WorkerDiagnosticObservation,
    ) {
        r.ingest_worker_stream(input, 1791244800000000000 + c.now_us() * 1000, c.now_us());
    }
    fn frozen_stream(r: &PerformanceRecorder) -> FrozenPerformanceCapture {
        let token = r.view("owner", false).capture_token.unwrap();
        r.frozen("owner", &token).unwrap()
    }
    #[test]
    fn worker_real_scopes_join_and_missing_or_unaligned_starts_remain_partial() {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        let (c, r) = setup(false, false);
        c.set(1000);
        feed_stream(&r, &c, stream(1, D::Job, Edge::Begin, 1, 1000, true));
        c.set(5000);
        feed_stream(&r, &c, stream(1, D::Job, Edge::End, 1, 5000, true));
        feed_stream(&r, &c, stream(1, D::QueryPlan, Edge::End, 2, 5000, true));
        feed_stream(
            &r,
            &c,
            stream(1, D::QueryExecute, Edge::Begin, 3, 5000, false),
        );
        c.set(6000);
        feed_stream(
            &r,
            &c,
            stream(1, D::QueryExecute, Edge::End, 3, 6000, false),
        );
        feed_stream(&r, &c, stream(0, D::Job, Edge::Begin, 4, 6000, true));
        let mut wrong = stream(1, D::Job, Edge::Begin, 5, 6000, true);
        wrong.owner = "other".into();
        feed_stream(&r, &c, wrong);
        c.set(60_000_000);
        r.tick();
        c.set(61_000_000);
        r.tick();
        let f = frozen_stream(&r);
        assert_eq!(f.records.len(), 3);
        assert_eq!(
            f.clocks
                .iter()
                .find(|c| c.clock == 1)
                .unwrap()
                .uncertainty_us,
            Some(100)
        );
        let complete = &f.records[0];
        assert_eq!(complete.dur_us, 4000);
        assert_eq!(complete.code, Some(PluginPerformanceCode::Available));
        assert_ne!(complete.attempt, 0);
        assert_ne!(complete.job, 0);
        for missing in &f.records[1..] {
            assert_eq!(missing.start_us, None);
            assert_eq!(missing.placement, PerformancePlacementV1::Unplaced);
            assert_eq!(missing.code, Some(PluginPerformanceCode::MissingBegin));
        }
        let bytes = crate::performance_capture_file::encode(
            &f.records,
            &f.preview,
            f.environment,
            f.clocks,
            f.facts,
        )
        .unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        let scopes: Vec<_> = json["traceEvents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["pid"] == 4 && e["ph"] == "X")
            .collect();
        assert_eq!(
            scopes.len(),
            1,
            "terminal-only and unproved records have no fake trace span"
        );
        assert_eq!(scopes[0]["dur"], 4000);
        assert_eq!(json["prisena"]["manifest"]["clocks"][0]["clock"], 1);
        assert_eq!(
            json["prisena"]["manifest"]["clocks"][0]["uncertaintyUs"],
            100
        );
        for sentinel in [
            "1791244800000",
            "SENTINEL",
            "/secret",
            "SELECT_value",
            "raw_error",
            "PID",
        ] {
            assert!(!text.contains(sentinel));
            assert!(!f.preview.summary.contains(sentinel));
        }
    }
    #[test]
    fn worker_export_separates_epochs_and_preserves_resource_counters_and_terminal_outcome() {
        use prisena_format_plugin_contract::worker_diagnostics::{CANCELED, Edge, Stage as D};
        let (c, r) = setup(false, false);
        c.set(1000);
        feed_stream(&r, &c, stream(1, D::Finalize, Edge::Begin, 1, 1000, true));
        c.set(2000);
        let mut end = stream(1, D::Finalize, Edge::End, 1, 2000, true);
        end.record.flags = 1 | CANCELED;
        end.clock_uncertainty_us = Some(250);
        feed_stream(&r, &c, end);
        let mut counter = stream(1, D::QueryReservation, Edge::Summary, 0, 2000, true);
        counter.epoch = "second-private-epoch".into();
        counter.record.value = 123456;
        feed_stream(&r, &c, counter);
        // Invalid owner/generation/unproved uncertainty cannot widen a trusted clock.
        for (generation, owner, proved) in
            [(0, "owner", true), (1, "other", true), (1, "owner", false)]
        {
            let mut wrong = stream(generation, D::SpillRows, Edge::Summary, 0, 2000, proved);
            wrong.owner = owner.into();
            wrong.clock_uncertainty_us = Some(999999);
            feed_stream(&r, &c, wrong);
        }
        c.set(60_000_000);
        r.tick();
        c.set(61_000_000);
        r.tick();
        let f = frozen_stream(&r);
        assert_eq!(
            f.records[0].outcome,
            Some(crate::host_api::PluginPerformanceOutcome::Canceled)
        );
        assert_eq!(
            f.clocks
                .iter()
                .find(|c| c.clock == 1)
                .unwrap()
                .uncertainty_us,
            Some(250)
        );
        let json: serde_json::Value = serde_json::from_slice(
            &crate::performance_capture_file::encode(
                &f.records,
                &f.preview,
                f.environment,
                f.clocks,
                f.facts,
            )
            .unwrap(),
        )
        .unwrap();
        let events = json["traceEvents"].as_array().unwrap();
        let scope = events
            .iter()
            .find(|e| e["pid"] == 4 && e["ph"] == "X")
            .unwrap();
        let resource = events
            .iter()
            .find(|e| e["pid"] == 4 && e["ph"] == "C")
            .unwrap();
        assert_ne!(scope["tid"], resource["tid"]);
        assert_eq!(resource["args"]["bytes"], 123456);
        assert!(events.iter().any(|e| e["pid"] == 4 && e["ph"] == "M"));
        let canceled = json["prisena"]["report"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["canceled"] == 1)
            .unwrap();
        assert_eq!(canceled["partial"], 1);
        assert_eq!(canceled["medianUs"], serde_json::Value::Null);
        assert_eq!(canceled["p95Us"], serde_json::Value::Null);
    }
    #[test]
    fn invalid_flagged_end_cannot_change_the_observed_begin_outcome() {
        use prisena_format_plugin_contract::worker_diagnostics::{CANCELED, Edge, Stage as D};
        let (c, r) = setup(false, false);
        c.set(1000);
        feed_stream(&r, &c, stream(1, D::Finalize, Edge::Begin, 1, 1000, true));
        let mut end = stream(1, D::Finalize, Edge::End, 1, 500, true);
        end.record.flags = 1 | CANCELED;
        feed_stream(&r, &c, end);
        c.set(60_000_000);
        r.tick();
        c.set(61_000_000);
        r.tick();
        let f = frozen_stream(&r);
        assert_eq!(f.preview.coverage.invalid, 1);
        assert_eq!(
            f.records[0].outcome,
            Some(crate::host_api::PluginPerformanceOutcome::Observed)
        );
        assert_eq!(f.records[0].code, Some(PluginPerformanceCode::MissingEnd));
    }
    #[test]
    fn a_genuine_end_repairs_provisional_missing_end_after_reported_loss() {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        for loss_kind in 0..3 {
            let (c, r) = setup(false, false);
            c.set(1000);
            feed_stream(&r, &c, stream(1, D::Job, Edge::Begin, 1, 1000, true));
            c.set(2000);
            if loss_kind != 0 {
                let mut lost = stream(1, D::SpillRows, Edge::Summary, 0, 2000, true);
                lost.dropped = 1;
                if loss_kind == 2 {
                    lost.record.edge = Edge::Partial;
                    lost.record.tick = 0;
                }
                feed_stream(&r, &c, lost);
            }
            c.set(5000);
            let mut end = stream(1, D::Job, Edge::End, 1, 5000, true);
            end.dropped = u64::from(loss_kind == 0);
            feed_stream(&r, &c, end);
            c.set(60_000_000);
            r.tick();
            c.set(61_000_000);
            r.tick();
            let f = frozen_stream(&r);
            assert_eq!(f.records[0].start_us, Some(1000));
            assert_eq!(f.records[0].dur_us, 4000);
            assert_eq!(f.records[0].code, Some(PluginPerformanceCode::Partial));
            assert_eq!(f.preview.coverage.duplicate, 0);
            assert_eq!(f.preview.coverage.local_overflow, 1);
            assert_eq!(f.preview.coverage.closed_realms, 0);
        }
    }
    #[test]
    fn absent_ends_and_retired_or_lossy_endpoints_never_invent_running_duration() {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        for failure in [0, 1, 2] {
            let (c, r) = setup(false, false);
            c.set(1000);
            feed_stream(&r, &c, stream(1, D::Job, Edge::Begin, 1, 1000, true));
            c.set(5000);
            if failure != 0 {
                let mut lost = stream(1, D::Lanes, Edge::Partial, 0, 5000, false);
                if failure == 1 {
                    lost.record.tick = 0;
                    lost.endpoint_closed = true;
                } else {
                    lost.record.edge = Edge::Summary;
                    lost.dropped = 1;
                }
                feed_stream(&r, &c, lost);
            }
            c.set(60_000_000);
            r.tick();
            c.set(61_000_000);
            r.tick();
            let f = frozen_stream(&r);
            let scope = &f.records[0];
            assert_eq!(scope.start_us, Some(1000));
            assert_eq!(scope.dur_us, 0, "absence is not elapsed-time evidence");
            assert_eq!(scope.code, Some(PluginPerformanceCode::MissingEnd));
            assert_eq!(scope.lane_partial, Some(true));
            assert!(
                !f.records
                    .iter()
                    .any(|r| r.code == Some(PluginPerformanceCode::StillRunningAtCutoff))
            );
        }
    }
    #[test]
    fn worker_closure_and_absent_webview_finals_remain_in_the_loss_capture() {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        let (c, r) = setup(false, false);
        for (label, realm) in [
            ("owner", "0000000000000001"),
            ("editor", "0000000000000002"),
        ] {
            probe(&r, 1, label, realm);
        }
        let mut lost = stream(1, D::Lanes, Edge::Partial, 0, 0, false);
        lost.record.tick = 0;
        lost.endpoint_closed = true;
        feed_stream(&r, &c, lost);
        let loss = stop(&c, &r);
        assert_eq!(
            (
                loss.preview.coverage.closed_realms,
                loss.preview.coverage.missing_final
            ),
            (1, 2)
        );
        assert_eq!(loss.preview.coverage.invalid, 0);

        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::Discard {
                capture_token: loss.token,
            },
        )
        .unwrap();
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::Record {
                extend_until_jobs_settle: false,
            },
        )
        .unwrap();
        for (label, realm) in [
            ("owner", "0000000000000001"),
            ("editor", "0000000000000002"),
        ] {
            probe(&r, 2, label, realm);
        }
        r.control("owner", PerformanceCaptureControlRequestV1::Stop)
            .unwrap();
        for (label, realm) in [
            ("owner", "0000000000000001"),
            ("editor", "0000000000000002"),
        ] {
            let mut final_segment = request(2, 1, realm, vec![]);
            final_segment.final_segment = true;
            assert_eq!(
                r.segment("owner", label, final_segment).disposition,
                PerformanceSegmentDispositionV1::Accepted
            );
        }
        r.tick();
        let clean = frozen_stream(&r);
        assert_eq!(
            (
                clean.preview.coverage.closed_realms,
                clean.preview.coverage.missing_final,
                clean.preview.coverage.invalid
            ),
            (0, 0, 0)
        );
    }
    #[test]
    fn watching_keeps_recent_retirement_of_a_long_scope_without_inventing_its_end() {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        let (c, r) = setup(true, false);
        c.set(1000);
        feed_stream(
            &r,
            &c,
            stream(1, D::QueryExecute, Edge::Begin, 1, 1000, true),
        );
        c.set(35_000_000);
        let mut closed = stream(1, D::Lanes, Edge::Partial, 0, 0, false);
        closed.record.tick = 0;
        closed.endpoint_closed = true;
        feed_stream(&r, &c, closed);
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
        c.set(36_000_000);
        r.tick();
        let f = frozen_stream(&r);
        assert_eq!(f.records.len(), 1);
        assert!(f.records[0].start_us.unwrap() < 0);
        assert_eq!(f.records[0].dur_us, 0);
        assert_eq!(f.records[0].code, Some(PluginPerformanceCode::MissingEnd));
        assert_eq!(f.preview.coverage.closed_realms, 1);
    }
    #[test]
    fn empty_watching_snapshot_keeps_native_proof_and_error_after_history_expires() {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        let (c, r) = setup(true, false);
        c.set(1000);
        let mut counter = stream(1, D::QueryReservation, Edge::Summary, 0, 1000, true);
        counter.record.value = 1024;
        counter.clock_uncertainty_us = Some(321);
        feed_stream(&r, &c, counter);
        c.set(40_000_000);
        r.tick();
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
        c.set(41_000_000);
        r.tick();
        let f = frozen_stream(&r);
        assert!(f.records.is_empty());
        let json: serde_json::Value = serde_json::from_slice(
            &crate::performance_capture_file::encode(
                &f.records,
                &f.preview,
                f.environment,
                f.clocks,
                f.facts,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(json["prisena"]["manifest"]["clocks"][0]["clock"], 1);
        assert_eq!(json["prisena"]["manifest"]["clocks"][0]["window"], 1);
        assert_eq!(
            json["prisena"]["manifest"]["clocks"][0]["uncertaintyUs"],
            321
        );
    }
    #[test]
    fn watching_retains_real_old_begin_and_clips_completion_to_snapshot_cutoff() {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        let (c, r) = setup(true, false);
        c.set(1000);
        feed_stream(
            &r,
            &c,
            stream(1, D::QueryExecute, Edge::Begin, 1, 1000, true),
        );
        c.set(35_000_000);
        r.control(
            "owner",
            PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 1,
            },
        )
        .unwrap();
        assert!(r.view("owner", false).capture_token.is_none());
        c.set(36_000_000);
        feed_stream(
            &r,
            &c,
            stream(1, D::QueryExecute, Edge::End, 1, 36_000_000, true),
        );
        r.tick();
        let f = frozen_stream(&r);
        assert_eq!(f.records.len(), 1);
        assert_eq!(
            f.records[0].code,
            Some(PluginPerformanceCode::StillRunningAtCutoff)
        );
        assert_eq!(f.records[0].dur_us, 34_999_000);
        assert!(f.records[0].start_us.unwrap() < 0);
        assert_eq!(
            r.view("owner", false).phase,
            PerformanceCapturePhaseV1::Watching
        );
        c.set(700_000_000);
        r.tick();
        assert_eq!(
            r.state
                .lock()
                .unwrap()
                .active
                .as_ref()
                .unwrap()
                .worker_scopes
                .len(),
            0
        );
    }
    #[test]
    fn streaming_and_terminal_read_summaries_are_one_observation_in_either_arrival_order() {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage as D};
        for first in [true, false] {
            let (c, r) = setup(false, false);
            c.set(1000);
            let mut terminal = native(Stage::WorkerOpenRead);
            terminal.realm = Realm::Worker;
            terminal.job_id = Some("/secret/SELECT_value_raw_error_label.SENTINEL".into());
            terminal.epoch_reference = Some("PID1791244800000.SENTINEL".into());
            let terminal_ingress = || r.ingest("owner", &terminal, None, false);
            if first {
                terminal_ingress();
            }
            let mut summary = stream(1, D::OpenRead, Edge::Summary, 0, 1000, true);
            summary.record.value = 1000;
            feed_stream(&r, &c, summary);
            if !first {
                terminal_ingress();
            }
            c.set(60_000_000);
            r.tick();
            c.set(61_000_000);
            r.tick();
            let f = frozen_stream(&r);
            assert_eq!(f.records.len(), 1);
            assert_eq!(f.preview.report[0].count, 1);
        }
    }
}
