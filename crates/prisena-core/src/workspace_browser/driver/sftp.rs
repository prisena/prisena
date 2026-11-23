//! Observe one SFTP directory through the Host's Storage Operation.

mod admission;

use std::collections::VecDeque;
use std::convert::Infallible;
use std::ffi::OsStr;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use prisena_storage_access::{
    EntryKind, EntryObservation, LIST_DIRECTORY_ENVELOPE, LimitAxis, ListRequest, RemoteLocator,
    RequestScope, StorageAccess, StorageFailure,
};

use crate::workspace_browser::{
    authority::add_cost,
    contract::*,
    policy::{failure, limited},
    scheduler::{Account, Scheduler},
    wire::*,
};
use crate::workspace_root::SftpWorkspaceMount;

use super::storage::{OutputMonitor, PaidBatch, StorageStop, browser_failure};
use admission::{BrowseAdmission, DirectoryPage};

const LOCATORS: LocatorLimits = LocatorLimits {
    raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
    locator_bytes: crate::sftp_settings::MAX_SFTP_PATH_BYTES,
    metadata_bytes: 0,
    depth: crate::sftp_settings::MAX_SFTP_PATH_DEPTH,
};
const COMPLETION: CompletionRule = CompletionRule::QualifiedSource {
    clamp_to_generation: false,
    profile: completion_profiles::SFTP_V3,
};

pub(crate) struct SftpRootSpec {
    pub owner: NativeOwner,
    pub root: BrowserRootId,
    pub mount_epoch: MountAuthorityEpoch,
    pub binding: BindingRevision,
    pub mount: SftpWorkspaceMount,
}

impl SftpRootSpec {
    fn location(&self, directory: &DirectoryBinding) -> Result<RemoteLocator, BrowserFailure> {
        if directory.owner != self.owner
            || directory.root != self.root
            || directory.mount_epoch != self.mount_epoch
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        self.mount
            .directory(Path::new(OsStr::from_bytes(&directory.locator)))
            .map_err(browser_failure)
    }
}

pub(crate) struct SftpDriver {
    storage: Arc<StorageAccess>,
    root: Mutex<SftpRootSpec>,
    scheduler: Scheduler,
    clock: Arc<dyn BrowserClock>,
}

impl SftpDriver {
    pub(crate) fn new(
        storage: Arc<StorageAccess>,
        root: SftpRootSpec,
        scheduler: Scheduler,
        clock: Arc<dyn BrowserClock>,
    ) -> Self {
        Self {
            storage,
            root: Mutex::new(root),
            scheduler,
            clock,
        }
    }

    fn root(&self) -> MutexGuard<'_, SftpRootSpec> {
        self.root
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn rebind(&self, root: SftpRootSpec) {
        *self.root() = root;
    }

    fn grant(
        &self,
        request: &PreparationRequest,
        started_at: Tick,
    ) -> Result<SftpGrant, BrowserFailure> {
        let root = self.root();
        if request.binding.as_ref() != Some(&root.binding)
            || request.acquisition != BrowserLeaseAcquisition::FreshPerOperation
            || request.completion_rule != COMPLETION
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        if request.scope != NativeScope::Directory {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        let locator = root.location(&request.directory)?;
        let envelope = LIST_DIRECTORY_ENVELOPE.narrow_directory(
            request.limits.source_bytes,
            u32::try_from(request.limits.entries).unwrap_or(u32::MAX),
        );
        let session = root
            .mount
            .session(&self.storage)
            .map_err(|error| sftp_failure(error.reason))?;
        let operation = self
            .storage
            .begin_operation(
                session,
                envelope,
                Some(Instant::now() + request.limits.wall),
            )
            .map_err(|error| sftp_failure(error.reason))?;
        Ok(SftpGrant {
            storage: Arc::clone(&self.storage),
            scope: RequestScope { session, operation },
            locator,
            started_at,
            reserve_attempt: request.scheduling_class != BrowserInterest::ForegroundDirect,
        })
    }
}

impl NamespaceDriver for SftpDriver {
    type Grant = SftpGrant;
    type Stop = StorageStop;
    type Continuation = Infallible;
    type Operation = SftpOperation;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.root().location(parent)?;
        path_child_locator(parent, entry, LOCATORS)
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let root = self.root();
        root.location(directory)?;
        fn capability<T>(value: T) -> Capability<T> {
            Capability {
                value: Some(value),
                qualification: BrowserQualification {
                    reason: None,
                    client: BrowserQualificationState::Supported,
                    server: BrowserQualificationState::Unknown,
                    configuration: BrowserQualificationState::Unknown,
                    application: BrowserQualificationState::Supported,
                },
            }
        }
        Ok(SourceTraits {
            epoch: CapabilityEpoch(1),
            endpoint: EndpointKind::Sftp,
            binding: Some(root.binding.clone()),
            enumeration: capability(EnumerationMode::ConnectionHandle),
            comparator: capability(BrowserComparator::NoGlobalOrder),
            continuation: capability(CrossOperationContinuation::RestartOnly),
            positioning: capability(Positioning::ForwardOnly),
            consistency: capability(PageConsistency::TraversalObservation),
            completion: capability(CompletionSignal::EofAndAllPriorReplies),
            probe: capability(ProbeSupport::None),
            identity: capability(CrossOperationIdentity::None),
            lookup: capability(NameLookup::Unknown),
            hints: capability(ChangeHints::None),
            containment: capability(NamespaceContainment::Unknown),
            metadata: capability(NaturalMetadata {
                size: true,
                modified: true,
                etag: false,
                native_identity: false,
            }),
            completion_rule: COMPLETION,
        })
    }

