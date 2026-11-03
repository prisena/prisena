//! FTPS Browser source (WP11b; ADR-0236, owner D7 on map #912). The WP11a
//! Driver runs over the registry, the vault and the native certificate
//! observation store, on the opt-in path only.
//!
//! Installing a Root is memory-only. Every finite operation acquires its own
//! vault password from the original Binding (recommended default, as for
//! SFTP) and opens one control connection (plus its data connection), which
//! it settles and closes: nothing secret is retained for the Mount's
//! lifetime. A locked vault therefore refuses every later pinned FTPS
//! operation, gestures included, as CredentialUnavailable until unlock. A
//! first contact (no trusted certificate) reads no password at all (WP11b
//! review P2-6): its verifier refuses every control certificate. A changed
//! Revision, Mount scope or certificate trust epoch fences the Root into
//! Rebinding (AwaitingActivation, D4); the next gesture installs the new
//! Binding with the new pin. FTP resolves string paths on the server and has
//! no cross-connection object identity: no containment claim, and a
//! same-name replacement is undetectable. Completed listings are at most
//! ServerReported (mirror semantics) or KnownTruncated.

use super::super::authority::Authority;
use super::super::driver::ftp::{
    CertificateDecision, FtpCredentialSource, FtpCredentials, FtpDetail, FtpDriver,
    FtpDriverConfig, FtpError, FtpProtocolLimits, FtpQualificationFinding, FtpStep,
    FtpsCertificateReporter, FtpsEndpoint, FtpsMode, FtpsTrust, ObservedCertificate, PassivePolicy,
    RootProbe, TlsProfile,
};
use super::super::settle::{Launch, Message, Reaper, retain_preparation_failure};
use super::*;
use crate::connection_registry::ftps_access::{
    FtpsAcquiredMaterial, FtpsAcquisitionError, FtpsBindingRequest,
};
use crate::connection_registry::{
    ConnectionAvailability, ConnectionProjection, MountedRootProjection,
};
use crate::ftps_certificate::{
    FtpsCertificateObservation, FtpsCertificateObservationKind, FtpsCertificateObservations,
};
use crate::ftps_settings::{FtpsCertificateFactsV1, FtpsModeV1, certificate_fingerprint};
use crate::host_api::{
    FtpsCheckRefusalCause, FtpsMountedRootCheckOutcome, FtpsQualificationFinding,
    FtpsRootListingCompleteness,
};
use std::{future::Future, pin::Pin};

/// Concurrent operations of one FTPS Binding, each one control and one data
/// connection (D8 value adopted 2026-10-31, revisable by measurement: the SFTP value; the
/// per-Connection permit and socket allowances bound it further).
const MAX_OPERATIONS_PER_BINDING: usize = 2;

pub(super) type FtpsAcquire = Arc<
    dyn Fn(
            FtpsBindingRequest,
        ) -> Pin<
            Box<dyn Future<Output = Result<FtpsAcquiredMaterial, FtpsAcquisitionError>> + Send>,
        > + Send
        + Sync,
>;

pub(super) type FtpsAdmit = Arc<
    dyn Fn(
            FtpsBindingRequest,
        ) -> Pin<Box<dyn Future<Output = Result<(), FtpsAcquisitionError>> + Send>>
        + Send
        + Sync,
>;

/// The Driver's original-Binding credential source for one installed Root.
pub(crate) struct ApplicationFtpsSource {
    binding: BindingRevision,
    /// The pin this Root's Driver applies (None: first contact).
    pin: Option<[u8; 32]>,
    acquire: FtpsAcquire,
    /// First contact's admission: no vault read (WP11b review P2-6).
    admit: FtpsAdmit,
    /// The mounted configuration is still current (None: a Mounted Root Check).
    check: Option<MountCheck>,
    /// The last refusal, which the Mounted Root Check words precisely.
    refusal: Arc<std::sync::Mutex<Option<FtpsAcquisitionError>>>,
}

impl ApplicationFtpsSource {
    pub(super) fn for_capture(&self) -> Self {
        Self {
            binding: self.binding.clone(),
            pin: self.pin,
            acquire: self.acquire.clone(),
            admit: self.admit.clone(),
            check: None,
            refusal: Arc::default(),
        }
    }

    fn request(binding: &BindingRevision) -> FtpsBindingRequest {
        FtpsBindingRequest {
            connection_id: binding.connection.clone(),
            connection_revision: binding.revision.clone(),
            credential_binding_id: binding.binding.clone(),
            trust_epoch: binding.trust_epoch,
        }
    }

