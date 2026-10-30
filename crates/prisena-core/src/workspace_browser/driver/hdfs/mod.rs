//! WP-H1: native browser adapter over the admitted NN listing, mock-qualified
//! only. Stage E supplies the original Host acquisition/aggregate/transport
//! caller; there is deliberately no production Runtime implementation.
//!
//! Interim scheduling contract (CR pending): explicit means ForegroundDirect.
//! WP2/WP7 must derive it ONLY from an authorized native gesture command and
//! rate-limit foreground acquisition separately. A renderer interest value or
//! a retained ExpandedDirectory observation cannot grant that classification.
//! A user expansion gesture is explicit; later maintenance of the expanded
//! directory is automatic. The frozen BrowserInterest contract needs to name
//! this distinction; this Driver does not infer gestures from interest alone.

pub(crate) mod leaf_pages;
pub(crate) mod listing;
mod operation;
pub(crate) mod policy;
#[cfg(test)]
mod tests;

use std::future::Future;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prisena_hdfs_contract::HdfsAbsolutePath;
use tokio::sync::Notify;

use super::super::contract::*;
use super::super::wire::*;
use leaf_pages::Listing;
#[cfg(test)]
use policy::nn_failure;
pub(crate) use policy::{AcquisitionError, BindingBudget, NnError};
use policy::{add, automatic, clamp_limits, failure, limited, reachability_axis};

struct StopState {
    stopped: AtomicBool,
    changed: Notify,
}

#[derive(Clone)]
pub(crate) struct HdfsStop {
    operation: OperationId,
    state: Arc<StopState>,
}

impl HdfsStop {
    pub fn is_stopped(&self) -> bool {
        self.state.stopped.load(Ordering::Acquire)
    }
    pub async fn changed(&self) {
        loop {
            let notified = self.state.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_stopped() {
                return;
            }
            notified.await;
        }
    }
    fn same(&self, other: &Self) -> bool {
        self.operation == other.operation && Arc::ptr_eq(&self.state, &other.state)
    }
}

impl StopHandle for HdfsStop {
    fn request_stop(&self, _: StopReason) {
        self.state.stopped.store(true, Ordering::Release);
        self.state.changed.notify_waiters();
    }
}

/// A child of the SAME HDFS application aggregate, not extra Browser credit.
/// Implementations reserve projection copies before allocation and keep every
/// real KDC/NN stream byte (including errors/late work) in this original ledger.
/// The monitor outlives work and all paid aliases; Drop never refunds spending.
pub(crate) trait DiscoveryAccount: RetainedOwnership + 'static {
    fn cost(&self) -> WorkCost;
    fn record(&self, delta: WorkCost);
    fn reserve_projection(
        &self,
        bytes: usize,
    ) -> Result<Box<dyn RetainedOwnership>, BrowserFailure>;
}

pub(crate) struct Reservation<A> {
    pub account: Arc<A>,
    pub ownership: Box<dyn RetainedOwnership>,
}

pub(crate) struct Acquired<N> {
    pub nn: N,
    pub generation: Generation,
}

pub(crate) struct AcquisitionFailure {
    pub error: AcquisitionError,
    /// Only actual unjoined work, with all original owners. Idle credentials
    /// and reservations release synchronously before an error is returned.
    pub retained: Option<Box<dyn RetainedOwnership>>,
}

/// Stage E boundary. reserve uses a bounded pre-Slice wait; background holds
/// <=1 NN channel across Windows, never the last free channel, and yields to
/// Activation/preparation/Reader demand. All later queues/authentication and
/// connection work consume deadline. Reservation also prepays the bounded
/// preparation/request/Grant/control backing before constructing it; a Stage E
/// caller must qualify those layouts under the existing aggregate. No ambient
/// credential or automatic timer.
/// acquire polls stopped work to completion; it must not detach a login task.
///
/// Nn: 'static names the owned operation handle, not a 'static NnClient borrow.
/// Stage E can spawn one owned actor task holding configuration, Control and
/// Funding, then construct NnClient<'_, C, F> INSIDE that task. Bounded typed
/// commands move original Directory/ServerCursor values to it; replies return
/// LeafListing. The handle owns the task/credential payments and join handle.
/// Stop wakes the same Control; retire closes and joins, or returns that real
/// owner to quarantine. Do not leak owners, transmute lifetimes or detach tasks.
pub(crate) trait Runtime: BrowserClock {
    type Account: DiscoveryAccount;
    type Nn: NameNode + 'static;
    fn reserve(
        &self,
        request: &PreparationRequest,
        stop: &HdfsStop,
    ) -> impl Future<Output = PreparationResult<Reservation<Self::Account>>> + Send;
    fn acquire(
        &self,
        request: &PreparationRequest,
        deadline: Tick,
        connect_timeout: Duration,
        account: &Arc<Self::Account>,
        stop: &HdfsStop,
    ) -> impl Future<Output = Result<Acquired<Self::Nn>, AcquisitionFailure>> + Send;
}

