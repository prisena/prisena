//! Actual original native metadata ownership through Prepared/right aliases.
//! The concrete Core caller prepays these exact layouts before construction.
//! No amount, grant DTO or header decoder constructs that original payment.
use prisena_format_plugin_contract::reader_metadata_header::HeaderSpec;
use std::{alloc::Layout, sync::Arc};

/// Implemented by the actual original Core Source/operation metadata owner.
/// The view borrows its complete independently retained native expectation.
pub trait NativeReaderMetadataOwner: Send + Sync + 'static {
    /// Reserve only this actual source-issued native Submit construction from
    /// the SAME real initial Open before any additional String/Vec/Box exists.
    /// Check the complete header/current and actual source recipes; no schema
    /// size, Role or wire amount can select this original. Default closed.
    fn reserve_submit_construction(
        &self,
        _quote: &super::native_submit_construction::NativeSubmitConstructionQuote<'_>,
    ) -> Result<bytes::native_funding::Charge, super::WorkerConnectionError> {
        Err(super::WorkerConnectionError::FailedPrecondition)
    }

    /// Check the actual already-bound Core Weak connection, not an epoch echo
    /// or descriptor amount. Ordinary/finite owners cannot supply this proof.
    fn check_connection_identity(
        &self,
        _identity: super::NativeConnectionControlIdentity,
    ) -> Result<(), super::WorkerConnectionError> {
        Err(super::WorkerConnectionError::FailedPrecondition)
    }

    /// SHA of the actual immutable encoded metadata Header, NOT a provisional
    /// descriptor144 SHA/ordinal or Source/Ready/payment. Legacy owners None.
    fn immutable_metadata_header_sha256(&self) -> Option<[u8; 32]> {
        None
    }
    fn header(&self) -> HeaderSpec<'_>;
    /// Move the original-prepaid event scope/keeper once, before custody erasure.
    /// Ordinary/finite structural owners have no event original and return None.
    fn take_native_job_event_scope(
        &mut self,
    ) -> Result<Option<super::NativeJobEventScopePair>, super::WorkerConnectionError> {
        Ok(None)
    }

    /// Feature-only financial preparation domain marker/actual opaque Host
    /// identity. It grants no Source or payment; default reader owners cannot
    /// enter this separate non-Submit path.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn known_structural_connection_identity(
        &self,
    ) -> Option<super::NativeConnectionControlIdentity> {
        None
    }
    /// Check the SAME original metadata/current and actual ticket without
    /// constructing a Frame, assigning an ordinal or creating wire/authority.
    fn check_pregrant_current(
        &self,
        _ticket: [u8; 32],
    ) -> Result<(), super::WorkerConnectionError> {
        Err(super::WorkerConnectionError::FailedPrecondition)
    }
    /// Actual same-owner pregrant from the owned encoded authoritative header.
    /// Missing qualification/ownership remains closed, never a synthesized Ready.
    fn pregrant_frame(
        &self,
        _ticket: [u8; 32],
        _dispatch_ordinal: u64,
    ) -> Option<prisena_format_plugin_contract::reader_pregrant::PregrantFrame> {
        None
    }
    /// Reserve the exact named preparation constructors/wire IPC from THIS
    /// original first Open before their construction. The returned opaque
    /// charge is retained until actual delivery/reply/owned temporary free.
    /// No Root, another operation or Worker bootstrap can supply this payment.
    fn reserve_preparation(
        &self,
        _request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, super::WorkerConnectionError> {
        Err(super::WorkerConnectionError::FailedPrecondition)
    }
    fn connection_worker_lease(
        &self,
        _identity: super::NativeConnectionControlIdentity,
    ) -> Result<Box<dyn super::NativeConnectionControlWorkerLease>, super::WorkerConnectionError>
    {
        Err(super::WorkerConnectionError::FailedPrecondition)
    }
}
trait ErasedOwner: Send + Sync {
    fn check_connection_identity(
        &self,
        identity: super::NativeConnectionControlIdentity,
    ) -> Result<(), super::WorkerConnectionError>;
    fn immutable_metadata_header_sha256(&self) -> Option<[u8; 32]>;
    fn header(&self) -> HeaderSpec<'_>;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn known_structural_connection_identity(
        &self,
    ) -> Option<super::NativeConnectionControlIdentity>;
    fn check_pregrant_current(&self, ticket: [u8; 32]) -> Result<(), super::WorkerConnectionError>;
    fn pregrant_frame(
        &self,
        ticket: [u8; 32],
        dispatch_ordinal: u64,
    ) -> Option<prisena_format_plugin_contract::reader_pregrant::PregrantFrame>;
    fn reserve_preparation(
        &self,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, super::WorkerConnectionError>;
    fn connection_worker_lease(
        &self,
        identity: super::NativeConnectionControlIdentity,
    ) -> Result<Box<dyn super::NativeConnectionControlWorkerLease>, super::WorkerConnectionError>;
    fn destroy(self: Box<Self>);
}
impl<T: NativeReaderMetadataOwner> ErasedOwner for T {
    fn check_connection_identity(
        &self,
        identity: super::NativeConnectionControlIdentity,
    ) -> Result<(), super::WorkerConnectionError> {
        NativeReaderMetadataOwner::check_connection_identity(self, identity)
    }
    fn immutable_metadata_header_sha256(&self) -> Option<[u8; 32]> {
        NativeReaderMetadataOwner::immutable_metadata_header_sha256(self)
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn known_structural_connection_identity(
        &self,
    ) -> Option<super::NativeConnectionControlIdentity> {
        NativeReaderMetadataOwner::known_structural_connection_identity(self)
    }
    fn check_pregrant_current(&self, ticket: [u8; 32]) -> Result<(), super::WorkerConnectionError> {
        NativeReaderMetadataOwner::check_pregrant_current(self, ticket)
    }
    fn header(&self) -> HeaderSpec<'_> {
        NativeReaderMetadataOwner::header(self)
    }
    fn pregrant_frame(
        &self,
        ticket: [u8; 32],
        dispatch_ordinal: u64,
    ) -> Option<prisena_format_plugin_contract::reader_pregrant::PregrantFrame> {
        NativeReaderMetadataOwner::pregrant_frame(self, ticket, dispatch_ordinal)
    }
    fn reserve_preparation(
        &self,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, super::WorkerConnectionError> {
        NativeReaderMetadataOwner::reserve_preparation(self, request)
    }
    fn connection_worker_lease(
        &self,
        identity: super::NativeConnectionControlIdentity,
    ) -> Result<Box<dyn super::NativeConnectionControlWorkerLease>, super::WorkerConnectionError>
    {
        NativeReaderMetadataOwner::connection_worker_lease(self, identity)
    }
    fn destroy(self: Box<Self>) {
        // Consuming Box physically deallocates its shell before moved original
        // loans in T can return any of their concrete original payments.
        #[allow(clippy::boxed_local)]
        fn unbox<T>(value: Box<T>) -> T {
            *value
        }
        drop(unbox(self));
    }
}
struct CustodyInner {
    owner: Option<Box<dyn ErasedOwner>>,
    // Source-owned request/declaration/policy constructions are deeply gone
    // before the last custody alias frees this Arc/owner and returns the loan.
    submit_construction: Option<std::mem::ManuallyDrop<bytes::native_funding::Charge>>,
}
impl Drop for CustodyInner {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.destroy();
        }
        if !std::thread::panicking() {
            drop(
                self.submit_construction
                    .take()
                    .map(std::mem::ManuallyDrop::into_inner),
            );
        }
    }
}
/// No Weak or erased owner extraction exists. Every clone retains the SAME
/// original native owner; no request String/Vec clone carries full metadata.
pub(super) struct MetadataCustody(Option<Arc<CustodyInner>>);
impl Clone for MetadataCustody {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl MetadataCustody {
    fn new_with_submit_construction<T: NativeReaderMetadataOwner>(
        owner: T,
        charge: bytes::native_funding::Charge,
    ) -> Self {
        Self(Some(Arc::new(CustodyInner {
            owner: Some(Box::new(owner)),
            submit_construction: Some(std::mem::ManuallyDrop::new(charge)),
        })))
    }

