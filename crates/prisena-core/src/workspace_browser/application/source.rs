//! Native Root preparation. The registry adapter supplies only its existing
//! configuration/lease operations; the Tauri facade owns no source policy.
use super::*;
use crate::connection_registry::{
    AccessIntent, ConnectionAuthorityError, ConnectionAvailability, ConnectionProjection,
    MountedRootProjection, RegistryDerivedTarget,
};

pub trait BrowserMountAccess: Send + Sync {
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
        ConnectionAuthorityError::UnknownConnection
        | ConnectionAuthorityError::UnknownMountedRoot
        | ConnectionAuthorityError::StaleConnectionRevision { .. } => BrowserErrorCode::Revoked,
        _ => BrowserErrorCode::CredentialUnavailable,
    })
}

impl ApplicationBrowser {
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
            if connection.access.s3().is_none() {
                return Err(unavailable(BrowserErrorCode::UnsupportedPath));
            }
            self.registry_configuration(connection.connection_revision.clone(), mount.root.clone());
            Some((mount, connection))
        } else {
            None
        };
        if !self.needs_source(&document, &root_id, gesture) {
            return Ok(());
        }
        let version = self.preparation_version();
        if let Some((mount, connection)) = configuration {
            let lease = if let Some(lease) = self.mounted_lease(&document, &root_id) {
                lease
            } else {
                // Until the original mounted lease/configuration can be handed
                // over, rendering cannot authorize a login to a possibly edited
                // Mount. A real native gesture is required for this acquisition.
                if !gesture {
                    return Err(BrowserCommandRefusal::StaleDirectoryBinding);
                }
                permit.check()?;
                self.source_current(&document, &root_id)?;
                self.runtime
                    .scheduler
                    .admit_rate(
                        &Account {
                            owner: document.0.clone(),
                            root: BrowserRootId(root_id.clone()),
                            pass: None,
                            connection: connection.connection_id.clone(),
                            endpoint: mount.mount_id.clone(),
                            binding: connection.credential_binding_id.clone(),
                        },
                        if gesture {
                            BrowserInterest::ForegroundDirect
                        } else {
                            BrowserInterest::VisibleDirectory
                        },
                        true,
                        self.runtime.clock.now(),
                    )
                    .map_err(refusal)?;
                Arc::new(
                    registry
                        .acquire(AccessIntent {
                            connection_id: connection.connection_id,
                            connection_revision: connection.connection_revision.clone(),
                            target: RegistryDerivedTarget::MountedRoot {
                                mount_id: mount.mount_id.clone(),
                            },
                        })
                        .await
                        .map_err(access_failure)?,
                )
            };
            let (current_mount, current_connection) =
                registry.configuration(&mount.mount_id).await?;
            permit.check()?;
            self.source_current(&document, &root_id)?;
            if current_connection.connection_revision != lease_revision(&lease)
                || current_mount.root != mount.root
            {
                self.configuration_changed();
                return Err(BrowserCommandRefusal::StaleDirectoryBinding);
            }
            let display_path = self.install_s3(&document, &root_id, lease, version)?;
            let transport = current_connection
                .access
                .s3()
                .ok_or_else(|| unavailable(BrowserErrorCode::UnsupportedPath))?
                .transport;
            workbench
                .workspace()
                .publish_browser_remote_presentation(
                    &root_id,
                    crate::workspace_root::RemoteRootFacts {
                        mount_id: current_mount.mount_id,
                        connection_id: current_connection.connection_id,
                        connection_name: current_connection.display_name,
                        connection_revision: current_connection.connection_revision,
                        transport,
                    },
                    current_mount.display_name,
                    display_path,
                )
                .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
        } else {
            let path_root = root_id.clone();
            let owner = workbench.clone();
            let path = tokio::task::spawn_blocking(move || owner.browser_local_path(&path_root))
                .await
                .map_err(|_| unavailable(BrowserErrorCode::UnknownCause))?
                .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)?;
            permit.check()?;
            self.source_current(&document, &root_id)?;
            self.install_local(&document, &root_id, path, version)
                .await?;
        }
        if workbench
            .workspace()
            .current()
            .ok()
            .flatten()
            .is_none_or(|root| root.root_id != root_id)
        {
            self.remove_root(&root_id);
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        Ok(())
    }
}
