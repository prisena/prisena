//! A single, complete getLocatedFileInfo observation, in paid native storage.
//!
//! This leaf performs no IO, resolution, authentication, source authorization or
//! allocation of its own. Mandatory native storage/funding and liveness seams
//! remain the caller's real implementations, not proof supplied by this crate.
#![forbid(unsafe_code)]

mod host;
#[cfg(test)]
mod host_tests;
mod observation;
mod request;
mod storage;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[allow(
    dead_code,
    reason = "preserve the inventoried bounded kernel interfaces"
)]
mod wire;

pub use host::{
    HostBlockLocations, HostClosedObservation, HostContent, HostLocatedObservation, HostReplica,
    HostRequirements, host_requirements, observe_host,
};
pub use observation::{
    BlockAccess, BlockContent, ClosedObservation, ContentWitness, LocatedObservation,
    PrivateAccess, Replica, Token, observe,
};
pub use request::{HostObservationRequest, ObservationRequest};
pub use storage::{AllocationClaim, Funding, OwnerClaim, ResourceKind, Spending, Storage};
pub use wire::BlockShapeSlot as HostScratchSlot;
pub use wire::NnLogicalLength as LogicalLength;

use core::fmt;

pub const MAX_DECODED_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_REQUEST_BYTES: usize = 256 * 1024;

/// Fixed, non-secret errors. No original path, server text or token is formatted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Request,
    Wire,
    Unsupported,
    Shape,
    Mapping,
    AmbiguousMapping,
    DuplicateMapping,
    Limit,
    Funding,
    Storage,
    Canceled,
    Revoked,
    Expired,
    Deadline,
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Request => "HDFS file observation request",
            Self::Wire => "HDFS file observation wire",
            Self::Unsupported => "HDFS file observation unsupported shape",
            Self::Shape => "HDFS file observation closed-file shape",
            Self::Mapping => "HDFS file observation unconfigured replica",
            Self::AmbiguousMapping => "HDFS file observation ambiguous replica",
            Self::DuplicateMapping => "HDFS file observation duplicate replica mapping",
            Self::Limit => "HDFS file observation limit",
            Self::Funding => "HDFS file observation funding",
            Self::Storage => "HDFS file observation owned storage",
            Self::Canceled => "HDFS file observation canceled",
            Self::Revoked => "HDFS file observation revoked",
            Self::Expired => "HDFS file observation expired",
            Self::Deadline => "HDFS file observation deadline",
        })
    }
}
impl std::error::Error for Failure {}
pub type Result<T> = core::result::Result<T, Failure>;

/// The original operation's live authority/deadline check, never a new lease.
/// Called before and after finite synchronous wire/shape passes and per block.
/// These checks cannot interrupt an in-progress synchronous pass; the caller must
/// run it in its owned blocking work and actually join it before retirement.
pub trait Control {
    fn checkpoint(&self) -> Result<()>;
}
