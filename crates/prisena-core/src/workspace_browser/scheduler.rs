//! Process-shared budgets only. No clients, grants, paths or network pooling.
use std::sync::{Arc, Mutex};

use super::contract::*;
use super::policy::{Policy, after, limited, next_id};
use super::wire::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Account {
    pub owner: NativeOwner,
    pub root: BrowserRootId,
    pub pass: Option<PassId>,
    pub connection: String,
    pub endpoint: String,
    pub binding: String,
    /// A LocalVolume Root: no Binding. Every remote Driver (S3, HDFS, SFTP,
    /// FTPS) reports a BindingRevision in its SourceTraits, so the raised
    /// background rates (WP-P) apply to Local accounts only.
    pub local: bool,
}

impl Account {
    pub fn observation(directory: &DirectoryBinding, binding: Option<&BindingRevision>) -> Self {
        Self::new(directory, binding, None)
    }
    pub fn directory(
        directory: &DirectoryBinding,
        binding: Option<&BindingRevision>,
        pass: PassId,
    ) -> Self {
        Self::new(directory, binding, Some(pass))
    }
    fn new(
        directory: &DirectoryBinding,
        binding: Option<&BindingRevision>,
        pass: Option<PassId>,
    ) -> Self {
        Self {
            owner: directory.owner.clone(),
            root: directory.root.clone(),
            pass,
            connection: binding.map_or_else(|| directory.root.0.clone(), |b| b.connection.clone()),
            endpoint: binding.map_or_else(|| directory.root.0.clone(), |b| b.endpoint.clone()),
            binding: binding.map_or_else(|| directory.root.0.clone(), |b| b.binding.clone()),
            local: binding.is_none(),
        }
    }
}

pub(crate) fn add(a: LiveResources, b: LiveResources) -> LiveResources {
    LiveResources {
        bytes: a.bytes.saturating_add(b.bytes),
        file_descriptors: a.file_descriptors.saturating_add(b.file_descriptors),
        sockets: a.sockets.saturating_add(b.sockets),
        tasks: a.tasks.saturating_add(b.tasks),
        permits: a.permits.saturating_add(b.permits),
    }
}
pub(crate) fn fits(a: LiveResources, cap: LiveResources) -> bool {
    a.bytes <= cap.bytes
        && a.file_descriptors <= cap.file_descriptors
        && a.sockets <= cap.sockets
        && a.tasks <= cap.tasks
        && a.permits <= cap.permits
}
fn subtract(a: LiveResources, b: LiveResources) -> LiveResources {
    LiveResources {
        bytes: a.bytes.saturating_sub(b.bytes),
        file_descriptors: a.file_descriptors.saturating_sub(b.file_descriptors),
        sockets: a.sockets.saturating_sub(b.sockets),
        tasks: a.tasks.saturating_sub(b.tasks),
        permits: a.permits.saturating_sub(b.permits),
    }
}
fn reached(a: LiveResources, cap: LiveResources) -> bool {
    (a.bytes > 0 && a.bytes >= cap.bytes)
        || (a.file_descriptors > 0 && a.file_descriptors >= cap.file_descriptors)
        || (a.sockets > 0 && a.sockets >= cap.sockets)
        || (a.tasks > 0 && a.tasks >= cap.tasks)
        || (a.permits > 0 && a.permits >= cap.permits)
}

struct Held {
    id: u64,
    account: Account,
    resources: LiveResources,
    quarantined: bool,
    exceeded: bool,
    class: Option<BrowserInterest>,
    /// Includes owners currently inspected outside the scheduler lock.
    retirements: usize,
}

struct Retired {
    payment: Reservation,
    owner: Box<dyn RetainedOwnership>,
}

