//! Production Host discovery, composed by HD-6. The HD-7 candidate admits only
//! activated visible/expanded calibration under the same original Host budget.
//! One actor owns one Slice's configuration, vault hold, AS/TGS and NN.
//! The process table retains the sole join owner even when a caller disappears.
use super::*;
use crate::connection_registry::ConnectionAuthority;
use crate::connection_registry::hdfs_access::{
    ControlArc, HdfsAccessFailure, HdfsAcquisitionKind, HdfsCancelHandle, HdfsCheckOperation,
    HdfsDiscoveryBegin, HdfsFailureClass, HdfsKdcBudgetSnapshot, HdfsKdcRefusal,
    supervisor::process::{HdfsHostRuntime, boxed_cell_layout},
};
use crate::connection_registry::hdfs_access::{
    HdfsAcquisitionAdmission, HdfsDiscoveryLimit, HdfsKdcBudgetWatch,
};
use crate::hdfs_account as ledger;
use prisena_hdfs_contract::HdfsMountedRootV1;
use prisena_hdfs_nn::{Directory, Failure as LeafFailure, ScopeId, ServerCursor};
use std::alloc::Layout;
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;
use std::task::{Context, Poll, Waker};
use std::time::Instant;
use tokio::task::JoinHandle;

type LeafDirectory = Directory<ledger::Permit>;
type LeafCursor = ServerCursor<ledger::Permit>;
type NativeListing = leaf_pages::LeafListing<ledger::Permit>;
type ActorResult = Result<(), HdfsAccessFailure>;

/// Native registry adapter. HD-6 can implement this on its existing registry
/// handle; neither method holds a registry lock during IO or opens a sheet.
pub(crate) trait DiscoveryAuthority: Send + Sync + 'static {
    fn budget(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
    ) -> Result<HdfsKdcBudgetSnapshot, HdfsAccessFailure>;
    fn validate_configuration(&self, _binding: &BindingRevision) -> Result<(), HdfsAccessFailure> {
        Ok(())
    }
    /// Private native acquisition synchronization, separate from budget debit.
    /// Pure scheduling doubles can omit it; every real acquisition also checks
    /// the same gate inside hdfs_access before its vault read.
    fn reserve_acquisition(
        &self,
        _binding: &BindingRevision,
        _kind: HdfsAcquisitionKind,
        _deadline: Instant,
    ) -> Result<Option<HdfsAcquisitionAdmission>, HdfsAccessFailure> {
        Ok(None)
    }
    fn begin(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
        account: ledger::OperationAccount,
        admission: Option<HdfsAcquisitionAdmission>,
    ) -> Result<HdfsDiscoveryBegin, HdfsAccessFailure>;
}
impl DiscoveryAuthority for Mutex<ConnectionAuthority> {
    fn budget(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
    ) -> Result<HdfsKdcBudgetSnapshot, HdfsAccessFailure> {
        self.lock()
            .map_err(|_| HdfsAccessFailure::Authority)?
            .hdfs_kdc_budget(&binding.connection, &binding.revision, kind)
    }
    fn validate_configuration(&self, binding: &BindingRevision) -> Result<(), HdfsAccessFailure> {
        self.lock()
            .map_err(|_| HdfsAccessFailure::Authority)?
            .validate_hdfs_discovery_configuration(
                &binding.connection,
                &binding.revision,
                &binding.binding,
            )
    }
    fn reserve_acquisition(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
        deadline: Instant,
    ) -> Result<Option<HdfsAcquisitionAdmission>, HdfsAccessFailure> {
        self.lock()
            .map_err(|_| HdfsAccessFailure::Authority)?
            .reserve_hdfs_acquisition(&binding.connection, &binding.revision, kind, deadline)
            .map(Some)
    }
    fn begin(
        &self,
        binding: &BindingRevision,
        kind: HdfsAcquisitionKind,
        account: ledger::OperationAccount,
        admission: Option<HdfsAcquisitionAdmission>,
    ) -> Result<HdfsDiscoveryBegin, HdfsAccessFailure> {
        let result = self
            .lock()
            .map_err(|_| HdfsAccessFailure::Authority)?
            .begin_hdfs_discovery(
                &binding.connection,
                &binding.revision,
                &binding.binding,
                kind,
                account.clone(),
                admission,
            );
        HdfsDiscoveryBegin::new(async move { result }, &account)
    }
}

pub(crate) fn acquisition_kind(class: BrowserInterest) -> HdfsAcquisitionKind {
    match class {
        BrowserInterest::ForegroundDirect => HdfsAcquisitionKind::ForegroundDirect,
        BrowserInterest::ExpandedDirectory => HdfsAcquisitionKind::AutomaticExpanded,
        _ => HdfsAcquisitionKind::AutomaticVisible,
    }
}

