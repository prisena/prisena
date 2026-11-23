use prisena_storage_access::s3::{S3Addressing, S3Endpoint, S3Location, S3Transport};
use prisena_storage_access::{StorageAccess, StorageError, StorageSessionHandle};

use crate::application_settings::{
    Addressing, ConnectionEndpoint, CredentialSource, RegionBinding, S3ConnectionAccess,
    S3MountedRootV1, SettingsSnapshot,
};

use super::*;

#[derive(Clone)]
pub struct S3ConnectionBinding {
    pub key: StorageSessionKey,
    pub display_name: String,
    pub configuration: Arc<S3ConnectionAccess>,
    pub credential: CredentialSource,
}

impl S3ConnectionBinding {
    pub fn select(snapshot: &SettingsSnapshot, id: &str) -> Result<Self, SelectedHostError> {
        let saved = snapshot
            .connections()
            .iter()
            .find(|record| record.connection_id == id)
            .ok_or_else(|| invalid("s3-connection"))?;
        let configuration = saved.access.s3().ok_or_else(|| invalid("s3-connection"))?;
        Ok(Self {
            key: StorageSessionKey {
                connection_id: saved.connection_id.clone(),
                connection_revision: saved.connection_revision.clone(),
                credential_binding: saved.credential_binding.binding_id.clone(),
                trust_epoch: 0,
            },
            display_name: saved.display_name.clone(),
            configuration: Arc::new(configuration.clone()),
            credential: saved.credential_binding.source.clone(),
        })
    }

    pub fn uses_vault(&self) -> bool {
        matches!(self.credential, CredentialSource::VaultStatic {})
    }

    pub(crate) fn session(
        &self,
        storage: &StorageAccess,
    ) -> Result<StorageSessionHandle, StorageError> {
        let endpoint = match &self.configuration.endpoint {
            ConnectionEndpoint::AwsRegional { .. } => S3Endpoint::AwsRegional,
            ConnectionEndpoint::Custom {
                base_url,
                signing_region,
                ..
            } => S3Endpoint::Custom {
                base_url: base_url.clone(),
                signing_region: signing_region.clone(),
            },
        };
        let transport = match self.configuration.transport {
            TransportSecurity::HttpsSystemTrust => S3Transport::HttpsSystemTrust,
            TransportSecurity::HttpCleartext => S3Transport::HttpCleartext,
        };
        let addressing = match self.configuration.addressing {
            Addressing::PathStyle => S3Addressing::PathStyle,
            Addressing::VirtualHostedStyle => S3Addressing::VirtualHostedStyle,
        };
        storage.s3_session(
            self.key.clone(),
            endpoint,
            transport,
            addressing,
            self.uses_vault(),
        )
    }

    pub(crate) fn endpoint_name(&self) -> String {
        match &self.configuration.endpoint {
            ConnectionEndpoint::AwsRegional { region } => format!("s3.{region}.amazonaws.com"),
            ConnectionEndpoint::Custom { base_url, .. } => base_url.clone(),
        }
    }
}

#[derive(Clone)]
pub struct S3WorkspaceMount {
    pub mount_id: String,
    pub display_name: String,
    pub root: S3MountedRootV1,
    pub connection: S3ConnectionBinding,
    pub(crate) location: S3Location,
}

impl S3WorkspaceMount {
    pub fn select(snapshot: &SettingsSnapshot, mount_id: &str) -> Result<Self, SelectedHostError> {
        let mount = snapshot
            .mounted_roots()
            .iter()
            .find(|record| record.mount_id == mount_id)
            .ok_or_else(|| invalid("s3-mount"))?;
        let root = mount.root.s3().ok_or_else(|| invalid("s3-mount"))?;
        let connection = S3ConnectionBinding::select(snapshot, &mount.connection_id)?;
        let region = match &root.region_binding {
            RegionBinding::Fixed { region } => region,
            RegionBinding::ConnectionDefault => match &connection.configuration.endpoint {
                ConnectionEndpoint::AwsRegional { region } => region,
                ConnectionEndpoint::Custom {
                    default_bucket_region,
                    ..
                } => default_bucket_region,
            },
        };
        let mut prefix = root.prefix.clone();
        if !prefix.is_empty() {
            prefix.push('/');
        }
        let location = S3Location::new_prefix(&root.bucket, region, prefix.as_bytes())
            .map_err(|_| invalid("s3-prefix"))?;
        Ok(Self {
            mount_id: mount.mount_id.clone(),
            display_name: mount.display_name.clone(),
            root: root.clone(),
            connection,
            location,
        })
    }

    pub fn same_source(&self, other: &Self) -> bool {
        self.mount_id == other.mount_id
            && self.root == other.root
            && self.connection.key == other.connection.key
    }

    fn summary(&self, root_id: String) -> WorkspaceRootSummary {
        WorkspaceRootSummary {
            kind: WorkspaceRootKind::ObjectStore,
            root_id,
            display_name: self.display_name.clone(),
            display_path: format!("s3://{}/{}", self.root.bucket, self.root.prefix),
            remote: Some(RemoteRootFacts {
                mount_id: self.mount_id.clone(),
                connection_id: self.connection.key.connection_id.clone(),
                connection_name: self.connection.display_name.clone(),
                connection_revision: self.connection.key.connection_revision.clone(),
                transport: self.connection.configuration.transport.into(),
                file_open: RemoteRootFileOpen::Direct,
            }),
        }
    }
}

impl SelectedWorkspaceRegistry {
    pub fn bind_s3(
        &self,
        mount: S3WorkspaceMount,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let summary = mount.summary(next_root_id()?);
        let previous = lock(&self.root)?.replace(RootRecord {
            source: SelectedRootSource::S3(Arc::new(mount)),
            summary: summary.clone(),
        });
        drop(previous);
        Ok(summary)
    }

    pub fn s3_source(
        &self,
        root_id: &str,
    ) -> Result<Option<Arc<S3WorkspaceMount>>, SelectedHostError> {
        let state = lock(&self.root)?;
        let root = state
            .as_ref()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| invalid("workspace-root"))?;
        match &root.source {
            SelectedRootSource::S3(mount) => Ok(Some(Arc::clone(mount))),
            _ => Ok(None),
        }
    }

    pub fn rebind_s3(
        &self,
        root_id: &str,
        previous: &S3WorkspaceMount,
        next: S3WorkspaceMount,
    ) -> Result<WorkspaceRootSummary, SelectedHostError> {
        let mut state = lock(&self.root)?;
        let root = state
            .as_mut()
            .filter(|root| root.summary.root_id == root_id)
            .ok_or_else(|| invalid("workspace-root"))?;
        let SelectedRootSource::S3(current) = &root.source else {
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
        root.source = SelectedRootSource::S3(Arc::new(next));
        Ok(summary)
    }
}

fn invalid(subject: &str) -> SelectedHostError {
    SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, subject)
}
