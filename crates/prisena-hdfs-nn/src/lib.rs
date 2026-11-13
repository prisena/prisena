//! Source-only native NN Check/Discovery candidate; no file source authority.
#![forbid(unsafe_code)]

mod listing;
/// Shared, single-owner RFC 4752 state machine for preauthorized NN/DN
/// transports. This grants no credential acquisition or source authority.
#[path = "mechanism.rs"]
pub mod sasl;
use sasl as mechanism;
mod proto;
mod transport;

use core::fmt;
use krb5::checked::CheckedTime;
#[cfg(any(test, feature = "test-support"))]
pub use listing::test_support;
pub use listing::{
    Directory, EntryKind, ListingBatch, ListingEntry, ListingPage, ListingPages, PageCursor,
    ServerCursor, UnsupportedEntry,
};
use prisena_hdfs_contract::{HdfsMountedRootV1, HdfsServiceConfig};
use std::future::Future;
use std::net::SocketAddr;
use std::time::Instant;
pub use transport::{ConnectedTcp, LocatedFileInfo, NnClient};

/// Fixed local ceilings, without peer values or protocol text. These retain the
/// existing limits; their causes are independent of the caller's counters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitReason {
    InspectedEntries,
    VisibleEntries,
    Batches,
    StatusesPerBatch,
    Frame,
    Protobuf,
    PrivateRecords,
    ConnectionCalls,
    ConnectionStreamBytes,
    ConnectionLogicalBytes,
    ConnectionResources,
    RetainedBytes,
    ChildNameBytes,
    PathDepth,
    PathBytes,
}

/// Fixed errors, without peer e-text, credentials, endpoint paths or error chains.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    InvalidBinding,
    WrongCredential,
    WrongOperation,
    InvalidScope,
    Canceled,
    Revoked,
    Expired,
    Clock,
    Deadline,
    Limit(LimitReason),
    Funding,
    Entropy,
    Connect,
    Io,
    Eof,
    Protocol,
    Protection,
    AccessDenied,
    NotFound,
    NotDirectory,
    UnresolvedPath,
    InvalidChildName,
    UnsupportedEntry(UnsupportedEntry),
    UnsupportedPath,
    Remote,
    Terminal,
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidBinding => "HDFS numeric NameNode binding",
            Self::WrongCredential => "HDFS NameNode credential identity",
            Self::WrongOperation => "HDFS metadata operation scope",
            Self::InvalidScope => "HDFS metadata scope changed",
            Self::Canceled => "HDFS metadata canceled",
            Self::Revoked => "HDFS metadata revoked",
            Self::Expired => "HDFS metadata credentials expired",
            Self::Clock => "HDFS metadata clock",
            Self::Deadline => "HDFS metadata deadline",
            Self::Limit(reason) => match reason {
                LimitReason::InspectedEntries => "HDFS inspected entry limit",
                LimitReason::VisibleEntries => "HDFS visible entry limit",
                LimitReason::Batches => "HDFS listing batch limit",
                LimitReason::StatusesPerBatch => "HDFS status count limit",
                LimitReason::Frame => "HDFS metadata frame limit",
                LimitReason::Protobuf => "HDFS metadata protobuf limit",
                LimitReason::PrivateRecords => "HDFS private record count limit",
                LimitReason::ConnectionCalls => "HDFS connection call allowance",
                LimitReason::ConnectionStreamBytes => "HDFS connection stream allowance",
                LimitReason::ConnectionLogicalBytes => "HDFS connection logical allowance",
                LimitReason::ConnectionResources => "HDFS connection resource limit",
                LimitReason::RetainedBytes => "HDFS retained metadata limit",
                LimitReason::ChildNameBytes => "HDFS child name length limit",
                LimitReason::PathDepth => "HDFS child path depth limit",
                LimitReason::PathBytes => "HDFS child path length limit",
            },
            Self::Funding => "HDFS metadata funding",
            Self::Entropy => "HDFS client ID entropy",
            Self::Connect => "HDFS NameNode connect",
            Self::Io => "HDFS NameNode IO",
            Self::Eof => "HDFS NameNode EOF",
            Self::Protocol => "HDFS metadata protocol",
            Self::Protection => "HDFS metadata protection",
            Self::AccessDenied => "HDFS metadata permission",
            Self::NotFound => "HDFS metadata path missing",
            Self::NotDirectory => "HDFS metadata requires a directory",
            Self::UnresolvedPath => "HDFS metadata unresolved path",
            Self::InvalidChildName => "HDFS metadata invalid child name",
            Self::UnsupportedEntry(_) => "HDFS metadata unsupported entry kind",
            Self::UnsupportedPath => "HDFS metadata unsupported path",
            Self::Remote => "HDFS metadata remote error",
            Self::Terminal => "HDFS metadata connection is terminal",
        })
    }
}
impl std::error::Error for Failure {}
/// Fixed native result.
pub type Result<T> = core::result::Result<T, Failure>;

