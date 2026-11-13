//! Source-neutral private Host/Format accounting messages (HD-13).
//!
//! Decoding describes a claimed original debit; it never creates payment,
//! source authority, a completion receipt, or an alias-release proof. The
//! native endpoints must independently bind the actual Job, complete retained
//! content witness, readiness and original payment before consuming a message.
//! Reader processes never receive the Host-to-Format endpoint.

use crate::hdfs_reader::Correlation;
use crate::reader_range::{self, FrozenSource};
use sha2::{Digest, Sha256};

const COMMON_BYTES: usize = 4 + 8 + 2 + 2 + 16 + 12 * 32 + 8;
pub const PARTITION_GRANT_BYTES: usize = COMMON_BYTES + 36 + 32 + 3 * 8 + 2 * 2 + 8;
pub const COMPLETION_RECEIPT_BYTES: usize = COMMON_BYTES + 3 * 32 + 8;
pub const ALIAS_RELEASE_BYTES: usize = COMMON_BYTES + 3 * 32 + 8;
pub const WORK_RETIRED_BYTES: usize = COMMON_BYTES + 3 * 32 + 8;
const MAX_ORIGINAL_JOB_BYTES: u64 = 128 * 1024 * 1024;
const GRANT_MAGIC: &[u8; 8] = b"PRRPAR01";
const COMPLETION_MAGIC: &[u8; 8] = b"PRRCMP01";
const RELEASE_MAGIC: &[u8; 8] = b"PRRREL01";
const WORK_MAGIC: &[u8; 8] = b"PRRWRK01";
const VERSION: u16 = 1;
const _: () = assert!(PARTITION_GRANT_BYTES == 528);
const _: () = assert!(COMPLETION_RECEIPT_BYTES == 528);
const _: () = assert!(ALIAS_RELEASE_BYTES == 528);
const _: () = assert!(WORK_RETIRED_BYTES == 528);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Build,
    Correlation,
    Amount,
    Source(reader_range::Error),
}
type Result<T> = std::result::Result<T, Error>;

/// Descriptive fixed grant, sent independently of the 492-byte descriptor
/// grant so the existing pending-right/Job-control bounds remain unchanged.
/// IPC is a simultaneous subdimension of these live shares, not extra credit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FormatPartitionGrant {
    pub source: FrozenSource,
    pub partition_nonce: [u8; 32],
    pub format_bytes: u64,
    pub quarantine_bytes: u64,
    pub ipc_live_bytes: u64,
    pub owned_tasks: u16,
    pub queued_operations: u16,
}
impl FormatPartitionGrant {
    pub fn validate(&self, now_ns: u64) -> Result<()> {
        self.source.validate(now_ns).map_err(Error::Source)?;
        nonzero(&self.partition_nonce)?;
        let combined = self
            .format_bytes
            .checked_add(self.quarantine_bytes)
            .filter(|n| *n <= MAX_ORIGINAL_JOB_BYTES)
            .ok_or(Error::Amount)?;
        if self.format_bytes == 0
            || self.quarantine_bytes == 0
            || self.ipc_live_bytes == 0
            || self.ipc_live_bytes > combined
            || self.owned_tasks > 16
            || self.queued_operations > 8
        {
            return Err(Error::Amount);
        }
        Ok(())
    }
    pub fn encode(&self, bytes: &mut [u8; PARTITION_GRANT_BYTES]) -> Result<()> {
        self.validate(0)?;
        let mut out = Writer::new(bytes);
        out.common(GRANT_MAGIC, &self.source.correlation)?;
        out.put(&self.source.length.to_be_bytes());
        out.put(&self.source.operation_deadline_ns.to_be_bytes());
        out.put(&self.source.generation_deadline_ns.to_be_bytes());
        out.put(&self.source.remaining_range_requests.to_be_bytes());
        out.put(&self.source.remaining_ipc_stream_bytes.to_be_bytes());
        out.put(&self.partition_nonce);
        out.put(&self.format_bytes.to_be_bytes());
        out.put(&self.quarantine_bytes.to_be_bytes());
        out.put(&self.ipc_live_bytes.to_be_bytes());
        out.put(&self.owned_tasks.to_be_bytes());
        out.put(&self.queued_operations.to_be_bytes());
        out.put(&[0; 8]);
        out.finish()
    }
    pub fn decode(bytes: &[u8], now_ns: u64) -> Result<Self> {
        let mut input = Reader::new(bytes, PARTITION_GRANT_BYTES)?;
        let correlation = input.common(GRANT_MAGIC)?;
        let source = FrozenSource {
            correlation,
            length: u64::from_be_bytes(input.take()),
            operation_deadline_ns: u64::from_be_bytes(input.take()),
            generation_deadline_ns: u64::from_be_bytes(input.take()),
            remaining_range_requests: u32::from_be_bytes(input.take()),
            remaining_ipc_stream_bytes: u64::from_be_bytes(input.take()),
        };
        let grant = Self {
            source,
            partition_nonce: input.take(),
            format_bytes: u64::from_be_bytes(input.take()),
            quarantine_bytes: u64::from_be_bytes(input.take()),
            ipc_live_bytes: u64::from_be_bytes(input.take()),
            owned_tasks: u16::from_be_bytes(input.take()),
            queued_operations: u16::from_be_bytes(input.take()),
        };
        input.finish_zero_tail()?;
        grant.validate(now_ns)?;
        Ok(grant)
    }
    /// Exact fixed-frame binding only; not authentication or complete witness
    /// equality. Native consumers must retain the actual original grant owner.
    pub fn digest(&self) -> Result<[u8; 32]> {
        let mut bytes = [0; PARTITION_GRANT_BYTES];
        self.encode(&mut bytes)?;
        Ok(Sha256::digest(bytes).into())
    }
}

