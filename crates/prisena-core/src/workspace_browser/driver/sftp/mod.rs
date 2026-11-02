//! Read-only SFTP v3 Namespace Driver (WP10a; ADR-0235 contract). Owner D6
//! route B: russh 0.65.0 is the SSH transport; the SFTP browse codec is
//! Prisena's own. Not wired into any application path (WP10b/WP7).
//!
//! Shape of one finite operation (`OperationSlice`):
//!
//! - `prepare` reserves one connection permit, starts the Slice clock and
//!   admits the Binding's vault-static material locally (RSA and other non-v1
//!   user keys, and protected keys above `MAX_KDF_ROUNDS` bcrypt rounds, are
//!   refused here, before any connection). No network I/O.
//! - `begin` only validates the Grant/Slice correlation and the work.
//! - `next` connects (DNS, TCP, SSH handshake with the pinned host key,
//!   authentication), opens one SFTP channel for browsing only, then lists
//!   the directory (OPENDIR + READDIR with bounded read-ahead) or runs the
//!   LSTAT probe batch. Replies are attributed by request id and handle
//!   incarnation and delivered in request order; an EOF that overtakes an
//!   earlier READDIR never ends the pass early (B06), and an overtaking reply
//!   frees no read-ahead slot. Each request in flight reserves what its reply
//!   holds once it has arrived (owner and largest payload), and a reply is
//!   decoded only after its decoded size is measured and fits the retained
//!   bytes. A normal end is only
//!   `ServerReported` (OpenSSH skips entries whose lstat fails, B21).
//! - `finish` settles, each step under its own cleanup ticket's allowance
//!   (deadline; calls; bytes read and written together, the transport's own
//!   automatic replies included): collect every outstanding reply, CLOSE the
//!   handle and await its STATUS, retire the channel (EOF first), disconnect,
//!   and join the operation's tasks. No message is sent after its deadline.
//!   The connection is paused from the start of `finish` and between steps:
//!   nothing moves while no ticket is live, and each ticket pays exactly for
//!   what moved under it. Work that has not exited stays paid (Quarantined)
//!   with the permit.
//!
//! One SSH connection hosts exactly this operation's browse channel and ends
//! with it (no cross-operation reuse of authentication, design §5/SFTP §7).
//! A captured copy (WP12b, ADR-0242, `capture.rs`) reads one file over a
//! connection of its own, never a browsing one, through the same transport,
//! trust, engine and cleanup rules. The connection never
//! reads past what is granted: the handshake allowance, then the outstanding
//! replies' reservations plus a control allowance; in cleanup it never moves
//! more than each ticket's bytes either way. Past a bound it ends at once,
//! and nothing more is sent on it nor any cleanup ticket asked for it.
//!
//! russh 0.65.0 issues and their Driver-level handling (upstream list in the
//! WP10a verification record, decision in ADR-0237):
//! - R1 client CLOSE confirmation invisible / session entry leak: retire is
//!   EOF-first; a forced CLOSE happens only when the server stays silent, and
//!   the connection always ends with the operation, which bounds the leak.
//! - R2 one unconsumed channel stalls the connection, R3 receive window not
//!   enforced: one channel per connection; its in-flight reply bytes
//!   (read-ahead × max packet) must fit the russh channel queue; every read of
//!   the socket is bounded by the input allowance above.
//! - R4 rekey does not re-check the host key: any re-exchange ends the
//!   session (Protocol); Slice byte/wall bounds are capped at 768 MiB and
//!   50 min so one connection ends before russh's own 1 GiB/1 h rekey.
//! - R5 RSA (RUSTSEC-2023-0071): the `rsa` feature is off; RSA user keys are
//!   refused and RSA-only host-key endpoints fail negotiation (NotQualified).
//! - R6 permissive defaults: explicit algorithm lists, defaults disabled.
//! - R7 key decoding copies: OpenSSH keys are decoded with ssh-key (no
//!   intermediate base64 `String`) and only for the authentication call, on a
//!   blocking task that owns its secret copies and stays paid until it ends.

