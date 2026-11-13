//! Feature-only financial protocol preparation. No Reader Source, Job,
//! Submit, format profile, P/W/Q/output or reading authority is constructed.
use super::{
    MetadataCustody, NativeConnectionControlIdentity, NativeReaderMetadataOwner, WorkerConnection,
    WorkerConnectionError as E,
};
use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, IpcSubshare, RequestedLayout, Role,
};
use prisena_format_plugin_contract::{
    reader_metadata_header::{
        HeaderPrefix, HeaderView, MAX_HEADER_BYTES, PREFIX_BYTES, ReadingOperation,
    },
    reader_open_requirements::KnownStructuralPreparationRequirements,
};
use std::{
    alloc::Layout,
    fs::File,
    mem::ManuallyDrop,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt},
    },
};
/// Owns only the original File and SAME actual preparation; cannot be
/// converted to PreparedHostJob/SourceAuthority or passed to Submit.
pub struct PreparedKnownStructuralMetadata {
    file: File,
    preparation: super::reader_preparation::Preparation,
}
impl std::fmt::Debug for PreparedKnownStructuralMetadata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparedKnownStructuralMetadata { .. }")
    }
}
/// Actual same-tuple metadataReady + 512Rejected/Unavailable + PING2 ACK.
/// This sealed outcome has no source/ready/profile/retirement capability.
#[derive(Debug)]
pub struct KnownStructuralPreparationUnavailable {
    _private: (),
}
struct ValidationStorage {
    header: [u8; MAX_HEADER_BYTES],
    metadata: std::fs::Metadata,
}
pub(super) struct FinancialPreparationNode {
    next: Option<Box<dyn super::retirement::ErasedNode>>,
    preparation: ManuallyDrop<Option<super::reader_preparation::Preparation>>,
    fee: ManuallyDrop<Option<Charge>>,
    identity: NativeConnectionControlIdentity,
    reaped: bool,
}
impl FinancialPreparationNode {
    pub(super) fn set_next(&mut self, next: Option<Box<dyn super::retirement::ErasedNode>>) {
        self.next = next;
    }
    fn discard_uninstalled(self: Box<Self>) {
        let mut value = unbox(self);
        drop(unsafe { ManuallyDrop::take(&mut value.preparation) });
        drop(unsafe { ManuallyDrop::take(&mut value.fee) });
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
impl super::retirement::ErasedNode for FinancialPreparationNode {
    fn reader_identity(&self) -> Option<&super::retirement::Identity> {
        None
    }
    fn financial_identity(&self) -> Option<NativeConnectionControlIdentity> {
        Some(self.identity)
    }
    fn complete(&self) -> bool {
        self.reaped
    }
    fn metadata_reply(
        &self,
        frame: &[u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES],
    ) -> Result<bool, E> {
        self.preparation
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .observe(frame)
    }
    fn base_reply(
        &self,
        frame: &[u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
    ) -> Result<bool, E> {
        self.preparation
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .observe_base(frame)
    }
    fn next(&mut self) -> &mut Option<Box<dyn super::retirement::ErasedNode>> {
        &mut self.next
    }
    fn next_ref(&self) -> Option<&dyn super::retirement::ErasedNode> {
        self.next.as_deref()
    }
    fn request(&mut self, _: u64) -> Result<(), E> {
        Err(E::PermissionDenied)
    }
    fn ack(&mut self, _: Option<&str>) -> Result<(), E> {
        Err(E::PermissionDenied)
    }
    fn reverse(
        &mut self,
        _: &[u8; prisena_format_plugin_contract::reader_retirement::RETIREMENT_FRAME_BYTES],
    ) -> Result<(), E> {
        Err(E::PermissionDenied)
    }
    fn pending(&self) -> bool {
        false
    }
    fn deliver(&mut self) -> Result<(), E> {
        Err(E::PermissionDenied)
    }
    fn reaped(&mut self) -> Result<(), E> {
        if self.reaped {
            return Err(E::Conflict);
        }
        self.reaped = true;
        Ok(())
    }
    fn never_attempted(&mut self) -> Result<(), E> {
        Err(E::PermissionDenied)
    }
    fn never_supplied(&mut self) -> Result<(), E> {
        Err(E::PermissionDenied)
    }
    fn finish(self: Box<Self>) -> Result<(), E> {
        if !self.reaped || self.next.is_some() {
            std::mem::forget(self);
            return Err(E::Conflict);
        }
        let mut value = unbox(self);
        drop(unsafe { ManuallyDrop::take(&mut value.preparation) });
        drop(unsafe { ManuallyDrop::take(&mut value.fee) });
        Ok(())
    }
}
// Unknown node destruction retains the WHOLE original preparation/fee; no
// ordinary Drop, same-process actor join, metadata ACK or Unavailable is reap.
impl Drop for FinancialPreparationNode {
    fn drop(&mut self) {
        if let Some(next) = self.next.take() {
            std::mem::forget(next);
        }
    }
}
fn validation_layouts() -> [RequestedLayout; 5] {
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<ValidationStorage>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<HeaderPrefix>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<HeaderView<'static>>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<
                prisena_format_plugin_contract::reader_metadata_header::HeaderSpec<'static>,
            >(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<[u8; 32]>(),
        },
    ]
}
pub(super) fn matches_request(request: AllocationRequest<'_>) -> bool {
    let same = |expected: &[RequestedLayout]| {
        request.actual.len() == expected.len()
            && request
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    let node = [RequestedLayout {
        role: Role::Backing,
        layout: Layout::new::<FinancialPreparationNode>(),
    }];
    (same(&node) && request.ipc == IpcCharge::Control)
        || (same(&validation_layouts())
            && request.ipc
                == IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes: MAX_HEADER_BYTES,
                }]))
}
pub fn known_structural_metadata_preparation_layout() -> Layout {
    Layout::new::<PreparedKnownStructuralMetadata>()
}
fn exact_requirements(
    header: &prisena_format_plugin_contract::reader_metadata_header::HeaderSpec<'_>,
    requirements: KnownStructuralPreparationRequirements,
) -> bool {
    let execution = header.operation.execution;
    let bootstrap = requirements.bootstrap();
    header.operation.operation==ReadingOperation::FinancialPrepare
        &&header.operation.operation_key==prisena_format_plugin_contract::reader_open_requirements::KNOWN_STRUCTURAL_PREPARATION_OPERATION&&execution.profile_digest==[0;32]
        &&[execution.planning_bytes,execution.working_bytes,execution.quarantine_bytes,execution.control_bytes,execution.control_ipc_bytes,execution.output_ipc_bytes]==[0;6]
        &&header.source.metadata_profile_digest==requirements.digest()
        &&header.operation.witness_predebited_bytes==requirements.metadata_control_bytes() as u64
        &&header.operation.import_control_predebited_bytes==requirements.initial_control_bytes() as u64
        &&header.operation.bootstrap_values_predebited_bytes==bootstrap.live_bytes as u64
        &&header.operation.bootstrap_ipc_predebited_bytes==bootstrap.ipc_bytes as u64
}
impl WorkerConnection {
    pub fn prepare_known_structural_metadata<T: NativeReaderMetadataOwner>(
        &self,
        descriptor: File,
        owner: T,
        requirements: KnownStructuralPreparationRequirements,
    ) -> Result<PreparedKnownStructuralMetadata, E> {
        let identity = self.native_connection_control_identity()?;
        if owner.known_structural_connection_identity() != Some(identity) {
            return Err(E::PermissionDenied);
        }
        let actual = validation_layouts();
        let ipc = [IpcSubshare {
            layout_index: 0,
            bytes: MAX_HEADER_BYTES,
        }];
        let _validation = owner.reserve_preparation(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Subshares(&ipc),
        })?;
        let expected = owner.header();
        if !exact_requirements(&expected, requirements)
            || expected.source.worker_epoch != self.process_epoch().ok_or(E::WorkerLost)?
        {
            return Err(E::PermissionDenied);
        }
        let flags = unsafe { libc::fcntl(descriptor.as_raw_fd(), libc::F_GETFL) };
        let mut validation = ValidationStorage {
            header: [0; MAX_HEADER_BYTES],
            metadata: descriptor.metadata().map_err(|_| E::InvalidRequest)?,
        };
        if flags < 0
            || flags & libc::O_ACCMODE != libc::O_RDONLY
            || !validation.metadata.is_file()
            || validation.metadata.nlink() != 0
        {
            return Err(E::InvalidRequest);
        }
        descriptor
            .read_exact_at(&mut validation.header[..PREFIX_BYTES], 0)
            .map_err(|_| E::InvalidRequest)?;
        let prefix = HeaderPrefix::decode(
            &validation.header[..PREFIX_BYTES],
            validation.metadata.len(),
        )
        .map_err(|_| E::InvalidRequest)?;
        descriptor
            .read_exact_at(
                &mut validation.header[PREFIX_BYTES..prefix.header_bytes()],
                PREFIX_BYTES as u64,
            )
            .map_err(|_| E::InvalidRequest)?;
        let view = HeaderView::decode_header(
            &validation.header[..prefix.header_bytes()],
            validation.metadata.len(),
        )
        .map_err(|_| E::InvalidRequest)?;
        if view.spec() != &expected {
            return Err(E::PermissionDenied);
        }
        // Stable 32ASCII correlation derived from this SAME original nonce;
        // not a new nonce, account, attempt or permission after a refusal.
        let mut ticket = [0u8; 32];
        let hex = b"0123456789abcdef";
        for (index, byte) in expected.operation.operation_pregrant_nonce[..16]
            .iter()
            .enumerate()
        {
            ticket[index * 2] = hex[(byte >> 4) as usize];
            ticket[index * 2 + 1] = hex[(byte & 15) as usize];
        }
        owner.check_pregrant_current(ticket)?;
        // All borrowed header/validation fields end before moving the genuine
        // original owner; the constructor's local fee remains to function exit.
        // Last use of all borrowed validation views precedes owner transfer.
        let custody = MetadataCustody::new(owner);
        let preparation = super::reader_preparation::Preparation::new(custody, ticket)?;
        Ok(PreparedKnownStructuralMetadata {
            file: descriptor,
            preparation,
        })
    }
}
impl PreparedKnownStructuralMetadata {
    /// PhaseA financial sponsor from this actual validated immutable File/header
    /// and SAME genuine original, before HTTP/stage constructors. No144/Ready/
    /// Submit/selectedReadingProfile or body authority is supplied here.
    pub fn sponsor_raw_stage_for_financial_fixture(
        &self,
        connection: &WorkerConnection,
    ) -> Result<(), E> {
        if self.preparation.known_structural_identity()
            != Some(connection.native_connection_control_identity()?)
        {
            return Err(E::PermissionDenied);
        }
        connection
            .ensure_native_raw_staging_original(&self.preparation)
            .map(|_| ())
    }