    pub(super) fn check_connection_identity(
        &self,
        identity: super::NativeConnectionControlIdentity,
    ) -> Result<(), super::WorkerConnectionError> {
        self.0
            .as_ref()
            .and_then(|inner| inner.owner.as_ref())
            .ok_or(super::WorkerConnectionError::ProtocolFailure)?
            .check_connection_identity(identity)
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn known_structural_connection_identity(
        &self,
    ) -> Option<super::NativeConnectionControlIdentity> {
        self.0
            .as_ref()?
            .owner
            .as_ref()?
            .known_structural_connection_identity()
    }
    pub(super) fn check_pregrant_current(
        &self,
        ticket: [u8; 32],
    ) -> Result<(), super::WorkerConnectionError> {
        self.0
            .as_ref()
            .and_then(|inner| inner.owner.as_ref())
            .ok_or(super::WorkerConnectionError::ProtocolFailure)?
            .check_pregrant_current(ticket)
    }
    #[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
    pub(super) fn new<T: NativeReaderMetadataOwner>(owner: T) -> Self {
        Self(Some(Arc::new(CustodyInner {
            owner: Some(Box::new(owner)),
            submit_construction: None,
        })))
    }
    pub(super) fn pregrant_frame(
        &self,
        ticket: [u8; 32],
        dispatch_ordinal: u64,
    ) -> Option<prisena_format_plugin_contract::reader_pregrant::PregrantFrame> {
        self.0
            .as_ref()?
            .owner
            .as_ref()?
            .pregrant_frame(ticket, dispatch_ordinal)
    }
    pub(super) fn reserve_preparation(
        &self,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, super::WorkerConnectionError> {
        self.0
            .as_ref()
            .and_then(|inner| inner.owner.as_ref())
            .ok_or(super::WorkerConnectionError::ProtocolFailure)?
            .reserve_preparation(request)
    }
    pub(super) fn connection_worker_lease(
        &self,
        identity: super::NativeConnectionControlIdentity,
    ) -> Result<Box<dyn super::NativeConnectionControlWorkerLease>, super::WorkerConnectionError>
    {
        self.0
            .as_ref()
            .and_then(|inner| inner.owner.as_ref())
            .ok_or(super::WorkerConnectionError::ProtocolFailure)?
            .connection_worker_lease(identity)
    }
    pub(super) fn immutable_metadata_header_sha256(&self) -> Option<[u8; 32]> {
        self.0
            .as_ref()?
            .owner
            .as_ref()?
            .immutable_metadata_header_sha256()
    }
    pub(super) fn header(&self) -> HeaderSpec<'_> {
        self.0
            .as_ref()
            .expect("live native custody")
            .owner
            .as_ref()
            .expect("one original owner")
            .header()
    }
}
impl Drop for MetadataCustody {
    fn drop(&mut self) {
        if let Some(inner) = self.0.take().and_then(Arc::into_inner) {
            // Actual private Arc shell is gone before erased Box<T>, before T.
            drop(inner);
        }
    }
}
/// These are two separate actual allocations, not a guessed combined amount.
pub fn native_reader_custody_layouts<T: NativeReaderMetadataOwner>()
-> Result<[Layout; 2], std::alloc::LayoutError> {
    let arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<CustodyInner>())?
        .0
        .pad_to_align();
    Ok([Layout::new::<T>(), arc])
}

impl std::fmt::Debug for MetadataCustody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MetadataCustody([REDACTED])")
    }
}
impl super::WorkerConnection {
    /// The concrete original caller prepays custody/header/file/validation
    /// storage before entering. No Source, account or money comes from a wire
    /// amount. The independent source-qualified expected profile is read-only;
    /// an unqualified diagnostic Describe reply cannot supply it.
    pub fn prepare_native_reader_job_with_policy<T: NativeReaderMetadataOwner>(
        &self,
        mut request: super::HostJobRequest,
        frozen: super::FrozenHostJobPolicy,
        descriptor: std::fs::File,
        mut owner: T,
        profile: &super::NativeReaderOpenExpectation<'_>,
    ) -> Result<super::PreparedHostJob, super::WorkerConnectionError> {
        use super::WorkerConnectionError as E;
        use prisena_format_plugin_contract::{
            grpc_wire::{ReaderRangeSourceAuthority, SourceAuthority, source_authority},
            reader_metadata_header::{
                HeaderPrefix, HeaderView, MAX_HEADER_BYTES, PREFIX_BYTES, ReadingOperation,
            },
        };
        use std::os::{
            fd::AsRawFd,
            unix::fs::{FileExt, MetadataExt},
        };
        let declaration = self
            .inner
            .declarations
            .get(&request.operation_key)
            .ok_or(E::InvalidRequest)?;
        if declaration.class != prisena_format_plugin_contract::OperationClassV1::Open
            || declaration.opened_target_kind.is_none()
            || !declaration.required_authority.contains(
                &prisena_format_plugin_contract::OperationAuthorityKindV1::ReaderRangeRead,
            )
        {
            return Err(E::PermissionDenied);
        }
        let expected = owner.header();
        if profile.operation_key != request.operation_key
            || expected.operation.operation != ReadingOperation::Open
            || expected.operation.operation_key != request.operation_key
            || expected.source.worker_epoch != self.process_epoch().ok_or(E::WorkerLost)?
            || request.owner.window_id.as_deref() != Some(expected.operation.window_id)
            || request.session_id.is_some()
            || request.source_authority.is_some()
            || request.connection_revision.is_some()
            || request.output_authority.is_some()
            || request.source_reference.as_deref() != Some(expected.source.source_reference)
            || profile.metadata_profile_digest != expected.source.metadata_profile_digest
            || profile.execution != expected.operation.execution
        {
            return Err(E::InvalidRequest);
        }
        let flags = unsafe { libc::fcntl(descriptor.as_raw_fd(), libc::F_GETFL) };
        let metadata = descriptor.metadata().map_err(|_| E::InvalidRequest)?;
        if flags < 0
            || flags & libc::O_ACCMODE != libc::O_RDONLY
            || !metadata.is_file()
            || metadata.nlink() != 0
        {
            return Err(E::InvalidRequest);
        }
        let mut header = [0; MAX_HEADER_BYTES];
        descriptor
            .read_exact_at(&mut header[..PREFIX_BYTES], 0)
            .map_err(|_| E::InvalidRequest)?;
        let prefix = HeaderPrefix::decode(&header[..PREFIX_BYTES], metadata.len())
            .map_err(|_| E::InvalidRequest)?;
        descriptor
            .read_exact_at(
                &mut header[PREFIX_BYTES..prefix.header_bytes()],
                PREFIX_BYTES as u64,
            )
            .map_err(|_| E::InvalidRequest)?;
        let view = HeaderView::decode_header(&header[..prefix.header_bytes()], metadata.len())
            .map_err(|_| E::InvalidRequest)?;
        if view.spec() != &expected {
            return Err(E::InvalidRequest);
        }
        let quote = profile.import_quote(prefix.witness_bytes())?;
        if expected.operation.witness_predebited_bytes < quote.witness_bytes as u64
            || expected.operation.import_control_predebited_bytes < quote.open_control_bytes as u64
            || expected.operation.bootstrap_values_predebited_bytes
                != quote.bootstrap_values_bytes as u64
            || expected.operation.bootstrap_ipc_predebited_bytes != quote.bootstrap_ipc_bytes as u64
        {
            return Err(E::CapacityExceeded);
        }
        let source_quote = super::native_submit_construction::NativeSubmitConstructionQuote::new(
            &request,
            declaration,
            frozen,
            &expected,
        )?;
        let submit_construction = owner.reserve_submit_construction(&source_quote)?;
        {
            let _ended_source_quote_borrow = source_quote;
        }
        let event_scope = owner.take_native_job_event_scope()?;
        let custody = MetadataCustody::new_with_submit_construction(owner, submit_construction);
        request.source_authority = Some(SourceAuthority {
            source_reference: request.source_reference.clone(),
            scope: Some(source_authority::Scope::ReaderRange(Box::new(
                ReaderRangeSourceAuthority {
                    metadata_descriptor_ticket: None,
                },
            ))),
        });
        let mut prepared = self.prepare_job_with_optional_query_settings(
            request,
            None,
            frozen,
            Some(custody.clone()),
        )?;
        let ticket = prepared
            .request
            .source_authority
            .as_ref()
            .and_then(super::source_descriptor_ticket)
            .ok_or(E::InvalidRequest)?;
        let ticket: [u8; 32] = ticket
            .as_bytes()
            .try_into()
            .map_err(|_| E::InvalidRequest)?;
        // Only original liveness/identity here; neither a provisional Frame
        // nor an ordinal exists. Actual frozen144 is created under send lock.
        let preparation = match custody.check_pregrant_current(ticket) {
            Ok(()) => Some(super::reader_preparation::Preparation::new_with_event(
                custody.clone(),
                ticket,
                event_scope,
            )?),
            // Low-level fixture/legacy owners without native support remain
            // preparable but no native descriptor/Submit can be delivered.
            Err(E::FailedPrecondition) => None,
            Err(error) => return Err(error),
        };
        prepared.native_preparation = preparation.clone();
        let descriptors = prepared
            .descriptors
            .get_mut()
            .map_err(|_| E::ProtocolFailure)?
            .as_mut()
            .ok_or(E::Conflict)?;
        descriptors.source = Some(super::PreparedDescriptor::reserve(
            super::PreparedFile::Reader {
                file: descriptor,
                _custody: custody,
                preparation,
            },
            &prepared.rights_budget,
        )?);
        Ok(prepared)
    }
}