mod account;
mod capture;
mod credential;
mod engine;
mod operation;
mod transport;
mod trust;
mod wire;

#[cfg(test)]
mod capture_tests;
#[cfg(test)]
mod harness;
#[cfg(test)]
mod tests;

/// Generated key fixtures for the vault-envelope and application tests.
#[cfg(test)]
pub(crate) mod tests_support {
    pub(crate) use super::credential::tests::{
        generated_key, generated_key_with_rounds, synthetic_rsa_key, with_kdf_rounds,
    };
    pub(crate) use super::tests::{ScriptedServer, ScriptedTransport};
    pub(crate) use super::wire::{FXP_LSTAT, S_IFDIR, S_IFREG};
}

use crate::workspace_browser::contract::{
    BoundedLocator, LocatorLimits, NativeEntry, path_child_locator,
};

use crate::workspace_browser::contract::BrowserClock;
#[cfg(test)]
use crate::workspace_browser::contract::MonotonicBrowserClock;

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Notify, Semaphore};

use super::super::contract::{
    BindingRevision, BrowserFailure, Capability, CapabilityEpoch, ChangeHints, CompletionRule,
    CompletionSignal, CrossOperationContinuation, CrossOperationIdentity, DirectoryBinding,
    EndpointKind, EnumerationMode, EnumerationStart, NameLookup, NamespaceContainment,
    NamespaceDriver, NamespaceWork, NativeScope, NaturalMetadata, OperationAuthority, OperationId,
    PageConsistency, Positioning, PreparationFailure, PreparationRequest, PreparationResult,
    Prepared, PreparedOperation, ProbeKind, ProbeSupport, SourceTraits, StopHandle, StopReason,
    Tick, WorkCost,
};
use super::super::wire::{
    BrowserComparator, BrowserErrorCode, BrowserLimitReason, BrowserQualification,
    BrowserQualificationState, MAX_BROWSER_RAW_NAME_BYTES,
};

// The SFTP captured-copy transport WP12f composes (ADR-0242).
#[allow(unused_imports)]
pub(crate) use capture::{
    CaptureStats, ReadLimits, SftpCapture, SftpCaptureConfig, SftpCaptureSource,
    SftpCaptureTransport,
};
pub(crate) use credential::{
    ImportRefusal, MAX_PRIVATE_KEY_TEXT, MAX_SECRET_TEXT, SftpEndpoint, SftpGrant, SftpMaterial,
    SftpSecret, admit_for_storage, inspect_private_key,
};
pub(crate) use operation::SftpOperation;
pub(crate) use transport::{RusshTransport, SftpTransport, TransportLimits};
pub(crate) use trust::{HostKeyDecision, HostKeyPin, ObservedHostKey};
pub(crate) use wire::ProtocolLimits;

/// SFTP v3 browse completion profile: no Generation clamp (vault-static
/// material has no expiry); revoke/stop refuse late results; the operation
/// deadline bounds every attempt. CR-1 assigns its profile in the shared
/// completion_profiles registry.
pub(crate) const SFTP_COMPLETION_PROFILE: u64 =
    crate::workspace_browser::contract::completion_profiles::SFTP_V3;

pub(crate) const SFTP_COMPLETION_RULE: CompletionRule = CompletionRule::QualifiedSource {
    clamp_to_generation: false,
    profile: SFTP_COMPLETION_PROFILE,
};

/// The timer instant of a frozen Tick (saturating; far future if huge).
pub(crate) fn instant_at(clock: &dyn BrowserClock, tick: Tick) -> tokio::time::Instant {
    let now = tokio::time::Instant::now();
    let remaining = Duration::from_millis(tick.0.saturating_sub(clock.now().0));
    now.checked_add(remaining)
        .unwrap_or_else(|| now + Duration::from_secs(365 * 24 * 3600))
}