    pub fn prepare(
        self,
        connection: &WorkerConnection,
    ) -> Result<KnownStructuralPreparationUnavailable, E> {
        let identity = connection.native_connection_control_identity()?;
        if self.preparation.known_structural_identity() != Some(identity) {
            return Err(E::PermissionDenied);
        }
        // Required existing ordinary observer is checked BEFORE any node loan
        // or allocation. Financial/native execution must never lazily create
        // an unpaid generic stream, thread or queue to repair its absence.
        let channel = connection
            .inner
            .job_channel
            .lock()
            .map_err(|_| E::ProtocolFailure)?
            .as_ref()
            .cloned()
            .ok_or(E::FailedPrecondition)?;
        let actual = [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<FinancialPreparationNode>(),
        }];
        let fee = self
            .preparation
            .reserve_known_preparation(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Control,
            })?;
        let node = Box::new(FinancialPreparationNode {
            next: None,
            preparation: ManuallyDrop::new(Some(self.preparation.clone())),
            fee: ManuallyDrop::new(Some(fee)),
            identity,
            reaped: false,
        });
        if let Err((error, node)) = channel.install_known_structural_preparation(node) {
            node.discard_uninstalled();
            return Err(error);
        }
        let descriptors = connection
            .inner
            .descriptors
            .lock()
            .map_err(|_| E::ProtocolFailure)?;
        let lane = descriptors.as_ref().ok_or(E::FailedPrecondition)?;
        connection.ensure_native_pregrant_highwater_original(&self.preparation)?;
        connection.ensure_native_ping_staging_original(&self.preparation)?;
        self.preparation.send(
            lane,
            std::os::fd::AsFd::as_fd(&self.file),
            &connection.inner.next_native_pregrant,
        )?;
        drop(descriptors);
        self.preparation.wake(connection)?;
        while !self.preparation.ready()? {
            if !connection.is_live() {
                return Err(E::WorkerLost);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        match self.preparation.bind_known_structural_base(connection) {
            Err(E::FailedPrecondition) if self.preparation.known_structural_unavailable()? => {
                Ok(KnownStructuralPreparationUnavailable { _private: () })
            }
            Err(error) => Err(error),
            Ok(()) => Err(E::ProtocolFailure),
        }
    }
}
