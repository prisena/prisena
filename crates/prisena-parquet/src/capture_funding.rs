//! Original-account allocation hooks for the separately selected funded capture.
//!
//! This module knows no source, protocol, Task, runtime or Host. The composing
//! native adapter implements `ParquetCaptureFunding` with its actual original
//! Open/Format owner. A trait implementation is not source authority or metadata
//! materializer admission. In particular, ordinary footer preflight counts and
//! the legacy serialized retained-byte measure are not allocation quotes.

use std::alloc::Layout;
use std::fmt::{self, Write};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

/// One actual source/Open account, supplied by the composing native adapter.
/// Both methods reserve BEFORE construction from the same original account.
/// The move-only loan must retain its original account independently of source
/// stop/Job acknowledgement. It may release only after the covered storage has
/// actually been destroyed. This interface creates no account or allowance.
pub trait ParquetCaptureFunding {
    type Loan: Send + Sync + 'static;
    type Error;

    fn check_live(&self) -> std::result::Result<(), Self::Error>;
    fn reserve_working(&self, layout: Layout) -> std::result::Result<Self::Loan, Self::Error>;
    fn reserve_retained(&self, layout: Layout) -> std::result::Result<Self::Loan, Self::Error>;
}

#[derive(Debug, Eq, PartialEq)]
pub enum CaptureFundingError<E> {
    Owner(E),
    Layout,
    Allocation,
    Capacity,
    Format,
    Invalid(&'static str),
    SourceRead,
}

type Result<T, C> =
    std::result::Result<T, CaptureFundingError<<C as ParquetCaptureFunding>::Error>>;

/// Construction-only journal. Its native caller separately funds the complete
/// driver/control layout. Every retained payload request and this journal's own
/// backing growth are prior-paid; it is consumed together with the actual value.
pub(crate) struct CaptureAllocations<'a, C: ParquetCaptureFunding> {
    funding: &'a C,
    loans: Vec<Allocation<C::Loan>>,
    capacity_loan: Option<C::Loan>,
    requested_bytes: usize,
}
impl<'a, C: ParquetCaptureFunding> CaptureAllocations<'a, C> {
    pub(crate) fn new(funding: &'a C) -> Self {
        Self {
            funding,
            loans: Vec::new(),
            capacity_loan: None,
            requested_bytes: 0,
        }
    }

    fn loan_slot(&mut self) -> Result<(), C> {
        if self.loans.len() < self.loans.capacity() {
            return Ok(());
        }
        let capacity = if self.loans.capacity() == 0 {
            8
        } else {
            self.loans
                .capacity()
                .checked_mul(2)
                .ok_or(CaptureFundingError::Layout)?
        };
        let layout = Layout::array::<Allocation<C::Loan>>(capacity)
            .map_err(|_| CaptureFundingError::Layout)?;
        self.funding
            .check_live()
            .map_err(CaptureFundingError::Owner)?;
        let next = if layout.size() == 0 {
            None
        } else {
            Some(
                self.funding
                    .reserve_retained(layout)
                    .map_err(CaptureFundingError::Owner)?,
            )
        };
        // Selected std Global/RawVec exact reserve requests this Layout. The
        // old backing and its ORIGINAL loan remain live until reallocation has
        // actually returned. A failed reserve leaves the old vector intact.
        self.loans
            .try_reserve_exact(capacity - self.loans.len())
            .map_err(|_| CaptureFundingError::Allocation)?;
        // Payload requests are counted separately; the final journal capacity
        // is added to the constructed value's requested-byte audit at seal.
        drop(std::mem::replace(&mut self.capacity_loan, next));
        Ok(())
    }

    /// Call only with an inventoried requested Layout, before the matching
    /// named allocation. This is not a materializer qualification callback.
    pub(crate) fn retained(&mut self, layout: Layout) -> Result<(), C> {
        self.funding
            .check_live()
            .map_err(CaptureFundingError::Owner)?;
        if layout.size() == 0 {
            return Ok(());
        }
        self.loan_slot()?;
        let next = self
            .requested_bytes
            .checked_add(layout.size())
            .ok_or(CaptureFundingError::Layout)?;
        let loan = self
            .funding
            .reserve_retained(layout)
            .map_err(CaptureFundingError::Owner)?;
        self.loans.push(Allocation {
            _loan: loan,
            layout,
            vector_address: None,
        }); // slot is prior-paid.
        self.requested_bytes = next;
        Ok(())
    }