pub(crate) fn access_failure(error: HdfsAccessFailure) -> BrowserFailure {
    use HdfsAccessFailure as A;
    match error {
        A::UnsupportedPath | A::DnsNotImplemented => failure(BrowserErrorCode::UnsupportedPath),
        A::Protocol => failure(BrowserErrorCode::Protocol),
        A::DiscoveryLimit(HdfsDiscoveryLimit::Requests) => limited(BrowserLimitReason::Requests),
        A::DiscoveryLimit(HdfsDiscoveryLimit::Bytes) => limited(BrowserLimitReason::Bytes),
        A::NameNode(error) => policy::nn_failure(error),
        A::KdcBudget(HdfsKdcRefusal::AuthPaused) => failure(BrowserErrorCode::Unauthorized),
        A::KdcBudget(HdfsKdcRefusal::Clock) => failure(BrowserErrorCode::Protocol),
        A::KdcBudget(HdfsKdcRefusal::Backoff) => failure(BrowserErrorCode::EndpointUnavailable),
        A::KdcBudget(_) => limited(BrowserLimitReason::Authorization),
        A::Credential(availability) => failure(match availability {
            crate::connection_registry::ConnectionAvailability::Revoked => {
                BrowserErrorCode::Revoked
            }
            crate::connection_registry::ConnectionAvailability::Expired => {
                BrowserErrorCode::Expired
            }
            _ => BrowserErrorCode::CredentialUnavailable,
        }),
        A::Canceled => failure(BrowserErrorCode::Cancelled),
        A::Revoked | A::Authority => failure(BrowserErrorCode::Revoked),
        A::Deadline => failure(BrowserErrorCode::OperationExpired),
        A::Funding => limited(BrowserLimitReason::ResourceCapacity),
        A::Clock | A::Entropy | A::TaskFailed => failure(BrowserErrorCode::Protocol),
        A::Kdc(crate::connection_registry::hdfs_access::HdfsKdcFailure::ClockSkew) => {
            failure(BrowserErrorCode::Protocol)
        }
        A::Authentication(prisena_hdfs_auth::AuthFailure::Provider(
            krb5::host::HostFailure::Deadline,
        )) => failure(BrowserErrorCode::OperationExpired),
        A::Authentication(prisena_hdfs_auth::AuthFailure::Provider(
            krb5::host::HostFailure::Clock,
        )) => failure(BrowserErrorCode::Protocol),
        A::Kdc(_) | A::Authentication(_) => failure(match error.class() {
            HdfsFailureClass::Authentication => BrowserErrorCode::Unauthorized,
            HdfsFailureClass::Network => BrowserErrorCode::EndpointUnavailable,
            HdfsFailureClass::CredentialUnavailable => BrowserErrorCode::CredentialUnavailable,
            HdfsFailureClass::Limit => return limited(BrowserLimitReason::ResourceCapacity),
            HdfsFailureClass::EnvironmentPolicy | HdfsFailureClass::Source => {
                BrowserErrorCode::UnsupportedPath
            }
            HdfsFailureClass::Protection => BrowserErrorCode::TrustChanged,
            HdfsFailureClass::Canceled => BrowserErrorCode::Cancelled,
            HdfsFailureClass::Revoked => BrowserErrorCode::Revoked,
            HdfsFailureClass::Permission => BrowserErrorCode::PermissionDenied,
            HdfsFailureClass::Internal => BrowserErrorCode::Protocol,
        }),
    }
}
fn budget_failure(error: ledger::BudgetFailure, waiting: bool) -> BrowserFailure {
    match error {
        ledger::BudgetFailure::Deadline => {
            if waiting {
                limited(BrowserLimitReason::Deadline)
            } else {
                failure(BrowserErrorCode::OperationExpired)
            }
        }
        ledger::BudgetFailure::Closed => failure(BrowserErrorCode::Cancelled),
        ledger::BudgetFailure::InvalidClaim
        | ledger::BudgetFailure::Limit
        | ledger::BudgetFailure::Accounting => limited(BrowserLimitReason::ResourceCapacity),
    }
}

pub(crate) fn budget_preflight(snapshot: HdfsKdcBudgetSnapshot) -> Result<(), BrowserFailure> {
    match snapshot.refusal {
        // reserve waits to this exact Host snapshot's retry time BEFORE the
        // Slice starts. It does not invent a fresh 60-second retry window.
        Some(HdfsKdcRefusal::RateLimited) if snapshot.waits_for_acquisition() => Ok(()),
        Some(refusal) => Err(access_failure(HdfsAccessFailure::KdcBudget(refusal))),
        None => Ok(()),
    }
}

