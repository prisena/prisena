//! SFTP Browser source (WP10b; ADR-0237, owner D6 on map #912). The WP10a
//! Driver runs over the registry, the vault and the native host-key
//! observation store, on the opt-in path only.
//!
//! Installing a Root is memory-only. Every finite operation acquires its own
//! vault material from the original Binding (recommended default) and makes
//! one SSH connection: nothing secret is retained for the Mount's lifetime.
//! A locked vault therefore refuses every later SFTP operation, gestures
//! included, as CredentialUnavailable until unlock; unlike S3, whose gestures
//! keep the mounted AccessLease Generation (ADR-0239, WP9). A changed
//! Revision, Mount scope or host-key trust epoch fences the Root into
//! Rebinding (AwaitingActivation, D4); the next gesture installs the new
//! Binding. SFTP v3 has no object identity and resolves every path on the
//! server: no containment claim, and same-name replacement is undetectable.

use super::super::authority::Authority;
use super::super::driver::sftp::{
    HostKeyDecision, ObservedHostKey, RusshTransport, SftpBindingSource, SftpDriver,
    SftpDriverConfig, SftpMaterial, SftpTransport,
};
use super::super::settle::{Launch, Message, Reaper, retain_preparation_failure};
use super::*;
use crate::connection_registry::sftp_access::{
    SftpAcquiredMaterial, SftpAcquisitionError, SftpBindingRequest,
};
use crate::connection_registry::{ConnectionProjection, MountedRootProjection};
use crate::host_api::{SftpMountedRootCheckOutcome, SftpRootCheckProof};
use crate::sftp_host_key::{
    SftpHostKeyObservation, SftpHostKeyObservationKind, SftpHostKeyObservations,
};
use russh::keys::ssh_key::Fingerprint;
use std::{future::Future, pin::Pin};

pub(super) type SftpAcquire = Arc<
    dyn Fn(
            SftpBindingRequest,
        ) -> Pin<
            Box<dyn Future<Output = Result<SftpAcquiredMaterial, SftpAcquisitionError>> + Send>,
        > + Send
        + Sync,
>;

/// The Driver's original-Binding inputs for one installed SFTP Root.
pub(crate) struct ApplicationSftpSource {
    binding: BindingRevision,
    host: String,
    port: u16,
    acquire: SftpAcquire,
    /// The mounted configuration is still current (None: a Mounted Root Check).
    check: Option<MountCheck>,
    observations: Arc<SftpHostKeyObservations>,
}

impl super::super::driver::sftp::SftpCaptureSource for ApplicationSftpSource {
    async fn acquire(
        &self,
        binding: &BindingRevision,
    ) -> Result<SftpMaterial, SftpAcquisitionError> {
        if *binding != self.binding {
            return Err(SftpAcquisitionError::ConfigurationChanged);
        }
        // Captures retain the original registry Binding beyond Browser Root
        // removal/replacement. The registry acquisition revalidates it; the
        // Window-owned Host Job, rather than a Browser view, owns its stop.
        (self.acquire)(SftpBindingRequest {
            connection_id: binding.connection.clone(),
            connection_revision: binding.revision.clone(),
            credential_binding_id: binding.binding.clone(),
            trust_epoch: binding.trust_epoch,
        })
        .await
        .map(|material| material.0)
    }