/// Supplies the Driver's original-Binding inputs. WP10b implements it over
/// the non-secret Connection record, the host-key trust record and the
/// vault; this WP provides only the seam and test sources.
pub(crate) trait SftpBindingSource: Send + Sync + 'static {
    /// Local, bounded acquisition of vault-static material and the confirmed
    /// pin for `binding`'s trust epoch. No network I/O. Lock/absence is
    /// CredentialUnavailable.
    fn acquire(
        &self,
        binding: &BindingRevision,
    ) -> impl Future<Output = Result<SftpMaterial, BrowserFailure>> + Send;

    /// Every key-exchange observation and its decision (first contact,
    /// change, certificate refusal or match), for the explicit confirmation
    /// and verification UI. Called without locks held; must not block.
    fn report_host_key(
        &self,
        binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    );
}

/// Driver configuration for one SFTP Binding (endpoint and trust epoch).
#[derive(Clone, Debug)]
pub(crate) struct SftpDriverConfig {
    pub binding: BindingRevision,
    pub capability_epoch: CapabilityEpoch,
    pub protocol: ProtocolLimits,
    pub transport: TransportLimits,
    /// Concurrent operations (one SSH connection each) of this Binding.
    pub connections: u32,
    /// Raw child-name bytes this Driver represents (≤ the wire envelope).
    pub max_name_bytes: usize,
    pub max_depth: usize,
}

impl SftpDriverConfig {
    pub(crate) fn prototype(binding: BindingRevision, capability_epoch: CapabilityEpoch) -> Self {
        Self {
            binding,
            capability_epoch,
            protocol: ProtocolLimits::PROTOTYPE,
            transport: TransportLimits::PROTOTYPE,
            connections: 2,
            max_name_bytes: 1024,
            max_depth: ProtocolLimits::PROTOTYPE.max_path as usize,
        }
    }

    pub fn from_policy(
        binding: BindingRevision,
        capability_epoch: CapabilityEpoch,
        policy: &crate::workspace_browser::policy::Policy,
    ) -> Result<Self, BrowserFailure> {
        let mut config = Self::prototype(binding, capability_epoch);
        config.protocol = config.protocol.within(&policy.protocol)?;
        config.protocol.max_path = config
            .protocol
            .max_path
            .min(u32::try_from(policy.locators.locator_bytes).unwrap_or(u32::MAX));
        config.max_name_bytes = config.max_name_bytes.min(policy.locators.raw_name_bytes);
        config.max_depth = config.max_depth.min(policy.locators.depth);
        config.connections = config
            .connections
            .min(policy.scheduler.per_connection.permits)
            .min(policy.scheduler.per_connection.sockets);
        config.transport.connect = config.transport.connect.min(policy.slice.connect);
        config.validate()?;
        Ok(config)
    }

    /// Internal coherence, including the R2/R3 rule: the reply bytes one
    /// browse channel can have in flight fit russh's channel queue.
    pub(crate) fn validate(&self) -> Result<(), BrowserFailure> {
        self.protocol.validate()?;
        let coherent = self.connections >= 1
            && self.max_depth >= 1
            && self.max_name_bytes >= 1
            && self.max_name_bytes <= MAX_BROWSER_RAW_NAME_BYTES
            && self.max_name_bytes <= self.protocol.max_path as usize
            && self.protocol.inflight_reply_bytes() <= self.transport.channel_queue_bytes();
        if coherent {
            Ok(())
        } else {
            Err(limit(BrowserLimitReason::ProtocolInput))
        }
    }
}

pub(super) fn limit(reason: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(reason),
    }
}

pub(super) fn refusal(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: None,
    }
}

struct StopState {
    requested: AtomicBool,
    reason: Mutex<Option<StopReason>>,
    notify: Notify,
}

/// Cloneable stop control: an immediate local request that never claims
/// work has exited. Waiters register before checking, so none is missed.
#[derive(Clone)]
pub(crate) struct SftpStop(Arc<StopState>);

impl SftpStop {
    fn new() -> Self {
        Self(Arc::new(StopState {
            requested: AtomicBool::new(false),
            reason: Mutex::new(None),
            notify: Notify::new(),
        }))
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.0.requested.load(Ordering::SeqCst)
    }

