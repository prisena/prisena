use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsAuthenticationV2, HdfsConnectionConfigV2};
use prisena_storage_access::{
    EntryKind, LIST_DIRECTORY_ENVELOPE, ListRequest, RemoteLocator, RequestScope, SessionCheck,
    SessionCheckFailure, StatKind, StatRequest, StorageAccess, StorageFailure, StorageSessionKey,
};

use crate::application_settings::{MountedRootScopeV1, SettingsSnapshot};
use crate::connection_registry::supports_hdfs_metadata;
use crate::{
    ProcessWorkbenchRuntime,
    hdfs_checks::{HdfsCheckFailure, HdfsCheckOutcome},
};

use super::*;

#[derive(Clone)]
pub struct HdfsConnectionBinding {
    pub key: StorageSessionKey,
    pub display_name: String,
    pub configuration: Arc<HdfsConnectionConfigV2>,
}

impl HdfsConnectionBinding {
    /// Prepare the exact saved Connection Revision for HDFS metadata access.
    pub fn select(
        snapshot: &SettingsSnapshot,
        connection_id: &str,
    ) -> Result<Self, SelectedHostError> {
        let connection = snapshot
            .connections()
            .iter()
            .find(|entry| entry.connection_id == connection_id)
            .ok_or_else(|| selected_hdfs_error("hdfs-connection"))?;
        let config = connection
            .access
            .hdfs_v2()
            .map(|settings| settings.config())
            .ok_or_else(|| selected_hdfs_error("hdfs-config"))?;
        if !supports_hdfs_metadata(config, &connection.credential_binding.source) {
            return Err(selected_hdfs_error("hdfs-config"));
        }
        Ok(Self {
            key: StorageSessionKey {
                connection_id: connection.connection_id.clone(),
                connection_revision: connection.connection_revision.clone(),
                credential_binding: connection.credential_binding.binding_id.clone(),
                trust_epoch: 0,
            },
            display_name: connection.display_name.clone(),
            configuration: Arc::new(config.clone()),
        })
    }

    pub(crate) fn endpoint(&self) -> String {
        let named = self.configuration.name_nodes()[0].endpoint();
        if named.host().contains(':') {
            format!("[{}]:{}", named.host(), named.port())
        } else {
            format!("{}:{}", named.host(), named.port())
        }
    }

    pub fn uses_kerberos(&self) -> bool {
        matches!(
            self.configuration.authentication(),
            HdfsAuthenticationV2::Kerberos { .. }
        )
    }

    pub async fn check_candidate(
        &self,
        process: &ProcessWorkbenchRuntime,
    ) -> Result<SessionCheck, SessionCheckFailure> {
        let storage = process
            .storage_access()
            .map_err(|_| StorageFailure::Internal)?;
        storage
            .check_hdfs_connection(self.key.clone(), &self.configuration)
            .await
    }
}

#[derive(Clone)]
pub struct HdfsWorkspaceMount {
    pub mount_id: String,
    pub display_name: String,
    pub path: HdfsAbsolutePath,
    pub connection: HdfsConnectionBinding,
}

impl HdfsWorkspaceMount {
    pub fn select(snapshot: &SettingsSnapshot, mount_id: &str) -> Result<Self, SelectedHostError> {
        let mount = snapshot
            .mounted_roots()
            .iter()
            .find(|entry| entry.mount_id == mount_id)
            .ok_or_else(|| selected_hdfs_error("hdfs-mount"))?;
        let MountedRootScopeV1::Hdfs(root) = &mount.root else {
            return Err(selected_hdfs_error("hdfs-mount"));
        };
        Ok(Self {
            mount_id: mount.mount_id.clone(),
            display_name: mount.display_name.clone(),
            path: root.root().absolute_path().clone(),
            connection: HdfsConnectionBinding::select(snapshot, &mount.connection_id)?,
        })
    }

    pub(crate) fn same_source(&self, other: &Self) -> bool {
        self.mount_id == other.mount_id
            && self.path == other.path
            && self.connection.key == other.connection.key
    }

