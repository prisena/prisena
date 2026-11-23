//! List a saved S3 prefix with one Host Storage Access operation per Slice.

use std::convert::Infallible;
use std::os::unix::ffi::OsStringExt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime};

use prisena_storage_access::s3::{MAX_PREFIX_BYTES, S3_LIST_WIRE_CEILING, S3Location};
use prisena_storage_access::{
    EntryKind, EntryObservation, LIST_DIRECTORY_ENVELOPE, ListContinuation, ListRequest,
    RemoteLocator, RequestScope, StorageAccess, StorageFailure,
};

use crate::application_settings::ConnectionEndpoint;
use crate::workspace_browser::{
    authority::add_cost,
    contract::*,
    policy::{failure, limited},
    scheduler::{Account, Scheduler},
    wire::*,
};
use crate::workspace_root::S3WorkspaceMount;

use super::storage::{OutputMonitor, PaidBatch, StorageStop, browser_failure};

const LOCATOR_LIMITS: LocatorLimits = LocatorLimits {
    raw_name_bytes: 1_024,
    locator_bytes: MAX_PREFIX_BYTES,
    metadata_bytes: 1_024,
    depth: 256,
};

pub(crate) struct S3RootSpec {
    pub owner: NativeOwner,
    pub root: BrowserRootId,
    pub mount_epoch: MountAuthorityEpoch,
    pub binding: BindingRevision,
    pub mount: S3WorkspaceMount,
}

impl S3RootSpec {
    fn endpoint(&self) -> EndpointKind {
        let aws_regional = matches!(
            self.mount.connection.configuration.endpoint,
            ConnectionEndpoint::AwsRegional { .. }
        );
        let aws_host = aws_regional
            || url::Url::parse(&self.binding.endpoint)
                .ok()
                .and_then(|url| url.host_str().map(str::to_owned))
                .is_some_and(|host| {
                    host.ends_with(".amazonaws.com") || host.ends_with(".amazonaws.com.cn")
                });
        if aws_host && self.mount.location.bucket().ends_with("--x-s3") {
            EndpointKind::S3DirectoryBucket
        } else if aws_regional {
            EndpointKind::S3GeneralBucket
        } else {
            EndpointKind::S3Compatible
        }
    }

    fn acquisition(&self) -> BrowserLeaseAcquisition {
        if self.mount.connection.uses_vault() {
            BrowserLeaseAcquisition::FreshPerOperation
        } else {
            BrowserLeaseAcquisition::NoCredential
        }
    }

    fn location(&self, directory: &DirectoryBinding) -> Result<S3Location, BrowserFailure> {
        if directory.owner != self.owner
            || directory.root != self.root
            || directory.mount_epoch != self.mount_epoch
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        let root = &self.mount.location;
        let prefix = root
            .prefix()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        if !directory.locator.starts_with(prefix)
            || self.endpoint() == EndpointKind::S3DirectoryBucket
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        S3Location::new_prefix(root.bucket(), root.region(), &directory.locator)
            .map_err(browser_failure)
    }
}

pub(crate) struct S3Driver {
    storage: Arc<StorageAccess>,
    root: Mutex<S3RootSpec>,
    scheduler: Scheduler,
    clock: Arc<dyn BrowserClock>,
}

