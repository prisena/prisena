//! Read-only FTPS Namespace Driver (WP11a; ADR-0236).
//!
//! A minimal hand-written client on the Host's existing tokio, tokio-rustls
//! and rustls (ring) identities; no FTP library. It implements the frozen
//! ADR-0235 Driver contract for one FTPS endpoint, trust decision and
//! original Binding:
//!
//! - FTPS only. Explicit (`AUTH TLS`) or implicit TLS; `PBSZ 0`/`PROT P`
//!   before credentials; no plaintext FTP, anonymous profile or downgrade.
//! - Certificates verify against explicit roots (with the server name) or an
//!   exact SHA-256 leaf pin; data connections resume the control session.
//! - EPSV first; PASV only when EPSV is not implemented, and the data
//!   connection always dials the control peer, never an advertised host.
//! - MLSD only, parsed through one fixed buffer with raw-byte names. A server
//!   without MLSD is NotQualified with a stated reason; LIST is never parsed.
//! - Completion needs the data connection's TLS `close_notify` plus a 226/250
//!   reply. Success is ServerReported (mirror semantics) or KnownTruncated.
//! - Cancellation closes the data connection, then ABOR and the NOOP
//!   sentinel; the control connection is retired, never reused.
//!
//! WP11b installs it on the opt-in Storage Browser path
//! (`workspace_browser::application::ftps_source`): Connection
//! configuration, vault-static credentials, the certificate-trust record and
//! its observations (`FtpsTrust::Unpinned` for first contact, a
//! `FtpsCertificateReporter` for every control-connection decision) and UI.
//! Under ADR-0241's exception for this WP11a Driver, WP11b also gave the
//! leaf verifier its control and data roles, moved every decision behind
//! the handshake signature, stopped first contact from acquiring a
//! credential and added the Mounted Root Check's MLST probe. The application
//! qualification axis stays NotQualified until its native acceptance.
//! Protocol limits are prototype structural ceilings until D8.

mod certificate;
mod control;
mod evidence;
mod failure;
mod limits;
mod mlsd;
mod network;
mod operation;
mod reply;
mod retrieve;
mod stop;
mod tls;
mod transfer;

#[cfg(test)]
mod fake_server;
#[cfg(test)]
mod harness;
#[cfg(test)]
mod retrieve_tests;
#[cfg(test)]
mod test_pki;
#[cfg(test)]
mod tests;

/// The scripted server and digest for the application-layer FTPS tests.
#[cfg(test)]
pub(crate) mod tests_support {
    pub(crate) use super::fake_server::{
        DataEndMode, FakeServer, PASSWORD, Script, keyless_acceptor, start,
    };
    pub(crate) use super::test_pki::{pki, v1_leaf};
    pub(crate) use super::tls::sha256;
}

use crate::workspace_browser::contract::{
    BoundedLocator, LocatorLimits, NativeEntry, path_child_locator,
};

use std::fmt;
use std::future::Future;
use std::io;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::ClientConfig;
use rustls::pki_types::{InvalidDnsNameError, ServerName};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use zeroize::Zeroizing;

use crate::workspace_browser::contract::BrowserClock;
#[cfg(test)]
#[cfg(test)]
use crate::workspace_browser::contract::MonotonicBrowserClock;
pub(crate) use certificate::{
    CertificateFacts, MAX_ALTERNATIVE_NAME_BYTES, MAX_ALTERNATIVE_NAMES, MAX_NAME_TEXT_BYTES,
    ObservedCertificate, TRUNCATED, is_safe_certificate_text,
};
pub(crate) use failure::{FtpDetail, FtpError, FtpStep};
pub(crate) use limits::FtpProtocolLimits;
pub(crate) use operation::FtpOperation;
#[cfg(test)]
use operation::FtpOperationFacts;
// WP12f's construction entry point; until it lands only the test harness
// calls the capture adapter (as for the a0 kernel's exported seam).
#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use retrieve::FtpCaptureTransport;
pub(crate) use stop::FtpStop;
pub(crate) use tls::{CertificateDecision, FtpsCertificateReporter, FtpsTrust, TlsProfile};