    pub(crate) fn reason(&self) -> Option<StopReason> {
        *self
            .0
            .reason
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) async fn stopped(&self) {
        loop {
            let notified = self.0.notify.notified();
            let mut notified = std::pin::pin!(notified);
            notified.as_mut().enable();
            if self.is_stopped() {
                return;
            }
            notified.await;
        }
    }
}

impl StopHandle for SftpStop {
    fn request_stop(&self, reason: StopReason) {
        {
            let mut current = self
                .0
                .reason
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            current.get_or_insert(reason);
        }
        self.0.requested.store(true, Ordering::SeqCst);
        self.0.notify.notify_waiters();
    }
}

/// No SFTP continuation escapes an operation (RestartOnly): handles are
/// connection-scoped and closed by `finish`.
pub(crate) enum SftpNoContinuation {}

pub(super) struct DriverShared<S, T> {
    pub config: SftpDriverConfig,
    pub source: S,
    pub transport: T,
    pub clock: Arc<dyn BrowserClock>,
}

pub(crate) struct SftpDriver<S, T = RusshTransport> {
    shared: Arc<DriverShared<S, T>>,
    connections: Arc<Semaphore>,
}

impl<S: SftpBindingSource, T: SftpTransport> SftpDriver<S, T> {
    pub(crate) fn new(
        config: SftpDriverConfig,
        source: S,
        transport: T,
        clock: Arc<dyn BrowserClock>,
    ) -> Result<Self, BrowserFailure> {
        config.validate()?;
        let connections = Arc::new(Semaphore::new(config.connections as usize));
        Ok(Self {
            shared: Arc::new(DriverShared {
                config,
                source,
                transport,
                clock,
            }),
            connections,
        })
    }

    /// Bounded absolute server path; the Browser never reconstructs it from
    /// display text, and `.`/`..`/empty components or NUL are refused.
    fn admit_locator(&self, locator: &[u8]) -> Result<(), BrowserFailure> {
        let max = self.shared.config.protocol.max_path as usize;
        let well_formed = locator.first() == Some(&b'/')
            && locator.len() <= max
            && locator
                .split(|byte| *byte == b'/')
                .filter(|part| !part.is_empty())
                .count()
                <= self.shared.config.max_depth
            && !locator.contains(&0)
            && (locator == b"/"
                || locator[1..]
                    .split(|byte| *byte == b'/')
                    .all(|component| !matches!(component, b"" | b"." | b"..")));
        if well_formed {
            Ok(())
        } else {
            Err(refusal(BrowserErrorCode::UnsupportedPath))
        }
    }

    /// Pure admission of a preparation request's shape, before any wait.
    fn admit_request(&self, request: &PreparationRequest) -> Result<(), BrowserFailure> {
        let config = &self.shared.config;
        if request.directory.expected_identity.is_some() {
            return Err(refusal(BrowserErrorCode::UnsupportedPath));
        }
        if request.capability_epoch.0 == 0 {
            return Err(refusal(BrowserErrorCode::ContinuationInvalid));
        }
        if request.binding.as_ref() != Some(&config.binding)
            || request.completion_rule != SFTP_COMPLETION_RULE
        {
            return Err(refusal(BrowserErrorCode::UnsupportedPath));
        }
        match &request.scope {
            NativeScope::Directory | NativeScope::NameBinding { .. } => {}
            NativeScope::NameBindings { keys } if !keys.is_empty() => {}
            _ => return Err(refusal(BrowserErrorCode::UnsupportedPath)),
        }
        self.admit_locator(&request.directory.locator)?;
        let limits = &request.limits;
        if limits.wall.is_zero() || limits.entries == 0 || limits.logical_requests < 2 {
            return Err(limit(BrowserLimitReason::Requests));
        }
        if limits.wall > transport::REKEY_SAFE_WALL {
            // One connection may not outlive russh's one-hour rekey (R4).
            return Err(limit(BrowserLimitReason::Deadline));
        }
        if limits.retained_bytes < operation::reply_reservation(&config.protocol)
            || limits.source_bytes < operation::minimum_source_bytes(&config.protocol)
        {
            // Not even one reply (or the establishment) would fit: refused
            // before any connection rather than after it.
            return Err(limit(BrowserLimitReason::Bytes));
        }
        Ok(())
    }

