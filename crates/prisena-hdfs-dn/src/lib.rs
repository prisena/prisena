//! Bounded stock Hadoop DataNode reads.

mod checksum;
mod packet;
mod proto;
#[cfg(feature = "kerberos")]
mod sasl;
mod transport;

pub use prisena_hdfs_nn::{DataNodeProtection, Failure, LimitReason, Result};
pub use transport::read_range;
#[cfg(feature = "kerberos")]
pub use transport::{read_stock_range, read_token_range};

pub const MAX_RANGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PACKET_HEADER_BYTES: usize = 256;
pub const MAX_PACKET_BODY_BYTES: usize = 256 * 1024;
/// Transfer headroom held alongside a range's output by Storage Access.
pub const RANGE_TRANSFER_BYTES: u32 = (MAX_PACKET_BODY_BYTES
    + proto::MAX_MESSAGE_BYTES
    + MAX_PACKET_HEADER_BYTES
    + 6
    + PROTECTED_RECORD_BYTES) as u32;
#[cfg(feature = "kerberos")]
const PROTECTED_RECORD_BYTES: usize = 2 * sasl::MAX_RECORD_BYTES + 4;
#[cfg(not(feature = "kerberos"))]
const PROTECTED_RECORD_BYTES: usize = 0;
pub const MIN_CHECKSUM_STRIDE: usize = 512;
pub const MAX_CHECKSUM_STRIDE: usize = 65_536;

#[derive(Clone, Copy)]
pub(crate) struct Block<'a> {
    pub pool: &'a str,
    pub id: u64,
    pub generation: u64,
    pub length: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct BlockToken<'a> {
    pub identifier: &'a [u8],
    pub password: &'a [u8],
    pub kind: &'a str,
    pub service: &'a str,
}

/// The portion of a File range that lies within one original block.
#[derive(Clone, Copy)]
pub(crate) struct Segment<'a> {
    pub block: Block<'a>,
    pub token: BlockToken<'a>,
    pub offset: u64,
    pub length: u64,
}
