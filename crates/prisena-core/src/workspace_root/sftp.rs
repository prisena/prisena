use prisena_storage_access::sftp::SftpEndpoint;
use prisena_storage_access::{
    EntryKind, LIST_DIRECTORY_ENVELOPE, LimitAxis, OperationId, RemoteLocator, RequestScope,
    StatKind, StatRequest, StorageAccess, StorageError, StorageSessionHandle,
};

use crate::application_settings::{CredentialSource, SettingsSnapshot};
use crate::sftp_settings::{SftpConnectionSettingsV1, SftpMountedRootSettingsV1};

use super::*;

#[derive(Clone)]
pub struct SftpConnectionBinding {
    pub key: StorageSessionKey,
    pub display_name: String,
    pub configuration: SftpConnectionSettingsV1,
    pub pin: Option<HostKeyPin>,
}

impl SftpConnectionBinding {
    pub fn select(snapshot: &SettingsSnapshot, id: &str) -> Result<Self, SelectedHostError> {
        let saved = snapshot
            .connections()
            .iter()
            .find(|row| row.connection_id == id)
            .ok_or_else(|| invalid("sftp-connection"))?;
        let configuration = saved
            .access
            .sftp()
            .ok_or_else(|| invalid("sftp-connection"))?;
        if !matches!(
            saved.credential_binding.source,
            CredentialSource::VaultStatic {}
        ) {
            return Err(invalid("sftp-binding"));
        }
        let pin = saved
            .host_key_trust
            .as_ref()
            .map(|trust| {
                let hash = trust.sha256().ok_or_else(|| invalid("sftp-host-key"))?;
                HostKeyPin::new(trust.algorithm(), hash).ok_or_else(|| invalid("sftp-host-key"))
            })
            .transpose()?;
        Ok(Self {
            key: StorageSessionKey {
                connection_id: saved.connection_id.clone(),
                connection_revision: saved.connection_revision.clone(),
                credential_binding: saved.credential_binding.binding_id.clone(),
                trust_epoch: saved
                    .host_key_trust
                    .as_ref()
                    .map_or(0, |trust| trust.trust_epoch()),
            },
            display_name: saved.display_name.clone(),
            configuration: configuration.clone(),
            pin,
        })
    }

    pub fn endpoint_name(&self) -> String {
        let host = self.configuration.host();
        let port = self.configuration.port();
        if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        }
    }

    fn session(
        &self,
        storage: &StorageAccess,
        source: Arc<dyn SftpBindingSource>,
    ) -> Result<StorageSessionHandle, StorageError> {
        let options = &self.configuration;
        let endpoint = SftpEndpoint::new(
            options.host().into(),
            options.port(),
            options.username().into(),
        )?;
        storage.sftp_session(self.key.clone(), endpoint, self.pin.clone(), source)
    }
}

#[derive(Clone)]
pub struct SftpWorkspaceMount {
    pub mount_id: String,
    pub display_name: String,
    pub root: SftpMountedRootSettingsV1,
    pub connection: SftpConnectionBinding,
    pub binding_source: Arc<dyn SftpBindingSource>,
}

impl SftpWorkspaceMount {
    pub fn select(
        snapshot: &SettingsSnapshot,
        mount_id: &str,
        binding_source: Arc<dyn SftpBindingSource>,
    ) -> Result<Self, SelectedHostError> {
        let mount = snapshot
            .mounted_roots()
            .iter()
            .find(|row| row.mount_id == mount_id)
            .ok_or_else(|| invalid("sftp-mount"))?;
        let root = mount.root.sftp().ok_or_else(|| invalid("sftp-mount"))?;
        Ok(Self {
            mount_id: mount.mount_id.clone(),
            display_name: mount.display_name.clone(),
            root: root.clone(),
            connection: SftpConnectionBinding::select(snapshot, &mount.connection_id)?,
            binding_source,
        })
    }

    pub fn same_source(&self, other: &Self) -> bool {
        self.mount_id == other.mount_id
            && self.root == other.root
            && self.connection.key == other.connection.key
            && self.connection.pin == other.connection.pin
    }

    pub(crate) fn session(
        &self,
        storage: &StorageAccess,
    ) -> Result<StorageSessionHandle, StorageError> {
        self.connection
            .session(storage, Arc::clone(&self.binding_source))
    }

    pub(crate) fn directory(&self, relative: &Path) -> Result<RemoteLocator, StorageFailure> {
        let root = Path::new(self.root.absolute_path())
            .strip_prefix("/")
            .map_err(|_| StorageFailure::PermissionDenied)?;
        RemoteLocator::relative(root.join(relative))
    }

