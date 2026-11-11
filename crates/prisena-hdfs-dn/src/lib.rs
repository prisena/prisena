//! Native, single-attempt DataNode transport. No application entry, resolver,
//! credential acquisition, retry, source witness or Reader authority is supplied.
#![forbid(unsafe_code)]

mod checksum;
mod packet;
mod proto;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod transport;

use core::fmt;
use krb5::checked::CheckedTime;
use prisena_hdfs_contract::HdfsServiceConfig;
use std::future::Future;
use std::net::SocketAddr;
use std::time::Instant;
pub use transport::{read_segment, read_segment_via};

// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
// Range/packet/stride values are the existing HDFS_REMOTE_READING policy.
pub const MAX_RANGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PACKET_HEADER_BYTES: usize = 256;
pub const MAX_PACKET_BODY_BYTES: usize = 256 * 1024;
pub const MIN_CHECKSUM_STRIDE: usize = 512;
pub const MAX_CHECKSUM_STRIDE: usize = 65_536;
pub const MAX_SEGMENT_DATA_BYTES: u64 = (MAX_RANGE_BYTES + 2 * (MAX_CHECKSUM_STRIDE - 1)) as u64;
// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
// Match NN's per-client receive ceiling, applied to one DN segment attempt.
pub const MAX_PRIVATE_RECORDS: u64 = 8192;

/// Fixed failures contain no peer text, token, key, block identity or endpoint.
/// Every variant ends this physical attempt. Only Connect/Io/Eof may be
/// considered for an externally qualified same-source replica attempt within
/// the original budget; they never authorize one here. All other variants,
/// including Protocol, Protection, AccessToken, unclassified Remote and limits,
/// stop the original read. None alone establishes permanent source drift.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    InvalidBinding,
    WrongCredential,
    InvalidRequest,
    Canceled,
    Revoked,
    Expired,
    Clock,
    Deadline,
    Funding,
    Connect,
    Io,
    Eof,
    Protocol,
    Protection,
    AccessToken,
    Remote,
    Checksum,
    PacketHeaderLimit,
    PacketBodyLimit,
    StreamLimit,
    DataLimit,
    PrivateRecordLimit,
    TrailingData,
    Terminal,
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidBinding => "HDFS DataNode numeric binding",
            Self::WrongCredential => "HDFS DataNode credential identity",
            Self::InvalidRequest => "HDFS block segment request",
            Self::Canceled => "HDFS DataNode canceled",
            Self::Revoked => "HDFS DataNode revoked",
            Self::Expired => "HDFS DataNode credentials expired",
            Self::Clock => "HDFS DataNode clock",
            Self::Deadline => "HDFS DataNode deadline",
            Self::Funding => "HDFS DataNode funding",
            Self::Connect => "HDFS DataNode connect",
            Self::Io => "HDFS DataNode IO",
            Self::Eof => "HDFS DataNode unexpected EOF",
            Self::Protocol => "HDFS DataNode protocol",
            Self::Protection => "HDFS DataNode protection",
            Self::AccessToken => "HDFS DataNode access token refused",
            Self::Remote => "HDFS DataNode remote refusal",
            Self::Checksum => "HDFS DataNode checksum mismatch",
            Self::PacketHeaderLimit => "HDFS DataNode packet header limit",
            Self::PacketBodyLimit => "HDFS DataNode packet body limit",
            Self::StreamLimit => "HDFS DataNode stream allowance",
            Self::DataLimit => "HDFS DataNode data allowance",
            Self::PrivateRecordLimit => "HDFS DataNode private record limit",
            Self::TrailingData => "HDFS DataNode trailing data",
            Self::Terminal => "HDFS DataNode attempt is terminal",
        })
    }
}
impl std::error::Error for Failure {}
pub type Result<T> = core::result::Result<T, Failure>;