/// Local proof issued only after the owned never-attempted Prepared's actual
/// request, rights, mutex and custody have all been physically destroyed.
/// It carries no remote receipt, accepted Job, join or Source-release fact.
pub struct NativePreparedNeverAttempted {
    source: super::ReaderRetirementSource,
}
impl NativePreparedNeverAttempted {
    pub fn source_reference(&self) -> &str {
        self.source.source_reference()
    }
    pub fn worker_epoch(&self) -> &str {
        self.source.worker_epoch()
    }
    pub fn pregrant_nonce(&self) -> &[u8; 32] {
        self.source.pregrant_nonce()
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
}
impl super::PreparedHostJob {
    pub fn retire_never_attempted(
        self,
    ) -> Result<NativePreparedNeverAttempted, super::WorkerConnectionError> {
        use super::WorkerConnectionError as E;
        use std::sync::atomic::Ordering;
        self.attempted
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| E::Conflict)?;
        let source = super::ReaderRetirementSource::from_prepared(&self)?;
        let connection = self.connection.upgrade().ok_or(E::WorkerLost)?;
        let channel = connection
            .job_channel
            .lock()
            .map_err(|_| E::ProtocolFailure)?
            .clone();
        let sequence = self.sequence;
        // No public Clone/Weak of Prepared exists; consuming the actual owned
        // value destroys all member storage before any receiver is removed.
        drop(self);
        if let Some(channel) = channel {
            channel.retire_never_attempted(sequence)?;
        }
        Ok(NativePreparedNeverAttempted { source })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[test]
    fn consumed_prepared_closes_actual_fd_request_and_custody_before_local_receiver_callbacks() {
        use super::super::{
            HostJobRequest, NativeReceiverRetired, NativeRetirementSink, RetirementFact,
            RetirementNode, WorkerConnectionError,
        };
        use prisena_format_plugin_contract::{
            grpc_wire::{OwnerKind, OwnerReference},
            reader_metadata_header::*,
        };
        use std::{os::fd::AsRawFd, sync::atomic::AtomicBool};
        struct Owner(Arc<AtomicBool>);
        impl NativeReaderMetadataOwner for Owner {
            fn header(&self) -> HeaderSpec<'_> {
                HeaderSpec {
                    source: SourceHeaderSpec {
                        source_reference: "source-original",
                        connection_revision: "opaque-revision",
                        connection_id: "connection-original",
                        credential_binding_id: "binding-original",
                        worker_epoch: "native-cleanup-epoch",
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
                        operation_key: "lifecycle.open",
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
        }
        impl Drop for Owner {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        struct Sink {
            fd: i32,
            budget: Arc<AtomicUsize>,
            original_gone: Arc<AtomicBool>,
            called: Arc<AtomicUsize>,
        }
        impl NativeRetirementSink for Sink {
            fn observed(&mut self, _: RetirementFact) -> Result<(), WorkerConnectionError> {
                panic!("local cleanup cannot mint any remote fact");
            }
            fn unresolved(&mut self) {
                panic!("known local cleanup retains no lost receiver");
            }
            fn receiver_retired(
                self,
                proof: NativeReceiverRetired,
            ) -> Result<(), WorkerConnectionError> {
                assert!(proof.never_attempted());
                assert!(proof.accepted_job().is_none());
                assert!(self.original_gone.load(Ordering::Acquire));
                assert_eq!(self.budget.load(Ordering::Acquire), 0);
                assert_eq!(
                    unsafe { libc::fcntl(self.fd, libc::F_GETFD) },
                    -1,
                    "actual source FD closed first"
                );
                self.called.fetch_add(1, Ordering::AcqRel);
                Ok(())
            }
        }
        let connection = super::super::tests::reader_cleanup_test_connection();
        let mut prepared = connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window-original".into()),
                    owner_id: Some("open-original".into()),
                },
                session_id: None,
                private_request: b"{}".to_vec(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: None,
            })
            .unwrap();
        // A synthetic component owner exercises the actual Prepared/registry
        // destruction transition, granting no native Source/profile admission.
        prepared.request.source_reference = Some("source-original".into());
        let gone = Arc::new(AtomicBool::new(false));
        let called = Arc::new(AtomicUsize::new(0));
        let custody = MetadataCustody::new(Owner(gone.clone()));
        prepared.native_reader = Some(custody.clone());
        let file = tempfile::tempfile().unwrap();
        let fd = file.as_raw_fd();
        prepared
            .descriptors
            .get_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .source = Some(
            super::super::PreparedDescriptor::reserve(
                super::super::PreparedFile::Reader {
                    file,
                    _custody: custody,
                    preparation: None,
                },
                &prepared.rights_budget,
            )
            .unwrap(),
        );
        let sink = || Sink {
            fd,
            budget: prepared.rights_budget.clone(),
            original_gone: gone.clone(),
            called: called.clone(),
        };
        connection
            .install_reader_retirement(
                &prepared,
                Box::new(RetirementNode::for_prepared_source(&prepared, sink()).unwrap()),
            )
            .unwrap();
        connection
            .install_reader_retirement(
                &prepared,
                Box::new(RetirementNode::for_prepared_import(&prepared, sink()).unwrap()),
            )
            .unwrap();
        let proof = prepared.retire_never_attempted().unwrap();
        assert_eq!(proof.source_reference(), "source-original");
        assert_eq!(called.load(Ordering::Acquire), 2);
    }
    #[test]
    fn last_custody_clone_frees_actual_arc_and_erased_box_before_original_owner_drop() {
        struct Owner(Arc<AtomicUsize>);
        impl NativeReaderMetadataOwner for Owner {
            fn header(&self) -> HeaderSpec<'_> {
                panic!("physical custody test constructs no source/header authority")
            }
        }
        impl Drop for Owner {
            fn drop(&mut self) {
                assert!(
                    super::super::retirement::tests::both_freed(),
                    "actual Arc and erased Box shells must free before concrete original loans"
                );
                self.0.fetch_add(1, Ordering::AcqRel);
            }
        }
        let drops = Arc::new(AtomicUsize::new(0));
        let custody = MetadataCustody::new(Owner(drops.clone()));
        let arc = custody.0.as_ref().unwrap();
        let offset = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<CustodyInner>())
            .unwrap()
            .1;
        let arc_address = (Arc::as_ptr(arc) as usize).checked_sub(offset).unwrap();
        let box_address =
            arc.owner.as_ref().unwrap().as_ref() as *const dyn ErasedOwner as *const () as usize;
        let _serial = super::super::retirement::tests::watch_two(arc_address, box_address);
        let last = custody.clone();
        drop(custody);
        assert_eq!(drops.load(Ordering::Acquire), 0);
        assert!(!super::super::retirement::tests::both_freed());
        drop(last);
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert!(super::super::retirement::tests::both_freed());
        super::super::retirement::tests::clear_two();
        let layouts = native_reader_custody_layouts::<Owner>().unwrap();
        assert_eq!(layouts[0], Layout::new::<Owner>());
        assert_eq!(
            layouts[1],
            Layout::new::<[usize; 2]>()
                .extend(Layout::new::<CustodyInner>())
                .unwrap()
                .0
                .pad_to_align()
        );
    }
}
