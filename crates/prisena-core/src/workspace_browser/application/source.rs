//! Native Root preparation. The registry adapter supplies only its existing
//! configuration/lease operations; the Tauri facade owns no source policy.
use super::*;
use crate::connection_registry::{
    AccessIntent, ConnectionAuthorityError, ConnectionAvailability, ConnectionProjection,
    MountedRootProjection, RegistryDerivedTarget,
};

pub trait BrowserMountAccess: Clone + Send + Sync + 'static {
    fn activate_hdfs_file(
        &self,
        request: crate::connection_registry::hdfs_access::file_activation::HdfsFileActivationRequest,
    ) -> Result<
        crate::connection_registry::hdfs_access::file_activation::HdfsFileActivationWait,
        crate::connection_registry::hdfs_access::HdfsAccessFailure,
    > {
        request.prepare(|_| async {
            Err(crate::connection_registry::hdfs_access::HdfsAccessFailure::Authority)
        })
    }
    fn hdfs_mount_scope(
        &self,
        _mount: &str,
        _revision: &str,
        _account: &crate::hdfs_account::RootAccount,
    ) -> impl std::future::Future<
        Output = Result<
            crate::connection_registry::hdfs_access::HdfsMountScope,
            crate::connection_registry::hdfs_access::HdfsAccessFailure,
        >,
    > + Send {
        async { Err(crate::connection_registry::hdfs_access::HdfsAccessFailure::Authority) }
    }
    fn hdfs_discovery_runtime(
        &self,
    ) -> impl std::future::Future<
        Output = Result<
            crate::connection_registry::HdfsDiscoveryRuntime,
            crate::connection_registry::hdfs_access::HdfsAccessFailure,
        >,
    > + Send {
        async { Err(crate::connection_registry::hdfs_access::HdfsAccessFailure::Authority) }
    }
    /// HD-6: only the original Binding's shared scheduling state. This performs
    /// no credential acquisition and does not authorize a later operation.
    fn hdfs_discovery_budget(
        &self,
        _connection: &str,
        _revision: &str,
        _binding: &str,
        _account: &crate::hdfs_account::RootAccount,
    ) -> impl std::future::Future<
        Output = Result<
            crate::connection_registry::hdfs_access::HdfsDiscoveryBudget,
            crate::connection_registry::hdfs_access::HdfsAccessFailure,
        >,
    > + Send {
        async { Err(crate::connection_registry::hdfs_access::HdfsAccessFailure::Authority) }
    }
    /// Await the native registry mutex and revalidate the exact original
    /// request there. The paid future must do no IO before begin_native.
    fn begin_hdfs_discovery(
        &self,
        request: crate::connection_registry::hdfs_access::HdfsDiscoveryRequest,
    ) -> Result<
        crate::connection_registry::hdfs_access::HdfsDiscoveryBegin,
        crate::connection_registry::hdfs_access::HdfsAccessFailure,
    > {
        request.prepare(|_| async {
            Err(crate::connection_registry::hdfs_access::HdfsAccessFailure::Authority)
        })
    }
    fn reacquire(
        &self,
        intent: crate::connection_registry::SessionAccessIntent,
    ) -> impl std::future::Future<Output = Result<AccessLease, ConnectionAuthorityError>> + Send;
    fn configuration(
        &self,
        mount: &str,
    ) -> impl std::future::Future<
        Output = Result<(MountedRootProjection, ConnectionProjection), BrowserCommandRefusal>,
    > + Send;
    fn acquire(
        &self,
        intent: AccessIntent,
    ) -> impl std::future::Future<Output = Result<AccessLease, ConnectionAuthorityError>> + Send;
    /// SFTP (WP10b): one finite operation's vault material for the exact
    /// Binding, reserved under and resolved outside the registry lock. It
    /// never opens an unlock sheet.
    fn acquire_sftp(
        &self,
        _request: crate::connection_registry::sftp_access::SftpBindingRequest,
    ) -> impl std::future::Future<
        Output = Result<
            crate::connection_registry::sftp_access::SftpAcquiredMaterial,
            crate::connection_registry::sftp_access::SftpAcquisitionError,
        >,
    > + Send {
        async {
            Err(
                crate::connection_registry::sftp_access::SftpAcquisitionError::CredentialUnavailable(
                    ConnectionAvailability::Unavailable,
                ),
            )
        }
    }
    /// SFTP: the process-wide native host-key observation store.
    fn sftp_host_keys(
        &self,
    ) -> impl std::future::Future<
        Output = Option<std::sync::Arc<crate::sftp_host_key::SftpHostKeyObservations>>,
    > + Send {
        async { None }
    }
    /// FTPS (WP11b): one finite operation's vault password and the pin of
    /// the exact Binding's trust epoch, reserved under and resolved outside
    /// the registry lock. It never opens an unlock sheet.
    fn acquire_ftps(
        &self,
        _request: crate::connection_registry::ftps_access::FtpsBindingRequest,
    ) -> impl std::future::Future<
        Output = Result<
            crate::connection_registry::ftps_access::FtpsAcquiredMaterial,
            crate::connection_registry::ftps_access::FtpsAcquisitionError,
        >,
    > + Send {
        async {
            Err(
                crate::connection_registry::ftps_access::FtpsAcquisitionError::CredentialUnavailable(
                    ConnectionAvailability::Unavailable,
                ),
            )
        }
    }
    /// FTPS: the process-wide native certificate observation store.
    /// First contact (no trusted certificate): admission without any vault
    /// read (WP11b review P2-6).
    fn admit_ftps_first_contact(
        &self,
        _request: crate::connection_registry::ftps_access::FtpsBindingRequest,
    ) -> impl std::future::Future<
        Output = Result<(), crate::connection_registry::ftps_access::FtpsAcquisitionError>,
    > + Send {
        async {
            Err(
                crate::connection_registry::ftps_access::FtpsAcquisitionError::CredentialUnavailable(
                    ConnectionAvailability::Unavailable,
                ),
            )
        }
    }
    fn ftps_certificates(
        &self,
    ) -> impl std::future::Future<
        Output = Option<std::sync::Arc<crate::ftps_certificate::FtpsCertificateObservations>>,
    > + Send {
        async { None }
    }
}