    pub(crate) fn vec<T>(&mut self, capacity: usize) -> Result<Vec<T>, C> {
        self.retained(Layout::array::<T>(capacity).map_err(|_| CaptureFundingError::Layout)?)?;
        let mut out = Vec::new();
        out.try_reserve_exact(capacity)
            .map_err(|_| CaptureFundingError::Allocation)?;
        Ok(out)
    }

    /// One dynamic arena Vec keeps one move-only slot. The old storage/loan
    /// remain live while the NEW allocation is admitted and reallocated. Only
    /// after that call returns may the original old loan be released.
    pub(crate) fn push<T>(
        &mut self,
        vector: &mut Vec<T>,
        allocation: &mut VectorAllocation,
        value: T,
    ) -> Result<(), C> {
        self.funding
            .check_live()
            .map_err(CaptureFundingError::Owner)?;
        if vector.len() < vector.capacity() {
            vector.push(value);
            return Ok(());
        }
        if std::mem::size_of::<T>() == 0 {
            return Err(CaptureFundingError::Capacity);
        }
        let old = Layout::array::<T>(vector.capacity()).map_err(|_| CaptureFundingError::Layout)?;
        if let Some(index) = allocation.0 {
            let existing = self.loans.get(index).ok_or(CaptureFundingError::Capacity)?;
            if existing.layout != old || existing.vector_address != Some(vector.as_ptr().addr()) {
                return Err(CaptureFundingError::Capacity);
            }
        } else if vector.capacity() != 0 {
            return Err(CaptureFundingError::Capacity);
        } else {
            self.loan_slot()?;
        }
        let capacity = if vector.capacity() == 0 {
            4
        } else {
            vector
                .capacity()
                .checked_mul(2)
                .ok_or(CaptureFundingError::Layout)?
        };
        let layout = Layout::array::<T>(capacity).map_err(|_| CaptureFundingError::Layout)?;
        let requested = self
            .requested_bytes
            .checked_sub(old.size())
            .and_then(|bytes| bytes.checked_add(layout.size()))
            .ok_or(CaptureFundingError::Layout)?;
        let loan = self
            .funding
            .reserve_retained(layout)
            .map_err(CaptureFundingError::Owner)?;
        vector
            .try_reserve_exact(capacity - vector.len())
            .map_err(|_| CaptureFundingError::Allocation)?;
        let entry = Allocation {
            _loan: loan,
            layout,
            vector_address: Some(vector.as_ptr().addr()),
        };
        if let Some(index) = allocation.0 {
            drop(std::mem::replace(&mut self.loans[index], entry));
        } else {
            allocation.0 = Some(self.loans.len());
            self.loans.push(entry); // loan_slot pre-reserved this control extent.
        }
        self.requested_bytes = requested;
        vector.push(value); // the actual new backing has room before mutation.
        Ok(())
    }

    pub(crate) fn string(&mut self, value: &str) -> Result<String, C> {
        self.retained(Layout::array::<u8>(value.len()).map_err(|_| CaptureFundingError::Layout)?)?;
        let mut out = String::new();
        out.try_reserve_exact(value.len())
            .map_err(|_| CaptureFundingError::Allocation)?;
        out.push_str(value);
        Ok(out)
    }

    /// Formats only trusted, source-inventoried leaf values. The first pass
    /// allocates no output; the second writes into the exact prior-paid extent
    /// and cannot grow it even if a Display implementation changes its output.
    pub(crate) fn formatted(&mut self, arguments: fmt::Arguments<'_>) -> Result<String, C> {
        let mut count = Count(0);
        fmt::write(&mut count, arguments).map_err(|_| CaptureFundingError::Format)?;
        self.retained(Layout::array::<u8>(count.0).map_err(|_| CaptureFundingError::Layout)?)?;
        let mut out = String::new();
        out.try_reserve_exact(count.0)
            .map_err(|_| CaptureFundingError::Allocation)?;
        fmt::write(
            &mut FixedString {
                value: &mut out,
                remaining: count.0,
            },
            arguments,
        )
        .map_err(|_| CaptureFundingError::Format)?;
        Ok(out)
    }

