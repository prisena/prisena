//! WP5's native-only S3 namespace driver. WP7/WP9 own application activation
//! and root lifecycle migration; the existing RootSource is unchanged.

pub(crate) mod access;
mod funding;
pub(crate) mod refresh;
pub(crate) mod transport;
mod xml;

use access::LeaseSource;
pub(crate) use funding::Reserve;
use transport::{HttpBody, HttpTransport, NativeHttp};

use crate::remote_discovery::{
    MAX_KEY_BYTES, MAX_RESPONSE_BYTES, MAX_TOKEN_BYTES, REQUEST_ATTEMPTS, REQUEST_TIMEOUT,
    S3DiscoveryClient,
};
use crate::workspace_browser::{contract::*, wire::*};
use access::{AcquiredLease, remote_failure};
use funding::Paid;
use refresh::{EndpointHealth, HealthPermit};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::time::Duration;
use transport::AttemptBody;

fn failure(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: None,
    }
}
fn limited(axis: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(axis),
    }
}

const AWS_COMPLETENESS_PROFILE: &str = "aws-s3-general-list-objects-v2";

/// Source ceilings narrow a resolved BrowserPolicy; original-account
/// reservation still precedes all credential work.
#[derive(Clone, Copy)]
pub(crate) struct S3Policy {
    pub input: ProtocolInputLimits,
    pub locator: LocatorLimits,
    pub native_page_entries: usize,
    pub capability_epoch: CapabilityEpoch,
    pub policy_epoch: PolicyEpoch,
    pub backoff_max: Duration,
    pub health_capacity: usize,
}

impl S3Policy {
    pub fn from_policy(
        policy: &crate::workspace_browser::policy::Policy,
        capability_epoch: CapabilityEpoch,
    ) -> Result<Self, BrowserFailure> {
        let mut input = policy.protocol;
        input.body_bytes = input.body_bytes.min(MAX_RESPONSE_BYTES);
        input.packet_bytes = input.packet_bytes.min(input.body_bytes);
        input.line_bytes = input.line_bytes.min(input.body_bytes);
        input.native_continuation_bytes = input.native_continuation_bytes.min(MAX_TOKEN_BYTES);
        let mut locator = policy.locators;
        locator.raw_name_bytes = locator.raw_name_bytes.min(MAX_KEY_BYTES);
        locator.locator_bytes = locator.locator_bytes.min(MAX_KEY_BYTES);
        locator.depth = locator.depth.min(32);
        let result = Self {
            input,
            locator,
            native_page_entries: policy
                .projection
                .native_batch
                .count
                .min(input.collection_items)
                .min(1000),
            capability_epoch,
            policy_epoch: policy.epoch,
            backoff_max: policy.calibration.backoff_max,
            health_capacity: policy.projection.directories.count,
        };
        result.validate()?;
        Ok(result)
    }

    fn xml(self, items: usize, body: usize, retained: usize) -> xml::XmlLimits {
        xml::XmlLimits {
            body,
            element: self.input.packet_bytes,
            text: self.input.line_bytes,
            items,
            name: self.locator.raw_name_bytes.min(MAX_KEY_BYTES),
            metadata: self.locator.metadata_bytes,
            token: self.input.native_continuation_bytes.min(MAX_TOKEN_BYTES),
            depth: self.locator.depth,
            retained,
        }
    }

    fn validate(self) -> Result<(), BrowserFailure> {
        if self.native_page_entries == 0
            || self.backoff_max.is_zero()
            || self.health_capacity == 0
            || self.native_page_entries > 1000
            || self.input.collection_items < self.native_page_entries
            || self.input.body_bytes == 0
            || self.input.body_bytes > MAX_RESPONSE_BYTES
            || self.input.packet_bytes == 0
            || self.input.packet_bytes > self.input.body_bytes
            || self.input.line_bytes == 0
            || self.input.line_bytes > self.input.body_bytes
            || self.input.native_continuation_bytes == 0
            || self.locator.locator_bytes == 0
            || self.locator.raw_name_bytes == 0
            || self.locator.depth < 3
            || self.locator.depth > 32
        {
            return Err(limited(BrowserLimitReason::ProtocolInput));
        }
        Ok(())
    }
}

struct StopState {
    operation: OperationId,
    reason: AtomicU8,
    wake: tokio::sync::Notify,
}

#[derive(Clone)]
pub(crate) struct S3Stop(Arc<StopState>);

impl S3Stop {
    fn is_stopped(&self) -> bool {
        self.0.reason.load(Ordering::Acquire) != 0
    }
    fn permits_checkpoint_transfer(&self) -> bool {
        // No stop, Deadline, and Capacity preserve a previously committed
        // checkpoint after the current request has drained.
        matches!(self.0.reason.load(Ordering::Acquire), 0 | 4 | 6)
    }
    fn check(&self) -> Result<(), BrowserFailure> {
        match self.0.reason.load(Ordering::Acquire) {
            0 => Ok(()),
            3 => Err(failure(BrowserErrorCode::Revoked)),
            4 => Err(failure(BrowserErrorCode::OperationExpired)),
            6 => Err(limited(BrowserLimitReason::ResourceCapacity)),
            _ => Err(failure(BrowserErrorCode::Cancelled)),
        }
    }
}

impl StopHandle for S3Stop {
    fn request_stop(&self, reason: StopReason) {
        let value = match reason {
            StopReason::Cancelled => 1,
            StopReason::OwnerReleased => 2,
            StopReason::Revoked => 3,
            StopReason::Deadline => 4,
            StopReason::Rebinding => 5,
            StopReason::Capacity => 6,
        };
        let hard = !matches!(reason, StopReason::Deadline | StopReason::Capacity);
        let _ = self
            .0
            .reason
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                match current {
                    0 => Some(value),
                    3 => None, // Revocation is never weakened by a later stop.
                    4 | 6 if hard => Some(value),
                    _ if reason == StopReason::Revoked => Some(value),
                    _ => None,
                }
            });
        self.0.wake.notify_waiters();
    }
}

pub(crate) struct S3Driver<L, T = NativeHttp> {
    identity: Arc<()>,
    source: L,
    transport: Arc<T>,
    root: DirectoryBinding,
    policy: S3Policy,
    clock: Arc<dyn BrowserClock>,
    reserve: Reserve,
    health: Arc<EndpointHealth>,
}

