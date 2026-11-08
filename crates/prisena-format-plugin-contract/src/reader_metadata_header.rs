//! Borrowed authoritative metadata-input header (ADR-0256). This codec is data,
//! never Source, original payment, native admission or future Job authority.
use crate::grpc::valid_wire_id;

pub const MAX_HEADER_BYTES: usize = 16 * 1024;
pub const MAX_INPUT_BYTES: usize = crate::hdfs_source_metadata::MAX_METADATA_BYTES;
pub const PREFIX_BYTES: usize = 40;
const MAGIC: &[u8; 8] = b"PRRMD001";
const FIXED_BYTES: usize = PREFIX_BYTES + 7 * 32 + 13 * 8 + 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Build,
    Identity,
    Nonce,
    Capacity,
    Profile,
    Operation,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ReadingOperation {
    Open = 1,
    Preview = 2,
    Query = 3,
    Detail = 4,
    /// ADR0276 funding-only metadata preparation; never a Reader operation.
    FinancialPrepare = 5,
}

#[derive(Debug, Eq, PartialEq)]
pub struct SourceHeaderSpec<'a> {
    pub source_reference: &'a str,
    pub connection_revision: &'a str,
    pub connection_id: &'a str,
    pub credential_binding_id: &'a str,
    pub worker_epoch: &'a str,
    pub source_correlation_epoch: u64,
    pub source_readiness: [u8; 32],
    pub release_nonce: [u8; 32],
    pub initial_source_pregrant_nonce: [u8; 32],
    pub metadata_profile_digest: [u8; 32],
    pub witness_fingerprint: [u8; 32],
    pub display_name: &'a str,
    pub display_path: &'a str,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionRequirements {
    pub profile_digest: [u8; 32],
    pub planning_bytes: u64,
    pub working_bytes: u64,
    pub quarantine_bytes: u64,
    pub control_bytes: u64,
    pub control_ipc_bytes: u64,
    pub output_ipc_bytes: u64,
}
#[derive(Debug, Eq, PartialEq)]
pub struct OperationHeaderSpec<'a> {
    pub window_id: &'a str,
    pub operation_key: &'a str,
    pub operation: ReadingOperation,
    pub operation_pregrant_nonce: [u8; 32],
    pub absolute_deadline_ns: u64,
    /// Descriptors of actual original native reservations; never new credit.
    pub witness_predebited_bytes: u64,
    pub import_control_predebited_bytes: u64,
    /// Independent original bootstrap VALUES/control-retention live and IPC.
    pub bootstrap_values_predebited_bytes: u64,
    pub bootstrap_ipc_predebited_bytes: u64,
    pub execution: ExecutionRequirements,
}
#[derive(Debug, Eq, PartialEq)]
pub struct HeaderSpec<'a> {
    pub source: SourceHeaderSpec<'a>,
    pub operation: OperationHeaderSpec<'a>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeaderPrefix {
    header_bytes: usize,
    witness_bytes: usize,
    whole_input_bytes: usize,
}
impl HeaderPrefix {
    pub fn decode(prefix: &[u8], actual_fd_bytes: u64) -> Result<Self, Error> {
        if prefix.len() != PREFIX_BYTES
            || &prefix[..8] != MAGIC
            || prefix[8..10] != 1u16.to_be_bytes()
            || prefix[10..12] != [0; 2]
        {
            return Err(Error::Frame);
        }
        if prefix[12..28] != *crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let u32at = |at| -> Result<u32, Error> {
            Ok(u32::from_be_bytes(
                prefix[at..at + 4].try_into().map_err(|_| Error::Frame)?,
            ))
        };
        let header_bytes = u32at(28)? as usize;
        let whole_input_bytes = u32at(32)? as usize;
        let witness_bytes = u32at(36)? as usize;
        if !(FIXED_BYTES..=MAX_HEADER_BYTES).contains(&header_bytes)
            || witness_bytes == 0
            || whole_input_bytes > MAX_INPUT_BYTES
            || header_bytes.checked_add(witness_bytes) != Some(whole_input_bytes)
            || actual_fd_bytes != whole_input_bytes as u64
        {
            return Err(Error::Capacity);
        }
        Ok(Self {
            header_bytes,
            witness_bytes,
            whole_input_bytes,
        })
    }
    pub fn header_bytes(self) -> usize {
        self.header_bytes
    }
    pub fn witness_bytes(self) -> usize {
        self.witness_bytes
    }
    pub fn whole_input_bytes(self) -> usize {
        self.whole_input_bytes
    }
}
impl HeaderSpec<'_> {
    fn strings(&self) -> [&str; 9] {
        [
            self.source.source_reference,
            self.source.connection_revision,
            self.source.connection_id,
            self.source.credential_binding_id,
            self.source.worker_epoch,
            self.operation.window_id,
            self.operation.operation_key,
            self.source.display_name,
            self.source.display_path,
        ]
    }
    fn validate(&self) -> Result<(), Error> {
        if self.strings()[..7]
            .iter()
            .any(|v| !valid_wire_id(v, crate::MAX_ID_BYTES))
        {
            return Err(Error::Identity);
        }
        for (text, max) in [
            (self.source.display_name, crate::MAX_SOURCE_PATH_BYTES),
            (self.source.display_path, 2 * crate::MAX_SOURCE_PATH_BYTES),
        ] {
            if text.is_empty() || text.len() > max || text.contains('\0') {
                return Err(Error::Identity);
            }
        }
        let nonces = [
            self.source.source_readiness,
            self.source.release_nonce,
            self.source.initial_source_pregrant_nonce,
            self.source.metadata_profile_digest,
            self.source.witness_fingerprint,
            self.operation.operation_pregrant_nonce,
        ];
        if nonces.contains(&[0; 32]) {
            return Err(Error::Nonce);
        }
        if self.source.source_correlation_epoch == 0 || self.operation.absolute_deadline_ns == 0 {
            return Err(Error::Identity);
        }
        let e = self.operation.execution;
        if self.operation.operation == ReadingOperation::FinancialPrepare {
            if e.profile_digest != [0; 32]
                || [
                    e.planning_bytes,
                    e.working_bytes,
                    e.quarantine_bytes,
                    e.control_bytes,
                    e.control_ipc_bytes,
                    e.output_ipc_bytes,
                ]
                .iter()
                .any(|n| *n != 0)
            {
                return Err(Error::Profile);
            }
            if self.operation.witness_predebited_bytes == 0
                || self.operation.import_control_predebited_bytes == 0
                || self.operation.bootstrap_values_predebited_bytes == 0
                || self.operation.bootstrap_ipc_predebited_bytes == 0
            {
                return Err(Error::Capacity);
            }
            if self.operation.witness_predebited_bytes
                > crate::reader_open_requirements::WITNESS_BYTE_LIMIT as u64
                || self.operation.import_control_predebited_bytes
                    > crate::reader_open_requirements::OPERATION_BYTE_LIMIT as u64
            {
                return Err(Error::Capacity);
            }
            crate::reader_open_requirements::BootstrapRequirements {
                live_bytes: usize::try_from(self.operation.bootstrap_values_predebited_bytes)
                    .map_err(|_| Error::Capacity)?,
                ipc_bytes: usize::try_from(self.operation.bootstrap_ipc_predebited_bytes)
                    .map_err(|_| Error::Capacity)?,
            }
            .validate()
            .map_err(|_| Error::Capacity)?;
            return Ok(()); // data syntax only; independent exact source/caller/payment separate
        }
        if e.profile_digest == [0; 32] {
            return Err(Error::Nonce);
        }
        let total = e
            .planning_bytes
            .checked_add(e.working_bytes)
            .and_then(|n| n.checked_add(e.quarantine_bytes))
            .and_then(|n| n.checked_add(e.control_bytes))
            .and_then(|n| n.checked_add(self.operation.bootstrap_values_predebited_bytes));
        if e.planning_bytes == 0
            || e.working_bytes == 0
            || e.quarantine_bytes == 0
            || e.control_bytes == 0
            || e.control_ipc_bytes < crate::reader_range::HEADER_BYTES as u64
            || e.control_ipc_bytes > e.control_bytes
            || e.output_ipc_bytes == 0
            || e.control_ipc_bytes
                .checked_add(e.quarantine_bytes)
                .and_then(|n| n.checked_add(e.output_ipc_bytes))
                .and_then(|n| n.checked_add(self.operation.bootstrap_ipc_predebited_bytes))
                .is_none_or(|n| n > crate::reader_open_requirements::OPERATION_BYTE_LIMIT as u64)
            || total
                .is_none_or(|n| n > crate::reader_open_requirements::OPERATION_BYTE_LIMIT as u64)
        {
            return Err(Error::Profile);
        }
        if self.operation.witness_predebited_bytes == 0
            || self.operation.witness_predebited_bytes
                > crate::reader_open_requirements::WITNESS_BYTE_LIMIT as u64
            || self.operation.import_control_predebited_bytes == 0
            || self.operation.import_control_predebited_bytes
                > crate::reader_open_requirements::OPERATION_BYTE_LIMIT as u64
        {
            return Err(Error::Capacity);
        }
        crate::reader_open_requirements::BootstrapRequirements {
            live_bytes: usize::try_from(self.operation.bootstrap_values_predebited_bytes)
                .map_err(|_| Error::Capacity)?,
            ipc_bytes: usize::try_from(self.operation.bootstrap_ipc_predebited_bytes)
                .map_err(|_| Error::Capacity)?,
        }
        .validate()
        .map_err(|_| Error::Capacity)?;
        Ok(())
    }
    pub fn encoded_header_len(&self) -> Result<usize, Error> {
        self.validate()?;
        self.strings()
            .into_iter()
            .try_fold(FIXED_BYTES, |n, v| n.checked_add(2 + v.len()))
            .filter(|n| *n <= MAX_HEADER_BYTES)
            .ok_or(Error::Capacity)
    }
    pub fn whole_input_len(&self, witness_bytes: usize) -> Result<usize, Error> {
        if witness_bytes == 0 || self.operation.witness_predebited_bytes < witness_bytes as u64 {
            return Err(Error::Capacity);
        }
        self.encoded_header_len()?
            .checked_add(witness_bytes)
            .filter(|n| *n <= MAX_INPUT_BYTES)
            .ok_or(Error::Capacity)
    }
    /// Caller prepays this exact header extent and seals [header, SAME witness]
    /// as two segments of ONE existing descriptor, with no combined Vec.
    pub fn encode_header(&self, output: &mut [u8], witness_bytes: usize) -> Result<(), Error> {
        let header = self.encoded_header_len()?;
        let whole = self.whole_input_len(witness_bytes)?;
        if output.len() != header || crate::BUILD_ID.len() != 16 {
            return Err(Error::Capacity);
        }
        let mut w = Writer {
            bytes: output,
            at: 0,
        };
        w.put(MAGIC)?;
        w.put(&1u16.to_be_bytes())?;
        w.put(&[0; 2])?;
        w.put(crate::BUILD_ID.as_bytes())?;
        for n in [header, whole, witness_bytes] {
            w.put(&(n as u32).to_be_bytes())?;
        }
        for bytes in [
            self.source.source_readiness,
            self.source.release_nonce,
            self.source.initial_source_pregrant_nonce,
            self.source.metadata_profile_digest,
            self.source.witness_fingerprint,
            self.operation.operation_pregrant_nonce,
            self.operation.execution.profile_digest,
        ] {
            w.put(&bytes)?;
        }
        let e = self.operation.execution;
        for n in [
            self.source.source_correlation_epoch,
            self.operation.absolute_deadline_ns,
            self.operation.witness_predebited_bytes,
            self.operation.import_control_predebited_bytes,
            self.operation.bootstrap_values_predebited_bytes,
            self.operation.bootstrap_ipc_predebited_bytes,
            e.planning_bytes,
            e.working_bytes,
            e.quarantine_bytes,
            e.control_bytes,
            e.control_ipc_bytes,
            e.output_ipc_bytes,
            0,
        ] {
            w.put(&n.to_be_bytes())?;
        }
        w.put(&[self.operation.operation as u8, 0, 0, 0])?;
        for s in self.strings() {
            w.put(&(s.len() as u16).to_be_bytes())?;
            w.put(s.as_bytes())?;
        }
        if w.at != header {
            return Err(Error::Frame);
        }
        Ok(())
    }
}
pub struct HeaderView<'a> {
    spec: HeaderSpec<'a>,
    prefix: HeaderPrefix,
}
impl<'a> HeaderView<'a> {
    pub fn decode_header(header: &'a [u8], actual_fd_bytes: u64) -> Result<Self, Error> {
        let prefix = HeaderPrefix::decode(
            header.get(..PREFIX_BYTES).ok_or(Error::Frame)?,
            actual_fd_bytes,
        )?;
        if header.len() != prefix.header_bytes {
            return Err(Error::Frame);
        }
        let mut r = Reader {
            bytes: header,
            at: PREFIX_BYTES,
        };
        let source_readiness = r.array()?;
        let release_nonce = r.array()?;
        let initial_source_pregrant_nonce = r.array()?;
        let metadata_profile_digest = r.array()?;
        let witness_fingerprint = r.array()?;
        let operation_pregrant_nonce = r.array()?;
        let profile_digest = r.array()?;
        let source_correlation_epoch = r.u64()?;
        let absolute_deadline_ns = r.u64()?;
        let witness_predebited_bytes = r.u64()?;
        let import_control_predebited_bytes = r.u64()?;
        let bootstrap_values_predebited_bytes = r.u64()?;
        let bootstrap_ipc_predebited_bytes = r.u64()?;
        let execution = ExecutionRequirements {
            profile_digest,
            planning_bytes: r.u64()?,
            working_bytes: r.u64()?,
            quarantine_bytes: r.u64()?,
            control_bytes: r.u64()?,
            control_ipc_bytes: r.u64()?,
            output_ipc_bytes: r.u64()?,
        };
        if r.u64()? != 0 {
            return Err(Error::Frame);
        }
        let operation = match r.take(4)? {
            [1, 0, 0, 0] => ReadingOperation::Open,
            [2, 0, 0, 0] => ReadingOperation::Preview,
            [3, 0, 0, 0] => ReadingOperation::Query,
            [4, 0, 0, 0] => ReadingOperation::Detail,
            [5, 0, 0, 0] => ReadingOperation::FinancialPrepare,
            _ => return Err(Error::Operation),
        };
        let spec = HeaderSpec {
            source: SourceHeaderSpec {
                source_reference: r.text()?,
                connection_revision: r.text()?,
                connection_id: r.text()?,
                credential_binding_id: r.text()?,
                worker_epoch: r.text()?,
                source_correlation_epoch,
                source_readiness,
                release_nonce,
                initial_source_pregrant_nonce,
                metadata_profile_digest,
                witness_fingerprint,
                display_name: "",
                display_path: "",
            },
            operation: OperationHeaderSpec {
                window_id: r.text()?,
                operation_key: r.text()?,
                operation,
                operation_pregrant_nonce,
                absolute_deadline_ns,
                witness_predebited_bytes,
                import_control_predebited_bytes,
                bootstrap_values_predebited_bytes,
                bootstrap_ipc_predebited_bytes,
                execution,
            },
        };
        let mut spec = spec;
        spec.source.display_name = r.text()?;
        spec.source.display_path = r.text()?;
        if r.at != header.len()
            || spec.encoded_header_len()? != header.len()
            || spec.whole_input_len(prefix.witness_bytes)? != prefix.whole_input_bytes
        {
            return Err(Error::Frame);
        }
        Ok(Self { spec, prefix })
    }
    pub fn spec(&self) -> &HeaderSpec<'a> {
        &self.spec
    }
    pub fn prefix(&self) -> HeaderPrefix {
        self.prefix
    }
}
struct Writer<'a> {
    bytes: &'a mut [u8],
    at: usize,
}
impl Writer<'_> {
    fn put(&mut self, value: &[u8]) -> Result<(), Error> {
        let end = self.at.checked_add(value.len()).ok_or(Error::Frame)?;
        self.bytes
            .get_mut(self.at..end)
            .ok_or(Error::Frame)?
            .copy_from_slice(value);
        self.at = end;
        Ok(())
    }
}
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.at.checked_add(n).ok_or(Error::Frame)?;
        let value = self.bytes.get(self.at..end).ok_or(Error::Frame)?;
        self.at = end;
        Ok(value)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Frame)
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_be_bytes(self.array()?))
    }
    fn text(&mut self) -> Result<&'a str, Error> {
        let len = u16::from_be_bytes(self.array()?) as usize;
        std::str::from_utf8(self.take(len)?).map_err(|_| Error::Identity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec() -> HeaderSpec<'static> {
        HeaderSpec {
            source: SourceHeaderSpec {
                source_reference: "source-original",
                connection_revision: "opaque-original-revision",
                connection_id: "connection-original",
                credential_binding_id: "binding-original",
                worker_epoch: "format-epoch-original",
                source_correlation_epoch: 17,
                source_readiness: [1; 32],
                release_nonce: [2; 32],
                initial_source_pregrant_nonce: [3; 32],
                metadata_profile_digest: [4; 32],
                witness_fingerprint: [5; 32],
                display_name: "original.parquet",
                display_path: "/original.parquet",
            },
            operation: OperationHeaderSpec {
                window_id: "window-original",
                operation_key: "parquet.open",
                operation: ReadingOperation::Open,
                operation_pregrant_nonce: [6; 32],
                absolute_deadline_ns: 91,
                witness_predebited_bytes: 32768,
                import_control_predebited_bytes: 16384,
                bootstrap_values_predebited_bytes: 32 * 1024,
                bootstrap_ipc_predebited_bytes: 16 * 1024,
                execution: ExecutionRequirements {
                    profile_digest: [7; 32],
                    planning_bytes: 1024,
                    working_bytes: 2048,
                    quarantine_bytes: 1024,
                    control_bytes: 4096,
                    control_ipc_bytes: 512,
                    output_ipc_bytes: 256,
                },
            },
        }
    }
    #[test]
    fn exact_header_borrows_original_fields_and_preserves_distinct_operation_nonce() {
        let original = spec();
        let len = original.encoded_header_len().unwrap();
        let whole = original.whole_input_len(64).unwrap();
        let mut header = vec![0; len];
        original.encode_header(&mut header, 64).unwrap();
        let decoded = HeaderView::decode_header(&header, whole as u64).unwrap();
        assert_eq!(
            decoded.spec().source.connection_revision,
            "opaque-original-revision"
        );
        assert_eq!(decoded.spec().source.initial_source_pregrant_nonce, [3; 32]);
        assert_eq!(decoded.spec().operation.operation_pregrant_nonce, [6; 32]);
        assert_eq!(
            decoded.spec().operation.execution,
            original.operation.execution
        );
        assert_eq!(decoded.prefix().witness_bytes(), 64);
        let ptr = decoded.spec().source.source_reference.as_ptr() as usize;
        assert!((header.as_ptr() as usize..header.as_ptr() as usize + header.len()).contains(&ptr));
    }
    #[test]
    fn whole_input_cap_includes_header_and_rejects_old_witness_only_extent() {
        let mut original = spec();
        original.operation.witness_predebited_bytes = MAX_INPUT_BYTES as u64;
        let header = original.encoded_header_len().unwrap();
        assert_eq!(
            original.whole_input_len(MAX_INPUT_BYTES - header).unwrap(),
            MAX_INPUT_BYTES
        );
        assert_eq!(
            original.whole_input_len(MAX_INPUT_BYTES - header + 1),
            Err(Error::Capacity)
        );
        let mut bytes = vec![0; header];
        original.encode_header(&mut bytes, 64).unwrap();
        assert!(HeaderView::decode_header(&bytes, 64).is_err());
        assert!(HeaderView::decode_header(&bytes, (header + 64 + 1) as u64).is_err());
    }
    #[test]
    fn unsupported_build_reserved_fields_and_trailing_bytes_refuse() {
        let original = spec();
        let mut bytes = vec![0; original.encoded_header_len().unwrap()];
        original.encode_header(&mut bytes, 64).unwrap();
        let whole = (bytes.len() + 64) as u64;
        bytes[12] ^= 1;
        assert!(matches!(
            HeaderView::decode_header(&bytes, whole),
            Err(Error::Build)
        ));
        bytes[12] ^= 1;
        bytes[10] = 1;
        assert!(matches!(
            HeaderView::decode_header(&bytes, whole),
            Err(Error::Frame)
        ));
        bytes[10] = 0;
        bytes.push(0);
        assert!(matches!(
            HeaderView::decode_header(&bytes, whole),
            Err(Error::Frame)
        ));
    }
    #[test]
    fn zero_nonce_or_unpriced_profile_refuses_before_writing_caller_extent() {
        let mut original = spec();
        let len = original.encoded_header_len().unwrap();
        let mut bytes = vec![0x55; len];
        original.operation.operation_pregrant_nonce = [0; 32];
        assert_eq!(original.encode_header(&mut bytes, 64), Err(Error::Nonce));
        assert!(bytes.iter().all(|b| *b == 0x55));
        original.operation.operation_pregrant_nonce = [6; 32];
        original.operation.execution.control_ipc_bytes = 0;
        assert_eq!(original.encode_header(&mut bytes, 64), Err(Error::Profile));
        assert!(bytes.iter().all(|b| *b == 0x55));
    }
    #[test]
    fn bootstrap_descriptors_are_explicit_nonzero_and_inside_unchanged_original_caps() {
        for case in 0..5 {
            let mut value = spec();
            match case {
                0 => value.operation.bootstrap_values_predebited_bytes = 0,
                1 => value.operation.bootstrap_ipc_predebited_bytes = 0,
                2 => {
                    value.operation.bootstrap_ipc_predebited_bytes =
                        value.operation.bootstrap_values_predebited_bytes + 1
                }
                3 => {
                    value.operation.bootstrap_values_predebited_bytes =
                        crate::reader_open_requirements::OPERATION_BYTE_LIMIT as u64
                }
                _ => value.operation.bootstrap_ipc_predebited_bytes = u64::MAX,
            }
            let mut untouched = [0x55; 1024];
            assert!(value.encode_header(&mut untouched, 64).is_err());
            assert_eq!(untouched, [0x55; 1024]);
        }
    }
}