pub(crate) struct NativeRuntime {
    clock: Arc<dyn BrowserClock>,
    registry: Arc<dyn DiscoveryAuthority>,
    binding: BindingRevision,
    directory: DirectoryBinding,
    root: HdfsMountedRootV1,
    scope: ScopeId,
    root_account: ledger::RootAccount,
    root_directory_state: SharedDirectoryState,
    host: tokio::runtime::Handle,
    _payment: ledger::RootReservation,
    // Native application authority backing drops before this payment.
    _registry_payment: Option<ledger::RootReservation>,
}
impl NativeRuntime {
    pub(crate) fn new(
        clock: Arc<dyn BrowserClock>,
        registry: Arc<dyn DiscoveryAuthority>,
        binding: BindingRevision,
        directory: DirectoryBinding,
        scope: ScopeId,
        host: &HdfsHostRuntime,
    ) -> Result<Self, HdfsAccessFailure> {
        let account = ledger::HdfsAggregate::global()
            .begin_root()
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Self::with_root_account(
            clock,
            registry,
            binding,
            directory,
            scope,
            host.handle().clone(),
            account,
            None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn for_application(
        clock: Arc<dyn BrowserClock>,
        registry: Arc<dyn DiscoveryAuthority>,
        binding: BindingRevision,
        directory: DirectoryBinding,
        scope: ScopeId,
        host: crate::connection_registry::HdfsDiscoveryRuntime,
        root_account: ledger::RootAccount,
        registry_payment: ledger::RootReservation,
    ) -> Result<Self, HdfsAccessFailure> {
        Self::with_root_account(
            clock,
            registry,
            binding,
            directory,
            scope,
            host.host,
            root_account,
            Some(registry_payment),
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn with_root_account(
        clock: Arc<dyn BrowserClock>,
        registry: Arc<dyn DiscoveryAuthority>,
        binding: BindingRevision,
        directory: DirectoryBinding,
        scope: ScopeId,
        host: tokio::runtime::Handle,
        root_account: ledger::RootAccount,
        registry_payment: Option<ledger::RootReservation>,
    ) -> Result<Self, HdfsAccessFailure> {
        if scope.root_generation == 0 || scope.authorization_nonce == [0; 16] {
            return Err(HdfsAccessFailure::Authority);
        }
        registry.validate_configuration(&binding)?;
        let strings = binding.connection.len()
            + binding.revision.len()
            + binding.binding.len()
            + binding.endpoint.len()
            + directory.locator.len() * 2
            + directory.root.0.len();
        let payment = root_account
            .reserve_owned(
                std::mem::size_of::<Self>()
                    + std::mem::size_of::<HdfsDriver<Self>>()
                    + std::mem::size_of::<BindingBudget>()
                    + strings * 2
                    + 8 * std::mem::size_of::<usize>()
                    + native_mutex_backing() * 4,
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let root = HdfsMountedRootV1::new(
            std::str::from_utf8(&directory.locator)
                .map_err(|_| HdfsAccessFailure::UnsupportedPath)?,
        )
        .map_err(|_| HdfsAccessFailure::UnsupportedPath)?;
        let state_payment = root_account
            .reserve_owned(
                std::mem::size_of::<DirectoryStateOwner>()
                    + 2 * std::mem::size_of::<usize>()
                    + native_mutex_backing(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let root_directory_state = DirectoryStateOwner::shared(Some(Box::new(state_payment)));
        task_table()?;
        Ok(Self {
            clock,
            registry,
            binding,
            directory,
            root,
            scope,
            root_account,
            root_directory_state,
            host,
            _payment: payment,
            _registry_payment: registry_payment,
        })
    }
    fn instant(&self, tick: Tick) -> Result<Instant, BrowserFailure> {
        let base = Instant::now();
        let remaining = tick
            .0
            .checked_sub(self.now().0)
            .ok_or_else(|| limited(BrowserLimitReason::Deadline))?;
        base.checked_add(Duration::from_millis(remaining))
            .ok_or_else(|| limited(BrowserLimitReason::Deadline))
    }
    fn tick(&self, instant: Instant) -> Result<Tick, BrowserFailure> {
        let base = self.now();
        let remaining = instant.saturating_duration_since(Instant::now());
        add(base, remaining)
    }
    fn validate(&self, request: &PreparationRequest) -> Result<(), BrowserFailure> {
        if !policy::supported_class(request.scheduling_class) {
            return Err(limited(BrowserLimitReason::Authorization));
        }
        if automatic(request.scheduling_class)
            && request.native_retry_origin != PreparationRetryOrigin::None
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        if request.binding.as_ref() != Some(&self.binding)
            || request.directory.owner != self.directory.owner
            || request.directory.root != self.directory.root
            || request.directory.mount_epoch != self.directory.mount_epoch
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        let path = HdfsAbsolutePath::new(
            std::str::from_utf8(&request.directory.locator)
                .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?,
        )
        .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?;
        if !self.root.absolute_path().contains(&path) {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        Ok(())
    }
}
impl BrowserClock for NativeRuntime {
    fn now(&self) -> Tick {
        self.clock.now()
    }
}

pub(crate) struct NativeAccount {
    original: ledger::OperationAccount,
    recorded: Mutex<WorkCost>,
    channel: Mutex<Option<Arc<ledger::NnChannelReservation>>>,
    admission: Mutex<Option<HdfsAcquisitionAdmission>>,
    started_at: Tick,
    started_instant: Instant,
    projections: ControlArc<ProjectionState>,
    _payment: ledger::Permit,
}
struct ProjectionState {
    bytes: AtomicU64,
    _payment: ledger::Permit,
}
#[cfg(test)]
impl NativeAccount {
    pub(crate) fn original_account_for_test(&self) -> ledger::OperationAccount {
        self.original.clone()
    }
}
fn resources(live: ledger::Live) -> LiveResources {
    LiveResources {
        bytes: live.bytes as u64,
        sockets: live.nn_channels as u32,
        file_descriptors: live.nn_channels as u32,
        tasks: live.tasks as u32,
        permits: live.queued_operations as u32,
    }
}
impl RetainedOwnership for ledger::RootReservation {
    fn live_resources(&self) -> LiveResources {
        resources(self.claim())
    }
}
struct Projection {
    payment: ledger::Permit,
    tracked: ControlArc<ProjectionState>,
}
impl RetainedOwnership for Projection {
    fn live_resources(&self) -> LiveResources {
        resources(self.payment.claim())
    }
}
impl Drop for Projection {
    fn drop(&mut self) {
        let bytes = self.payment.claim().bytes as u64;
        if self
            .tracked
            .bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |held| {
                held.checked_sub(bytes)
            })
            .is_err()
        {
            // Preserve an unresolved obligation instead of manufacturing zero.
            self.tracked.bytes.store(u64::MAX, Ordering::Release);
        }
    }
}
impl RetainedOwnership for NativeAccount {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.projections.bytes.load(Ordering::Acquire),
            ..LiveResources::default()
        }
    }
}
impl DiscoveryAccount for NativeAccount {
    type ControlPayment = ledger::Permit;
    fn reserve_control(&self, bytes: usize) -> Result<Self::ControlPayment, BrowserFailure> {
        self.original
            .reserve_owned(bytes)
            .map_err(|error| budget_failure(error, false))
    }
    fn cost(&self) -> WorkCost {
        let mut cost = *self.recorded.lock().unwrap_or_else(|p| p.into_inner());
        let snapshot = self.original.snapshot();
        let spent = snapshot.spent;
        cost.authentications = spent.kdc_acquisitions;
        cost.physical_attempts = cost
            .physical_attempts
            .saturating_add(u64::from(snapshot.assigned.physical_attempts));
        cost.source_bytes = spent
            .kdc_sent
            .saturating_add(spent.kdc_received)
            .saturating_add(spent.nn_sent)
            .saturating_add(spent.nn_received);
        cost.decoded_bytes = spent.nn_logical_delivered;
        cost.entries = cost.entries.max(spent.inspected_entries);
        cost
    }
    fn record(&self, delta: WorkCost) {
        let mut cost = self.recorded.lock().unwrap_or_else(|p| p.into_inner());
        macro_rules! add_cost { ($($field:ident),+) => {$(
            cost.$field = cost.$field.saturating_add(delta.$field);
        )+}; }
        // Source bytes/decoded/inspection come from real KDC/NN callbacks;
        // Driver dispatch counts and UI delivery never add them a second time.
        add_cost!(
            authentications,
            logical_requests,
            physical_attempts,
            retries,
            read_ahead,
            late_bytes,
            entries,
            cleanup_calls,
            cleanup_bytes
        );
    }
    fn reserve_projection(
        &self,
        bytes: usize,
    ) -> Result<Box<dyn RetainedOwnership>, BrowserFailure> {
        if Instant::now() >= self.original.deadline() {
            return Err(failure(BrowserErrorCode::OperationExpired));
        }
        let payment = self
            .original
            .reserve_discovery_projection(
                bytes
                    .checked_add(std::mem::size_of::<Projection>())
                    .ok_or_else(|| limited(BrowserLimitReason::ResourceCapacity))?,
            )
            .map_err(|error| budget_failure(error, false))?;
        self.projections
            .bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |held| {
                held.checked_add(payment.claim().bytes as u64)
            })
            .map_err(|_| limited(BrowserLimitReason::ResourceCapacity))?;
        Ok(Box::new(Projection {
            payment,
            tracked: self.projections.clone(),
        }))
    }
}
struct AccountHold(Arc<NativeAccount>);
impl RetainedOwnership for AccountHold {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            permits: u32::from(
                self.0
                    .channel
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_some(),
            ),
            ..LiveResources::default()
        }
    }
}

impl Runtime for NativeRuntime {
    type Account = NativeAccount;
    type Nn = NativeNameNode;
    fn uses_host_kdc_budget(&self) -> bool {
        true
    }
    fn started_at(&self, account: &NativeAccount) -> Option<Tick> {
        Some(account.started_at)
    }
    fn root_directory_state(&self) -> Option<SharedDirectoryState> {
        Some(self.root_directory_state.clone())
    }
    fn reserve_directory_state(
        &self,
        _account: &NativeAccount,
        bytes: usize,
    ) -> Result<Box<dyn RetainedOwnership>, BrowserFailure> {
        self.root_account
            .reserve_owned(bytes)
            .map(|payment| Box::new(payment) as Box<dyn RetainedOwnership>)
            .map_err(|error| budget_failure(error, false))
    }
    fn hdfs_kdc_budget(
        &self,
        class: BrowserInterest,
    ) -> Result<Option<HdfsKdcBudgetSnapshot>, BrowserFailure> {
        if !policy::supported_class(class) {
            return Err(limited(BrowserLimitReason::Authorization));
        }
        reap_tasks();
        self.registry
            .budget(&self.binding, acquisition_kind(class))
            .map(Some)
            .map_err(access_failure)
    }
    async fn reserve(
        &self,
        request: &PreparationRequest,
        stop: &HdfsStop,
    ) -> PreparationResult<Reservation<NativeAccount>> {
        let run = async {
            self.validate(request)?;
            reap_tasks();
            let reservation_deadline = self.instant(request.reservation_deadline)?;
            let admission = loop {
                let watch = HdfsKdcBudgetWatch::capture();
                if Instant::now() >= reservation_deadline {
                    return Err(limited(BrowserLimitReason::Deadline));
                }
                let kind = acquisition_kind(request.scheduling_class);
                let snapshot = self
                    .registry
                    .budget(&self.binding, kind)
                    .map_err(access_failure)?;
                let admitted = if snapshot.refusal.is_none() {
                    self.registry
                        .reserve_acquisition(&self.binding, kind, reservation_deadline)
                } else {
                    Err(HdfsAccessFailure::KdcBudget(
                        snapshot.refusal.unwrap_or(HdfsKdcRefusal::Clock),
                    ))
                };
                match admitted {
                    Ok(admission) => break admission,
                    Err(HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::RateLimited)) => {
                        if snapshot.refusal.is_some() && !snapshot.waits_for_acquisition() {
                            return Err(limited(BrowserLimitReason::Authorization));
                        }
                        let until = snapshot
                            .retry_at
                            .filter(|at| *at > Instant::now())
                            .unwrap_or(reservation_deadline)
                            .min(reservation_deadline);
                        tokio::select! {
                            _ = watch.changed() => {},
                            _ = tokio::time::sleep_until(until.into()) => {},
                        }
                    }
                    Err(error) => return Err(access_failure(error)),
                }
            };
            reap_tasks();
            let class = if automatic(request.scheduling_class) {
                ledger::NnChannelClass::Background
            } else {
                ledger::NnChannelClass::Foreground
            };
            let channel = ledger::HdfsAggregate::global()
                .reserve_nn_channel(class, reservation_deadline)
                .await
                .map_err(|error| match error {
                    ledger::BudgetFailure::Deadline => limited(BrowserLimitReason::Deadline),
                    _ => limited(BrowserLimitReason::ResourceCapacity),
                })?;
            // The wall clock begins only AFTER the channel wait.
            let started_instant = Instant::now();
            let started_at = self.now();
            let deadline = started_instant
                .checked_add(request.limits.wall.min(HDFS_DISCOVERY_CEILINGS.wall))
                .ok_or_else(|| limited(BrowserLimitReason::Deadline))?;
            let original = ledger::HdfsAggregate::global()
                .begin_discovery_operation(&self.root_account, deadline)
                .map_err(|_| limited(BrowserLimitReason::ResourceCapacity))?;
            let payment = original
                .reserve_owned(
                    std::mem::size_of::<NativeAccount>()
                        + std::mem::size_of::<ledger::NnChannelReservation>()
                        + 4 * std::mem::size_of::<usize>()
                        + native_mutex_backing() * 2
                        // Native request/Grant clones are paid before prepare
                        // constructs them. This is a Layout/copy quote, no cap.
                        + std::mem::size_of::<HdfsGrant<Self>>()
                        + 2 * std::mem::size_of::<PreparationRequest>()
                        + 3 * (request.directory.locator.len() + request.directory.root.0.len()
                            + self.binding.connection.len() + self.binding.revision.len()
                            + self.binding.binding.len() + self.binding.endpoint.len()),
                )
                .map_err(|_| limited(BrowserLimitReason::ResourceCapacity))?;
            let account = Arc::new(NativeAccount {
                projections: ControlArc::new(ProjectionState {
                    bytes: AtomicU64::new(0),
                    _payment: original
                        .reserve_owned(
                            std::mem::size_of::<ProjectionState>()
                                + 2 * std::mem::size_of::<usize>(),
                        )
                        .map_err(|_| limited(BrowserLimitReason::ResourceCapacity))?,
                }),
                original,
                recorded: Mutex::default(),
                channel: Mutex::new(Some(Arc::new(channel))),
                admission: Mutex::new(admission),
                started_at,
                started_instant,
                _payment: payment,
            });
            Ok(Reservation {
                ownership: Box::new(AccountHold(Arc::clone(&account))),
                account,
            })
        };
        tokio::select! {
            biased;
            _ = stop.changed() => Err(preparation_failure(request, failure(BrowserErrorCode::Cancelled), WorkCost::default(), None)),
            result = run => result.map_err(|error| preparation_failure(request, error, WorkCost::default(), None)),
        }
    }
    async fn acquire(
        &self,
        request: &PreparationRequest,
        deadline: Tick,
        connect_timeout: Duration,
        account: &Arc<NativeAccount>,
        stop: &HdfsStop,
    ) -> Result<Acquired<NativeNameNode>, AcquisitionFailure> {
        let acquire = async {
            self.validate(request).map_err(|error| {
                if error.code == BrowserErrorCode::UnsupportedPath {
                    HdfsAccessFailure::UnsupportedPath
                } else {
                    HdfsAccessFailure::Revoked
                }
            })?;
            if request.limits.logical_requests <= account.cost().logical_requests
                || request
                    .limits
                    .physical_attempts
                    .saturating_sub(account.cost().physical_attempts)
                    < 4
            {
                return Err(HdfsAccessFailure::DiscoveryLimit(
                    HdfsDiscoveryLimit::Requests,
                ));
            }
            // Two minimum KDC exchanges and an NN byte share must be possible
            // before vault IO. Existing KDC request/reply framing funds the real
            // shape later; no new byte allowance is minted here.
            if request.limits.source_bytes
                <= crate::connection_registry::hdfs_access::MIN_DISCOVERY_STREAM
            {
                return Err(HdfsAccessFailure::DiscoveryLimit(HdfsDiscoveryLimit::Bytes));
            }
            if stop.is_stopped() {
                return Err(HdfsAccessFailure::Canceled);
            }
            let admission = account
                .admission
                .lock()
                .map_err(|_| HdfsAccessFailure::Funding)?
                .take();
            let beginning = self.registry.begin(
                &self.binding,
                acquisition_kind(request.scheduling_class),
                account.original.clone(),
                admission,
            )?;
            // Only registry admission is awaited here, never vault or network
            // IO. Dropping this wait on stop/deadline cannot detach native work.
            let operation = tokio::select! {
                biased;
                _ = stop.changed() => return Err(HdfsAccessFailure::Canceled),
                result = tokio::time::timeout_at(account.original.deadline().into(), beginning) =>
                    result.map_err(|_| HdfsAccessFailure::Deadline)??,
            };
            if stop.is_stopped() {
                return Err(HdfsAccessFailure::Canceled);
            }
            let channel = account
                .channel
                .lock()
                .map_err(|_| HdfsAccessFailure::Funding)?
                .take()
                .ok_or(HdfsAccessFailure::Authority)?;
            let limits = DiscoveryLimits {
                calls: u32::try_from(
                    request
                        .limits
                        .logical_requests
                        .saturating_sub(account.cost().logical_requests),
                )
                .unwrap_or(u32::MAX),
                attempts: u32::try_from(
                    request
                        .limits
                        .physical_attempts
                        .saturating_sub(account.cost().physical_attempts),
                )
                .unwrap_or(u32::MAX),
                stream_bytes: request.limits.source_bytes,
                entries: u32::try_from(request.limits.entries).unwrap_or(u32::MAX),
                connect: connect_timeout,
            };
            let tick_deadline = account
                .started_instant
                .checked_add(Duration::from_millis(
                    deadline
                        .0
                        .checked_sub(account.started_at.0)
                        .ok_or(HdfsAccessFailure::Deadline)?,
                ))
                .ok_or(HdfsAccessFailure::Deadline)?
                .min(account.original.deadline());
            launch(
                &self.host,
                operation,
                Arc::clone(account),
                channel,
                self.root.clone(),
                self.scope,
                limits,
                tick_deadline,
                Arc::clone(&self.clock),
            )
        };
        let mut nn = acquire.await.map_err(|error| AcquisitionFailure {
            error: AcquisitionError::Host(error),
            retained: None,
        })?;
        let ready = nn.receive(stop).await;
        match ready {
            Ok(Reply::Ready(Ok(expires))) => {
                static NEXT: AtomicU64 = AtomicU64::new(0);
                let generation = NEXT
                    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                        old.checked_add(1)
                    })
                    .ok()
                    .and_then(|id| {
                        self.tick(expires).ok().map(|expires| Generation {
                            id: GenerationId(id + 1),
                            expires: Some(expires),
                        })
                    });
                if let Some(generation) = generation {
                    return Ok(Acquired { nn, generation });
                }
                let retained = nn.close().map(|owner| Box::new(owner) as _);
                Err(AcquisitionFailure {
                    error: AcquisitionError::Host(HdfsAccessFailure::Clock),
                    retained,
                })
            }
            result => {
                let error = match result {
                    Ok(Reply::Ready(Err(error))) | Err(error) => error,
                    _ => HdfsAccessFailure::Authority,
                };
                let retained = nn.close().map(|owner| Box::new(owner) as _);
                Err(AcquisitionFailure {
                    error: AcquisitionError::Host(error),
                    retained,
                })
            }
        }
    }
}