    pub async fn check_path(&self, storage: &StorageAccess) -> SftpPathCheck {
        let status = match self.stat_root(storage).await {
            Ok(EntryKind::Directory) => SftpPathCheckStatus::Directory,
            Ok(EntryKind::File | EntryKind::Symlink) => SftpPathCheckStatus::NotDirectory,
            Err(StorageFailure::TrustChanged) => SftpPathCheckStatus::TrustChanged,
            Err(StorageFailure::CredentialUnavailable | StorageFailure::CredentialExpired) => {
                SftpPathCheckStatus::CredentialUnavailable
            }
            Err(StorageFailure::PermissionDenied) => SftpPathCheckStatus::PermissionDenied,
            Err(StorageFailure::Unauthorized { .. }) => SftpPathCheckStatus::Unauthorized,
            Err(StorageFailure::Deadline) => SftpPathCheckStatus::Deadline,
            Err(StorageFailure::EndpointUnavailable) => SftpPathCheckStatus::EndpointUnavailable,
            Err(StorageFailure::Throttled | StorageFailure::Limit(LimitAxis::SignInAttempts)) => {
                SftpPathCheckStatus::Throttled
            }
            _ => SftpPathCheckStatus::Indeterminate,
        };
        SftpPathCheck {
            mount_id: self.mount_id.clone(),
            connection_revision: self.connection.key.connection_revision.clone(),
            trust_epoch: self.connection.key.trust_epoch,
            path: self.root.absolute_path().into(),
            status,
        }
    }

    async fn stat_root(&self, storage: &StorageAccess) -> Result<EntryKind, StorageFailure> {
        let locator = self.directory(Path::new(""))?;
        let session = self.session(storage).map_err(|error| error.reason)?;
        let operation = storage
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
            .map_err(|error| error.reason)?;
        let _stop = PathCheckStop { storage, operation };
        let result = storage
            .stat(StatRequest {
                scope: RequestScope { session, operation },
                locator,
                kind: StatKind::Entry,
            })
            .await;
        storage.finish_operation(operation);
        result
            .map(|reply| reply.value.kind)
            .map_err(|error| error.reason)
    }

    fn summary(&self, root_id: String) -> WorkspaceRootSummary {
        WorkspaceRootSummary {
            kind: WorkspaceRootKind::RemoteDirectory,
            root_id,
            display_name: self.display_name.clone(),
            display_path: format!(
                "sftp://{}{}",
                self.connection.endpoint_name(),
                self.root.absolute_path()
            ),
            remote: Some(RemoteRootFacts {
                mount_id: self.mount_id.clone(),
                connection_id: self.connection.key.connection_id.clone(),
                connection_name: self.connection.display_name.clone(),
                connection_revision: self.connection.key.connection_revision.clone(),
                transport: RemoteRootTransport::SshPinnedHostKey,
                file_open: RemoteRootFileOpen::captured_copy(),
            }),
        }
    }
}

struct PathCheckStop<'a> {
    storage: &'a StorageAccess,
    operation: OperationId,
}

impl Drop for PathCheckStop<'_> {
    fn drop(&mut self) {
        self.storage.cancel_operation(self.operation);
    }
}

impl SelectedWorkspaceRegistry {
    pub(crate) fn hold_sftp_root(
        &self,
        id: &str,
        expected: &SftpWorkspaceMount,
    ) -> Result<SftpRootFence<'_>, SelectedHostError> {
        let selected = lock(&self.root)?;
        if !selected.as_ref().is_some_and(|record| {
            record.summary.root_id == id
                && matches!(&record.source, SelectedRootSource::Sftp(mount) if mount.same_source(expected))
        }) {
            return Err(invalid("workspace-root"));
        }
        Ok(SftpRootFence {
            _selected: selected,
        })
    }

    pub fn bind_sftp(
        &self,
        mount: SftpWorkspaceMount,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let summary = mount.summary(next_root_id()?);
        let previous = lock(&self.root)?.replace(RootRecord {
            source: SelectedRootSource::Sftp(Arc::new(mount)),
            summary: summary.clone(),
        });
        drop(previous);
        Ok(summary)
    }

    pub fn sftp_source(
        &self,
        root_id: &str,
    ) -> Result<Option<Arc<SftpWorkspaceMount>>, SelectedHostError> {
        let state = lock(&self.root)?;
        let root = state
            .as_ref()
            .filter(|row| row.summary.root_id == root_id)
            .ok_or_else(|| invalid("workspace-root"))?;
        match &root.source {
            SelectedRootSource::Sftp(mount) => Ok(Some(Arc::clone(mount))),
            _ => Ok(None),
        }
    }

    pub fn rebind_sftp(
        &self,
        root_id: &str,
        previous: &SftpWorkspaceMount,
        next: SftpWorkspaceMount,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let mut state = lock(&self.root)?;
        let root = state
            .as_mut()
            .filter(|row| row.summary.root_id == root_id)
            .ok_or_else(|| invalid("workspace-root"))?;
        let SelectedRootSource::Sftp(current) = &root.source else {
            return Err(invalid("workspace-root"));
        };
        if !current.same_source(previous) || current.mount_id != next.mount_id {
            return Err(invalid("workspace-root"));
        }
        let id = if current.root == next.root {
            root_id.to_owned()
        } else {
            next_root_id()?
        };
        let summary = next.summary(id);
        root.summary = summary.clone();
        root.source = SelectedRootSource::Sftp(Arc::new(next));
        Ok(summary)
    }
}

pub(crate) struct SftpRootFence<'a> {
    _selected: MutexGuard<'a, Option<RootRecord>>,
}

fn invalid(subject: &str) -> SelectedHostError {
    SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, subject)
}