/// Only the independent Host endpoint may issue this after actual Reader
/// report validation, exit/reap, local delivery retirement and current-source
/// checks. Success is still not Worker alias release or original account zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostCompletionReceipt {
    pub correlation: Correlation,
    pub partition_nonce: [u8; 32],
    pub partition_digest: [u8; 32],
    pub receipt_nonce: [u8; 32],
    pub failure: Option<reader_range::Failure>,
}
impl HostCompletionReceipt {
    fn matches(&self, original: &FormatPartitionGrant, now_ns: u64) -> Result<()> {
        check_original(
            original,
            &self.correlation,
            &self.partition_nonce,
            &self.partition_digest,
        )?;
        nonzero(&self.receipt_nonce)?;
        if self.receipt_nonce == self.partition_nonce {
            return Err(Error::Correlation);
        }
        // Failure/cleanup messages can arrive after expiry; only success may
        // open the publication fence, under the original unrenewed deadline.
        if self.failure.is_none() {
            original.validate(now_ns)?;
        }
        Ok(())
    }
    pub fn encode(
        &self,
        bytes: &mut [u8; COMPLETION_RECEIPT_BYTES],
        original: &FormatPartitionGrant,
    ) -> Result<()> {
        self.matches(original, 0)?;
        let mut out = Writer::new(bytes);
        out.common(COMPLETION_MAGIC, &self.correlation)?;
        out.put(&self.partition_nonce);
        out.put(&self.partition_digest);
        out.put(&self.receipt_nonce);
        out.put(&self.failure.map_or(0, |value| value as u16).to_be_bytes());
        out.put(&[0; 6]);
        out.finish()
    }
    pub fn decode(bytes: &[u8], original: &FormatPartitionGrant, now_ns: u64) -> Result<Self> {
        let mut input = Reader::new(bytes, COMPLETION_RECEIPT_BYTES)?;
        let receipt = Self {
            correlation: input.common(COMPLETION_MAGIC)?,
            partition_nonce: input.take(),
            partition_digest: input.take(),
            receipt_nonce: input.take(),
            failure: reader_range::Failure::decode(u16::from_be_bytes(input.take()))
                .map_err(|_| Error::Frame)?,
        };
        if input.take::<6>() != [0; 6] || input.position != bytes.len() {
            return Err(Error::Frame);
        }
        receipt.matches(original, now_ns)?;
        Ok(receipt)
    }
}

/// Worker-owned final resource release. The sender is the original paid
/// last-value owner after actual backing destruction, never a JobAck, EOF,
/// terminal snapshot, Reader report or a count supplied by an SDK caller.
/// This message can outlive Job terminal and source expiry; the Host retains a
/// bounded original settlement owner or requires actual Worker epoch exit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderAliasesReleased {
    pub correlation: Correlation,
    pub partition_nonce: [u8; 32],
    pub partition_digest: [u8; 32],
    pub release_nonce: [u8; 32],
}
impl ReaderAliasesReleased {
    fn matches(&self, original: &FormatPartitionGrant) -> Result<()> {
        check_original(
            original,
            &self.correlation,
            &self.partition_nonce,
            &self.partition_digest,
        )?;
        nonzero(&self.release_nonce)?;
        if self.release_nonce == self.partition_nonce {
            return Err(Error::Correlation);
        }
        Ok(())
    }
    pub fn encode(
        &self,
        bytes: &mut [u8; ALIAS_RELEASE_BYTES],
        original: &FormatPartitionGrant,
    ) -> Result<()> {
        self.matches(original)?;
        let mut out = Writer::new(bytes);
        out.common(RELEASE_MAGIC, &self.correlation)?;
        out.put(&self.partition_nonce);
        out.put(&self.partition_digest);
        out.put(&self.release_nonce);
        out.put(&[0; 8]);
        out.finish()
    }
    pub fn decode(bytes: &[u8], original: &FormatPartitionGrant) -> Result<Self> {
        let mut input = Reader::new(bytes, ALIAS_RELEASE_BYTES)?;
        let released = Self {
            correlation: input.common(RELEASE_MAGIC)?,
            partition_nonce: input.take(),
            partition_digest: input.take(),
            release_nonce: input.take(),
        };
        input.finish_zero_tail()?;
        released.matches(original)?;
        Ok(released)
    }
}