use crate::workspace_browser::contract::{
    BindingRevision, BrowserFailure, Capability, CapabilityEpoch, ChangeHints, CompletionRule,
    CompletionSignal, CrossOperationContinuation, CrossOperationIdentity, DirectoryBinding,
    EndpointKind, EnumerationMode, EnumerationStart, LiveResources, NameLookup,
    NamespaceContainment, NamespaceDriver, NamespaceWork, NativeScope, NaturalMetadata,
    OperationAuthority, OperationId, OperationPurpose, PageConsistency, Positioning,
    PreparationFailure, PreparationRequest, PreparationResult, Prepared, PreparedOperation,
    ProbeSupport, RetainedOwnership, SourceTraits, Tick, WorkCost,
};
use crate::workspace_browser::wire::{
    BrowserComparator, BrowserErrorCode, BrowserLeaseAcquisition, BrowserLimitReason,
    BrowserQualification, BrowserQualificationState,
};

/// FTPS completion profile 1: vault-static material has no expiring
/// Generation, so an attempt clamps only to the operation deadline; the
/// authority refuses late results after revocation.
pub(crate) const FTPS_COMPLETION_PROFILE: u64 =
    crate::workspace_browser::contract::completion_profiles::FTPS_MLSD;
pub(crate) const FTPS_COMPLETION_RULE: CompletionRule = CompletionRule::QualifiedSource {
    clamp_to_generation: false,
    profile: FTPS_COMPLETION_PROFILE,
};

/// No FTP path is installed in the application; WP11b's native acceptance
/// owns this axis.
const APPLICATION: BrowserQualificationState = BrowserQualificationState::NotQualified;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FtpsMode {
    /// `AUTH TLS` on a plain control connection (RFC 4217).
    Explicit,
    /// TLS from the first byte (the port 990 convention).
    Implicit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PassivePolicy {
    /// EPSV; PASV only when EPSV is not implemented (500/501/502/504).
    EpsvThenPasv,
    EpsvOnly,
    /// Diagnostic: force PASV to observe the advertised host. The data
    /// connection still dials the control peer.
    PasvOnly,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FtpsEndpoint {
    /// Host name or IP literal of the control connection.
    pub host: String,
    pub port: u16,
    /// The name the certificate must match under `FtpsTrust::Roots`. It is
    /// the configured host; never derived from DNS or a server reply.
    pub tls_name: ServerName<'static>,
    pub mode: FtpsMode,
}

impl FtpsEndpoint {
    pub(crate) fn new(host: &str, port: u16, mode: FtpsMode) -> Result<Self, InvalidDnsNameError> {
        Ok(Self {
            host: host.to_owned(),
            port,
            tls_name: ServerName::try_from(host.to_owned())?,
            mode,
        })
    }
}

/// Vault-static user name and password. Zeroized on drop; Debug redacts.
pub(crate) struct FtpCredentials {
    user: Zeroizing<Vec<u8>>,
    password: Zeroizing<Vec<u8>>,
}

impl FtpCredentials {
    pub(crate) fn new(user: Vec<u8>, password: Vec<u8>) -> Self {
        Self {
            user: Zeroizing::new(user),
            password: Zeroizing::new(password),
        }
    }

    /// A control-line argument cannot carry CR, LF or NUL.
    fn representable(&self) -> bool {
        let clean = |bytes: &[u8]| !bytes.iter().any(|byte| matches!(byte, b'\r' | b'\n' | 0));
        !self.user.is_empty() && clean(&self.user) && clean(&self.password)
    }

    fn user(&self) -> &[u8] {
        &self.user
    }

    fn password(&self) -> &[u8] {
        &self.password
    }
}

impl fmt::Debug for FtpCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FtpCredentials(<redacted>)")
    }
}

/// Supplies approved vault-static material for exactly one Binding. WP11b
/// implements it over the credential vault; there is no ambient, environment,
/// profile or anonymous source.
pub(crate) trait FtpCredentialSource: Send + Sync {
    /// The user name and password of a pinned (or rooted) operation, read
    /// before any connection.
    fn acquire(
        &self,
        binding: &BindingRevision,
    ) -> impl Future<Output = Result<FtpCredentials, BrowserFailure>> + Send;

    /// First contact (`FtpsTrust::Unpinned`, WP11b review P2-6): the same
    /// Binding and trust admission as `acquire`, with no secret read. The
    /// verifier refuses every control certificate in this mode, so such an
    /// operation can never sign in; the Driver never calls `acquire` for it.
    fn admit_first_contact(
        &self,
        binding: &BindingRevision,
    ) -> impl Future<Output = Result<(), BrowserFailure>> + Send;
}