impl S3Driver {
    pub(crate) fn new(
        storage: Arc<StorageAccess>,
        root: S3RootSpec,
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

    fn root(&self) -> MutexGuard<'_, S3RootSpec> {
        self.root
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn rebind(&self, root: S3RootSpec) {
        *self.root() = root;
    }

    fn grant(
        &self,
        request: &PreparationRequest,
        started_at: Tick,
        deadline: Instant,
    ) -> Result<S3Grant, BrowserFailure> {
        let root = self.root();
        if request.binding.as_ref() != Some(&root.binding)
            || request.acquisition != root.acquisition()
            || request.completion_rule != CompletionRule::S3DispatchedBeforeExpiry
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        if request.scope != NativeScope::Directory {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        let locator = root.location(&request.directory)?.into();
        let session = root
            .mount
            .connection
            .session(&self.storage)
            .map_err(|error| browser_failure(error.reason))?;
        let operation = self
            .storage
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, Some(deadline))
            .map_err(|error| browser_failure(error.reason))?;
        Ok(S3Grant {
            storage: Arc::clone(&self.storage),
            scope: RequestScope { session, operation },
            locator,
            started_at,
            endpoint: root.endpoint(),
        })
    }
}

impl NamespaceDriver for S3Driver {
    type Grant = S3Grant;
    type Stop = StorageStop;
    type Continuation = Infallible;
    type Operation = S3Operation;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        if entry.kind != BrowserEntryKind::Prefix {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        self.entry_locator(parent, entry)
    }

    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        let root = self.root();
        root.location(parent)?;
        let name = entry.key.name.bytes();
        let component = match (entry.kind, entry.key.facet) {
            (BrowserEntryKind::Prefix, BrowserFacet::Prefix) => name
                .strip_suffix(b"/")
                .ok_or_else(|| failure(BrowserErrorCode::UnsupportedPath))?,
            (BrowserEntryKind::File, BrowserFacet::Object) if !name.is_empty() => name,
            _ => return Err(failure(BrowserErrorCode::UnsupportedPath)),
        };
        if component.contains(&b'/') || entry.key.comparator != comparator(root.endpoint()) {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        BoundedLocator::joined(&parent.locator, b"", name, LOCATOR_LIMITS)
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let root = self.root();
        root.location(directory)?;
        let endpoint = root.endpoint();
        let qualified_aws = endpoint == EndpointKind::S3GeneralBucket;
        let qualification = BrowserQualification {
            reason: (!qualified_aws)
                .then_some(BrowserQualificationReason::CompatibleEndpointConsistencyUnknown),
            client: BrowserQualificationState::Supported,
            server: if qualified_aws {
                BrowserQualificationState::Supported
            } else {
                BrowserQualificationState::Unknown
            },
            configuration: BrowserQualificationState::Supported,
            application: BrowserQualificationState::NotQualified,
        };
        macro_rules! cap {
            ($value:expr) => {
                Capability {
                    value: Some($value),
                    qualification: qualification.clone(),
                }
            };
        }
        Ok(SourceTraits {
            epoch: CapabilityEpoch(1),
            endpoint,
            binding: Some(root.binding.clone()),
            enumeration: cap!(EnumerationMode::NativeToken),
            comparator: cap!(comparator(endpoint)),
            continuation: cap!(CrossOperationContinuation::RestartOnly),
            positioning: cap!(Positioning::ForwardOnly),
            consistency: cap!(consistency(endpoint)),
            completion: cap!(CompletionSignal::IsTruncatedFalse),
            probe: cap!(ProbeSupport::None),
            identity: cap!(CrossOperationIdentity::None),
            lookup: cap!(NameLookup::ByteExact),
            hints: cap!(ChangeHints::None),
            containment: cap!(NamespaceContainment::PathPrecheckOnly),
            metadata: cap!(NaturalMetadata {
                size: true,
                modified: true,
                etag: true,
                native_identity: false
            }),
            completion_rule: CompletionRule::S3DispatchedBeforeExpiry,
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
        let mut cost = WorkCost::default();
        let result = async {
            if stop.operation != request.id || stop.canceled.is_cancelled() {
                return Err(failure(BrowserErrorCode::Cancelled));
            }
            request.limits.wall = request.limits.wall.min(LIST_DIRECTORY_ENVELOPE.wall_time());
            let account = Account::observation(&request.directory, request.binding.as_ref());
            let reservation = self.scheduler.reserve(
                account,
                LiveResources {
                    bytes: (std::mem::size_of::<S3Grant>() + LOCATOR_LIMITS.locator_bytes) as u64,
                    ..LiveResources::default()
                },
            )?;
            let started = Instant::now();
            let started_at = self.clock.now();
            if started_at >= request.reservation_deadline {
                return Err(limited(BrowserLimitReason::Deadline));
            }
            let grant = self.grant(&request, started_at, started + request.limits.wall)?;
            let use_vault = request.acquisition == BrowserLeaseAcquisition::FreshPerOperation;
            cost.authentications = u64::from(use_vault);
            let prepare = self.storage.prepare_s3_operation(grant.scope, use_vault);
            tokio::pin!(prepare);
            let expiry = tokio::select! {
                biased;
                () = stop.canceled.cancelled() => {
                    self.storage.cancel_operation(grant.scope.operation);
                    prepare.await
                }
                result = &mut prepare => result,
            }
            .map_err(|error| browser_failure(error.reason))?;
            let generation = if use_vault {
                let expires = expiry.map(|expiry| {
                    let left = expiry.duration_since(SystemTime::now()).unwrap_or_default();
                    let offset = u64::try_from(left.as_millis()).unwrap_or(u64::MAX);
                    Tick(self.clock.now().0.saturating_add(offset))
                });
                Some(Generation {
                    id: GenerationId(request.id.0),
                    expires,
                })
            } else {
                None
            };
            if stop.canceled.is_cancelled() {
                return Err(failure(BrowserErrorCode::Cancelled));
            }
            Ok((grant, reservation, generation, started_at))
        }
        .await;
        match result {
            Ok((grant, reservation, generation, started_at)) => Ok(Prepared {
                request,
                started_at,
                generation,
                grant,
                reservations: Box::new(reservation),
                preparation_cost: cost,
                reject_grant: release_idle_prepared,
            }),
            Err(failure) => Err(Box::new(PreparationFailure {
                operation: request.id,
                binding: request.binding,
                failure,
                cost,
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
        Ok(S3Operation {
            slice,
            grant,
            reservation,
            cost,
            stop,
            authority,
            scheduler: self.scheduler.clone(),
            cursor: None,
            exhausted: false,
            batches: 0,
            omissions: OmissionCounts::default(),
            end: None,
            last_at: None,
            outputs: OutputMonitor::default(),
        })
    }
}

pub(crate) struct S3Grant {
    storage: Arc<StorageAccess>,
    scope: RequestScope,
    locator: RemoteLocator,
    started_at: Tick,
    endpoint: EndpointKind,
}

impl Drop for S3Grant {
    fn drop(&mut self) {
        self.storage.cancel_operation(self.scope.operation);
    }
}

pub(crate) struct S3Operation {
    slice: OperationSlice,
    grant: S3Grant,
    reservation: Box<dyn RetainedOwnership>,
    cost: WorkCost,
    stop: StorageStop,
    authority: Arc<dyn OperationAuthority>,
    scheduler: Scheduler,
    cursor: Option<ListContinuation>,
    exhausted: bool,
    batches: u64,
    omissions: OmissionCounts,
    end: Option<EnumerationEndEvidence>,
    last_at: Option<Tick>,
    outputs: OutputMonitor,
}

impl S3Operation {
    async fn list_next(&mut self, demand: BatchDemand) -> Result<DriverStep, BrowserFailure> {
        if self.batches >= self.slice.limits.batches {
            return Err(limited(BrowserLimitReason::Requests));
        }
        let remaining = self.slice.limits.entries.saturating_sub(self.cost.entries) as usize;
        let row_bytes = std::mem::size_of::<NativeEntry>()
            + LOCATOR_LIMITS.raw_name_bytes
            + LOCATOR_LIMITS.metadata_bytes;
        let capacity = demand
            .entries
            .min(remaining)
            .min(demand.retained_bytes / row_bytes);
        if capacity == 0 {
            return Err(limited(if remaining == 0 {
                BrowserLimitReason::Entries
            } else {
                BrowserLimitReason::ResourceCapacity
            }));
        }
        let resources = LiveResources {
            bytes: (capacity * row_bytes) as u64,
            ..LiveResources::default()
        };
        let account = Account::observation(&self.slice.directory, self.slice.binding.as_ref());
        let payment = self.scheduler.reserve(account, resources)?;
        let admission = self.stop.admit_call()?;
        let ticket = self.authority.admit_request(
            &self.slice,
            RequestIntent {
                action: AccessAction::Enumerate,
                scope: NativeScope::Directory,
                attempt: 1,
                requested_deadline: self.slice.deadline,
                reserved_input_bytes: S3_LIST_WIRE_CEILING,
            },
        )?;
        let request = ListRequest {
            scope: self.grant.scope,
            directory: self.grant.locator.clone(),
            max_entries: capacity as u32,
            continuation: self.cursor.take(),
        };
        let storage = Arc::clone(&self.grant.storage);
        let call = storage.list_with_admission(request, Some(admission.clone()));
        tokio::pin!(call);
        let result = tokio::select! {
            biased;
            () = self.stop.canceled.cancelled() => {
                if self.stop.reason() != Some(StopReason::Rebinding) || !admission.dispatched() {
                    self.grant.storage.cancel_operation(self.grant.scope.operation);
                }
                call.await
            }
            result = &mut call => result,
        };
        let (outcome, usage) = match result {
            Ok(reply) => (Ok(reply.value), reply.usage),
            Err(error) => (Err(browser_failure(error.reason)), error.usage),
        };
        let cost = WorkCost {
            logical_requests: usage.logical_requests,
            physical_attempts: usage.physical_attempts,
            source_bytes: usage.wire_bytes,
            entries: outcome
                .as_ref()
                .map_or(0, |batch| u64::from(batch.inspected_entries)),
            ..WorkCost::default()
        };
        add_cost(&mut self.cost, cost);
        let publish = if self.stop.canceled.is_cancelled() {
            Err(failure(BrowserErrorCode::Cancelled))
        } else {
            outcome.as_ref().map(|_| ()).map_err(Clone::clone)
        };
        let decision = self.authority.complete_request(
            ticket,
            RequestOutcome {
                completed_at: self.authority.clock().now(),
                result: publish,
                cost,
            },
        );
        let evidence = match decision {
            CompletionDecision::Observed(observation) => observation.evidence,
            CompletionDecision::Refused(refused) => return Err(refused.failure),
            CompletionDecision::InvalidTicket(_) => {
                return Err(failure(BrowserErrorCode::Protocol));
            }
        };
        let batch = outcome?;
        self.batches += 1;
        self.cursor = batch.continuation;
        self.exhausted = self.cursor.is_none();
        self.last_at = Some(evidence.interval.end);
        let omissions = OmissionCounts {
            unrepresentable: u64::from(batch.unrepresentable_entries),
            ..OmissionCounts::default()
        };
        self.omissions.add(omissions);
        if self.exhausted && batch.entries.is_empty() {
            return Ok(self.protocol_end());
        }
        let entries = batch
            .entries
            .into_iter()
            .map(|entry| project(entry, self.grant.endpoint))
            .collect::<Result<_, _>>()?;
        Ok(DriverStep::Batch(NativeBatch {
            entries,
            scope: NativeScope::Directory,
            evidence,
            basis: CompletenessBasis::ServerReported,
            omissions,
            directory: DirectoryObservation::NotObservable,
            ownership: Box::new(PaidBatch::new(payment, self.outputs.clone(), resources)),
        }))
    }

    fn protocol_end(&mut self) -> DriverStep {
        let end = EnumerationEndEvidence {
            pass: self.slice.pass,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
            scope: NativeScope::Directory,
            interval: ObservationInterval {
                start: self.grant.started_at,
                end: self.last_at.unwrap_or_else(|| self.authority.clock().now()),
            },
            signal: CompletionSignal::IsTruncatedFalse,
            legal_protocol_end: true,
            all_dispatched_results_processed: true,
            binding_and_query_still_applicable: true,
            consistency: consistency(self.grant.endpoint),
            basis: CompletenessBasis::ServerReported,
            omissions: self.omissions,
        };
        self.end = Some(end.clone());
        DriverStep::End(end)
    }
}

impl NamespaceOperation for S3Operation {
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
        if self.exhausted {
            return self.protocol_end();
        }
        self.list_next(demand).await.unwrap_or_else(|error| {
            if error.code == BrowserErrorCode::Cancelled {
                DriverStep::Stopped
            } else {
                DriverStep::Failed(error)
            }
        })
    }

    async fn finish(self, reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        if matches!(reason, FinishReason::End)
            && self.end.is_some()
            && !self.stop.canceled.is_cancelled()
        {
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

fn comparator(endpoint: EndpointKind) -> BrowserComparator {
    if endpoint == EndpointKind::S3GeneralBucket {
        BrowserComparator::Utf8UnsignedBytes
    } else {
        BrowserComparator::NoGlobalOrder
    }
}

fn consistency(endpoint: EndpointKind) -> PageConsistency {
    if endpoint == EndpointKind::S3GeneralBucket {
        PageConsistency::PerKey
    } else {
        PageConsistency::Unknown
    }
}

fn project(entry: EntryObservation, endpoint: EndpointKind) -> Result<NativeEntry, BrowserFailure> {
    let name =
        RawName::new(entry.name.into_vec(), LOCATOR_LIMITS.raw_name_bytes).map_err(failure)?;
    let (kind, facet) = match entry.kind {
        EntryKind::File => (BrowserEntryKind::File, BrowserFacet::Object),
        EntryKind::Directory => (BrowserEntryKind::Prefix, BrowserFacet::Prefix),
        _ => return Err(browser_failure(StorageFailure::Protocol)),
    };
    let facts = entry.s3.unwrap_or_default();
    Ok(NativeEntry {
        key: RawKey {
            name,
            comparator: comparator(endpoint),
            facet,
        },
        kind,
        identity: None,
        size: facts.length,
        modified: facts.modified.map(|value| BrowserModifiedTime {
            unix_seconds: value.unix_seconds,
            nanoseconds: value.nanoseconds,
            precision: match value.fractional_digits {
                0 => BrowserTimePrecision::Seconds,
                1..=3 => BrowserTimePrecision::Milliseconds,
                _ => BrowserTimePrecision::Nanoseconds,
            },
        }),
        etag: facts.etag,
    })
}