    /// The actual value must contain every allocation charged by this journal.
    /// Its raw aliases require an owning view; the generic owner remains private
    /// so format callers cannot extract an unaccompanied Arc/SchemaRef.
    pub(crate) fn seal<T>(self, value: T) -> Result<FundedCapture<T, C::Loan>, C> {
        // Explicit field order covers every early-return/unwind below: actual
        // model allocations die before the journal's original loans.
        let mut construction = CaptureConstruction {
            value,
            allocations: self,
        };
        let layout =
            arc_layout::<CaptureValue<T, C::Loan>>().map_err(|_| CaptureFundingError::Layout)?;
        construction.allocations.retained(layout)?;
        let journal_bytes =
            Layout::array::<Allocation<C::Loan>>(construction.allocations.loans.capacity())
                .map_err(|_| CaptureFundingError::Layout)?
                .size();
        let requested_bytes = construction
            .allocations
            .requested_bytes
            .checked_add(journal_bytes)
            .ok_or(CaptureFundingError::Layout)?;
        construction
            .allocations
            .funding
            .check_live()
            .map_err(CaptureFundingError::Owner)?;
        let CaptureConstruction { value, allocations } = construction;
        let loans = CaptureLoans {
            _loans: allocations.loans,
            _capacity_loan: allocations.capacity_loan,
        };
        Ok(FundedCapture(Some(Arc::new(CaptureValue {
            value,
            _loans: loans,
            requested_bytes,
        }))))
    }
}

struct Allocation<L> {
    _loan: L,
    layout: Layout,
    vector_address: Option<usize>,
}
#[derive(Default)]
pub(crate) struct VectorAllocation(Option<usize>);

struct CaptureConstruction<'a, C: ParquetCaptureFunding, T> {
    value: T,
    allocations: CaptureAllocations<'a, C>,
}

/// Vec storage drops before its external capacity loan. Payload loans drop only
/// after CaptureValue's actual value and all its owned allocations are gone.
struct CaptureLoans<L> {
    _loans: Vec<Allocation<L>>,
    _capacity_loan: Option<L>,
}
struct CaptureValue<T, L> {
    value: T,
    _loans: CaptureLoans<L>,
    requested_bytes: usize,
}

/// Only private strong aliases exist. On the last wrapper, Arc::into_inner frees
/// the actual Arc backing before the extracted value/loans are destroyed. No
/// Weak/raw Arc escapes, and forgetting a wrapper retains the actual loans.
pub(crate) struct FundedCapture<T, L>(Option<Arc<CaptureValue<T, L>>>);
impl<T, L> Clone for FundedCapture<T, L> {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(
            self.0.as_ref().expect("live funded capture"),
        )))
    }
}
impl<T, L> Drop for FundedCapture<T, L> {
    fn drop(&mut self) {
        if let Some(owner) = self.0.take() {
            drop(Arc::into_inner(owner));
        }
    }
}
impl<T, L> FundedCapture<T, L> {
    // Borrowing remains leaf-private: metadata/schema Arcs must never be cloned
    // out through a public generic accessor without the actual owning view.
    pub(super) fn value(&self) -> &T {
        &self.0.as_ref().expect("live funded capture").value
    }
    pub(crate) fn requested_bytes(&self) -> usize {
        self.0
            .as_ref()
            .expect("live funded capture")
            .requested_bytes
    }

    fn retirement(&self) -> CaptureRetirement<T, L> {
        CaptureRetirement(Some(self.clone()))
    }
}

/// Private outer aliases have no Weak/raw-Arc escape. A retirement observer
/// can remove its final strong keeper only after every owning view has gone.
/// Arc::into_inner then frees the actual outer backing before the enclosed
/// values and their original loans; a count alone never refunds anything.
struct CaptureRetirement<T, L>(Option<FundedCapture<T, L>>);
impl<T, L> CaptureRetirement<T, L> {
    fn try_retire(&mut self) -> bool {
        let Some(capture) = &mut self.0 else {
            return true;
        };
        if !capture
            .0
            .as_mut()
            .is_some_and(|arc| Arc::get_mut(arc).is_some())
        {
            return false;
        }
        drop(self.0.take());
        true
    }
}

