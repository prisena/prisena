//! Types and pure helpers shared by every Prisena crate.
//!
//! Everything here is small, frontend-independent, and free of any Session or
//! registry knowledge: the format crates and the kernel all depend on this and
//! never on each other's internals.

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use datafusion::parquet::file::metadata::ParquetMetaData;

/// Every fallible kernel operation reports a message the frontend can show
/// verbatim; the shells never invent their own wording for a backend failure.
pub type CommandResult<T> = Result<T, String>;

/// Default and ceiling for one page of a bounded metadata collection.
pub const DEFAULT_PAGE_SIZE: usize = 100;
pub const MAX_PAGE_SIZE: usize = 500;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileStamp {
    pub bytes: u64,
    pub modified_nanos: u128,
}

/// One physical Parquet file a Session has authorized reads of.
///
/// A Parquet Session's subject is the file it opened. A Paimon Session mints one
/// of these only when the validated walk resolves a File Reference, which is
/// what extends containment to drill-in by construction (ADR-0026).
#[derive(Clone)]
pub struct ParquetSubject {
    pub path: PathBuf,
    pub stamp: FileStamp,
    pub metadata: Arc<ParquetMetaData>,
}

pub fn ensure_unchanged(current: &ParquetSubject) -> CommandResult<()> {
    let metadata = current
        .path
        .metadata()
        .map_err(|error| format!("The selected file is no longer accessible: {error}"))?;
    let observed = file_stamp(&metadata)?;
    if observed != current.stamp {
        return Err(
            "The selected file changed after it was opened. Use Open Latest Revision before inspecting or running SQL."
                .to_string(),
        );
    }
    Ok(())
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