fn access_failure(error: ConnectionAuthorityError) -> BrowserCommandRefusal {
    unavailable(match error {
        ConnectionAuthorityError::CredentialResolutionUnavailable {
            availability: ConnectionAvailability::Revoked,
        } => BrowserErrorCode::Revoked,
        ConnectionAuthorityError::CredentialResolutionUnavailable {
            availability: ConnectionAvailability::Expired,
        } => BrowserErrorCode::Expired,
        ConnectionAuthorityError::UnsupportedProtocol => BrowserErrorCode::UnsupportedPath,
        ConnectionAuthorityError::StaleConnectionRevision { .. }
        | ConnectionAuthorityError::StaleDocumentRevision { .. } => {
            BrowserErrorCode::ContinuationInvalid
        }
        ConnectionAuthorityError::UnknownConnection
        | ConnectionAuthorityError::UnknownMountedRoot => BrowserErrorCode::NotFound,
        ConnectionAuthorityError::InvalidSessionAccessIntent => BrowserErrorCode::Unauthorized,
        ConnectionAuthorityError::CredentialResolutionUnavailable { .. }
        | ConnectionAuthorityError::NativeCredentialPresentation { .. }
        | ConnectionAuthorityError::NativeCredentialStore { .. }
        | ConnectionAuthorityError::NativeCredentialCompensationFailed { .. } => {
            BrowserErrorCode::CredentialUnavailable
        }
        _ => BrowserErrorCode::UnknownCause,
    })
}