/// Move-only, no Debug/serde. Private fields freeze prepare/begin correlation.
pub(crate) struct S3Grant {
    driver: Arc<()>,
    lease: AcquiredLease,
    request: PreparationRequest,
    started_at: Tick,
    stop: S3Stop,
    paid: Paid,
    checkpoint_bound: usize,
    health: HealthPermit,
}

#[derive(Clone, PartialEq, Eq)]
struct ContinuationScope {
    directory: DirectoryBinding,
    binding: Option<BindingRevision>,
    query: BrowserQuery,
    scope: NativeScope,
    pass: PassId,
    capability: CapabilityEpoch,
    policy: PolicyEpoch,
}

impl ContinuationScope {
    fn of(slice: &OperationSlice) -> Self {
        Self {
            directory: slice.directory.clone(),
            binding: slice.binding.clone(),
            query: slice.query.clone(),
            scope: slice.scope.clone(),
            pass: slice.pass,
            capability: slice.capability_epoch,
            policy: slice.policy_epoch,
        }
    }
}

fn correlation_bytes(
    directory: &DirectoryBinding,
    binding: Option<&BindingRevision>,
    query: &BrowserQuery,
    scope: &NativeScope,
) -> usize {
    directory.locator.len()
        + directory.root.0.len()
        + query.name_filter.as_ref().map_or(0, String::len)
        + binding.map_or(0, |binding| {
            binding.connection.len()
                + binding.revision.len()
                + binding.binding.len()
                + binding.endpoint.len()
        })
        + match scope {
            NativeScope::KeyRange { after, through } => after
                .iter()
                .chain(through)
                .map(|key| key.name.bytes().len())
                .sum(),
            _ => 0,
        }
}

fn checkpoint_bytes(scope_bytes: usize, token_capacity: usize, last_key_bytes: usize) -> usize {
    size_of::<S3Continuation>()
        + Paid::owner_bytes()
        + scope_bytes
        + token_capacity
        + last_key_bytes
}

