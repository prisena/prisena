//! Metadata-only FD reading inside the original registered blocking Open.
//! No path is opened and no allocation, task, pool, source/readiness grant or
//! payment is created here. The actual Job owner supplies its already-paid
//! exact initialized extent and retains that payment through read and refusal.
//! Installation still requires the runtime's current Job/Source/epoch fence.
use std::fs::{File, Metadata};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{FileExt, MetadataExt};

use prisena_format_plugin_contract::hdfs_source_metadata::{
    self, MAX_METADATA_BYTES, MetadataView,
};

const READ_BYTES: usize = 64 * 1024;

/// Bounded descriptive fields from the private submission, not an admitted
/// Source or original payment. Actual runtime admission checks the real
/// Job/source and imports the genuine original shares independently.
pub(crate) struct SourceInfo {
    pub(crate) source_reference: String,
    pub(crate) connection_revision: String,
    pub(crate) connection_id: String,
    pub(crate) credential_binding_id: String,
    pub(crate) source_correlation_epoch: u64,
    pub(crate) window: String,
    pub(crate) worker_epoch: String,
    pub(crate) metadata_bytes: usize,
    pub(crate) witness_fingerprint: [u8; 32],
    pub(crate) source_readiness: [u8; 32],
    pub(crate) release_nonce: [u8; 32],
    pub(crate) pregrant_nonce: [u8; 32],
    pub(crate) operation_deadline_ns: u64,
    pub(crate) metadata_profile_digest: [u8; 32],
    pub(crate) witness_predebited_bytes: usize,
    pub(crate) open_control_predebited_bytes: usize,
    pub(crate) display_name: String,
    pub(crate) display_path: String,
}

impl SourceInfo {
    pub(crate) fn validate_capacities(
        &self,
    ) -> Result<(), prisena_format_plugin_contract::reader_open_requirements::DescriptionError>
    {
        prisena_format_plugin_contract::reader_open_requirements::validate_source_capacities([
            self.source_reference.capacity(),
            self.connection_revision.capacity(),
            self.connection_id.capacity(),
            self.credential_binding_id.capacity(),
            self.window.capacity(),
            self.worker_epoch.capacity(),
            self.display_name.capacity(),
            self.display_path.capacity(),
        ])
    }
}

/// One claimed metadata descriptor and its bounded value plan. A rejected or
/// replaced plan closes the actual right; it cannot create a retry ticket.
pub(crate) struct Plan {
    pub(crate) info: SourceInfo,
    descriptor: OwnedFd,
}
impl Plan {
    pub(crate) fn decode(
        source_reference: String,
        wire: prisena_format_plugin_contract::grpc_wire::ReaderRangeSourceAuthority,
        descriptor: OwnedFd,
        actual_window: &str,
        actual_worker_epoch: &str,
    ) -> Result<Self, tonic::Status> {
        use prisena_format_plugin_contract::grpc::valid_wire_id;
        let invalid =
            || tonic::Status::invalid_argument("Reader metadata source description is invalid");
        let id = |value: Option<String>| {
            value
                .filter(|value| valid_wire_id(value, 96))
                .ok_or_else(invalid)
        };
        if !valid_wire_id(&source_reference, 96) {
            return Err(invalid());
        }
        let connection_revision = id(wire.connection_revision)?;
        let connection_id = id(wire.connection_id)?;
        let credential_binding_id = id(wire.credential_binding_id)?;
        if wire.source_correlation_epoch == 0 {
            return Err(invalid());
        }
        let window = id(wire.owner_window_id)?;
        let worker_epoch = id(wire.worker_epoch)?;
        if window != actual_window || worker_epoch != actual_worker_epoch {
            return Err(tonic::Status::failed_precondition(
                "Reader metadata original owner mismatch",
            ));
        }
        let bytes32 = |value: Vec<u8>| -> Result<[u8; 32], tonic::Status> {
            let value: [u8; 32] = value.try_into().map_err(|_| invalid())?;
            if value == [0; 32] {
                Err(invalid())
            } else {
                Ok(value)
            }
        };
        let metadata_bytes = usize::try_from(wire.metadata_bytes).map_err(|_| invalid())?;
        if metadata_bytes == 0 || metadata_bytes > MAX_METADATA_BYTES {
            return Err(invalid());
        }
        let witness_predebited_bytes =
            usize::try_from(wire.witness_predebited_bytes).map_err(|_| invalid())?;
        let open_control_predebited_bytes =
            usize::try_from(wire.open_control_predebited_bytes).map_err(|_| invalid())?;
        // Finite descriptors only, never a constructor for money. Complete
        // source/control invoices are checked by the actual native admission.
        if witness_predebited_bytes < metadata_bytes
            || witness_predebited_bytes > 32 * 1024 * 1024
            || open_control_predebited_bytes == 0
            || open_control_predebited_bytes > 128 * 1024 * 1024
        {
            return Err(invalid());
        }
        let text = |value: Option<String>, maximum: usize| {
            value
                .filter(|value| {
                    !value.is_empty() && value.len() <= maximum && !value.contains('\0')
                })
                .ok_or_else(invalid)
        };
        let info = SourceInfo {
            source_reference,
            connection_revision,
            connection_id,
            credential_binding_id,
            source_correlation_epoch: wire.source_correlation_epoch,
            window,
            worker_epoch,
            metadata_bytes,
            witness_fingerprint: bytes32(wire.witness_fingerprint)?,
            source_readiness: bytes32(wire.source_readiness)?,
            release_nonce: bytes32(wire.release_nonce)?,
            pregrant_nonce: bytes32(wire.pregrant_nonce)?,
            operation_deadline_ns: wire.operation_deadline_ns,
            metadata_profile_digest: bytes32(wire.metadata_profile_digest)?,
            witness_predebited_bytes,
            open_control_predebited_bytes,
            display_name: text(
                wire.display_name,
                prisena_format_plugin_contract::MAX_SOURCE_PATH_BYTES,
            )?,
            display_path: text(
                wire.display_path,
                2 * prisena_format_plugin_contract::MAX_SOURCE_PATH_BYTES,
            )?,
        };
        if info.operation_deadline_ns == 0 {
            return Err(invalid());
        }
        info.validate_capacities().map_err(|_| invalid())?;
        Ok(Self { info, descriptor })
    }