impl ApplicationBrowser {
    fn mount_check(
        self: &Arc<Self>,
        registry: impl BrowserMountAccess,
        document: BrowserDocument,
        root: String,
        mount: MountedRootProjection,
        revision: String,
        version: u64,
    ) -> MountCheck {
        let weak = Arc::downgrade(self);
        Arc::new(move || {
            let weak = weak.clone();
            let registry = registry.clone();
            let document = document.clone();
            let root = root.clone();
            let mount = mount.clone();
            let revision = revision.clone();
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
                if !current_configuration.is_ok_and(|(now_mount, now_connection)| {
                    now_mount.root == mount.root && now_connection.connection_revision == revision
                }) {
                    Self::configuration_changed_state(&mut state);
                    return Err(failure(BrowserErrorCode::ContinuationInvalid));
                }
                Ok(())
            })
        })
    }

    pub async fn prepare_source(
        self: &Arc<Self>,
        workbench: Arc<crate::Workbench>,
        document: BrowserDocument,
        root_id: String,
        gesture: bool,
        registry: &impl BrowserMountAccess,
        permit: &BrowserPreparationPermit,
    ) -> Result<(), BrowserCommandRefusal> {
        let _initializing = self.initializing.lock().await;
        permit.check()?;
        let root = workbench
            .workspace()
            .current()
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?
            .filter(|root| root.root_id == root_id)
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        self.select_root(&document, &root_id)?;
        let configuration = if let Some(facts) = &root.remote {
            let (mount, connection) = registry.configuration(&facts.mount_id).await?;
            permit.check()?;
            self.source_current(&document, &root_id)?;
            if matches!(
                &connection.access,
                crate::application_settings::ConnectionAccessV1::Hdfs(_)
            ) {
                return self
                    .prepare_hdfs_source(
                        workbench, document, root_id, gesture, registry, permit, mount, connection,
                    )
                    .await;
            }
            if connection.access.sftp().is_some() {
                return self
                    .prepare_sftp_source(
                        workbench, document, root_id, gesture, registry, permit, mount, connection,
                    )
                    .await;
            }
            if connection.access.ftps().is_some() {
                return self
                    .prepare_ftps_source(
                        workbench, document, root_id, gesture, registry, permit, mount, connection,
                    )
                    .await;
            }
            if connection.access.s3().is_none() {
                return Err(unavailable(BrowserErrorCode::UnsupportedPath));
            }
            self.registry_configuration(
                connection.connection_revision.clone(),
                mount.root.clone(),
                0,
            );
            Some((mount, connection))
        } else {
            None
        };
        if gesture
            && self
                .mounted_lease(&document, &root_id)
                .is_some_and(|lease| lease.authorize_request().is_err())
        {
            // Only a new native gesture can request another mounted generation.
            // Vault locking alone never makes an issued lease fail this gate.
            self.configuration_changed();
        }
        if !self.needs_source(&document, &root_id, gesture) {
            return Ok(());
        }
        permit.check()?;
        let version = self.preparation_version();
        let selected_source = workbench
            .workspace()
            .browser_source(&root_id)
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        if let Some((mount, connection)) = configuration {
            let crate::workspace_root::BrowserRootSource::S3 {
                lease: original,
                recognition,
            } = selected_source
            else {
                return Err(BrowserCommandRefusal::StaleDirectoryBinding);
            };
            let check = self.mount_check(
                registry.clone(),
                document.clone(),
                root_id.clone(),
                mount.clone(),
                connection.connection_revision.clone(),
                version,
            );
            let original = self.mounted_lease(&document, &root_id).unwrap_or(original);
            let reacquire: super::super::driver::s3::access::ReacquireLease = Arc::new({
                let registry = registry.clone();
                move |intent| {
                    let registry = registry.clone();
                    Box::pin(async move {
                        registry
                            .reacquire(intent)
                            .await
                            .map_err(|error| command_failure(access_failure(error)))
                    })
                }
            });
            let original_scope = original.remote_material();
            let scope = mount
                .root
                .s3()
                .ok_or_else(|| unavailable(BrowserErrorCode::UnsupportedPath))?;
            let unchanged = original.authorize_request().is_ok()
                && original_scope.connection_revision == connection.connection_revision
                && scope.bucket == original_scope.bucket
                && scope.prefix == original_scope.prefix
                && scope.region_binding == original_scope.region_binding;
            if unchanged {
                self.install_s3_checked(
                    &document,
                    &root_id,
                    original,
                    version,
                    Some(check),
                    Some(reacquire),
                )?;
            } else {
                if !gesture {
                    return Err(BrowserCommandRefusal::StaleDirectoryBinding);
                }
                let access = connection
                    .access
                    .s3()
                    .ok_or_else(|| unavailable(BrowserErrorCode::UnsupportedPath))?;
                let binding = BindingRevision {
                    connection: connection.connection_id.clone(),
                    revision: connection.connection_revision.clone(),
                    binding: connection.credential_binding_id.clone(),
                    endpoint: mount.mount_id.clone(),
                    trust_epoch: 1,
                };
                let endpoint = if scope.bucket.ends_with("--x-s3") {
                    EndpointKind::S3DirectoryBucket
                } else if matches!(
                    access.endpoint,
                    crate::application_settings::ConnectionEndpoint::AwsRegional { .. }
                ) {
                    EndpointKind::S3GeneralBucket
                } else {
                    EndpointKind::S3Compatible
                };
                let prefix = if scope.prefix.is_empty() || scope.prefix.ends_with('/') {
                    scope.prefix.clone()
                } else {
                    format!("{}/", scope.prefix)
                };
                let directory = DirectoryBinding {
                    owner: document.0.clone(),
                    root: BrowserRootId(root_id.clone()),
                    mount_epoch: MountAuthorityEpoch(next_id().map_err(refusal)?),
                    directory_epoch: directory_epoch().map_err(refusal)?,
                    locator: Vec::new(),
                    expected_identity: None,
                };
                let weak = Arc::downgrade(self);
                let registry = registry.clone();
                let factory_document = document.clone();
                let factory_root = root_id.clone();
                let factory_mount = mount.clone();
                let factory_connection = connection.clone();
                let factory: MountFactory = Arc::new(move || {
                    let registry = registry.clone();
                    let weak = weak.clone();
                    let document = factory_document.clone();
                    let root = factory_root.clone();
                    let mount = factory_mount.clone();
                    let connection = factory_connection.clone();
                    Box::pin(async move {
                        let browser = weak
                            .upgrade()
                            .ok_or_else(|| failure(BrowserErrorCode::Cancelled))?;
                        browser
                            .source_current(&document, &root)
                            .map_err(command_failure)?;
                        let account = Account {
                            owner: document.0.clone(),
                            root: BrowserRootId(root.clone()),
                            pass: None,
                            connection: connection.connection_id.clone(),
                            endpoint: mount.mount_id.clone(),
                            binding: connection.credential_binding_id.clone(),
                            local: false,
                        };
                        let admitted_at = browser.runtime.clock.now();
                        browser.runtime.scheduler.admit_s3_acquisition(
                            &account,
                            BrowserInterest::ForegroundDirect,
                            admitted_at,
                        )?;
                        let acquired = registry
                            .acquire(AccessIntent {
                                connection_id: connection.connection_id.clone(),
                                connection_revision: connection.connection_revision.clone(),
                                target: RegistryDerivedTarget::MountedRoot {
                                    mount_id: mount.mount_id.clone(),
                                },
                            })
                            .await;
                        let lease = match acquired {
                            Ok(lease) => Arc::new(lease),
                            Err(error) => {
                                browser.runtime.scheduler.refund_s3_acquisition(
                                    &account,
                                    BrowserInterest::ForegroundDirect,
                                    admitted_at,
                                );
                                return Err(command_failure(access_failure(error)).into());
                            }
                        };
                        let (latest_mount, latest_connection) = registry
                            .configuration(&mount.mount_id)
                            .await
                            .map_err(|error| MountFailure::acquired(command_failure(error)))?;
                        if latest_mount.root != mount.root
                            || latest_connection.connection_revision
                                != connection.connection_revision
                        {
                            return Err(MountFailure::acquired(failure(
                                BrowserErrorCode::ContinuationInvalid,
                            )));
                        }
                        let mut state = browser.state.lock().unwrap_or_else(|p| p.into_inner());
                        current(&state, &document)
                            .map_err(|error| MountFailure::acquired(command_failure(error)))?;
                        if state.preparation_version != version
                            || state.root.as_ref().is_none_or(|r| r.0 != root)
                        {
                            return Err(MountFailure::acquired(failure(
                                BrowserErrorCode::Cancelled,
                            )));
                        }
                        state.mounted_lease = Some(lease.clone());
                        Ok(lease)
                    })
                });
                self.install_s3_factory(
                    &document,
                    directory,
                    binding,
                    endpoint,
                    prefix.into_bytes(),
                    factory,
                    None,
                    version,
                    Some(check),
                    Some(reacquire),
                    true,
                )?;
            }
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .recognizer = Some(super::recognition::Recognizer::S3(recognition));
            let transport = connection
                .access
                .s3()
                .ok_or_else(|| unavailable(BrowserErrorCode::UnsupportedPath))?
                .transport;
            workbench
                .workspace()
                .publish_browser_remote_presentation(
                    &root_id,
                    crate::workspace_root::RemoteRootFacts {
                        mount_id: mount.mount_id,
                        connection_id: connection.connection_id,
                        connection_name: connection.display_name,
                        connection_revision: connection.connection_revision,
                        transport: transport.into(),
                        file_open: crate::workspace_root::RemoteRootFileOpen::Direct,
                    },
                    mount.display_name,
                    format!("s3://{}/{}", scope.bucket, scope.prefix),
                )
                .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        } else {
            let crate::workspace_root::BrowserRootSource::Local {
                handle,
                volume,
                recognizer,
            } = selected_source
            else {
                return Err(BrowserCommandRefusal::StaleDirectoryBinding);
            };
            self.install_local_handle(&document, &root_id, handle, volume, version)?;
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .recognizer = Some(super::recognition::Recognizer::Local(recognizer));
        }
        self.finish_preparation(&workbench, &root_id)
    }

    /// The Root is still the Window's current one; a native mount gesture
    /// contributes its one foreground activation.
    pub(super) fn finish_preparation(
        &self,
        workbench: &crate::Workbench,
        root_id: &str,
    ) -> Result<(), BrowserCommandRefusal> {
        if workbench
            .workspace()
            .current()
            .ok()
            .flatten()
            .is_none_or(|root| root.root_id != root_id)
        {
            self.remove_root(root_id);
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        if workbench.workspace().take_browser_mount_activation(root_id) {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .mount_activation = true;
        }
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

#[cfg(test)]
mod review_tests {
    use super::*;
    use crate::application_settings::{PortableSettingsError, SettingsApplyError};
    use crate::connection_registry::{
        NativeCredentialPresentationError, NativeCredentialStoreError,
        NativeCredentialStoreOperation,
    };
    #[test]
    fn review_access_failures_keep_configuration_credentials_and_internal_errors_distinct() {
        let mut cases = vec![
            (
                ConnectionAuthorityError::StaleConnectionRevision {
                    expected: "a".into(),
                    actual: "b".into(),
                },
                "continuationInvalid",
            ),
            (
                ConnectionAuthorityError::StaleDocumentRevision {
                    expected: 1,
                    actual: 2,
                },
                "continuationInvalid",
            ),
            (ConnectionAuthorityError::UnknownConnection, "notFound"),
            (ConnectionAuthorityError::UnknownMountedRoot, "notFound"),
            (
                ConnectionAuthorityError::UnsupportedProtocol,
                "unsupportedPath",
            ),
            (
                ConnectionAuthorityError::InvalidSessionAccessIntent,
                "unauthorized",
            ),
            (
                ConnectionAuthorityError::NativeCredentialPresentation {
                    status: NativeCredentialPresentationError::OwnerWindowUnavailable,
                },
                "credentialUnavailable",
            ),
            (
                ConnectionAuthorityError::NativeCredentialStore {
                    operation: NativeCredentialStoreOperation::Read,
                    status: NativeCredentialStoreError::Locked,
                },
                "credentialUnavailable",
            ),
            (
                ConnectionAuthorityError::NativeCredentialCompensationFailed {
                    status: NativeCredentialStoreError::Unavailable,
                },
                "credentialUnavailable",
            ),
            (
                ConnectionAuthorityError::IdentityGeneration(std::io::Error::other("fixture")),
                "unknownCause",
            ),
            (
                ConnectionAuthorityError::PortableSettings(PortableSettingsError::Invalid),
                "unknownCause",
            ),
            (
                ConnectionAuthorityError::Settings(SettingsApplyError::InvalidMutation),
                "unknownCause",
            ),
        ];
        for (availability, expected) in [
            (ConnectionAvailability::Unchecked, "credentialUnavailable"),
            (ConnectionAvailability::Ready, "credentialUnavailable"),
            (ConnectionAvailability::Missing, "credentialUnavailable"),
            (ConnectionAvailability::Locked, "credentialUnavailable"),
            (ConnectionAvailability::Expired, "expired"),
            (ConnectionAvailability::Revoked, "revoked"),
            (
                ConnectionAvailability::Misconfigured,
                "credentialUnavailable",
            ),
            (ConnectionAvailability::Unavailable, "credentialUnavailable"),
        ] {
            cases.push((
                ConnectionAuthorityError::CredentialResolutionUnavailable { availability },
                expected,
            ));
        }
        for (error, expected) in cases {
            let refusal = serde_json::to_value(access_failure(error)).unwrap();
            assert_eq!(refusal["issue"]["code"], expected);
        }
    }
}