    fn preparation_failure(
        request: &PreparationRequest,
        failure: BrowserFailure,
    ) -> Box<PreparationFailure> {
        Box::new(PreparationFailure {
            directory_observation: None,
            operation: request.id,
            binding: request.binding.clone(),
            failure,
            cost: WorkCost::default(),
            retained: None,
        })
    }

    fn capability<V>(value: V) -> Capability<V> {
        Capability {
            value: Some(value),
            qualification: BrowserQualification {
                reason: None,
                client: BrowserQualificationState::Supported,
                // Measured against OpenSSH 10.3p1 only; each endpoint is
                // qualified separately.
                server: BrowserQualificationState::Unknown,
                configuration: BrowserQualificationState::Unknown,
                // Not wired into the application (WP10b).
                application: BrowserQualificationState::NotQualified,
            },
        }
    }
}

impl<S: SftpBindingSource, T: SftpTransport> NamespaceDriver for SftpDriver<S, T> {
    type Grant = SftpGrant;
    type Stop = SftpStop;
    type Continuation = SftpNoContinuation;
    type Operation = SftpOperation<S, T>;

    /// The same SFTP v3 facts for every directory of this Binding: protocol
    /// v3 has no inode, order, change feed or cross-connection cursor.
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: self.shared.config.max_name_bytes,
                locator_bytes: self.shared.config.protocol.max_path as usize,
                metadata_bytes: 0,
                depth: self.shared.config.max_depth,
            },
        )
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.admit_locator(&directory.locator)?;
        let config = &self.shared.config;
        Ok(SourceTraits {
            epoch: config.capability_epoch,
            endpoint: EndpointKind::Sftp,
            binding: Some(config.binding.clone()),
            enumeration: Self::capability(EnumerationMode::ConnectionHandle),
            comparator: Self::capability(BrowserComparator::NoGlobalOrder),
            continuation: Self::capability(CrossOperationContinuation::RestartOnly),
            positioning: Self::capability(Positioning::ForwardOnly),
            consistency: Self::capability(PageConsistency::TraversalObservation),
            completion: Self::capability(CompletionSignal::EofAndAllPriorReplies),
            probe: Self::capability(ProbeSupport::Name(ProbeKind::PathResolvable)),
            identity: Self::capability(CrossOperationIdentity::None),
            lookup: Self::capability(NameLookup::Unknown),
            hints: Self::capability(ChangeHints::None),
            // No client-side containment claim: OPENDIR/LSTAT are server
            // path operations; only server-enforced namespaces can contain.
            containment: Self::capability(NamespaceContainment::Unknown),
            metadata: Self::capability(NaturalMetadata {
                size: true,
                modified: true,
                etag: false,
                native_identity: false,
            }),
            completion_rule: SFTP_COMPLETION_RULE,
        })
    }

    /// Native file intent for Host Open Copy. Directory navigation retains
    /// child_locator's directory-only admission; this performs no file read.
    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        if entry.kind != super::super::wire::BrowserEntryKind::File {
            return self.child_locator(parent, entry);
        }
        self.admit_locator(&parent.locator)?;
        let name = entry.key.name.bytes();
        if entry.key.facet != super::super::wire::BrowserFacet::Name
            || matches!(name, b"." | b"..")
            || name.contains(&0)
            || name.contains(&b'/')
        {
            return Err(refusal(BrowserErrorCode::UnsupportedPath));
        }
        BoundedLocator::joined(
            &parent.locator,
            if parent.locator.ends_with(b"/") {
                b""
            } else {
                b"/"
            },
            name,
            LocatorLimits {
                raw_name_bytes: self.shared.config.max_name_bytes,
                locator_bytes: self.shared.config.protocol.max_path as usize,
                metadata_bytes: 0,
                depth: self.shared.config.max_depth,
            },
        )
    }

    fn new_stop_handle(&self, _operation: OperationId) -> SftpStop {
        SftpStop::new()
    }

    async fn prepare(
        &self,
        request: PreparationRequest,
        stop: SftpStop,
    ) -> PreparationResult<Prepared<SftpGrant>> {
        if stop.is_stopped() {
            return Err(Self::preparation_failure(
                &request,
                refusal(BrowserErrorCode::Cancelled),
            ));
        }
        if let Err(failure) = self.admit_request(&request) {
            return Err(Self::preparation_failure(&request, failure));
        }
        let clock = &*self.shared.clock;
        let reserve_by = instant_at(clock, request.reservation_deadline);
        let permit = tokio::select! {
            biased;
            () = stop.stopped() => {
                return Err(Self::preparation_failure(&request, refusal(BrowserErrorCode::Cancelled)));
            }
            () = tokio::time::sleep_until(reserve_by) => {
                return Err(Self::preparation_failure(&request, limit(BrowserLimitReason::ResourceCapacity)));
            }
            permit = Arc::clone(&self.connections).acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => {
                    return Err(Self::preparation_failure(&request, refusal(BrowserErrorCode::Cancelled)));
                }
            },
        };
        // The Slice clock starts after the reservation, before acquisition.
        let started_at = clock.now();
        let binding = self.shared.config.binding.clone();
        // Local vault acquisition is awaited to completion, never dropped.
        let material = match self.shared.source.acquire(&binding).await {
            Ok(material) => material,
            Err(failure) => {
                drop(permit);
                return Err(Self::preparation_failure(&request, failure));
            }
        };
        let grant = match credential::admit(material, &binding) {
            Ok(grant) => grant,
            Err(failure) => {
                drop(permit);
                return Err(Self::preparation_failure(&request, failure));
            }
        };
        Ok(Prepared {
            reject_grant: crate::workspace_browser::contract::release_idle_prepared,
            request,
            started_at,
            generation: None,
            grant,
            reservations: Box::new(account::ConnectionReservation::new(permit)),
            preparation_cost: WorkCost::default(),
        })
    }

    fn begin(
        &self,
        prepared: PreparedOperation<SftpGrant>,
        work: NamespaceWork<SftpNoContinuation>,
        stop: SftpStop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<SftpOperation<S, T>> {
        let slice = &prepared.slice;
        let config = &self.shared.config;
        if slice.binding.as_ref() != Some(&prepared.grant.binding)
            || prepared.grant.binding != config.binding
            || slice.completion_rule != SFTP_COMPLETION_RULE
        {
            return Err(prepared.reject(refusal(BrowserErrorCode::UnsupportedPath)));
        }
        if self.shared.clock.now() >= slice.deadline {
            return Err(prepared.reject(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::OperationExpired,
                limiting_axis: Some(BrowserLimitReason::Deadline),
            }));
        }
        let work = match work {
            NamespaceWork::Enumerate(EnumerationStart::Beginning)
                if slice.scope == NativeScope::Directory =>
            {
                operation::Work::Listing
            }
            NamespaceWork::Enumerate(EnumerationStart::Continuation(never)) => match never {},
            NamespaceWork::Probes(batch) if batch.scope() == slice.scope => {
                let probes = batch.probes();
                let max_path = config.protocol.max_path as usize;
                let valid = probes.iter().all(|probe| {
                    probe.directory == slice.directory
                        && operation::child_path(
                            &slice.directory.locator,
                            probe.key.name.bytes(),
                            max_path,
                        )
                        .is_some()
                });
                if !valid {
                    return Err(prepared.reject(refusal(BrowserErrorCode::UnsupportedPath)));
                }
                operation::Work::Probes(probes.to_vec())
            }
            _ => return Err(prepared.reject(refusal(BrowserErrorCode::UnsupportedPath))),
        };
        Ok(SftpOperation::new(
            prepared,
            work,
            stop,
            authority,
            Arc::clone(&self.shared),
        ))
    }
}
