//! Unwired native coordinator. All directory commits and commands require
//! `&mut StorageBrowser`; asynchronous Drivers only send owned messages.
mod deadlines;
pub(crate) mod layout;
mod recognition;
#[cfg(test)]
mod retry_contract_tests;
mod s3_refresh;
pub(crate) use recognition::{EntryWitness, RecognitionWork};
use s3_refresh::S3Refresh;

use super::authority::{Authority, RequestLimit, add_cost};
use super::contract::*;
use super::delivery::{Delivery, Receipts};
use super::evidence::scope_contains;
use super::navigation::NavigationTargets;
use super::policy::{
    Policy, after, directory_epoch, encoded_size, failure, issue, limited, next_id, refusal,
};
use super::projection::{Applied, Projection, native_bytes};
use super::reconcile::{Reconcile, RestartAccounting};
use super::scheduler::{Account, Reservation, Scheduler};
use super::settle::{Launch, Message, Reaper, Running};
use super::wire::*;
use serde::Serialize;
use std::sync::Arc;

/// Native routing input, never a WebView DTO or a source-read grant.
pub(crate) struct RootRegistration {
    pub window: OwnerId,
    pub root: BrowserRootId,
    pub mount_epoch: MountAuthorityEpoch,
    pub locator: Vec<u8>,
    pub binding: Option<BindingRevision>,
    pub acquisition: BrowserLeaseAcquisition,
    pub calibration: BrowserCalibrationMode,
    pub activated: bool,
}
struct Root {
    registration: RootRegistration,
    state: BrowserRootState,
    _payment: Reservation,
    local_polling_reason: Option<BrowserQualificationReason>,
    /// The installed Local watch has not yet handed this core its post-start
    /// re-baseline, so an ordinary Local view must not claim it is tracked.
    local_baseline_pending: bool,
    local_watch_tracking: bool,
}
struct Owner {
    native: NativeOwner,
    live: bool,
    receipts: Receipts,
    _payment: Reservation,
}
struct Pending<C> {
    queued_at: Tick,
    request: PreparationRequest,
    work: NamespaceWork<C>,
    previous_payment: Option<Reservation>,
    foreground: bool,
    requalify: bool,
}
struct Continuation<C> {
    value: C,
    _payment: Option<Reservation>,
}
struct DeferredWork {
    purpose: OperationPurpose,
    requalify: bool,
    /// Captured from the native gesture, independent of later cached Observe
    /// interests. Restored/automatic work must retain its recovery fence.
    foreground: bool,
}
impl DeferredWork {
    fn automatic(purpose: OperationPurpose) -> Self {
        Self {
            purpose,
            requalify: false,
            foreground: false,
        }
    }
}
struct Lease<D: NamespaceDriver> {
    owner: NativeOwner,
    root: BrowserRootId,
    traits: SourceTraits,
    query: BrowserQuery,
    interest: BrowserInterest,
    acquisition: BrowserLeaseAcquisition,
    last_acquisition: BrowserLeaseAcquisition,
    calibration: BrowserCalibrationMode,
    rows: usize,
    projection: Projection,
    local_directory: Option<prisena_format_plugin_host::root_handle::DirectoryWitness>,
    // Publication keeps only the ordinary bounded window IDs. Heavy slot/pin
    // preparation is lazy and belongs to actual recognition, never the pump.
    recognition_window: Vec<BrowserDisplayId>,
    recognition_slots: Vec<(BrowserDisplayId, usize)>,
    recognition_slots_valid: bool,
    /// Publication summarizes the window and pins without building slots.
    /// False also fences recognition after publication funding fails.
    recognition_pending: bool,
    #[cfg(test)]
    recognition_fallback_scans: std::cell::Cell<usize>,
    reconcile: Reconcile,
    delivery: Delivery,
    pending: Option<Pending<D::Continuation>>,
    deferred: Option<DeferredWork>,
    running: Option<Running<D>>,
    continuation: Option<Continuation<D::Continuation>>,
    s3_refresh: Option<S3Refresh<D::Continuation>>,
    last_calibration: Option<BrowserCalibration>,
    window_anchor: Option<BrowserDisplayId>,
    window_after: Option<BrowserDisplayId>,
    parent: Option<(BrowserLeaseId, BrowserDisplayId)>,
    released: bool,
    receipt_delivered: bool,
    confirmation_deadline: Option<Tick>,
    rebound: bool,
    next_due: Tick,
    recovery_not_before: Tick,
    recovery_failures: u32,
    acquisition_wait: Option<(Account, BrowserInterest)>,
    queue_age: Option<Tick>,
    pause: Option<BrowserFailure>,
    _payment: Reservation,
}

/// Canonical native wrapper around frozen command roots; not exported as wire.
#[derive(Serialize)]
pub(crate) enum Command {
    Observe(Box<BrowserObserveRequest>),
    Advance(BrowserAdvanceRequest),
    Release(BrowserReleaseRequest),
    Ack(BrowserAckRequest),
    Reset(BrowserResetRequest),
}
impl Command {
    fn sequence(&self) -> u64 {
        match self {
            Self::Observe(r) => r.request_sequence,
            Self::Advance(r) => r.request_sequence,
            Self::Release(r) => r.request_sequence,
            Self::Ack(r) => r.request_sequence,
            Self::Reset(r) => r.request_sequence,
        }
    }
    fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        match self {
            Self::Observe(r) => r.validate(),
            Self::Advance(r) => r.validate(),
            Self::Release(r) => r.validate(),
            Self::Ack(r) => r.validate(),
            Self::Reset(r) => r.validate(),
        }
    }
}