/// Every call is one separately admitted physical attempt. No method can ask
/// for locations, tokens, a DN endpoint, an arbitrary RPC or a raw marker.
/// A Stage E implementation uses NnClient::open_directory (its existing basic
/// getFileInfo), list_first/continue_listing and LeafListing::from_batch.
/// Failed one-use cursors are never cloned/replayed; a failure ends this Slice.
pub(crate) trait NameNode: Send {
    type Directory: Send;
    type Listing: Listing;
    fn open_directory(
        &mut self,
        path: &HdfsAbsolutePath,
        attempt: Attempt,
        stop: &HdfsStop,
    ) -> impl Future<Output = Result<Opened<Self::Directory>, NnError>> + Send;
    fn list(
        &mut self,
        input: ListInput<Self::Directory, <Self::Listing as Listing>::Cursor>,
        attempt: Attempt,
        stop: &HdfsStop,
    ) -> impl Future<Output = Result<Self::Listing, NnError>> + Send;
    /// Close/join actual owned work. Return its owner if still unjoined;
    /// credentials and permits may not be released by a cleanup timer.
    fn retire(self) -> impl Future<Output = Option<Box<dyn RetainedOwnership>>> + Send;
}

pub(crate) struct Opened<D> {
    pub directory: D,
    pub file_id: Option<NonZeroU64>,
}

pub(crate) enum ListInput<D, C> {
    First(D),
    Continue(C),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Attempt {
    pub deadline: Tick,
    pub remaining_socket_bytes: u64,
    pub remaining_attempts: u64,
}

struct DirectoryState {
    limited: Option<BrowserFailure>,
    permission: Option<PermissionPause>,
    permission_epoch: Option<u64>,
}

impl Default for DirectoryState {
    fn default() -> Self {
        Self {
            limited: None,
            permission: None,
            permission_epoch: Some(0),
        }
    }
}

struct PermissionPause {
    failure: BrowserFailure,
    recheck_after: Option<Tick>,
}

impl PermissionPause {
    fn permits(&self, request: &PreparationRequest, now: Tick) -> bool {
        !automatic(request.scheduling_class)
            || (matches!(
                request.purpose,
                OperationPurpose::Reconcile | OperationPurpose::RequalifyLimitedScope
            ) && self.recheck_after.is_some_and(|next| now >= next))
    }
}

/// One directory binding. Bounded resident ownership belongs to the Browser;
/// this Driver retains no child index, discovery reference or credential cache.
pub(crate) struct HdfsDriver<R: Runtime> {
    runtime: Arc<R>,
    binding: Arc<BindingBudget>,
    directory: DirectoryBinding,
    capability: CapabilityEpoch,
    policy: PolicyEpoch,
    state: Arc<Mutex<DirectoryState>>,
}

pub(crate) struct HdfsGrant<R: Runtime> {
    nn: R::Nn,
    account: Arc<R::Account>,
    request: PreparationRequest,
    generation: Generation,
    recovery_epoch: Option<u64>,
    deadline: Tick,
    stop: HdfsStop,
}

impl<R: Runtime> HdfsDriver<R> {
    pub fn new(
        runtime: Arc<R>,
        binding: Arc<BindingBudget>,
        directory: DirectoryBinding,
        capability: CapabilityEpoch,
        policy: PolicyEpoch,
    ) -> Self {
        Self {
            runtime,
            binding,
            directory,
            capability,
            policy,
            state: Arc::default(),
        }
    }

