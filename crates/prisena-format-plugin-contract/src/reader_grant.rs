//! Fixed native per-Job Reader range grant, never a retained source authority.
//!
//! This is descriptive wire data, not source/funding admission. The authenticated
//! Job control owner must compare the complete original FrozenSource, independently
//! bind the actual Worker Job, consume its physical ticket once, and retain real
//! payment until descriptor close. A later Job needs a new grant and Reader;
//! neither this grant nor its FD replaces a retained Session's original witness.

use sha2::{Digest, Sha256};

use crate::grpc::{DESCRIPTOR_TICKET_BYTES, valid_descriptor_ticket, valid_wire_id};
use crate::hdfs_reader::Correlation;
use crate::reader_range::{self, FrozenSource};

pub const PROTOCOL_VERSION: u16 = 1;
/// Includes the length prefix, exact build, all startup correlation and ticket.
pub const GRANT_BYTES: usize = 492;
pub const MAX_PENDING_DESCRIPTOR_BYTES: usize = 1024;
const MAGIC: &[u8; 8] = b"PRRGRNT1";
const _: () = assert!(GRANT_BYTES <= MAX_PENDING_DESCRIPTOR_BYTES);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Version,
    Build,
    Ticket,
    Identity,
    Source(reader_range::Error),
}

/// Domain separation for native IDs which already exist outside the grant.
/// This fingerprints an actual ID; passing a claimed frame member as the ID
/// would be only a self-echo and does not perform the required Job association.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeIdentity {
    Job,
    FormatWorkerEpoch,
    RetainedSource,
    Connection,
    CredentialBinding,
}

pub fn native_identity_fingerprint(kind: NativeIdentity, actual: &str) -> Result<[u8; 32], Error> {
    if !valid_wire_id(actual, 128) {
        return Err(Error::Identity);
    }
    let mut digest = Sha256::new();
    digest.update(b"prisena-reader-range-native-identity-v1\0");
    digest.update([match kind {
        NativeIdentity::Job => 1,
        NativeIdentity::FormatWorkerEpoch => 2,
        NativeIdentity::RetainedSource => 3,
        NativeIdentity::Connection => 4,
        NativeIdentity::CredentialBinding => 5,
    }]);
    digest.update((actual.len() as u16).to_be_bytes());
    digest.update(actual.as_bytes());
    Ok(digest.finalize().into())
}

/// Fixed exact ticket bytes. No heap, path or fallback descriptor lookup.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct DescriptorTicket([u8; DESCRIPTOR_TICKET_BYTES]);
impl DescriptorTicket {
    pub fn parse(ticket: &str) -> Result<Self, Error> {
        if !valid_descriptor_ticket(ticket) {
            return Err(Error::Ticket);
        }
        let mut bytes = [0; DESCRIPTOR_TICKET_BYTES];
        bytes.copy_from_slice(ticket.as_bytes());
        Ok(Self(bytes))
    }
    pub fn as_bytes(&self) -> &[u8; DESCRIPTOR_TICKET_BYTES] {
        &self.0
    }
}
impl std::fmt::Debug for DescriptorTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DescriptorTicket([REDACTED])")
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Grant {
    pub source: FrozenSource,
    pub ticket: DescriptorTicket,
}
impl std::fmt::Debug for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReaderRangeGrant([REDACTED])")
    }
}
impl Grant {
    /// Original caller-paid fixed storage; no allocation or transport occurs.
    pub fn encode(&self, frame: &mut [u8; GRANT_BYTES]) -> Result<(), Error> {
        self.source.validate(0).map_err(Error::Source)?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        let mut output = Writer {
            bytes: frame,
            position: 0,
        };
        output.put(&((GRANT_BYTES - 4) as u32).to_be_bytes());
        output.put(MAGIC);
        output.put(&PROTOCOL_VERSION.to_be_bytes());
        output.put(&[0; 2]);
        output.put(crate::BUILD_ID.as_bytes());
        for member in reader_range::correlation_members(&self.source.correlation) {
            output.put(member);
        }
        output.put(&self.source.correlation.connection_revision.to_be_bytes());
        output.put(&self.source.length.to_be_bytes());
        output.put(&self.source.operation_deadline_ns.to_be_bytes());
        output.put(&self.source.generation_deadline_ns.to_be_bytes());
        output.put(&self.source.remaining_range_requests.to_be_bytes());
        output.put(&self.source.remaining_ipc_stream_bytes.to_be_bytes());
        output.put(self.ticket.as_bytes());
        Ok(())
    }

