//! Source-sealed actual Ready Entry acquisition. This owns only its new three
//! String backings and real return Cell, never cold launch/registry/transport
//! children or HDFS Source/Ready authority. Original Task funding stays separate.
use crate::availability::ReadyRecipe;
use crate::{AvailabilityError, AvailabilityErrorCode, ReadyWorker, WorkerConnection};
use std::{alloc::Layout, fmt, mem::ManuallyDrop, sync::Arc};
/// Genuine original Task loan, not a local allowance or a source certificate.
/// Unknown/panic paths poison and retain it; normal finalization returns it only
/// after the complete actual return Cell and all its owned fields physically die.
pub trait NativeReadyWorkerLoan: Send + 'static {
    /// Monotonically mark the SAME actual original's accounting unknown.
    fn poison_original(&self);
}
/// Original Task payer. The production implementation independently validates
/// the sealed actual Entry/connection and its source-defined complete layouts;
/// a fixture, quantity, Role or arbitrary loan cannot qualify native execution.
pub trait NativeReadyWorkerPayer {
    /// Affine real original loan, held outside the actual deallocation boundary.
    type Loan: NativeReadyWorkerLoan;
    /// Debit ONLY the four actual backing layouts before any String/Cell Box.
    /// Caller MUST already have prepaid requested_temporary_layout from this
    /// SAME original Task BEFORE entering the acquire/quote constructor, and
    /// hold that independent Work permit until acquire and all Work return.
    /// Production payer verifies that real prior permit/claim, validates the
    /// inventory total (four backings + Work), and never redebits/lends Work to
    /// the returned Cell. Must not reenter/wait on the borrowed supervisor.
    fn reserve(&self, quote: &NativeReadyWorkerQuote<'_>) -> Result<Self::Loan, AvailabilityError>;
}
/// Read-only actual source quantity. Private fields prevent reconstruction from
/// wire amounts/ids. This does not select a payer, grant Source or replace the
/// original Task's checked source and independent managed budget.
pub struct NativeReadyWorkerQuote<'entry> {
    backing: [Layout; 4],
    temporary: Layout,
    recipe: ReadyRecipe<'entry>,
}
impl NativeReadyWorkerQuote<'_> {
    /// Static, allocation-free original payment refusal for this sealed source
    /// constructor; no general error constructor or string is exposed.
    pub fn payment_refused(&self) -> AvailabilityError {
        AvailabilityError {
            code: AvailabilityErrorCode::BoundsExceeded,
            subject: "native-ready-payment",
        }
    }

    /// Exact three new String::from byte allocations followed by the actual
    /// complete owned ReadyCell Box, including its genuine loan field.
    pub fn backing_layouts(&self) -> &[Layout; 4] {
        &self.backing
    }
    /// Actual typed constructor Work containing the live recipe, source quote
    /// and original birth guard. The caller prepays this separately BEFORE
    /// entering this callee/constructing a quote and holds it through return;
    /// this is not a new debit or loan hidden inside the returned Ready Cell.
    pub fn temporary_layout(&self) -> Layout {
        self.temporary
    }
    /// Checked full source inventory sum, NOT one combined debit: prior Work
    /// and four new backings are separately paid without overlap/refinancing.
    /// Each real Layout keeps padding; a sum creates no financial authority.
    pub fn total_bytes(&self) -> Option<usize> {
        self.backing
            .iter()
            .try_fold(self.temporary.size(), |sum, layout| {
                sum.checked_add(layout.size())
            })
    }
    /// The actual borrowed directory Entry's non-secret immutable identity.
    pub fn entry_reference(&self) -> &str {
        self.recipe.entry_reference
    }
    /// The actual selected described provider, not a caller-supplied field.
    pub fn worker_group_id(&self) -> &str {
        self.recipe.worker_group_id
    }
    /// The same actual Ready process epoch.
    pub fn epoch_reference(&self) -> &str {
        self.recipe.epoch_reference
    }
    /// Borrow the actual existing root Arc only; this creates no substitute
    /// Arc/allocation and does not authorize a transport/metadata constructor.
    pub fn connection(&self) -> &Arc<WorkerConnection> {
        self.recipe.connection
    }
}
impl fmt::Debug for NativeReadyWorkerQuote<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeReadyWorkerQuote")
            .field("backing", &self.backing)
            .field("temporary", &self.temporary)
            .finish_non_exhaustive()
    }
}
struct LoanGuard<L: NativeReadyWorkerLoan> {
    loan: Option<ManuallyDrop<L>>,
}
impl<L: NativeReadyWorkerLoan> LoanGuard<L> {
    fn new(loan: L) -> Self {
        Self {
            loan: Some(ManuallyDrop::new(loan)),
        }
    }
    fn take(&mut self) -> ManuallyDrop<L> {
        self.loan.take().expect("actual original birth loan")
    }
    fn release(mut self) {
        drop(self.loan.take().map(ManuallyDrop::into_inner));
    }
}
impl<L: NativeReadyWorkerLoan> Drop for LoanGuard<L> {
    fn drop(&mut self) {
        if let Some(loan) = &self.loan {
            loan.poison_original();
        }
    }
}
struct ReadyWork<'entry, L: NativeReadyWorkerLoan> {
    quote: NativeReadyWorkerQuote<'entry>,
    loan: LoanGuard<L>,
}
struct ReadyCell<L: NativeReadyWorkerLoan> {
    ready: Option<ManuallyDrop<ReadyWorker>>,
    loan: Option<ManuallyDrop<L>>,
}
impl<L: NativeReadyWorkerLoan> Drop for ReadyCell<L> {
    fn drop(&mut self) {
        if let Some(loan) = &self.loan {
            loan.poison_original();
        } /* Both complete owners are ManuallyDrop on unknown construction/drop. */
    }
}
/// Affine paid return from the actual selected Ready Entry. No Clone, bare
/// ReadyWorker borrow or into-Ready escape is exposed. Connection child heaps,
/// cold waiting/startup/registration remain independently funded obligations.
pub struct NativePaidReadyWorker<L: NativeReadyWorkerLoan> {
    cell: Option<Box<ReadyCell<L>>>,
}
impl<L: NativeReadyWorkerLoan> NativePaidReadyWorker<L> {
    /// Pure quantity of THIS exact complete source return Cell. Selecting a
    /// generic L or equal layout alone cannot choose a production payer.
    pub fn requested_cell_layout() -> Layout {
        Layout::new::<ReadyCell<L>>()
    }
    /// Independent quantity of the SAME actual typed constructor Work. This
    /// helper supplies no original payment, acquisition or Source authority.
    pub fn requested_temporary_layout() -> Layout {
        Layout::new::<ReadyWork<'static, L>>()
    }
    pub(crate) fn new<P: NativeReadyWorkerPayer<Loan = L>>(
        recipe: ReadyRecipe<'_>,
        payer: &P,
    ) -> Result<Self, AvailabilityError> {
        let bytes = |len| {
            Layout::array::<u8>(len).map_err(|_| AvailabilityError {
                code: AvailabilityErrorCode::BoundsExceeded,
                subject: "native-ready-layout",
            })
        };
        let quote = NativeReadyWorkerQuote {
            backing: [
                bytes(recipe.entry_reference.len())?,
                bytes(recipe.worker_group_id.len())?,
                bytes(recipe.epoch_reference.len())?,
                Self::requested_cell_layout(),
            ],
            temporary: Self::requested_temporary_layout(),
            recipe,
        };
        if quote.total_bytes().is_none() {
            return Err(AvailabilityError {
                code: AvailabilityErrorCode::BoundsExceeded,
                subject: "native-ready-layout",
            });
        }
        // All actual quantities and the genuine Entry are borrowed before this
        // callback. No String, worker clone, Box, new account or replacement
        // root has been constructed. The original Task is the only payer.
        let loan = payer.reserve(&quote)?;
        let mut work = ReadyWork {
            quote,
            loan: LoanGuard::new(loan),
        };
        let ready = ReadyWorker {
            entry_reference: String::from(work.quote.recipe.entry_reference),
            worker_group_id: String::from(work.quote.recipe.worker_group_id),
            epoch_reference: String::from(work.quote.recipe.epoch_reference),
            connection: Arc::clone(work.quote.recipe.connection),
        };
        #[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
        {
            ctor_probe::observe(
                NativeReadyAllocationKind::EntryReference,
                ready.entry_reference.as_ptr(),
                Layout::array::<u8>(ready.entry_reference.capacity())
                    .expect("actual String capacity Layout"),
            );
            ctor_probe::observe(
                NativeReadyAllocationKind::WorkerGroupId,
                ready.worker_group_id.as_ptr(),
                Layout::array::<u8>(ready.worker_group_id.capacity())
                    .expect("actual String capacity Layout"),
            );
            ctor_probe::observe(
                NativeReadyAllocationKind::EpochReference,
                ready.epoch_reference.as_ptr(),
                Layout::array::<u8>(ready.epoch_reference.capacity())
                    .expect("actual String capacity Layout"),
            );
        }
        let cell = Box::new(ReadyCell {
            ready: Some(ManuallyDrop::new(ready)),
            loan: Some(work.loan.take()),
        });
        #[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
        ctor_probe::observe(
            NativeReadyAllocationKind::Cell,
            (&*cell as *const ReadyCell<L>).cast(),
            Layout::new::<ReadyCell<L>>(),
        );
        Ok(Self { cell: Some(cell) })
    }
    fn actual(&self) -> &ReadyWorker {
        self.cell
            .as_ref()
            .expect("actual native Ready Cell")
            .ready
            .as_ref()
            .expect("owned Ready fields")
    }
    /// Borrow the newly original-paid Entry identifier without cloning it.
    pub fn entry_reference(&self) -> &str {
        &self.actual().entry_reference
    }
    /// Borrow the newly original-paid provider identifier without cloning it.
    pub fn worker_group_id(&self) -> &str {
        &self.actual().worker_group_id
    }
    /// Borrow the newly original-paid process epoch without cloning it.
    pub fn epoch_reference(&self) -> &str {
        &self.actual().epoch_reference
    }
    /// Alias only the SAME existing connection root. The connection's original
    /// outer/deep source finances are separate from this owned string graph.
    pub fn connection(&self) -> &Arc<WorkerConnection> {
        &self.actual().connection
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn physically_unbox<L: NativeReadyWorkerLoan>(cell: Box<ReadyCell<L>>) -> ReadyCell<L> {
    *cell
}
impl<L: NativeReadyWorkerLoan> Drop for NativePaidReadyWorker<L> {
    fn drop(&mut self) {
        let Some(cell) = self.cell.take() else {
            return;
        };
        let mut cell = physically_unbox(cell);
        let ready = cell.ready.take();
        let loan = LoanGuard {
            loan: cell.loan.take(),
        };
        drop(cell);
        // Complete actual Box free above precedes every owned String/Arc field
        // destructor. If one panics, guard poisons/retains the whole original loan.
        drop(ready.map(ManuallyDrop::into_inner));
        loan.release();
    }
}
impl<L: NativeReadyWorkerLoan> fmt::Debug for NativePaidReadyWorker<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativePaidReadyWorker")
            .field("present", &self.cell.is_some())
            .finish_non_exhaustive()
    }
}

