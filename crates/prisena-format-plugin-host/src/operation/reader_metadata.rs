//! Actual original native metadata ownership through Prepared/right aliases.
//! The concrete Core caller prepays these exact layouts before construction.
//! No amount, grant DTO or header decoder constructs that original payment.
use prisena_format_plugin_contract::reader_metadata_header::HeaderSpec;
use std::{alloc::Layout, sync::Arc};

/// Implemented by the actual original Core Source/operation metadata owner.
/// The view borrows its complete independently retained native expectation.
pub trait NativeReaderMetadataOwner: Send + Sync + 'static {
    fn header(&self) -> HeaderSpec<'_>;
}
trait ErasedOwner: Send + Sync {
    fn header(&self) -> HeaderSpec<'_>;
    fn destroy(self: Box<Self>);
}
impl<T: NativeReaderMetadataOwner> ErasedOwner for T {
    fn header(&self) -> HeaderSpec<'_> {
        NativeReaderMetadataOwner::header(self)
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
}
impl Drop for CustodyInner {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.destroy();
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
    pub(super) fn new<T: NativeReaderMetadataOwner>(owner: T) -> Self {
        Self(Some(Arc::new(CustodyInner {
            owner: Some(Box::new(owner)),
        })))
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
    /// amount. The independent compiled native description must already match.
    pub fn prepare_native_reader_job_with_policy<T: NativeReaderMetadataOwner>(
        &self,
        mut request: super::HostJobRequest,
        frozen: super::FrozenHostJobPolicy,
        descriptor: std::fs::File,
        owner: T,
        description: &super::HdfsOpenDescription,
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
        let expected = owner.header();
        let requirements = description.requirements();
        if !description.belongs_to_connection(self)
            || description.operation_key() != request.operation_key
            || expected.operation.operation != ReadingOperation::Open
            || expected.operation.operation_key != request.operation_key
            || expected.source.worker_epoch != self.process_epoch().ok_or(E::WorkerLost)?
            || request.owner.window_id.as_deref() != Some(expected.operation.window_id)
            || request.session_id.is_some()
            || request.source_authority.is_some()
            || request.connection_revision.is_some()
            || request.output_authority.is_some()
            || request.source_reference.as_deref() != Some(expected.source.source_reference)
            || description.metadata_profile_digest() != expected.source.metadata_profile_digest
            || requirements.execution_profile_digest != expected.operation.execution.profile_digest
            || requirements.planning_bytes != expected.operation.execution.planning_bytes
            || requirements.working_bytes != expected.operation.execution.working_bytes
            || requirements.quarantine_bytes != expected.operation.execution.quarantine_bytes
            || requirements.control_bytes != expected.operation.execution.control_bytes
            || requirements.control_ipc_bytes != expected.operation.execution.control_ipc_bytes
            || requirements.output_ipc_bytes != expected.operation.execution.output_ipc_bytes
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
        let quote = description.import_quote(prefix.witness_bytes())?;
        if expected.operation.witness_predebited_bytes < quote.witness_bytes as u64
            || expected.operation.import_control_predebited_bytes < quote.open_control_bytes as u64
        {
            return Err(E::CapacityExceeded);
        }
        request.source_authority = Some(SourceAuthority {
            source_reference: request.source_reference.clone(),
            scope: Some(source_authority::Scope::ReaderRange(Box::new(
                ReaderRangeSourceAuthority {
                    metadata_descriptor_ticket: None,
                },
            ))),
        });
        let custody = MetadataCustody::new(owner);
        let mut prepared = self.prepare_job_with_optional_query_settings(
            request,
            None,
            frozen,
            Some(custody.clone()),
        )?;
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
            },
            &prepared.rights_budget,
        )?);
        Ok(prepared)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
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