/// One Slice's vault-static material: move-only, no Clone, Debug or serde.
/// A first-contact operation holds none.
pub(crate) struct FtpGrant {
    binding: BindingRevision,
    credentials: Option<FtpCredentials>,
}

/// The pre-Slice reservation: one control-plus-data connection permit. It
/// is released only by `finish`, after both sockets are closed.
struct FtpReservation {
    _permit: OwnedSemaphorePermit,
}

/// One move-only capture reservation from the browsing Driver's Binding
/// pool. Only that Driver can issue it; a capture constructor checks the
/// pool identity before consuming it. Never create another Driver to obtain
/// a capture permit for an already installed Binding.
pub(crate) struct FtpOperationPermit {
    source: Arc<Semaphore>,
    reservation: FtpReservation,
}

impl RetainedOwnership for FtpOperationPermit {
    fn live_resources(&self) -> LiveResources {
        self.reservation.live_resources()
    }
}

impl RetainedOwnership for FtpReservation {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            permits: 1,
            ..LiveResources::default()
        }
    }
}

/// FTP has no cross-operation continuation: a new Slice lists again.
pub(crate) enum FtpContinuation {}

/// Why this endpoint is not browsable under the v1 FTPS policy: a bounded
/// reason code, not display text. User-facing copy for it belongs to WP11b's
/// i18n catalog, once the contract can carry a reason code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FtpQualificationFinding {
    /// FEAT lacks MLST, or MLSD is not implemented; LIST is never parsed.
    MachineListingUnavailable,
    /// The server refused `AUTH TLS`.
    TlsRefused,
    /// The server refused `PBSZ 0`/`PROT P` before sign-in.
    DataProtectionRefused,
    /// A data connection presented another certificate than the one the
    /// control connection verified against the pin, or could not prove its
    /// key (WP11b review P1-1). Not a trust change: nothing is reported.
    DataCertificateMismatch,
}

/// What the Mounted Root Check's MLST probe found at the Mount path
/// (WP11b): read from the one fact line with the MLSD fact parser.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RootProbe {
    /// `type=dir` (or `cdir`/`pdir`): the listing follows.
    Directory,
    /// Another type; MLSD is never sent for it.
    NotDirectory(crate::workspace_browser::wire::BrowserEntryKind),
    /// The server offered no usable MLST answer (FEAT without MLST, a
    /// refused or unreadable reply): the listing proceeds as without a probe.
    Unavailable,
}

/// Resolves a configured host name off the async runtime. The system
/// resolver cannot be interrupted, so an operation owns its task; one still
/// running at settlement is quarantined and takes over the connection
/// permit, which it releases itself as it exits.
pub(crate) type ResolveFn = fn(&str, u16) -> io::Result<Vec<SocketAddr>>;

fn system_resolve(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    Ok((host, port).to_socket_addrs()?.collect())
}