pub(crate) struct StorageBrowser<D: NamespaceDriver> {
    driver: Arc<D>,
    clock: Arc<dyn BrowserClock>,
    policy: Policy,
    pub authority: Arc<Authority>,
    pub scheduler: Scheduler,
    reaper: Reaper,
    owners: Vec<Owner>,
    roots: Vec<Root>,
    leases: Vec<Lease<D>>,
    retired: Vec<Running<D>>,
    pub total_cost: WorkCost,
    recognition_rules: [u8; 32],
    layout_version: Option<[u8; 32]>,
    layout_dirty: bool,
    recognition_marker_fds: u32,
    /// Native HD-6 only. Synthetic HDFS Drivers keep their existing test budget.
    /// This read-only view cannot acquire credentials or construct a Generation.
    hdfs_budget: Option<
        crate::connection_registry::hdfs_access::ControlArc<
            crate::connection_registry::hdfs_access::HdfsDiscoveryBudget,
        >,
    >,
    #[cfg(test)]
    test_bad_locator: Option<BrowserDisplayId>,
    #[cfg(test)]
    test_recognition_cache_rows: usize,
    #[cfg(test)]
    test_fail_lease_funding: std::cell::Cell<bool>,
    hint_flush_pending: bool,
    /// The installed pump's wake, notified by each runner after enqueueing.
    wake: Option<Arc<tokio::sync::Notify>>,
}
impl<D: NamespaceDriver + 'static> StorageBrowser<D> {
    pub fn new(
        driver: Arc<D>,
        clock: Arc<dyn BrowserClock>,
        policy: BrowserPolicy,
    ) -> Result<Self, BrowserFailure> {
        let policy = Policy::resolve(&policy)?;
        let scheduler = Scheduler::new(policy, clock.now());
        Self::with_scheduler(driver, clock, scheduler)
    }
    pub fn with_scheduler(
        driver: Arc<D>,
        clock: Arc<dyn BrowserClock>,
        scheduler: Scheduler,
    ) -> Result<Self, BrowserFailure> {
        let policy = scheduler.policy();
        let authority = Arc::new(Authority::new(scheduler.clone(), clock.clone())?);
        Ok(Self {
            driver,
            clock,
            policy,
            authority,
            reaper: Reaper::new(scheduler.clone()),
            scheduler,
            owners: Vec::new(),
            roots: Vec::new(),
            leases: Vec::new(),
            retired: Vec::new(),
            total_cost: WorkCost::default(),
            recognition_rules: [0; 32],
            layout_version: None,
            layout_dirty: false,
            recognition_marker_fds: (prisena_format_plugin_contract::MAX_RECOGNITION_MARKERS
                * prisena_format_plugin_contract::MAX_RECOGNITION_MARKER_DEPTH)
                as u32,
            hdfs_budget: None,
            #[cfg(test)]
            test_bad_locator: None,
            #[cfg(test)]
            test_recognition_cache_rows: 0,
            #[cfg(test)]
            test_fail_lease_funding: std::cell::Cell::new(false),
            hint_flush_pending: false,
            wake: None,
        })
    }
    /// A pump that polls on notification: runners notify it only after their
    /// message is in the channel, so no handoff waits for a fallback timer.
    pub fn set_wake(&mut self, wake: Arc<tokio::sync::Notify>) {
        for owner in &self.owners {
            self.scheduler.register_wake(owner.native.window, &wake);
        }
        self.wake = Some(wake);
    }
    pub fn driver(&self) -> &D {
        &self.driver
    }
    pub(crate) fn set_hdfs_budget(
        &mut self,
        budget: crate::connection_registry::hdfs_access::ControlArc<
            crate::connection_registry::hdfs_access::HdfsDiscoveryBudget,
        >,
    ) {
        self.hdfs_budget = Some(budget);
    }
    pub fn take_hint_flush(&mut self) -> bool {
        std::mem::take(&mut self.hint_flush_pending)
    }
    /// CR-3's current Local tracking mode is control state, not row evidence.
    /// The installed Local adapter supplies it before each bounded pump turn,
    /// after handing over any Root invalidation from that watch.
    pub fn set_local_tracking(
        &mut self,
        reason: Option<BrowserQualificationReason>,
        baseline_pending: bool,
        watch_tracking: bool,
    ) {
        let changed = self
            .roots
            .iter()
            .any(|r| r.local_watch_tracking != watch_tracking);
        for root in &mut self.roots {
            root.local_polling_reason = reason;
            root.local_baseline_pending = baseline_pending;
            root.local_watch_tracking = watch_tracking;
        }
        if changed {
            for i in 0..self.leases.len() {
                if self.leases[i].traits.endpoint == EndpointKind::LocalVolume
                    && self.leases[i].pause.is_none()
                    && self.leases[i].reconcile.dirty_count() == 0
                {
                    self.leases[i].next_due = after(self.clock.now(), self.calibration_interval(i));
                }
            }
        }
    }

    /// Application-local feed routing over current interests only. The caller
    /// retains the installed watch's paid map envelope; retired adapters cannot
    /// inject into a different native owner/mount. No source enumeration here.
    pub fn local_hint(
        &mut self,
        hint: &SubtreeHint,
        bounds: SubtreeHintBounds,
    ) -> Result<(), BrowserFailure> {
        if !self
            .owners
            .iter()
            .any(|o| o.live && o.native == hint.root.owner)
            || !self.roots.iter().any(|r| {
                r.registration.window == hint.root.owner.window
                    && r.registration.root == hint.root.root
                    && r.registration.mount_epoch == hint.root.mount_epoch
            })
        {
            return Err(failure(BrowserErrorCode::ContinuationInvalid));
        }
        let root_invalidation = |reason| RoutedHint {
            target: SourceInvalidation {
                directory: hint.root.clone(),
                scope: NativeScope::Directory,
                extent: HintInvalidationExtent::ObservedSubtree,
                reason,
                checkpoint: hint.checkpoint.clone(),
            },
            containing: None,
        };
        let routed = if hint.reason != InvalidationReason::Changed {
            root_invalidation(hint.reason)
        } else {
            (|| {
                let mut observed = Vec::new();
                for lease in &self.leases {
                    let directory = &lease.projection.directory;
                    if lease.released
                        || lease.rebound
                        || directory.owner != hint.root.owner
                        || directory.root != hint.root.root
                        || directory.mount_epoch != hint.root.mount_epoch
                        || lease.traits.endpoint != EndpointKind::LocalVolume
                    {
                        continue;
                    }
                    if observed.len() >= bounds.max_observed_directories {
                        return Err(limited(BrowserLimitReason::DirectoryCapacity));
                    }
                    let components = directory
                        .locator
                        .split(|b| *b == b'/')
                        .filter(|n| !n.is_empty())
                        .map(|n| {
                            RawName::new(n.to_vec(), self.policy.locators.raw_name_bytes)
                                .map_err(failure)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    observed.push(ObservedHintDirectory {
                        watched_root_epoch: hint.root.directory_epoch,
                        directory: directory.clone(),
                        relative_path: HintPath::new(components, bounds)?,
                    });
                }
                route_subtree_hint(hint, &observed, bounds)
            })()
            .unwrap_or_else(|_| root_invalidation(InvalidationReason::Overflow))
        };
        for i in 0..self.leases.len() {
            let directory = &self.leases[i].projection.directory;
            if self.leases[i].released
                || directory.owner != hint.root.owner
                || directory.root != hint.root.root
                || directory.mount_epoch != hint.root.mount_epoch
            {
                continue;
            }
            let matches = |invalidation: &SourceInvalidation| {
                directory.locator == invalidation.directory.locator
                    || (invalidation.extent == HintInvalidationExtent::ObservedSubtree
                        && (invalidation.directory.locator.is_empty()
                            || directory
                                .locator
                                .strip_prefix(invalidation.directory.locator.as_slice())
                                .is_some_and(|tail| tail.starts_with(b"/"))))
            };
            if !matches(&routed.target) && !routed.containing.as_ref().is_some_and(matches) {
                continue;
            }
            if routed.target.reason == InvalidationReason::RootChanged {
                // Conservative B03 refusal. A fresh selection must validate the
                // original RootHandle; an old display path grants no rebinding.
                self.stop_work(i, StopReason::Rebinding);
                self.leases[i].rebound = true;
                self.leases[i].pause = Some(failure(BrowserErrorCode::ContinuationInvalid));
            } else {
                let invalidation = SourceInvalidation {
                    directory: self.leases[i].projection.directory.clone(),
                    scope: NativeScope::Directory,
                    extent: routed.target.extent,
                    reason: routed.target.reason,
                    checkpoint: hint.checkpoint.clone(),
                };
                self.invalidate(invalidation);
            }
        }
        Ok(())
    }
    pub fn register_owner(&mut self, owner: NativeOwner) -> Result<(), BrowserFailure> {
        if let Some(index) = self
            .owners
            .iter()
            .position(|o| o.native.window == owner.window)
        {
            if self.owners[index].native == owner {
                return if self.owners[index].live {
                    Ok(())
                } else {
                    Err(failure(BrowserErrorCode::Cancelled))
                };
            }
            if owner.document.0 <= self.owners[index].native.document.0 {
                return Err(failure(BrowserErrorCode::Cancelled));
            }
            let previous = self.owners[index].native.clone();
            self.retire_document(&previous);
            self.owners[index].native = owner;
            self.owners[index].live = true;
            self.owners[index].receipts = Receipts::new(self.policy.ipc);
            return Ok(());
        }
        if self.owners.len() >= self.policy.projection.directories.count {
            return Err(limited(BrowserLimitReason::DirectoryCapacity));
        }
        let account = Account {
            owner: owner.clone(),
            root: BrowserRootId("browser-control".into()),
            pass: None,
            connection: "browser-control".into(),
            endpoint: "browser-control".into(),
            binding: "browser-control".into(),
            local: false,
        };
        let payment = self.scheduler.reserve(
            account,
            LiveResources {
                bytes: self.policy.ipc.request_receipts.bytes as u64,
                ..LiveResources::default()
            },
        )?;
        if let Some(wake) = &self.wake {
            self.scheduler.register_wake(owner.window, wake);
        }
        self.owners.push(Owner {
            native: owner,
            live: true,
            receipts: Receipts::new(self.policy.ipc),
            _payment: payment,
        });
        Ok(())
    }
    pub fn register_root(
        &mut self,
        mut registration: RootRegistration,
    ) -> Result<(), BrowserFailure> {
        registration
            .root
            .validate()
            .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?;
        if registration.locator.len() > self.policy.locators.locator_bytes
            || self.roots.len() >= self.policy.projection.directories.count
            || !self
                .owners
                .iter()
                .any(|o| o.native.window == registration.window)
            || self.roots.iter().any(|r| {
                r.registration.window == registration.window
                    && r.registration.root == registration.root
            })
        {
            return Err(limited(BrowserLimitReason::DirectoryCapacity));
        }
        if registration.binding.is_some() && self.roots.iter().any(|r| r.registration.binding == registration.binding && matches!(&r.state, BrowserRootState::Paused { issue } if issue.code == BrowserErrorCode::Revoked)) {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        let payment = self.root_payment(&registration)?;
        registration.locator = registration.locator.as_slice().to_vec();
        let state = if registration.activated {
            BrowserRootState::Active
        } else {
            BrowserRootState::NotActivated
        };
        self.roots.push(Root {
            registration,
            state,
            _payment: payment,
            local_polling_reason: None,
            local_baseline_pending: false,
            local_watch_tracking: false,
        });
        Ok(())
    }
    fn root_payment(&self, registration: &RootRegistration) -> Result<Reservation, BrowserFailure> {
        let owner = self
            .owners
            .iter()
            .find(|o| o.live && o.native.window == registration.window)
            .ok_or_else(|| failure(BrowserErrorCode::Cancelled))?;
        let binding_bytes = registration.binding.as_ref().map_or(0, |b| {
            b.connection
                .capacity()
                .saturating_add(b.revision.capacity())
                .saturating_add(b.binding.capacity())
                .saturating_add(b.endpoint.capacity())
        });
        if binding_bytes > self.policy.locators.metadata_bytes
            || registration.locator.len() > self.policy.locators.locator_bytes
        {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        let bytes = std::mem::size_of::<Root>()
            .saturating_add(registration.locator.len())
            .saturating_add(binding_bytes)
            .saturating_add(registration.root.0.capacity());
        if bytes > self.policy.projection.directories.bytes {
            return Err(limited(BrowserLimitReason::DirectoryCapacity));
        }
        let account = Account {
            owner: owner.native.clone(),
            root: registration.root.clone(),
            pass: None,
            connection: registration
                .binding
                .as_ref()
                .map_or_else(|| registration.root.0.clone(), |b| b.connection.clone()),
            endpoint: registration
                .binding
                .as_ref()
                .map_or_else(|| registration.root.0.clone(), |b| b.endpoint.clone()),
            binding: registration
                .binding
                .as_ref()
                .map_or_else(|| registration.root.0.clone(), |b| b.binding.clone()),
            local: registration.binding.is_none(),
        };
        self.scheduler.reserve(
            account,
            LiveResources {
                bytes: bytes as u64,
                ..LiveResources::default()
            },
        )
    }
    pub fn remove_root(&mut self, window: OwnerId, root: &BrowserRootId) {
        for i in 0..self.leases.len() {
            if self.leases[i].owner.window == window && self.leases[i].root == *root {
                self.release_at(i, StopReason::OwnerReleased);
            }
        }
        self.roots
            .retain(|r| r.registration.window != window || r.registration.root != *root);
        if let Some(wake) = &self.wake {
            wake.notify_one();
        }
    }
    fn owner_index(&self, owner: &NativeOwner) -> Result<usize, BrowserCommandRefusal> {
        self.owners
            .iter()
            .position(|o| o.live && o.native == *owner)
            .ok_or(BrowserCommandRefusal::OwnerEpochGone)
    }
    fn lease_index(
        &self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<usize, BrowserCommandRefusal> {
        self.owner_index(owner)?;
        let index = self
            .leases
            .iter()
            .position(|l| l.delivery.view.lease == view.lease)
            .ok_or(BrowserCommandRefusal::UnknownLease)?;
        let lease = &self.leases[index];
        if lease.owner != *owner {
            return Err(BrowserCommandRefusal::WrongOwner);
        }
        if lease.released {
            return Err(BrowserCommandRefusal::ExpiredLease);
        }
        if lease.delivery.view.epoch != view.epoch {
            return Err(BrowserCommandRefusal::StaleViewEpoch);
        }
        Ok(index)
    }
    pub fn last_recorded_request(&self, owner: &NativeOwner) -> Option<u64> {
        self.owner_index(owner)
            .ok()
            .map(|i| self.owners[i].receipts.last_recorded())
    }
    pub fn command(&mut self, owner: &NativeOwner, command: Command) -> BrowserCommandReceipt {
        let sequence = command.sequence();
        let result = self.command_inner(owner, &command);
        match result {
            Ok(receipt) => receipt,
            Err(refusal) => BrowserCommandReceipt::for_request(
                sequence,
                BrowserReceiptOutcome::Refused { refusal },
            ),
        }
    }
    fn command_inner(
        &mut self,
        owner: &NativeOwner,
        command: &Command,
    ) -> Result<BrowserCommandReceipt, BrowserCommandRefusal> {
        let owner_index = self.owner_index(owner)?;
        let sequence = command.sequence();
        if sequence > MAX_BROWSER_SEQUENCE {
            return Err(BrowserCommandRefusal::SequenceExhausted);
        }
        encoded_size(command, self.policy.ipc.request_payload_bytes).map_err(refusal)?;
        let payload =
            serde_json::to_vec(command).map_err(|_| BrowserCommandRefusal::InvalidRequest)?;
        if let Some(receipt) = self.owners[owner_index]
            .receipts
            .check(sequence, &payload)?
        {
            return Ok(receipt);
        }
        let outcome = command
            .validate()
            .and_then(|()| match command {
                Command::Observe(request) => self.observe(owner, request),
                Command::Advance(request) => self.advance(owner, request),
                Command::Release(request) => {
                    let i = self.lease_index(owner, &request.view)?;
                    self.release_at(i, StopReason::OwnerReleased);
                    Ok(BrowserReceiptOutcome::Released)
                }
                Command::Ack(request) => {
                    let i = self.lease_index(owner, &request.view)?;
                    self.leases[i]
                        .delivery
                        .ack(request.view.epoch, request.sequence)?;
                    Ok(BrowserReceiptOutcome::Acknowledged {
                        view: request.view.clone(),
                        sequence: request.sequence,
                    })
                }
                Command::Reset(request) => {
                    let i = self.lease_index(owner, &request.view)?;
                    let view = self.leases[i].delivery.reset(request)?;
                    Ok(BrowserReceiptOutcome::ResetAccepted { view })
                }
            })
            .unwrap_or_else(|refusal| BrowserReceiptOutcome::Refused { refusal });
        let receipt = BrowserCommandReceipt::for_request(sequence, outcome);
        self.owners[owner_index]
            .receipts
            .record(sequence, payload, receipt.clone());
        Ok(receipt)
    }
    fn observe(
        &mut self,
        owner: &NativeOwner,
        request: &BrowserObserveRequest,
    ) -> Result<BrowserReceiptOutcome, BrowserCommandRefusal> {
        if request.query.sort == BrowserSort::NameWithinQualifiedIndex
            || request.window_rows as usize > self.policy.projection.ui_window.count
        {
            return Err(BrowserCommandRefusal::UnsupportedProjection);
        }
        let root_index = self
            .roots
            .iter()
            .position(|r| {
                r.registration.window == owner.window && r.registration.root == request.root
            })
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        if matches!(&self.roots[root_index].state, BrowserRootState::Paused { issue } if issue.code == BrowserErrorCode::Revoked)
        {
            return Err(refusal(failure(BrowserErrorCode::Revoked)));
        }
        let explicit = request.interest == BrowserInterest::ForegroundDirect;
        let requalify = explicit && request.freshness == BrowserFreshnessDemand::ExplicitRetry;
        let discover = explicit
            || self.roots[root_index].registration.calibration
                == BrowserCalibrationMode::BudgetedWhileActivated;
        let mut query_changed = false;
        let i = if let Some(view) = &request.existing {
            let i = self.lease_index(owner, view)?;
            if self.leases[i].root != request.root || self.leases[i].rebound {
                return Err(BrowserCommandRefusal::StaleDirectoryBinding);
            }
            self.leases[i].projection.pin(&request.pins)?;
            if self.leases[i].query != request.query {
                query_changed = true;
                let narrowed = match (
                    &self.leases[i].query.name_filter,
                    &request.query.name_filter,
                ) {
                    (None, Some(_)) => true,
                    (Some(old), Some(new)) => new != old && new.contains(old),
                    _ => false,
                };
                self.stop_work(i, StopReason::Cancelled);
                self.leases[i].reconcile.forget_completed_scope();
                if narrowed {
                    self.leases[i].reconcile.verified_scope_change();
                }
                self.leases[i].query = request.query.clone();
                self.leases[i].window_anchor = None;
                self.leases[i].window_after = None;
                self.leases[i].reconcile.pass = None;
            }
            self.leases[i].interest = request.interest;
            self.leases[i].rows = request.window_rows as usize;
            i
        } else {
            if self
                .leases
                .iter()
                .filter(|lease| {
                    !lease.released && lease.owner == *owner && lease.root == request.root
                })
                .count()
                >= self.policy.projection.directories.count
            {
                return Err(refusal(limited(BrowserLimitReason::DirectoryCapacity)));
            }
            let root = &self.roots[root_index].registration;
            let directory = match &request.directory {
                BrowserDirectoryRef::Root => DirectoryBinding {
                    expected_identity: None,
                    owner: owner.clone(),
                    root: root.root.clone(),
                    mount_epoch: root.mount_epoch,
                    directory_epoch: directory_epoch().map_err(refusal)?,
                    locator: root.locator.clone(),
                },
                BrowserDirectoryRef::Entry {
                    view,
                    display_id,
                    directory_binding_epoch,
                } => {
                    let parent = self.lease_index(owner, view)?;
                    let parent = &self.leases[parent];
                    if parent.rebound
                        || parent.root != root.root
                        || parent.projection.directory.mount_epoch != root.mount_epoch
                    {
                        return Err(BrowserCommandRefusal::StaleDirectoryBinding);
                    }
                    let row = parent
                        .projection
                        .by_id(display_id)
                        .filter(|row| row.wire.directory_binding_epoch == *directory_binding_epoch)
                        .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
                    let locator = self
                        .driver
                        .child_locator(&parent.projection.directory, &row.native)
                        .map_err(refusal)?;
                    if locator.depth() > self.policy.locators.depth {
                        return Err(refusal(limited(BrowserLimitReason::DirectoryCapacity)));
                    }
                    let locator = locator.into_bytes();
                    if locator.len() > self.policy.locators.locator_bytes {
                        return Err(refusal(limited(BrowserLimitReason::Bytes)));
                    }
                    DirectoryBinding {
                        owner: owner.clone(),
                        root: root.root.clone(),
                        mount_epoch: root.mount_epoch,
                        directory_epoch: DirectoryBindingEpoch::after(
                            directory_binding_epoch
                                .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?
                                - 1,
                        )
                        .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?,
                        locator,
                        expected_identity: match row.expected_directory_identity() {
                            Some(
                                identity @ (NativeObjectIdentity::Local { .. }
                                | NativeObjectIdentity::Hdfs { .. }),
                            ) => Some(identity),
                            _ => None,
                        },
                    }
                }
                BrowserDirectoryRef::ExistingObservation => {
                    return Err(BrowserCommandRefusal::InvalidRequest);
                }
            };
            if directory.root != root.root
                || directory.mount_epoch != root.mount_epoch
                || directory.owner != *owner
            {
                return Err(BrowserCommandRefusal::StaleDirectoryBinding);
            }
            let mut traits = self.driver.source_traits(&directory).map_err(refusal)?;
            traits.epoch = CapabilityEpoch(next_id().map_err(refusal)?);
            if traits.binding != root.binding {
                return Err(BrowserCommandRefusal::StaleDirectoryBinding);
            }
            let payment = self
                .scheduler
                .reserve(
                    Account::observation(&directory, traits.binding.as_ref()),
                    LiveResources {
                        bytes: self.policy.lease_bytes().map_err(refusal)?,
                        ..LiveResources::default()
                    },
                )
                .map_err(refusal)?;
            let view = BrowserViewRef {
                lease: BrowserLeaseId(format!("lease-{}", next_id().map_err(refusal)?)),
                epoch: 1,
            };
            if let BrowserDirectoryRef::Entry {
                view, display_id, ..
            } = &request.directory
            {
                let parent = self.lease_index(owner, view)?;
                self.leases[parent]
                    .projection
                    .retain_child(display_id)
                    .map_err(refusal)?;
            }
            self.leases.push(Lease {
                owner: owner.clone(),
                root: root.root.clone(),
                traits,
                query: request.query.clone(),
                interest: request.interest,
                acquisition: root.acquisition,
                last_acquisition: root.acquisition,
                calibration: root.calibration,
                rows: request.window_rows as usize,
                projection: Projection::new(directory, self.policy),
                local_directory: None,
                recognition_window: Vec::new(),
                recognition_slots: Vec::new(),
                recognition_slots_valid: false,
                recognition_pending: false,
                #[cfg(test)]
                recognition_fallback_scans: std::cell::Cell::new(0),
                reconcile: Reconcile::new(self.policy),
                delivery: Delivery::new(view, self.policy),
                pending: None,
                deferred: None,
                running: None,
                continuation: None,
                s3_refresh: None,
                last_calibration: None,
                window_anchor: None,
                window_after: None,
                parent: match &request.directory {
                    BrowserDirectoryRef::Entry {
                        view, display_id, ..
                    } => Some((view.lease.clone(), display_id.clone())),
                    _ => None,
                },
                released: false,
                receipt_delivered: true,
                confirmation_deadline: None,
                rebound: false,
                next_due: self.clock.now(),
                recovery_not_before: self.clock.now(),
                recovery_failures: 0,
                acquisition_wait: None,
                queue_age: None,
                pause: None,
                _payment: payment,
            });
            self.layout_dirty = true;
            self.leases.len() - 1
        };
        if explicit
            && request.activation == BrowserActivationIntent::ActivateForBrowsing
            && !matches!(self.roots[root_index].state, BrowserRootState::Active)
        {
            self.roots[root_index].state = BrowserRootState::Activating;
        }
        let active = matches!(
            self.roots[root_index].state,
            BrowserRootState::Active | BrowserRootState::Activating
        );
        let wants_work = discover
            && (query_changed
                || request.freshness != BrowserFreshnessDemand::CachedAllowed
                || self.leases[i].reconcile.applied.is_none());
        if active && wants_work && self.leases[i].running.is_some() {
            let purpose = if explicit {
                // A deferred native gesture has the same foreground purpose
                // as an idle refresh, not automatic background calibration.
                OperationPurpose::InitialEnumeration
            } else {
                OperationPurpose::Reconcile
            };
            if explicit
                || self.leases[i]
                    .deferred
                    .as_ref()
                    .is_none_or(|work| !work.foreground)
            {
                self.leases[i].deferred = Some(DeferredWork {
                    purpose,
                    requalify,
                    foreground: explicit,
                });
            }
        }
        if active
            && wants_work
            && explicit
            && self.leases[i].running.is_none()
            && let Some(pending) = self.leases[i].pending.take()
        {
            // Pending automatic work has acquired no Driver operation yet.
            // Restore its checkpoint/payment and queue the gesture's class.
            self.scheduler.cancel(pending.request.id);
            self.restore_pending(i, pending);
            self.leases[i].deferred = None;
        }
        if active
            && wants_work
            && self.leases[i].running.is_none()
            && self.leases[i].pending.is_none()
            && let Err(error) =
                self.queue_with_class(i, OperationPurpose::InitialEnumeration, requalify, explicit)
        {
            self.leases[i].pause = Some(error);
        }
        if let Err(error) = self.publish(i) {
            if request.existing.is_none() {
                self.release_at(i, StopReason::Capacity);
                self.leases.remove(i);
                return Err(refusal(error));
            }
            self.leases[i].delivery.report_capacity(error.clone());
            self.leases[i].pause = Some(error);
        } else if query_changed {
            let delivery = &mut self.leases[i].delivery;
            delivery.reset(&BrowserResetRequest {
                request_sequence: request.request_sequence,
                view: delivery.view.clone(),
                last_applied_sequence: delivery.watermark.acknowledged,
                reason: BrowserResetReason::InvalidProjection,
                reset_id: None,
            })?;
        }
        Ok(BrowserReceiptOutcome::Observed {
            view: self.leases[i].delivery.view.clone(),
        })
    }
    fn advance(
        &mut self,
        owner: &NativeOwner,
        request: &BrowserAdvanceRequest,
    ) -> Result<BrowserReceiptOutcome, BrowserCommandRefusal> {
        let i = self.lease_index(owner, &request.view)?;
        if self.leases[i].rebound {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        let navigation = match &request.intent {
            BrowserAdvanceIntent::Next { cursor } => {
                let navigation = self.leases[i].delivery.prepare_next(cursor)?;
                let boundary = navigation.target().clone();
                if !self.leases[i]
                    .projection
                    .by_id(&boundary)
                    .is_some_and(|r| r.visible)
                {
                    return Err(BrowserCommandRefusal::InvalidCursor);
                }
                if let Some(next) = self.leases[i]
                    .projection
                    .after(&boundary, &self.leases[i].query)
                {
                    self.leases[i].window_anchor = Some(next);
                    self.leases[i].window_after = None;
                } else {
                    if !self.source_available(i) {
                        return Err(BrowserCommandRefusal::InvalidCursor);
                    }
                    if self.leases[i].running.is_none() && self.leases[i].pending.is_none() {
                        self.queue(i, OperationPurpose::Advance, false)
                            .map_err(refusal)?;
                    }
                    self.leases[i].window_after = Some(boundary);
                }
                navigation
            }
            BrowserAdvanceIntent::AtAnchor { view_epoch, anchor } => {
                if *view_epoch != request.view.epoch {
                    return Err(BrowserCommandRefusal::StaleViewEpoch);
                }
                let navigation = self.leases[i].delivery.prepare_earlier(anchor)?;
                let target = navigation.target().clone();
                let earlier = self.leases[i]
                    .projection
                    .before_window(self.leases[i].window_anchor.as_ref(), &self.leases[i].query);
                if !earlier.contains(&target) {
                    return Err(BrowserCommandRefusal::AnchorEvicted {
                        relocation: navigation.relocation(),
                    });
                }
                self.leases[i].window_anchor = Some(target);
                self.leases[i].window_after = None;
                navigation
            }
        };
        if let Err(error) = self.publish(i) {
            self.leases[i].delivery.report_capacity(error.clone());
            self.leases[i].pause = Some(error);
        }
        navigation.consume()?;
        Ok(BrowserReceiptOutcome::Advanced {
            view: request.view.clone(),
        })
    }
    fn queue(
        &mut self,
        i: usize,
        purpose: OperationPurpose,
        requalify: bool,
    ) -> Result<(), BrowserFailure> {
        self.queue_with_class(i, purpose, requalify, false)
    }
    fn queue_deferred(&mut self, i: usize, work: DeferredWork) -> Result<(), BrowserFailure> {
        self.queue_with_class(i, work.purpose, work.requalify, work.foreground)
    }
    fn queue_with_class(
        &mut self,
        i: usize,
        purpose: OperationPurpose,
        requalify: bool,
        foreground: bool,
    ) -> Result<(), BrowserFailure> {
        if !self.leases[i].receipt_delivered {
            if foreground
                || self.leases[i]
                    .deferred
                    .as_ref()
                    .is_none_or(|work| !work.foreground)
            {
                self.leases[i].deferred = Some(DeferredWork {
                    purpose,
                    requalify,
                    foreground,
                });
            }
            return Ok(());
        }
        let lease = &self.leases[i];
        if lease.calibration == BrowserCalibrationMode::ExplicitAndManualOnly
            && lease.interest != BrowserInterest::ForegroundDirect
            && !foreground
        {
            return Err(failure(BrowserErrorCode::Unauthorized));
        }
        let extra = if lease.reconcile.has_probes() {
            lease.reconcile.probe_bytes().saturating_mul(3)
        } else if lease.reconcile.pass.is_none() {
            Reconcile::baseline_bytes(&lease.projection)
        } else {
            0
        };
        self.fund_lease(i, extra)?;
        let lease = &mut self.leases[i];
        // Reconsider only a genuine HDFS refresh with its original native
        // Binding budget attached. The queued operation still rereads that
        // budget before preparation: AuthPaused refuses until Check succeeds.
        let hdfs_explicit_auth_retry = lease.traits.endpoint == EndpointKind::Hdfs
            && foreground
            && requalify
            && purpose == OperationPurpose::InitialEnumeration
            && lease.traits.binding.as_ref().is_some_and(|binding| {
                self.hdfs_budget.as_ref().is_some_and(|budget| {
                    budget.matches(&binding.connection, &binding.revision, &binding.binding)
                })
            });
        if lease.released
            || lease.rebound
            || lease.running.is_some()
            || lease.pending.is_some()
            || lease.pause.as_ref().is_some_and(|e| {
                matches!(
                    e.code,
                    BrowserErrorCode::Revoked | BrowserErrorCode::TrustChanged
                ) || (e.code == BrowserErrorCode::Unauthorized && !hdfs_explicit_auth_retry)
            })
        {
            return Err(failure(BrowserErrorCode::Cancelled));
        }
        let probing = lease.reconcile.has_probes();
        let explicit_retry = requalify
            && purpose == OperationPurpose::InitialEnumeration
            && (foreground || lease.interest == BrowserInterest::ForegroundDirect);
        if !probing
            && lease.continuation.is_none()
            && !lease.reconcile.can_restart(self.clock.now(), requalify)
            && !(explicit_retry
                && matches!(
                    lease.reconcile.coverage.progress,
                    BrowserProgress::CoverageLimited { .. }
                ))
        {
            return Err(limited(BrowserLimitReason::RepeatedNoProgress));
        }
        let acquisition = lease.operation_acquisition(purpose);
        self.authority.acquisition_allowed(acquisition)?;
        let id = OperationId(next_id()?);
        let mut staged_pass = None;
        let pass_id = if probing {
            PassId(next_id()?)
        } else if let Some(pass) = &lease.reconcile.pass {
            pass.id
        } else {
            let pass_id = PassId(next_id()?);
            let cut = lease
                .projection
                .rows
                .iter()
                .map(|r| r.evidence.native_sequence.0)
                .max()
                .unwrap_or(0);
            staged_pass = Some(EnumerationPass {
                id: pass_id,
                view: lease.delivery.view.clone(),
                directory: lease.projection.directory.clone(),
                query: lease.query.clone(),
                capability_epoch: lease.traits.epoch,
                baseline_cut: NativeObservationSequence(cut),
                scope: lease
                    .s3_refresh
                    .as_ref()
                    .map_or(NativeScope::Directory, |r| r.scope.clone()),
            });
            pass_id
        };
        let account = Account::directory(
            &lease.projection.directory,
            lease.traits.binding.as_ref(),
            pass_id,
        );
        let (limits, cleanup) = self.policy.source_limits(lease.traits.endpoint);
        let scheduling_class = if foreground {
            BrowserInterest::ForegroundDirect
        } else if lease.traits.endpoint == EndpointKind::LocalVolume
            && matches!(
                purpose,
                OperationPurpose::Reconcile | OperationPurpose::RequalifyLimitedScope
            )
        {
            BrowserInterest::BackgroundCalibration
        } else {
            lease.operation_class(purpose)
        };
        let mut request = PreparationRequest {
            native_retry_origin: PreparationRetryOrigin::None,
            id,
            owner: lease.owner.clone(),
            pass: pass_id,
            binding: lease.traits.binding.clone(),
            directory: lease.projection.directory.clone(),
            scope: staged_pass
                .as_ref()
                .or(lease.reconcile.pass.as_ref())
                .map_or(NativeScope::Directory, |p| p.scope.clone()),
            query: lease.query.clone(),
            purpose,
            limits,
            cleanup,
            capability_epoch: lease.traits.epoch,
            policy_epoch: self.policy.epoch,
            completion_rule: lease.traits.completion_rule,
            acquisition,
            scheduling_class,
            reservation_deadline: after(self.clock.now(), limits.wall),
        };
        let resources = if !probing
            && lease
                .continuation
                .as_ref()
                .is_some_and(|c| c._payment.is_some())
        {
            LiveResources::default()
        } else {
            LiveResources {
                bytes: limits.retained_bytes,
                tasks: self.policy.scheduler.per_pass.tasks,
                permits: 1,
                file_descriptors: self.policy.scheduler.per_pass.file_descriptors,
                sockets: self.policy.scheduler.per_pass.sockets,
            }
        };
        let queued_at = lease.queue_age.unwrap_or_else(|| self.clock.now());
        self.scheduler
            .enqueue(id, account, scheduling_class, resources, queued_at)?;
        if let Some(pass) = staged_pass {
            lease
                .reconcile
                .begin(pass, &lease.projection)
                .inspect_err(|_| self.scheduler.cancel(id))?;
        }
        let mut previous_payment = None;
        let work = if probing {
            let probe_batch = lease
                .reconcile
                .take_probes()
                .inspect_err(|_| self.scheduler.cancel(id))?;
            let Some(batch) = probe_batch else {
                self.scheduler.cancel(id);
                return Err(failure(BrowserErrorCode::Protocol));
            };
            request.scope = batch.scope();
            request.purpose = OperationPurpose::Probe;
            NamespaceWork::Probes(batch)
        } else if let Some(continuation) = lease.continuation.take() {
            previous_payment = continuation._payment;
            NamespaceWork::Enumerate(EnumerationStart::Continuation(continuation.value))
        } else {
            NamespaceWork::Enumerate(match &request.scope {
                NativeScope::KeyRange {
                    after: Some(key), ..
                } => EnumerationStart::StartAfter(key.clone()),
                _ => EnumerationStart::Beginning,
            })
        };
        // Only the validated native retry may carry this origin, and only
        // after every fallible original-account/queue/work admission succeeded.
        // Foreground class or an InitialEnumeration purpose alone is no grant.
        if explicit_retry
            && request.purpose == OperationPurpose::InitialEnumeration
            && request.scheduling_class == BrowserInterest::ForegroundDirect
        {
            request.native_retry_origin = PreparationRetryOrigin::NativeExplicitRetry;
        }
        lease.pending = Some(Pending {
            queued_at,
            request,
            work,
            previous_payment,
            foreground,
            requalify,
        });
        // All fallible acquisition/baseline/queue/probe steps succeeded.
        if explicit_retry {
            lease.reconcile.explicit_retry();
        }
        lease.queue_age = None;
        lease.acquisition_wait = None;
        lease.last_acquisition = acquisition;
        lease.pause = None;
        if requalify {
            lease.reconcile.requalification_at = after(
                self.clock.now(),
                self.policy
                    .calibration
                    .limited_scope_requalification_interval,
            );
        }
        Ok(())
    }
    fn source_available(&self, i: usize) -> bool {
        let lease = &self.leases[i];
        lease.continuation.is_some()
            || lease
                .s3_refresh
                .as_ref()
                .is_some_and(|r| r.continuation.is_some())
            || (lease.reconcile.pass.is_some()
                && (lease.pending.is_some() || lease.running.is_some()))
    }
    fn fund_lease(&self, i: usize, additional: usize) -> Result<(), BrowserFailure> {
        #[cfg(test)]
        if self.test_fail_lease_funding.replace(false) {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        let lease = &self.leases[i];
        let bytes = self
            .policy
            .lease_bytes()?
            .saturating_add(
                lease
                    .local_directory
                    .as_ref()
                    .map_or(0, |w| w.retained_bytes()) as u64,
            )
            .saturating_add(
                (lease.recognition_window.capacity() * std::mem::size_of::<BrowserDisplayId>()
                    + lease
                        .recognition_window
                        .iter()
                        .map(|id| id.0.capacity())
                        .sum::<usize>()
                    + lease.recognition_slots.capacity()
                        * std::mem::size_of::<(BrowserDisplayId, usize)>()
                    + lease
                        .recognition_slots
                        .iter()
                        .map(|(id, _)| id.0.capacity())
                        .sum::<usize>()) as u64,
            )
            .saturating_add(lease.projection.retained_bytes() as u64)
            .saturating_add(lease.reconcile.retained_bytes() as u64)
            .saturating_add(
                lease
                    .s3_refresh
                    .as_ref()
                    .map_or(0, |r| r.reconcile.retained_bytes()) as u64,
            )
            .saturating_add(lease.delivery.retained_bytes() as u64)
            .saturating_add(additional as u64);
        lease._payment.grow_bytes(bytes)
    }
    fn publish(&mut self, i: usize) -> Result<(), BrowserFailure> {
        if self.leases[i].released
            || self.leases[i].rebound
            || self.leases[i].pause.as_ref().is_some_and(|failure| {
                matches!(
                    failure.code,
                    BrowserErrorCode::Revoked | BrowserErrorCode::TrustChanged
                )
            })
        {
            self.leases[i].projection.layout.clear(None);
        }
        // Layouts are optional. Failure to fund their result and all retained /
        // serialized aliases withdraws the positive fact, not the listing.
        // Invalidate before any fallible funding. A failed publication must
        // not continue admitting from the old window or its old pins.
        self.leases[i].recognition_slots_valid = false;
        self.leases[i].recognition_pending = false;
        // Four retained view roles, event/patch copies, and JSON escaping.
        // Recognition's resident scan/hash preparation is deliberately absent.
        let row_quote = self.leases[i]
            .projection
            .window_quote(self.leases[i].rows)
            .saturating_mul(16);
        let layout_quote = self.leases[i].projection.layout.publication_quote();
        let layout_hint = if layout_quote > 0
            && self
                .fund_lease(i, row_quote.saturating_add(layout_quote))
                .is_ok()
        {
            self.leases[i].projection.layout.hint()
        } else {
            if layout_quote > 0 {
                self.leases[i].projection.layout.clear(None);
            }
            self.fund_lease(i, row_quote)?;
            None
        };
        let source_available = self.source_available(i);
        let lease = &mut self.leases[i];
        if let Some(boundary) = &lease.window_after {
            if let Some(next) = lease.projection.after(boundary, &lease.query) {
                lease.window_anchor = Some(next);
                lease.window_after = None;
            } else if !source_available {
                lease.window_after = None;
            }
        }
        let page =
            lease
                .projection
                .window_page(lease.rows, &lease.query, lease.window_anchor.as_ref());
        lease.recognition_pending = page.recognition_pending;
        lease.recognition_window = page
            .entries
            .iter()
            .map(|entry| entry.display_id.clone())
            .collect();
        lease.recognition_slots.clear();
        lease.window_anchor = page.entries.first().map(|entry| entry.display_id.clone());
        let boundary = page.entries.last().map(|entry| entry.display_id.clone());
        let next_available = !lease.rebound
            && lease.window_after.is_none()
            && boundary.is_some()
            && (page.next.is_some() || source_available);
        let navigation = NavigationTargets {
            next: boundary.filter(|_| next_available),
            earlier: page.previous.filter(|_| !lease.rebound),
        };
        let lease = &self.leases[i];
        let registered_root = self.roots.iter().find(|r| {
            r.registration.window == lease.owner.window && r.registration.root == lease.root
        });
        let root = registered_root.map_or(BrowserRootState::Released, |r| r.state.clone());
        let mut qualification = lease.traits.enumeration.qualification.clone();
        let mut untracked = false;
        if lease.traits.endpoint == EndpointKind::LocalVolume {
            // Keep an observed network volume's reason, including mount
            // crossings. Otherwise disclose the installed Root watch's mode.
            if qualification.reason != Some(BrowserQualificationReason::LocalNetworkVolumePolling) {
                qualification.reason = registered_root
                    .and_then(|r| r.local_polling_reason)
                    .or(qualification.reason);
            }
            if qualification.reason.is_some() {
                qualification.server = BrowserQualificationState::Unknown;
                qualification.application = BrowserQualificationState::NotQualified;
            }
            // The first scan does not wait for FSEventStreamStart. Its rows are
            // observations; Observed waits for the watch's post-start baseline.
            untracked = qualification.reason.is_none()
                && registered_root.is_some_and(|r| r.local_baseline_pending);
        }
        let freshness = if let Some(error) = &lease.pause {
            BrowserFreshnessState::Paused {
                issue: issue(error.clone()),
            }
        } else if lease.rebound {
            BrowserFreshnessState::Stale
        } else if lease.reconcile.dirty_count() > 0 {
            // A received hint is not an applied observation. Keep the gap
            // visible even while incremental batches publish useful rows.
            if lease.running.is_some() || lease.pending.is_some() {
                BrowserFreshnessState::CatchingUp
            } else {
                BrowserFreshnessState::Stale
            }
        } else if lease.reconcile.applied.is_some() {
            if untracked {
                BrowserFreshnessState::CatchingUp
            } else {
                BrowserFreshnessState::Observed
            }
        } else {
            BrowserFreshnessState::Unobserved
        };
        let status = BrowserViewStatus {
            layout_hint,
            root: if lease.calibration == BrowserCalibrationMode::ExplicitAndManualOnly
                && lease.interest != BrowserInterest::ForegroundDirect
                && lease.reconcile.applied.is_none()
            {
                BrowserRootState::NotActivated
            } else {
                root
            },
            coverage: lease.displayed_reconcile().coverage.clone(),
            freshness: BrowserFreshness {
                state: freshness,
                last_calibration: lease.last_calibration.clone(),
                lease_acquisition: lease.last_acquisition,
                calibration_mode: lease.calibration,
            },
            navigation: BrowserNavigation {
                mode: BrowserProjectionMode::ResidentWindow,
                relocation: if lease.rebound {
                    BrowserRelocation::Unavailable
                } else {
                    BrowserRelocation::RetainedOnly
                },
                comparator: lease
                    .traits
                    .comparator
                    .value
                    .unwrap_or(BrowserComparator::NoGlobalOrder),
                capability_epoch: lease.traits.epoch.0,
                qualification,
                next: None,
                anchor: None,
            },
        };
        let lease = &mut self.leases[i];
        lease
            .delivery
            .publish_navigation(page.entries, status, navigation, |id| {
                lease.projection.removal(id, &lease.query)
            })
    }

    /// Complete inline Lease shape, including its embedded Projection.
    pub(super) const fn fixed_control_header_bytes() -> usize {
        std::mem::size_of::<Lease<D>>()
    }

    #[cfg(test)]
    pub fn test_fixed_control_shape() -> (usize, usize) {
        // Projection is embedded in Lease, so its size must not be added twice.
        (
            std::mem::size_of::<Projection>(),
            Self::fixed_control_header_bytes(),
        )
    }

    #[cfg(test)]
    pub fn test_fail_next_lease_funding(&self) {
        self.test_fail_lease_funding.set(true);
    }

    #[cfg(test)]
    pub fn test_publish_view(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
        fail_funding: bool,
    ) -> Result<(), BrowserFailure> {
        let i = self.lease_index(owner, view).unwrap();
        self.test_fail_lease_funding.set(fail_funding);
        self.publish(i)
    }

    #[cfg(test)]
    pub fn test_projection_mut(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> &mut Projection {
        let i = self.lease_index(owner, view).unwrap();
        &mut self.leases[i].projection
    }
    pub fn next_event(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<Option<BrowserEvent>, BrowserCommandRefusal> {
        let i = self.lease_index(owner, view)?;
        if !self.leases[i].receipt_delivered {
            return Ok(None);
        }
        self.leases[i].delivery.next_event().map_err(refusal)
    }
    pub fn admit_unconfirmed(&self, owner: &NativeOwner) -> Result<(), BrowserCommandRefusal> {
        self.owner_index(owner)?;
        if self
            .leases
            .iter()
            .filter(|l| l.owner == *owner && !l.released && !l.receipt_delivered)
            .count()
            >= self.policy.ipc.unconfirmed_per_owner
        {
            return Err(refusal(limited(BrowserLimitReason::DirectoryCapacity)));
        }
        Ok(())
    }
    pub fn defer_until_receipt(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<(), BrowserCommandRefusal> {
        let i = self.lease_index(owner, view)?;
        if !self.leases[i].receipt_delivered {
            return Ok(());
        }
        self.admit_unconfirmed(owner)?;
        if self.leases[i].running.is_some() {
            return Err(BrowserCommandRefusal::InvalidRequest);
        }
        let lease = &mut self.leases[i];
        if let Some(pending) = lease.pending.take() {
            self.scheduler.cancel(pending.request.id);
            lease.deferred = Some(DeferredWork {
                purpose: pending.request.purpose,
                requalify: pending.requalify,
                foreground: pending.foreground,
            });
        }
        lease.receipt_delivered = false;
        lease.confirmation_deadline = Some(after(
            self.clock.now(),
            self.policy.ipc.confirmation_timeout,
        ));
        Ok(())
    }
    pub fn receipt_delivered(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<(), BrowserCommandRefusal> {
        let i = self.lease_index(owner, view)?;
        if self.leases[i]
            .confirmation_deadline
            .is_some_and(|end| self.clock.now() >= end)
        {
            self.release_at(i, StopReason::OwnerReleased);
            self.leases.remove(i);
            return Err(BrowserCommandRefusal::ExpiredLease);
        }
        self.leases[i].receipt_delivered = true;
        self.leases[i].confirmation_deadline = None;
        if let Some(work) = self.leases[i].deferred.take() {
            if let Err(error) = self.queue_deferred(i, work) {
                self.leases[i].pause = Some(error);
            }
            self.publish(i).map_err(refusal)?;
        }
        Ok(())
    }
    fn stop_work(&mut self, i: usize, reason: StopReason) {
        let lease = &mut self.leases[i];
        lease.retire_calibration();
        if let Some(pending) = lease.pending.take() {
            self.scheduler.cancel(pending.request.id);
        }
        if let Some(running) = &mut lease.running {
            running.stop(reason, &self.authority);
        }
        lease.continuation = None;
        lease.last_calibration = None;
        lease.deferred = None;
        lease.acquisition_wait = None;
        lease.queue_age = None;
    }
    fn release_at(&mut self, i: usize, reason: StopReason) {
        if !self.leases[i].released
            && let Some((parent, display)) = self.leases[i].parent.clone()
            && let Some(parent) = self
                .leases
                .iter_mut()
                .find(|l| l.delivery.view.lease == parent)
        {
            parent.projection.release_child(&display);
        }
        self.stop_work(i, reason);
        self.leases[i].projection.layout.clear(None);
        self.leases[i].released = true;
        if let Some(wake) = &self.wake {
            wake.notify_one();
        }
    }
    /// Document replacement fences the old epoch but preserves the live
    /// Window's Root activation and its slot for a newer document epoch.
    pub fn retire_document(&mut self, owner: &NativeOwner) {
        if let Some(record) = self.owners.iter_mut().find(|o| o.native == *owner) {
            record.live = false;
            record.receipts = Receipts::new(self.policy.ipc);
        }
        for i in 0..self.leases.len() {
            if self.leases[i].owner == *owner {
                self.release_at(i, StopReason::OwnerReleased);
            }
        }
        let mut i = 0;
        while i < self.leases.len() {
            if self.leases[i].owner == *owner {
                let mut lease = self.leases.remove(i);
                if let Some(running) = lease.running.take() {
                    self.retired.push(running);
                }
            } else {
                i += 1;
            }
        }
        if let Some(wake) = &self.wake {
            wake.notify_one();
        }
    }
    /// Native Window destruction, unlike a document reload, returns its Root
    /// and control reservations immediately. Native Window IDs are not reused.
    pub fn destroy_window(&mut self, window: OwnerId) {
        if let Some(owner) = self
            .owners
            .iter()
            .find(|o| o.native.window == window)
            .map(|o| o.native.clone())
        {
            self.retire_document(&owner);
        }
        self.owners.retain(|o| o.native.window != window);
        self.roots.retain(|r| r.registration.window != window);
        if let Some(wake) = &self.wake {
            wake.notify_one();
        }
    }
    /// Compatibility entry point for destroying the current native owner.
    /// A delayed retirement of an old document cannot destroy its replacement.
    pub fn retire_owner(&mut self, owner: &NativeOwner) {
        if self.owners.iter().any(|o| o.native == *owner) {
            self.destroy_window(owner.window);
        }
    }
    /// A failed configuration read/rebind still fences the old authority.
    /// Keep its rows for explanation and publish the bounded recovery issue.
    pub fn suspend_root(&mut self, window: OwnerId, root: &BrowserRootId, error: BrowserFailure) {
        for record in &mut self.roots {
            if record.registration.window == window && record.registration.root == *root {
                record.state = BrowserRootState::Paused {
                    issue: issue(error.clone()),
                };
            }
        }
        for i in 0..self.leases.len() {
            if self.leases[i].owner.window == window && self.leases[i].root == *root {
                self.stop_work(i, StopReason::Rebinding);
                self.leases[i].rebound = true;
                self.leases[i].pause = Some(error.clone());
                if let Err(capacity) = self.publish(i) {
                    self.leases[i].delivery.report_capacity(capacity);
                }
            }
        }
    }

    pub fn rebind_root(
        &mut self,
        mut registration: RootRegistration,
    ) -> Result<(), BrowserFailure> {
        if registration.locator.len() > self.policy.locators.locator_bytes {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        let i = self
            .roots
            .iter()
            .position(|r| {
                r.registration.window == registration.window
                    && r.registration.root == registration.root
            })
            .ok_or_else(|| failure(BrowserErrorCode::NotFound))?;
        if matches!(&self.roots[i].state, BrowserRootState::Paused { issue } if issue.code == BrowserErrorCode::Revoked)
            && self.roots[i].registration.binding == registration.binding
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        let payment = self.root_payment(&registration)?;
        registration.locator = registration.locator.as_slice().to_vec();
        let was_active = !matches!(self.roots[i].state, BrowserRootState::NotActivated);
        for n in 0..self.leases.len() {
            if self.leases[n].owner.window == registration.window
                && self.leases[n].root == registration.root
            {
                self.stop_work(n, StopReason::Rebinding);
                self.leases[n].rebound = true;
            }
        }
        self.roots[i] = Root {
            registration,
            _payment: payment,
            local_polling_reason: None,
            local_baseline_pending: false,
            local_watch_tracking: false,
            state: if was_active {
                BrowserRootState::Rebinding {
                    phase: BrowserRebindingPhase::AwaitingActivation,
                }
            } else {
                BrowserRootState::NotActivated
            },
        };
        for n in 0..self.leases.len() {
            self.publish(n)?;
        }
        Ok(())
    }
    pub fn revoke(&mut self, binding: &BindingRevision) {
        self.authority.revoke(binding);
        for root in &mut self.roots {
            if root.registration.binding.as_ref() == Some(binding) {
                root.state = BrowserRootState::Paused {
                    issue: issue(failure(BrowserErrorCode::Revoked)),
                };
            }
        }
        for i in 0..self.leases.len() {
            if self.leases[i].traits.binding.as_ref() == Some(binding) {
                self.stop_work(i, StopReason::Revoked);
                self.leases[i].pause = Some(failure(BrowserErrorCode::Revoked));
            }
        }
    }
    pub fn invalidate(&mut self, invalidation: SourceInvalidation) {
        for i in 0..self.leases.len() {
            if self.leases[i].projection.directory == invalidation.directory {
                let quote = (std::mem::size_of::<SourceInvalidation>()
                    + invalidation.directory.locator.len()
                    + invalidation.directory.root.0.len())
                .saturating_mul(2);
                if self.fund_lease(i, quote).is_ok() {
                    self.leases[i].reconcile.invalidate(&invalidation);
                } else {
                    self.leases[i].reconcile.coarsen_dirty();
                }
                self.leases[i].next_due = self.clock.now();
            }
        }
    }
    fn schedule_next(&mut self, i: usize) {
        self.schedule_after_slice(i, None, false, false);
    }
    fn schedule_finished(
        &mut self,
        i: usize,
        finish: &FinishReason,
        request_limit: Option<RequestLimit>,
        window_refresh: bool,
    ) {
        let axis = match finish {
            FinishReason::Partial { reason, .. } => Some(*reason),
            FinishReason::Failed(error) => error.limiting_axis,
            _ => None,
        };
        let local_shared_rate = axis == Some(BrowserLimitReason::Requests)
            && self.leases[i].traits.endpoint == EndpointKind::LocalVolume
            && request_limit == Some(RequestLimit::SharedRate);
        let pause_requests = matches!(
            request_limit,
            Some(RequestLimit::SharedRate | RequestLimit::Authentication)
        ) || (!window_refresh
            && self.leases[i].traits.continuation.value
                == Some(CrossOperationContinuation::RestartOnly));
        self.schedule_after_slice(i, axis, local_shared_rate, pause_requests);
    }
    fn schedule_after_slice(
        &mut self,
        i: usize,
        axis: Option<BrowserLimitReason>,
        local_shared_rate: bool,
        pause_requests: bool,
    ) {
        let calibration_interval = self.calibration_interval(i);
        let lease = &mut self.leases[i];
        let other_pause = lease.pause.as_ref().is_some_and(|error| {
            error.code != BrowserErrorCode::Limit
                || error.limiting_axis != Some(BrowserLimitReason::Requests)
        });
        // A rate refusal cannot replace a separate resource/source failure
        // already discovered in this turn or shorten that failure's backoff.
        let local_shared_rate = local_shared_rate && !other_pause;
        // Use this Slice's actual refusal, never the parked/sticky traversal.
        // The runner may soften Requests into a continuation boundary.
        if axis == Some(BrowserLimitReason::Requests)
            && !local_shared_rate
            && pause_requests
            && lease.pause.is_none()
        {
            lease.pause = Some(limited(BrowserLimitReason::Requests));
        }
        let delay = if local_shared_rate {
            self.policy.scheduler.rate_interval
        } else if let Some(error) = &lease.pause {
            lease.recovery_failures = lease.recovery_failures.saturating_add(1);
            let interval = lease.recovery_interval(self.policy, error);
            if error.limiting_axis == Some(BrowserLimitReason::Requests) {
                interval
                    .max(calibration_interval)
                    .max(self.policy.scheduler.rate_interval)
            } else {
                interval
            }
        } else {
            lease.recovery_failures = 0;
            if lease.traits.endpoint == EndpointKind::LocalVolume
                && lease.reconcile.dirty_count() > 0
            {
                // Finish a frozen batch without waiting for global quiescence;
                // the scheduler still limits actual work on the next batch.
                self.policy.local_dirty_interval()
            } else {
                calibration_interval
            }
        };
        // A one-page S3 refresh (or another finite budget boundary) is not a
        // failure. Keep its calibration floor without pausing the forward
        // Pass or delaying an independently requested Next.
        let delay =
            if axis == Some(BrowserLimitReason::Requests) && !local_shared_rate && !other_pause {
                delay
                    .max(calibration_interval)
                    .max(self.policy.scheduler.rate_interval)
            } else {
                delay
            };
        lease.next_due = after(self.clock.now(), delay);
        lease.recovery_not_before = if lease.pause.is_some() || local_shared_rate {
            lease.next_due
        } else {
            self.clock.now()
        };
        lease.resume_mounted_next(self.clock.now());
    }
    fn poll_retired(&mut self) {
        let mut i = 0;
        while i < self.retired.len() {
            let running = &mut self.retired[i];
            running.tick(self.clock.now(), &self.authority);
            if let Ok(message) = running.messages.try_recv() {
                match message {
                    Message::Ready {
                        deadline,
                        cleanup_deadline,
                    } => {
                        running.deadline = deadline;
                        running.cleanup_deadline = cleanup_deadline;
                    }
                    Message::Step { resume, .. } => {
                        let _ = resume.send(());
                    }
                    Message::Paused { .. } => {}
                    Message::PreparationFailed(mut error) => {
                        add_cost(&mut self.total_cost, error.cost);
                        super::settle::retain_preparation_failure(
                            &mut error,
                            running.payment.clone(),
                            &self.reaper,
                            &self.authority,
                        );
                        running.terminal_received = true;
                    }
                    Message::Finished { mut result, .. } => {
                        result.settlement.facts.projection =
                            *running.projection.lock().unwrap_or_else(|p| p.into_inner());
                        super::settle::discard_continuation(&mut result);
                        result.settlement = self.authority.settle_operation(
                            running.id,
                            result.settlement.facts,
                            result.settlement.remaining,
                        );
                        running.observation_transferred = result.settlement.facts.resources
                            == ResourceSettlement::TransferredToObservation;
                        running.payment.observe_live(result.settlement.facts.live);
                        add_cost(&mut self.total_cost, result.settlement.facts.cost);
                        // No observation can receive a continuation after retirement.
                        drop(result.continuation);
                        self.reaper
                            .settle(running.payment.clone(), result.settlement);
                        running.terminal_received = true;
                    }
                }
            }
            if let Some(cost) = running.settle_unreported_exit(&self.authority, &self.reaper) {
                add_cost(&mut self.total_cost, cost);
            }
            if running.terminal_received && running.exited() {
                if self.authority.cost(running.id).is_none()
                    || self.authority.retire(running.id).is_ok()
                {
                    if running.observation_transferred {
                        running.payment.finish_transfer();
                    }
                    self.retired.remove(i);
                    continue;
                }
                running.payment.quarantine();
                running.state = OperationState::Quarantined;
            }
            i += 1;
        }
    }
    /// Nonblocking pump: bounded handoffs, clock/deadline checks, retirement,
    /// then eligible launches. Call after a fake await-point or clock advance.
    pub fn poll(&mut self) -> Result<(), BrowserFailure> {
        self.reaper.collect();
        self.poll_retired();
        for i in 0..self.leases.len() {
            if self.leases[i]
                .confirmation_deadline
                .is_some_and(|end| self.clock.now() >= end)
            {
                self.release_at(i, StopReason::OwnerReleased);
            }
            if !self.leases[i].receipt_delivered {
                continue;
            }
            if self.leases[i]
                .pending
                .as_ref()
                .is_some_and(|p| self.clock.now() >= p.request.reservation_deadline)
                && let Some(pending) = self.leases[i].pending.take()
            {
                self.scheduler.cancel(pending.request.id);
                self.leases[i].pause = Some(failure(BrowserErrorCode::OperationExpired));
                self.restore_pending(i, pending);
                self.schedule_next(i);
            }
            if let Some(mut running) = self.leases[i].running.take() {
                running.tick(self.clock.now(), &self.authority);
                if let Ok(message) = running.messages.try_recv() {
                    match message {
                        Message::Ready {
                            deadline,
                            cleanup_deadline,
                        } => {
                            running.deadline = deadline;
                            running.cleanup_deadline = cleanup_deadline;
                            if running.state == OperationState::Authorizing {
                                running.state = OperationState::Running;
                            }
                            if let Some(root) = self.roots.iter_mut().find(|r| {
                                r.registration.window == self.leases[i].owner.window
                                    && r.registration.root == self.leases[i].root
                            }) && matches!(root.state, BrowserRootState::Activating)
                            {
                                root.state = BrowserRootState::Active;
                            }
                        }
                        Message::Step { step, resume } => {
                            let delivery =
                                matches!(&step, DriverStep::Batch(_) | DriverStep::Probe { .. });
                            let mut committed = false;
                            let stopped = matches!(step, DriverStep::Stopped);
                            let terminal = matches!(
                                step,
                                DriverStep::End(_)
                                    | DriverStep::ProbesFinished { .. }
                                    | DriverStep::Failed(_)
                                    | DriverStep::Stopped
                            );
                            let resources_fit = match &step {
                                DriverStep::Batch(batch) => running
                                    .payment
                                    .observe_live(batch.ownership.live_resources()),
                                DriverStep::Probe { ownership, .. } => {
                                    running.payment.observe_live(ownership.live_resources())
                                }
                                _ => true,
                            };
                            if !resources_fit {
                                self.leases[i].pause =
                                    Some(limited(BrowserLimitReason::ResourceCapacity));
                                running.stop(StopReason::Capacity, &self.authority);
                            }
                            if resources_fit && !self.leases[i].released && !self.leases[i].rebound
                            {
                                let projection = running.projection.clone();
                                // An adopted finding retires this operation's
                                // Pass (ADR-0238); its later batches still carry
                                // the old capability epoch. Restart a fresh Pass
                                // under the adopted epoch instead of refusing the
                                // next batch, which paused every first Local
                                // child observation on ContinuationInvalid.
                                let finding = matches!(step, DriverStep::Capability(_));
                                let epoch = self.leases[i].traits.epoch;
                                match self.commit_step(
                                    i,
                                    running.id,
                                    running.pass,
                                    running.purpose,
                                    step,
                                    &mut projection.lock().unwrap_or_else(|p| p.into_inner()),
                                ) {
                                    Ok(()) => {
                                        committed = true;
                                        if finding
                                            && self.leases[i].traits.epoch != epoch
                                            && running.purpose != OperationPurpose::Probe
                                        {
                                            running.stop(StopReason::Cancelled, &self.authority);
                                            self.leases[i].deferred.get_or_insert(
                                                DeferredWork::automatic(running.purpose),
                                            );
                                        }
                                    }
                                    Err(error) => {
                                        let reason = match error.code {
                                            BrowserErrorCode::Revoked => StopReason::Revoked,
                                            BrowserErrorCode::OperationExpired => {
                                                StopReason::Deadline
                                            }
                                            BrowserErrorCode::Limit => StopReason::Capacity,
                                            _ => StopReason::Cancelled,
                                        };
                                        self.leases[i].pause = Some(error);
                                        running.stop(reason, &self.authority);
                                    }
                                }
                            }
                            if delivery && !committed {
                                running.uncommitted_delivery = true;
                                if !self.leases[i].retired_calibration(running.pass) {
                                    self.leases[i].continuation = None;
                                    let axis = self.leases[i]
                                        .pause
                                        .as_ref()
                                        .and_then(|e| e.limiting_axis)
                                        .unwrap_or(BrowserLimitReason::Authorization);
                                    self.leases[i]
                                        .reconcile
                                        .partial(axis, true, self.clock.now());
                                }
                            }
                            if stopped
                                && running.purpose != OperationPurpose::Probe
                                && !self.leases[i].retired_calibration(running.pass)
                            {
                                let reason = self.leases[i]
                                    .pause
                                    .as_ref()
                                    .and_then(|e| e.limiting_axis)
                                    .unwrap_or(match running.reason() {
                                        Some(StopReason::Deadline) => BrowserLimitReason::Deadline,
                                        Some(StopReason::Capacity) => BrowserLimitReason::Entries,
                                        _ => BrowserLimitReason::Cancelled,
                                    });
                                let restart_required = self.leases[i].reconcile.pass.is_none();
                                self.leases[i].reconcile.partial(
                                    reason,
                                    restart_required,
                                    self.clock.now(),
                                );
                            }
                            if terminal && running.state == OperationState::Running {
                                running.state = OperationState::Completing;
                            }
                            self.invalidate_descendants();
                            let _ = resume.send(());
                        }
                        Message::Paused { reason } => {
                            if running.purpose != OperationPurpose::Probe
                                && !self.leases[i].retired_calibration(running.pass)
                                && !running.uncommitted_delivery
                                && !self.leases[i].released
                                && !self.leases[i].rebound
                            {
                                self.leases[i]
                                    .reconcile
                                    .partial(reason, false, self.clock.now());
                            }
                            if running.state == OperationState::Running {
                                running.state = OperationState::Completing;
                            }
                        }
                        Message::PreparationFailed(mut error) => {
                            if error
                                .directory_observation
                                .as_ref()
                                .is_some_and(|observation| {
                                    !observation.admits(&self.leases[i].projection.directory)
                                })
                            {
                                self.leases[i].rebound = true;
                            }
                            let restored = self.restore_unstarted(i, &running, error.failure.code);
                            add_cost(&mut self.total_cost, error.cost);
                            super::settle::retain_preparation_failure(
                                &mut error,
                                running.payment.clone(),
                                &self.reaper,
                                &self.authority,
                            );
                            if !restored
                                && running.purpose != OperationPurpose::Probe
                                && !self.leases[i].retired_calibration(running.pass)
                            {
                                self.leases[i].reconcile.partial(
                                    error
                                        .failure
                                        .limiting_axis
                                        .unwrap_or(BrowserLimitReason::Authorization),
                                    true,
                                    self.clock.now(),
                                );
                            }
                            self.leases[i].pause = Some(error.failure);
                            self.restore_s3_refresh(i);
                            self.schedule_next(i);
                            running.terminal_received = true;
                        }
                        Message::Finished {
                            mut result,
                            reason: finish,
                        } => {
                            result.settlement.facts.projection =
                                *running.projection.lock().unwrap_or_else(|p| p.into_inner());
                            if running.purpose != OperationPurpose::Probe
                                && !self.leases[i].released
                                && !self.leases[i].rebound
                                && self.leases[i].reconcile.enumeration == Some(running.pass)
                            {
                                self.leases[i]
                                    .reconcile
                                    .omission_totals(result.settlement.facts.omissions);
                            }
                            if let Some(finding) = result.settlement.facts.capability.clone()
                                && let Err(error) = self.apply_step(
                                    i,
                                    DriverStep::Capability(finding),
                                    &mut ProjectionSettlement::Refused,
                                )
                            {
                                self.leases[i].continuation = None;
                                self.leases[i].reconcile.partial(
                                    error
                                        .limiting_axis
                                        .unwrap_or(BrowserLimitReason::Authorization),
                                    true,
                                    self.clock.now(),
                                );
                                self.leases[i].pause = Some(error);
                            }
                            let resumable = matches!(
                                self.leases[i].traits.continuation.value,
                                Some(
                                    CrossOperationContinuation::ValidatedToken
                                        | CrossOperationContinuation::NameStartAfter
                                        | CrossOperationContinuation::ObservationOwnedStream
                                )
                            );
                            let current_pass = !self.leases[i].retired_calibration(running.pass);
                            let continuation_allowed = running.purpose != OperationPurpose::Probe
                                && current_pass
                                && running.reason().is_none_or(|r| {
                                    matches!(r, StopReason::Capacity | StopReason::Deadline)
                                })
                                && !running.uncommitted_delivery
                                && !self.leases[i].released
                                && !self.leases[i].rebound
                                && resumable
                                && self.leases[i].reconcile.pass.is_some()
                                && matches!(
                                    finish,
                                    FinishReason::Partial {
                                        restart_required: false,
                                        ..
                                    }
                                );
                            if let FinishReason::Partial {
                                reason,
                                restart_required,
                            } = finish
                                && running.purpose != OperationPurpose::Probe
                                && current_pass
                                && !running.uncommitted_delivery
                            {
                                self.leases[i].reconcile.partial(
                                    reason,
                                    restart_required,
                                    self.clock.now(),
                                );
                            }
                            let restart = running.purpose != OperationPurpose::Probe
                                && current_pass
                                && (!continuation_allowed || result.continuation.is_none())
                                && !matches!(
                                    self.leases[i].reconcile.coverage.traversal,
                                    BrowserTraversal::CompletedTraversal { .. }
                                );
                            if restart
                                && let BrowserTraversal::Partial { reason, .. } =
                                    self.leases[i].reconcile.coverage.traversal
                            {
                                self.leases[i]
                                    .reconcile
                                    .partial(reason, true, self.clock.now());
                            }
                            if continuation_allowed && let Some(value) = result.continuation.take()
                            {
                                self.leases[i].continuation = Some(Continuation {
                                    value,
                                    // S3 tokens own separately paid memory, no
                                    // socket/task/dispatch permit. The next
                                    // Slice obtains its own full reservation.
                                    _payment: self.leases[i].checkpoint_payment(&running.payment),
                                });
                            }
                            if result.continuation.is_some() {
                                super::settle::discard_continuation(&mut result);
                            }
                            result.settlement = self.authority.settle_operation(
                                running.id,
                                result.settlement.facts,
                                result.settlement.remaining,
                            );

                            running.observation_transferred = result.settlement.facts.resources
                                == ResourceSettlement::TransferredToObservation;
                            if running.observation_transferred && self.s3_source(i) {
                                running.transferred_live = Some(result.settlement.facts.live);
                            }
                            if !running.payment.observe_live(result.settlement.facts.live) {
                                self.leases[i].pause =
                                    Some(limited(BrowserLimitReason::ResourceCapacity));
                            }
                            let request_limit = self.authority.request_limit(running.id);
                            let accounting = if self.leases[i].traits.endpoint
                                == EndpointKind::LocalVolume
                                && request_limit == Some(RequestLimit::SharedRate)
                                && matches!(
                                    finish,
                                    FinishReason::Partial {
                                        reason: BrowserLimitReason::Requests,
                                        ..
                                    }
                                ) {
                                RestartAccounting::LocalSharedRate
                            } else if self.leases[i].traits.endpoint == EndpointKind::LocalVolume {
                                RestartAccounting::LocalDirtyRefresh
                            } else {
                                RestartAccounting::Bounded
                            };
                            if current_pass {
                                self.leases[i].reconcile.finished_slice(
                                    result.settlement.facts.cost,
                                    restart,
                                    accounting,
                                );
                            }
                            add_cost(&mut self.total_cost, result.settlement.facts.cost);
                            self.reaper
                                .settle(running.payment.clone(), result.settlement);
                            running.terminal_received = true;
                            let window_refresh = self.leases[i].s3_refresh.is_some();
                            self.restore_s3_refresh(i);
                            self.schedule_finished(i, &finish, request_limit, window_refresh);
                        }
                    }
                }
                if let Some(cost) = running.settle_unreported_exit(&self.authority, &self.reaper) {
                    add_cost(&mut self.total_cost, cost);
                    if !self.leases[i].released && !self.leases[i].rebound {
                        self.leases[i].reconcile.partial(
                            BrowserLimitReason::SourceFailure,
                            true,
                            self.clock.now(),
                        );
                        self.leases[i].pause = Some(failure(BrowserErrorCode::Protocol));
                        self.restore_s3_refresh(i);
                        self.schedule_next(i);
                    }
                }
                if running.terminal_received && running.exited() {
                    if self.authority.cost(running.id).is_some()
                        && self.authority.retire(running.id).is_err()
                    {
                        running.payment.quarantine();
                        running.state = OperationState::Quarantined;
                        self.leases[i].running = Some(running);
                    } else if running.observation_transferred {
                        if let Some(live) = running.transferred_live {
                            running.payment.finish_memory_transfer(live);
                        } else {
                            running.payment.finish_transfer();
                        }
                    }
                } else {
                    self.leases[i].running = Some(running);
                }
            }
            if !self.leases[i].released
                && let Err(error) = self.publish(i)
            {
                self.leases[i].delivery.report_capacity(error.clone());
                self.leases[i].pause = Some(error);
            }
        }
        self.invalidate_descendants();
        self.retry_acquisition_waiters();
        for i in 0..self.leases.len() {
            if self.leases[i].window_after.is_some()
                && self.leases[i].continuation.is_some()
                && self.clock.now() >= self.leases[i].recovery_not_before
                && self.leases[i].running.is_none()
                && self.leases[i].pending.is_none()
                && self.leases[i]
                    .deferred
                    .as_ref()
                    .is_none_or(|work| !work.foreground)
            {
                self.leases[i].deferred = Some(DeferredWork::automatic(OperationPurpose::Advance));
            }
            if self.leases[i].running.is_none()
                && self.leases[i].pending.is_none()
                && !self.leases[i].released
                && !self.leases[i].rebound
                && self.leases[i].acquisition_wait.is_none()
                && self.clock.now() >= self.deferred_deadline(i)
                && let Some(work) = self.leases[i].deferred.take()
            {
                let queued = if self.s3_source(i)
                    && matches!(
                        work.purpose,
                        OperationPurpose::Reconcile | OperationPurpose::RequalifyLimitedScope
                    ) {
                    self.queue_s3_calibration(i)
                } else {
                    self.queue_deferred(i, work)
                };
                if let Err(error) = queued {
                    self.leases[i].pause = Some(error);
                    self.schedule_next(i);
                }
            }
        }
        self.leases.retain(|l| !l.released || l.running.is_some());
        for i in 0..self.leases.len() {
            if self
                .automatic_deadline(i)
                .is_some_and(|due| self.clock.now() >= due)
            {
                let lease = &self.leases[i];
                let limited = !matches!(
                    lease.reconcile.coverage.progress,
                    BrowserProgress::Available
                );
                let queued = if lease.is_s3() {
                    self.queue_s3_calibration(i)
                } else {
                    self.queue(
                        i,
                        if limited {
                            OperationPurpose::RequalifyLimitedScope
                        } else {
                            OperationPurpose::Reconcile
                        },
                        limited,
                    )
                };
                if let Err(error) = queued {
                    self.leases[i].pause = Some(error);
                    self.schedule_next(i);
                }
            }
        }
        while let Some((id, payment)) = self.scheduler.next_for(self.clock.now(), |id| {
            self.leases.iter().any(|l| {
                l.receipt_delivered && l.pending.as_ref().is_some_and(|p| p.request.id == id)
            })
        })? {
            let Some(i) = self
                .leases
                .iter()
                .position(|l| l.pending.as_ref().is_some_and(|p| p.request.id == id))
            else {
                continue;
            };
            let mut pending = self.leases[i]
                .pending
                .take()
                .ok_or_else(|| failure(BrowserErrorCode::Cancelled))?;
            if self.clock.now() >= pending.request.reservation_deadline {
                self.leases[i].pause = Some(failure(BrowserErrorCode::OperationExpired));
                self.restore_pending(i, pending);
                self.schedule_next(i);
                continue;
            }
            let admitted_at = self.clock.now();
            let mut hdfs_retry = None;
            let admission = self
                .authority
                .acquisition_allowed(pending.request.acquisition)
                .and_then(|()| {
                    if pending.request.acquisition != BrowserLeaseAcquisition::FreshPerOperation {
                        return Ok(());
                    }
                    let account = Account::directory(
                        &pending.request.directory,
                        pending.request.binding.as_ref(),
                        pending.request.pass,
                    );
                    if self.s3_source(i) {
                        self.scheduler.admit_s3_acquisition(
                            &account,
                            pending.request.scheduling_class,
                            admitted_at,
                        )
                    } else if self.leases[i].traits.endpoint == EndpointKind::Sftp {
                        // The login itself debits at the Driver's Authenticate.
                        self.scheduler.admit_sftp_operation(
                            &account,
                            pending.request.scheduling_class,
                            admitted_at,
                        )
                    } else if self.leases[i].traits.endpoint == EndpointKind::Ftps {
                        // So does the FTPS connection attempt (WP11b).
                        self.scheduler.admit_ftps_operation(
                            &account,
                            pending.request.scheduling_class,
                            admitted_at,
                        )
                    } else if self.leases[i].traits.endpoint == EndpointKind::Hdfs
                        && let Some(budget) = &self.hdfs_budget
                    {
                        let binding = pending
                            .request
                            .binding
                            .as_ref()
                            .ok_or_else(|| failure(BrowserErrorCode::Unauthorized))?;
                        if !budget.matches(&binding.connection, &binding.revision, &binding.binding)
                        {
                            return Err(failure(BrowserErrorCode::ContinuationInvalid));
                        }
                        let snapshot = budget
                            .snapshot(super::driver::hdfs::runtime::acquisition_kind(
                                pending.request.scheduling_class,
                            ))
                            .map_err(super::driver::hdfs::runtime::access_failure)?;
                        hdfs_retry = snapshot.retry_at.and_then(|deadline| {
                            let wait =
                                deadline.saturating_duration_since(std::time::Instant::now());
                            admitted_at
                                .0
                                .checked_add(u64::try_from(wait.as_millis()).ok()?)
                                .map(Tick)
                        });
                        self.scheduler.admit_hdfs_operation(
                            &account,
                            pending.request.scheduling_class,
                            admitted_at,
                            snapshot,
                        )
                    } else {
                        self.scheduler.admit_rate(
                            &account,
                            pending.request.scheduling_class,
                            true,
                            admitted_at,
                        )
                    }
                });
            if let Err(error) = admission {
                self.note_acquisition_wait(i, &pending, &error);
                self.leases[i].pause = Some(error);
                self.leases[i].next_due = hdfs_retry
                    .filter(|retry| *retry > self.clock.now())
                    .unwrap_or_else(|| {
                        after(self.clock.now(), self.policy.scheduler.credential_interval)
                    });
                self.leases[i].recovery_not_before = self.leases[i].next_due;
                self.restore_pending(i, pending);
                continue;
            }
            // A sequential continuation transfers the original Pass reservation;
            // no second full per-Pass envelope is acquired or prematurely freed.
            let payment = pending.previous_payment.take().unwrap_or(payment);
            let credential_debit = (self.s3_source(i)
                && pending.request.acquisition == BrowserLeaseAcquisition::FreshPerOperation)
                .then_some(admitted_at);
            self.leases[i].running = Some(
                Launch {
                    driver: self.driver.clone(),
                    authority: self.authority.clone(),
                    clock: self.clock.clone(),
                    policy: self.policy,
                    request: pending.request,
                    credential_debit,
                    work: Arc::new(std::sync::Mutex::new(Some(pending.work))),
                    previous_payment: pending.previous_payment,
                    payment,
                    reaper: self.reaper.clone(),
                    wake: self.wake.clone(),
                }
                .spawn(),
            );
        }
        Ok(())
    }
    fn invalidate_descendants(&mut self) {
        // A bounded fixed point over current interests, never a history tree.
        // Parent release alone does not invalidate an independent child binding;
        // observed replacement/rebinding does, including all retained descendants.
        for _ in 0..self.leases.len() {
            let mut changed = false;
            for i in 0..self.leases.len() {
                if self.leases[i].released || self.leases[i].rebound {
                    continue;
                }
                let invalid = self.leases[i]
                    .parent
                    .as_ref()
                    .is_some_and(|(parent, display)| {
                        self.leases
                            .iter()
                            .find(|l| l.delivery.view.lease == *parent)
                            .is_some_and(|p| {
                                p.rebound
                                    || p.projection.by_id(display).is_none_or(|r| {
                                        r.wire.directory_binding_epoch
                                            != Some(
                                                self.leases[i]
                                                    .projection
                                                    .directory
                                                    .directory_epoch
                                                    .get(),
                                            )
                                    })
                            })
                    });
                if invalid {
                    self.stop_work(i, StopReason::Rebinding);
                    self.leases[i].rebound = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    fn commit_step(
        &mut self,
        i: usize,
        operation: OperationId,
        pass: PassId,
        purpose: OperationPurpose,
        step: DriverStep,
        committed: &mut ProjectionSettlement,
    ) -> Result<(), BrowserFailure> {
        if self.leases[i].retired_calibration(pass) {
            return match step {
                DriverStep::Failed(error) => {
                    self.leases[i].pause = Some(error);
                    Ok(())
                }
                DriverStep::Stopped => Ok(()),
                _ => Err(failure(BrowserErrorCode::ContinuationInvalid)),
            };
        }
        if purpose == OperationPurpose::Probe {
            match step {
                DriverStep::Failed(error) => {
                    self.leases[i].pause = Some(error);
                    return Ok(());
                }
                DriverStep::Stopped => return Ok(()),
                _ => {}
            }
        }
        if matches!(step, DriverStep::Failed(_) | DriverStep::Stopped) {
            return self.apply_step(i, step, committed);
        }
        let quote = match &step {
            DriverStep::Batch(batch) => batch
                .entries
                .iter()
                .map(native_bytes)
                .sum::<usize>()
                .saturating_mul(8)
                .saturating_add(self.leases[i].projection.container_growth_quote())
                .saturating_add(self.leases[i].reconcile.probe_growth_quote(
                    &self.leases[i].projection,
                    batch.entries.len(),
                    batch.entries.iter().map(|e| e.key.name.bytes().len()).sum(),
                )),
            DriverStep::Probe { result, .. } => {
                let entry = match &result.finding {
                    ProbeFinding::PresentAt { entry, .. } => native_bytes(entry).saturating_mul(8),
                    _ => 0,
                };
                entry
                    .saturating_add(result.probe.key.name.capacity().saturating_mul(3))
                    .saturating_add(self.leases[i].projection.container_growth_quote())
            }
            DriverStep::End(_) => {
                let lease = &self.leases[i];
                lease.projection.retained_bytes().saturating_add(
                    lease.reconcile.probe_growth_quote(
                        &lease.projection,
                        lease.projection.rows.len(),
                        lease
                            .projection
                            .rows
                            .iter()
                            .map(|r| r.native.key.name.bytes().len())
                            .sum(),
                    ),
                )
            }
            _ => 0,
        };
        self.fund_lease(i, quote)?;
        let authority = self.authority.clone();
        let result = authority.with_commit(operation, || self.apply_step(i, step, committed));
        if let Err(error) = &result
            && purpose != OperationPurpose::Probe
        {
            self.leases[i].reconcile.partial(
                error.limiting_axis.unwrap_or(
                    if error.code == BrowserErrorCode::OperationExpired {
                        BrowserLimitReason::Deadline
                    } else {
                        BrowserLimitReason::Authorization
                    },
                ),
                true,
                self.clock.now(),
            );
        }
        result
    }
    fn apply_step(
        &mut self,
        i: usize,
        step: DriverStep,
        committed: &mut ProjectionSettlement,
    ) -> Result<(), BrowserFailure> {
        if matches!(&step, DriverStep::Batch(_))
            && self.leases[i].traits.endpoint == EndpointKind::LocalVolume
        {
            self.fund_lease(
                i,
                self.policy
                    .locators
                    .locator_bytes
                    .saturating_add(self.policy.locators.depth.saturating_mul(64))
                    .saturating_mul(4),
            )?;
            self.leases[i].local_directory = self
                .driver
                .local_directory_witness(&self.leases[i].projection.directory);
        }
        let lease = &mut self.leases[i];
        match step {
            DriverStep::Batch(batch) => {
                let pass = lease
                    .reconcile
                    .pass
                    .as_ref()
                    .ok_or_else(|| failure(BrowserErrorCode::ContinuationInvalid))?;
                if batch.evidence.directory_epoch != lease.projection.directory.directory_epoch
                    || batch.evidence.capability_epoch != lease.traits.epoch
                    || batch.evidence.entry_generation.is_some()
                    || batch.entries.capacity() > self.policy.projection.native_batch.count
                    || batch.entries.iter().any(|e| {
                        e.key.comparator
                            != lease
                                .traits
                                .comparator
                                .value
                                .unwrap_or(BrowserComparator::NoGlobalOrder)
                            || !super::evidence::contains_key(&batch.scope, &e.key)
                    })
                    || !scope_contains(&pass.scope, &batch.scope)
                    || batch.entries.iter().map(native_bytes).sum::<usize>()
                        > self.policy.projection.native_batch.bytes
                {
                    return Err(failure(BrowserErrorCode::Protocol));
                }
                if !batch.directory.admits(&lease.projection.directory) {
                    lease.rebound = true;
                    return Err(failure(BrowserErrorCode::ContinuationInvalid));
                }
                let basis =
                    lease
                        .reconcile
                        .batch_basis(&batch.basis, &batch.scope, batch.omissions)?;
                let source_truncated = matches!(batch.basis, CompletenessBasis::KnownTruncated);
                let count = batch.entries.len();
                let pass_id = pass.id;
                let reclaimable = lease
                    .projection
                    .before_window(lease.window_anchor.as_ref(), &lease.query);
                for entry in batch.entries {
                    let key = entry.key.clone();
                    let applied = lease.projection.apply_reclaiming(
                        entry,
                        batch.evidence.clone(),
                        Some(pass_id),
                        self.clock.now(),
                        Some(&reclaimable),
                    )?;
                    if applied != Applied::Ignored {
                        *committed = ProjectionSettlement::Committed {
                            native_sequence: batch.evidence.native_sequence,
                        };
                    }
                    if applied == Applied::Uncertain {
                        lease.reconcile.probe_uncertain(
                            &lease.projection,
                            &key,
                            lease.traits.probe.value,
                        );
                        lease.pause = Some(failure(BrowserErrorCode::UnknownCause));
                    }
                }
                lease
                    .reconcile
                    .batch(&batch.evidence, &batch.scope, count, batch.omissions);
                if source_truncated {
                    lease.reconcile.server_truncation();
                }
                lease.reconcile.range_evidence(
                    &basis,
                    &batch.evidence,
                    &batch.scope,
                    &mut lease.projection,
                    &lease.traits,
                    self.clock.now(),
                )?;
            }
            DriverStep::Probe { result, ownership } => {
                let _ownership = ownership;
                if result.probe.directory != lease.projection.directory {
                    return Err(failure(BrowserErrorCode::Protocol));
                }
                let current = lease
                    .projection
                    .find(&result.probe.key)
                    .map(|r| r.evidence.clone());
                if let Some(current) = current {
                    let sequence = result.evidence.native_sequence;
                    if result.proves_name_absence(&current) {
                        if lease.projection.withdraw(
                            &result.probe.key,
                            result.evidence,
                            BrowserRemovalReason::AbsentInAuthorizedView,
                            self.clock.now(),
                        )? {
                            *committed = ProjectionSettlement::Committed {
                                native_sequence: sequence,
                            };
                        }
                    } else if let ProbeFinding::PresentAt { entry, actual_name } = result.finding
                        && result.probe.kind == ProbeKind::ExactName
                        && entry.key == result.probe.key
                        && result.evidence.entry_generation
                            == Some(result.probe.expected_observation)
                        && actual_name.as_ref().is_none_or(|n| *n == entry.key.name)
                        && lease
                            .projection
                            .apply(entry, result.evidence, None, self.clock.now())?
                            != Applied::Ignored
                    {
                        *committed = ProjectionSettlement::Committed {
                            native_sequence: sequence,
                        };
                    }
                }
            }
            DriverStep::End(end) => {
                let before = lease.reconcile.applied.as_ref().map(|a| a.sequence);
                lease
                    .reconcile
                    .end(end, &mut lease.projection, &lease.traits, self.clock.now())?;
                self.hint_flush_pending |= lease.traits.endpoint == EndpointKind::LocalVolume;
                if let Some(applied) = &lease.reconcile.applied
                    && Some(applied.sequence) != before
                {
                    *committed = ProjectionSettlement::Committed {
                        native_sequence: applied.sequence,
                    };
                }
            }
            DriverStep::Failed(error) => {
                lease.reconcile.partial(
                    match error.code {
                        BrowserErrorCode::OperationExpired => BrowserLimitReason::Deadline,
                        BrowserErrorCode::Limit => error
                            .limiting_axis
                            .unwrap_or(BrowserLimitReason::ResourceCapacity),
                        _ => BrowserLimitReason::SourceFailure,
                    },
                    true,
                    self.clock.now(),
                );
                lease.pause = Some(error);
            }
            DriverStep::Stopped => {
                lease
                    .reconcile
                    .partial(BrowserLimitReason::Cancelled, false, self.clock.now())
            }
            DriverStep::Directory(observation) => {
                if !observation.admits(&lease.projection.directory) {
                    lease.rebound = true;
                    return Err(failure(BrowserErrorCode::ContinuationInvalid));
                }
            }
            DriverStep::Capability(finding) => {
                let mut traits = self.driver.source_traits(&lease.projection.directory)?;
                if traits.binding != lease.traits.binding {
                    lease.rebound = true;
                    return Err(failure(BrowserErrorCode::ContinuationInvalid));
                }
                // The source can learn volume-wide facts during prepare. A
                // finding also carries per-operation qualification (including
                // Drivers whose static declaration does not retain it).
                traits.enumeration.qualification = finding.enumeration;
                traits.completion.qualification = finding.completion;
                // The registry owns epochs; a Driver epoch alone is no change.
                traits.epoch = lease.traits.epoch;
                if traits != lease.traits {
                    traits.epoch = CapabilityEpoch(next_id()?);
                    lease.projection.change_capability(traits.epoch);
                    lease.traits = traits;
                    lease.continuation = None;
                    lease.retire_calibration();
                    lease.last_calibration = None;
                    lease.reconcile.capability_changed();
                }
            }
            DriverStep::ProbesFinished { .. } => {}
        }
        Ok(())
    }
    pub fn stats(&self) -> BrowserStats {
        BrowserStats {
            leases: self.leases.iter().filter(|l| !l.released).count(),
            resident: self.leases.iter().map(|l| l.projection.counts().0).sum(),
            pinned: self.leases.iter().map(|l| l.projection.counts().1).sum(),
            negative: self.leases.iter().map(|l| l.projection.counts().2).sum(),
            receipts: self.owners.iter().map(|o| o.receipts.len()).sum(),
            navigation_records: self
                .leases
                .iter()
                .map(|lease| lease.delivery.navigation_records())
                .sum(),
            running: self.leases.iter().filter(|l| l.running.is_some()).count()
                + self.retired.len(),
            quarantined: self.reaper.len()
                + self
                    .retired
                    .iter()
                    .filter(|r| r.state == OperationState::Quarantined)
                    .count()
                + self
                    .leases
                    .iter()
                    .filter(|l| {
                        l.running
                            .as_ref()
                            .is_some_and(|r| r.state == OperationState::Quarantined)
                    })
                    .count(),
            resources: self.scheduler.usage(),
        }
    }
    /// Current native declaration adopted by this view, including its core
    /// epoch. A Driver's declaration alone is not the view's accepted state.
    pub fn view_traits(
        &self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<&SourceTraits, BrowserCommandRefusal> {
        let i = self.lease_index(owner, view)?;
        Ok(&self.leases[i].traits)
    }
    pub fn view(
        &self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<(&Projection, &Reconcile, DeliveryWatermark), BrowserCommandRefusal> {
        let i = self.lease_index(owner, view)?;
        let lease = &self.leases[i];
        Ok((
            &lease.projection,
            &lease.reconcile,
            lease.delivery.watermark,
        ))
    }

    /// Model terminal enqueue before the task's final exit deterministically.
    #[cfg(test)]
    pub(crate) fn test_hold_runner_exit(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> tokio::sync::oneshot::Sender<()> {
        let i = self.lease_index(owner, view).unwrap();
        let running = self.leases[i].running.as_mut().unwrap();
        let (release, gate) = tokio::sync::oneshot::channel();
        let joined = std::mem::replace(&mut running.join, tokio::spawn(async {}));
        running.join = tokio::spawn(async move {
            joined.await.unwrap();
            let _ = gate.await;
        });
        release
    }

    /// The simulator must prove unfinished runners with empty channels are
    /// parked in I/O before treating the core as quiescent.
    #[cfg(test)]
    pub(crate) fn test_driver_waits(&self) -> Option<Vec<OperationId>> {
        let runners = self
            .retired
            .iter()
            .chain(self.leases.iter().filter_map(|l| l.running.as_ref()));
        if runners
            .clone()
            .any(|r| !r.messages.is_empty() || (r.join.is_finished() && !r.terminal_received))
        {
            return None;
        }
        Some(
            runners
                .filter(|r| !r.join.is_finished())
                .map(|r| r.id)
                .collect(),
        )
    }

    /// Move the real continuation and its original reservation out only after
    /// the Slice has finished and its runner has exited. Tests can then retain
    /// and release that one stream without racing another automatic Slice.
    #[cfg(test)]
    pub(crate) fn test_take_idle_continuation(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Option<(D::Continuation, Reservation)> {
        let i = self.lease_index(owner, view).ok()?;
        if self.stats().running != 0
            || self.leases[i].pending.is_some()
            || self.leases[i].deferred.is_some()
        {
            return None;
        }
        // Only checkpointed (non-S3) continuations own their reservation.
        self.leases[i].continuation.as_ref()?._payment.as_ref()?;
        let continuation = self.leases[i].continuation.take()?;
        Some((continuation.value, continuation._payment?))
    }
}
impl<D: NamespaceDriver> Drop for StorageBrowser<D> {
    fn drop(&mut self) {
        for running in &mut self.retired {
            running.stop(StopReason::OwnerReleased, &self.authority);
            running.close_receiver(&self.authority, &self.reaper);
        }
        for lease in &mut self.leases {
            if let Some(pending) = lease.pending.take() {
                self.scheduler.cancel(pending.request.id);
            }
            if let Some(running) = &mut lease.running {
                running.stop(StopReason::OwnerReleased, &self.authority);
                running.close_receiver(&self.authority, &self.reaper);
            }
        }
        // JoinHandles detach, never abort. Each task still owns its payment,
        // StopHandle and Reaper through actual next/finish completion.
    }
}
#[derive(Debug)]
pub(crate) struct BrowserStats {
    pub leases: usize,
    pub resident: usize,
    pub pinned: usize,
    pub negative: usize,
    pub receipts: usize,
    pub navigation_records: usize,
    pub running: usize,
    pub quarantined: usize,
    pub resources: LiveResources,
}
