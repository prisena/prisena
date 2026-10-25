//! One actual native scan's prior-paid copies of complete captured metadata.
//! This module is a source candidate, not installed by the product factory.
use std::alloc::Layout;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Context, Poll};

use iceberg::scan::ScanMetadataReader;
use iceberg::spec::checked_records::retained_storage;
use iceberg::spec::{Manifest, ManifestFile, ManifestList, SnapshotRef, TableMetadataRef};
use iceberg::{Error, ErrorKind};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryWorkingOwner};

use super::ranges::{ExecutionSource, QuerySource, RangeError, WeakCheckpoint, check_checkpoint};
use crate::snapshot_capture::{CapturedSelection, RetainedSnapshot};

struct Product {
    parent: usize,
    manifest: Arc<Manifest>,
}
struct PaidMetadata {
    list: Option<Arc<ManifestList>>,
    products: Vec<Product>,
    checkpoint: WeakCheckpoint,
    inline_claimed: AtomicBool,
    // Captured aliases above drop before the original covered source owner.
    source: QuerySource,
    // Every metadata/error alias retains this exact original planner debit.
    _planning: Arc<super::planning_quote::PlanningPayment>,
    _payment: PlanningLease,
    // Only extends the SAME already-paid SDK checkpoint/driver control scope.
    // Native metadata clones/errors above still own their separate original P.
    // A stand-alone metadata/error alias can outlive the producer; its Weak
    // checkpoint allocation must drop before this last original W reference.
    _working: QueryWorkingOwner,
}
pub(super) struct MetadataReader {
    state: Arc<PaidMetadata>,
}
impl fmt::Debug for MetadataReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CapturedMetadataReader")
    }
}
#[derive(Debug)]
enum Failure {
    Snapshot,
    Parent,
    Current(RangeError),
}
struct OwnedFailure {
    cause: Failure,
    // The typed cause and all fields drop before their original P/C owner.
    _state: Arc<PaidMetadata>,
}
impl fmt::Display for OwnedFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            Failure::Snapshot => f.write_str("Different selected captured Snapshot"),
            Failure::Parent => f.write_str("Unknown captured Manifest parent occurrence"),
            Failure::Current(error) => error.fmt(f),
        }
    }
}
impl fmt::Debug for OwnedFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for OwnedFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            Failure::Current(error) => Some(error),
            _ => None,
        }
    }
}
struct ReadyRead<T> {
    output: Option<iceberg::Result<Arc<T>>>,
    _owner: Arc<PaidMetadata>,
}
impl<T> Unpin for ReadyRead<T> {}
impl<T> Future for ReadyRead<T> {
    type Output = iceberg::Result<Arc<T>>;
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Ready(
            self.get_mut()
                .output
                .take()
                .expect("completed metadata future polled twice"),
        )
    }
}
fn plus(a: usize, b: usize) -> Result<usize, RangeError> {
    a.checked_add(b)
        .ok_or(RangeError::Refused("Metadata clone quote overflow"))
}
fn times(a: usize, b: usize) -> Result<usize, RangeError> {
    a.checked_mul(b)
        .ok_or(RangeError::Refused("Metadata clone quote overflow"))
}
fn arc<T>() -> Result<usize, RangeError> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(v, _)| v.pad_to_align().size())
        .map_err(|_| RangeError::Refused("Metadata Arc layout overflow"))
}
/// Only immutable direct-serde/checked-record products with the admitted
/// insert-only map/cold-cache history can use this clone projection. Clone's
/// new Vec/String/ByteBuf requests are bounded by original capacities; shared
/// Schema/entry/Datum Arcs keep the original covered owner. This conservative
/// projection counts even those shared deep allocations again; it is not an
/// observed post-construction credit or a whole planning/working quote.
fn clone_quote(snapshot: &RetainedSnapshot) -> Result<usize, RangeError> {
    let n = snapshot.occurrences().len();
    let mut bytes = plus(arc::<PaidMetadata>()?, arc::<MetadataReader>()?)?;
    bytes = plus(bytes, arc::<super::ranges::PlanningFailure>()?)?;
    bytes = plus(bytes, times(n, std::mem::size_of::<Product>())?)?;
    if let Some(list) = snapshot.manifest_list() {
        bytes = plus(bytes, arc::<ManifestList>()?)?;
        bytes = plus(
            bytes,
            retained_storage::manifest_list(list)
                .map_err(|_| RangeError::Refused("Captured list clone history/cohort refused"))?,
        )?;
    }
    for occurrence in snapshot.occurrences() {
        bytes = plus(bytes, arc::<Manifest>()?)?;
        bytes = plus(
            bytes,
            retained_storage::manifest(occurrence.manifest()).map_err(|_| {
                RangeError::Refused("Captured manifest clone history/cohort refused")
            })?,
        )?;
    }
    // One original TableScan.plan_files per actual Fn4: one list callback,
    // each captured ManifestFile occurrence at most once, including errors.
    // This caller/source lemma is mandatory and not an arbitrary reader budget.
    bytes = plus(bytes, Layout::new::<ReadyRead<ManifestList>>().size())?;
    bytes = plus(
        bytes,
        times(n, Layout::new::<ReadyRead<Manifest>>().size())?,
    )?;
    let failures = plus(n, 1)?;
    bytes = plus(bytes, times(failures, arc::<OwnedFailure>()?)?)?;
    // The current provider's External(Box<iceberg::Error>) on failure needs
    // its own prior term in addition to the zero-allocation shared conversion.
    plus(bytes, times(failures, Layout::new::<Error>().size())?)
}
impl MetadataReader {
    /// Call once inside the actual funded Fn4, before creating its one core
    /// TableScan. Returned aliases must stay under this same state through the
    /// runtime task guards AND every checked RangeBatchLease/output alias.
    pub(super) fn new(
        execution: &ExecutionSource,
        planning: Arc<super::planning_quote::PlanningPayment>,
    ) -> Result<Arc<Self>, RangeError> {
        let source = execution.query_source();
        if !planning.matches(source) {
            return Err(RangeError::Refused(
                "Different original inline planning payment",
            ));
        }
        let snapshot = source.session();
        if snapshot.selection() == CapturedSelection::NotDeclared {
            return Err(RangeError::Refused("Selected captured Snapshot required"));
        }
        let quote = clone_quote(snapshot)?;
        let payment = source.planning().reserve(quote)?;
        // No source/Schema/official clone or future constructor precedes P.
        let list = snapshot.manifest_list().map(|list| Arc::new(list.clone()));
        let n = snapshot.occurrences().len();
        let mut products = Vec::new();
        products
            .try_reserve_exact(n)
            .map_err(|_| RangeError::Refused("Metadata product storage refused"))?;
        if products.capacity() != n {
            return Err(RangeError::Refused("Metadata product capacity differs"));
        }
        for occurrence in snapshot.occurrences() {
            products.push(Product {
                parent: occurrence.parent_index(),
                manifest: Arc::new(occurrence.manifest().clone()),
            });
        }
        let checkpoint = execution.checkpoint_ref().clone();
        let source = source.clone();
        Ok(Arc::new(Self {
            state: Arc::new(PaidMetadata {
                list,
                products,
                checkpoint,
                inline_claimed: AtomicBool::new(false),
                source,
                _planning: planning,
                _payment: payment,
                _working: execution.working_owner(),
            }),
        }))
    }
    pub(super) fn is_claimed(&self) -> bool {
        self.state.inline_claimed.load(Ordering::Acquire)
    }
    pub(super) fn claim_inline(&self) -> Result<(), RangeError> {
        self.state
            .inline_claimed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| RangeError::Refused("Captured reader already consumed by one inline scan"))
    }
    pub(super) fn matches(&self, source: &QuerySource) -> bool {
        self.state.source.same_owner(source)
    }
    pub(super) fn matches_planning(
        &self,
        payment: &Arc<super::planning_quote::PlanningPayment>,
    ) -> bool {
        Arc::ptr_eq(&self.state._planning, payment)
    }
    fn error(&self, cause: Failure) -> Error {
        // Arc storage + actual Error/future layouts were reserved by new().
        // No Error::new, String, Backtrace capture or new Anyhow box is used.
        Error::from_shared_source(
            ErrorKind::DataInvalid,
            Arc::new(OwnedFailure {
                cause,
                _state: self.state.clone(),
            }),
        )
    }
    fn current(&self) -> iceberg::Result<()> {
        self.state
            .source
            .check_job()
            .map_err(|error| self.error(Failure::Current(error)))?;
        check_checkpoint(&self.state.checkpoint)
            .map_err(|error| self.error(Failure::Current(error)))
    }
    fn list(
        &self,
        snapshot: &SnapshotRef,
        metadata: &TableMetadataRef,
    ) -> iceberg::Result<Arc<ManifestList>> {
        self.current()?;
        let original = self.state.source.session();
        let CapturedSelection::Snapshot(id) = original.selection() else {
            return Err(self.error(Failure::Snapshot));
        };
        if snapshot.snapshot_id() != id
            || metadata.as_ref() != original.table_metadata()
            || original.table_metadata().snapshot_by_id(id) != Some(snapshot)
        {
            return Err(self.error(Failure::Snapshot));
        }
        self.state
            .list
            .clone()
            .ok_or_else(|| self.error(Failure::Snapshot))
    }
    fn manifest(&self, parent: &ManifestFile) -> iceberg::Result<Arc<Manifest>> {
        self.current()?;
        let snapshot = self.state.source.session();
        self.state
            .products
            .iter()
            .find(|product| {
                snapshot
                    .manifest_list()
                    .and_then(|list| list.entries().get(product.parent))
                    == Some(parent)
            })
            .map(|product| product.manifest.clone())
            .ok_or_else(|| self.error(Failure::Parent))
    }
}
// Manual async_trait expansion makes the allocated future a named concrete
// ReadyRead<T>. Reservation in an async body would occur after its Box allocation.
impl ScanMetadataReader for MetadataReader {
    fn manifest_list<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        snapshot: &'life1 SnapshotRef,
        metadata: &'life2 TableMetadataRef,
    ) -> Pin<Box<dyn Future<Output = iceberg::Result<Arc<ManifestList>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(ReadyRead {
            output: Some(self.list(snapshot, metadata)),
            _owner: self.state.clone(),
        })
    }
    fn manifest<'life0, 'life1, 'async_trait>(
        &'life0 self,
        parent: &'life1 ManifestFile,
    ) -> Pin<Box<dyn Future<Output = iceberg::Result<Arc<Manifest>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(ReadyRead {
            output: Some(MetadataReader::manifest(self, parent)),
            _owner: self.state.clone(),
        })
    }
}

impl iceberg::scan::InlineScanMetadataReader for MetadataReader {
    fn check_live(&self) -> iceberg::Result<()> {
        self.current()
    }
    fn manifest_list_now(
        &self,
        snapshot: &SnapshotRef,
        metadata: &TableMetadataRef,
    ) -> iceberg::Result<Arc<ManifestList>> {
        self.list(snapshot, metadata)
    }
    fn manifest_now(&self, parent: &ManifestFile) -> iceberg::Result<Arc<Manifest>> {
        MetadataReader::manifest(self, parent)
    }
}

/// Inline first-error shell reflection only; creates no cause or payment.
pub(super) fn inline_failure_layout() -> Layout {
    Layout::new::<OwnedFailure>()
}
