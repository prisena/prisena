//! Complete bounded Delta JSON-action capture, without row reading or source authority.
//!
//! The caller supplies a complete bounded immediate `_delta_log` listing,
//! immutable captured member bytes and cooperative checkpoints. This leaf
//! selects an exact Version and requires every JSON commit from zero to it.
//! Checkpoints are selection hints only: missing history is a typed refusal,
//! never a fallback to an older Version. Rows, checkpoint decoding, CDF and
//! deletion-vector payloads are not admitted by this metadata-only API.

mod allowance;
mod budget;
mod json;
mod path;
mod replay;
mod schema;
mod types;

pub use allowance::DeltaAllowanceOverflow;
pub use budget::{DeltaLimit, DeltaOpenBudget};
pub use prisena_json::JsonError as DeltaJsonError;
pub use types::*;

use std::fmt;
use std::sync::Arc;

/// Listing limits must be enforced by the caller before allocating the result.
#[derive(Clone, Copy, Debug)]
pub struct DeltaListingLimits {
    pub max_entries: usize,
    pub max_name_bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaLogEntryKind {
    File,
    Directory,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaLogEntry {
    /// One literal immediate name, never an absolute/relative descendant path.
    pub name: String,
    pub kind: DeltaLogEntryKind,
    pub bytes: u64,
}

/// The native adapter keeps descriptor identities and original source errors.
/// This trait conveys no ambient path, URL, credential or filesystem fallback.
pub trait DeltaInput {
    type Error;
    fn list_log(&mut self, limits: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error>;
    /// Enforce `max_bytes` before source allocation/read. Return immutable bytes
    /// tied to the caller's retained source witness; never silently truncate.
    fn capture(&mut self, relative_path: &str, max_bytes: usize) -> Result<Arc<[u8]>, Self::Error>;
    fn checkpoint(&mut self) -> Result<(), Self::Error>;
}

#[derive(Debug)]
pub enum DeltaError<E> {
    Input(E),
    InvalidBudget,
    Limit {
        axis: DeltaLimit,
        limit: u64,
        attempted: u64,
    },
    Allocation,
    Json {
        scope: &'static str,
        error: prisena_json::JsonError<E>,
    },
    Invalid {
        subject: &'static str,
        reason: &'static str,
    },
    UnsupportedAction {
        name: String,
    },
    OutsideScope {
        subject: &'static str,
    },
    AmbiguousPath,
    SourceChanged,
    NoVersion,
    VersionNotFound {
        version: u64,
    },
    MissingHistory {
        selected: u64,
        missing: u64,
    },
    CheckpointRequired {
        selected: u64,
        missing: u64,
    },
}

impl<E> DeltaError<E> {
    /// Recover the caller's original source/cancellation failure without
    /// formatting it or changing its classification. Semantic and budget
    /// failures retain their complete typed Delta error.
    pub fn into_input_error(self) -> Result<E, Self> {
        match self {
            Self::Input(error)
            | Self::Json {
                error: prisena_json::JsonError::Interrupted(error),
                ..
            } => Ok(error),
            error => Err(error),
        }
    }
}

impl<E: fmt::Display> fmt::Display for DeltaError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(error) => write!(f, "Delta input failed: {error}"),
            Self::InvalidBudget => f.write_str("Delta limits cannot exceed shipped ceilings"),
            Self::Limit {
                axis,
                limit,
                attempted,
            } => write!(f, "Delta {axis:?} limit {limit} exceeded by {attempted}"),
            Self::Allocation => f.write_str("Cannot reserve bounded Delta metadata"),
            Self::Json { scope, error } => write!(f, "Delta {scope}: {error}"),
            Self::Invalid { subject, reason } => write!(f, "Invalid Delta {subject}: {reason}"),
            Self::UnsupportedAction { name } => write!(f, "Delta action {name} is not admitted"),
            Self::OutsideScope { subject } => {
                write!(f, "Delta {subject} is outside the admitted relative scope")
            }
            Self::AmbiguousPath => {
                f.write_str("Distinct Delta path spellings resolve to the same member")
            }
            Self::SourceChanged => f.write_str("The Delta input changed during capture"),
            Self::NoVersion => f.write_str("The complete Delta log listing contains no Version"),
            Self::VersionNotFound { version } => {
                write!(f, "Delta Version {version} was not observed")
            }
            Self::MissingHistory { selected, missing } => write!(
                f,
                "Delta Version {selected} requires missing JSON commit {missing}"
            ),
            Self::CheckpointRequired { selected, missing } => write!(
                f,
                "Delta Version {selected} requires checkpoint replay because JSON commit {missing} is missing; checkpoint decoding is not admitted by this slice"
            ),
        }
    }
}
impl<E: fmt::Display + fmt::Debug> std::error::Error for DeltaError<E> {}

pub fn inspect<I: DeltaInput>(
    input: &mut I,
    budget: &DeltaOpenBudget,
) -> Result<DeltaInspection, DeltaError<I::Error>> {
    replay::inspect(input, budget, None)
}

/// Explicit historical selection; `inspect` alone selects the latest observed
/// canonical JSON/checkpoint Version. Neither API reads rows or follows a DV.
pub fn inspect_at_version<I: DeltaInput>(
    input: &mut I,
    budget: &DeltaOpenBudget,
    version: u64,
) -> Result<DeltaInspection, DeltaError<I::Error>> {
    replay::inspect(input, budget, Some(version))
}

#[cfg(test)]
mod tests;