    fn refused(&self, error: FtpsAcquisitionError) -> BrowserFailure {
        *self.refusal.lock().unwrap_or_else(|p| p.into_inner()) = Some(error);
        acquisition_failure(error)
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
        .min(crate::sftp_settings::MAX_TRUST_EPOCH)
}

fn acquisition_failure(error: FtpsAcquisitionError) -> BrowserFailure {
    failure(match error {
        FtpsAcquisitionError::ConfigurationChanged => BrowserErrorCode::ContinuationInvalid,
        // No connection while a current observation awaits the user (B14).
        FtpsAcquisitionError::TrustUnresolved => BrowserErrorCode::TrustChanged,
        FtpsAcquisitionError::CredentialUnavailable(ConnectionAvailability::Revoked) => {
            BrowserErrorCode::Revoked
        }
        FtpsAcquisitionError::CredentialUnavailable(_) => BrowserErrorCode::CredentialUnavailable,
        FtpsAcquisitionError::ObservationCapacity => {
            return super::super::policy::limited(BrowserLimitReason::ResourceCapacity);
        }
    })
}

impl FtpCredentialSource for ApplicationFtpsSource {
    async fn admit_first_contact(&self, binding: &BindingRevision) -> Result<(), BrowserFailure> {
        // Only a Root built without a pin is ever unpinned.
        if *binding != self.binding || self.pin.is_some() {
            return Err(failure(BrowserErrorCode::ContinuationInvalid));
        }
        if let Some(check) = &self.check {
            check().await?;
        }
        (self.admit)(Self::request(binding))
            .await
            .map_err(|error| self.refused(error))
    }