pub(crate) struct DiscoveryLimits {
    pub calls: u32,
    pub attempts: u32,
    pub stream_bytes: u64,
    pub entries: u32,
    pub connect: Duration,
}
/// Protocol-owned values remain move-only across the bounded actor exchange.
/// Only the unit tests select a protocol other than the admitted NN leaf.
pub(crate) trait DiscoveryProtocol: Send + Sync + 'static {
    type Directory: Send;
    type Cursor: Send;
    type Listing: Send;
}
pub(crate) struct NativeProtocol;
impl DiscoveryProtocol for NativeProtocol {
    type Directory = LeafDirectory;
    type Cursor = LeafCursor;
    type Listing = NativeListing;
}
// Both largest native variants are paid inline in the measured owner Layout.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Command<P: DiscoveryProtocol = NativeProtocol> {
    Open {
        path: HdfsAbsolutePath,
        deadline: Instant,
        _path_payment: ledger::Permit,
    },
    List {
        input: ListInput<P::Directory, P::Cursor>,
        deadline: Instant,
    },
}
#[allow(clippy::large_enum_variant)]
pub(crate) enum Reply<P: DiscoveryProtocol = NativeProtocol> {
    Ready(Result<Instant, HdfsAccessFailure>),
    Opened(prisena_hdfs_nn::Result<P::Directory>),
    Listed(prisena_hdfs_nn::Result<P::Listing>),
}
impl<P: DiscoveryProtocol> Reply<P> {
    pub(crate) fn failure(&self) -> Option<HdfsAccessFailure> {
        match self {
            Self::Ready(v) => v.as_ref().err().copied(),
            Self::Opened(v) => v.as_ref().err().copied().map(HdfsAccessFailure::NameNode),
            Self::Listed(v) => v.as_ref().err().copied().map(HdfsAccessFailure::NameNode),
        }
    }
}
struct ExchangeState<P: DiscoveryProtocol> {
    command: Option<Command<P>>,
    reply: Option<Reply<P>>,
    closed: bool,
    terminal: Option<HdfsAccessFailure>,
    in_flight: bool,
}
pub(crate) struct Exchange<P: DiscoveryProtocol = NativeProtocol> {
    state: Mutex<ExchangeState<P>>,
    changed: Notify,
}
impl<P: DiscoveryProtocol> Default for Exchange<P> {
    fn default() -> Self {
        Self {
            state: Mutex::new(ExchangeState {
                command: None,
                reply: None,
                closed: false,
                terminal: None,
                in_flight: false,
            }),
            changed: Notify::new(),
        }
    }
}
impl<P: DiscoveryProtocol> Exchange<P> {
    fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.closed = true;
        state.command = None;
        state.reply = None;
        drop(state);
        self.changed.notify_waiters();
    }
    pub(crate) fn send(&self, command: Command<P>) -> Result<(), HdfsAccessFailure> {
        let mut state = self.state.lock().map_err(|_| HdfsAccessFailure::Funding)?;
        if state.closed {
            return Err(HdfsAccessFailure::Canceled);
        }
        if let Some(error) = state.terminal {
            return Err(error);
        }
        if state.in_flight || state.command.is_some() || state.reply.is_some() {
            return Err(HdfsAccessFailure::Protocol);
        }
        state.command = Some(command);
        state.in_flight = true;
        drop(state);
        self.changed.notify_waiters();
        Ok(())
    }
    pub(crate) fn publish(&self, reply: Reply<P>) -> Result<(), HdfsAccessFailure> {
        let mut state = self.state.lock().map_err(|_| HdfsAccessFailure::Funding)?;
        if state.closed {
            return Err(HdfsAccessFailure::Canceled);
        }
        if state.reply.is_some() {
            return Err(HdfsAccessFailure::Authority);
        }
        state.reply = Some(reply);
        state.in_flight = false;
        drop(state);
        self.changed.notify_waiters();
        Ok(())
    }
    pub(crate) fn terminal(&self, result: ActorResult) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.terminal.get_or_insert(
            result
                .err()
                .unwrap_or(HdfsAccessFailure::NameNode(LeafFailure::Terminal)),
        );
        drop(state);
        self.changed.notify_waiters();
    }
    pub(crate) async fn command(&self) -> Option<Command<P>> {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                if state.closed {
                    return None;
                }
                if let Some(command) = state.command.take() {
                    return Some(command);
                }
            }
            changed.await;
        }
    }
    pub(crate) async fn receive(&self) -> Result<Reply<P>, HdfsAccessFailure> {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut state = self.state.lock().map_err(|_| HdfsAccessFailure::Funding)?;
                if let Some(reply) = state.reply.take() {
                    return Ok(reply);
                }
                if let Some(error) = state.terminal {
                    return Err(error);
                }
                if state.closed {
                    return Err(HdfsAccessFailure::Canceled);
                }
            }
            changed.await;
        }
    }
}