    fn validate(
        &self,
        request: &PreparationRequest,
        stop: &HdfsStop,
    ) -> Result<(), BrowserFailure> {
        validate_hdfs_begin::<()>(
            &request.scope,
            &NamespaceWork::Enumerate(EnumerationStart::Beginning),
        )?;
        if request.directory != self.directory
            || request.owner != self.directory.owner
            || request.binding.as_ref() != Some(&self.binding.binding)
            || request.policy_epoch != self.policy
            || request.completion_rule != CompletionRule::HdfsGenerationClamped
            || request.acquisition != BrowserLeaseAcquisition::FreshPerOperation
            || request.id != stop.operation
            || matches!(
                request.purpose,
                OperationPurpose::Probe | OperationPurpose::Recognition
            )
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        HdfsAbsolutePath::new(
            std::str::from_utf8(&request.directory.locator)
                .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?,
        )
        .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?;
        if stop.is_stopped() {
            return Err(failure(BrowserErrorCode::Cancelled));
        }
        Ok(())
    }

    fn preflight(
        &self,
        request: &PreparationRequest,
        stop: &HdfsStop,
    ) -> Result<(), BrowserFailure> {
        self.validate(request, stop)?;
        self.binding
            .preflight(self.runtime.now(), request.scheduling_class)?;
        let state = self
            .state
            .lock()
            .map_err(|_| failure(BrowserErrorCode::Protocol))?;
        if let Some(pause) = &state.permission
            && !pause.permits(request, self.runtime.now())
        {
            return Err(pause.failure.clone());
        }
        // Limited directories do not spin through prefix-only scans. Only the
        // core's separately budgeted requalification may try again, including
        // an interval-admitted permission recheck of a limited directory.
        if request.purpose != OperationPurpose::RequalifyLimitedScope
            && let Some(error) = &state.limited
        {
            return Err(error.clone());
        }
        Ok(())
    }

    fn claim_permission_recheck(
        &self,
        request: &PreparationRequest,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure(BrowserErrorCode::Protocol))?;
        if let Some(pause) = &mut state.permission {
            if !pause.permits(request, now) {
                return Err(pause.failure.clone());
            }
            if automatic(request.scheduling_class) {
                pause.recheck_after = self.binding.permission_retry_after(now);
            }
        }
        Ok(())
    }
}

fn preparation_failure(
    request: &PreparationRequest,
    error: BrowserFailure,
    cost: WorkCost,
    retained: Option<Box<dyn RetainedOwnership>>,
) -> Box<PreparationFailure> {
    Box::new(PreparationFailure {
        directory_observation: None,
        operation: request.id,
        binding: request.binding.clone(),
        failure: error,
        cost,
        retained,
    })
}

struct Owners(Vec<Box<dyn RetainedOwnership>>);
impl RetainedOwnership for Owners {
    fn live_resources(&self) -> LiveResources {
        self.0
            .iter()
            .fold(LiveResources::default(), |mut sum, owner| {
                let live = owner.live_resources();
                sum.bytes = sum.bytes.saturating_add(live.bytes);
                sum.file_descriptors = sum.file_descriptors.saturating_add(live.file_descriptors);
                sum.sockets = sum.sockets.saturating_add(live.sockets);
                sum.tasks = sum.tasks.saturating_add(live.tasks);
                sum.permits = sum.permits.saturating_add(live.permits);
                sum
            })
    }
}