impl Drop for Retired {
    fn drop(&mut self) {
        let mut state = self
            .payment
            .0
            .scheduler
            .0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(held) = state
            .held
            .iter_mut()
            .find(|held| held.id == self.payment.0.id)
        {
            held.retirements -= 1;
        }
        // The last payment alias and the Driver owner drop after this lock.
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RetirementWait {
    Complete,
    Notification,
    Retry,
}
struct Rate {
    account: Account,
    class: BrowserInterest,
    requests: u32,
}
struct CredentialRate {
    connection: String,
    binding: String,
    count: u32,
    until: Tick,
}
struct Queued {
    id: OperationId,
    account: Account,
    resources: LiveResources,
    class: BrowserInterest,
    since: Tick,
}
struct State {
    shared_bytes: u64,
    shared_records: usize,
    #[cfg(feature = "storage-browser-measurements")]
    peak_bytes: u64,
    held: Vec<Held>,
    queue: Vec<Queued>,
    rates: Vec<Rate>,
    credentials: Vec<CredentialRate>,
    rate_end: Tick,
    retired: Vec<Retired>,
    #[cfg(test)]
    recognition_witnesses: Vec<(u64, Account)>,
    wakes: Vec<(OwnerId, std::sync::Weak<tokio::sync::Notify>)>,
}
struct Inner {
    policy: Policy,
    state: Mutex<State>,
}
#[derive(Clone)]
pub(crate) struct Scheduler(Arc<Inner>);

/// Arc aliases extend the original payment; dropping a stopped task's UI owner
/// cannot refund its resources. The last real owner releases the reservation.
#[derive(Clone)]
pub(crate) struct Reservation(Arc<Payment>);
struct Payment {
    scheduler: Scheduler,
    id: u64,
}
/// Process-owned pure metadata, with no Window/Root or access authority.
pub(crate) struct SharedMemory {
    scheduler: Scheduler,
    bytes: u64,
}
impl RetainedOwnership for SharedMemory {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.bytes,
            ..LiveResources::default()
        }
    }
}
impl Drop for SharedMemory {
    fn drop(&mut self) {
        let mut state = self
            .scheduler
            .0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        state.shared_bytes -= self.bytes;
        state.shared_records -= 1;
        let wakes = self.scheduler.queued_wakes(&mut state);
        drop(state);
        for wake in wakes {
            wake.notify_one();
        }
    }
}
impl Drop for Payment {
    fn drop(&mut self) {
        let mut state = self
            .scheduler
            .0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let window = state
            .held
            .iter()
            .find(|held| held.id == self.id)
            .map(|held| held.account.owner.window);
        state.held.retain(|held| held.id != self.id);
        let mut wakes = self.scheduler.queued_wakes(&mut state);
        // A retired owner may have no queued work or installed engine left.
        // Its final release must still wake the original Window's reaper.
        if let Some(wake) = state
            .wakes
            .iter()
            .find(|(owner, _)| Some(*owner) == window)
            .and_then(|(_, wake)| wake.upgrade())
            && !wakes.iter().any(|queued| Arc::ptr_eq(queued, &wake))
        {
            wakes.push(wake);
        }
        drop(state);
        for wake in wakes {
            wake.notify_one();
        }
    }
}
impl Reservation {
    /// Grow before constructing additional lease state. Keeping the high-water
    /// reservation also covers already-sent frames until their lease retires.
    pub fn grow_bytes(&self, bytes: u64) -> Result<(), BrowserFailure> {
        let scheduler = &self.0.scheduler;
        let mut state = scheduler.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let index = state
            .held
            .iter()
            .position(|h| h.id == self.0.id)
            .ok_or_else(|| limited(BrowserLimitReason::ResourceCapacity))?;
        if bytes <= state.held[index].resources.bytes {
            return Ok(());
        }
        let account = state.held[index].account.clone();
        let resources = LiveResources {
            bytes,
            ..state.held[index].resources
        };
        if !Scheduler::can_reserve(
            &state,
            &account,
            resources,
            false,
            scheduler.0.policy,
            Some(self.0.id),
        ) {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        state.held[index].resources = resources;
        #[cfg(feature = "storage-browser-measurements")]
        {
            state.peak_bytes = state.peak_bytes.max(
                state
                    .shared_bytes
                    .saturating_add(state.held.iter().map(|h| h.resources.bytes).sum()),
            );
        }
        Ok(())
    }
    /// A Driver exceeding its declared envelope is refused, but its real live
    /// work is still charged (and pauses the endpoint), never hidden by refusal.
    pub fn observe_live(&self, live: LiveResources) -> bool {
        let mut state = self
            .0
            .scheduler
            .0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let Some(held) = state.held.iter_mut().find(|h| h.id == self.0.id) else {
            return false;
        };
        let admitted = fits(live, held.resources);
        if !admitted {
            held.resources = LiveResources {
                bytes: held.resources.bytes.max(live.bytes),
                tasks: held.resources.tasks.max(live.tasks),
                sockets: held.resources.sockets.max(live.sockets),
                file_descriptors: held.resources.file_descriptors.max(live.file_descriptors),
                permits: held.resources.permits.max(live.permits),
            };
            held.quarantined = true;
            held.exceeded = true;
        }
        admitted
    }
    pub fn quarantine(&self) {
        let mut state = self
            .0
            .scheduler
            .0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(held) = state.held.iter_mut().find(|held| held.id == self.0.id) {
            held.quarantined = true;
        }
    }
    /// Only after actual runner exit and authority settlement: the remaining
    /// observation owns resources, not unfinished work. An envelope violation
    /// remains isolated until that payment is released.
    pub fn finish_transfer(&self) {
        let mut state = self
            .0
            .scheduler
            .0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(held) = state.held.iter_mut().find(|held| held.id == self.0.id) {
            held.quarantined = held.exceeded;
        }
        let wakes = self.0.scheduler.queued_wakes(&mut state);
        drop(state);
        for wake in wakes {
            wake.notify_one();
        }
    }
    /// S3 has actually joined and retired authority. Its idle token contains
    /// separately owned memory only; do not retain fictitious I/O permits and
    /// starve calibration when all Root slots contain forward checkpoints.
    pub fn finish_memory_transfer(&self, live: LiveResources) {
        let mut state = self
            .0
            .scheduler
            .0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(held) = state.held.iter_mut().find(|held| held.id == self.0.id)
            && !held.exceeded
            && fits(live, held.resources)
            && live.tasks == 0
            && live.sockets == 0
            && live.file_descriptors == 0
            && live.permits == 0
        {
            held.resources = live;
            held.class = None;
            held.quarantined = false;
        }
        let wakes = self.0.scheduler.queued_wakes(&mut state);
        drop(state);
        for wake in wakes {
            wake.notify_one();
        }
    }
    pub fn resources(&self) -> LiveResources {
        let state = self
            .0
            .scheduler
            .0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        state
            .held
            .iter()
            .find(|held| held.id == self.0.id)
            .map_or(LiveResources::default(), |held| held.resources)
    }
}
impl RetainedOwnership for Reservation {
    fn live_resources(&self) -> LiveResources {
        self.resources()
    }
}

impl Scheduler {
    pub fn new(policy: Policy, now: Tick) -> Self {
        Self(Arc::new(Inner {
            policy,
            state: Mutex::new(State {
                shared_bytes: 0,
                shared_records: 0,
                #[cfg(feature = "storage-browser-measurements")]
                peak_bytes: 0,
                held: Vec::new(),
                queue: Vec::new(),
                rates: Vec::new(),
                credentials: Vec::new(),
                rate_end: after(now, policy.scheduler.rate_interval),
                retired: Vec::new(),
                #[cfg(test)]
                recognition_witnesses: Vec::new(),
                wakes: Vec::new(),
            }),
        }))
    }
    pub fn retain_until_released(
        &self,
        payment: Reservation,
        owner: Box<dyn RetainedOwnership>,
        resources: ResourceSettlement,
    ) {
        let live = owner.live_resources();
        if live != LiveResources::default() {
            payment.observe_live(live);
            // Observation-owned resources retain the original payment without
            // consuming the endpoint's allowance for unfinished work.
            if resources != ResourceSettlement::TransferredToObservation {
                payment.quarantine();
            }
            let wake = {
                let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
                let window = state
                    .held
                    .iter_mut()
                    .find(|held| held.id == payment.0.id)
                    .map(|held| {
                        held.retirements += 1;
                        held.account.owner.window
                    });
                state.retired.push(Retired { payment, owner });
                state
                    .wakes
                    .iter()
                    .find(|(owner, _)| Some(*owner) == window)
                    .and_then(|(_, wake)| wake.upgrade())
            };
            if let Some(wake) = wake {
                wake.notify_one();
            }
        }
    }
    /// Closing a Window stops source work, not its original cleanup. A runner
    /// can still hand an owner to the reaper after the engine has been dropped.
    pub fn retirement_wait(&self, window: OwnerId) -> RetirementWait {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut tasks = false;
        for held in state
            .held
            .iter()
            .filter(|held| held.account.owner.window == window)
        {
            if held.retirements > 0 {
                return RetirementWait::Retry;
            }
            tasks |= held.resources.tasks > 0;
        }
        if tasks {
            RetirementWait::Notification
        } else {
            RetirementWait::Complete
        }
    }
    pub fn collect_retired(&self) {
        let retired = {
            let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::take(&mut state.retired)
        };
        let mut live = Vec::new();
        for entry in retired {
            // A Driver owner may delegate to this scheduler; inspect and drop
            // outside its mutex, including the last Reservation alias.
            if entry.owner.live_resources() != LiveResources::default() {
                live.push(entry);
            }
        }
        self.0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retired
            .extend(live);
    }
    pub fn retirement_deadline(
        &self,
        now: Tick,
        owns_window: impl Fn(OwnerId) -> bool,
    ) -> Option<Tick> {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .held
            .iter()
            .any(|held| held.retirements > 0 && owns_window(held.account.owner.window))
            .then(|| after(now, super::policy::IDLE_PUMP_INTERVAL))
    }
    /// One weak entry per currently paid native Window; dead entries are
    /// pruned on registration/release, with no source or credential state.
    pub fn register_wake(&self, window: OwnerId, wake: &Arc<tokio::sync::Notify>) {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state.wakes.retain(|(_, w)| w.strong_count() > 0);
        if let Some((_, current)) = state.wakes.iter_mut().find(|(owner, _)| *owner == window) {
            *current = Arc::downgrade(wake);
        } else {
            state.wakes.push((window, Arc::downgrade(wake)));
        }
    }
    fn queued_wakes(&self, state: &mut State) -> Vec<Arc<tokio::sync::Notify>> {
        state.wakes.retain(|(_, w)| w.strong_count() > 0);
        state
            .wakes
            .iter()
            .filter(|(window, _)| {
                state.queue.iter().any(|q| {
                    q.account.owner.window == *window
                        && !Self::paused(state, &q.account, self.0.policy)
                        && Self::can_reserve(
                            state,
                            &q.account,
                            q.resources,
                            true,
                            self.0.policy,
                            None,
                        )
                        && self.protect_fairness(state, q)
                        && self.rate_available(state, &q.account, q.class)
                })
            })
            .filter_map(|(_, wake)| wake.upgrade())
            .collect()
    }
    pub fn retired_count(&self) -> usize {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .held
            .iter()
            .filter(|held| held.quarantined)
            .map(|held| held.retirements)
            .sum()
    }
    pub fn policy(&self) -> Policy {
        self.0.policy
    }
    #[cfg(feature = "storage-browser-measurements")]
    pub fn peak_reserved_bytes(&self) -> u64 {
        self.0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .peak_bytes
    }