    async fn acquire(&self, binding: &BindingRevision) -> Result<FtpCredentials, BrowserFailure> {
        if *binding != self.binding {
            return Err(failure(BrowserErrorCode::ContinuationInvalid));
        }
        if let Some(check) = &self.check {
            check().await?;
        }
        let material = (self.acquire)(Self::request(binding))
            .await
            .map_err(|error| self.refused(error))?;
        // The registry's pin of this trust epoch is the one the Driver was
        // built with; anything else is a configuration change (D4).
        if material.pin != self.pin {
            return Err(failure(BrowserErrorCode::ContinuationInvalid));
        }
        Ok(material.credentials)
    }
}

/// Records every leaf decision of one Binding's Driver in the native store.
pub(crate) struct ApplicationFtpsReporter {
    binding: BindingRevision,
    host: String,
    port: u16,
    observations: Arc<FtpsCertificateObservations>,
}

impl FtpsCertificateReporter for ApplicationFtpsReporter {
    /// Called inside the TLS handshake: the store's change hint never blocks.
    fn report_certificate(&self, observed: &ObservedCertificate, decision: CertificateDecision) {
        let kind = match decision {
            CertificateDecision::Matched => {
                self.observations.matched(
                    &self.binding.connection,
                    &self.binding.revision,
                    self.binding.trust_epoch,
                    unix_ms(),
                );
                return;
            }
            CertificateDecision::FirstContact => FtpsCertificateObservationKind::FirstContact,
            CertificateDecision::Changed => FtpsCertificateObservationKind::Changed,
        };
        // An unnamed observation is not recorded; the operation still
        // stopped. A stale Binding's report, or one a review already covers,
        // is dropped by the store (the operation stopped either way).
        let Some(id) = FtpsCertificateObservations::mint_id() else {
            return;
        };
        let _ = self.observations.record(FtpsCertificateObservation {
            id,
            connection_id: self.binding.connection.clone(),
            connection_revision: self.binding.revision.clone(),
            trust_epoch: self.binding.trust_epoch,
            host: self.host.clone(),
            port: self.port,
            sha256: observed.sha256,
            // Canonical text from the digest itself, never a reported string.
            fingerprint: certificate_fingerprint(observed.sha256),
            facts: FtpsCertificateFactsV1::from_observed(&observed.facts),
            kind,
            observed_at_unix_ms: unix_ms(),
        });
    }
}

/// What one FTPS configuration binds: the Binding (its trust epoch is the
/// confirmed certificate's, 0 before first confirmation), the endpoint and
/// mode, and the pin of that epoch.
#[derive(Clone, Debug, Eq, PartialEq)]
struct FtpsBindingFacts {
    binding: BindingRevision,
    host: String,
    port: u16,
    mode: FtpsModeV1,
    pin: Option<[u8; 32]>,
}

fn ftps_binding(connection: &ConnectionProjection) -> Option<FtpsBindingFacts> {
    let access = connection.access.ftps()?;
    let trust = connection
        .certificate_trust
        .as_ref()
        .filter(|trust| access.same_endpoint(trust.host(), trust.port()));
    let host = if access.host().contains(':') {
        format!("[{}]", access.host())
    } else {
        access.host().to_owned()
    };
    Some(FtpsBindingFacts {
        binding: BindingRevision {
            connection: connection.connection_id.clone(),
            revision: connection.connection_revision.clone(),
            binding: connection.credential_binding_id.clone(),
            endpoint: format!("ftps://{host}:{}", access.port()),
            trust_epoch: trust.map_or(0, crate::ftps_settings::FtpsCertificateTrustV1::trust_epoch),
        },
        host: access.host().to_owned(),
        port: access.port(),
        mode: access.mode(),
        pin: trust.and_then(crate::ftps_settings::FtpsCertificateTrustV1::sha256),
    })
}

fn registry_acquire(registry: &impl BrowserMountAccess) -> FtpsAcquire {
    let registry = registry.clone();
    Arc::new(move |request| {
        let registry = registry.clone();
        Box::pin(async move { registry.acquire_ftps(request).await })
    })
}

fn registry_admit(registry: &impl BrowserMountAccess) -> FtpsAdmit {
    let registry = registry.clone();
    Arc::new(move |request| {
        let registry = registry.clone();
        Box::pin(async move { registry.admit_ftps_first_contact(request).await })
    })
}

/// The original-Binding source of one Root or one Mounted Root Check.
fn ftps_source(
    registry: &impl BrowserMountAccess,
    facts: &FtpsBindingFacts,
    check: Option<MountCheck>,
) -> ApplicationFtpsSource {
    ApplicationFtpsSource {
        binding: facts.binding.clone(),
        pin: facts.pin,
        acquire: registry_acquire(registry),
        admit: registry_admit(registry),
        check,
        refusal: Arc::default(),
    }
}

fn display_path(connection: &ConnectionProjection, mount: &MountedRootProjection) -> String {
    let (Some(access), Some(root)) = (connection.access.ftps(), mount.root.ftps()) else {
        return mount.display_name.clone();
    };
    let host = if access.host().contains(':') {
        format!("[{}]", access.host())
    } else {
        access.host().to_owned()
    };
    format!(
        "ftps://{}@{host}:{}{}",
        access.username(),
        access.port(),
        root.absolute_path()
    )
}

/// One Driver for one Binding: the configured endpoint and mode, the pin of
/// its trust epoch (or the unpinned first-contact mode) and the reporter.
/// A Mounted Root Check's Driver also types the path with MLST first.
fn ftps_driver(
    facts: &FtpsBindingFacts,
    source: ApplicationFtpsSource,
    observations: Arc<FtpsCertificateObservations>,
    policy: &Policy,
    clock: Arc<dyn BrowserClock>,
    root_check: bool,
) -> Result<FtpDriver<ApplicationFtpsSource>, BrowserFailure> {
    let mode = match facts.mode {
        FtpsModeV1::Explicit => FtpsMode::Explicit,
        FtpsModeV1::Implicit => FtpsMode::Implicit,
    };
    let endpoint = FtpsEndpoint::new(&facts.host, facts.port, mode)
        .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?;
    let limits = FtpProtocolLimits::from_policy(policy)
        .map_err(|_| super::super::policy::limited(BrowserLimitReason::ProtocolInput))?;
    let limits = if root_check {
        limits.for_mlst_probe()
    } else {
        limits
    };
    let max_operations = MAX_OPERATIONS_PER_BINDING
        .min(usize::try_from(policy.scheduler.per_connection.permits).unwrap_or(usize::MAX))
        .min(usize::try_from(policy.scheduler.per_connection.sockets / 2).unwrap_or(usize::MAX))
        .max(1);
    let reporter: Arc<dyn FtpsCertificateReporter> = Arc::new(ApplicationFtpsReporter {
        binding: facts.binding.clone(),
        host: facts.host.clone(),
        port: facts.port,
        observations,
    });
    FtpDriver::new(
        FtpDriverConfig {
            mlst_root_probe: root_check,
            endpoint,
            trust: facts
                .pin
                .map_or(FtpsTrust::Unpinned, FtpsTrust::PinnedLeafSha256),
            reporter: Some(reporter),
            binding: facts.binding.clone(),
            capability_epoch: CapabilityEpoch(0),
            limits,
            passive: PassivePolicy::EpsvThenPasv,
            max_operations,
            tls: TlsProfile::default(),
        },
        source,
        clock,
    )
    .map_err(|_| super::super::policy::limited(BrowserLimitReason::ProtocolInput))
}

impl ApplicationBrowser {
    /// Compares the live registry with the installed Root at every
    /// acquisition: Revision, Mount scope, trust epoch and pin.
    fn ftps_mount_check(
        self: &Arc<Self>,
        registry: impl BrowserMountAccess,
        document: BrowserDocument,
        root: String,
        mount: MountedRootProjection,
        facts: FtpsBindingFacts,
        version: u64,
    ) -> MountCheck {
        let weak = Arc::downgrade(self);
        Arc::new(move || {
            let weak = weak.clone();
            let registry = registry.clone();
            let document = document.clone();
            let root = root.clone();
            let mount = mount.clone();
            let facts = facts.clone();
            Box::pin(async move {
                let browser = weak
                    .upgrade()
                    .ok_or_else(|| failure(BrowserErrorCode::Cancelled))?;
                let current_configuration = registry.configuration(&mount.mount_id).await;
                let mut state = browser.state.lock().unwrap_or_else(|p| p.into_inner());
                current(&state, &document).map_err(command_failure)?;
                if state.preparation_version != version
                    || state.root.as_ref().is_none_or(|id| id.0 != root)
                {
                    return Err(failure(BrowserErrorCode::Cancelled));
                }
                let unchanged = current_configuration.is_ok_and(|(now_mount, now_connection)| {
                    now_mount.root == mount.root
                        && ftps_binding(&now_connection).is_some_and(|now| now == facts)
                });
                if !unchanged {
                    Self::configuration_changed_state(&mut state);
                    return Err(failure(BrowserErrorCode::ContinuationInvalid));
                }
                Ok(())
            })
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn prepare_ftps_source(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        gesture: bool,
        registry: &impl BrowserMountAccess,
        permit: &BrowserPreparationPermit,
        mount: MountedRootProjection,
        connection: ConnectionProjection,
    ) -> Result<(), BrowserCommandRefusal> {
        let (Some(facts), Some(scope)) = (ftps_binding(&connection), mount.root.ftps()) else {
            return Err(unavailable(BrowserErrorCode::UnsupportedPath));
        };
        self.registry_configuration(
            connection.connection_revision.clone(),
            mount.root.clone(),
            facts.binding.trust_epoch,
        );
        if !self.needs_source(&document, &root_id, gesture) {
            return Ok(());
        }
        permit.check()?;
        let version = self.preparation_version();
        let crate::workspace_root::BrowserRootSource::Ftps { recognition } = workbench
            .workspace()
            .browser_source(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
        else {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        };
        let observations = registry
            .ftps_certificates()
            .await
            .ok_or_else(|| unavailable(BrowserErrorCode::CredentialUnavailable))?;
        permit.check()?;
        let check = self.ftps_mount_check(
            registry.clone(),
            document.clone(),
            root_id.clone(),
            mount.clone(),
            facts.clone(),
            version,
        );
        let source = ftps_source(registry, &facts, Some(check));
        self.install_ftps(
            &document,
            &root_id,
            scope.absolute_path().as_bytes().to_vec(),
            &facts,
            source,
            observations,
            version,
        )?;
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .recognizer = Some(super::recognition::Recognizer::Ftps(recognition));
        workbench
            .workspace()
            .publish_browser_remote_presentation(
                &root_id,
                crate::workspace_root::RemoteRootFacts {
                    mount_id: mount.mount_id.clone(),
                    connection_id: connection.connection_id.clone(),
                    connection_name: connection.display_name.clone(),
                    connection_revision: connection.connection_revision.clone(),
                    transport: crate::workspace_root::RemoteRootTransport::FtpsPinnedCertificate,
                    file_open: crate::workspace_root::RemoteRootFileOpen::captured_copy(),
                },
                mount.display_name.clone(),
                display_path(&connection, &mount),
            )
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.finish_preparation(&workbench, &root_id)
    }

    /// Memory-only: no acquisition, connection or secret. Each operation
    /// later acquires from the source and debits one connection attempt.
    #[allow(clippy::too_many_arguments)]
    fn install_ftps(
        &self,
        document: &BrowserDocument,
        root: &str,
        locator: Vec<u8>,
        facts: &FtpsBindingFacts,
        source: ApplicationFtpsSource,
        observations: Arc<FtpsCertificateObservations>,
        version: u64,
    ) -> Result<(), BrowserCommandRefusal> {
        let policy = self.runtime.scheduler.policy();
        let binding = facts.binding.clone();
        let root_id = BrowserRootId(root.to_owned());
        let mount = MountAuthorityEpoch(next_id().map_err(refusal)?);
        let driver = ftps_driver(
            facts,
            source,
            observations,
            &policy,
            self.runtime.clock.clone(),
            false,
        )
        .map_err(refusal)?;
        let mut browser = StorageBrowser::with_scheduler(
            Arc::new(WakeDriver {
                driver: Arc::new(driver),
                wake: self.wake.clone(),
            }),
            self.runtime.clock.clone(),
            self.runtime.scheduler.clone(),
        )
        .map_err(refusal)?;
        browser.set_wake(self.wake.clone());
        browser
            .register_owner(document.0.clone())
            .map_err(refusal)?;
        browser
            .register_root(RootRegistration {
                window: document.0.window,
                root: root_id.clone(),
                mount_epoch: mount,
                locator: locator.clone(),
                binding: Some(binding.clone()),
                acquisition: BrowserLeaseAcquisition::FreshPerOperation,
                calibration: BrowserCalibrationMode::BudgetedWhileActivated,
                activated: true,
            })
            .map_err(refusal)?;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        if state.preparation_version != version || state.root.as_ref() != Some(&root_id) {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        state.engine = Some(Engine::Ftps(browser));
        state.engine_version = Some(version);
        state.root = Some(root_id);
        state.mount = mount;
        state.binding = Some(binding);
        state.mounted_lease = None;
        state.local_handle = None;
        state.rebinding = false;
        state.subscriptions.clear();
        state.inner_sequence = 0;
        state.remote_root = Some(locator);
        Ok(())
    }
}

fn command_failure(refusal: BrowserCommandRefusal) -> BrowserFailure {
    failure(match refusal {
        BrowserCommandRefusal::Unavailable { issue } => issue.code,
        BrowserCommandRefusal::StaleDirectoryBinding => BrowserErrorCode::ContinuationInvalid,
        _ => BrowserErrorCode::Cancelled,
    })
}

/// The FTPS Mounted Root Check (WP11b): one finite, budgeted Driver
/// operation outside any Window. It opens one control connection, types the
/// Mount path with MLST and, for a directory, lists it with MLSD, stopping
/// after the first batch; it reads no file content and counts one connection
/// attempt, like any FTPS operation. A control certificate it observes is
/// reported for explicit confirmation. A directory result is at most
/// server-reported: FTP answers 550 for a missing and a refused path alike,
/// has no cross-connection object identity, and a string path cannot prove
/// that no intermediate directory is replaced later.
pub async fn check_ftps_mounted_root(
    registry: &impl BrowserMountAccess,
    mount_id: &str,
    expected_connection_revision: &str,
) -> Result<FtpsRootCheckReport, BrowserCommandRefusal> {
    let (mount, connection) = registry.configuration(mount_id).await?;
    if connection.connection_revision != expected_connection_revision {
        return Err(BrowserCommandRefusal::StaleDirectoryBinding);
    }
    let (Some(facts), Some(scope)) = (ftps_binding(&connection), mount.root.ftps()) else {
        return Err(unavailable(BrowserErrorCode::UnsupportedPath));
    };
    let observations = registry
        .ftps_certificates()
        .await
        .ok_or_else(|| unavailable(BrowserErrorCode::CredentialUnavailable))?;
    let runtime = Runtime::shared()?;
    let source = ftps_source(registry, &facts, None);
    let trust_epoch = facts.binding.trust_epoch;
    let absolute_path = scope.absolute_path().to_owned();
    let outcome = run_ftps_root_check(
        &runtime,
        &facts,
        source,
        observations,
        absolute_path.as_bytes(),
    )
    .await?;
    Ok(FtpsRootCheckReport {
        trust_epoch,
        absolute_path,
        outcome,
    })
}

/// What one Mounted Root Check examined and found: the Binding's trust epoch
/// and the literal path, so a later edit cannot adopt the result.
pub struct FtpsRootCheckReport {
    pub trust_epoch: u64,
    pub absolute_path: String,
    pub outcome: FtpsMountedRootCheckOutcome,
}

fn qualification(finding: Option<FtpQualificationFinding>) -> FtpsQualificationFinding {
    match finding {
        Some(FtpQualificationFinding::TlsRefused) => FtpsQualificationFinding::TlsRefused,
        Some(FtpQualificationFinding::DataProtectionRefused) => {
            FtpsQualificationFinding::DataProtectionRefused
        }
        Some(FtpQualificationFinding::DataCertificateMismatch) => {
            FtpsQualificationFinding::DataCertificateMismatch
        }
        Some(FtpQualificationFinding::MachineListingUnavailable) | None => {
            FtpsQualificationFinding::MachineListingUnavailable
        }
    }
}

/// The check's own first-batch limits stopped a listing that was still
/// running normally (WP11b review F1b): never a Driver failure.
fn stopped_at_own_limit(detail: Option<FtpError>) -> bool {
    matches!(
        detail.map(|error| error.detail),
        Some(FtpDetail::Limit(
            BrowserLimitReason::Entries | BrowserLimitReason::Requests | BrowserLimitReason::Bytes
        ))
    )
}

/// The failure came from the listing itself: MLSD had been answered with a
/// preliminary reply and its data connection or completion failed.
fn failed_while_listing(detail: Option<FtpError>) -> bool {
    matches!(
        detail.map(|error| error.detail),
        Some(
            FtpDetail::DataEnd(_)
                | FtpDetail::Reply {
                    step: FtpStep::Completion,
                    ..
                }
                | FtpDetail::Io {
                    step: FtpStep::Data | FtpStep::Completion,
                    ..
                }
                | FtpDetail::Timeout(FtpStep::Data | FtpStep::Completion)
                | FtpDetail::ControlClosed(FtpStep::Completion)
                | FtpDetail::ReplyBound {
                    step: FtpStep::Completion,
                    ..
                }
        )
    )
}

/// One reason per wording for a check that stopped before the path.
fn refusal_cause(
    error: &BrowserFailure,
    detail: Option<FtpError>,
    acquisition: Option<FtpsAcquisitionError>,
    attempts_exhausted: bool,
) -> FtpsCheckRefusalCause {
    use FtpsCheckRefusalCause as Cause;
    match acquisition {
        Some(FtpsAcquisitionError::TrustUnresolved) => return Cause::CertificateAwaitingReview,
        Some(FtpsAcquisitionError::CredentialUnavailable(ConnectionAvailability::Locked)) => {
            return Cause::VaultLocked;
        }
        Some(FtpsAcquisitionError::CredentialUnavailable(_)) => return Cause::PasswordUnavailable,
        Some(FtpsAcquisitionError::ObservationCapacity) => return Cause::ObservationCapacity,
        Some(FtpsAcquisitionError::ConfigurationChanged) => return Cause::ConnectionChanged,
        None => {}
    }
    match detail.map(|error| error.detail) {
        Some(FtpDetail::Certificate(_)) => return Cause::CertificateObserved,
        Some(FtpDetail::CertificateKeyNotProven(_)) => return Cause::CertificateKeyNotProven,
        Some(FtpDetail::CertificateUnusable(_)) => return Cause::CertificateUnusable,
        Some(
            FtpDetail::CredentialNotRepresentable
            | FtpDetail::Reply {
                step: FtpStep::User | FtpStep::Pass,
                ..
            },
        ) => return Cause::SignInRefused,
        Some(
            FtpDetail::Limit(BrowserLimitReason::ProtocolInput | BrowserLimitReason::Bytes)
            | FtpDetail::ReplyBound { .. },
        ) => return Cause::ProtocolLimit,
        Some(FtpDetail::OperationExpired) => return Cause::TimedOut,
        _ => {}
    }
    match error.code {
        BrowserErrorCode::TrustChanged => Cause::CertificateObserved,
        BrowserErrorCode::CredentialUnavailable => Cause::PasswordUnavailable,
        BrowserErrorCode::Unauthorized => Cause::SignInRefused,
        BrowserErrorCode::EndpointUnavailable => Cause::EndpointUnavailable,
        BrowserErrorCode::OperationExpired => Cause::TimedOut,
        BrowserErrorCode::ContinuationInvalid => Cause::ConnectionChanged,
        BrowserErrorCode::UnsupportedPath => Cause::RequestRefused,
        BrowserErrorCode::Limit => match error.limiting_axis {
            Some(BrowserLimitReason::Requests) if attempts_exhausted => Cause::AttemptBudget,
            Some(BrowserLimitReason::Requests) => Cause::RequestRate,
            Some(BrowserLimitReason::Bytes | BrowserLimitReason::ProtocolInput) => {
                Cause::ProtocolLimit
            }
            Some(BrowserLimitReason::Deadline) => Cause::TimedOut,
            _ => Cause::Capacity,
        },
        _ => Cause::Other,
    }
}

fn count(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// What the check observed, in the order of evidence: a legal end, the MLST
/// type, the check's own limit after a listed batch, a failure while
/// listing, a 550, a qualification finding, then why it stopped earlier.
struct CheckObservation {
    end: Option<EnumerationEndEvidence>,
    probe: Option<RootProbe>,
    failure: Option<BrowserFailure>,
    detail: Option<FtpError>,
    finding: Option<FtpQualificationFinding>,
    acquisition: Option<FtpsAcquisitionError>,
    attempts_exhausted: bool,
    listed: bool,
    entries: u32,
    omitted: u64,
}

fn classify_root_check(observed: CheckObservation) -> FtpsMountedRootCheckOutcome {
    let CheckObservation {
        end,
        probe,
        failure: failed,
        detail,
        finding,
        acquisition,
        attempts_exhausted,
        listed,
        entries,
        omitted,
    } = observed;
    // The same completion rule as the Browser, omissions included (F1).
    if let Some(end) = end {
        return match end.completed_basis() {
            Some(basis) => FtpsMountedRootCheckOutcome::Directory {
                completeness: match basis {
                    CompletenessBasis::KnownTruncated => {
                        FtpsRootListingCompleteness::KnownTruncated
                    }
                    _ => FtpsRootListingCompleteness::ServerReported,
                },
                entries,
                omitted_names: count(
                    end.omissions
                        .unrepresentable
                        .saturating_add(end.omissions.client_skipped),
                ),
                server_truncated: end.omissions.known_truncated,
            },
            None => FtpsMountedRootCheckOutcome::Interrupted {
                entries,
                issue: issue(failure(BrowserErrorCode::Protocol)),
            },
        };
    }
    if let Some(RootProbe::NotDirectory(entry_kind)) = probe {
        return FtpsMountedRootCheckOutcome::NotDirectory { entry_kind };
    }
    let Some(error) = failed else {
        // No terminal and no end: the runner stopped at the check's own
        // batch boundary while the listing ran on.
        return if listed {
            FtpsMountedRootCheckOutcome::Directory {
                completeness: FtpsRootListingCompleteness::FirstBatchOnly,
                entries,
                omitted_names: count(omitted),
                server_truncated: false,
            }
        } else {
            FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::Other,
                issue: issue(failure(BrowserErrorCode::UnknownCause)),
            }
        };
    };
    if listed && stopped_at_own_limit(detail) {
        return FtpsMountedRootCheckOutcome::Directory {
            completeness: FtpsRootListingCompleteness::FirstBatchOnly,
            entries,
            omitted_names: count(omitted),
            server_truncated: false,
        };
    }
    if listed || failed_while_listing(detail) {
        return FtpsMountedRootCheckOutcome::Interrupted {
            entries,
            issue: issue(error),
        };
    }
    if error.qualification_reason.is_some() {
        return FtpsMountedRootCheckOutcome::NotQualified {
            finding: qualification(finding),
            issue: issue(error),
        };
    }
    // 550 (missing or refused) and 530 to MLST or MLSD are the server's
    // answer about this path: no proof either way.
    if matches!(
        error.code,
        BrowserErrorCode::UnknownCause | BrowserErrorCode::PermissionDenied
    ) {
        return FtpsMountedRootCheckOutcome::Indeterminate {
            issue: issue(error),
        };
    }
    FtpsMountedRootCheckOutcome::Refused {
        cause: refusal_cause(&error, detail, acquisition, attempts_exhausted),
        issue: issue(error),
    }
}

/// One check operation through the core's own launch, authority, budget
/// and settlement machinery (the same seams a Browser Slice uses).
async fn run_ftps_root_check(
    runtime: &Runtime,
    facts: &FtpsBindingFacts,
    source: ApplicationFtpsSource,
    observations: Arc<FtpsCertificateObservations>,
    path: &[u8],
) -> Result<FtpsMountedRootCheckOutcome, BrowserCommandRefusal> {
    let policy = runtime.scheduler.policy();
    let clock = runtime.clock.clone();
    let binding = facts.binding.clone();
    let refusals = Arc::clone(&source.refusal);
    let driver = Arc::new(
        ftps_driver(facts, source, observations, &policy, clock.clone(), true).map_err(refusal)?,
    );
    let owner = NativeOwner {
        window: OwnerId(next_id().map_err(refusal)?),
        document: OwnerDocumentEpoch(1),
    };
    let directory = DirectoryBinding {
        owner: owner.clone(),
        root: BrowserRootId("ftps-mounted-root-check".into()),
        mount_epoch: MountAuthorityEpoch(next_id().map_err(refusal)?),
        directory_epoch: directory_epoch().map_err(refusal)?,
        locator: path.to_vec(),
        expected_identity: None,
    };
    let traits = driver.source_traits(&directory).map_err(refusal)?;
    let (limits, cleanup) = policy.ftps_root_check_limits();
    let pass = PassId(next_id().map_err(refusal)?);
    let request = PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(next_id().map_err(refusal)?),
        owner,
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
        capability_epoch: CapabilityEpoch(next_id().map_err(refusal)?),
        policy_epoch: policy.epoch,
        completion_rule: traits.completion_rule,
        acquisition: BrowserLeaseAcquisition::FreshPerOperation,
        scheduling_class: BrowserInterest::ForegroundDirect,
        reservation_deadline: super::super::policy::after(clock.now(), limits.wall),
    };
    let account = Account::directory(&directory, Some(&binding), pass);
    // A refused admission (the Binding's connection-attempt budget or
    // request rate, capacity) is an ordinary outcome the panel shows;
    // nothing was sent.
    if let Err(error) = runtime.scheduler.admit_ftps_operation(
        &account,
        BrowserInterest::ForegroundDirect,
        clock.now(),
    ) {
        let attempts_exhausted = runtime
            .scheduler
            .fresh_connection_attempts_exhausted(&account, clock.now());
        return Ok(FtpsMountedRootCheckOutcome::Refused {
            cause: refusal_cause(&error, None, None, attempts_exhausted),
            issue: issue(error),
        });
    }
    let payment = match runtime.scheduler.reserve(
        account.clone(),
        LiveResources {
            bytes: limits.retained_bytes,
            tasks: policy.scheduler.per_pass.tasks,
            permits: 1,
            file_descriptors: policy.scheduler.per_pass.file_descriptors,
            sockets: policy.scheduler.per_pass.sockets,
        },
    ) {
        Ok(payment) => payment,
        Err(error) => {
            return Ok(FtpsMountedRootCheckOutcome::Refused {
                cause: FtpsCheckRefusalCause::Capacity,
                issue: issue(error),
            });
        }
    };
    let authority =
        Arc::new(Authority::new(runtime.scheduler.clone(), clock.clone()).map_err(refusal)?);
    let reaper = Reaper::new(runtime.scheduler.clone());
    let id = request.id;
    let mut running = Launch {
        driver: driver.clone(),
        authority: authority.clone(),
        clock: clock.clone(),
        policy,
        request,
        credential_debit: None,
        work: Arc::new(std::sync::Mutex::new(Some(NamespaceWork::Enumerate(
            EnumerationStart::Beginning,
        )))),
        previous_payment: None,
        payment: payment.clone(),
        reaper: reaper.clone(),
        // The check awaits its own channel; there is no pump to wake.
        wake: None,
    }
    .spawn();
    let mut end = None;
    let mut failed = None;
    let mut entries = 0u32;
    let mut omitted = 0u64;
    let mut listed = false;
    while let Some(message) = running.messages.recv().await {
        match message {
            Message::Ready { .. } | Message::Paused { .. } => {}
            Message::Step { step, resume } => {
                match step {
                    DriverStep::Batch(batch) => {
                        listed = true;
                        entries = entries
                            .saturating_add(u32::try_from(batch.entries.len()).unwrap_or(u32::MAX));
                        omitted = omitted
                            .saturating_add(batch.omissions.unrepresentable)
                            .saturating_add(batch.omissions.client_skipped);
                    }
                    DriverStep::End(evidence) => end = Some(evidence),
                    DriverStep::Failed(error) => {
                        failed.get_or_insert(error);
                    }
                    _ => {}
                }
                let _ = resume.send(());
            }
            Message::PreparationFailed(mut error) => {
                failed.get_or_insert(error.failure.clone());
                retain_preparation_failure(&mut error, payment.clone(), &reaper, &authority);
                break;
            }
            Message::Finished { mut result, .. } => {
                result.settlement.facts.projection = ProjectionSettlement::Refused;
                super::super::settle::discard_continuation(&mut result);
                result.settlement = authority.settle_operation(
                    id,
                    result.settlement.facts,
                    result.settlement.remaining,
                );
                reaper.settle(payment.clone(), result.settlement);
                break;
            }
        }
    }
    running.messages.close();
    // The runner has sent its terminal message; its task ends promptly. A
    // still-registered operation keeps its payment with the reaper.
    let _ = (&mut running.join).await;
    if authority.cost(id).is_some() && authority.retire(id).is_err() {
        payment.quarantine();
    }
    let acquisition = *refusals.lock().unwrap_or_else(|p| p.into_inner());
    Ok(classify_root_check(CheckObservation {
        end,
        probe: driver.root_probe(),
        failure: failed,
        detail: driver.last_failure(),
        finding: driver.qualification_finding(),
        acquisition,
        attempts_exhausted: runtime
            .scheduler
            .fresh_connection_attempts_exhausted(&account, clock.now()),
        listed,
        entries,
        omitted,
    }))
}

#[cfg(test)]
mod tests;
