//! Turn a paid Browser Entry into an exact HDFS range source for Open.

use super::*;
use crate::{
    PickedRangeFile, RemoteRangeSelection,
    range_job::range_error,
    workspace_browser::driver::hdfs::{remote_locator, storage_key},
    workspace_root::SelectedWorkspaceRegistry,
};
use prisena_hdfs_contract::HdfsAbsolutePath;
use prisena_storage_access::{StorageFailure, hdfs::HdfsBackend};

impl BrowserOpenSource {
    pub(crate) fn hdfs_range_selection(
        &self,
        workspace: &SelectedWorkspaceRegistry,
    ) -> Result<RemoteRangeSelection, SelectedHostError> {
        let entry = &self.entry;
        let mount = workspace
            .hdfs_source(&entry.directory.root.0)?
            .ok_or_else(|| range_error(StorageFailure::Revoked))?;
        if entry.binding.as_ref().map(storage_key).as_ref() != Some(&mount.connection.key) {
            return Err(range_error(StorageFailure::Revoked));
        }
        let unsupported = || range_error(StorageFailure::PermissionDenied);
        let path = std::str::from_utf8(entry.locator.bytes()).map_err(|_| unsupported())?;
        let path = HdfsAbsolutePath::new(path).map_err(|_| unsupported())?;
        if !mount.path.contains(&path) {
            return Err(unsupported());
        }
        let Some(NativeObjectIdentity::Hdfs { file_id }) = entry.native.identity else {
            return Err(range_error(StorageFailure::Protocol));
        };
        let length = entry
            .native
            .size
            .ok_or_else(|| range_error(StorageFailure::Protocol))?;
        let modified = entry
            .native
            .modified
            .as_ref()
            .ok_or_else(|| range_error(StorageFailure::Protocol))?;
        let name = std::str::from_utf8(entry.native.key.name.bytes()).map_err(|_| unsupported())?;
        let picked_file = PickedRangeFile::hdfs(
            file_id.get(),
            length,
            (modified.unix_seconds, i64::from(modified.nanoseconds)),
        );
        let mut display = url::Url::parse(&format!("hdfs://{}/", mount.connection.endpoint()))
            .map_err(|_| range_error(StorageFailure::Protocol))?;
        display
            .path_segments_mut()
            .map_err(|()| range_error(StorageFailure::Protocol))?
            .clear()
            .extend(path.as_str().trim_start_matches('/').split('/'));
        let configuration = Arc::clone(&mount.connection.configuration);
        Ok(RemoteRangeSelection {
            session_key: mount.connection.key.clone(),
            resolve_session: Box::new(move |storage, key| {
                let backend = HdfsBackend::new(&configuration)?;
                storage.session(key.clone(), || backend)
            }),
            locator: remote_locator(&path).map_err(|_| unsupported())?,
            picked_file: Some(picked_file),
            protocol: "hdfs".into(),
            source_name: name.into(),
            source_path: display.into(),
        })
    }

    pub(crate) fn retained_owner(&self) -> Arc<dyn Send + Sync> {
        self.entry.retained_owner()
    }
}