#[derive(Debug)]
pub(crate) enum FtpConfigError {
    Limits(&'static str),
    Tls(rustls::Error),
    NoOperations,
}

pub(crate) struct FtpDriverConfig {
    pub endpoint: FtpsEndpoint,
    pub trust: FtpsTrust,
    /// Receives the control connections' leaf decisions (pinned and
    /// unpinned modes): WP11b's certificate observations. None reports
    /// nothing.
    pub reporter: Option<Arc<dyn FtpsCertificateReporter>>,
    /// The Mounted Root Check's Driver probes the Mount path with MLST
    /// before listing it; Browser Drivers never do.
    pub mlst_root_probe: bool,
    pub binding: BindingRevision,
    /// Initial registry epoch supplied by the core; the Driver never advances it.
    pub capability_epoch: CapabilityEpoch,
    pub limits: FtpProtocolLimits,
    pub passive: PassivePolicy,
    /// Concurrent operations; each owns one control and one data connection.
    pub max_operations: usize,
    pub tls: TlsProfile,
}

struct CapabilityState {
    epoch: CapabilityEpoch,
    finding: Option<FtpQualificationFinding>,
}

/// State shared by the Driver and its operations. Its locks are short and
/// never held across an await.
pub(crate) struct Shared {
    endpoint: FtpsEndpoint,
    binding: BindingRevision,
    base_tls: ClientConfig,
    /// The leaf-pin policy every operation's verifier applies (leaf modes).
    leaf: Option<tls::LeafPolicy>,
    /// First contact: operations admit without acquiring any credential.
    unpinned: bool,
    mlst_root_probe: bool,
    /// The last operation's MLST probe result (the check's own Driver).
    root_probe: Mutex<Option<RootProbe>>,
    /// The last operation's sanitized failure (the check's own Driver).
    last_failure: Mutex<Option<FtpError>>,
    tls_profile: TlsProfile,
    limits: FtpProtocolLimits,
    passive: PassivePolicy,
    clock: Arc<dyn BrowserClock>,
    permits: Arc<Semaphore>,
    capability: Mutex<CapabilityState>,
    incarnations: AtomicU64,
    resolve: ResolveFn,
}

impl Shared {
    fn finding(&self) -> crate::workspace_browser::contract::CapabilityFinding {
        let finding = self.capability().finding;
        let qualification = BrowserQualification {
            client: BrowserQualificationState::Supported,
            server: if finding.is_some() {
                BrowserQualificationState::Unsupported
            } else {
                BrowserQualificationState::Unknown
            },
            configuration: BrowserQualificationState::Supported,
            application: APPLICATION,
            reason: finding.map(FtpQualificationFinding::reason),
        };
        crate::workspace_browser::contract::CapabilityFinding {
            enumeration: qualification.clone(),
            completion: qualification,
        }
    }
    fn capability(&self) -> std::sync::MutexGuard<'_, CapabilityState> {
        self.capability
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Records a learned finding for finish to report. Only the core advances
    /// an epoch; `None` clears the finding after a legal listing.
    fn observe(&self, finding: Option<FtpQualificationFinding>) {
        let mut state = self.capability();
        if state.finding != finding {
            state.finding = finding;
        }
    }

    fn record_failure(&self, error: FtpError) {
        *self
            .last_failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error);
    }

    fn record_probe(&self, probe: RootProbe) {
        *self
            .root_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(probe);
    }
}

pub(crate) struct FtpDriver<C> {
    shared: Arc<Shared>,
    credentials: C,
}

impl<C: FtpCredentialSource> FtpDriver<C> {
    pub(crate) fn new(
        config: FtpDriverConfig,
        credentials: C,
        clock: Arc<dyn BrowserClock>,
    ) -> Result<Self, FtpConfigError> {
        config.limits.validate().map_err(FtpConfigError::Limits)?;
        if config.max_operations == 0 {
            return Err(FtpConfigError::NoOperations);
        }
        let unpinned = matches!(config.trust, FtpsTrust::Unpinned);
        let (base_tls, leaf) = tls::base_config(&config.trust, config.tls, config.reporter)
            .map_err(FtpConfigError::Tls)?;
        Ok(Self {
            shared: Arc::new(Shared {
                endpoint: config.endpoint,
                binding: config.binding,
                base_tls,
                leaf,
                unpinned,
                mlst_root_probe: config.mlst_root_probe,
                root_probe: Mutex::new(None),
                last_failure: Mutex::new(None),
                tls_profile: config.tls,
                limits: config.limits,
                passive: config.passive,
                clock,
                permits: Arc::new(Semaphore::new(config.max_operations)),
                capability: Mutex::new(CapabilityState {
                    epoch: config.capability_epoch,
                    finding: None,
                }),
                incarnations: AtomicU64::new(0),
                resolve: system_resolve,
            }),
            credentials,
        })
    }