/// Exact selected ArcInner requested Layout. Runtime source/pin admission and
/// allocator overhead remain the composing caller's separate obligations.
fn arc_layout<T>() -> std::result::Result<Layout, std::alloc::LayoutError> {
    let counts = Layout::new::<(AtomicUsize, AtomicUsize)>();
    counts
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align())
}
struct Count(usize);
impl Write for Count {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        self.0 = self.0.checked_add(value.len()).ok_or(fmt::Error)?;
        Ok(())
    }
}
struct FixedString<'a> {
    value: &'a mut String,
    remaining: usize,
}
impl Write for FixedString<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        self.remaining = self.remaining.checked_sub(value.len()).ok_or(fmt::Error)?;
        self.value.push_str(value);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

mod arena_pages;
mod arena_summaries;
mod arrow_capture;
mod arrow_hint;
mod column_storage;
mod covered_subject;
mod inspection_limits;
mod metadata_layouts;
mod schema_layouts;
pub use covered_subject::{
    CapturedArrowField, CapturedArrowMetadata, CapturedArrowSchema, CapturedArrowType,
    CapturedSchemaNode, FundedParquetSubject, ParquetCaptureRetirement,
};
mod materializer;

mod overview;
pub use overview::CaptureProvenance;
mod capture;
mod read;
pub use capture::{capture_for_session_from_random_access, capture_from_random_access};

/// Actual funded-capture bookkeeping and canonical value source shapes. This
/// getter grants no materializer/row/source authority and creates no owner.
#[derive(Clone, Copy, Debug)]
pub struct FundedCaptureSourceLayouts {
    pub captured_subject_working: Layout,
    pub captured_subject_arc: Layout,
    pub allocation_entry: Layout,
    pub initial_journal: Layout,
    pub capture_loans_working: Layout,
    pub capture_retirement_working: Layout,
    pub funded_subject_working: Layout,
    pub provenance_working: Layout,
}
pub fn funded_capture_source_layouts<L>()
-> std::result::Result<FundedCaptureSourceLayouts, std::alloc::LayoutError> {
    Ok(FundedCaptureSourceLayouts {
        captured_subject_working: covered_subject::captured_subject_layout(),
        captured_subject_arc: covered_subject::captured_subject_arc_layout::<L>()?,
        allocation_entry: Layout::new::<Allocation<L>>(),
        initial_journal: Layout::array::<Allocation<L>>(8)?,
        capture_loans_working: Layout::new::<CaptureLoans<L>>(),
        capture_retirement_working: Layout::new::<ParquetCaptureRetirement<L>>(),
        funded_subject_working: Layout::new::<FundedParquetSubject<L>>(),
        provenance_working: Layout::new::<CaptureProvenance<'static>>(),
    })
}

/// Actual fixed source bounds used by the SAME materializer/Arrow/error paths.
/// These are immutable source terms, not successful allocation observations.
#[derive(Clone, Copy, Debug)]
pub struct FundedCaptureSourceBounds {
    pub materializer_error_context_bytes: usize,
    pub materializer_error_fields: usize,
    pub arrow_error_context_bytes: usize,
    pub hint_fields: usize,
    pub hint_depth: usize,
    pub hint_error_context_bytes: usize,
    pub schema_depth: usize,
    pub page_scan_block_bytes: usize,
    pub coalesced_page_scan_bytes: usize,
}
pub fn funded_capture_source_bounds() -> FundedCaptureSourceBounds {
    let m = materializer::fixed_source_bounds();
    let h = arrow_hint::fixed_source_bounds();
    FundedCaptureSourceBounds {
        materializer_error_context_bytes: m[0],
        materializer_error_fields: m[1],
        arrow_error_context_bytes: arrow_capture::fixed_error_source_bytes(),
        hint_fields: h[0],
        hint_depth: h[1],
        hint_error_context_bytes: h[2],
        schema_depth: prisena_parquet_admission::MAX_METADATA_SCHEMA_DEPTH,
        page_scan_block_bytes: crate::inspection::RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES as usize,
        coalesced_page_scan_bytes: arena_pages::COALESCED_PAGE_SCAN_BYTES as usize,
    }
}