    fn report_host_key(
        &self,
        binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    ) {
        SftpBindingSource::report_host_key(self, binding, observed, decision);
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

fn acquisition_failure(error: SftpAcquisitionError) -> BrowserFailure {
    failure(match error {
        SftpAcquisitionError::ConfigurationChanged => BrowserErrorCode::ContinuationInvalid,
        // No connection while a current observation awaits the user (B14).
        SftpAcquisitionError::TrustUnresolved => BrowserErrorCode::TrustChanged,
        SftpAcquisitionError::CredentialUnavailable(_) => BrowserErrorCode::CredentialUnavailable,
        SftpAcquisitionError::ObservationCapacity => {
            return super::super::policy::limited(BrowserLimitReason::ResourceCapacity);
        }
    })
}

impl SftpBindingSource for ApplicationSftpSource {
    async fn acquire(&self, binding: &BindingRevision) -> Result<SftpMaterial, BrowserFailure> {
        if *binding != self.binding {
            return Err(failure(BrowserErrorCode::ContinuationInvalid));
        }
        if let Some(check) = &self.check {
            check().await?;
        }
        (self.acquire)(SftpBindingRequest {
            connection_id: binding.connection.clone(),
            connection_revision: binding.revision.clone(),
            credential_binding_id: binding.binding.clone(),
            trust_epoch: binding.trust_epoch,
        })
        .await
        .map(|material| material.0)
        .map_err(acquisition_failure)
    }

    /// Records natively; the store's change hint never blocks this task.
    fn report_host_key(
        &self,
        binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    ) {
        let kind = match decision {
            HostKeyDecision::Matched => {
                self.observations.matched(
                    &binding.connection,
                    &binding.revision,
                    binding.trust_epoch,
                    unix_ms(),
                );
                return;
            }
            HostKeyDecision::FirstContact => SftpHostKeyObservationKind::FirstContact,
            HostKeyDecision::Changed => SftpHostKeyObservationKind::Changed,
            HostKeyDecision::CertificateRefused => SftpHostKeyObservationKind::CertificateRefused,
        };
        // An unnamed observation is not recorded; the operation still stopped.
        // A stale Binding's report, or one a review already covers, is
        // dropped by the store (the operation stopped either way).
        let Some(id) = SftpHostKeyObservations::mint_id() else {
            return;
        };
        let _ = self.observations.record(SftpHostKeyObservation {
            id,
            connection_id: binding.connection.clone(),
            connection_revision: binding.revision.clone(),
            trust_epoch: binding.trust_epoch,
            host: self.host.clone(),
            port: self.port,
            algorithm: observed.algorithm.clone(),
            sha256: observed.sha256,
            // Canonical text from the digest itself, never a reported string.
            fingerprint: Fingerprint::Sha256(observed.sha256).to_string(),
            kind,
            observed_at_unix_ms: unix_ms(),
        });
    }
}

/// The Binding a configuration names: its trust epoch is the confirmed
/// key's (0 before first confirmation).
fn sftp_binding(connection: &ConnectionProjection) -> Option<(BindingRevision, String, u16)> {
    let access = connection.access.sftp()?;
    Some((
        BindingRevision {
            connection: connection.connection_id.clone(),
            revision: connection.connection_revision.clone(),
            binding: connection.credential_binding_id.clone(),
            endpoint: if access.host().contains(':') {
                format!("sftp://[{}]:{}", access.host(), access.port())
            } else {
                format!("sftp://{}:{}", access.host(), access.port())
            },
            trust_epoch: trust_epoch(connection),
        },
        access.host().to_owned(),
        access.port(),
    ))
}

fn trust_epoch(connection: &ConnectionProjection) -> u64 {
    connection
        .host_key_trust
        .as_ref()
        .map_or(0, crate::sftp_settings::SftpHostKeyTrustV1::trust_epoch)
}

fn registry_acquire(registry: &impl BrowserMountAccess) -> SftpAcquire {
    let registry = registry.clone();
    Arc::new(move |request| {
        let registry = registry.clone();
        Box::pin(async move { registry.acquire_sftp(request).await })
    })
}

fn display_path(connection: &ConnectionProjection, mount: &MountedRootProjection) -> String {
    let (Some(access), Some(root)) = (connection.access.sftp(), mount.root.sftp()) else {
        return mount.display_name.clone();
    };
    let host = if access.host().contains(':') {
        format!("[{}]", access.host())
    } else {
        access.host().to_owned()
    };
    format!(
        "sftp://{}@{host}:{}{}",
        access.username(),
        access.port(),
        root.absolute_path()
    )
}

impl ApplicationBrowser {
    /// Compares the live registry with the installed Root at every
    /// acquisition: Revision, Mount scope and trust epoch.
    fn sftp_mount_check(
        self: &Arc<Self>,
        registry: impl BrowserMountAccess,
        document: BrowserDocument,
        root: String,
        mount: MountedRootProjection,
        binding: BindingRevision,
        version: u64,
    ) -> MountCheck {
        let weak = Arc::downgrade(self);
        Arc::new(move || {
            let weak = weak.clone();
            let registry = registry.clone();
            let document = document.clone();
            let root = root.clone();
            let mount = mount.clone();
            let binding = binding.clone();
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
                        && sftp_binding(&now_connection).is_some_and(|(now, ..)| now == binding)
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
    pub(super) async fn prepare_sftp_source(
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
        self.prepare_sftp_source_with(
            workbench,
            document,
            root_id,
            gesture,
            registry,
            permit,
            (mount, connection),
            RusshTransport,
            Engine::Sftp,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn prepare_sftp_source_with<T: SftpTransport>(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        gesture: bool,
        registry: &impl BrowserMountAccess,
        permit: &BrowserPreparationPermit,
        (mount, connection): (MountedRootProjection, ConnectionProjection),
        transport: T,
        engine: impl FnOnce(StorageBrowser<WakeDriver<SftpDriver<ApplicationSftpSource, T>>>) -> Engine,
    ) -> Result<(), BrowserCommandRefusal> {
        let (Some((binding, host, port)), Some(scope)) =
            (sftp_binding(&connection), mount.root.sftp())
        else {
            return Err(unavailable(BrowserErrorCode::UnsupportedPath));
        };
        self.registry_configuration(
            connection.connection_revision.clone(),
            mount.root.clone(),
            binding.trust_epoch,
        );
        if !self.needs_source(&document, &root_id, gesture) {
            return Ok(());
        }
        permit.check()?;
        let version = self.preparation_version();
        let crate::workspace_root::BrowserRootSource::Sftp { recognition } = workbench
            .workspace()
            .browser_source(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
        else {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        };
        let observations = registry
            .sftp_host_keys()
            .await
            .ok_or_else(|| unavailable(BrowserErrorCode::CredentialUnavailable))?;
        permit.check()?;
        let source = ApplicationSftpSource {
            binding: binding.clone(),
            host,
            port,
            acquire: registry_acquire(registry),
            check: Some(self.sftp_mount_check(
                registry.clone(),
                document.clone(),
                root_id.clone(),
                mount.clone(),
                binding.clone(),
                version,
            )),
            observations,
        };
        self.install_sftp(
            &document,
            &root_id,
            scope.absolute_path().as_bytes().to_vec(),
            source,
            transport,
            engine,
            version,
        )?;
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .recognizer = Some(super::recognition::Recognizer::Sftp(recognition));
        workbench
            .workspace()
            .publish_browser_remote_presentation(
                &root_id,
                crate::workspace_root::RemoteRootFacts {
                    mount_id: mount.mount_id.clone(),
                    connection_id: connection.connection_id.clone(),
                    connection_name: connection.display_name.clone(),
                    connection_revision: connection.connection_revision.clone(),
                    transport: crate::workspace_root::RemoteRootTransport::SshPinnedHostKey,
                    file_open: crate::workspace_root::RemoteRootFileOpen::captured_copy(),
                },
                mount.display_name.clone(),
                display_path(&connection, &mount),
            )
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.finish_preparation(&workbench, &root_id)
    }

    /// Memory-only: no acquisition, connection or secret. Each operation
    /// later acquires from the source and debits the Binding's login budget.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn install_sftp<T: SftpTransport>(
        &self,
        document: &BrowserDocument,
        root: &str,
        locator: Vec<u8>,
        source: ApplicationSftpSource,
        transport: T,
        engine: impl FnOnce(StorageBrowser<WakeDriver<SftpDriver<ApplicationSftpSource, T>>>) -> Engine,
        version: u64,
    ) -> Result<(), BrowserCommandRefusal> {
        let policy = self.runtime.scheduler.policy();
        let binding = source.binding.clone();
        let root_id = BrowserRootId(root.to_owned());
        let mount = MountAuthorityEpoch(next_id().map_err(refusal)?);
        let config = SftpDriverConfig::from_policy(binding.clone(), CapabilityEpoch(0), &policy)
            .map_err(refusal)?;
        let driver = SftpDriver::new(config, source, transport, self.runtime.clock.clone())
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
        state.engine = Some(engine(browser));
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

    /// A host-key observation of this Connection was cleared without
    /// trusting it: fence the Root so the next gesture reconnects (D4).
    pub fn connection_trust_cleared(&self, connection_id: &str) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.remote_root.is_some()
            && state
                .binding
                .as_ref()
                .is_some_and(|binding| binding.connection == connection_id)
        {
            Self::configuration_changed_state(&mut state);
        }
        drop(state);
        self.wake.notify_one();
    }
}

fn command_failure(refusal: BrowserCommandRefusal) -> BrowserFailure {
    failure(match refusal {
        BrowserCommandRefusal::Unavailable { issue } => issue.code,
        BrowserCommandRefusal::StaleDirectoryBinding => BrowserErrorCode::ContinuationInvalid,
        _ => BrowserErrorCode::Cancelled,
    })
}

/// The SFTP Mounted Root Check (WP10b): one finite, budgeted Driver
/// operation outside any Window. For a path below `/` it is one LSTAT of
/// the mount path in its parent (PathResolvable: NO_SUCH_FILE never proves
/// absence, B22); for `/` it is one OPENDIR/READDIR batch. It reads no file
/// content and makes one SSH login, debited like any SFTP operation; a
/// host key it observes is reported for explicit confirmation. A normal
/// result is at most server-reported: SFTP v3 has no inode, a same-name
/// replacement is undetectable, and a client-side LSTAT cannot prove that
/// no intermediate directory is replaced later.
pub async fn check_sftp_mounted_root(
    registry: &impl BrowserMountAccess,
    mount_id: &str,
    expected_connection_revision: &str,
) -> Result<SftpRootCheckReport, BrowserCommandRefusal> {
    let (mount, connection) = registry.configuration(mount_id).await?;
    if connection.connection_revision != expected_connection_revision {
        return Err(BrowserCommandRefusal::StaleDirectoryBinding);
    }
    let (Some((binding, host, port)), Some(scope)) = (sftp_binding(&connection), mount.root.sftp())
    else {
        return Err(unavailable(BrowserErrorCode::UnsupportedPath));
    };
    let observations = registry
        .sftp_host_keys()
        .await
        .ok_or_else(|| unavailable(BrowserErrorCode::CredentialUnavailable))?;
    let runtime = Runtime::shared()?;
    let source = ApplicationSftpSource {
        binding: binding.clone(),
        host,
        port,
        acquire: registry_acquire(registry),
        check: None,
        observations,
    };
    let trust_epoch = binding.trust_epoch;
    let absolute_path = scope.absolute_path().to_owned();
    let outcome =
        run_root_check(&runtime, source, RusshTransport, absolute_path.as_bytes()).await?;
    Ok(SftpRootCheckReport {
        trust_epoch,
        absolute_path,
        outcome,
    })
}

/// What one Mounted Root Check examined and found: the Binding's trust epoch
/// and the literal path, so a later edit cannot adopt the result.
pub struct SftpRootCheckReport {
    pub trust_epoch: u64,
    pub absolute_path: String,
    pub outcome: SftpMountedRootCheckOutcome,
}

/// One check operation through the core's own launch, authority, budget
/// and settlement machinery (the same seams a Browser Slice uses).
pub(super) async fn run_root_check<T: SftpTransport>(
    runtime: &Runtime,
    source: ApplicationSftpSource,
    transport: T,
    path: &[u8],
) -> Result<SftpMountedRootCheckOutcome, BrowserCommandRefusal> {
    let policy = runtime.scheduler.policy();
    let clock = runtime.clock.clone();
    let binding = source.binding.clone();
    let config = SftpDriverConfig::from_policy(binding.clone(), CapabilityEpoch(0), &policy)
        .map_err(refusal)?;
    let driver =
        Arc::new(SftpDriver::new(config, source, transport, clock.clone()).map_err(refusal)?);
    let owner = NativeOwner {
        window: OwnerId(next_id().map_err(refusal)?),
        document: OwnerDocumentEpoch(1),
    };
    let root_level = path == b"/";
    let split = path.iter().rposition(|byte| *byte == b'/');
    let (directory_locator, name) = match split {
        _ if root_level => (b"/".to_vec(), None),
        Some(0) => (b"/".to_vec(), Some(path[1..].to_vec())),
        Some(at) => (path[..at].to_vec(), Some(path[at + 1..].to_vec())),
        None => return Err(unavailable(BrowserErrorCode::UnsupportedPath)),
    };
    let directory = DirectoryBinding {
        owner: owner.clone(),
        root: BrowserRootId("sftp-mounted-root-check".into()),
        mount_epoch: MountAuthorityEpoch(next_id().map_err(refusal)?),
        directory_epoch: directory_epoch().map_err(refusal)?,
        locator: directory_locator,
        expected_identity: None,
    };
    let traits = driver.source_traits(&directory).map_err(refusal)?;
    let (work, scope, purpose) = match name {
        None => (
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            NativeScope::Directory,
            OperationPurpose::InitialEnumeration,
        ),
        Some(name) => {
            let batch = NameBindingProbeBatch::new(
                vec![NameBindingProbe {
                    directory: directory.clone(),
                    key: RawKey {
                        name: RawName::new(name, policy.locators.raw_name_bytes)
                            .map_err(unavailable)?,
                        comparator: BrowserComparator::NoGlobalOrder,
                        facet: BrowserFacet::Name,
                    },
                    kind: ProbeKind::PathResolvable,
                    expected_observation: ObservationGeneration(1),
                }],
                policy.probes,
            )
            .map_err(refusal)?;
            let scope = batch.scope();
            (NamespaceWork::Probes(batch), scope, OperationPurpose::Probe)
        }
    };
    let (limits, cleanup) = policy.sftp_root_check_limits();
    let pass = PassId(next_id().map_err(refusal)?);
    let request = PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(next_id().map_err(refusal)?),
        owner,
        pass,
        binding: Some(binding.clone()),
        directory: directory.clone(),
        scope,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        purpose,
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
    // A refused admission (the Binding's login budget, capacity) is an
    // ordinary outcome the panel shows; nothing was sent.
    if let Err(error) = runtime.scheduler.admit_sftp_operation(
        &account,
        BrowserInterest::ForegroundDirect,
        clock.now(),
    ) {
        return Ok(SftpMountedRootCheckOutcome::Refused {
            issue: issue(error),
        });
    }
    let payment = match runtime.scheduler.reserve(
        account,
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
            return Ok(SftpMountedRootCheckOutcome::Refused {
                issue: issue(error),
            });
        }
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
        work: Arc::new(std::sync::Mutex::new(Some(work))),
        previous_payment: None,
        payment: payment.clone(),
        reaper: reaper.clone(),
        // The check awaits its own channel; there is no pump to wake.
        wake: None,
    }
    .spawn();
    let mut outcome = None;
    while let Some(message) = running.messages.recv().await {
        match message {
            Message::Ready { .. } | Message::Paused { .. } => {}
            Message::Step { step, resume } => {
                let finding = match step {
                    DriverStep::Probe { result, .. } => Some(match result.finding {
                        ProbeFinding::PresentAt { entry, .. }
                            if entry.kind == BrowserEntryKind::Directory =>
                        {
                            SftpMountedRootCheckOutcome::Directory {
                                proof: SftpRootCheckProof::Lstat,
                            }
                        }
                        ProbeFinding::PresentAt { entry, .. } => {
                            SftpMountedRootCheckOutcome::NotDirectory {
                                proof: SftpRootCheckProof::Lstat,
                                entry_kind: entry.kind,
                            }
                        }
                        ProbeFinding::AbsentInAuthorizedViewAt => {
                            SftpMountedRootCheckOutcome::Indeterminate {
                                proof: SftpRootCheckProof::Lstat,
                                issue: issue(failure(BrowserErrorCode::UnknownCause)),
                            }
                        }
                        ProbeFinding::Indeterminate { failure: cause } => {
                            SftpMountedRootCheckOutcome::Indeterminate {
                                proof: SftpRootCheckProof::Lstat,
                                issue: issue(
                                    cause
                                        .unwrap_or_else(|| failure(BrowserErrorCode::UnknownCause)),
                                ),
                            }
                        }
                    }),
                    DriverStep::Batch(_) | DriverStep::End(_) if root_level => {
                        Some(SftpMountedRootCheckOutcome::Directory {
                            proof: SftpRootCheckProof::Opendir,
                        })
                    }
                    // The server answered the LSTAT (OPENDIR for `/`) with a
                    // refusal STATUS: NO_SUCH_FILE/FAILURE or PERMISSION_DENIED
                    // (the connection-phase codes are distinct). The core
                    // authority fails the operation on it; it proves nothing.
                    DriverStep::Failed(error)
                        if matches!(
                            error.code,
                            BrowserErrorCode::UnknownCause | BrowserErrorCode::PermissionDenied
                        ) =>
                    {
                        Some(SftpMountedRootCheckOutcome::Indeterminate {
                            proof: if root_level {
                                SftpRootCheckProof::Opendir
                            } else {
                                SftpRootCheckProof::Lstat
                            },
                            issue: issue(error),
                        })
                    }
                    DriverStep::Failed(error) => Some(SftpMountedRootCheckOutcome::Refused {
                        issue: issue(error),
                    }),
                    _ => None,
                };
                if let Some(finding) = finding {
                    outcome.get_or_insert(finding);
                }
                let _ = resume.send(());
            }
            Message::PreparationFailed(mut error) => {
                outcome.get_or_insert(SftpMountedRootCheckOutcome::Refused {
                    issue: issue(error.failure.clone()),
                });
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
    Ok(outcome.unwrap_or(SftpMountedRootCheckOutcome::Refused {
        issue: issue(failure(BrowserErrorCode::UnknownCause)),
    }))
}

#[cfg(test)]
mod tests;