    /// Test seam: replaces the system resolver before any operation exists.
    #[cfg(test)]
    pub(crate) fn with_resolver(mut self, resolve: ResolveFn) -> Self {
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.resolve = resolve;
        }
        self
    }

    pub(crate) fn qualification_finding(&self) -> Option<FtpQualificationFinding> {
        self.shared.capability().finding
    }

    /// The last operation's sanitized failure: codes, steps and reply codes
    /// only. Read by the Mounted Root Check, whose Driver runs one operation.
    pub(crate) fn last_failure(&self) -> Option<FtpError> {
        *self
            .shared
            .last_failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The last operation's MLST probe result (`mlst_root_probe` only).
    pub(crate) fn root_probe(&self) -> Option<RootProbe> {
        *self
            .shared
            .root_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn capability_epoch(&self) -> CapabilityEpoch {
        self.shared.capability().epoch
    }

    fn traits(&self) -> SourceTraits {
        use BrowserQualificationState::{Supported, Unknown, Unsupported};
        let state = self.shared.capability();
        let qualification = |client, server| BrowserQualification {
            reason: state.finding.map(FtpQualificationFinding::reason),
            client,
            server,
            configuration: Supported,
            application: APPLICATION,
        };
        fn capability<T>(value: T, qualification: BrowserQualification) -> Capability<T> {
            Capability {
                value: Some(value),
                qualification,
            }
        }
        let listing_server = if state.finding.is_some() {
            Unsupported
        } else {
            Unknown
        };
        SourceTraits {
            epoch: state.epoch,
            endpoint: EndpointKind::Ftps,
            binding: Some(self.shared.binding.clone()),
            enumeration: capability(
                EnumerationMode::NonResumableStream,
                qualification(Supported, listing_server),
            ),
            comparator: capability(
                BrowserComparator::NoGlobalOrder,
                qualification(Supported, Unknown),
            ),
            continuation: capability(
                CrossOperationContinuation::RestartOnly,
                qualification(Supported, Supported),
            ),
            positioning: capability(
                Positioning::ForwardOnly,
                qualification(Supported, Supported),
            ),
            consistency: capability(
                PageConsistency::TraversalObservation,
                qualification(Supported, Unknown),
            ),
            completion: capability(
                CompletionSignal::AuthenticatedTlsCloseAndControlCompletion,
                qualification(Supported, listing_server),
            ),
            // Name probes would be Ambiguous (550 is missing or denied); only
            // the Mounted Root Check's own Driver sends one MLST, outside the
            // contract's probe path.
            probe: capability(ProbeSupport::None, qualification(Unsupported, Unknown)),
            identity: capability(
                CrossOperationIdentity::None,
                qualification(Supported, Supported),
            ),
            lookup: capability(NameLookup::Unknown, qualification(Supported, Unknown)),
            hints: capability(ChangeHints::None, qualification(Supported, Supported)),
            containment: capability(
                NamespaceContainment::PathPrecheckOnly,
                qualification(Supported, Unknown),
            ),
            metadata: capability(
                NaturalMetadata {
                    size: true,
                    modified: true,
                    etag: false,
                    native_identity: false,
                },
                qualification(Supported, Unknown),
            ),
            completion_rule: FTPS_COMPLETION_RULE,
        }
    }

    /// Admission before any reservation, credential or network work.
    fn admit_preparation(
        &self,
        request: &PreparationRequest,
        stop: &FtpStop,
    ) -> Result<(), BrowserFailure> {
        let refuse = |code, limiting_axis| {
            Err(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code,
                limiting_axis,
            })
        };
        let finding = {
            let state = self.shared.capability();
            state.finding
        };
        if request.directory.expected_identity.is_some()
            || stop.operation() != request.id
            || request.scope != NativeScope::Directory
            || request.completion_rule != FTPS_COMPLETION_RULE
            || request.acquisition != BrowserLeaseAcquisition::FreshPerOperation
            || matches!(request.purpose, OperationPurpose::Probe)
            || validate_locator(&request.directory.locator, &self.shared.limits).is_err()
        {
            return refuse(BrowserErrorCode::UnsupportedPath, None);
        }
        if request.capability_epoch.0 == 0 || request.binding.as_ref() != Some(&self.shared.binding)
        {
            return refuse(BrowserErrorCode::ContinuationInvalid, None);
        }
        if finding.is_some() && request.purpose != OperationPurpose::RequalifyLimitedScope {
            return refuse(BrowserErrorCode::UnsupportedPath, None);
        }
        let limits = request.limits;
        if limits.logical_requests < 2 || limits.physical_attempts < 2 || limits.batches == 0 {
            return refuse(BrowserErrorCode::Limit, Some(BrowserLimitReason::Requests));
        }
        if limits.retained_bytes <= self.shared.limits.fixed_buffer_bytes() {
            return refuse(
                BrowserErrorCode::Limit,
                Some(BrowserLimitReason::ResourceCapacity),
            );
        }
        Ok(())
    }
}