struct TaskState {
    join: Option<JoinHandle<ActorResult>>,
    outcome: Option<ActorResult>,
    payment: Option<ledger::Permit>,
    channel: Option<Arc<ledger::NnChannelReservation>>,
}
struct TaskOwner {
    state: Mutex<TaskState>,
    completed: Notify,
    cancel: HdfsCancelHandle,
    account: ledger::OperationAccount,
    exchange: ControlArc<Exchange>,
    _payment: ledger::Permit,
}
impl TaskOwner {
    fn stop(&self) {
        self.cancel.cancel();
        self.exchange.close();
    }
    fn poll_join(&self, context: &mut Context<'_>, finished_only: bool) -> Poll<()> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.outcome.is_some() {
            return Poll::Ready(());
        }
        let Some(join) = state.join.as_mut() else {
            return Poll::Pending;
        };
        if finished_only && !join.is_finished() {
            return Poll::Pending;
        }
        let result = match Pin::new(join).poll(context) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(result) => result.unwrap_or(Err(HdfsAccessFailure::TaskFailed)),
        };
        drop(state.join.take());
        state.outcome = Some(result);
        drop(state.channel.take());
        drop(state.payment.take());
        drop(state);
        self.completed.notify_waiters();
        Poll::Ready(())
    }
    fn joined(&self) -> bool {
        self.poll_join(&mut Context::from_waker(Waker::noop()), true)
            .is_ready()
    }
    async fn join(&self) {
        struct WakeOnDrop<'a>(&'a Notify);
        impl Drop for WakeOnDrop<'_> {
            fn drop(&mut self) {
                self.0.notify_waiters();
            }
        }
        // A canceled join waiter hands the polling position to surviving
        // waiters. Every waiter registers before touching the sole JoinHandle.
        let _handoff = WakeOnDrop(&self.completed);
        loop {
            let changed = self.completed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            poll_fn(|context| {
                if self.poll_join(context, false).is_ready() {
                    return Poll::Ready(());
                }
                changed.as_mut().poll(context)
            })
            .await;
            if self.joined() {
                return;
            }
        }
    }
}