/// Exact source constructor observed by the feature-only native System oracle.
/// This enum is never an allocation source, financial type or wire declaration.
#[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum NativeReadyAllocationKind {
    /// Actual new Entry String backing.
    EntryReference = 0,
    /// Actual new provider/group String backing.
    WorkerGroupId = 1,
    /// Actual new epoch String backing.
    EpochReference = 2,
    /// Complete actual new ReadyCell Box including genuine Loan field.
    Cell = 3,
}
/// Exact pointer/Layout of a completed actual source constructor, DATA ONLY.
/// Pointer contents are never inspected; no payment/free/source proof is made.
#[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
#[derive(Clone, Copy, Debug)]
pub struct NativeReadyAllocation {
    /// Which actual source constructor just completed.
    pub kind: NativeReadyAllocationKind,
    /// Exact allocated data pointer (zero-capacity String has no allocation).
    pub pointer: *const u8,
    /// Complete actual requested allocator Layout, never visible string length.
    pub layout: Layout,
}
/// Install/clear a static feature-only actual-constructor observer. Default is
/// None. No callback Box, closure, lock, queue, task, FD or allowance is created.
/// # Safety
/// Observer must only record non-secret pointer/Layout/scoped-generation data
/// in pre-existing fixed storage, allocate nothing, never panic/reenter/wait,
/// and never infer original payment, deallocation or native source authority.
/// It runs synchronously under the actual supervisor Entry borrow. The caller
/// must clear it after the bounded oracle run; concurrent generations must be
/// disjoint. Zero-capacity storage must not be mistaken for a heap allocation.
#[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
pub unsafe fn set_native_ready_allocation_observer(observer: Option<fn(NativeReadyAllocation)>) {
    ctor_probe::set(observer)
}
#[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
mod ctor_probe {
    use super::{NativeReadyAllocation, NativeReadyAllocationKind};
    use std::{
        alloc::Layout,
        ptr,
        sync::atomic::{AtomicPtr, Ordering},
    };
    static OBSERVER: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());
    pub(super) fn set(observer: Option<fn(NativeReadyAllocation)>) {
        OBSERVER.store(
            observer.map_or(ptr::null_mut(), |callback| callback as *const () as *mut ()),
            Ordering::Release,
        );
    }
    pub(super) fn observe(kind: NativeReadyAllocationKind, pointer: *const u8, layout: Layout) {
        let callback = OBSERVER.load(Ordering::Acquire);
        if callback.is_null() {
            return;
        }
        // SAFETY: only set() stores a same-ABI static fn pointer; no raw/wire/
        // closure/data pointer is accepted, and callbacks cannot be unloaded.
        let callback: fn(NativeReadyAllocation) = unsafe { std::mem::transmute(callback) };
        callback(NativeReadyAllocation {
            kind,
            pointer,
            layout,
        });
    }
}
