//! Turn a paid Browser Entry into an exact HDFS range source for Open.

use super::*;
use crate::{
    PickedRangeFile, RemoteRangeSelection,
    range_job::range_error,
    workspace_browser::driver::hdfs::{remote_locator, storage_key},
    workspace_root::SelectedWorkspaceRegistry,
};
use prisena_hdfs_contract::HdfsAbsolutePath;
use prisena_storage_access::{LimitAxis, StorageFailure, hdfs::HdfsBackend};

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
        if mount.connection.uses_kerberos() {
            return Err(range_error(StorageFailure::UnsupportedDataProtection));
        }
        let unsupported = || range_error(StorageFailure::PermissionDenied);
        let path = std::str::from_utf8(entry.locator.bytes()).map_err(|_| unsupported())?;
        let path = HdfsAbsolutePath::new(path).map_err(|_| unsupported())?;
        if !mount.path.contains(&path) {
            return Err(unsupported());
        }
        let name = std::str::from_utf8(entry.native.key.name.bytes()).map_err(|_| unsupported())?;
        let picked_file = if self.require_observed_object {
            let (Some(NativeObjectIdentity::Hdfs { file_id }), Some(length), Some(modified)) = (
                entry.native.identity.as_ref(),
                entry.native.size,
                entry.native.modified.as_ref(),
            ) else {
                return Err(range_error(StorageFailure::Protocol));
            };
            Some(PickedRangeFile::hdfs(
                file_id.get(),
                length,
                (modified.unix_seconds, i64::from(modified.nanoseconds)),
            ))
        } else {
            None
        };
        let source_path = display_path(&mount.connection.endpoint(), &path)?;
        let configuration = Arc::clone(&mount.connection.configuration);
        Ok(RemoteRangeSelection {
            session_key: mount.connection.key.clone(),
            resolve_session: Box::new(move |storage, key| {
                let backend = HdfsBackend::new(&configuration)?;
                storage.session(key.clone(), || backend)
            }),
            locator: remote_locator(&path).map_err(|_| unsupported())?,
            picked_file,
            protocol: "hdfs".into(),
            source_name: name.into(),
            source_path,
        })
    }

    pub(crate) fn retained_owner(&self) -> Arc<dyn Send + Sync> {
        self.entry.retained_owner()
    }
}

fn display_path(endpoint: &str, path: &HdfsAbsolutePath) -> Result<String, SelectedHostError> {
    let invalid = || range_error(StorageFailure::Protocol);
    let mut display = url::Url::parse(&format!("hdfs://{endpoint}/")).map_err(|_| invalid())?;
    display
        .path_segments_mut()
        .map_err(|()| invalid())?
        .clear()
        .extend(path.as_str().trim_start_matches('/').split('/'));
    // The Parquet Inspection Document must be able to state the entire URI.
    if display.as_str().len() > prisena_model::document::MAX_TEXT_BYTES {
        return Err(range_error(StorageFailure::Limit(LimitAxis::ProtocolInput)));
    }
    Ok(display.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdfs_display_escapes_literal_names_and_refuses_an_overlong_uri() {
        let path = HdfsAbsolutePath::new("/data/ %20#.parquet ").unwrap();
        assert_eq!(
            display_path("nn.example:8020", &path).unwrap(),
            "hdfs://nn.example:8020/data/%20%2520%23.parquet%20"
        );
        let component = "猫".repeat(80);
        let literal = format!("/{}", [component.as_str(); 6].join("/"));
        let path = HdfsAbsolutePath::new(&literal).unwrap();
        let error = display_path("nn.example:8020", &path).unwrap_err();
        assert_eq!(error.operation_failure.unwrap().code, "resourceLimit");
    }
}