    fn new_stop_handle(&self, operation: OperationId) -> Self::Stop {
        StorageStop::new(operation)
    }

    async fn prepare(
        &self,
        mut request: PreparationRequest,
        stop: Self::Stop,
    ) -> PreparationResult<Prepared<Self::Grant>> {
        let result = async {
            if stop.operation != request.id || stop.canceled.is_cancelled() {
                return Err(failure(BrowserErrorCode::Cancelled));
            }
            request.limits.wall = request.limits.wall.min(LIST_DIRECTORY_ENVELOPE.wall_time());
            let reservation = self.scheduler.reserve(
                Account::observation(&request.directory, request.binding.as_ref()),
                LiveResources {
                    bytes: (std::mem::size_of::<SftpGrant>() + LOCATORS.locator_bytes) as u64,
                    ..LiveResources::default()
                },
            )?;
            let started_at = self.clock.now();
            if started_at >= request.reservation_deadline {
                return Err(limited(BrowserLimitReason::Deadline));
            }
            let grant = self.grant(&request, started_at)?;
            let borrow = self.storage.prepare_sftp_operation(grant.scope);
            tokio::pin!(borrow);
            tokio::select! {
                biased;
                () = stop.canceled.cancelled() => {
                    self.storage.cancel_operation(grant.scope.operation);
                    borrow.await
                }
                result = &mut borrow => result,
            }
            .map_err(|error| sftp_failure(error.reason))?;
            if stop.canceled.is_cancelled() {
                return Err(failure(BrowserErrorCode::Cancelled));
            }
            Ok((grant, reservation, started_at))
        }
        .await;
        match result {
            Ok((grant, reservation, started_at)) => Ok(Prepared {
                started_at,
                generation: Some(Generation {
                    id: GenerationId(request.id.0),
                    expires: None,
                }),
                request,
                grant,
                reservations: Box::new(reservation),
                preparation_cost: WorkCost::default(),
                reject_grant: release_idle_prepared,
            }),
            Err(failure) => Err(Box::new(PreparationFailure {
                operation: request.id,
                binding: request.binding,
                failure,
                cost: WorkCost::default(),
                retained: None,
                directory_observation: None,
            })),
        }
    }

    fn begin(
        &self,
        prepared: PreparedOperation<Self::Grant>,
        work: NamespaceWork<Self::Continuation>,
        stop: Self::Stop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        if !matches!(work, NamespaceWork::Enumerate(EnumerationStart::Beginning))
            || prepared.slice.scope != NativeScope::Directory
        {
            return Err(prepared.reject(failure(BrowserErrorCode::UnsupportedPath)));
        }
        if stop.operation != prepared.slice.id || stop.canceled.is_cancelled() {
            return Err(prepared.reject(failure(BrowserErrorCode::Cancelled)));
        }
        if self.clock.now() >= prepared.slice.deadline {
            return Err(prepared.reject(failure(BrowserErrorCode::OperationExpired)));
        }
        let (slice, grant, reservation, cost) = prepared.into_parts();
        Ok(SftpOperation {
            slice: Arc::new(slice),
            grant,
            reservation,
            stop,
            authority,
            scheduler: self.scheduler.clone(),
            cost,
            settled: None,
            listing: None,
            last_delivery: None,
            end: None,
            omissions: OmissionCounts::default(),
            outputs: OutputMonitor::default(),
        })
    }
}

pub(crate) struct SftpGrant {
    storage: Arc<StorageAccess>,
    scope: RequestScope,
    locator: RemoteLocator,
    started_at: Tick,
    reserve_attempt: bool,
}

impl Drop for SftpGrant {
    fn drop(&mut self) {
        self.storage.cancel_operation(self.scope.operation);
    }
}