    pub async fn check_root(&self, process: &ProcessWorkbenchRuntime) -> HdfsCheckOutcome {
        let checked = async {
            let storage = process
                .storage_access()
                .map_err(|_| StorageFailure::Internal)?;
            let session = storage
                .hdfs_metadata_session(self.connection.key.clone(), &self.connection.configuration)
                .map_err(|error| error.reason)?;
            let id = storage
                .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
                .map_err(|error| error.reason)?;
            let operation = RootCheckOperation {
                storage,
                scope: RequestScope {
                    session,
                    operation: id,
                },
            };
            let relative = self
                .path
                .as_str()
                .strip_prefix('/')
                .ok_or(StorageFailure::Protocol)?;
            let locator = RemoteLocator::relative(PathBuf::from(relative))?;
            let stat = operation
                .storage
                .stat(StatRequest {
                    scope: operation.scope,
                    locator: locator.clone(),
                    kind: StatKind::Entry,
                })
                .await
                .map_err(|error| error.reason)?;
            if stat.value.kind != EntryKind::Directory {
                operation.storage.finish_operation(id);
                return Ok(HdfsCheckOutcome::refused(HdfsCheckFailure::NotDirectory));
            }
            let first = operation
                .storage
                .list(ListRequest {
                    scope: operation.scope,
                    directory: locator,
                    max_entries: 1,
                    continuation: None,
                })
                .await
                .map_err(|error| error.reason)?;
            operation.storage.finish_operation(id);
            first
                .negotiated_protection
                .map(HdfsCheckOutcome::verified)
                .ok_or(StorageFailure::Protocol)
        }
        .await;
        checked.unwrap_or_else(HdfsCheckOutcome::from_storage)
    }

    fn summary(&self, root_id: String) -> WorkspaceRootSummary {
        let kerberos = self.connection.uses_kerberos();
        let transport = if kerberos {
            RemoteRootTransport::HdfsKerberos
        } else {
            RemoteRootTransport::HdfsSimple
        };
        let file_open = if kerberos && !cfg!(feature = "hdfs-kerberos") {
            RemoteRootFileOpen::None
        } else {
            RemoteRootFileOpen::Direct
        };
        WorkspaceRootSummary {
            kind: WorkspaceRootKind::RemoteDirectory,
            root_id,
            display_name: self.display_name.clone(),
            display_path: format!(
                "hdfs://{}{}",
                self.connection.endpoint(),
                self.path.as_str()
            ),
            remote: Some(RemoteRootFacts {
                mount_id: self.mount_id.clone(),
                connection_id: self.connection.key.connection_id.clone(),
                connection_name: self.connection.display_name.clone(),
                connection_revision: self.connection.key.connection_revision.clone(),
                transport,
                file_open,
            }),
        }
    }
}

struct RootCheckOperation {
    storage: Arc<StorageAccess>,
    scope: RequestScope,
}

impl Drop for RootCheckOperation {
    fn drop(&mut self) {
        self.storage.cancel_operation(self.scope.operation);
    }
}

impl SelectedWorkspaceRegistry {
    pub fn bind_hdfs(
        &self,
        mount: HdfsWorkspaceMount,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let summary = mount.summary(next_root_id()?);
        let previous = lock(&self.root)?.replace(RootRecord {
            source: SelectedRootSource::Hdfs(Arc::new(mount)),
            summary: summary.clone(),
        });
        drop(previous);
        Ok(summary)
    }

    pub fn hdfs_source(
        &self,
        root_id: &str,
    ) -> Result<Option<Arc<HdfsWorkspaceMount>>, SelectedHostError> {
        let state = lock(&self.root)?;
        let root = state
            .as_ref()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| selected_hdfs_error("workspace-root"))?;
        match &root.source {
            SelectedRootSource::Local(_) => Ok(None),
            SelectedRootSource::Hdfs(mount) => Ok(Some(Arc::clone(mount))),
        }
    }

    /// Update a still-current Mount in place after the registry's durable edit.
    /// Existing browser work keeps its original owner until it is retired.
    pub fn rebind_hdfs(
        &self,
        root_id: &str,
        previous: &HdfsWorkspaceMount,
        next: HdfsWorkspaceMount,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let mut state = lock(&self.root)?;
        let root = state
            .as_mut()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| selected_hdfs_error("workspace-root"))?;
        let SelectedRootSource::Hdfs(current) = &root.source else {
            return Err(selected_hdfs_error("workspace-root"));
        };
        if !current.same_source(previous) || current.mount_id != next.mount_id {
            return Err(selected_hdfs_error("workspace-root"));
        }
        let replacement_id = if current.path == next.path {
            root_id.to_owned()
        } else {
            next_root_id()?
        };
        let summary = next.summary(replacement_id);
        root.summary = summary.clone();
        root.source = SelectedRootSource::Hdfs(Arc::new(next));
        Ok(summary)
    }
}

fn selected_hdfs_error(subject: &str) -> SelectedHostError {
    SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, subject)
}
