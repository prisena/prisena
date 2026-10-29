use std::num::NonZeroU64;

use prisena_hdfs_nn::{EntryKind, ListingEntry};

use super::*;

pub(super) fn project(entry: &ListingEntry) -> Result<NativeEntry, BrowserFailure> {
    // Defense at the native seam. Wire preflight/locations rejection still
    // belong exclusively to prisena-hdfs-nn, before its owning materialization.
    if entry.name.is_empty()
        || entry.name.len() > 255
        || entry.name.contains('/')
        || entry.name.chars().any(char::is_control)
        || matches!(entry.name.as_str(), "." | "..")
    {
        return Err(failure(BrowserErrorCode::UnsupportedPath));
    }
    if entry.modified_millis > i64::MAX as u64 || entry.length > i64::MAX as u64 {
        return Err(failure(BrowserErrorCode::Protocol));
    }
    Ok(NativeEntry {
        key: RawKey {
            name: RawName::new(entry.name.as_bytes().to_vec(), 255).map_err(failure)?,
            comparator: BrowserComparator::JavaSignedBytes,
            facet: BrowserFacet::Name,
        },
        kind: match entry.kind {
            EntryKind::Directory => BrowserEntryKind::Directory,
            EntryKind::RegularFileHint => BrowserEntryKind::File,
            EntryKind::Unsupported(_) => BrowserEntryKind::Unsupported,
        },
        identity: entry
            .file_id
            .and_then(NonZeroU64::new)
            .map(|file_id| NativeObjectIdentity::Hdfs { file_id }),
        size: Some(entry.length),
        modified: Some(BrowserModifiedTime {
            unix_seconds: (entry.modified_millis / 1000) as i64,
            nanoseconds: ((entry.modified_millis % 1000) * 1_000_000) as u32,
            precision: BrowserTimePrecision::Milliseconds,
        }),
        etag: None,
    })
}

/// Called by the sole directory committer, AFTER evidence admission, for an
/// already-bound child. Allocation uses the process registry (ADR-0235), not
/// `old_directory_epoch + 1`, which could collide with another directory.
/// WP2/WP-H2 must retire descendants/cursors atomically with this transition.
/// ReplacedByNonDirectory and RefusedPath require retiring the binding itself
/// and all its descendants/cursors; no epoch transfers to a file or an
/// unsupported/unknown target. Unsupported does not prove a physical file kind.
pub(crate) fn observe_child_identity(
    binding: &mut DirectoryBinding,
    previous: &mut NonZeroU64,
    child: &NativeEntry,
    allocate: impl FnOnce() -> Option<DirectoryBindingEpoch>,
) -> Result<DirectoryObservation, BrowserFailure> {
    if child.kind != BrowserEntryKind::Directory {
        return Ok(
            if matches!(
                child.kind,
                BrowserEntryKind::File | BrowserEntryKind::Symlink
            ) {
                DirectoryObservation::ReplacedByNonDirectory
            } else {
                DirectoryObservation::RefusedPath
            },
        );
    }
    let Some(NativeObjectIdentity::Hdfs { file_id }) = child.identity else {
        return Ok(DirectoryObservation::Unchanged);
    };
    if file_id == *previous {
        return Ok(DirectoryObservation::Unchanged);
    }
    let epoch = allocate()
        .filter(|epoch| epoch.get() > binding.directory_epoch.get())
        .ok_or_else(|| limited(BrowserLimitReason::DirectoryCapacity))?;
    let observation = DirectoryObservation::IdentityChanged {
        previous: NativeObjectIdentity::Hdfs { file_id: *previous },
        current: NativeObjectIdentity::Hdfs { file_id },
    };
    *previous = file_id;
    binding.directory_epoch = epoch;
    Ok(observation)
}