pub(crate) struct SftpOperation {
    slice: Arc<OperationSlice>,
    grant: SftpGrant,
    reservation: Box<dyn RetainedOwnership>,
    stop: StorageStop,
    authority: Arc<dyn OperationAuthority>,
    scheduler: Scheduler,
    cost: WorkCost,
    settled: Option<(Tick, Option<LimitAxis>)>,
    listing: Option<RetainedListing>,
    last_delivery: Option<Tick>,
    end: Option<EnumerationEndEvidence>,
    omissions: OmissionCounts,
    outputs: OutputMonitor,
}

struct RetainedListing {
    entries: std::vec::IntoIter<EntryObservation>,
    pages: VecDeque<DirectoryPage>,
    _reservation: crate::workspace_browser::scheduler::Reservation,
}

impl SftpOperation {
    async fn read_listing(&mut self) -> Result<(), BrowserFailure> {
        let row_bytes = std::mem::size_of::<EntryObservation>() + LOCATORS.raw_name_bytes;
        let capacity = (self.slice.limits.retained_bytes as usize / row_bytes)
            .min(self.slice.limits.entries as usize)
            .min(prisena_storage_access::MAX_DIRECTORY_ENTRIES as usize);
        if capacity == 0 {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        let resources = LiveResources {
            bytes: (capacity * row_bytes) as u64,
            ..LiveResources::default()
        };
        let reservation = self.scheduler.reserve(
            Account::observation(&self.slice.directory, self.slice.binding.as_ref()),
            resources,
        )?;
        let dispatch = self.stop.admit_call()?;
        let admission = BrowseAdmission::new(
            Arc::clone(&self.authority),
            Arc::clone(&self.slice),
            self.grant.reserve_attempt,
        );
        let request = ListRequest {
            scope: self.grant.scope,
            directory: self.grant.locator.clone(),
            max_entries: capacity as u32,
            continuation: None,
        };
        let storage = Arc::clone(&self.grant.storage);
        let call =
            storage.list_sftp_observed(request, dispatch.clone(), Arc::new(admission.clone()));
        tokio::pin!(call);
        let result = tokio::select! {
            biased;
            () = self.stop.canceled.cancelled() => {
                self.grant.storage.cancel_operation(self.grant.scope.operation);
                call.await
            }
            result = &mut call => result,
        };
        let received = admission.take_received();
        let (outcome, usage) = match result {
            Ok(reply) => (Ok(reply.value), reply.usage),
            Err(error) => (Err(sftp_failure(error.reason)), error.usage),
        };
        let cost = WorkCost {
            authentications: usage.sign_ins,
            logical_requests: usage.logical_requests,
            physical_attempts: usage.physical_attempts,
            source_bytes: usage.wire_bytes,
            entries: received.cost.entries,
            ..received.cost
        };
        add_cost(&mut self.cost, cost);
        if self.stop.canceled.is_cancelled() {
            return Err(failure(BrowserErrorCode::Cancelled));
        }
        if let Some(error) = received.failure {
            return Err(error);
        }
        let batch = outcome?;
        let seen = received
            .pages
            .iter()
            .map(|page| page.entries)
            .sum::<usize>();
        if seen != batch.entries.len() || self.cost.entries != u64::from(batch.inspected_entries) {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        self.settled = Some((self.authority.clock().now(), batch.partial_limit));
        self.listing = Some(RetainedListing {
            entries: batch.entries.into_iter(),
            pages: received.pages,
            _reservation: reservation,
        });
        Ok(())
    }

    fn deliver(&mut self, demand: BatchDemand) -> Result<DriverStep, BrowserFailure> {
        let now = self.authority.clock().now();
        if self.last_delivery.is_some_and(|last| {
            std::time::Duration::from_millis(now.0.saturating_sub(last.0))
                >= demand.backpressure_budget
        }) {
            return Err(limited(BrowserLimitReason::Backpressure));
        }
        self.authority.admit_retained_delivery(&self.slice)?;
        let (finished, partial) = self
            .settled
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        let listing = self
            .listing
            .as_mut()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        let mut omissions = OmissionCounts::default();
        while let Some(page) = listing.pages.front_mut() {
            omissions.add(std::mem::take(&mut page.omissions));
            if page.entries == 0 {
                listing.pages.pop_front();
                continue;
            }
            let row_bytes = std::mem::size_of::<NativeEntry>() + LOCATORS.raw_name_bytes;
            let count = page
                .entries
                .min(demand.entries)
                .min(demand.retained_bytes / row_bytes);
            if count == 0 {
                return Err(limited(BrowserLimitReason::ResourceCapacity));
            }
            let resources = LiveResources {
                bytes: (count * row_bytes) as u64,
                ..LiveResources::default()
            };
            let payment = self.scheduler.reserve(
                Account::observation(&self.slice.directory, self.slice.binding.as_ref()),
                resources,
            )?;
            let mut entries = Vec::with_capacity(count);
            for item in listing.entries.by_ref().take(count) {
                if let Some(entry) = project(item) {
                    entries.push(entry);
                } else {
                    omissions.unrepresentable += 1;
                }
            }
            page.entries -= count;
            if entries.is_empty() {
                continue;
            }
            self.omissions.add(omissions);
            self.last_delivery = Some(now);
            return Ok(DriverStep::Batch(NativeBatch {
                entries,
                scope: NativeScope::Directory,
                evidence: page.evidence.clone(),
                basis: CompletenessBasis::ServerReported,
                omissions,
                directory: DirectoryObservation::NotObservable,
                ownership: Box::new(PaidBatch::new(payment, self.outputs.clone(), resources)),
            }));
        }
        self.listing = None;
        self.omissions.add(omissions);
        Ok(self.settlement_step(finished, partial))
    }

    fn settlement_step(&mut self, finished: Tick, partial: Option<LimitAxis>) -> DriverStep {
        if let Some(limit) = partial {
            return DriverStep::Failed(sftp_failure(StorageFailure::Limit(limit)));
        }
        let end = EnumerationEndEvidence {
            pass: self.slice.pass,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
            scope: NativeScope::Directory,
            interval: ObservationInterval {
                start: self.grant.started_at,
                end: finished,
            },
            signal: CompletionSignal::EofAndAllPriorReplies,
            legal_protocol_end: true,
            all_dispatched_results_processed: true,
            binding_and_query_still_applicable: true,
            consistency: PageConsistency::TraversalObservation,
            basis: CompletenessBasis::ServerReported,
            omissions: self.omissions,
        };
        self.end = Some(end.clone());
        DriverStep::End(end)
    }
}

impl NamespaceOperation for SftpOperation {
    type Continuation = Infallible;
    type Stop = StorageStop;

    fn stop_handle(&self) -> Self::Stop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        if self.stop.canceled.is_cancelled() {
            return DriverStep::Stopped;
        }
        if self.authority.clock().now() >= self.slice.deadline {
            return DriverStep::Failed(failure(BrowserErrorCode::OperationExpired));
        }
        let result = async {
            if self.settled.is_none() {
                self.read_listing().await?;
            }
            self.deliver(demand)
        }
        .await;
        result.unwrap_or_else(|error| {
            if error.code == BrowserErrorCode::Cancelled {
                DriverStep::Stopped
            } else {
                DriverStep::Failed(error)
            }
        })
    }

    async fn finish(self, _reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        if self.settled.is_some() && !self.stop.canceled.is_cancelled() {
            self.grant
                .storage
                .finish_operation(self.grant.scope.operation);
        }
        drop(self.grant);
        drop(self.reservation);
        let live = self.outputs.live_resources();
        let remaining =
            (live.bytes != 0).then_some(Box::new(self.outputs) as Box<dyn RetainedOwnership>);
        DriverSettlement {
            settlement: Settlement::unsettled(
                self.slice.id,
                SettlementFacts {
                    enumeration: self.end,
                    projection: ProjectionSettlement::Pending,
                    resources: if remaining.is_some() {
                        ResourceSettlement::TransferredToObservation
                    } else {
                        ResourceSettlement::Released
                    },
                    live,
                    cost: self.cost,
                    omissions: self.omissions,
                    capability: None,
                },
                remaining,
            ),
            continuation: None,
        }
    }
}

pub(crate) fn sftp_failure(error: StorageFailure) -> BrowserFailure {
    if error == StorageFailure::UnsupportedConfiguration {
        failure(BrowserErrorCode::UnsupportedPath)
    } else {
        browser_failure(error)
    }
}

fn project(entry: EntryObservation) -> Option<NativeEntry> {
    let name = RawName::new(entry.name.into_vec(), LOCATORS.raw_name_bytes).ok()?;
    let kind = match entry.kind {
        EntryKind::File => BrowserEntryKind::File,
        EntryKind::Directory => BrowserEntryKind::Directory,
        EntryKind::Symlink => BrowserEntryKind::Symlink,
        EntryKind::Other => BrowserEntryKind::Unknown,
    };
    Some(NativeEntry {
        key: RawKey {
            name,
            comparator: BrowserComparator::NoGlobalOrder,
            facet: BrowserFacet::Name,
        },
        kind,
        identity: None,
        size: entry.attributes.and_then(|attrs| attrs.length),
        modified: entry
            .attributes
            .and_then(|attrs| attrs.modified_seconds)
            .and_then(|value| i64::try_from(value).ok())
            .map(|unix_seconds| BrowserModifiedTime {
                unix_seconds,
                nanoseconds: 0,
                precision: BrowserTimePrecision::Seconds,
            }),
        etag: None,
    })
}