// Existing aggregate queued-operation ceiling, not an extra task/queue budget.
// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
const TASK_SLOTS: usize = 32;
struct TaskTable {
    slots: Mutex<[Option<ControlArc<TaskOwner>>; TASK_SLOTS]>,
    _payment: ledger::PersistentReservation,
    closed: AtomicBool,
}
fn task_table() -> Result<&'static TaskTable, HdfsAccessFailure> {
    static TABLE: OnceLock<TaskTable> = OnceLock::new();
    if let Some(table) = TABLE.get() {
        return Ok(table);
    }
    // Prepay both static controls and native mutex backings before the first
    // lock can initialize its Darwin backing. Losing initializers retire only
    // their unused debit; the winning static owner stays process-paid.
    static INIT: Mutex<()> = Mutex::new(());
    let layout = Layout::from_size_align(
        std::mem::size_of::<OnceLock<TaskTable>>()
            + std::mem::size_of::<Mutex<()>>()
            + native_mutex_backing() * 2,
        8,
    )
    .map_err(|_| HdfsAccessFailure::Funding)?;
    let mut payment = ledger::HdfsAggregate::global()
        .reserve_persistent_owned(layout)
        .map_err(|_| HdfsAccessFailure::Funding)?;
    let _init = INIT.lock().map_err(|_| HdfsAccessFailure::Funding)?;
    if let Some(table) = TABLE.get() {
        payment.retired_after_owned_drop();
        return Ok(table);
    }
    let table = TaskTable {
        slots: Mutex::new(std::array::from_fn(|_| None)),
        _payment: payment,
        closed: AtomicBool::new(false),
    };
    TABLE.set(table).map_err(|_| HdfsAccessFailure::Funding)?;
    TABLE.get().ok_or(HdfsAccessFailure::Funding)
}
fn reap_tasks() {
    if let Ok(table) = task_table() {
        let mut slots = table.slots.lock().unwrap_or_else(|p| p.into_inner());
        for slot in slots.iter_mut() {
            if slot.as_ref().is_some_and(|owner| owner.joined()) {
                *slot = None;
            }
        }
    }
}

