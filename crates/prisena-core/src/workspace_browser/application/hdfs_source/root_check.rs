//! A one-batch check through the same Driver, launch, stop and settlement path
//! as browsing. The observer retains exact leaf refusal types before projection.
use super::super::super::authority::Authority;
use super::super::super::driver::hdfs::leaf_pages::Listing;
use super::super::super::driver::hdfs::runtime::{NativeAccount, NativeNameNode};
use super::super::super::driver::hdfs::{self, NameNode};
use super::super::super::settle::{Launch, Message, Reaper, retain_preparation_failure};
use super::*;
use crate::host_api::{
    HdfsCheckFailureClass, HdfsCheckFailureReason, HdfsMountedRootCheckOutcome as Outcome,
    HdfsMountedRootCheckRequest, HdfsMountedRootCheckResponse, HdfsRootCheckBasis,
};
use prisena_hdfs_contract::HdfsAbsolutePath;
use serde::{Serialize, Serializer};

/// Keep the Root's original response/string payment through Tauri serialization.
pub struct HdfsRootCheckReply {
    response: HdfsMountedRootCheckResponse,
    _payment: ledger::RootReservation,
}
impl Serialize for HdfsRootCheckReply {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.response.serialize(serializer)
    }
}

struct Observation {
    value: Mutex<Option<Outcome>>,
    _payment: ledger::RootReservation,
}
impl Observation {
    fn set(&self, value: Outcome) {
        *self.value.lock().unwrap_or_else(|p| p.into_inner()) = Some(value);
    }
    fn get(&self) -> Option<Outcome> {
        self.value.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}
fn refused(failure: HdfsAccessFailure) -> Outcome {
    Outcome::Refused {
        failure: failure.into(),
    }
}
fn leaf_result(error: hdfs::NnError) -> Outcome {
    use prisena_hdfs_nn::Failure as F;
    match error {
        hdfs::NnError::Leaf(F::NotDirectory) => Outcome::NotDirectory {},
        hdfs::NnError::Leaf(F::NotFound) => Outcome::NotFound {},
        hdfs::NnError::Leaf(
            F::UnresolvedPath | F::UnsupportedEntry(prisena_hdfs_nn::UnsupportedEntry::Symlink),
        ) => Outcome::SymlinkRefused {},
        hdfs::NnError::Leaf(F::AccessDenied) => Outcome::PermissionDenied {},
        hdfs::NnError::Leaf(F::UnsupportedPath | F::UnsupportedEntry(_)) => Outcome::Unsupported {},
        hdfs::NnError::Leaf(error) => refused(HdfsAccessFailure::NameNode(error)),
        hdfs::NnError::Traversal(_) => from_browser(error.browser()),
    }
}
fn from_browser(error: BrowserFailure) -> Outcome {
    use BrowserErrorCode as C;
    let failure = match error.code {
        C::Cancelled => HdfsAccessFailure::Canceled,
        C::Revoked | C::ContinuationInvalid => HdfsAccessFailure::Revoked,
        C::OperationExpired => HdfsAccessFailure::Deadline,
        C::PermissionDenied => HdfsAccessFailure::NameNode(prisena_hdfs_nn::Failure::AccessDenied),
        C::CredentialUnavailable => HdfsAccessFailure::Credential(
            crate::connection_registry::ConnectionAvailability::Unavailable,
        ),
        C::Limit => {
            return Outcome::Refused {
                failure: crate::host_api::HdfsCheckFailure {
                    class: HdfsCheckFailureClass::Limit,
                    reason: match error.limiting_axis {
                        Some(BrowserLimitReason::Deadline) => HdfsCheckFailureReason::Deadline,
                        Some(BrowserLimitReason::Authorization) => {
                            HdfsCheckFailureReason::RateLimited
                        }
                        Some(BrowserLimitReason::Requests) => {
                            HdfsCheckFailureReason::DiscoveryRequests
                        }
                        Some(BrowserLimitReason::Bytes) => HdfsCheckFailureReason::DiscoveryBytes,
                        Some(BrowserLimitReason::ProtocolInput) => HdfsCheckFailureReason::Protocol,
                        Some(BrowserLimitReason::Entries) => HdfsCheckFailureReason::NameNode,
                        _ => HdfsCheckFailureReason::Funding,
                    },
                },
            };
        }
        _ => HdfsAccessFailure::TaskFailed,
    };
    refused(failure)
}

struct CheckRuntime {
    inner: NativeRuntime,
    observation: ControlArc<Observation>,
    _payment: ledger::RootReservation,
}
impl BrowserClock for CheckRuntime {
    fn now(&self) -> Tick {
        self.inner.now()
    }
}
impl hdfs::Runtime for CheckRuntime {
    type Account = NativeAccount;
    type Nn = CheckNameNode;
    fn uses_host_kdc_budget(&self) -> bool {
        true
    }
    fn started_at(&self, account: &NativeAccount) -> Option<Tick> {
        hdfs::Runtime::started_at(&self.inner, account)
    }
    fn root_directory_state(&self) -> Option<hdfs::SharedDirectoryState> {
        hdfs::Runtime::root_directory_state(&self.inner)
    }
    fn reserve_directory_state(
        &self,
        account: &NativeAccount,
        bytes: usize,
    ) -> Result<Box<dyn RetainedOwnership>, BrowserFailure> {
        hdfs::Runtime::reserve_directory_state(&self.inner, account, bytes)
    }
    fn hdfs_kdc_budget(
        &self,
        class: BrowserInterest,
    ) -> Result<Option<HdfsKdcBudgetSnapshot>, BrowserFailure> {
        hdfs::Runtime::hdfs_kdc_budget(&self.inner, class)
    }
    async fn reserve(
        &self,
        request: &PreparationRequest,
        stop: &hdfs::HdfsStop,
    ) -> PreparationResult<hdfs::Reservation<NativeAccount>> {
        hdfs::Runtime::reserve(&self.inner, request, stop).await
    }
    async fn acquire(
        &self,
        request: &PreparationRequest,
        deadline: Tick,
        connect: Duration,
        account: &Arc<NativeAccount>,
        stop: &hdfs::HdfsStop,
    ) -> Result<hdfs::Acquired<CheckNameNode>, hdfs::AcquisitionFailure> {
        match hdfs::Runtime::acquire(&self.inner, request, deadline, connect, account, stop).await {
            Ok(acquired) => Ok(hdfs::Acquired {
                nn: CheckNameNode {
                    inner: acquired.nn,
                    observation: self.observation.clone(),
                    listed: false,
                },
                generation: acquired.generation,
            }),
            Err(error) => {
                if let hdfs::AcquisitionError::Host(failure) = error.error {
                    self.observation.set(refused(failure));
                }
                Err(error)
            }
        }
    }
}
struct CheckNameNode {
    inner: NativeNameNode,
    observation: ControlArc<Observation>,
    listed: bool,
}
impl NameNode for CheckNameNode {
    type Closing = <NativeNameNode as NameNode>::Closing;
    type Directory = <NativeNameNode as NameNode>::Directory;
    type Listing = <NativeNameNode as NameNode>::Listing;
    async fn open_directory(
        &mut self,
        path: &HdfsAbsolutePath,
        attempt: hdfs::Attempt,
        stop: &hdfs::HdfsStop,
    ) -> Result<hdfs::Opened<Self::Directory>, hdfs::NnError> {
        let result = self.inner.open_directory(path, attempt, stop).await;
        if let Err(error) = &result {
            self.observation.set(leaf_result(*error));
        }
        result
    }
    async fn list(
        &mut self,
        input: hdfs::ListInput<Self::Directory, <Self::Listing as Listing>::Cursor>,
        attempt: hdfs::Attempt,
        stop: &hdfs::HdfsStop,
    ) -> Result<Self::Listing, hdfs::NnError> {
        if self.listed || !matches!(input, hdfs::ListInput::First(_)) {
            return Err(prisena_hdfs_nn::Failure::WrongOperation.into());
        }
        self.listed = true;
        let result = self.inner.list(input, attempt, stop).await;
        match &result {
            Ok(listing) => self.observation.set(Outcome::Directory {
                basis: HdfsRootCheckBasis::ServerReported,
                first_batch_entries: u32::try_from(listing.total_entries())
                    .map_err(|_| hdfs::NnError::Leaf(prisena_hdfs_nn::Failure::Protocol))?,
                server_remaining_entries: listing.remaining(),
            }),
            Err(error) => self.observation.set(leaf_result(*error)),
        }
        result
    }
    fn close(self) -> Option<Self::Closing> {
        self.inner.close()
    }
}

struct StopOnDrop(hdfs::HdfsStop);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.request_stop(StopReason::OwnerReleased);
    }
}