/// Native root-generation correlation, not a renderer capability or authority grant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScopeId {
    pub root_generation: u64,
    pub authorization_nonce: [u8; 16],
}
/// Exact native discovery root bound by an existing operation Access Lease.
#[derive(Clone, Copy)]
pub struct DiscoveryScope<'a> {
    pub id: ScopeId,
    pub mounted_root: &'a HdfsMountedRootV1,
}
/// Explicit already resolved numeric NN association. Construction does no DNS.
#[derive(Clone, Copy)]
pub struct NameNodeBinding<'a> {
    pub config: &'a HdfsServiceConfig,
    pub numeric: SocketAddr,
}
/// A disjoint, preassigned share of the original operation's remaining network
/// and call budgets. A replacement connection receives a new remaining share;
/// this share is never recreated from an unobserved dropped future's counters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConnectionAllowance {
    pub max_calls: u32,
    pub max_stream_bytes: u64,
    pub max_admitted_logical_bytes: u64,
}
/// Immutable original traversal ceilings, never remaining entry allowances.
/// Directory/cursors retain these exact values across replacement connections.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TraversalEntryCeilings {
    pub max_inspected_entries: u32,
    pub max_directory_entries: u32,
}
/// The original native operation deadline includes queueing/KDC/authentication
/// and is initially clamped by the caller to15s for discovery. The leaf's15s
/// connection/NN-attempt clamp cannot substitute for that original deadline.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub deadline: Instant,
    pub connection: ConnectionAllowance,
    pub traversal_entries: TraversalEntryCeilings,
}
impl Limits {
    pub(crate) fn validate(self) -> Result<()> {
        if self.connection.max_calls > 64 {
            return Err(Failure::Limit(LimitReason::ConnectionCalls));
        }
        if self.connection.max_stream_bytes == 0
            || self.connection.max_stream_bytes > 64 * 1024 * 1024
        {
            return Err(Failure::Limit(LimitReason::ConnectionStreamBytes));
        }
        if self.connection.max_admitted_logical_bytes == 0
            || self.connection.max_admitted_logical_bytes > 64 * 1024 * 1024
        {
            return Err(Failure::Limit(LimitReason::ConnectionLogicalBytes));
        }
        if self.traversal_entries.max_inspected_entries > 10_000 {
            return Err(Failure::Limit(LimitReason::InspectedEntries));
        }
        if self.traversal_entries.max_directory_entries > 5_000 {
            return Err(Failure::Limit(LimitReason::VisibleEntries));
        }
        Ok(())
    }
}
/// Native original-authority gate. `changed` must be level-triggered: it is
/// immediately ready if canceled/revoked/expired, including registration races.
pub trait Control: Sync {
    fn checkpoint(&self) -> Result<CheckedTime>;
    fn changed(&self) -> impl Future<Output = ()> + Send;
}
/// Selected platform/socket backing and Rust IO-owner portions of the existing
/// mixed connection quote. These are requested ownership, not kernel/RSS bounds.
pub const CONNECTION_PLATFORM_BYTES: usize = 2 * 1024 * 1024;
pub const CONNECTION_RUST_OWNER_BYTES: usize = 16 * 1024;