/// HD-6 process shutdown must keep HdfsHostRuntime continuously driven while
/// awaiting this. Timeout retains the sole handles/owners; it proves no join.
/// Admission remains closed for the process, just like the Check supervisor.
pub(crate) async fn shutdown_discovery_until(deadline: Instant) -> Result<(), HdfsAccessFailure> {
    let table = task_table()?;
    table.closed.store(true, Ordering::Release);
    {
        // Cleanup retains the fixed existing owners even after a panic poisoned
        // this mutex. Admission is closed; recovering it grants no new access.
        let slots = table
            .slots
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        for owner in slots.iter().flatten() {
            owner.stop();
        }
    }
    loop {
        reap_tasks();
        let owner = table
            .slots
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .iter()
            .flatten()
            .next()
            .cloned();
        let Some(owner) = owner else {
            return Ok(());
        };
        tokio::time::timeout_at(deadline.into(), owner.join())
            .await
            .map_err(|_| HdfsAccessFailure::Deadline)?;
    }
}
fn native_mutex_backing() -> usize {
    if cfg!(target_vendor = "apple") {
        64 + 8 - 1
    } else {
        0
    }
}

async fn actor(
    mut operation: HdfsCheckOperation,
    exchange: ControlArc<Exchange>,
    root: HdfsMountedRootV1,
    scope: ScopeId,
    limits: DiscoveryLimits,
    channel: Arc<ledger::NnChannelReservation>,
) -> ActorResult {
    let result = crate::connection_registry::hdfs_access::supervisor::caught(
        operation.serve_discovery(&root, scope, limits, channel.clone(), &exchange),
    )
    .await;
    let result = result.and_then(|result| result);
    // No NN was constructed on this path. A blocked native vault producer is
    // still supervised/paid, but cannot pin a channel with no socket behind it.
    channel.release_unused();
    exchange.terminal(result);
    let drain = operation.drain_discovery().await;
    drop(operation);
    result.and(drain)
}
fn actor_future_layout<A, B, C, D, E, F, T>(_: fn(A, B, C, D, E, F) -> T) -> Layout {
    Layout::new::<T>()
}
#[allow(clippy::too_many_arguments)]
fn launch(
    host: &tokio::runtime::Handle,
    operation: HdfsCheckOperation,
    account: Arc<NativeAccount>,
    channel: Arc<ledger::NnChannelReservation>,
    root: HdfsMountedRootV1,
    scope: ScopeId,
    limits: DiscoveryLimits,
    deadline: Instant,
    clock: Arc<dyn BrowserClock>,
) -> Result<NativeNameNode, HdfsAccessFailure> {
    reap_tasks();
    let mut slots = task_table()?
        .slots
        .lock()
        .map_err(|_| HdfsAccessFailure::Funding)?;
    if task_table()?.closed.load(Ordering::Acquire) {
        return Err(HdfsAccessFailure::Canceled);
    }
    let slot = slots
        .iter_mut()
        .find(|slot| slot.is_none())
        .ok_or(HdfsAccessFailure::Funding)?;
    let cell = boxed_cell_layout()?;
    let payment = account
        .original
        .reserve_kerberos_task(actor_future_layout(actor).size() + cell.size())
        .map_err(|_| HdfsAccessFailure::Funding)?;
    let owner_payment = account
        .original
        .reserve_owned(
            std::mem::size_of::<TaskOwner>()
                + std::mem::size_of::<Exchange>()
                + 4 * std::mem::size_of::<usize>()
                + native_mutex_backing() * 4,
        )
        .map_err(|_| HdfsAccessFailure::Funding)?;
    let exchange = ControlArc::new(Exchange::default());
    let cancel = operation.cancel_handle();
    let future = actor(
        operation,
        exchange.clone(),
        root,
        scope,
        limits,
        Arc::clone(&channel),
    );
    let owner = ControlArc::new(TaskOwner {
        state: Mutex::new(TaskState {
            join: None,
            outcome: None,
            payment: Some(payment),
            channel: Some(channel),
        }),
        completed: Notify::new(),
        cancel,
        account: account.original.clone(),
        exchange,
        _payment: owner_payment,
    });
    // Install the sole join owner before the caller can drop its handle. The
    // dedicated closed Host runtime continuously drives this bounded actor.
    owner
        .state
        .lock()
        .map_err(|_| HdfsAccessFailure::Funding)?
        .join = Some(host.spawn(Box::pin(future)));
    *slot = Some(owner.clone());
    Ok(NativeNameNode {
        owner: Some(owner),
        account,
        deadline,
        clock,
    })
}