/// One-use native checkpoint, never exposed as a ViewCursor or raw token.
pub(crate) struct S3Continuation {
    scope: ContinuationScope,
    token: String,
    last_key: Option<RawKey>,
    interval: ObservationInterval,
    omissions: OmissionCounts,
    _paid: Paid,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct S3Accounting {
    pub native_batches: u64,
    pub parser_peak_capacity: usize,
    pub omissions: OmissionCounts,
    pub failed_attempt_omissions: OmissionCounts,
    pub cost: WorkCost,
}

pub(crate) struct S3Operation<T> {
    health: HealthPermit,
    idle_deadline: Option<Tick>,
    slice: OperationSlice,
    client: Arc<S3DiscoveryClient>,
    transport: Arc<T>,
    endpoint: EndpointKind,
    policy: S3Policy,
    clock: Arc<dyn BrowserClock>,
    authority: Arc<dyn OperationAuthority>,
    stop: S3Stop,
    reserve: Reserve,
    checkpoint_bound: usize,
    continuation: Option<S3Continuation>,
    start_after: Option<Vec<u8>>,
    last_key: Option<RawKey>,
    prefix: Vec<u8>,
    interval: Option<ObservationInterval>,
    end: Option<EnumerationEndEvidence>,
    terminal: bool,
    accounting: S3Accounting,
    pass_omissions: OmissionCounts,
    // Drop every owned buffer before returning its original reservation.
    paid: Paid,
    reservations: Box<dyn RetainedOwnership>,
}

impl<L: LeaseSource, T: HttpTransport> S3Driver<L, T> {
    pub fn new(
        source: L,
        transport: T,
        root: DirectoryBinding,
        policy: S3Policy,
        clock: Arc<dyn BrowserClock>,
        reserve: Reserve,
    ) -> Result<Self, BrowserFailure> {
        policy.validate()?;
        if !matches!(
            source.endpoint(),
            EndpointKind::S3GeneralBucket
                | EndpointKind::S3DirectoryBucket
                | EndpointKind::S3Compatible
        ) {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        let binding = source.binding();
        if !root.locator.is_empty()
            || source.prefix().len() > MAX_KEY_BYTES
            || root.root.validate().is_err()
            || [
                &binding.connection,
                &binding.revision,
                &binding.binding,
                &binding.endpoint,
            ]
            .iter()
            .any(|id| id.is_empty() || id.len() > MAX_BROWSER_REFERENCE_BYTES)
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        Ok(Self {
            identity: Arc::new(()),
            source,
            transport: Arc::new(transport),
            root,
            policy,
            clock,
            reserve,
            health: EndpointHealth::unshared(policy.backoff_max),
        })
    }

    pub fn share_endpoint_health(
        mut self,
        process_reserve: Reserve,
    ) -> Result<Self, BrowserFailure> {
        self.health = EndpointHealth::shared(self.source.binding(), self.policy, &process_reserve)?;
        Ok(self)
    }

    pub fn lease_acquisition(&self) -> BrowserLeaseAcquisition {
        self.source.acquisition()
    }

    fn validate_directory(&self, directory: &DirectoryBinding) -> Result<(), BrowserFailure> {
        if directory.expected_identity.is_some() {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        if directory.owner != self.root.owner
            || directory.root != self.root.root
            || directory.mount_epoch != self.root.mount_epoch
            || directory.locator.len() > self.policy.locator.locator_bytes
            || self
                .source
                .prefix()
                .len()
                .saturating_add(directory.locator.len())
                > MAX_KEY_BYTES
            || (!directory.locator.is_empty() && !directory.locator.ends_with(b"/"))
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        Ok(())
    }

    /// Prepare applies this source conversion before freezing the Slice.
    /// Sparse pages still reserve full Vec capacity. Keep the largest
    /// payable page/entry allowance, including both live checkpoints.
    pub fn fit_request_limits(
        &self,
        request: &mut PreparationRequest,
    ) -> Result<(), BrowserFailure> {
        if request.purpose == OperationPurpose::Reconcile {
            refresh::fit_refresh(request, self.policy.native_page_entries);
            return self.reservation(request).map(|_| ());
        }
        let original = request.limits;
        let mut low = 1;
        let mut high = original
            .batches
            .min(original.logical_requests)
            .min(original.physical_attempts);
        let mut best = None;
        while low <= high {
            let batches = low + (high - low) / 2;
            request.limits.batches = batches;
            request.limits.entries = original
                .entries
                .min(batches.saturating_mul(self.policy.native_page_entries as u64));
            if self.reservation(request).is_ok() {
                best = Some(request.limits);
                let Some(next) = batches.checked_add(1) else {
                    break;
                };
                low = next;
            } else {
                high = batches - 1;
            }
        }
        request.limits = best.unwrap_or(original);
        best.map(|_| ())
            .ok_or_else(|| limited(BrowserLimitReason::Bytes))
    }

    fn reservation(&self, request: &PreparationRequest) -> Result<(usize, usize), BrowserFailure> {
        let retained = usize::try_from(request.limits.retained_bytes)
            .map_err(|_| limited(BrowserLimitReason::Bytes))?;
        let entries = usize::try_from(request.limits.entries)
            .map_err(|_| limited(BrowserLimitReason::Entries))?;
        let batches = usize::try_from(request.limits.batches)
            .map_err(|_| limited(BrowserLimitReason::Bytes))?;
        // A sparse or even empty server page still owns the requested
        // Vec capacity. Both scope and Qualified.scope each own two raw
        // names. Pay every transferable batch, not just populated entries.
        let batch_capacity = entries
            .min(self.policy.native_page_entries)
            .checked_mul(size_of::<NativeEntry>())
            .and_then(|bytes| {
                bytes.checked_add(4 * self.policy.locator.raw_name_bytes.min(MAX_KEY_BYTES))
            })
            .and_then(|bytes| bytes.checked_add(size_of::<NativeBatch>()))
            .and_then(|bytes| {
                bytes.checked_add(AWS_COMPLETENESS_PROFILE.len() + 2 * size_of::<Paid>())
            })
            .and_then(|bytes| bytes.checked_mul(batches))
            .ok_or_else(|| limited(BrowserLimitReason::Bytes))?;
        let request_bytes = correlation_bytes(
            &request.directory,
            request.binding.as_ref(),
            &request.query,
            &request.scope,
        );
        let checkpoint_bound = checkpoint_bytes(
            request_bytes,
            self.policy
                .input
                .native_continuation_bytes
                .min(MAX_TOKEN_BYTES),
            self.policy.locator.raw_name_bytes.min(MAX_KEY_BYTES),
        );
        // Prepared/request correlation, cursor comparison/replacement and
        // working raw key/token copies coexist at their ownership cuts.
        let bookkeeping = request_bytes * 4
            + 4 * MAX_TOKEN_BYTES
            + 8 * MAX_KEY_BYTES
            + size_of::<S3Grant>()
            + size_of::<S3Continuation>()
            + size_of::<S3Operation<T>>();
        // Reserve the whole Slice, including ALL transferred pages and
        // its bounded checkpoint, before acquiring a credential.
        let reservation = self
            .policy
            .xml(entries, self.policy.input.body_bytes, retained)
            .reservation()
            .and_then(|bytes| bytes.checked_add(batch_capacity))
            .and_then(|bytes| bytes.checked_add(bookkeeping))
            .ok_or_else(|| limited(BrowserLimitReason::Bytes))?;
        // The old/new small checkpoints can coexist during replacement.
        // Their original-account reservations are separate from the large
        // parser/result owner and are obtained before copying each cursor.
        if reservation
            .checked_add(2 * checkpoint_bound)
            .is_none_or(|total| total > retained)
        {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        Ok((reservation, checkpoint_bound))
    }

    fn validate_request(
        &self,
        request: &PreparationRequest,
        stop: &S3Stop,
    ) -> Result<(), BrowserFailure> {
        self.validate_directory(&request.directory)?;
        if self.source.endpoint() == EndpointKind::S3DirectoryBucket {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        stop.check()?;
        if request
            .query
            .name_filter
            .as_ref()
            .is_some_and(|filter| filter.len() > MAX_BROWSER_TEXT_BYTES)
        {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        if request.capability_epoch.0 == 0 || request.policy_epoch != self.policy.policy_epoch {
            return Err(failure(BrowserErrorCode::ContinuationInvalid));
        }
        if stop.0.operation != request.id
            || request.owner != request.directory.owner
            || request.binding.as_ref() != Some(self.source.binding())
            || request.completion_rule != CompletionRule::S3DispatchedBeforeExpiry
            || !self.source.accepts_acquisition(request.acquisition)
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        match &request.scope {
            NativeScope::Directory => {}
            NativeScope::KeyRange { after, through }
                if self.source.endpoint() == EndpointKind::S3GeneralBucket =>
            {
                for key in after.iter().chain(through.iter()) {
                    validate_key(key, self.policy.locator.raw_name_bytes)?;
                }
                if let (Some(after), Some(through)) = (after, through)
                    && key_cmp(after, through) != std::cmp::Ordering::Less
                {
                    return Err(failure(BrowserErrorCode::UnsupportedPath));
                }
            }
            _ => return Err(failure(BrowserErrorCode::UnsupportedPath)),
        }
        if self.clock.now() >= request.reservation_deadline {
            return Err(failure(BrowserErrorCode::OperationExpired));
        }
        if request.limits.wall.is_zero()
            || request.limits.logical_requests == 0
            || request.limits.physical_attempts == 0
            || request.limits.entries == 0
            || request.limits.batches == 0
            || request.limits.source_bytes == 0
        {
            return Err(limited(BrowserLimitReason::Requests));
        }
        Ok(())
    }
}

impl<L: LeaseSource, T: HttpTransport> NamespaceDriver for S3Driver<L, T> {
    type Grant = S3Grant;
    type Stop = S3Stop;
    type Continuation = S3Continuation;
    type Operation = S3Operation<T>;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.validate_directory(parent)?;
        if entry.kind != BrowserEntryKind::Prefix
            || entry.key.facet != BrowserFacet::Prefix
            || !entry.key.name.bytes().ends_with(b"/")
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        validate_key_structure(&entry.key, self.policy.locator.raw_name_bytes)?;
        let comparator = if self.source.endpoint() == EndpointKind::S3GeneralBucket {
            BrowserComparator::Utf8UnsignedBytes
        } else {
            BrowserComparator::NoGlobalOrder
        };
        if entry.key.comparator != comparator {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        BoundedLocator::joined(
            &parent.locator,
            b"",
            entry.key.name.bytes(),
            self.policy.locator,
        )
    }

    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.validate_directory(parent)?;
        validate_key_structure(&entry.key, self.policy.locator.raw_name_bytes)?;
        BoundedLocator::joined(
            &parent.locator,
            b"",
            entry.key.name.bytes(),
            self.policy.locator,
        )
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.validate_directory(directory)?;
        let endpoint = self.source.endpoint();
        let aws = endpoint == EndpointKind::S3GeneralBucket;
        let directory_bucket = endpoint == EndpointKind::S3DirectoryBucket;
        let qualification = BrowserQualification {
            reason: if directory_bucket {
                Some(BrowserQualificationReason::DirectoryBucketNotQualified)
            } else if endpoint == EndpointKind::S3Compatible {
                Some(BrowserQualificationReason::CompatibleEndpointConsistencyUnknown)
            } else {
                None
            },
            client: if directory_bucket {
                BrowserQualificationState::Unsupported
            } else {
                BrowserQualificationState::Supported
            },
            server: if aws {
                BrowserQualificationState::Supported
            } else {
                BrowserQualificationState::Unknown
            },
            // v1 explicitly excludes this profile; ordinary AWS support is
            // only awaiting application acceptance, not a configuration ban.
            configuration: if directory_bucket {
                BrowserQualificationState::NotQualified
            } else {
                BrowserQualificationState::Supported
            },
            // Driver/library evidence is not native application acceptance.
            application: BrowserQualificationState::NotQualified,
        };
        macro_rules! cap {
            ($value:expr) => {
                Capability {
                    value: $value,
                    qualification: qualification.clone(),
                }
            };
        }
        Ok(SourceTraits {
            epoch: self.policy.capability_epoch,
            endpoint,
            binding: Some(self.source.binding().clone()),
            enumeration: cap!(Some(EnumerationMode::NativeToken)),
            comparator: cap!(if aws {
                Some(BrowserComparator::Utf8UnsignedBytes)
            } else if directory_bucket {
                Some(BrowserComparator::NoGlobalOrder)
            } else {
                None
            }),
            continuation: cap!(Some(CrossOperationContinuation::ValidatedToken)),
            positioning: cap!(Some(if aws {
                Positioning::StartAfter
            } else {
                Positioning::ForwardOnly
            })),
            consistency: cap!(Some(if aws {
                PageConsistency::PerKey
            } else {
                PageConsistency::Unknown
            })),
            completion: cap!(Some(CompletionSignal::IsTruncatedFalse)),
            probe: Capability {
                value: Some(ProbeSupport::None),
                qualification: BrowserQualification {
                    client: BrowserQualificationState::Unsupported,
                    ..qualification.clone()
                },
            },
            identity: cap!(Some(CrossOperationIdentity::None)),
            lookup: cap!(Some(NameLookup::ByteExact)),
            hints: cap!(Some(ChangeHints::None)),
            containment: cap!(Some(if aws {
                NamespaceContainment::ServerEnforcedNamespace
            } else {
                NamespaceContainment::Unknown
            })),
            metadata: cap!(Some(NaturalMetadata {
                size: true,
                modified: true,
                etag: true,
                native_identity: false
            })),
            completion_rule: CompletionRule::S3DispatchedBeforeExpiry,
        })
    }

    fn new_stop_handle(&self, operation: OperationId) -> S3Stop {
        S3Stop(Arc::new(StopState {
            operation,
            reason: AtomicU8::new(0),
            wake: tokio::sync::Notify::new(),
        }))
    }

    async fn prepare(
        &self,
        mut request: PreparationRequest,
        stop: S3Stop,
    ) -> PreparationResult<Prepared<S3Grant>> {
        let mut cost = WorkCost::default();
        let result = async {
            self.validate_request(&request, &stop)?;
            self.fit_request_limits(&mut request)?;
            let (reservation, checkpoint_bound) = self.reservation(&request)?;
            let paid = Paid::new((self.reserve)(reservation as u64)?);
            let started_at = self.clock.now();
            if started_at >= request.reservation_deadline {
                return Err(failure(BrowserErrorCode::OperationExpired));
            }
            stop.check()?;
            let health = self.health.admit(request.id, self.clock.now())?;
            // Never discard this future on stop/deadline. Its caller must
            // retain funding until the credential resolution actually exits.
            let lease = self
                .source
                .acquire_for(request.acquisition, &mut cost)
                .await?;
            if lease.client.connect_timeout() > request.limits.connect {
                return Err(limited(BrowserLimitReason::Deadline));
            }
            stop.check()?;
            let wall = u64::try_from(request.limits.wall.as_millis())
                .map_err(|_| limited(BrowserLimitReason::Deadline))?;
            if started_at
                .0
                .checked_add(wall)
                .is_none_or(|end| self.clock.now().0 >= end)
            {
                return Err(failure(BrowserErrorCode::OperationExpired));
            }
            lease
                .client
                .authorize_browser_attempt()
                .map_err(remote_failure)?;
            Ok((started_at, lease, paid, checkpoint_bound, health))
        }
        .await;
        match result {
            Ok((started_at, lease, paid, checkpoint_bound, health)) => Ok(Prepared {
                reject_grant: crate::workspace_browser::contract::release_idle_prepared,
                generation: Some(lease.generation),
                started_at,
                grant: S3Grant {
                    driver: Arc::clone(&self.identity),
                    lease,
                    request: request.clone(),
                    started_at,
                    stop,
                    paid: paid.clone(),
                    checkpoint_bound,
                    health,
                },
                request,
                reservations: Box::new(paid),
                preparation_cost: cost,
            }),
            Err(error) => Err(Box::new(PreparationFailure {
                directory_observation: None,
                operation: request.id,
                binding: request.binding,
                failure: error,
                cost,
                retained: None,
            })),
        }
    }

    fn begin(
        &self,
        prepared: PreparedOperation<S3Grant>,
        work: NamespaceWork<S3Continuation>,
        stop: S3Stop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<S3Operation<T>> {
        let result = (|| {
            let slice = &prepared.slice;
            let grant = &prepared.grant;
            if !Arc::ptr_eq(&self.identity, &grant.driver)
                || !Arc::ptr_eq(&stop.0, &grant.stop.0)
                || !grant_matches(grant, slice)
            {
                return Err(failure(BrowserErrorCode::UnsupportedPath));
            }
            stop.check()?;
            if self.clock.now() >= slice.deadline {
                return Err(failure(BrowserErrorCode::OperationExpired));
            }
            let expected_after = match &slice.scope {
                NativeScope::KeyRange { after, .. } => after.as_ref(),
                _ => None,
            };
            match &work {
                NamespaceWork::Enumerate(EnumerationStart::Beginning)
                    if expected_after.is_none() =>
                {
                    Ok(())
                }
                NamespaceWork::Enumerate(EnumerationStart::StartAfter(key))
                    if self.source.endpoint() == EndpointKind::S3GeneralBucket
                        && expected_after == Some(key) =>
                {
                    validate_key(key, self.policy.locator.raw_name_bytes)
                }
                NamespaceWork::Enumerate(EnumerationStart::Continuation(cursor))
                    if cursor.scope == ContinuationScope::of(slice) =>
                {
                    Ok(())
                }
                NamespaceWork::Enumerate(EnumerationStart::Continuation(_)) => {
                    Err(failure(BrowserErrorCode::ContinuationInvalid))
                }
                _ => Err(failure(BrowserErrorCode::UnsupportedPath)),
            }
        })();
        if let Err(error) = result {
            return Err(prepared.reject(error));
        }
        let (slice, grant, reservations, preparation_cost) = prepared.into_parts();
        let mut prefix = self.source.prefix().to_vec();
        prefix.extend_from_slice(&slice.directory.locator);
        let (continuation, start_after, last_key, interval, omissions) = match work {
            NamespaceWork::Enumerate(EnumerationStart::Continuation(cursor)) => {
                let last = cursor.last_key.clone();
                let interval = cursor.interval;
                let omissions = cursor.omissions;
                (Some(cursor), None, last, Some(interval), omissions)
            }
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(key)) => (
                None,
                Some(absolute_key(&prefix, &key)),
                Some(key),
                None,
                OmissionCounts::default(),
            ),
            _ => (None, None, None, None, OmissionCounts::default()),
        };
        Ok(S3Operation {
            health: grant.health,
            slice,
            client: grant.lease.client,
            transport: Arc::clone(&self.transport),
            endpoint: self.source.endpoint(),
            policy: self.policy,
            clock: Arc::clone(&self.clock),
            idle_deadline: None,
            authority,
            stop,
            paid: grant.paid,
            reservations,
            reserve: Arc::clone(&self.reserve),
            checkpoint_bound: grant.checkpoint_bound,
            continuation,
            start_after,
            last_key,
            prefix,
            interval,
            end: None,
            terminal: false,
            accounting: S3Accounting {
                cost: preparation_cost,
                ..S3Accounting::default()
            },
            pass_omissions: omissions,
        })
    }
}

fn grant_matches(grant: &S3Grant, slice: &OperationSlice) -> bool {
    let request = &grant.request;
    let deadline = u64::try_from(request.limits.wall.as_millis())
        .ok()
        .and_then(|wall| grant.started_at.0.checked_add(wall));
    let cleanup = u64::try_from(request.cleanup.grace.as_millis())
        .ok()
        .and_then(|grace| deadline?.checked_add(grace));
    request.id == slice.id
        && request.owner == slice.owner
        && request.pass == slice.pass
        && request.binding == slice.binding
        && request.directory == slice.directory
        && request.scope == slice.scope
        && request.query == slice.query
        && request.purpose == slice.purpose
        && request.limits == slice.limits
        && deadline == Some(slice.deadline.0)
        && slice.generation == Some(grant.lease.generation)
        && request.capability_epoch == slice.capability_epoch
        && request.policy_epoch == slice.policy_epoch
        && request.completion_rule == slice.completion_rule
        && request.cleanup.calls == slice.cleanup.calls
        && request.cleanup.bytes == slice.cleanup.bytes
        && request.cleanup.tasks == slice.cleanup.tasks
        && cleanup == Some(slice.cleanup.deadline.0)
}

fn validate_key(key: &RawKey, maximum: usize) -> Result<(), BrowserFailure> {
    if key.comparator != BrowserComparator::Utf8UnsignedBytes {
        return Err(failure(BrowserErrorCode::UnsupportedPath));
    }
    validate_key_structure(key, maximum)
}

fn validate_key_structure(key: &RawKey, maximum: usize) -> Result<(), BrowserFailure> {
    let component = if key.facet == BrowserFacet::Prefix {
        key.name
            .bytes()
            .strip_suffix(b"/")
            .ok_or_else(|| failure(BrowserErrorCode::UnsupportedPath))?
    } else {
        key.name.bytes()
    };
    if key.name.bytes().len() > maximum.min(MAX_KEY_BYTES)
        || (key.facet != BrowserFacet::Prefix && component.is_empty())
        || component.contains(&b'/')
        || !matches!(key.facet, BrowserFacet::Object | BrowserFacet::Prefix)
    {
        return Err(failure(BrowserErrorCode::UnsupportedPath));
    }
    Ok(())
}

fn key_cmp(left: &RawKey, right: &RawKey) -> std::cmp::Ordering {
    left.name.bytes().cmp(right.name.bytes())
}
fn absolute_key(prefix: &[u8], key: &RawKey) -> Vec<u8> {
    prefix.iter().chain(key.name.bytes()).copied().collect()
}

impl<T: HttpTransport> S3Operation<T> {
    fn live(&self) -> Result<(), BrowserFailure> {
        self.stop.check()?;
        if self.clock.now() >= self.slice.deadline {
            return Err(failure(BrowserErrorCode::OperationExpired));
        }
        Ok(())
    }

    fn completion(&self) -> Result<(), BrowserFailure> {
        self.live()?;
        if !self.client.admit_completion() {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        Ok(())
    }

    fn basis(&self, scope: NativeScope) -> CompletenessBasis {
        if self.endpoint == EndpointKind::S3GeneralBucket {
            CompletenessBasis::Qualified {
                profile: AWS_COMPLETENESS_PROFILE.into(),
                scope,
            }
        } else {
            CompletenessBasis::ServerReported
        }
    }

    async fn fetch(
        &mut self,
        demand: BatchDemand,
    ) -> Result<(xml::Page, ObservationEvidence), BrowserFailure> {
        self.live()?;
        if self.accounting.cost.logical_requests >= self.slice.limits.logical_requests
            || self.accounting.native_batches >= self.slice.limits.batches
        {
            return Err(limited(BrowserLimitReason::Requests));
        }
        let retained = demand
            .retained_bytes
            .min(usize::try_from(self.slice.limits.retained_bytes).unwrap_or(usize::MAX))
            .min(self.policy.input.decoded_bytes);
        let mut attempts = 0;
        loop {
            self.live()?;
            self.health.check_dispatch(self.clock.now())?;
            let remaining_entries = self
                .slice
                .limits
                .entries
                .saturating_sub(self.accounting.cost.entries);
            let items = demand
                .entries
                .min(self.policy.native_page_entries)
                .min(usize::try_from(remaining_entries).unwrap_or(usize::MAX));
            if items == 0 {
                return Err(limited(BrowserLimitReason::Entries));
            }
            self.client
                .authorize_browser_attempt()
                .map_err(remote_failure)?;
            if self.accounting.cost.physical_attempts >= self.slice.limits.physical_attempts {
                return Err(limited(BrowserLimitReason::Requests));
            }
            let remaining_bytes = self
                .slice
                .limits
                .source_bytes
                .saturating_sub(self.accounting.cost.source_bytes);
            let maximum = remaining_bytes.min(self.policy.input.body_bytes as u64);
            if maximum == 0 {
                return Err(limited(BrowserLimitReason::Bytes));
            }
            let limits = self.policy.xml(items, maximum as usize, retained);
            // Admit all possible allocations before sending the request.
            let parser = xml::ListParser::new(limits, &self.prefix)?;
            let mut request = self
                .client
                .browser_list_request(
                    &self.slice.directory.locator,
                    items,
                    self.start_after.as_deref(),
                    self.continuation.as_ref().map(|c| c.token.as_str()),
                )
                .map_err(remote_failure)?;
            attempts += 1;
            let ticket = self.authority.admit_request(
                &self.slice,
                RequestIntent {
                    action: if self.slice.purpose == OperationPurpose::Reconcile {
                        AccessAction::RevalidateRange
                    } else {
                        AccessAction::Enumerate
                    },
                    scope: self.slice.scope.clone(),
                    attempt: attempts,
                    requested_deadline: self.slice.deadline,
                    reserved_input_bytes: maximum,
                },
            )?;
            let mut cost = WorkCost::default();
            let mut retry_after = None;
            let mut sink = AttemptBody {
                parser: Some(parser),
                bytes: 0,
                late_bytes: 0,
                maximum,
                stopped: &self.stop,
                client: &self.client,
            };
            let dispatch = self.live().and_then(|()| {
                self.health.check_dispatch(self.clock.now())?;
                self.client
                    .authorize_browser_attempt()
                    .map_err(remote_failure)
            });
            let result = if let Err(error) = dispatch {
                Err(error)
            } else {
                *request.timeout_mut() = Some(
                    Duration::from_millis(ticket.deadline.0.saturating_sub(self.clock.now().0))
                        .min(REQUEST_TIMEOUT),
                );
                cost.physical_attempts = 1;
                cost.logical_requests = u64::from(attempts == 1);
                cost.retries = u64::from(attempts > 1);
                // The selected reqwest transport owns its timeout/drain.
                // TCP + TLS has its own connector budget. The whole LIST
                // keeps the ticket/request timeout, including a slow response.
                match self.transport.execute(&self.client, request).await {
                    Err(error) => Err(error),
                    Ok(mut response) => {
                        if matches!(response.status, 429 | 503) {
                            retry_after = response
                                .retry_after
                                .map(|delay| delay.min(self.policy.backoff_max));
                        }
                        if response.status != 200 {
                            sink.parser = None;
                        }
                        let status = http_status(response.status, self.continuation.is_some());
                        let throttled = matches!(response.status, 429 | 503);
                        let body = if response.length.is_some_and(|length| length > maximum) {
                            Err(limited(BrowserLimitReason::ProtocolInput))
                        } else {
                            let mut result = Ok(());
                            loop {
                                match response.body.read(&mut sink).await {
                                    Ok(true) => {}
                                    Ok(false) => break,
                                    Err(error) => {
                                        result = Err(error);
                                        break;
                                    }
                                }
                            }
                            result
                        };
                        // An error body never erases an observed throttle or
                        // its Retry-After. Read only up to the existing bound,
                        // then drop the body under S3's local-close profile.
                        if throttled { status } else { body.and(status) }
                    }
                }
            };
            cost.source_bytes = sink.bytes;
            cost.late_bytes = sink.late_bytes;
            let mut attempt_omissions = sink
                .parser
                .as_ref()
                .map_or_else(OmissionCounts::default, |parser| parser.omissions);
            if let Some(parser) = &sink.parser {
                cost.entries = parser.items_seen();
                cost.decoded_bytes = parser.peak_capacity as u64;
                self.accounting.parser_peak_capacity = self
                    .accounting
                    .parser_peak_capacity
                    .max(parser.peak_capacity);
            }
            let parser = sink.parser.take();
            let mut result = result.and_then(|()| {
                let parsed = parser
                    .ok_or_else(|| failure(BrowserErrorCode::Protocol))?
                    .finish();
                let peak = match &parsed {
                    Ok(page) => {
                        attempt_omissions = page.omissions;
                        page.peak_capacity
                    }
                    Err(page) => {
                        attempt_omissions = page.omissions;
                        page.peak_capacity
                    }
                };
                cost.decoded_bytes = peak as u64;
                self.accounting.parser_peak_capacity =
                    self.accounting.parser_peak_capacity.max(peak);
                parsed.map_err(|page| page.failure)
            });
            if let Ok(page) = &mut result {
                cost.entries = page.items;
                if let Err(error) = self.validate_page(page) {
                    result = Err(error);
                }
            }
            if let Err(error) = self.completion() {
                result = Err(error);
            }
            let outcome = RequestOutcome {
                completed_at: self.clock.now(),
                result: result.as_ref().map(|_| ()).map_err(Clone::clone),
                cost,
            };
            self.accounting.cost.physical_attempts += cost.physical_attempts;
            self.accounting.cost.logical_requests += cost.logical_requests;
            self.accounting.cost.retries += cost.retries;
            self.accounting.cost.source_bytes += cost.source_bytes;
            self.accounting.cost.late_bytes += cost.late_bytes;
            self.accounting.cost.decoded_bytes += cost.decoded_bytes;
            self.accounting.cost.entries += cost.entries;
            let decision = self.authority.complete_request(ticket, outcome);
            let evidence = match decision {
                CompletionDecision::Observed(observed) => Some(observed.evidence),
                CompletionDecision::Refused(refused) => {
                    // A failed HTTP attempt can be retried only when its
                    // original failure, not an authority fence, was refused.
                    if result.as_ref().err() != Some(&refused.failure) {
                        add_omissions(
                            &mut self.accounting.failed_attempt_omissions,
                            attempt_omissions,
                        );
                        return Err(refused.failure);
                    }
                    None
                }
                CompletionDecision::InvalidTicket(_) => {
                    add_omissions(
                        &mut self.accounting.failed_attempt_omissions,
                        attempt_omissions,
                    );
                    return Err(failure(BrowserErrorCode::Protocol));
                }
            };
            if let Err(error) = self.completion() {
                add_omissions(
                    &mut self.accounting.failed_attempt_omissions,
                    attempt_omissions,
                );
                return Err(error);
            }
            // The registered ticket must be consumed, but a refusal at the
            // final dispatch fence is not an HTTP attempt or endpoint failure.
            if cost.physical_attempts == 0 {
                return Err(result
                    .err()
                    .unwrap_or_else(|| failure(BrowserErrorCode::Protocol)));
            }
            if result.is_err() || evidence.is_none() {
                add_omissions(
                    &mut self.accounting.failed_attempt_omissions,
                    attempt_omissions,
                );
            }
            match result {
                Ok(page) => {
                    self.health.health.success();
                    return Ok((
                        page,
                        evidence.ok_or_else(|| failure(BrowserErrorCode::Revoked))?,
                    ));
                }
                Err(error)
                    if attempts < REQUEST_ATTEMPTS
                        && matches!(
                            error.code,
                            BrowserErrorCode::EndpointUnavailable | BrowserErrorCode::Throttled
                        ) =>
                {
                    self.health
                        .health
                        .failed(&error, self.clock.now(), retry_after);
                    // Bounded jitter affects timing only, never source/order
                    // decisions or the frozen operation deadline.
                    let delay = retry_delay(attempts)?.max(retry_after.unwrap_or_default());
                    if delay
                        >= Duration::from_millis(
                            self.slice.deadline.0.saturating_sub(self.clock.now().0),
                        )
                    {
                        return Err(error);
                    }
                    // Only the timer is cancel-safe; never drop an HTTP future
                    // or a pending credential acquisition to implement Stop.
                    let wake = self.stop.0.wake.notified();
                    self.stop.check()?;
                    tokio::select! {
                        () = tokio::time::sleep(delay) => {},
                        () = wake => { self.stop.check()?; }
                    }
                }
                Err(error) => {
                    self.health
                        .health
                        .failed(&error, self.clock.now(), retry_after);
                    return Err(error);
                }
            }
        }
    }

    fn validate_page(&self, page: &mut xml::Page) -> Result<(), BrowserFailure> {
        if page
            .token
            .as_ref()
            .zip(self.continuation.as_ref())
            .is_some_and(|(token, previous)| *token == previous.token)
        {
            return Err(failure(BrowserErrorCode::ContinuationInvalid));
        }
        if self.endpoint == EndpointKind::S3GeneralBucket {
            // S3 serializes Contents/CommonPrefixes separately; merge their
            // bounded sets by the full unsigned key (including prefix '/').
            page.entries
                .sort_unstable_by(|a, b| key_cmp(&a.key, &b.key));
            let mut previous = self.last_key.as_ref();
            for entry in &page.entries {
                if previous.is_some_and(|key| key_cmp(key, &entry.key) != std::cmp::Ordering::Less)
                {
                    return Err(failure(BrowserErrorCode::Protocol));
                }
                previous = Some(&entry.key);
            }
        } else {
            // Merge this bounded page for presentation only; compatible
            // endpoints still promise no ordering across pages. The stable
            // sort keeps the server's order among equal names.
            page.entries.sort_by(|a, b| key_cmp(&a.key, &b.key));
            for entry in &mut page.entries {
                entry.key.comparator = BrowserComparator::NoGlobalOrder;
            }
        }
        Ok(())
    }
}

fn retry_delay(attempt: u32) -> Result<Duration, BrowserFailure> {
    let ceiling = 150 * u64::from(attempt.min(REQUEST_ATTEMPTS));
    // Equal jitter keeps a nonzero floor while breaking synchronized retries.
    refresh::jitter(Duration::from_millis(ceiling))
}

fn add_omissions(total: &mut OmissionCounts, next: OmissionCounts) {
    total.add(next);
}

fn http_status(status: u16, continuation: bool) -> Result<(), BrowserFailure> {
    match status {
        200 => Ok(()),
        400 if continuation => Err(failure(BrowserErrorCode::ContinuationInvalid)),
        401 => Err(failure(BrowserErrorCode::Unauthorized)),
        403 => Err(failure(BrowserErrorCode::PermissionDenied)),
        404 => Err(failure(BrowserErrorCode::NotFound)),
        429 | 503 => Err(failure(BrowserErrorCode::Throttled)),
        500..=599 => Err(failure(BrowserErrorCode::EndpointUnavailable)),
        _ => Err(failure(BrowserErrorCode::Protocol)),
    }
}

impl<T: HttpTransport> NamespaceOperation for S3Operation<T> {
    type Continuation = S3Continuation;
    type Stop = S3Stop;
    fn stop_handle(&self) -> S3Stop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        let mut step = async {
            if self
                .idle_deadline
                .take()
                .is_some_and(|deadline| self.authority.clock().now() > deadline)
            {
                return DriverStep::Failed(crate::workspace_browser::policy::limited(
                    BrowserLimitReason::Backpressure,
                ));
            }
            if self.terminal {
                return DriverStep::Stopped;
            }
            if let Err(error) = self.completion() {
                self.terminal = true;
                return DriverStep::Failed(error);
            }
            if let Some(end) = &self.end {
                self.terminal = true;
                return DriverStep::End(end.clone());
            }
            let (mut page, evidence) = match self.fetch(demand).await {
                Ok(result) => result,
                Err(error) => {
                    self.terminal = true;
                    if !matches!(
                        error.code,
                        BrowserErrorCode::Limit
                            | BrowserErrorCode::Expired
                            | BrowserErrorCode::OperationExpired
                            | BrowserErrorCode::EndpointUnavailable
                            | BrowserErrorCode::Throttled
                    ) {
                        self.continuation = None;
                    }
                    return DriverStep::Failed(error);
                }
            };
            self.accounting.parser_peak_capacity =
                self.accounting.parser_peak_capacity.max(page.peak_capacity);
            let interval = ObservationInterval {
                start: self
                    .interval
                    .map_or(evidence.interval.start, |interval| interval.start),
                end: evidence.interval.end,
            };
            let before = self.last_key.clone();
            let through = match &self.slice.scope {
                NativeScope::KeyRange { through, .. } => through.as_ref(),
                _ => None,
            };
            let range_end = through.is_some_and(|through| {
                page.entries
                    .last()
                    .is_some_and(|entry| key_cmp(&entry.key, through) != std::cmp::Ordering::Less)
            });
            if let Some(through) = through {
                page.entries
                    .retain(|entry| key_cmp(&entry.key, through) != std::cmp::Ordering::Greater);
            }
            let last_key = page
                .entries
                .last()
                .map(|entry| &entry.key)
                .or(self.last_key.as_ref());
            let mut pass_omissions = self.pass_omissions;
            add_omissions(&mut pass_omissions, page.omissions);
            let continuation = (|| {
                let Some(token) = page.token.take().filter(|_| !range_end) else {
                    return Ok(None);
                };
                let bytes = checkpoint_bytes(
                    correlation_bytes(
                        &self.slice.directory,
                        self.slice.binding.as_ref(),
                        &self.slice.query,
                        &self.slice.scope,
                    ),
                    token.capacity(),
                    last_key.map_or(0, |key| key.name.bytes().len()),
                );
                if bytes > self.checkpoint_bound {
                    return Err(limited(BrowserLimitReason::Bytes));
                }
                let paid = Paid::new((self.reserve)(bytes as u64)?);
                Ok(Some(S3Continuation {
                    scope: ContinuationScope::of(&self.slice),
                    token,
                    last_key: last_key.cloned(),
                    interval,
                    omissions: pass_omissions,
                    _paid: paid,
                }))
            })()
            .and_then(|cursor| {
                self.completion()?;
                Ok(cursor)
            });
            let continuation = match continuation {
                Ok(cursor) => cursor,
                Err(error) => {
                    add_omissions(
                        &mut self.accounting.failed_attempt_omissions,
                        page.omissions,
                    );
                    self.terminal = true;
                    return DriverStep::Failed(error);
                }
            };
            self.last_key = last_key.cloned();
            self.start_after = None;
            self.continuation = continuation;
            self.interval = Some(interval);
            self.pass_omissions = pass_omissions;
            self.accounting.native_batches += 1;
            add_omissions(&mut self.accounting.omissions, page.omissions);
            if !page.truncated || range_end {
                self.end = Some(EnumerationEndEvidence {
                    pass: self.slice.pass,
                    directory_epoch: self.slice.directory.directory_epoch,
                    capability_epoch: self.slice.capability_epoch,
                    scope: self.slice.scope.clone(),
                    interval,
                    signal: if range_end && page.truncated {
                        CompletionSignal::BoundedResponseEnd
                    } else {
                        CompletionSignal::IsTruncatedFalse
                    },
                    legal_protocol_end: true,
                    all_dispatched_results_processed: true,
                    binding_and_query_still_applicable: true,
                    consistency: if self.endpoint == EndpointKind::S3GeneralBucket {
                        PageConsistency::PerKey
                    } else {
                        PageConsistency::Unknown
                    },
                    basis: self
                        .basis(self.slice.scope.clone())
                        .after_end(self.pass_omissions),
                    omissions: self.pass_omissions,
                });
            }
            let scope = if self.endpoint == EndpointKind::S3GeneralBucket {
                NativeScope::KeyRange {
                    after: before,
                    through: self.last_key.clone(),
                }
            } else {
                self.slice.scope.clone()
            };
            let basis = if page.entries.is_empty() {
                CompletenessBasis::Unknown
            } else {
                self.basis(scope.clone())
            };
            DriverStep::Batch(NativeBatch {
                entries: page.entries,
                scope,
                evidence,
                basis: basis.after_end(page.omissions),
                omissions: page.omissions,
                directory: DirectoryObservation::NotObservable,
                ownership: Box::new(self.paid.clone()),
            })
        }
        .await;
        if let DriverStep::Failed(failure) = &mut step {
            failure.omissions = self.pass_omissions;
            failure
                .omissions
                .add(self.accounting.failed_attempt_omissions);
        }
        if matches!(&step, DriverStep::Batch(_)) {
            self.idle_deadline = Some(crate::workspace_browser::policy::after(
                self.authority.clock().now(),
                demand.backpressure_budget,
            ));
        }
        step
    }

    async fn finish(mut self, reason: FinishReason) -> DriverSettlement<S3Continuation> {
        let keep = matches!(
            reason,
            FinishReason::Partial {
                restart_required: false,
                ..
            }
        ) && self.stop.permits_checkpoint_transfer()
            && self.client.admit_completion();
        let continuation = if keep { self.continuation.take() } else { None };
        let mut watch: Box<dyn RetainedOwnership> = Box::new(self.paid.watch());
        if let Some(cursor) = &continuation {
            watch = funding::with_remaining(watch, Some(Box::new(cursor._paid.watch())));
        }
        let operation = self.slice.id;
        let cost = self.accounting.cost;
        let mut omissions = self.pass_omissions;
        omissions.add(self.accounting.failed_attempt_omissions);
        let end = if matches!(reason, FinishReason::End) && self.completion().is_ok() {
            self.end.take()
        } else {
            None
        };
        if let Some(end) = &end {
            omissions = end.omissions;
        }
        drop(self);
        let live = watch.live_resources();
        let resources = if live == LiveResources::default() {
            ResourceSettlement::Released
        } else {
            // finish owns no pending HTTP future or protocol cleanup. Only
            // paid payloads/checkpoints remain with the observation.
            ResourceSettlement::TransferredToObservation
        };
        let settlement = Settlement {
            operation,
            facts: SettlementFacts {
                omissions,
                capability: None,
                enumeration: end,
                projection: ProjectionSettlement::Pending,
                resources,
                live,
                cost,
            },
            remaining: (live != LiveResources::default()).then_some(watch),
        };
        DriverSettlement {
            settlement,
            continuation,
        }
    }
}

#[cfg(test)]
mod tests;

// WP2's real-Driver regressions live with the core settlement tests.
#[cfg(test)]
#[path = "../../s3_settlement_tests.rs"]
mod settlement_tests;