/// Actual Format Worker blocking-producer retirement. Only the registered
/// producer's join observer may send this after all work, driver and queue
/// owners have retired. Values and source-witness owners remain independent;
/// this frame never settles their last-alias obligations. Late failure cleanup
/// may send it after the original deadline or Job ACK.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderWorkRetired {
    pub correlation: Correlation,
    pub partition_nonce: [u8; 32],
    pub partition_digest: [u8; 32],
    pub work_nonce: [u8; 32],
}
impl ReaderWorkRetired {
    fn matches(&self, original: &FormatPartitionGrant) -> Result<()> {
        check_original(
            original,
            &self.correlation,
            &self.partition_nonce,
            &self.partition_digest,
        )?;
        nonzero(&self.work_nonce)?;
        if self.work_nonce == self.partition_nonce {
            return Err(Error::Correlation);
        }
        Ok(())
    }
    pub fn encode(
        &self,
        bytes: &mut [u8; WORK_RETIRED_BYTES],
        original: &FormatPartitionGrant,
    ) -> Result<()> {
        self.matches(original)?;
        let mut out = Writer::new(bytes);
        out.common(WORK_MAGIC, &self.correlation)?;
        out.put(&self.partition_nonce);
        out.put(&self.partition_digest);
        out.put(&self.work_nonce);
        out.put(&[0; 8]);
        out.finish()
    }
    pub fn decode(bytes: &[u8], original: &FormatPartitionGrant) -> Result<Self> {
        let mut input = Reader::new(bytes, WORK_RETIRED_BYTES)?;
        let retired = Self {
            correlation: input.common(WORK_MAGIC)?,
            partition_nonce: input.take(),
            partition_digest: input.take(),
            work_nonce: input.take(),
        };
        input.finish_zero_tail()?;
        retired.matches(original)?;
        Ok(retired)
    }
}

fn nonzero(value: &[u8; 32]) -> Result<()> {
    if *value == [0; 32] {
        Err(Error::Correlation)
    } else {
        Ok(())
    }
}
fn check_original(
    original: &FormatPartitionGrant,
    correlation: &Correlation,
    nonce: &[u8; 32],
    digest: &[u8; 32],
) -> Result<()> {
    original.validate(0)?;
    if correlation != &original.source.correlation
        || nonce != &original.partition_nonce
        || *digest != original.digest()?
    {
        return Err(Error::Correlation);
    }
    Ok(())
}

struct Writer<'a> {
    bytes: &'a mut [u8],
    position: usize,
}
impl<'a> Writer<'a> {
    fn new(bytes: &'a mut [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    fn put(&mut self, value: &[u8]) {
        let end = self.position + value.len();
        self.bytes[self.position..end].copy_from_slice(value);
        self.position = end;
    }
    fn common(&mut self, magic: &[u8; 8], correlation: &Correlation) -> Result<()> {
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        self.put(&((self.bytes.len() - 4) as u32).to_be_bytes());
        self.put(magic);
        self.put(&VERSION.to_be_bytes());
        self.put(&[0; 2]);
        self.put(crate::BUILD_ID.as_bytes());
        for member in reader_range::correlation_members(correlation) {
            self.put(member);
        }
        self.put(&correlation.connection_revision.to_be_bytes());
        Ok(())
    }
    fn finish(self) -> Result<()> {
        if self.position == self.bytes.len() {
            Ok(())
        } else {
            Err(Error::Frame)
        }
    }
}
struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}
impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], expected: usize) -> Result<Self> {
        if bytes.len() != expected {
            return Err(Error::Frame);
        }
        Ok(Self { bytes, position: 0 })
    }
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let mut value = [0; N];
        value.copy_from_slice(&self.bytes[self.position..self.position + N]);
        self.position += N;
        value
    }
    fn common(&mut self, magic: &[u8; 8]) -> Result<Correlation> {
        if u32::from_be_bytes(self.take()) as usize != self.bytes.len() - 4
            || &self.take::<8>() != magic
            || u16::from_be_bytes(self.take()) != VERSION
            || self.take::<2>() != [0; 2]
        {
            return Err(Error::Frame);
        }
        if self.take::<16>().as_slice() != crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        Ok(Correlation {
            launch_nonce: self.take(),
            reader_epoch: self.take(),
            format_worker_epoch: self.take(),
            format_worker_readiness: self.take(),
            job: self.take(),
            connection: self.take(),
            binding: self.take(),
            source: self.take(),
            source_readiness: self.take(),
            witness_fingerprint: self.take(),
            credential_generation: self.take(),
            funding_partition: self.take(),
            connection_revision: u64::from_be_bytes(self.take()),
        })
    }
    fn finish_zero_tail(&mut self) -> Result<()> {
        if self.take::<8>() != [0; 8] || self.position != self.bytes.len() {
            Err(Error::Frame)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
