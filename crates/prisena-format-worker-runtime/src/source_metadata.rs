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
pub(crate) trait SourceText: AsRef<str> {
    fn backing_capacity(&self) -> usize;
}
impl SourceText for String {
    fn backing_capacity(&self) -> usize {
        self.capacity()
    }
}
impl SourceText for &str {
    fn backing_capacity(&self) -> usize {
        self.len()
    }
}
pub(crate) struct SourceInfo<T = String> {
    pub(crate) source_reference: T,
    pub(crate) connection_revision: T,
    pub(crate) connection_id: T,
    pub(crate) credential_binding_id: T,
    pub(crate) source_correlation_epoch: u64,
    pub(crate) window: T,
    pub(crate) worker_epoch: T,
    pub(crate) metadata_bytes: usize,
    pub(crate) witness_fingerprint: [u8; 32],
    pub(crate) source_readiness: [u8; 32],
    pub(crate) release_nonce: [u8; 32],
    pub(crate) initial_pregrant_nonce: [u8; 32],
    pub(crate) pregrant_nonce: [u8; 32],
    pub(crate) operation_deadline_ns: u64,
    pub(crate) metadata_profile_digest: [u8; 32],
    pub(crate) witness_predebited_bytes: usize,
    pub(crate) open_control_predebited_bytes: usize,
    pub(crate) bootstrap_values_predebited_bytes: usize,
    pub(crate) bootstrap_ipc_predebited_bytes: usize,
    pub(crate) display_name: T,
    pub(crate) display_path: T,
}

impl<T: SourceText> SourceInfo<T> {
    pub(crate) fn validate_capacities(
        &self,
    ) -> Result<(), prisena_format_plugin_contract::reader_open_requirements::DescriptionError>
    {
        prisena_format_plugin_contract::reader_open_requirements::validate_source_capacities([
            self.source_reference.backing_capacity(),
            self.connection_revision.backing_capacity(),
            self.connection_id.backing_capacity(),
            self.credential_binding_id.backing_capacity(),
            self.window.backing_capacity(),
            self.worker_epoch.backing_capacity(),
            self.display_name.backing_capacity(),
            self.display_path.backing_capacity(),
        ])
    }
    pub(crate) fn string_bytes(&self) -> Result<usize, crate::HdfsExecutionError> {
        [
            self.source_reference.backing_capacity(),
            self.connection_revision.backing_capacity(),
            self.connection_id.backing_capacity(),
            self.credential_binding_id.backing_capacity(),
            self.window.backing_capacity(),
            self.worker_epoch.backing_capacity(),
            self.display_name.backing_capacity(),
            self.display_path.backing_capacity(),
        ]
        .into_iter()
        .try_fold(0usize, usize::checked_add)
        .ok_or(crate::HdfsExecutionError::Capacity)
    }
    pub(crate) fn materialized_bytes(&self) -> Result<usize, crate::HdfsExecutionError> {
        self.string_bytes()?
            .checked_add(self.source_reference.as_ref().len())
            .and_then(|n| n.checked_add(self.connection_revision.as_ref().len()))
            .ok_or(crate::HdfsExecutionError::Capacity)
    }
    fn materialize(&self) -> SourceInfo {
        SourceInfo {
            source_reference: self.source_reference.as_ref().to_owned(),
            connection_revision: self.connection_revision.as_ref().to_owned(),
            connection_id: self.connection_id.as_ref().to_owned(),
            credential_binding_id: self.credential_binding_id.as_ref().to_owned(),
            source_correlation_epoch: self.source_correlation_epoch,
            window: self.window.as_ref().to_owned(),
            worker_epoch: self.worker_epoch.as_ref().to_owned(),
            metadata_bytes: self.metadata_bytes,
            witness_fingerprint: self.witness_fingerprint,
            source_readiness: self.source_readiness,
            release_nonce: self.release_nonce,
            initial_pregrant_nonce: self.initial_pregrant_nonce,
            pregrant_nonce: self.pregrant_nonce,
            operation_deadline_ns: self.operation_deadline_ns,
            metadata_profile_digest: self.metadata_profile_digest,
            witness_predebited_bytes: self.witness_predebited_bytes,
            open_control_predebited_bytes: self.open_control_predebited_bytes,
            bootstrap_values_predebited_bytes: self.bootstrap_values_predebited_bytes,
            bootstrap_ipc_predebited_bytes: self.bootstrap_ipc_predebited_bytes,
            display_name: self.display_name.as_ref().to_owned(),
            display_path: self.display_path.as_ref().to_owned(),
        }
    }
}