impl<R: Runtime> NamespaceDriver for HdfsDriver<R> {
    type Grant = HdfsGrant<R>;
    type Stop = HdfsStop;
    type Continuation = std::convert::Infallible;
    type Operation = operation::HdfsOperation<R>;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.source_traits(parent)?;
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: 255,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 128,
            },
        )
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        if directory != &self.directory {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        fn capability<T>(value: T) -> Capability<T> {
            Capability {
                value: Some(value),
                qualification: BrowserQualification {
                    reason: None,
                    client: BrowserQualificationState::Supported,
                    server: BrowserQualificationState::Unknown,
                    configuration: BrowserQualificationState::NotQualified,
                    application: BrowserQualificationState::NotQualified,
                },
            }
        }
        let traits = SourceTraits {
            epoch: self.capability,
            endpoint: EndpointKind::Hdfs,
            binding: Some(self.binding.binding.clone()),
            enumeration: capability(EnumerationMode::NameStartAfter),
            comparator: capability(BrowserComparator::JavaSignedBytes),
            // Current HDFS contract; complete design §§6.1/8.1 awaits owner revision.
            continuation: capability(CrossOperationContinuation::RestartOnly),
            positioning: capability(Positioning::ForwardOnly),
            consistency: capability(PageConsistency::Unknown),
            completion: capability(CompletionSignal::RemainingEntriesZero),
            probe: Capability {
                value: Some(ProbeSupport::RangeRelisting),
                qualification: BrowserQualification {
                    reason: None,
                    client: BrowserQualificationState::NotQualified,
                    server: BrowserQualificationState::Unknown,
                    configuration: BrowserQualificationState::NotQualified,
                    application: BrowserQualificationState::NotQualified,
                },
            },
            identity: capability(CrossOperationIdentity::HdfsFileId),
            lookup: capability(NameLookup::ByteExact),
            hints: capability(ChangeHints::None),
            containment: capability(NamespaceContainment::PathPrecheckOnly),
            metadata: capability(NaturalMetadata {
                size: true,
                modified: true,
                etag: false,
                native_identity: true,
            }),
            completion_rule: CompletionRule::HdfsGenerationClamped,
        };
        validate_hdfs_capabilities(&traits, BrowserRelocation::RestartTraversal)?;
        Ok(traits)
    }

    fn new_stop_handle(&self, operation: OperationId) -> HdfsStop {
        HdfsStop {
            operation,
            state: Arc::new(StopState {
                stopped: AtomicBool::new(false),
                changed: Notify::new(),
            }),
        }
    }

    async fn prepare(
        &self,
        mut request: PreparationRequest,
        stop: HdfsStop,
    ) -> PreparationResult<Prepared<Self::Grant>> {
        self.preflight(&request, &stop)
            .map_err(|error| preparation_failure(&request, error, WorkCost::default(), None))?;
        clamp_limits(&mut request.limits);
        request.cleanup.grace = request
            .cleanup
            .grace
            .min(HDFS_DISCOVERY_CEILINGS.cleanup_grace);
        if request.limits.physical_attempts == 0 || request.limits.source_bytes == 0 {
            return Err(preparation_failure(
                &request,
                limited(BrowserLimitReason::Requests),
                WorkCost::default(),
                None,
            ));
        }
        if self.runtime.now() >= request.reservation_deadline {
            return Err(preparation_failure(
                &request,
                limited(BrowserLimitReason::Deadline),
                WorkCost::default(),
                None,
            ));
        }
        let reservation = self.runtime.reserve(&request, &stop).await?;
        let account = reservation.account;
        let started_at = self.runtime.now();
        let checked = self.preflight(&request, &stop).and_then(|()| {
            if started_at >= request.reservation_deadline {
                return Err(limited(BrowserLimitReason::Deadline));
            }
            let deadline = add(started_at, request.limits.wall)?;
            if started_at >= deadline {
                return Err(limited(BrowserLimitReason::Deadline));
            }
            self.binding.admit(started_at, request.scheduling_class)?;
            self.claim_permission_recheck(&request, started_at)?;
            Ok((deadline, self.binding.recovery_epoch()?))
        });
        let (deadline, recovery_epoch) = match checked {
            Ok(ready) => ready,
            Err(error) => {
                drop(reservation.ownership);
                return Err(preparation_failure(&request, error, account.cost(), None));
            }
        };
        account.record(WorkCost {
            authentications: 1,
            ..WorkCost::default()
        });
        // The acquisition caller clamps each actual connect from its own
        // dispatch time to this operation deadline and the frozen Generation.
        let acquired = self
            .runtime
            .acquire(
                &request,
                deadline,
                request.limits.connect.min(HDFS_DISCOVERY_CEILINGS.connect),
                &account,
                &stop,
            )
            .await;
        let acquired = match acquired {
            Ok(acquired) => acquired,
            Err(error) => {
                // Late authentication rejection still pauses this Binding;
                // refusing publication must not erase that security outcome.
                self.binding
                    .failed(&error.error.browser(), self.runtime.now());
                let failure = if self.runtime.now() >= deadline {
                    failure(BrowserErrorCode::OperationExpired)
                } else if stop.is_stopped() {
                    failure(BrowserErrorCode::Cancelled)
                } else {
                    error.error.browser()
                };
                let retained = if let Some(owner) = error.retained {
                    Some(Box::new(Owners(vec![owner, reservation.ownership]))
                        as Box<dyn RetainedOwnership>)
                } else {
                    drop(reservation.ownership);
                    None
                };
                return Err(preparation_failure(
                    &request,
                    failure,
                    account.cost(),
                    retained,
                ));
            }
        };
        let now = self.runtime.now();
        let refusal = if stop.is_stopped() {
            Some(failure(BrowserErrorCode::Cancelled))
        } else if now >= deadline {
            Some(failure(BrowserErrorCode::OperationExpired))
        } else if acquired
            .generation
            .expires
            .is_none_or(|expiry| now >= expiry)
        {
            Some(failure(BrowserErrorCode::Expired))
        } else {
            None
        };
        if let Some(error) = refusal {
            let retained = if let Some(owner) = acquired.nn.retire().await {
                Some(Box::new(Owners(vec![owner, reservation.ownership]))
                    as Box<dyn RetainedOwnership>)
            } else {
                drop(reservation.ownership);
                None
            };
            return Err(preparation_failure(
                &request,
                error,
                account.cost(),
                retained,
            ));
        }
        let generation = acquired.generation;
        Ok(Prepared {
            grant: HdfsGrant {
                nn: acquired.nn,
                account: Arc::clone(&account),
                request: request.clone(),
                generation,
                recovery_epoch,
                deadline,
                stop,
            },
            request,
            started_at,
            generation: Some(generation),
            reservations: reservation.ownership,
            preparation_cost: account.cost(),
        })
    }

    fn begin(
        &self,
        prepared: PreparedOperation<Self::Grant>,
        work: NamespaceWork<Self::Continuation>,
        stop: HdfsStop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        let slice = &prepared.slice;
        let grant = &prepared.grant;
        let request = &grant.request;
        let valid = self
            .validate(request, &stop)
            .and_then(|()| validate_hdfs_begin(&slice.scope, &work))
            .and_then(|()| {
                if slice.id != request.id
                    || slice.owner != request.owner
                    || slice.pass != request.pass
                    || slice.binding != request.binding
                    || slice.directory != request.directory
                    || slice.scope != request.scope
                    || slice.query != request.query
                    || slice.purpose != request.purpose
                    || slice.limits != request.limits
                    || slice.deadline != grant.deadline
                    || slice.generation != Some(grant.generation)
                    || slice.capability_epoch != request.capability_epoch
                    || slice.policy_epoch != request.policy_epoch
                    || slice.completion_rule != request.completion_rule
                    || slice.cleanup.calls != request.cleanup.calls
                    || slice.cleanup.bytes != request.cleanup.bytes
                    || slice.cleanup.tasks != request.cleanup.tasks
                    || slice.cleanup.deadline != add(grant.deadline, request.cleanup.grace)?
                    || prepared.preparation_cost != grant.account.cost()
                    || !stop.same(&grant.stop)
                {
                    return Err(failure(BrowserErrorCode::Revoked));
                }
                if self.runtime.now() >= slice.deadline {
                    return Err(failure(BrowserErrorCode::OperationExpired));
                }
                if grant
                    .generation
                    .expires
                    .is_none_or(|expiry| self.runtime.now() >= expiry)
                {
                    return Err(failure(BrowserErrorCode::Expired));
                }
                Ok(())
            });
        if let Err(error) = valid {
            return Err(prepared.reject(error));
        }
        let payment = match prepared
            .grant
            .account
            .reserve_projection(std::mem::size_of::<Self::Operation>() + 4096)
        {
            Ok(payment) => payment,
            Err(error) => return Err(prepared.reject(error)),
        };
        Ok(operation::HdfsOperation::new(
            self, prepared, stop, authority, payment,
        ))
    }
}
