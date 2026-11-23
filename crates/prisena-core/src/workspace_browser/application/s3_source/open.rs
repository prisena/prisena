//! Bind an explicit Open to one literal S3 key and its saved Connection.

use prisena_storage_access::s3::S3Location;
use prisena_storage_access::{LimitAxis, StorageFailure};

use crate::{
    RemoteRangeSelection,
    application_settings::SettingsSnapshot,
    range_job::range_error,
    workspace_browser::evidence::wire_name,
    workspace_root::{S3WorkspaceMount, SelectedWorkspaceRegistry},
};

use super::*;

impl BrowserOpenSource {
    /// The native settings owner holds its commit lock while authorizing Open.
    pub fn verify_s3_open(
        &self,
        workspace: &SelectedWorkspaceRegistry,
        settings: &SettingsSnapshot,
    ) -> Result<(), SelectedHostError> {
        let mounted = self.s3_mount(workspace)?;
        let saved = S3WorkspaceMount::select(settings, &mounted.mount_id)
            .map_err(|_| range_error(StorageFailure::Revoked))?;
        if !mounted.same_source(&saved) {
            return Err(range_error(StorageFailure::Revoked));
        }
        Ok(())
    }

    fn s3_mount(
        &self,
        workspace: &SelectedWorkspaceRegistry,
    ) -> Result<Arc<S3WorkspaceMount>, SelectedHostError> {
        if !self.is_s3() {
            return Err(range_error(StorageFailure::PermissionDenied));
        }
        let mount = workspace
            .s3_source(&self.entry.directory.root.0)?
            .ok_or_else(|| range_error(StorageFailure::Revoked))?;
        let key = &mount.connection.key;
        if !self.entry.binding.as_ref().is_some_and(|binding| {
            binding.connection == key.connection_id
                && binding.revision == key.connection_revision
                && binding.binding == key.credential_binding
                && binding.trust_epoch == key.trust_epoch
        }) {
            return Err(range_error(StorageFailure::Revoked));
        }
        Ok(mount)
    }

    pub(crate) fn s3_range_selection(
        &self,
        workspace: &SelectedWorkspaceRegistry,
    ) -> Result<BrowserRangeOpen, SelectedHostError> {
        let mount = self.s3_mount(workspace)?;
        let entry = &self.entry;
        let root = &mount.location;
        let prefix = root
            .prefix()
            .ok_or_else(|| range_error(StorageFailure::PermissionDenied))?;
        let directory = entry.directory.locator.as_slice();
        let key = entry.locator.bytes();
        if entry.native.kind != BrowserEntryKind::File
            || entry.native.key.facet != BrowserFacet::Object
            || !directory.starts_with(prefix)
            || key.strip_prefix(directory) != Some(entry.native.key.name.bytes())
        {
            return Err(range_error(StorageFailure::PermissionDenied));
        }
        let location =
            S3Location::new_object(root.bucket(), root.region(), key).map_err(range_error)?;
        let source_path = location
            .object_uri()
            .ok_or_else(|| range_error(StorageFailure::Protocol))?;
        if source_path.len() > prisena_model::document::MAX_TEXT_BYTES {
            return Err(range_error(StorageFailure::Limit(LimitAxis::ProtocolInput)));
        }
        let connection = mount.connection.clone();
        Ok(BrowserRangeOpen {
            s3_credential_source: Some(connection.credential.clone()),
            selection: RemoteRangeSelection {
                session_key: connection.key.clone(),
                resolve_session: Box::new(move |storage, key| {
                    if *key != connection.key {
                        return Err(StorageFailure::Revoked.into());
                    }
                    connection.session(storage)
                }),
                locator: location.into(),
                picked_file: None,
                protocol: "s3".into(),
                source_name: wire_name(&entry.native.key.name).display,
                source_path,
            },
        })
    }
}