/// Complete absolute server path: `/` or `/a/b`, no empty, `.` or `..`
/// component and no CR, LF, NUL or Telnet IAC (0xFF) byte, which a control
/// line cannot carry safely. Raw non-UTF-8 bytes are sent unchanged.
pub(crate) fn validate_locator(
    locator: &[u8],
    limits: &FtpProtocolLimits,
) -> Result<(), BrowserFailure> {
    let refuse = Err(BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::UnsupportedPath,
        limiting_axis: None,
    });
    if locator.len() > limits.locator_bytes
        || locator
            .split(|byte| *byte == b'/')
            .filter(|part| !part.is_empty())
            .count()
            > limits.locator_depth
    {
        return Err(BrowserFailure {
            qualification_reason: None,
            omissions: Default::default(),
            code: BrowserErrorCode::Limit,
            limiting_axis: Some(BrowserLimitReason::ProtocolInput),
        });
    }
    if locator.first() != Some(&b'/')
        || locator
            .iter()
            .any(|byte| matches!(byte, b'\r' | b'\n' | 0 | 0xff))
    {
        return refuse;
    }
    if locator == b"/" {
        return Ok(());
    }
    if locator[1..]
        .split(|byte| *byte == b'/')
        .any(|component| matches!(component, b"" | b"." | b".."))
    {
        return refuse;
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

impl<C: FtpCredentialSource> NamespaceDriver for FtpDriver<C> {
    type Grant = FtpGrant;
    type Stop = FtpStop;
    type Continuation = FtpContinuation;
    type Operation = FtpOperation;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        validate_locator(&parent.locator, &self.shared.limits)?;
        if entry
            .key
            .name
            .bytes()
            .iter()
            .any(|b| matches!(b, b'\r' | b'\n'))
        {
            return Err(crate::workspace_browser::policy::failure(
                BrowserErrorCode::UnsupportedPath,
            ));
        }
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: self.shared.limits.name_bytes,
                locator_bytes: self.shared.limits.locator_bytes,
                metadata_bytes: self.shared.limits.unique_bytes,
                depth: self.shared.limits.locator_depth,
            },
        )
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        validate_locator(&directory.locator, &self.shared.limits)?;
        Ok(self.traits())
    }

    /// Native file intent for Host Open Copy, with the same raw path and
    /// command-injection checks as directory navigation. No RETR occurs here.
    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        if entry.kind != super::super::wire::BrowserEntryKind::File {
            return self.child_locator(parent, entry);
        }
        validate_locator(&parent.locator, &self.shared.limits)?;
        let name = entry.key.name.bytes();
        if entry.key.facet != super::super::wire::BrowserFacet::Name
            || matches!(name, b"." | b"..")
            || name
                .iter()
                .any(|byte| matches!(byte, 0 | b'/' | b'\r' | b'\n'))
        {
            return Err(crate::workspace_browser::policy::failure(
                BrowserErrorCode::UnsupportedPath,
            ));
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
                raw_name_bytes: self.shared.limits.name_bytes,
                locator_bytes: self.shared.limits.locator_bytes,
                metadata_bytes: self.shared.limits.unique_bytes,
                depth: self.shared.limits.locator_depth,
            },
        )
    }

    fn new_stop_handle(&self, operation: OperationId) -> Self::Stop {
        FtpStop::new(operation)
    }

    async fn prepare(
        &self,
        request: PreparationRequest,
        stop: Self::Stop,
    ) -> PreparationResult<Prepared<Self::Grant>> {
        if let Err(failure) = self.admit_preparation(&request, &stop) {
            return Err(preparation_failure(&request, failure));
        }
        let clock = &*self.shared.clock;
        // Pre-Slice reservation, bounded by its own deadline.
        let permit = {
            let guard = stop::Guard::operation(&stop, clock, request.reservation_deadline);
            let permits = Arc::clone(&self.shared.permits);
            match guard
                .run(FtpStep::Reservation, Duration::MAX, permits.acquire_owned())
                .await
            {
                Ok(Ok(permit)) => permit,
                Ok(Err(_)) => {
                    return Err(preparation_failure(
                        &request,
                        BrowserFailure {
                            qualification_reason: None,
                            omissions: Default::default(),
                            code: BrowserErrorCode::EndpointUnavailable,
                            limiting_axis: None,
                        },
                    ));
                }
                Err(error) => {
                    let failure = if error.is_stop() {
                        error.browser_failure()
                    } else {
                        BrowserFailure {
                            qualification_reason: None,
                            omissions: Default::default(),
                            code: BrowserErrorCode::Limit,
                            limiting_axis: Some(BrowserLimitReason::ResourceCapacity),
                        }
                    };
                    return Err(preparation_failure(&request, failure));
                }
            }
        };
        // The Slice clock starts after the reservation, before credentials.
        let started_at = clock.now();
        let deadline = u64::try_from(request.limits.wall.as_millis())
            .ok()
            .and_then(|wall| started_at.0.checked_add(wall))
            .map_or(Tick(u64::MAX), Tick);
        // First contact reads no secret (WP11b review P2-6): its verifier
        // refuses every control certificate, so it can never sign in.
        let acquired = {
            let guard = stop::Guard::operation(&stop, clock, deadline);
            let binding = request.binding.clone();
            let unpinned = self.shared.unpinned;
            guard
                .run(FtpStep::Credential, Duration::MAX, async {
                    match binding.as_ref() {
                        Some(binding) if unpinned => self
                            .credentials
                            .admit_first_contact(binding)
                            .await
                            .map(|()| None),
                        Some(binding) => self.credentials.acquire(binding).await.map(Some),
                        None => Err(BrowserFailure {
                            qualification_reason: None,
                            omissions: Default::default(),
                            code: BrowserErrorCode::CredentialUnavailable,
                            limiting_axis: None,
                        }),
                    }
                })
                .await
        };
        let credentials = match acquired {
            Ok(Ok(None)) => None,
            Ok(Ok(Some(credentials))) if credentials.representable() => Some(credentials),
            Ok(Ok(Some(_))) => {
                drop(permit);
                return Err(preparation_failure(
                    &request,
                    BrowserFailure {
                        qualification_reason: None,
                        omissions: Default::default(),
                        code: BrowserErrorCode::Unauthorized,
                        limiting_axis: None,
                    },
                ));
            }
            Ok(Err(failure)) => {
                drop(permit);
                return Err(preparation_failure(&request, failure));
            }
            Err(error) => {
                drop(permit);
                return Err(preparation_failure(&request, error.browser_failure()));
            }
        };
        let binding = self.shared.binding.clone();
        Ok(Prepared {
            reject_grant: crate::workspace_browser::contract::release_idle_prepared,
            request,
            started_at,
            generation: None,
            grant: FtpGrant {
                binding,
                credentials,
            },
            reservations: Box::new(FtpReservation { _permit: permit }),
            preparation_cost: WorkCost::default(),
        })
    }

    fn begin(
        &self,
        prepared: PreparedOperation<Self::Grant>,
        work: NamespaceWork<Self::Continuation>,
        stop: Self::Stop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        let refuse = |code, limiting_axis| BrowserFailure {
            qualification_reason: None,
            omissions: Default::default(),
            code,
            limiting_axis,
        };
        match work {
            NamespaceWork::Enumerate(EnumerationStart::Beginning) => {}
            NamespaceWork::Enumerate(EnumerationStart::Continuation(never)) => match never {},
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(_))
            | NamespaceWork::Probes(_) => {
                return Err(prepared.reject(refuse(BrowserErrorCode::UnsupportedPath, None)));
            }
        }
        let slice = &prepared.slice;
        if slice.binding.as_ref() != Some(&prepared.grant.binding)
            || prepared.grant.binding != self.shared.binding
        {
            return Err(prepared.reject(refuse(BrowserErrorCode::ContinuationInvalid, None)));
        }
        if stop.operation() != slice.id || slice.scope != NativeScope::Directory {
            return Err(prepared.reject(refuse(BrowserErrorCode::UnsupportedPath, None)));
        }
        if self.shared.clock.now() >= slice.deadline {
            return Err(prepared.reject(refuse(
                BrowserErrorCode::OperationExpired,
                Some(BrowserLimitReason::Deadline),
            )));
        }
        let incarnation = crate::workspace_browser::contract::HandleIncarnation(
            self.shared.incarnations.fetch_add(1, Ordering::Relaxed) + 1,
        );
        Ok(FtpOperation::new(
            Arc::clone(&self.shared),
            prepared,
            stop,
            authority,
            incarnation,
        ))
    }
}

impl FtpQualificationFinding {
    fn reason(self) -> crate::workspace_browser::wire::BrowserQualificationReason {
        use crate::workspace_browser::wire::BrowserQualificationReason as R;
        match self {
            Self::MachineListingUnavailable => R::MachineListingUnavailable,
            // The contract has one TLS reason; the Mounted Root Check tells
            // these three apart (a separate reason needs a contract change).
            Self::TlsRefused | Self::DataProtectionRefused | Self::DataCertificateMismatch => {
                R::TlsListingNotQualified
            }
        }
    }
}