/// Native, preauthorized mapping and Host-frozen numeric GSS tuple. DNS names
/// require the caller's already frozen numeric association; this leaf does no DNS.
/// Original Job/Binding/Generation checks belong to Control, not these values.
#[derive(Clone, Copy)]
pub struct DataNodeBinding<'a> {
    pub config: &'a HdfsServiceConfig,
    pub mapping_ordinal: usize,
    pub numeric: SocketAddr,
}
/// Captured complete block identity; block ID preserves all opaque 64 bits.
/// No Debug implementation: these values are private access metadata.
#[derive(Clone, Copy)]
pub struct Block<'a> {
    pub pool: &'a str,
    pub id: u64,
    pub generation: u64,
    pub length: u64,
}
/// Borrowed private token from the same admitted block observation. The server
/// verifies the opaque identifier/password and READ permission. Neither GSS nor
/// local field validation replaces that check or authenticates a token's contents.
#[derive(Clone, Copy)]
pub struct BlockToken<'a> {
    pub identifier: &'a [u8],
    pub password: &'a [u8],
    pub kind: &'a str,
    pub service: &'a str,
}
/// One range clipped to a single captured block, with a block-relative offset.
#[derive(Clone, Copy)]
pub struct Segment<'a> {
    pub block: Block<'a>,
    pub token: BlockToken<'a>,
    pub offset: u64,
    pub length: u64,
}
/// Disjoint preassigned original-operation share, never reset after cancellation
/// or failure. The allowance admits exactly one physical segment attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SegmentAllowance {
    pub max_stream_bytes: u64,
    /// Includes checksum-aligned prefix/suffix, not just delivered unique bytes.
    pub max_data_bytes: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub deadline: Instant,
    pub allowance: SegmentAllowance,
}
/// Original authority, revocation, cancellation and trusted time. `changed` is
/// level-triggered, immediately ready on a failed checkpoint, including races.
pub trait Control: Sync {
    fn checkpoint(&self) -> Result<CheckedTime>;
    fn changed(&self) -> impl Future<Output = ()> + Send;
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceKind {
    Connection,
    Context,
    CryptoControl,
    DecodedRecord,
    Control,
    Packet,
    Output,
}
/// Conservative requested ownership, including simultaneously live backing.
/// These are accounting quotes, not allocator usable size, kernel or RSS bounds.
#[derive(Clone, Copy, Debug)]
pub struct Claim {
    pub kind: ResourceKind,
    pub bytes: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Spending {
    SegmentAdmitted,
    DataAdmitted(u64),
    StreamSent(u64),
    StreamReceived(u64),
    PacketDataReceived(u64),
    PacketDataValidated(u64),
    ChecksumValidated,
    Delivered(u64),
}
/// Same prepayment/monotonic-commit pattern as the NN leaf. The real original
/// account must outlive the future and returned value. Permit Drop frees live
/// ownership only, never refunds recorded spending or recreates an allowance.
/// Generic permit/controller/runtime allocations stay caller-paid. Native
/// controllers and Reader partition qualification remain HD-12/HD-13 work.
pub trait Funding: Sync {
    type Permit: Send;
    fn reserve_connection(&self, claim: Claim, allowance: SegmentAllowance)
    -> Result<Self::Permit>;
    fn reserve(&self, claim: Claim) -> Result<Self::Permit>;
    /// Infallible synchronous retained commit, without yield/allocation/panic.
    fn record(&self, spending: Spending);
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Progress {
    pub admitted_segments: u32,
    pub admitted_data_bytes: u64,
    pub sent_stream_bytes: u64,
    pub received_stream_bytes: u64,
    pub received_packet_data_bytes: u64,
    pub validated_packet_data_bytes: u64,
    pub validated_checksums: u64,
    pub packets: u64,
    pub received_private_records: u64,
    pub completed_acknowledgements: u32,
    pub observed_eofs: u32,
    pub delivered_bytes: u64,
}
/// Successful transport proof only. NN post-range/final fences are still
/// required before publication; no Reader/Job/account-zero receipt is implied.
#[derive(Clone, Copy, Debug)]
pub struct ReadProof {
    pub progress: Progress,
    pub message_key_enctype: i32,
    pub expected_key_bytes: usize,
    pub acceptor_subkey: bool,
    pub requested_flags: u32,
    pub auth_conf: bool,
    pub acknowledged: bool,
    pub eof: bool,
}
/// Exact output retains original payment until its bytes are actually freed.
/// No clone, mutable byte access, raw Vec extraction or Debug exposes an alias.
pub struct SegmentData<P> {
    bytes: Vec<u8>,
    proof: ReadProof,
    _payment: P,
}
impl<P> SegmentData<P> {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn proof(&self) -> ReadProof {
        self.proof
    }
}
