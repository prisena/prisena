//! Native picker authority for the loopback development selection.

use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;

use prisena_format_plugin_host::open_without_links;
use prisena_storage_access::{
    RemoteLocator, StorageFailure, StorageSessionKey, loopback::LoopbackBackend,
};
use rustix::fs::{Mode, OFlags, openat};

use crate::range_job::range_error;
use crate::{PickedRangeFile, RemoteRangeSelection, SelectedHostError};

/// Bind the selected file to its held parent directory. The path is only
/// used during native acceptance and to produce the source's display URI.
pub fn loopback_range_selection(
    path: &Path,
    picked: &File,
) -> Result<RemoteRangeSelection, SelectedHostError> {
    let name = path
        .file_name()
        .ok_or_else(|| range_error(StorageFailure::PermissionDenied))?;
    let directory = path
        .parent()
        .ok_or_else(|| range_error(StorageFailure::PermissionDenied))?;
    let root = open_without_links(directory, true)
        .map_err(|_| range_error(StorageFailure::PermissionDenied))?;
    let expected = picked
        .metadata()
        .map_err(|_| range_error(StorageFailure::SourceChanged))?;
    let reopened = File::from(
        openat(
            &root,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|_| range_error(StorageFailure::SourceChanged))?,
    );
    let reopened = reopened
        .metadata()
        .map_err(|_| range_error(StorageFailure::SourceChanged))?;
    if !reopened.is_file() || (reopened.dev(), reopened.ino()) != (expected.dev(), expected.ino()) {
        return Err(range_error(StorageFailure::SourceChanged));
    }
    let picked_file = PickedRangeFile::new(
        picked
            .try_clone()
            .map_err(|_| range_error(StorageFailure::Internal))?,
        expected.dev(),
        expected.ino(),
    );

    let root = Arc::new(root);
    let identity = crate::host::mint_private_identity("loopback")?;
    let mut location = url::Url::parse("loopback:///").expect("valid loopback display scheme");
    location.set_path(&path.to_string_lossy());
    Ok(RemoteRangeSelection {
        session_key: StorageSessionKey {
            connection_id: identity.clone(),
            connection_revision: identity.clone(),
            credential_binding: identity,
            trust_epoch: 1,
        },
        resolve_session: Box::new(move |storage, key| {
            let file = root.try_clone().map_err(|_| StorageFailure::Internal)?;
            storage.session(key.clone(), || LoopbackBackend::new(file))
        }),
        locator: RemoteLocator::relative(name.into()).map_err(range_error)?,
        picked_file: Some(picked_file),
        protocol: "loopback".into(),
        source_name: name.to_string_lossy().into_owned(),
        source_path: location.into(),
        #[cfg(feature = "s3")]
        s3_credential_source: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picked_file_must_still_be_owned_by_the_held_parent() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp
            .path()
            .canonicalize()
            .unwrap()
            .join("fixture #.parquet");
        std::fs::write(&path, b"data").unwrap();
        let picked = File::open(&path).unwrap();
        let selection = loopback_range_selection(&path, &picked).unwrap();
        assert_eq!(selection.source_name, "fixture #.parquet");
        assert!(selection.source_path.ends_with("/fixture%20%23.parquet"));
        assert_eq!(
            selection.locator.as_path(),
            Some(Path::new("fixture #.parquet"))
        );
        std::fs::rename(&path, path.with_extension("original")).unwrap();
        std::fs::write(&path, b"data").unwrap();
        let Err(refusal) = loopback_range_selection(&path, &picked) else {
            panic!("accepted a replacement")
        };
        assert_eq!(refusal.operation_failure.unwrap().code, "sourceChanged");
    }
}