pub async fn check_hdfs_mounted_root(
    registry: &impl BrowserMountAccess,
    owner: Arc<crate::Workbench>,
    request: HdfsMountedRootCheckRequest,
    capture: crate::connection_registry::hdfs_access::HdfsMountedRootCapture,
    precondition: Result<(), HdfsAccessFailure>,
) -> Result<HdfsRootCheckReply, BrowserCommandRefusal> {
    if !request.valid() {
        return Err(BrowserCommandRefusal::InvalidRequest);
    }
    let started = Instant::now();
    let (mount, connection) = registry.configuration(&request.mount_id).await?;
    if connection.connection_revision != request.connection_revision
        || !capture.matches(&mount, &connection)
    {
        return Err(BrowserCommandRefusal::StaleDirectoryBinding);
    }
    let crate::application_settings::MountedRootScopeV1::Hdfs(scope) = &mount.root else {
        return Err(unavailable(BrowserErrorCode::UnsupportedPath));
    };
    let root = scope.root();
    let account = capture.account().clone();
    let response_payment = account
        .reserve_owned(
            std::mem::size_of::<HdfsRootCheckReply>()
                + request.request_id.len()
                + request.mount_id.len()
                + request.connection_revision.len()
                + root.absolute_path().as_str().len(),
        )
        .map_err(|_| {
            refusal(super::super::super::policy::limited(
                BrowserLimitReason::ResourceCapacity,
            ))
        })?;
    let absolute_path = root.absolute_path().as_str().to_owned();
    let runtime = super::super::Runtime::shared()?;
    let directory = DirectoryBinding {
        owner: NativeOwner {
            window: OwnerId(next_id().map_err(refusal)?),
            document: OwnerDocumentEpoch(1),
        },
        root: BrowserRootId("hdfs-mounted-root-check".into()),
        mount_epoch: MountAuthorityEpoch(next_id().map_err(refusal)?),
        directory_epoch: directory_epoch().map_err(refusal)?,
        locator: absolute_path.as_bytes().to_vec(),
        expected_identity: None,
    };
    let fence = HdfsCurrentRoot::new(&account, 0, || {
        let owner = Arc::downgrade(&owner);
        move || {
            if owner
                .upgrade()
                .is_some_and(|owner| owner.hdfs_owner_current())
            {
                Ok(())
            } else {
                Err(HdfsAccessFailure::Canceled)
            }
        }
    })
    .map_err(|error| refusal(access_failure(error)))?;
    let prepared = match precondition {
        Ok(()) => {
            native_runtime(
                runtime.clock.clone(),
                registry,
                &mount,
                &connection,
                directory.clone(),
                fence,
                account.clone(),
                capture.scope().clone(),
            )
            .await
        }
        Err(error) => Err(error),
    };
    let (outcome, retry, mount_scope) = match prepared {
        Err(error) => (refused(error), None, None),
        Ok((native, budget, binding, mount_scope)) => {
            let outcome = run_check(
                &runtime,
                native,
                budget.clone(),
                binding,
                directory,
                &owner,
                &account,
            )
            .await?;
            let retry = budget
                .snapshot(HdfsAcquisitionKind::ForegroundDirect)
                .ok()
                .and_then(|value| value.retry_at);
            (outcome, retry, Some(mount_scope))
        }
    };
    // Re-read after actual drain: an edit/delete while awaiting registry or NN
    // cannot publish this result for a newer committed Mount or Binding.
    let (current_mount, current_connection) = registry.configuration(&request.mount_id).await?;
    if !capture.matches(&current_mount, &current_connection)
        || mount_scope
            .as_ref()
            .is_some_and(|scope| !scope.is_current())
        || current_mount.root != mount.root
        || current_connection.connection_revision != request.connection_revision
        || current_connection.credential_binding_id != connection.credential_binding_id
    {
        return Err(BrowserCommandRefusal::StaleDirectoryBinding);
    }
    owner
        .with_hdfs_owner_current(|| {
            let observed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |value| {
                    u64::try_from(value.as_millis()).unwrap_or(u64::MAX)
                });
            HdfsRootCheckReply {
                response: HdfsMountedRootCheckResponse {
                    request_id: request.request_id,
                    mount_id: request.mount_id,
                    connection_revision: request.connection_revision,
                    absolute_path,
                    observed_at_unix_ms: observed,
                    elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                    next_check_at_unix_ms: retry.and_then(|deadline| {
                        observed.checked_add(
                            u64::try_from(
                                deadline
                                    .saturating_duration_since(Instant::now())
                                    .as_millis(),
                            )
                            .ok()?,
                        )
                    }),
                    outcome,
                },
                _payment: response_payment,
            }
        })
        .map_err(|error| refusal(access_failure(error)))
}