    /// Exact extent/prefix before any field read or allocation. All original
    /// startup members remain present, including both readiness identities,
    /// Binding/Revision, Generation, funding partition and witness fingerprint.
    pub fn decode(frame: &[u8], now_ns: u64) -> Result<Self, Error> {
        let bytes: &[u8; GRANT_BYTES] = frame.try_into().map_err(|_| Error::Frame)?;
        let mut input = Reader { bytes, position: 0 };
        if u32::from_be_bytes(input.take()) as usize != GRANT_BYTES - 4
            || &input.take::<8>() != MAGIC
        {
            return Err(Error::Frame);
        }
        if u16::from_be_bytes(input.take()) != PROTOCOL_VERSION {
            return Err(Error::Version);
        }
        if input.take::<2>() != [0; 2] {
            return Err(Error::Frame);
        }
        if input.take::<16>().as_slice() != crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let correlation = Correlation {
            launch_nonce: input.take(),
            reader_epoch: input.take(),
            format_worker_epoch: input.take(),
            format_worker_readiness: input.take(),
            job: input.take(),
            connection: input.take(),
            binding: input.take(),
            source: input.take(),
            source_readiness: input.take(),
            witness_fingerprint: input.take(),
            credential_generation: input.take(),
            funding_partition: input.take(),
            connection_revision: u64::from_be_bytes(input.take()),
        };
        let source = FrozenSource {
            correlation,
            length: u64::from_be_bytes(input.take()),
            operation_deadline_ns: u64::from_be_bytes(input.take()),
            generation_deadline_ns: u64::from_be_bytes(input.take()),
            remaining_range_requests: u32::from_be_bytes(input.take()),
            remaining_ipc_stream_bytes: u64::from_be_bytes(input.take()),
        };
        source.validate(now_ns).map_err(Error::Source)?;
        let ticket_bytes = input.take::<DESCRIPTOR_TICKET_BYTES>();
        let ticket = DescriptorTicket::parse(
            std::str::from_utf8(&ticket_bytes).map_err(|_| Error::Ticket)?,
        )?;
        Ok(Self { source, ticket })
    }

    /// Independent original Job association before any adapter receives the
    /// descriptor. All arguments come from the actual runtime Job record, never
    /// from the declared grant or a renderer. Full original source, current
    /// readiness, authority and funding still require the native installed gate.
    pub fn verify_actual_job(
        &self,
        job: &str,
        worker_epoch: &str,
        retained_source: &str,
    ) -> Result<(), Error> {
        let correlation = &self.source.correlation;
        if correlation.job != native_identity_fingerprint(NativeIdentity::Job, job)?
            || correlation.format_worker_epoch
                != native_identity_fingerprint(NativeIdentity::FormatWorkerEpoch, worker_epoch)?
            || correlation.source
                != native_identity_fingerprint(NativeIdentity::RetainedSource, retained_source)?
        {
            return Err(Error::Identity);
        }
        Ok(())
    }
}

struct Reader<'a> {
    bytes: &'a [u8; GRANT_BYTES],
    position: usize,
}
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let mut value = [0; N];
        value.copy_from_slice(&self.bytes[self.position..self.position + N]);
        self.position += N;
        value
    }
}
struct Writer<'a> {
    bytes: &'a mut [u8; GRANT_BYTES],
    position: usize,
}
impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) {
        self.bytes[self.position..self.position + bytes.len()].copy_from_slice(bytes);
        self.position += bytes.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_native_grant_keeps_complete_source_and_independent_job_identity() {
        let correlation = Correlation {
            launch_nonce: [1; 32],
            reader_epoch: [2; 32],
            format_worker_epoch: native_identity_fingerprint(
                NativeIdentity::FormatWorkerEpoch,
                "epoch-1",
            )
            .unwrap(),
            format_worker_readiness: [4; 32],
            job: native_identity_fingerprint(NativeIdentity::Job, "job-1").unwrap(),
            connection: [6; 32],
            binding: [7; 32],
            source: native_identity_fingerprint(NativeIdentity::RetainedSource, "source-1")
                .unwrap(),
            source_readiness: [9; 32],
            witness_fingerprint: [10; 32],
            credential_generation: [11; 32],
            funding_partition: [12; 32],
            connection_revision: 1,
        };
        let grant = Grant {
            source: FrozenSource {
                correlation,
                length: 8192,
                operation_deadline_ns: 20_000,
                generation_deadline_ns: 30_000,
                remaining_range_requests: 8,
                remaining_ipc_stream_bytes: 1_000_000,
            },
            ticket: DescriptorTicket::parse("0123456789abcdef0123456789abcdef").unwrap(),
        };
        let mut frame = [0; GRANT_BYTES];
        grant.encode(&mut frame).unwrap();
        let actual = Grant::decode(&frame, 1).unwrap();
        assert_eq!(actual, grant);
        actual
            .verify_actual_job("job-1", "epoch-1", "source-1")
            .unwrap();
        assert_eq!(frame.len(), 492);
        assert_eq!(format!("{actual:?}"), "ReaderRangeGrant([REDACTED])");
    }
    #[test]
    fn widest_native_supply_keeps_the_complete_pending_descriptor_bound() {
        use crate::grpc_wire::{
            CallContext, JobReference, JobRequest, SupplyReaderRangeRequest, job_request,
        };
        let request = JobRequest {
            request: u64::MAX,
            body: Some(job_request::Body::ReaderRange(SupplyReaderRangeRequest {
                context: Some(CallContext {
                    worker_epoch: Some("e".repeat(128)),
                    connection_epoch: u64::MAX,
                }),
                job: Some(JobReference {
                    job_id: Some("j".repeat(128)),
                }),
                descriptor_ticket: Some("a".repeat(DESCRIPTOR_TICKET_BYTES)),
                grant_frame: vec![0; GRANT_BYTES],
                readiness_nonce: vec![1; 32],
            })),
        };
        assert!(crate::grpc::encoded_message_bytes(&request) <= MAX_PENDING_DESCRIPTOR_BYTES);
        assert!(format!("{request:?}").contains("SupplyReaderRangeRequest([REDACTED])"));
    }
}