    /// Call only after the actual Source/Open owner prepays the exact output
    /// and enclosing controls. Success is full metadata data, not Source
    /// permission: current runtime Job/Source/epoch fences still precede install.
    pub(crate) fn read_into<'a>(
        self,
        output: &'a mut [u8],
        control: &mut impl Control,
    ) -> Result<(SourceInfo, MetadataView<'a>), Failure> {
        let witness = read_into(
            self.descriptor,
            self.info.metadata_bytes,
            &self.info.witness_fingerprint,
            output,
            control,
        )?;
        Ok((self.info, witness))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Cause {
    Extent,
    Descriptor,
    Changed,
    Io,
    End,
    Control(ControlFailure),
    Metadata(hdfs_source_metadata::Error),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Failure {
    pub(crate) cause: Cause,
    /// Actual successful read bytes, including a subsequent refusal.
    pub(crate) delivered: usize,
}

/// The concrete original Open owner checks cancellation/deadline and records
/// delivered metadata IPC copies. This interface neither creates original
/// funding nor proves that the supplied output extent has been paid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ControlFailure {
    Canceled,
    Deadline,
    Authority,
    Accounting,
}
pub(crate) trait Control {
    fn checkpoint(&mut self) -> Result<(), ControlFailure>;
    fn record_delivered(&mut self, bytes: usize) -> Result<(), ControlFailure>;
}

fn identity(metadata: &Metadata) -> [u64; 7] {
    [
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime() as u64,
        metadata.mtime_nsec() as u64,
        metadata.ctime() as u64,
        metadata.ctime_nsec() as u64,
    ]
}

/// Consume one claimed descriptor of the exact metadata extent. File bytes are
/// never treated as local Parquet data or as source authority. Even a matching
/// full witness must pass the original runtime's post-import current fence.
pub(crate) fn read_into<'a>(
    descriptor: OwnedFd,
    expected_bytes: usize,
    expected_fingerprint: &[u8; 32],
    output: &'a mut [u8],
    control: &mut impl Control,
) -> Result<MetadataView<'a>, Failure> {
    let file = File::from(descriptor);
    let mut delivered = 0;
    let failure = |cause, delivered| Failure { cause, delivered };
    if expected_bytes == 0 || expected_bytes > MAX_METADATA_BYTES || output.len() != expected_bytes
    {
        return Err(failure(Cause::Extent, delivered));
    }
    control
        .checkpoint()
        .map_err(|cause| failure(Cause::Control(cause), delivered))?;
    // SAFETY: this reads status flags on the owned live descriptor only.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
        return Err(failure(Cause::Descriptor, delivered));
    }
    let before = file
        .metadata()
        .map_err(|_| failure(Cause::Descriptor, delivered))?;
    if !before.is_file() || before.len() != expected_bytes as u64 {
        return Err(failure(Cause::Descriptor, delivered));
    }
    let original = identity(&before);
    while delivered < expected_bytes {
        control
            .checkpoint()
            .map_err(|cause| failure(Cause::Control(cause), delivered))?;
        let end = delivered.saturating_add(READ_BYTES).min(expected_bytes);
        let read = file
            .read_at(&mut output[delivered..end], delivered as u64)
            .map_err(|_| failure(Cause::Io, delivered))?;
        if read == 0 {
            return Err(failure(Cause::End, delivered));
        }
        delivered += read;
        // Count actual bytes before any later semantic/current check; a
        // recording failure cannot make those already-read bytes disappear.
        control
            .record_delivered(read)
            .map_err(|cause| failure(Cause::Control(cause), delivered))?;
    }
    control
        .checkpoint()
        .map_err(|cause| failure(Cause::Control(cause), delivered))?;
    let after = file
        .metadata()
        .map_err(|_| failure(Cause::Descriptor, delivered))?;
    if identity(&after) != original {
        return Err(failure(Cause::Changed, delivered));
    }
    MetadataView::decode(output, expected_fingerprint)
        .map_err(|error| failure(Cause::Metadata(error), delivered))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdfs_source_metadata::MetadataSpec;
    use prisena_format_plugin_contract::hdfs_reader_source::Block;
    use std::io::Write;

    struct Counter {
        delivered: usize,
        checkpoints: usize,
        cancel_at: Option<usize>,
    }
    impl Control for Counter {
        fn checkpoint(&mut self) -> Result<(), ControlFailure> {
            self.checkpoints += 1;
            if self.cancel_at == Some(self.checkpoints) {
                Err(ControlFailure::Canceled)
            } else {
                Ok(())
            }
        }
        fn record_delivered(&mut self, bytes: usize) -> Result<(), ControlFailure> {
            self.delivered += bytes;
            Ok(())
        }
    }
    fn control() -> Counter {
        Counter {
            delivered: 0,
            checkpoints: 0,
            cancel_at: None,
        }
    }
    fn frame() -> (Vec<u8>, [u8; 32]) {
        let blocks = [Block {
            pool: "BP-fixture",
            id: 1,
            generation: 2,
            offset: 0,
            length: 8,
        }];
        let spec = MetadataSpec {
            file_id: 7,
            length: 8,
            modified: 11,
            blocks: blocks.iter().copied(),
        };
        let mut bytes = vec![0; spec.encoded_len().unwrap()];
        spec.encode(&mut bytes).unwrap();
        (bytes, spec.fingerprint().unwrap())
    }
    fn fixture(bytes: &[u8]) -> (tempfile::NamedTempFile, OwnedFd) {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(bytes).unwrap();
        let read = File::open(file.path()).unwrap();
        (file, read.into())
    }
    #[test]
    fn owned_read_only_metadata_fd_reads_exact_full_witness_and_then_closes() {
        let (frame, digest) = frame();
        let (_fixture, fd) = fixture(&frame);
        let raw = fd.as_raw_fd();
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        let witness = read_into(fd, frame.len(), &digest, &mut output, &mut counter).unwrap();
        assert_eq!(witness.file_id(), 7);
        assert_eq!(witness.length(), 8);
        assert_eq!(witness.block_count(), 1);
        assert_eq!(counter.delivered, frame.len());
        // SAFETY: read-only query; no new descriptor has been allocated since
        // the consumed metadata descriptor was closed.
        assert_eq!(unsafe { libc::fcntl(raw, libc::F_GETFD) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::EBADF)
        );
    }
    #[test]
    fn writable_or_wrong_extent_descriptor_refuses_before_payload_io() {
        let (frame, digest) = frame();
        let (mut fixture, fd) = fixture(&frame);
        drop(fd);
        let writable: OwnedFd = fixture.reopen().unwrap().into();
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        assert_eq!(
            read_into(writable, frame.len(), &digest, &mut output, &mut counter)
                .err()
                .unwrap()
                .cause,
            Cause::Descriptor
        );
        assert_eq!(counter.delivered, 0);
        fixture.write_all(b"extra").unwrap();
        let readonly: OwnedFd = File::open(fixture.path()).unwrap().into();
        assert_eq!(
            read_into(readonly, frame.len(), &digest, &mut output, &mut counter)
                .err()
                .unwrap()
                .cause,
            Cause::Descriptor
        );
        assert_eq!(counter.delivered, 0);
    }
    #[test]
    fn matching_length_cannot_turn_an_unmatched_frame_into_the_retained_baseline() {
        let (mut frame, digest) = frame();
        *frame.last_mut().unwrap() ^= 1;
        let (_fixture, fd) = fixture(&frame);
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        assert!(
            matches!(read_into(fd, frame.len(), &digest, &mut output, &mut counter),
            Err(Failure { cause: Cause::Metadata(_), delivered }) if delivered == frame.len())
        );
        assert_eq!(counter.delivered, frame.len());
    }
    #[test]
    fn original_cancellation_refuses_without_consuming_metadata_body() {
        let (frame, digest) = frame();
        let (_fixture, fd) = fixture(&frame);
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        counter.cancel_at = Some(2);
        assert_eq!(
            read_into(fd, frame.len(), &digest, &mut output, &mut counter)
                .err()
                .unwrap(),
            Failure {
                cause: Cause::Control(ControlFailure::Canceled),
                delivered: 0
            }
        );
        assert_eq!(counter.delivered, 0);
    }
    fn description(
        bytes: usize,
        digest: [u8; 32],
    ) -> prisena_format_plugin_contract::grpc_wire::ReaderRangeSourceAuthority {
        prisena_format_plugin_contract::grpc_wire::ReaderRangeSourceAuthority {
            metadata_descriptor_ticket: Some("00112233445566778899aabbccddeeff".into()),
            metadata_bytes: bytes as u64,
            witness_fingerprint: digest.to_vec(),
            connection_revision: Some("revision-1".into()),
            connection_id: Some("connection-1".into()),
            credential_binding_id: Some("binding-1".into()),
            source_correlation_epoch: 7,
            owner_window_id: Some("window-1".into()),
            worker_epoch: Some("worker-epoch-1".into()),
            source_readiness: vec![1; 32],
            release_nonce: vec![2; 32],
            pregrant_nonce: vec![4; 32],
            operation_deadline_ns: 9,
            metadata_profile_digest: vec![3; 32],
            witness_predebited_bytes: (bytes + 4096) as u64,
            open_control_predebited_bytes: 4096,
            display_name: Some("fixture.parquet".into()),
            display_path: Some("hdfs://fixture.test/fixture.parquet".into()),
        }
    }

    #[test]
    fn metadata_plan_binds_actual_owner_and_closes_rights_on_wrong_epoch() {
        let (frame, digest) = frame();
        let (_fixture, fd) = fixture(&frame);
        let raw = fd.as_raw_fd();
        let outcome = Plan::decode(
            "source-1".into(),
            description(frame.len(), digest),
            fd,
            "window-1",
            "replacement-worker",
        );
        assert!(outcome.is_err());
        assert_eq!(unsafe { libc::fcntl(raw, libc::F_GETFD) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::EBADF)
        );
    }

    #[test]
    fn a_plan_reads_complete_metadata_but_creates_no_source_or_original_payment() {
        let (frame, digest) = frame();
        let (_fixture, fd) = fixture(&frame);
        let plan = Plan::decode(
            "source-1".into(),
            description(frame.len(), digest),
            fd,
            "window-1",
            "worker-epoch-1",
        )
        .unwrap();
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        let (info, witness) = plan.read_into(&mut output, &mut counter).unwrap();
        assert_eq!(info.source_reference, "source-1");
        assert_eq!(info.worker_epoch, "worker-epoch-1");
        assert_eq!(witness.fingerprint(), digest);
        assert_eq!(counter.delivered, frame.len());
        // No authority/imported-funding constructor occurs in this data plan.
    }

    #[test]
    fn cancellation_after_one_copy_preserves_actual_delivered_bytes() {
        let blocks: Vec<_> = (0..4095)
            .map(|index| Block {
                pool: "BP-fixture",
                id: index + 1,
                generation: 2,
                offset: index,
                length: 1,
            })
            .collect();
        let spec = MetadataSpec {
            file_id: 7,
            length: 4095,
            modified: 11,
            blocks: blocks.iter().copied(),
        };
        let mut frame = vec![0; spec.encoded_len().unwrap()];
        spec.encode(&mut frame).unwrap();
        let (_fixture, fd) = fixture(&frame);
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        counter.cancel_at = Some(3);
        let outcome = read_into(
            fd,
            frame.len(),
            &spec.fingerprint().unwrap(),
            &mut output,
            &mut counter,
        );
        assert_eq!(
            outcome.err().unwrap(),
            Failure {
                cause: Cause::Control(ControlFailure::Canceled),
                delivered: READ_BYTES
            }
        );
        assert_eq!(counter.delivered, READ_BYTES);
    }
}