#[allow(clippy::too_many_arguments)]
async fn run_check(
    runtime: &super::super::Runtime,
    native: NativeRuntime,
    budget: ControlArc<HdfsDiscoveryBudget>,
    binding: BindingRevision,
    directory: DirectoryBinding,
    owner: &crate::Workbench,
    account: &ledger::RootAccount,
) -> Result<Outcome, BrowserCommandRefusal> {
    let capacity = || {
        refusal(super::super::super::policy::limited(
            BrowserLimitReason::ResourceCapacity,
        ))
    };
    let observation = ControlArc::new(Observation {
        value: Mutex::new(None),
        _payment: account
            .reserve_owned(
                std::mem::size_of::<Observation>() + 2 * std::mem::size_of::<usize>() + 71,
            )
            .map_err(|_| capacity())?,
    });
    let extra = account
        .reserve_owned(
            std::mem::size_of::<CheckRuntime>()
                + std::mem::size_of::<hdfs::HdfsGrant<CheckRuntime>>()
                + std::mem::size_of::<CheckNameNode>()
                + std::mem::size_of::<StopOnDrop>(),
        )
        .map_err(|_| capacity())?;
    let policy = runtime.scheduler.policy();
    let clock = runtime.clock.clone();
    let driver = Arc::new(HdfsDriver::new(
        Arc::new(CheckRuntime {
            inner: native,
            observation: observation.clone(),
            _payment: extra,
        }),
        Arc::new(BindingBudget::from_browser(
            binding.clone(),
            &BrowserPolicy::proposed_v1(policy.epoch),
        )),
        directory.clone(),
        CapabilityEpoch(0),
        policy.epoch,
    ));
    let traits = driver.source_traits(&directory).map_err(refusal)?;
    let (mut limits, cleanup) = policy.source_limits(EndpointKind::Hdfs);
    // The Runner ends at its first public batch (or empty-directory End), so
    // getFileInfo plus one getListing is the entire Check. No cursor continues.
    limits.batches = 1;
    let pass = PassId(next_id().map_err(refusal)?);
    let request = PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(next_id().map_err(refusal)?),
        owner: directory.owner.clone(),
        pass,
        binding: Some(binding.clone()),
        directory: directory.clone(),
        scope: NativeScope::Directory,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        purpose: OperationPurpose::InitialEnumeration,
        limits,
        cleanup,
        capability_epoch: CapabilityEpoch(0),
        policy_epoch: policy.epoch,
        completion_rule: traits.completion_rule,
        acquisition: BrowserLeaseAcquisition::FreshPerOperation,
        scheduling_class: BrowserInterest::ForegroundDirect,
        reservation_deadline: super::super::super::policy::after(clock.now(), limits.wall),
    };
    let scheduler_account = Account::directory(&directory, Some(&binding), pass);
    let snapshot = match budget.snapshot(HdfsAcquisitionKind::ForegroundDirect) {
        Ok(value) => value,
        Err(error) => return Ok(refused(error)),
    };
    if let Some(error) = snapshot.refusal
        && !snapshot.waits_for_acquisition()
    {
        return Ok(refused(HdfsAccessFailure::KdcBudget(error)));
    }
    if let Err(error) = runtime.scheduler.admit_hdfs_operation(
        &scheduler_account,
        BrowserInterest::ForegroundDirect,
        clock.now(),
        snapshot,
    ) {
        return Ok(from_browser(error));
    }
    let payment = match runtime.scheduler.reserve(
        scheduler_account,
        LiveResources {
            bytes: limits.retained_bytes,
            tasks: policy.scheduler.per_pass.tasks,
            permits: 1,
            file_descriptors: policy.scheduler.per_pass.file_descriptors,
            sockets: policy.scheduler.per_pass.sockets,
        },
    ) {
        Ok(value) => value,
        Err(error) => return Ok(from_browser(error)),
    };
    let authority =
        Arc::new(Authority::new(runtime.scheduler.clone(), clock.clone()).map_err(refusal)?);
    let reaper = Reaper::new(runtime.scheduler.clone());
    let id = request.id;
    let mut running = Launch {
        driver,
        authority: authority.clone(),
        clock,
        policy,
        request,
        credential_debit: None,
        work: Arc::new(Mutex::new(Some(NamespaceWork::Enumerate(
            EnumerationStart::Beginning,
        )))),
        previous_payment: None,
        payment: payment.clone(),
        reaper: reaper.clone(),
        wake: None,
    }
    .spawn();
    let _stop = StopOnDrop(running.stop.clone());
    let mut outcome = None;
    let mut stopped = false;
    loop {
        let message = tokio::select! {
            biased;
            _ = owner.hdfs_owner_closed(), if !stopped => {
                stopped = true;
                running.stop(StopReason::OwnerReleased, &authority);
                outcome = Some(refused(HdfsAccessFailure::Canceled));
                continue;
            }
            message = running.messages.recv() => message,
        };
        let Some(message) = message else {
            break;
        };
        match message {
            Message::Ready { .. } | Message::Paused { .. } => {}
            Message::Step { step, resume } => {
                if !stopped {
                    match step {
                        DriverStep::Batch(_) | DriverStep::End(_) => outcome = observation.get(),
                        DriverStep::Failed(error) => {
                            // A completion fence may reject a successful leaf
                            // reply; only its matching permission refusal keeps
                            // the more specific observed leaf category here.
                            outcome = Some(
                                if error.code == BrowserErrorCode::PermissionDenied
                                    && matches!(
                                        observation.get(),
                                        Some(Outcome::PermissionDenied { .. })
                                    )
                                {
                                    Outcome::PermissionDenied {}
                                } else {
                                    from_browser(error)
                                },
                            );
                        }
                        DriverStep::Stopped => outcome = Some(refused(HdfsAccessFailure::Canceled)),
                        _ => {}
                    }
                }
                let _ = resume.send(());
            }
            Message::PreparationFailed(mut error) => {
                if !stopped {
                    outcome = observation
                        .get()
                        .or_else(|| Some(from_browser(error.failure.clone())));
                }
                retain_preparation_failure(&mut error, payment.clone(), &reaper, &authority);
                break;
            }
            Message::Finished { mut result, reason } => {
                if matches!(
                    reason,
                    FinishReason::Stopped(
                        StopReason::Cancelled | StopReason::OwnerReleased | StopReason::Revoked
                    )
                ) {
                    outcome = Some(refused(HdfsAccessFailure::Canceled));
                }
                super::super::super::settle::discard_continuation(&mut result);
                result.settlement.facts.projection = ProjectionSettlement::Refused;
                result.settlement = authority.settle_operation(
                    id,
                    result.settlement.facts,
                    result.settlement.remaining,
                );
                if result.settlement.facts.resources != ResourceSettlement::Released {
                    outcome = Some(refused(HdfsAccessFailure::TaskFailed));
                }
                reaper.settle(payment.clone(), result.settlement);
                break;
            }
        }
    }
    running.messages.close();
    if (&mut running.join).await.is_err() {
        outcome = Some(refused(HdfsAccessFailure::TaskFailed));
    }
    if authority.cost(id).is_some() && authority.retire(id).is_err() {
        payment.quarantine();
    }
    Ok(outcome.unwrap_or_else(|| refused(HdfsAccessFailure::TaskFailed)))
}

#[cfg(test)]
mod tests;