/// One claimed metadata descriptor and its bounded value plan. A rejected or
/// replaced plan closes the actual right; it cannot create a retry ticket.
pub(crate) struct Plan {
    pub(crate) info: SourceInfo,
    descriptor: OwnedFd,
    witness_offset: usize,
    pub(crate) info_payment: Option<crate::HdfsAllocationLoan>,
}
pub(crate) struct AdmittedPlan {
    pub(crate) plan: Plan,
    pub(crate) execution: crate::hdfs_execution::HdfsExecutionOwner,
}
impl std::ops::Deref for AdmittedPlan {
    type Target = Plan;
    fn deref(&self) -> &Plan {
        &self.plan
    }
}
/// This native claim validates only borrowed bytes on the actual original FD.
/// Its fixed stack/header overlap must already be in the original caller quote.
pub(crate) fn claimed_header<'a>(
    descriptor: &OwnedFd,
    storage: &'a mut [u8],
) -> Result<prisena_format_plugin_contract::reader_metadata_header::HeaderView<'a>, tonic::Status> {
    use prisena_format_plugin_contract::reader_metadata_header::{
        HeaderPrefix, HeaderView, PREFIX_BYTES,
    };
    let invalid = || tonic::Status::invalid_argument("Reader metadata header is invalid");
    let flags = unsafe { libc::fcntl(descriptor.as_raw_fd(), libc::F_GETFL) };
    // SAFETY: this immutable positional-read view borrows the live descriptor.
    // ManuallyDrop never closes it; OwnedFd remains its sole ownership handle.
    let fd = std::mem::ManuallyDrop::new(unsafe {
        <File as std::os::fd::FromRawFd>::from_raw_fd(descriptor.as_raw_fd())
    });
    let file: &File = &fd;
    let metadata = file.metadata().map_err(|_| invalid())?;
    if flags < 0
        || flags & libc::O_ACCMODE != libc::O_RDONLY
        || !metadata.is_file()
        || metadata.nlink() != 0
    {
        return Err(invalid());
    }
    // Borrow the same FD for positional reads; never duplicate a kernel right.
    file.read_exact_at(storage.get_mut(..PREFIX_BYTES).ok_or_else(invalid)?, 0)
        .map_err(|_| invalid())?;
    let prefix =
        HeaderPrefix::decode(&storage[..PREFIX_BYTES], metadata.len()).map_err(|_| invalid())?;
    file.read_exact_at(
        storage
            .get_mut(PREFIX_BYTES..prefix.header_bytes())
            .ok_or_else(invalid)?,
        PREFIX_BYTES as u64,
    )
    .map_err(|_| invalid())?;
    if identity(&file.metadata().map_err(|_| invalid())?) != identity(&metadata) {
        return Err(invalid());
    }
    HeaderView::decode_header(&storage[..prefix.header_bytes()], metadata.len())
        .map_err(|_| invalid())
}
/// Independently retained actual native dispatch expectation. These borrowed
/// identities/profile originate in the authenticated runtime, not the FD's
/// own fields, and create no Source, payment or future published Job.
pub(crate) struct NativeMetadataImport<'a> {
    pub(crate) source_reference: &'a str,
    pub(crate) actual_window: &'a str,
    pub(crate) actual_worker_epoch: &'a str,
    pub(crate) actual_operation: &'a str,
    pub(crate) profile: crate::HdfsOpenResourceProfile,
    pub(crate) actual_job: &'a str,
    pub(crate) cancellation: tokio_util::sync::CancellationToken,
    pub(crate) shutdown: tokio_util::sync::CancellationToken,
}
impl Plan {
    #[cfg(test)]
    pub(crate) fn header_bytes(&self) -> usize {
        self.witness_offset
    }
    pub(crate) fn decode(
        descriptor: OwnedFd,
        expected: NativeMetadataImport<'_>,
    ) -> Result<AdmittedPlan, tonic::Status> {
        let NativeMetadataImport {
            source_reference,
            actual_window,
            actual_worker_epoch,
            actual_operation,
            profile,
            actual_job,
            cancellation,
            shutdown,
        } = expected;
        use prisena_format_plugin_contract::reader_metadata_header::{
            MAX_HEADER_BYTES, ReadingOperation,
        };
        let invalid =
            || tonic::Status::invalid_argument("Reader original metadata expectation is invalid");
        let mut header = [0; MAX_HEADER_BYTES];
        let view = claimed_header(&descriptor, &mut header)?;
        let spec = view.spec();
        if spec.source.source_reference != source_reference
            || spec.source.worker_epoch != actual_worker_epoch
            || spec.operation.window_id != actual_window
            || spec.operation.operation_key != actual_operation
            || spec.operation.operation != ReadingOperation::Open
            || spec.operation.execution.profile_digest != profile.execution_profile_digest
            || spec.operation.execution.planning_bytes != profile.planning_bytes as u64
            || spec.operation.execution.working_bytes != profile.working_bytes as u64
            || spec.operation.execution.quarantine_bytes != profile.quarantine_bytes as u64
            || spec.operation.execution.control_bytes != profile.control_bytes as u64
            || spec.operation.execution.control_ipc_bytes != profile.control_ipc_bytes as u64
            || spec.operation.execution.output_ipc_bytes != profile.output_ipc_bytes as u64
        {
            return Err(invalid());
        }
        let info = SourceInfo {
            source_reference: spec.source.source_reference,
            connection_revision: spec.source.connection_revision,
            connection_id: spec.source.connection_id,
            credential_binding_id: spec.source.credential_binding_id,
            source_correlation_epoch: spec.source.source_correlation_epoch,
            window: spec.operation.window_id,
            worker_epoch: spec.source.worker_epoch,
            metadata_bytes: view.prefix().witness_bytes(),
            witness_fingerprint: spec.source.witness_fingerprint,
            source_readiness: spec.source.source_readiness,
            release_nonce: spec.source.release_nonce,
            initial_pregrant_nonce: spec.source.initial_source_pregrant_nonce,
            pregrant_nonce: spec.operation.operation_pregrant_nonce,
            operation_deadline_ns: spec.operation.absolute_deadline_ns,
            metadata_profile_digest: spec.source.metadata_profile_digest,
            witness_predebited_bytes: usize::try_from(spec.operation.witness_predebited_bytes)
                .map_err(|_| invalid())?,
            open_control_predebited_bytes: usize::try_from(
                spec.operation.import_control_predebited_bytes,
            )
            .map_err(|_| invalid())?,
            bootstrap_values_predebited_bytes: usize::try_from(
                spec.operation.bootstrap_values_predebited_bytes,
            )
            .map_err(|_| invalid())?,
            bootstrap_ipc_predebited_bytes: usize::try_from(
                spec.operation.bootstrap_ipc_predebited_bytes,
            )
            .map_err(|_| invalid())?,
            display_name: spec.source.display_name,
            display_path: spec.source.display_path,
        };
        let execution = crate::hdfs_execution::HdfsExecutionOwner::import_original_open(
            profile,
            &info,
            actual_job,
            cancellation,
            shutdown,
        )
        .map_err(|_| invalid())?;
        let payment = execution
            .handle()
            .reserve_witness(
                std::alloc::Layout::array::<u8>(info.materialized_bytes().map_err(|_| invalid())?)
                    .map_err(|_| invalid())?,
            )
            .map_err(|_| invalid())?;
        let materialized = info.materialize();
        materialized.validate_capacities().map_err(|_| invalid())?;
        if materialized.materialized_bytes().map_err(|_| invalid())?
            > info.materialized_bytes().map_err(|_| invalid())?
        {
            return Err(invalid());
        }
        execution
            .handle()
            .record_metadata(view.prefix().header_bytes())
            .map_err(|_| invalid())?;
        Ok(AdmittedPlan {
            plan: Self {
                info: materialized,
                descriptor,
                witness_offset: view.prefix().header_bytes(),
                info_payment: Some(payment),
            },
            execution,
        })
    }
    pub(crate) fn read_into<'a>(
        self,
        output: &'a mut [u8],
        control: &mut impl Control,
    ) -> Result<
        (
            SourceInfo,
            MetadataView<'a>,
            Option<crate::HdfsAllocationLoan>,
        ),
        Failure,
    > {
        let witness = read_into_at(
            self.descriptor,
            self.witness_offset,
            self.info.metadata_bytes,
            &self.info.witness_fingerprint,
            output,
            control,
        )?;
        Ok((self.info, witness, self.info_payment))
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
#[cfg(test)]
pub(crate) fn read_into<'a>(
    descriptor: OwnedFd,
    expected_bytes: usize,
    expected_fingerprint: &[u8; 32],
    output: &'a mut [u8],
    control: &mut impl Control,
) -> Result<MetadataView<'a>, Failure> {
    read_into_at(
        descriptor,
        0,
        expected_bytes,
        expected_fingerprint,
        output,
        control,
    )
}
fn read_into_at<'a>(
    descriptor: OwnedFd,
    offset: usize,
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
    if !before.is_file() || before.len() != (offset + expected_bytes) as u64 {
        return Err(failure(Cause::Descriptor, delivered));
    }
    let original = identity(&before);
    while delivered < expected_bytes {
        control
            .checkpoint()
            .map_err(|cause| failure(Cause::Control(cause), delivered))?;
        let end = delivered.saturating_add(READ_BYTES).min(expected_bytes);
        let read = file
            .read_at(&mut output[delivered..end], (offset + delivered) as u64)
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
    // Actual header/plan coverage lives in the registered callback tests.
    #[test]
    fn claimed_header_rejects_named_or_legacy_witness_only_fd_without_constructing_source() {
        use prisena_format_plugin_contract::reader_metadata_header::MAX_HEADER_BYTES;
        let (frame, _) = frame();
        let (fixture, fd) = fixture(&frame);
        let mut header = [0; MAX_HEADER_BYTES];
        assert!(
            claimed_header(&fd, &mut header).is_err(),
            "a named file is never the sealed metadata input"
        );
        std::fs::remove_file(fixture.path()).unwrap();
        assert!(
            claimed_header(&fd, &mut header).is_err(),
            "legacy witness-only extent cannot masquerade as authoritative header"
        );
    }
}