/// Source-bound reservation quote, not an allocation/RSS or account receipt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocatedFileReservationQuote {
    pub requested_bytes: usize,
    pub kerberos_bytes: usize,
    pub payment_count: usize,
}
pub use transport::{
    located_file_info_reservation_quote, located_file_info_reservation_quote_for_owner,
};

/// Independent resource/account claims; generic permit internals stay caller-paid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceKind {
    Connection,
    Context,
    /// Rust authentication/configuration, SASL frame or message-protection work.
    /// The full conservative selected quote competes for the Kerberos sublimit.
    CryptoControl,
    /// Ordinary protobuf RPC requests and listing projection scratch.
    Control,
    LogicalResponse,
    DecodedRecord,
    Directory,
    Listing,
    Cursor,
}
/// A real prepayment request. Counts let native Root/aggregate controllers enforce
///4NN channels,256 directories,20000 entries,1024 cursors and32MiB retained data.
#[derive(Clone, Copy, Debug)]
pub struct Claim {
    pub kind: ResourceKind,
    pub bytes: usize,
    pub channels: usize,
    pub directories: usize,
    pub entries: usize,
    pub cursors: usize,
}
impl Claim {
    pub(crate) fn bytes(kind: ResourceKind, bytes: usize) -> Self {
        Self {
            kind,
            bytes,
            channels: 0,
            directories: 0,
            entries: 0,
            cursors: 0,
        }
    }
}
/// Monotonic consumption events sent synchronously to an externally retained
/// original-operation account. Admission and actual delivery are distinct.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Spending {
    StreamSent(u64),
    StreamReceived(u64),
    RpcAdmitted,
    LogicalResponseAdmitted(u64),
    LogicalResponseDelivered(u64),
    InspectedEntry,
}
/// Native attempt-scoped original Job/aggregate payments and accounting. The
/// account must outlive connect/operation futures and all their owners, including
/// Err, future Drop and retained aliases. These are mandatory, no-default seams;
/// callback success alone is not ledger/allocator/account-zero qualification.
pub trait Funding: Sync {
    type Permit: Send;
    /// Before constructing the actual socket, reserve real resource ownership
    /// and a disjoint original-network/call share. Permit Drop retires resources;
    /// it must never refund already recorded spending. Native reconciliation of
    /// unused allowance requires actual owner retirement, not a timer/task drop.
    fn reserve_connection(
        &self,
        resources: Claim,
        allowance: ConnectionAllowance,
    ) -> Result<Self::Permit>;
    fn reserve(&self, claim: Claim) -> Result<Self::Permit>;
    /// Infallible synchronous commit: retain each event before returning, without
    /// yielding, allocation, panic or refund. A native controller uses the prior
    /// disjoint allowance to guarantee room; this is no post-IO permission check.
    /// No event may disappear when this attempt/future is dropped.
    fn record(&self, spending: Spending);
}
/// Actual counters; no link/TCP header/kernel retransmission or RSS interpretation.
#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    pub sent_stream_bytes: u64,
    pub received_stream_bytes: u64,
    pub logical_response_bytes: u64,
    /// Admitted logical response backing, nonrefundable even if delivery fails.
    pub admitted_logical_response_bytes: u64,
    /// Logical call admissions, including refusal before socket dispatch.
    pub admitted_calls: u32,
    pub received_private_records: u64,
    pub inspected_entries: u32,
}
/// Actual successful NN mutual/RFC4752 observations, not whole-cluster readiness.
#[derive(Clone, Copy, Debug)]
pub struct CheckProof {
    pub requested_flags: u32,
    pub message_key_enctype: i32,
    pub expected_encryption_key_bytes: usize,
    pub acceptor_subkey: bool,
    pub auth_conf_selected: bool,
    pub progress: Progress,
}
/// Owned user-space transport/GSS retirement facts; not a kernel/Job account receipt.
#[derive(Clone, Copy, Debug)]
pub struct CloseReport {
    pub stream_owner_released: bool,
    pub shutdown_requested_successfully: bool,
    pub progress: Progress,
}