    pub fn usage(&self) -> LiveResources {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state.held.iter().fold(
            LiveResources {
                bytes: state.shared_bytes,
                ..LiveResources::default()
            },
            |a, h| add(a, h.resources),
        )
    }
    #[cfg(test)]
    pub fn owner_usage(&self, owner: &NativeOwner) -> LiveResources {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .held
            .iter()
            .filter(|held| held.account.owner == *owner)
            .fold(LiveResources::default(), |sum, held| {
                add(sum, held.resources)
            })
    }
    #[cfg(test)]
    pub fn class_usage(&self, account: &Account, class: BrowserInterest) -> LiveResources {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .held
            .iter()
            .filter(|held| held.account == *account && held.class == Some(class))
            .fold(LiveResources::default(), |sum, held| {
                add(sum, held.resources)
            })
    }

    #[cfg(test)]
    pub fn track_recognition_witness(&self, account: &Account, payment: &Reservation) {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let State {
            held,
            recognition_witnesses,
            ..
        } = &mut *state;
        recognition_witnesses.retain(|(id, _)| held.iter().any(|entry| entry.id == *id));
        recognition_witnesses.push((payment.0.id, account.clone()));
    }

    #[cfg(test)]
    pub fn recognition_witness_usage(&self, account: &Account) -> LiveResources {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .held
            .iter()
            .filter(|held| {
                state
                    .recognition_witnesses
                    .iter()
                    .any(|(id, owner)| *id == held.id && owner == account)
            })
            .fold(LiveResources::default(), |sum, held| {
                add(sum, held.resources)
            })
    }

