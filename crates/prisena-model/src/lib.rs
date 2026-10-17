//! Types and pure helpers shared by every Prisena crate.
//!
//! Everything here is small, frontend-independent, and free of any Session or
//! registry knowledge: the format crates and the kernel all depend on this and
//! never on each other's internals.

use std::fmt::Debug;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The index of one document plugin's Browser Mock recording (development
/// only): what the recorder wrote and the browser development realm replays.
pub mod browser_mock;
mod data_type_family;
/// The format-neutral Inspection Document (ADR-0155 P5): outline, pages of
/// typed blocks, bounds, validation and the Open/page/rows envelopes.
pub mod document;
mod evidence_contract;
mod open_budget;
mod physical_detail_budget;
/// The Query Run result frame header and the plan evidence it restates
/// (ADR-0155 decision 4).
pub mod query_result;
mod remote_read_budget;
/// Additive Run Evidence segment definitions for ADR-0181; the current Query
/// executor still emits its V2 result frame until the delivery path is implemented.
pub mod run_evidence;
mod run_evidence_budget;
/// Storage source identities (Value Encoding, Compression Codec) as the
/// Semantic Mark IDs an Adapter publishes beside the exact label (ADR-0098,
/// ADR-0104), held equal to `design/icon-system/bindings/storage.json`.
pub mod storage_mark;
/// Schema vocabulary of the types that cross the WebView boundary (ADR-0155
/// decision 6): string patterns, constant `schemaVersion` schemas.
pub mod wire;

pub use data_type_family::DataTypeFamily;
pub use evidence_contract::{
    CapabilityBasis, CapabilityDisposition, CapabilityReason, CapabilitySupport, CapacityLimit,
    CollectionCoverage, CollectionCoverageStatus, EvidenceProvenance, ProducerReporting,
    ResourceUnit, StageApplicability,
};
pub use open_budget::{CommonOpenBudget, OpenBudgetPolicy, ProcessOpenBudget};
pub use physical_detail_budget::{
    PhysicalDetailBudgetPolicy, PhysicalDetailProcessBudget, PhysicalDetailRemoteBudget,
    PhysicalDetailRequestBudget,
};
pub use remote_read_budget::{
    RemoteOperationBudget, RemoteOperationBudgetSet, RemoteReadBudgetPolicy, RemoteTransportBudget,
};
pub use run_evidence_budget::{
    ProcessRunEvidenceBudget, QueryScanAccountBudget, RunEvidenceBudgetPolicy,
};

/// Every fallible kernel operation reports a message the frontend can show
/// verbatim; the shells never invent their own wording for a backend failure.
pub type CommandResult<T> = Result<T, String>;

/// Default and ceiling for one page of a bounded metadata collection.
pub const DEFAULT_PAGE_SIZE: usize = 100;
pub const MAX_PAGE_SIZE: usize = 500;

/// ADR-0117: source request admission, separate from per-attempt capture limits.
pub const MAX_ACTIVE_OPENS: usize = 2;
pub const MAX_WINDOW_PENDING_OPENS: usize = 32;
pub const MAX_PENDING_OPENS: usize = 64;
pub const MAX_TERMINAL_OPEN_REQUESTS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileStamp {
    pub bytes: u64,
    pub modified_nanos: u128,
}

pub fn file_stamp(metadata: &std::fs::Metadata) -> CommandResult<FileStamp> {
    let modified = metadata
        .modified()
        .map_err(|error| format!("Could not read file modification time: {error}"))?;
    let modified_nanos = modified
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "File modification time is before the Unix epoch".to_string())?
        .as_nanos();
    Ok(FileStamp {
        bytes: metadata.len(),
        modified_nanos,
    })
}

/// What an opened file's `fstat` states about the object it reads: the
/// device and inode beside the [`FileStamp`]. Two witnesses taken from one
/// descriptor differ only when that object changed in place; replacing the
/// file at its path changes neither (ADR-0165).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileWitness {
    pub stamp: FileStamp,
    pub device: u64,
    pub inode: u64,
}

/// The witness `metadata` states. Take it from the descriptor
/// (`File::metadata`), never from a path.
#[cfg(unix)]
pub fn file_witness(metadata: &std::fs::Metadata) -> CommandResult<FileWitness> {
    use std::os::unix::fs::MetadataExt as _;

    Ok(FileWitness {
        stamp: file_stamp(metadata)?,
        device: metadata.dev(),
        inode: metadata.ino(),
    })
}

pub fn page_bounds(total: usize, offset: usize, requested_limit: usize) -> (usize, usize, usize) {
    let start = offset.min(total);
    let effective_limit = if requested_limit == 0 {
        DEFAULT_PAGE_SIZE
    } else {
        requested_limit.min(MAX_PAGE_SIZE)
    };
    let end = start.saturating_add(effective_limit).min(total);
    (start, end, effective_limit)
}

pub fn coverage(present: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        present as f64 / total as f64
    }
}

pub fn nonnegative(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

pub fn elapsed_millis(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub fn make_scoped_id(prefix: &str, sequence: u64) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{prefix}-{nanos:x}-{sequence:x}")
}

pub fn source_revision(path: &Path, stamp: FileStamp) -> String {
    let material = format!(
        "{}:{}:{}",
        path.display(),
        stamp.bytes,
        stamp.modified_nanos
    );
    format!("rev·{:016x}", fnv1a(material.as_bytes()))
}

pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn truncate_chars(value: String, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value;
    }
    let mut output: String = value.chars().take(max_chars).collect();
    output.push('…');
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_bounds_default_clamp_and_reach_the_collection_end() {
        assert_eq!(page_bounds(257, 0, 100), (0, 100, 100));
        assert_eq!(page_bounds(257, 100, 100), (100, 200, 100));
        assert_eq!(page_bounds(257, 200, 100), (200, 257, 100));
        assert_eq!(page_bounds(257, 257, 100), (257, 257, 100));
        assert_eq!(page_bounds(257, 0, 0), (0, 100, 100));
        assert_eq!(page_bounds(257, 0, usize::MAX), (0, 257, 500));
    }
}