pub(crate) struct NativeNameNode {
    owner: Option<ControlArc<TaskOwner>>,
    account: Arc<NativeAccount>,
    deadline: Instant,
    clock: Arc<dyn BrowserClock>,
}
impl NativeNameNode {
    async fn receive(&mut self, stop: &HdfsStop) -> Result<Reply, HdfsAccessFailure> {
        let owner = self.owner.as_ref().ok_or(HdfsAccessFailure::Authority)?;
        tokio::select! {
            biased;
            _ = stop.changed() => { owner.stop(); Err(HdfsAccessFailure::Canceled) },
            reply = owner.exchange.receive() => reply,
        }
    }
    fn attempt(&self, attempt: Attempt) -> Result<Instant, NnError> {
        if attempt.remaining_attempts == 0 {
            return Err(NnError::Traversal(policy::TraversalLimit::Batches));
        }
        if attempt.remaining_socket_bytes == 0 {
            return Err(NnError::Traversal(policy::TraversalLimit::SourceBytes));
        }
        let remaining = attempt
            .deadline
            .0
            .checked_sub(self.account.started_at.0)
            .ok_or(NnError::Leaf(LeafFailure::Deadline))?;
        self.account
            .started_instant
            .checked_add(Duration::from_millis(remaining))
            .map(|deadline| deadline.min(self.deadline))
            .ok_or(NnError::Leaf(LeafFailure::Clock))
    }
}
impl Drop for NativeNameNode {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.stop();
        }
        // The process table retains the original join, payment and channel.
    }
}
impl NameNode for NativeNameNode {
    type Closing = ClosingNameNode;
    type Directory = LeafDirectory;
    type Listing = NativeListing;
    async fn open_directory(
        &mut self,
        path: &HdfsAbsolutePath,
        attempt: Attempt,
        stop: &HdfsStop,
    ) -> Result<Opened<LeafDirectory>, NnError> {
        let deadline = self.attempt(attempt)?;
        let owner = self
            .owner
            .as_ref()
            .ok_or(NnError::Leaf(LeafFailure::Terminal))?;
        let path_payment = self
            .account
            .original
            .reserve_owned(path.as_str().len())
            .map_err(|_| NnError::Leaf(LeafFailure::Funding))?;
        owner
            .exchange
            .send(Command::Open {
                path: path.clone(),
                deadline,
                _path_payment: path_payment,
            })
            .map_err(nn_access_error)?;
        match self.receive(stop).await.map_err(nn_access_error)? {
            Reply::Opened(result) => result
                .map(|directory| Opened {
                    file_id: directory.observed_file_id().and_then(NonZeroU64::new),
                    directory,
                })
                .map_err(NnError::Leaf),
            _ => Err(NnError::Leaf(LeafFailure::Protocol)),
        }
    }
    async fn list(
        &mut self,
        input: ListInput<LeafDirectory, LeafCursor>,
        attempt: Attempt,
        stop: &HdfsStop,
    ) -> Result<NativeListing, NnError> {
        let deadline = self.attempt(attempt)?;
        self.owner
            .as_ref()
            .ok_or(NnError::Leaf(LeafFailure::Terminal))?
            .exchange
            .send(Command::List { input, deadline })
            .map_err(nn_access_error)?;
        match self.receive(stop).await.map_err(nn_access_error)? {
            Reply::Listed(result) => result.map_err(NnError::Leaf),
            _ => Err(NnError::Leaf(LeafFailure::Protocol)),
        }
    }
    fn close(mut self) -> Option<ClosingNameNode> {
        let owner = self.owner.take()?;
        owner.stop();
        Some(ClosingNameNode {
            owner,
            clock: Arc::clone(&self.clock),
        })
    }
}
fn nn_access_error(error: HdfsAccessFailure) -> NnError {
    NnError::Leaf(match error {
        HdfsAccessFailure::NameNode(error) => error,
        HdfsAccessFailure::Canceled => LeafFailure::Canceled,
        HdfsAccessFailure::Revoked | HdfsAccessFailure::Authority => LeafFailure::Revoked,
        HdfsAccessFailure::Funding => LeafFailure::Funding,
        HdfsAccessFailure::Deadline => LeafFailure::Deadline,
        HdfsAccessFailure::UnsupportedPath => LeafFailure::UnsupportedPath,
        HdfsAccessFailure::Protocol => LeafFailure::Protocol,
        _ => LeafFailure::Protocol,
    })
}
pub(crate) struct ClosingNameNode {
    owner: ControlArc<TaskOwner>,
    clock: Arc<dyn BrowserClock>,
}
impl RetainedOwnership for ClosingNameNode {
    fn live_resources(&self) -> LiveResources {
        if self.owner.joined() {
            reap_tasks();
            return LiveResources::default();
        }
        let state = self.owner.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.outcome.is_some() {
            return LiveResources::default();
        }
        let mut live = resources(self.owner.account.snapshot().live);
        live.permits = u32::from(
            state
                .channel
                .as_ref()
                .is_some_and(|channel| channel.is_reserved()),
        );
        live.sockets = self.owner.account.snapshot().live.nn_channels as u32;
        live.file_descriptors = live.sockets;
        live
    }
}
impl RetiringNameNode for ClosingNameNode {
    async fn retire(self, allowance: CleanupAllowance) -> Retirement {
        self.owner.stop();
        let wait = Duration::from_millis(allowance.deadline.0.saturating_sub(self.clock.now().0));
        let waited_tasks = u32::from(allowance.tasks > 0 && !wait.is_zero());
        if waited_tasks > 0 {
            let _ = tokio::time::timeout(wait, self.owner.join()).await;
        }
        let joined = self.owner.joined();
        reap_tasks();
        Retirement {
            cost: WorkCost::default(),
            waited_tasks,
            remaining: (!joined).then(|| Box::new(self) as Box<dyn RetainedOwnership>),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
pub(crate) mod test_authority;