    pub fn reserve_shared_memory(&self, bytes: u64) -> Result<SharedMemory, BrowserFailure> {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let total = state
            .held
            .iter()
            .fold(state.shared_bytes.saturating_add(bytes), |n, h| {
                n.saturating_add(h.resources.bytes)
            });
        if total > self.0.policy.scheduler.process.bytes
            || state.shared_records >= self.0.policy.projection.directories.count
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        state.shared_bytes = state
            .shared_bytes
            .checked_add(bytes)
            .ok_or_else(|| limited(BrowserLimitReason::Bytes))?;
        state.shared_records += 1;
        #[cfg(feature = "storage-browser-measurements")]
        {
            state.peak_bytes = state.peak_bytes.max(total);
        }
        Ok(SharedMemory {
            scheduler: self.clone(),
            bytes,
        })
    }
    pub fn quarantined(&self, account: &Account) -> bool {
        Self::paused(
            &self.0.state.lock().unwrap_or_else(|p| p.into_inner()),
            account,
            self.0.policy,
        )
    }
    fn paused(state: &State, account: &Account, policy: Policy) -> bool {
        let mut endpoint = LiveResources::default();
        let mut process = LiveResources::default();
        for h in state.held.iter().filter(|h| h.quarantined) {
            process = add(process, h.resources);
            if h.account.connection == account.connection && h.account.endpoint == account.endpoint
            {
                endpoint = add(endpoint, h.resources);
            }
        }
        reached(endpoint, policy.quarantine.per_endpoint)
            || reached(process, policy.quarantine.process)
    }
    fn can_reserve(
        state: &State,
        account: &Account,
        resources: LiveResources,
        work: bool,
        policy: Policy,
        exclude: Option<u64>,
    ) -> bool {
        if exclude.is_none()
            && state.held.len()
                >= policy
                    .projection
                    .directories
                    .count
                    .saturating_mul(policy.scheduler.process.permits as usize)
                    .saturating_add(policy.scheduler.process.tasks as usize)
        {
            return false;
        }
        let mut process = add(
            resources,
            LiveResources {
                bytes: state.shared_bytes,
                ..LiveResources::default()
            },
        );
        let mut connection = resources;
        let mut root = resources;
        let mut pass = resources;
        let mut window = resources;
        for h in &state.held {
            if exclude == Some(h.id) {
                continue;
            }
            process = add(process, h.resources);
            if h.account.connection == account.connection {
                connection = add(connection, h.resources);
            }
            if h.account.owner.window == account.owner.window {
                window = add(window, h.resources);
            }
            if h.account.owner == account.owner && h.account.root == account.root {
                root = add(root, h.resources);
            }
            if h.account.owner == account.owner
                && h.account.root == account.root
                && account.pass.is_some()
                && h.account.pass == account.pass
            {
                pass = add(pass, h.resources);
            }
        }
        let limits = policy.scheduler;
        let process_cap = if work {
            subtract(limits.process, limits.foreground_read_reserved)
        } else {
            limits.process
        };
        fits(process, process_cap)
            && fits(connection, limits.per_connection)
            && fits(root, limits.per_root)
            && (account.pass.is_none() || fits(pass, limits.per_pass))
            && fits(window, limits.per_window)
    }
    pub fn reserve(
        &self,
        account: Account,
        resources: LiveResources,
    ) -> Result<Reservation, BrowserFailure> {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        if !Self::can_reserve(&state, &account, resources, false, self.0.policy, None) {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        self.hold(&mut state, account, resources)
    }
    fn hold(
        &self,
        state: &mut State,
        account: Account,
        resources: LiveResources,
    ) -> Result<Reservation, BrowserFailure> {
        let id = next_id()?;
        state.held.push(Held {
            id,
            account,
            resources,
            quarantined: false,
            exceeded: false,
            class: None,
            retirements: 0,
        });
        #[cfg(feature = "storage-browser-measurements")]
        {
            state.peak_bytes = state.peak_bytes.max(
                state
                    .shared_bytes
                    .saturating_add(state.held.iter().map(|h| h.resources.bytes).sum()),
            );
        }
        Ok(Reservation(Arc::new(Payment {
            scheduler: self.clone(),
            id,
        })))
    }
    pub fn enqueue(
        &self,
        id: OperationId,
        account: Account,
        class: BrowserInterest,
        resources: LiveResources,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.queue.len() >= self.0.policy.scheduler.process.tasks as usize
            || state.queue.iter().any(|q| q.id == id)
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        state.queue.push(Queued {
            id,
            account,
            resources,
            class,
            since: now,
        });
        Ok(())
    }
    pub fn cancel(&self, id: OperationId) {
        self.0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .queue
            .retain(|q| q.id != id);
    }
    pub fn next(&self, now: Tick) -> Result<Option<(OperationId, Reservation)>, BrowserFailure> {
        self.next_for(now, |_| true)
    }
    /// The same shared window used by admission, without debiting it.
    pub fn rate_ready_at(&self, account: &Account, class: BrowserInterest, now: Tick) -> Tick {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        if now >= state.rate_end || self.rate_available(&state, account, class) {
            now
        } else {
            state.rate_end
        }
    }
    /// Only this core's queued operations may make its pump ready. Resource
    /// owners in another core have no per-Window notification; retry those at
    /// the idle floor, while honoring an earlier fairness/rate deadline.
    pub fn next_deadline_for(
        &self,
        now: Tick,
        eligible: impl Fn(OperationId) -> bool,
    ) -> Option<Tick> {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let p = self.0.policy;
        state
            .queue
            .iter()
            .filter(|q| eligible(q.id))
            .map(|q| {
                let rate_ready =
                    now >= state.rate_end || self.rate_available(&state, &q.account, q.class);
                if rate_ready
                    && !Self::paused(&state, &q.account, p)
                    && Self::can_reserve(&state, &q.account, q.resources, true, p, None)
                    && self.protect_fairness(&state, q)
                {
                    return now;
                }
                let mut due = after(now, super::policy::IDLE_PUMP_INTERVAL);
                if !rate_ready {
                    due = due.min(state.rate_end);
                }
                let fairness = after(q.since, self.fairness(q.class).max_wait);
                if fairness > now {
                    due = due.min(fairness);
                }
                due
            })
            .min()
    }
    pub fn next_for(
        &self,
        now: Tick,
        eligible: impl Fn(OperationId) -> bool,
    ) -> Result<Option<(OperationId, Reservation)>, BrowserFailure> {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let p = self.0.policy;
        if now >= state.rate_end {
            state.rates.clear();
            state.rate_end = after(now, p.scheduler.rate_interval);
        }
        // Starved eligible work precedes priority; age breaks ties. A rate or
        // endpoint blockage never prevents a different endpoint from running.
        let selected = state
            .queue
            .iter()
            .enumerate()
            .filter(|(_, q)| {
                eligible(q.id)
                    && !Self::paused(&state, &q.account, p)
                    && Self::can_reserve(&state, &q.account, q.resources, true, p, None)
                    && self.protect_fairness(&state, q)
                    && self.rate_available(&state, &q.account, q.class)
            })
            .min_by_key(|(_, q)| {
                let fair = self.fairness(q.class);
                (
                    now < after(q.since, fair.max_wait),
                    if now >= after(q.since, fair.max_wait) {
                        q.since
                    } else {
                        Tick(0)
                    },
                    priority(q.class),
                )
            })
            .map(|(i, _)| i);
        let Some(index) = selected else {
            return Ok(None);
        };
        let q = state.queue.remove(index);
        let permit = self.hold(&mut state, q.account, q.resources)?;
        if let Some(held) = state.held.last_mut() {
            held.class = Some(q.class);
        }
        Ok(Some((q.id, permit)))
    }
    fn protect_fairness(&self, state: &State, candidate: &Queued) -> bool {
        let classes = [
            BrowserInterest::ForegroundDirect,
            BrowserInterest::VisibleDirectory,
            BrowserInterest::ExpandedDirectory,
            BrowserInterest::BackgroundCalibration,
            BrowserInterest::BackgroundRecognition,
        ];
        let available = self
            .0
            .policy
            .scheduler
            .process
            .permits
            .saturating_sub(self.0.policy.scheduler.foreground_read_reserved.permits);
        if classes.iter().fold(0u32, |sum, class| {
            sum.saturating_add(self.fairness(*class).permits)
        }) > available
        {
            return true;
        }
        let mut reserved = 0u32;
        for class in classes {
            if class == candidate.class
                || !state.queue.iter().any(|q| {
                    q.class == class
                        && !Self::paused(state, &q.account, self.0.policy)
                        && Self::can_reserve(
                            state,
                            &q.account,
                            q.resources,
                            true,
                            self.0.policy,
                            None,
                        )
                        && self.rate_available(state, &q.account, q.class)
                })
            {
                continue;
            }
            let running = state
                .held
                .iter()
                .filter(|h| h.class == Some(class))
                .fold(0u32, |sum, h| sum.saturating_add(h.resources.permits));
            reserved =
                reserved.saturating_add(self.fairness(class).permits.saturating_sub(running));
        }
        let used = state
            .held
            .iter()
            .fold(0u32, |sum, h| sum.saturating_add(h.resources.permits));
        used.saturating_add(candidate.resources.permits)
            .saturating_add(reserved)
            <= self
                .0
                .policy
                .scheduler
                .process
                .permits
                .saturating_sub(self.0.policy.scheduler.foreground_read_reserved.permits)
    }
    fn rate_available(&self, state: &State, account: &Account, class: BrowserInterest) -> bool {
        let cap = self.requests_per_interval(account, class);
        let count = |matches: &dyn Fn(&Rate) -> bool| {
            state
                .rates
                .iter()
                .filter(|r| r.class == class && matches(r))
                .fold(0u32, |n, r| n.saturating_add(r.requests))
        };
        count(&|r| r.account.connection == account.connection) < cap
            && count(&|r| r.account.owner == account.owner && r.account.root == account.root) < cap
            && count(&|r| r.account.owner == account.owner && r.account.pass == account.pass) < cap
    }
    /// Requests per rate interval for `class` on `account`'s endpoint. The
    /// two background classes carry the Local rescan and recognition budgets
    /// (WP-P: 512 and 256 per interval, above the visible-directory rate); a
    /// remote account never gets more than the visible-directory rate from
    /// them (WP-P review F5), so the class order holds on every remote
    /// endpoint whatever class an operation lands in.
    pub fn requests_per_interval(&self, account: &Account, class: BrowserInterest) -> u32 {
        let rate = self.fairness(class).requests_per_interval;
        match class {
            BrowserInterest::BackgroundCalibration | BrowserInterest::BackgroundRecognition
                if !account.local =>
            {
                rate.min(
                    self.0
                        .policy
                        .scheduler
                        .visible_directory
                        .requests_per_interval,
                )
            }
            _ => rate,
        }
    }
    pub fn fairness(&self, class: BrowserInterest) -> FairnessReservation {
        let p = self.0.policy.scheduler;
        match class {
            BrowserInterest::ForegroundDirect => p.foreground_direct,
            BrowserInterest::VisibleDirectory => p.visible_directory,
            BrowserInterest::ExpandedDirectory => p.expanded_directory,
            BrowserInterest::BackgroundCalibration => p.background_calibration,
            BrowserInterest::BackgroundRecognition => p.background_recognition,
        }
    }
    /// Called for actual physical attempts, including retries and authentication.
    pub fn admit_rate(
        &self,
        account: &Account,
        class: BrowserInterest,
        authentication: bool,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        self.admit_rate_with_credential_cap(
            account,
            class,
            authentication,
            now,
            self.0.policy.scheduler.credential_acquisitions_per_binding,
        )
    }
    /// SFTP launch (WP10b; D8 value adopted 2026-10-31, revisable by measurement): one finite
    /// operation is one SSH login, which the Driver's Authenticate dispatch
    /// debits against the Binding's shared budget; the local vault read at
    /// launch is not a second login. A non-gesture launch leaves
    /// `policy::sftp::FOREGROUND_LOGIN_RESERVE` logins of the current
    /// interval for explicit work. Only the request rate is debited here.
    pub fn admit_sftp_operation(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        self.admit_fresh_connection_operation(
            account,
            class,
            now,
            super::policy::sftp::FOREGROUND_LOGIN_RESERVE,
        )
    }
    /// The SFTP login itself, at the Driver's Authenticate dispatch: it
    /// debits the Binding's shared budget, and a non-gesture class may not
    /// take the `FOREGROUND_LOGIN_RESERVE` logins of the current interval
    /// (WP10b review). The launch-time check above cannot hold this alone:
    /// two background operations admitted in one pump would both pass it.
    pub fn admit_sftp_login(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        self.admit_fresh_connection_attempt(
            account,
            class,
            now,
            super::policy::sftp::FOREGROUND_LOGIN_RESERVE,
        )
    }
    /// FTPS launch (WP11b; D8 value adopted 2026-10-31, revisable by measurement), the SFTP rule
    /// applied to FTPS: one finite operation is one control connection, TLS
    /// handshake and sign-in, debited as one connection attempt at the
    /// Driver's Authenticate dispatch. A non-gesture launch leaves
    /// `policy::ftps::FOREGROUND_ATTEMPT_RESERVE` attempts of the current
    /// interval for explicit work. Only the request rate is debited here.
    pub fn admit_ftps_operation(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        self.admit_fresh_connection_operation(
            account,
            class,
            now,
            super::policy::ftps::FOREGROUND_ATTEMPT_RESERVE,
        )
    }
    /// The FTPS connection attempt itself, at the Driver's Authenticate
    /// dispatch (before DNS, TCP and TLS): it debits the Binding's shared
    /// budget, and a non-gesture class may not take the reserved attempts.
    pub fn admit_ftps_attempt(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        self.admit_fresh_connection_attempt(
            account,
            class,
            now,
            super::policy::ftps::FOREGROUND_ATTEMPT_RESERVE,
        )
    }
    /// Whether the Binding has used every connection attempt of its current
    /// interval (read only). The FTPS Mounted Root Check uses it to word a
    /// `Requests` refusal as the attempt budget rather than the request rate.
    pub fn fresh_connection_attempts_exhausted(&self, account: &Account, now: Tick) -> bool {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .credentials
            .iter()
            .find(|r| {
                r.connection == account.connection && r.binding == account.binding && now < r.until
            })
            .is_some_and(|r| r.count >= self.0.policy.scheduler.credential_acquisitions_per_binding)
    }
    /// The launch check shared by sources whose every finite operation
    /// connects and signs in again (SFTP, FTPS): the Binding's attempts used
    /// in the current interval plus the background `reserve` must stay below
    /// the per-Binding budget. Only the request rate is debited.
    fn admit_fresh_connection_operation(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
        background_reserve: u32,
    ) -> Result<(), BrowserFailure> {
        let reserve = if class == BrowserInterest::ForegroundDirect {
            0
        } else {
            background_reserve
        };
        let used = {
            let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
            state
                .credentials
                .iter()
                .find(|r| {
                    r.connection == account.connection
                        && r.binding == account.binding
                        && now < r.until
                })
                .map_or(0, |r| r.count)
        };
        if used.saturating_add(reserve)
            >= self.0.policy.scheduler.credential_acquisitions_per_binding
        {
            return Err(limited(BrowserLimitReason::Requests));
        }
        self.admit_rate(account, class, false, now)
    }
    /// The attempt debit shared by SFTP and FTPS, enforcing the background
    /// reserve where the attempt is actually counted.
    fn admit_fresh_connection_attempt(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
        background_reserve: u32,
    ) -> Result<(), BrowserFailure> {
        let cap = self.0.policy.scheduler.credential_acquisitions_per_binding;
        self.admit_rate_with_credential_cap(
            account,
            class,
            true,
            now,
            if class == BrowserInterest::ForegroundDirect {
                cap
            } else {
                cap.saturating_sub(background_reserve)
            },
        )
    }
    pub fn admit_s3_acquisition(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        let cap = self.0.policy.scheduler.credential_acquisitions_per_binding;
        self.admit_rate_with_credential_cap(
            account,
            class,
            true,
            now,
            if class == BrowserInterest::ForegroundDirect {
                cap
            } else {
                cap.saturating_sub(1)
            },
        )
    }

    /// HD-6: the Host owns HDFS acquisition debit, while the Browser keeps its
    /// ordinary request-rate/fairness accounting. A snapshot is never a grant.
    pub(crate) fn admit_hdfs_operation(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
        snapshot: crate::connection_registry::hdfs_access::HdfsKdcBudgetSnapshot,
    ) -> Result<(), BrowserFailure> {
        super::driver::hdfs::runtime::budget_preflight(snapshot)?;
        self.admit_rate(account, class, false, now)
    }
    pub fn s3_acquisition_ready(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
    ) -> bool {
        self.s3_acquisition_deadline(account, class, now)
            .is_some_and(|due| due <= now)
    }
    pub fn s3_acquisition_deadline(
        &self,
        account: &Account,
        class: BrowserInterest,
        now: Tick,
    ) -> Option<Tick> {
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let cap = self
            .0
            .policy
            .scheduler
            .credential_acquisitions_per_binding
            .saturating_sub(u32::from(class != BrowserInterest::ForegroundDirect));
        if cap == 0 {
            return None;
        }
        if Self::paused(&state, account, self.0.policy) {
            return None;
        }
        let credential = state.credentials.iter().find(|r| {
            r.connection == account.connection && r.binding == account.binding && now < r.until
        });
        let mut due = credential
            .filter(|r| r.count >= cap)
            .map_or(now, |r| r.until);
        if now < state.rate_end && !self.rate_available(&state, account, class) {
            due = due.max(state.rate_end);
        }
        Some(due)
    }
    /// Only the original interval can receive a refund. A late preparation
    /// failure must not subtract credit from a later minute/rate interval.
    pub fn refund_s3_acquisition(
        &self,
        account: &Account,
        class: BrowserInterest,
        admitted_at: Tick,
    ) {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        let millis = u64::try_from(self.0.policy.scheduler.credential_interval.as_millis())
            .unwrap_or(u64::MAX);
        if let Some(record) = state
            .credentials
            .iter_mut()
            .find(|r| r.connection == account.connection && r.binding == account.binding)
            && admitted_at < record.until
            && admitted_at.0 >= record.until.0.saturating_sub(millis)
        {
            record.count = record.count.saturating_sub(1);
        }
        if admitted_at < state.rate_end
            && admitted_at.0
                >= state.rate_end.0.saturating_sub(
                    u64::try_from(self.0.policy.scheduler.rate_interval.as_millis())
                        .unwrap_or(u64::MAX),
                )
            && let Some(rate) = state
                .rates
                .iter_mut()
                .find(|r| r.account == *account && r.class == class)
        {
            rate.requests = rate.requests.saturating_sub(1);
        }
    }
    fn admit_rate_with_credential_cap(
        &self,
        account: &Account,
        class: BrowserInterest,
        authentication: bool,
        now: Tick,
        credential_cap: u32,
    ) -> Result<(), BrowserFailure> {
        let mut state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        if now >= state.rate_end {
            state.rates.clear();
            state.rate_end = after(now, self.0.policy.scheduler.rate_interval);
        }
        if Self::paused(&state, account, self.0.policy) {
            return Err(limited(BrowserLimitReason::QuarantineCapacity));
        }
        let cap = self.requests_per_interval(account, class);
        let mut connection = 0u32;
        let mut root = 0u32;
        let mut pass = 0u32;
        state.credentials.retain(|r| now < r.until);
        let credential = state
            .credentials
            .iter()
            .position(|r| r.binding == account.binding && r.connection == account.connection);
        let acquisitions = credential.map_or(0, |i| state.credentials[i].count);
        let record_limit = self
            .0
            .policy
            .projection
            .directories
            .count
            .saturating_mul(self.0.policy.scheduler.process.permits as usize)
            .saturating_add(self.0.policy.scheduler.process.tasks as usize);
        if authentication && credential.is_none() && state.credentials.len() >= record_limit {
            return Err(limited(BrowserLimitReason::Requests));
        }
        for r in &state.rates {
            if r.class == class {
                if r.account.connection == account.connection {
                    connection = connection.saturating_add(r.requests);
                }
                if r.account.owner == account.owner && r.account.root == account.root {
                    root = root.saturating_add(r.requests);
                }
                if r.account.pass == account.pass && r.account.owner == account.owner {
                    pass = pass.saturating_add(r.requests);
                }
            }
        }
        if connection >= cap
            || root >= cap
            || pass >= cap
            || (authentication && acquisitions >= credential_cap)
        {
            return Err(limited(BrowserLimitReason::Requests));
        }
        let index = if let Some(index) = state
            .rates
            .iter()
            .position(|r| r.account == *account && r.class == class)
        {
            index
        } else {
            if state.rates.len() >= record_limit {
                return Err(limited(BrowserLimitReason::Requests));
            }
            state.rates.push(Rate {
                account: account.clone(),
                class,
                requests: 0,
            });
            state.rates.len() - 1
        };
        state.rates[index].requests += 1;
        if authentication {
            if let Some(i) = credential {
                state.credentials[i].count += 1;
            } else {
                state.credentials.push(CredentialRate {
                    connection: account.connection.clone(),
                    binding: account.binding.clone(),
                    count: 1,
                    until: after(now, self.0.policy.scheduler.credential_interval),
                });
            }
        }
        Ok(())
    }
}
fn priority(class: BrowserInterest) -> u8 {
    match class {
        BrowserInterest::ForegroundDirect => 0,
        BrowserInterest::VisibleDirectory => 1,
        BrowserInterest::ExpandedDirectory => 2,
        BrowserInterest::BackgroundCalibration => 3,
        BrowserInterest::BackgroundRecognition => 4,
    }
}
