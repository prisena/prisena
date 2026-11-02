//! D-H5: one process-wide budget for each original native Credential Binding.
//! Only counters and correlation are retained, never credentials or endpoints.
use super::dispatch::DispatchState;
use super::*;
use std::alloc::Layout;
use std::sync::Mutex;

use super::pins::{CONNECTIONS, ID_BYTES};
// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
// ADR-0245 D-H5 supplies these acquisition policies; resource caps are unchanged.
const WINDOW: Duration = Duration::from_secs(60);
const FOREGROUND: u8 = 12;
const AUTOMATIC: u8 = 1;
// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
// Until a success is recorded in this rolling window, serialize acquisitions
// for the Binding so an initial parallel burst cannot multiply failed preauth.
const UNPROVEN_IN_FLIGHT: usize = 1;
const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsAcquisitionKind {
    ConnectionCheck,
    ForegroundDirect,
    AutomaticVisible,
    AutomaticExpanded,
}
impl HdfsAcquisitionKind {
    fn automatic(self) -> bool {
        matches!(self, Self::AutomaticVisible | Self::AutomaticExpanded)
    }
    fn floor(self) -> Duration {
        match self {
            Self::AutomaticExpanded => Duration::from_secs(900),
            _ => Duration::from_secs(300),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsKdcRefusal {
    AuthPaused,
    AutomaticPaused,
    RateLimited,
    Backoff,
    Clock,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HdfsKdcBudgetSnapshot {
    pub used: u8,
    pub automatic_used: u8,
    pub auth_paused: bool,
    pub automatic_paused: bool,
    pub refusal: Option<HdfsKdcRefusal>,
    pub retry_at: Option<Instant>,
}
impl HdfsKdcBudgetSnapshot {
    pub fn waits_for_acquisition(self) -> bool {
        self.refusal == Some(HdfsKdcRefusal::RateLimited) && self.used < FOREGROUND
    }
}
#[derive(Clone, Copy, Eq, PartialEq)]
struct BindingKey {
    bytes: [u8; ID_BYTES],
    length: usize,
}
impl BindingKey {
    fn new(text: &str) -> Result<Self> {
        if text.is_empty() || text.len() > ID_BYTES {
            return Err(HdfsAccessFailure::Authority);
        }
        let mut bytes = [0; ID_BYTES];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Ok(Self {
            bytes,
            length: text.len(),
        })
    }
    fn matches(&self, text: &str) -> bool {
        self.bytes[..self.length] == *text.as_bytes()
    }
}
#[derive(Clone, Copy)]
struct Flight {
    ordinal: u64,
    deadline: Instant,
    released_with_unknown_result: bool,
}
#[derive(Clone, Copy)]
struct Preparing {
    ordinal: u64,
    deadline: Instant,
}
struct State {
    attempts: [Option<(Instant, bool)>; FOREGROUND as usize],
    last_now: Instant,
    used: u8,
    automatic_used: u8,
    last_check: Option<Instant>,
    auth_paused: bool,
    automatic_paused: bool,
    retry_at: Option<Instant>,
    network_failures: u32,
    next: u64,
    last_success: u64,
    last_success_at: Option<Instant>,
    flights: [Option<Flight>; FOREGROUND as usize],
    preparing: [Option<Preparing>; FOREGROUND as usize],
    next_preparing: u64,
    last_network: u64,
    auth_pause_at: u64,
    policy_pause_at: u64,
}
impl State {
    fn new(now: Instant) -> Self {
        Self {
            attempts: [None; FOREGROUND as usize],
            last_now: now,
            used: 0,
            automatic_used: 0,
            last_check: None,
            auth_paused: false,
            automatic_paused: false,
            retry_at: None,
            network_failures: 0,
            next: 0,
            last_success: 0,
            last_success_at: None,
            flights: [None; FOREGROUND as usize],
            preparing: [None; FOREGROUND as usize],
            next_preparing: 0,
            last_network: 0,
            auth_pause_at: 0,
            policy_pause_at: 0,
        }
    }
    fn query(&mut self, kind: HdfsAcquisitionKind, now: Instant) -> HdfsKdcBudgetSnapshot {
        self.query_owned(kind, now, None)
    }
    fn query_owned(
        &mut self,
        kind: HdfsAcquisitionKind,
        now: Instant,
        own: Option<u64>,
    ) -> HdfsKdcBudgetSnapshot {
        let mut refusal = None;
        let mut retry_at = None;
        if now < self.last_now {
            refusal = Some(HdfsKdcRefusal::Clock);
        } else {
            self.last_now = now;
            // Only normally released unknown results expire. A forgotten active
            // debit remains closed under the existing lost-driver policy.
            for flight in &mut self.flights {
                if flight.is_some_and(|flight| {
                    flight.released_with_unknown_result && now >= flight.deadline
                }) {
                    *flight = None;
                }
            }
            for preparation in &mut self.preparing {
                if preparation.is_some_and(|hold| now >= hold.deadline) {
                    *preparation = None;
                }
            }
            for attempt in &mut self.attempts {
                if attempt.is_some_and(|(started, _)| now.duration_since(started) >= WINDOW) {
                    *attempt = None;
                }
            }
            self.used = self.attempts.iter().flatten().count() as u8;
            self.automatic_used = self
                .attempts
                .iter()
                .flatten()
                .filter(|(_, automatic)| *automatic)
                .count() as u8;
            if self.auth_paused {
                if kind != HdfsAcquisitionKind::ConnectionCheck {
                    refusal = Some(HdfsKdcRefusal::AuthPaused);
                } else if let Some(last) = self.last_check
                    && now.duration_since(last) < WINDOW
                {
                    refusal = Some(HdfsKdcRefusal::AuthPaused);
                    retry_at = last.checked_add(WINDOW);
                }
            }
            if refusal.is_none() && kind.automatic() {
                if self.automatic_paused {
                    refusal = Some(HdfsKdcRefusal::AutomaticPaused);
                } else if let Some(retry) = self.retry_at
                    && now < retry
                {
                    refusal = Some(HdfsKdcRefusal::Backoff);
                    retry_at = Some(retry);
                }
            }
            if refusal.is_none()
                && !self
                    .last_success_at
                    .is_some_and(|success| now.duration_since(success) < WINDOW)
                && self.flights.iter().flatten().count()
                    + self
                        .preparing
                        .iter()
                        .flatten()
                        .filter(|hold| Some(hold.ordinal) != own)
                        .count()
                    >= UNPROVEN_IN_FLIGHT
            {
                refusal = Some(HdfsKdcRefusal::RateLimited);
                retry_at = self
                    .flights
                    .iter()
                    .flatten()
                    .map(|flight| flight.deadline)
                    .chain(
                        self.preparing
                            .iter()
                            .flatten()
                            .filter(|hold| Some(hold.ordinal) != own)
                            .map(|hold| hold.deadline),
                    )
                    .min();
            }
            if refusal.is_none() && own.is_none() && self.preparing.iter().all(Option::is_some) {
                // This is bounded synchronization capacity, not exhaustion of
                // the acquisition window. Accepted operations wait without
                // holding an NN channel until a hold converts or retires.
                refusal = Some(HdfsKdcRefusal::RateLimited);
                retry_at = self
                    .preparing
                    .iter()
                    .flatten()
                    .map(|hold| hold.deadline)
                    .min();
            }
            if refusal.is_none()
                && (self.used >= FOREGROUND
                    || (kind.automatic()
                        && (self.automatic_used >= AUTOMATIC || self.used >= FOREGROUND - 1)))
            {
                refusal = Some(HdfsKdcRefusal::RateLimited);
                let capacity = if kind.automatic() {
                    FOREGROUND - 1
                } else {
                    FOREGROUND
                };
                let mut total_retry = None;
                if self.used >= capacity {
                    let mut starts = self
                        .attempts
                        .map(|attempt| attempt.map(|(started, _)| started));
                    starts.sort_unstable();
                    total_retry = starts
                        .into_iter()
                        .flatten()
                        .nth(usize::from(self.used - capacity))
                        .and_then(|started| started.checked_add(WINDOW));
                }
                let automatic_retry = (kind.automatic() && self.automatic_used >= AUTOMATIC)
                    .then(|| {
                        self.attempts
                            .iter()
                            .flatten()
                            .filter(|(_, automatic)| *automatic)
                            .map(|(started, _)| *started)
                            .max()
                            .and_then(|started| started.checked_add(WINDOW))
                    })
                    .flatten();
                retry_at = total_retry.into_iter().chain(automatic_retry).max();
            }
        }
        HdfsKdcBudgetSnapshot {
            used: self.used,
            automatic_used: self.automatic_used,
            auth_paused: self.auth_paused,
            automatic_paused: self.automatic_paused,
            refusal,
            retry_at,
        }
    }
    #[cfg(test)]
    fn debit(&mut self, kind: HdfsAcquisitionKind, now: Instant, deadline: Instant) -> Result<u64> {
        self.debit_owned(kind, now, deadline, None)
    }
    fn debit_owned(
        &mut self,
        kind: HdfsAcquisitionKind,
        now: Instant,
        deadline: Instant,
        own: Option<u64>,
    ) -> Result<u64> {
        if let Some(refusal) = self.query_owned(kind, now, own).refusal {
            return Err(HdfsAccessFailure::KdcBudget(refusal));
        }
        // Check every fallible funding slot before burning an attempt or ordinal.
        let next = self.next.checked_add(1).ok_or(HdfsAccessFailure::Funding)?;
        let attempt = self
            .attempts
            .iter()
            .position(Option::is_none)
            .ok_or(HdfsAccessFailure::Funding)?;
        let flight = self
            .flights
            .iter()
            .position(Option::is_none)
            .ok_or(HdfsAccessFailure::Funding)?;
        self.attempts[attempt] = Some((now, kind.automatic()));
        self.flights[flight] = Some(Flight {
            ordinal: next,
            deadline,
            released_with_unknown_result: false,
        });
        self.next = next;
        if let Some(own) = own {
            self.release_preparation(own);
        }
        self.used += 1;
        if kind.automatic() {
            self.automatic_used += 1;
        }
        if kind == HdfsAcquisitionKind::ConnectionCheck {
            self.last_check = Some(now);
        }
        Ok(self.next)
    }
    fn reserve_preparation(
        &mut self,
        kind: HdfsAcquisitionKind,
        now: Instant,
        deadline: Instant,
    ) -> Result<u64> {
        if now >= deadline {
            return Err(HdfsAccessFailure::Deadline);
        }
        if let Some(refusal) = self.query(kind, now).refusal {
            return Err(HdfsAccessFailure::KdcBudget(refusal));
        }
        let ordinal = self
            .next_preparing
            .checked_add(1)
            .ok_or(HdfsAccessFailure::Funding)?;
        let slot = self
            .preparing
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::RateLimited))?;
        *slot = Some(Preparing { ordinal, deadline });
        self.next_preparing = ordinal;
        Ok(ordinal)
    }
    fn release_preparation(&mut self, ordinal: u64) {
        if let Some(slot) = self
            .preparing
            .iter_mut()
            .find(|slot| slot.is_some_and(|hold| hold.ordinal == ordinal))
        {
            *slot = None;
        }
    }
    fn release_flight(&mut self, ordinal: u64) {
        if let Some(flight) = self
            .flights
            .iter_mut()
            .find(|flight| flight.is_some_and(|flight| flight.ordinal == ordinal))
        {
            *flight = None;
        }
    }
    fn finish_flight(&mut self, ordinal: u64, unknown: bool) {
        if unknown {
            if let Some(flight) = self
                .flights
                .iter_mut()
                .flatten()
                .find(|flight| flight.ordinal == ordinal)
            {
                flight.released_with_unknown_result = true;
            }
        } else {
            self.release_flight(ordinal);
        }
    }
    fn settle(
        &mut self,
        ordinal: u64,
        kind: HdfsAcquisitionKind,
        class: Option<HdfsFailureClass>,
        now: Instant,
        unknown: bool,
    ) {
        self.finish_flight(ordinal, unknown);
        // Cancellation/lock/revocation never resets a pause or erases a newer
        // result. In-flight work admitted before a successful Check cannot undo it.
        if now < self.last_now {
            return;
        }
        match class {
            None => {
                self.last_success = self.last_success.max(ordinal);
                self.last_success_at = Some(now);
                if ordinal >= self.auth_pause_at {
                    self.auth_paused = false;
                }
                if ordinal >= self.policy_pause_at {
                    self.automatic_paused = false;
                }
                if ordinal >= self.last_network {
                    self.network_failures = 0;
                    self.retry_at = None;
                }
            }
            Some(HdfsFailureClass::Authentication) if ordinal > self.last_success => {
                self.auth_paused = true;
                self.auth_pause_at = self.auth_pause_at.max(ordinal);
            }
            Some(HdfsFailureClass::EnvironmentPolicy) if ordinal > self.last_success => {
                self.automatic_paused = true;
                self.policy_pause_at = self.policy_pause_at.max(ordinal);
            }
            Some(HdfsFailureClass::Network)
                if ordinal > self.last_success && ordinal > self.last_network =>
            {
                self.last_network = ordinal;
                self.network_failures = self.network_failures.saturating_add(1);
                let floor = kind.floor();
                let multiplier = 1u32
                    .checked_shl(self.network_failures.saturating_sub(1))
                    .unwrap_or(u32::MAX);
                let delay = floor.saturating_mul(multiplier).min(MAX_BACKOFF.max(floor));
                self.retry_at = now.checked_add(delay);
            }
            _ => return,
        }
        self.last_now = now;
    }
}
struct Entry {
    key: BindingKey,
    state: State,
}
struct Table {
    entries: Box<[Option<Entry>]>,
    _payment: ledger::PersistentReservation,
}
// Static control, including its lazy Darwin mutex, is charged once before use.
// No binding history grows with edits: a registry-locked query removes retired
// Bindings. A late debit receipt cannot recreate a removed Binding.
static TABLE: Mutex<Option<Table>> = Mutex::new(None);
static TABLE_PAID: AtomicBool = AtomicBool::new(false);
static CHANGED: Notify = Notify::const_new();
static CHANGE_EPOCH: AtomicU64 = AtomicU64::new(0);
fn changed() {
    CHANGE_EPOCH.fetch_add(1, Ordering::AcqRel);
    CHANGED.notify_waiters();
}
/// Read-only settlement wakeup. It carries no identity, credential or debit.
pub struct HdfsKdcBudgetWatch(u64);
impl HdfsKdcBudgetWatch {
    pub fn capture() -> Self {
        Self(CHANGE_EPOCH.load(Ordering::Acquire))
    }
    pub async fn changed(self) {
        let notified = CHANGED.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if CHANGE_EPOCH.load(Ordering::Acquire) != self.0 {
            return;
        }
        notified.await;
    }
}
fn table() -> Result<std::sync::MutexGuard<'static, Option<Table>>> {
    let mut admission = None;
    if !TABLE_PAID.load(Ordering::Acquire) {
        let backing = if cfg!(target_os = "macos") {
            64 + 8 - 1
        } else {
            0
        };
        let layout = Layout::from_size_align(
            std::mem::size_of_val(&TABLE)
                + CONNECTIONS * std::mem::size_of::<Option<Entry>>()
                + std::mem::size_of_val(&TABLE_PAID)
                + std::mem::size_of_val(&CHANGED)
                + std::mem::size_of_val(&CHANGE_EPOCH)
                + 2 * backing,
            std::mem::align_of_val(&TABLE),
        )
        .map_err(|_| HdfsAccessFailure::Funding)?;
        admission = Some(
            ledger::HdfsAggregate::global()
                .reserve_persistent_owned(layout)
                .map_err(|_| HdfsAccessFailure::Funding)?,
        );
    }
    // The static Darwin Mutex is paid before its first actual lock/backing.
    let mut table = TABLE.lock().map_err(|_| HdfsAccessFailure::Funding)?;
    if table.is_none() {
        let mut payment = admission.take().ok_or(HdfsAccessFailure::Funding)?;
        // Initialize the fixed paid table in place on the heap. Building the
        // entire connection table as a stack temporary multiplies its Layout
        // across this initialization path and can exhaust a normal test stack.
        let mut entries = Vec::new();
        if entries.try_reserve_exact(CONNECTIONS).is_err() {
            drop(entries);
            payment.retired_after_owned_drop();
            return Err(HdfsAccessFailure::Funding);
        }
        entries.resize_with(CONNECTIONS, || None);
        *table = Some(Table {
            entries: entries.into_boxed_slice(),
            _payment: payment,
        });
        TABLE_PAID.store(true, Ordering::Release);
    }
    if let Some(mut unused) = admission {
        // Another initializer won. No resource ever used this redundant debit.
        unused.retired_after_owned_drop();
    }
    Ok(table)
}
fn entry(table: &mut Table, key: BindingKey, now: Instant) -> Result<&mut State> {
    let index = table
        .entries
        .iter()
        .position(|entry| entry.as_ref().is_some_and(|entry| entry.key == key))
        .or_else(|| table.entries.iter().position(Option::is_none))
        .ok_or(HdfsAccessFailure::Funding)?;
    Ok(&mut table.entries[index]
        .get_or_insert_with(|| Entry {
            key,
            state: State::new(now),
        })
        .state)
}
fn current(authority: &ConnectionAuthority, id: &str, revision: &str) -> Result<BindingKey> {
    let connection = authority
        .require_connection(id)
        .map_err(|_| HdfsAccessFailure::Authority)?;
    ensure_connection_revision(connection, revision).map_err(|_| HdfsAccessFailure::Authority)?;
    if !matches!(connection.access, ConnectionAccessV1::Hdfs(_))
        || !matches!(
            connection.credential_binding.source,
            CredentialSource::VaultStatic {}
        )
    {
        return Err(HdfsAccessFailure::Authority);
    }
    BindingKey::new(&connection.credential_binding.binding_id)
}
fn with_current<T>(
    authority: &ConnectionAuthority,
    id: &str,
    revision: &str,
    f: impl FnOnce(&mut State, BindingKey, Instant) -> Result<T>,
) -> Result<T> {
    let key = current(authority, id, revision)?;
    let mut guard = table()?;
    let table = guard.as_mut().ok_or(HdfsAccessFailure::Funding)?;
    let connections = authority.settings.snapshot().connections();
    for slot in table.entries.iter_mut() {
        if slot.as_ref().is_some_and(|entry| {
            !connections
                .iter()
                .any(|connection| entry.key.matches(&connection.credential_binding.binding_id))
        }) {
            *slot = None;
        }
    }
    let now = Instant::now();
    f(entry(table, key, now)?, key, now)
}
impl ConnectionAuthority {
    /// Registry-locked native scheduling query; no debit, vault read or IO.
    pub fn hdfs_kdc_budget(
        &self,
        id: &str,
        revision: &str,
        kind: HdfsAcquisitionKind,
    ) -> Result<HdfsKdcBudgetSnapshot> {
        with_current(self, id, revision, |state, _, now| {
            Ok(state.query(kind, now))
        })
    }
}
/// A pre-vault synchronization hold, not a KDC attempt/window debit. Only the
/// private acquisition path can turn it into the existing budget debit.
/// The fixed table uses the existing foreground/flight capacity, with no cache.
pub(crate) struct HdfsAcquisitionAdmission {
    key: BindingKey,
    ordinal: u64,
    kind: HdfsAcquisitionKind,
    active: bool,
}
impl HdfsAcquisitionAdmission {
    pub(super) fn renew_for_operation(&mut self, deadline: Instant) -> Result<()> {
        let mut guard = table()?;
        let state = guard
            .as_mut()
            .and_then(|table| {
                table
                    .entries
                    .iter_mut()
                    .flatten()
                    .find(|entry| entry.key == self.key)
            })
            .ok_or(HdfsAccessFailure::Authority)?;
        let hold = state
            .state
            .preparing
            .iter_mut()
            .flatten()
            .find(|hold| hold.ordinal == self.ordinal)
            .ok_or(HdfsAccessFailure::Deadline)?;
        if Instant::now() >= hold.deadline {
            return Err(HdfsAccessFailure::Deadline);
        }
        hold.deadline = deadline;
        Ok(())
    }
    pub(super) fn snapshot(&self) -> Result<HdfsKdcBudgetSnapshot> {
        let mut guard = table()?;
        let entry = guard
            .as_mut()
            .and_then(|table| {
                table
                    .entries
                    .iter_mut()
                    .flatten()
                    .find(|entry| entry.key == self.key)
            })
            .ok_or(HdfsAccessFailure::Authority)?;
        Ok(entry
            .state
            .query_owned(self.kind, Instant::now(), Some(self.ordinal)))
    }
}
impl Drop for HdfsAcquisitionAdmission {
    fn drop(&mut self) {
        if self.active {
            if let Ok(mut guard) = table()
                && let Some(entry) = guard.as_mut().and_then(|table| {
                    table
                        .entries
                        .iter_mut()
                        .flatten()
                        .find(|entry| entry.key == self.key)
                })
            {
                entry.state.release_preparation(self.ordinal);
            }
            changed();
        }
    }
}
pub(super) fn snapshot_binding(
    binding: &str,
    kind: HdfsAcquisitionKind,
) -> Result<HdfsKdcBudgetSnapshot> {
    let key = BindingKey::new(binding)?;
    let mut guard = table()?;
    let entry = guard
        .as_mut()
        .and_then(|table| {
            table
                .entries
                .iter_mut()
                .flatten()
                .find(|entry| entry.key == key)
        })
        .ok_or(HdfsAccessFailure::Authority)?;
    Ok(entry.state.query(kind, Instant::now()))
}
pub(super) fn reserve_preparation(
    binding: &str,
    kind: HdfsAcquisitionKind,
    deadline: Instant,
) -> Result<HdfsAcquisitionAdmission> {
    let key = BindingKey::new(binding)?;
    let mut guard = table()?;
    let entry = guard
        .as_mut()
        .and_then(|table| {
            table
                .entries
                .iter_mut()
                .flatten()
                .find(|entry| entry.key == key)
        })
        .ok_or(HdfsAccessFailure::Authority)?;
    let ordinal = entry
        .state
        .reserve_preparation(kind, Instant::now(), deadline)?;
    Ok(HdfsAcquisitionAdmission {
        key,
        ordinal,
        kind,
        active: true,
    })
}
impl ConnectionAuthority {
    pub(crate) fn reserve_hdfs_acquisition(
        &self,
        id: &str,
        revision: &str,
        kind: HdfsAcquisitionKind,
        deadline: Instant,
    ) -> Result<HdfsAcquisitionAdmission> {
        let key = current(self, id, revision)?;
        // Initialize/refresh under registry authority before private hold admission.
        self.hdfs_kdc_budget(id, revision, kind)?;
        reserve_preparation(
            std::str::from_utf8(&key.bytes[..key.length])
                .map_err(|_| HdfsAccessFailure::Authority)?,
            kind,
            deadline,
        )
    }
}

// No crate-wide debit API: HD-5 schedules from hdfs_kdc_budget snapshots. Only
// this private module and its hdfs_access parent can admit/record real work.
#[must_use = "record the bounded outcome; a dropped acquisition debit is never refunded"]
pub(super) struct HdfsKdcDebit<'a> {
    key: BindingKey,
    ordinal: u64,
    kind: HdfsAcquisitionKind,
    finished: bool,
    dispatch: &'a DispatchState,
}
impl HdfsKdcDebit<'_> {
    /// Native-only outcome, never a credential cache or renderer authority.
    pub(super) fn record(mut self, class: Option<HdfsFailureClass>) -> Result<()> {
        let mut guard = table()?;
        if let Some(entry) = guard.as_mut().and_then(|table| {
            table
                .entries
                .iter_mut()
                .flatten()
                .find(|entry| entry.key == self.key)
        }) {
            entry.state.settle(
                self.ordinal,
                self.kind,
                class,
                Instant::now(),
                self.dispatch.uncertain(),
            );
        }
        self.finished = true;
        drop(guard);
        changed();
        Ok(())
    }
}
impl Drop for HdfsKdcDebit<'_> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        if let Ok(mut guard) = table()
            && let Some(entry) = guard.as_mut().and_then(|table| {
                table
                    .entries
                    .iter_mut()
                    .flatten()
                    .find(|entry| entry.key == self.key)
            })
        {
            entry
                .state
                .finish_flight(self.ordinal, self.dispatch.uncertain());
        }
        changed();
    }
}
pub(super) fn debit<'a>(
    binding: &str,
    kind: HdfsAcquisitionKind,
    deadline: Instant,
    dispatch: &'a DispatchState,
    admission: &mut HdfsAcquisitionAdmission,
) -> Result<HdfsKdcDebit<'a>> {
    let key = BindingKey::new(binding)?;
    let mut guard = table()?;
    let state = guard
        .as_mut()
        .and_then(|table| {
            table
                .entries
                .iter_mut()
                .flatten()
                .find(|entry| entry.key == key)
        })
        .ok_or(HdfsAccessFailure::Authority)?;
    if admission.key != key || admission.kind != kind || !admission.active {
        return Err(HdfsAccessFailure::Authority);
    }
    if !state
        .state
        .preparing
        .iter()
        .flatten()
        .any(|hold| hold.ordinal == admission.ordinal && Instant::now() < hold.deadline)
    {
        return Err(HdfsAccessFailure::Deadline);
    }
    let ordinal =
        state
            .state
            .debit_owned(kind, Instant::now(), deadline, Some(admission.ordinal))?;
    admission.active = false;
    // A hold-to-flight conversion frees a preparation slot even while the KDC
    // exchange remains in flight. Publish that change after releasing the table
    // lock; settlement is not the first opportunity for a waiter to proceed.
    drop(guard);
    changed();
    Ok(HdfsKdcDebit {
        key,
        ordinal,
        kind,
        finished: false,
        dispatch,
    })
}

#[cfg(test)]
mod tests;
