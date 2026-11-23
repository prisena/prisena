use std::num::NonZeroU64;
use std::os::unix::ffi::OsStringExt;

use prisena_storage_access::{EntryKind, EntryObservation, HdfsEntryFacts, UnsupportedSource};

use super::*;

pub(super) fn project(entry: EntryObservation) -> Result<NativeEntry, BrowserFailure> {
    let facts = entry
        .hdfs
        .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
    let name = entry.name.into_vec();
    if name.is_empty()
        || name.contains(&b'/')
        || name.contains(&0)
        || matches!(name.as_slice(), b"." | b"..")
    {
        return Err(failure(BrowserErrorCode::UnsupportedPath));
    }
    Ok(NativeEntry {
        key: RawKey {
            name: RawName::new(name, 255).map_err(failure)?,
            comparator: BrowserComparator::JavaSignedBytes,
            facet: BrowserFacet::Name,
        },
        kind: match (entry.kind, facts.unsupported_source) {
            (EntryKind::Directory, _) => BrowserEntryKind::Directory,
            (EntryKind::File, _) => BrowserEntryKind::File,
            (EntryKind::Other, Some(UnsupportedSource::ErasureCoded)) => {
                BrowserEntryKind::HdfsErasureCoded
            }
            (EntryKind::Other, Some(UnsupportedSource::EncryptionZone)) => {
                BrowserEntryKind::HdfsEncryptionZone
            }
            (EntryKind::Symlink | EntryKind::Other, _) => BrowserEntryKind::Unsupported,
        },
        identity: identity(facts),
        size: Some(facts.length),
        modified: Some(BrowserModifiedTime {
            unix_seconds: (facts.modified_ms / 1000) as i64,
            nanoseconds: ((facts.modified_ms % 1000) * 1_000_000) as u32,
            precision: BrowserTimePrecision::Milliseconds,
        }),
        etag: None,
    })
}

pub(super) fn identity(facts: HdfsEntryFacts) -> Option<NativeObjectIdentity> {
    facts
        .file_id
        .and_then(NonZeroU64::new)
        .map(|file_id| NativeObjectIdentity::Hdfs { file_id })
}
