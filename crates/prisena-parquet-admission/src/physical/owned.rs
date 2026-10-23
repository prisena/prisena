//! Owned captured-source scans through the checked Page/RowGroups handoff.
//! This intermediate small-member profile is not a raw reader or large-file
//! policy. Source ownership and batch leases remain explicit.
use super::pages;
use super::prepared::PreparedView;
use super::reader::{GroupState, ReadState};
use super::{
    PhysicalControl, PhysicalError, PhysicalLimits, PhysicalReadStats, PreparedParquet, prepare,
};
use arrow_array::RecordBatch;
use parquet::{file::metadata::ParquetMetaData, schema::types::SchemaDescriptor};
use std::mem::{align_of, size_of};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;

fn add<E>(a: u64, b: u64) -> std::result::Result<u64, PhysicalError<E>> {
    a.checked_add(b)
        .ok_or(PhysicalError::Limit("owned-working-overflow"))
}
fn arc_bytes<T, E>() -> std::result::Result<u64, PhysicalError<E>> {
    let size = size_of::<T>()
        .checked_add(2 * size_of::<usize>())
        .and_then(|n| n.checked_add(2 * align_of::<T>()))
        .ok_or(PhysicalError::Limit("owned-control-storage"))?;
    u64::try_from(size).map_err(|_| PhysicalError::Limit("owned-control-storage"))
}
struct OwnedMetadata<P, O> {
    // Actual objects precede their guards in drop order.
    source: Arc<[u8]>,
    metadata: Arc<ParquetMetaData>,
    limits: PhysicalLimits,
    metadata_allowance: u64,
    _metadata_permit: P,
    _owner_permit: P,
    _source_owner: O,
}
impl<P, O> OwnedMetadata<P, O> {
    fn view(&self) -> PreparedView<'_> {
        PreparedView {
            metadata: &self.metadata,
            limits: self.limits,
            metadata_allowance: self.metadata_allowance,
        }
    }
}
/// Immutable captured source and checked metadata. Clones share its grant;
/// each reader gets fresh scan state. No unchecked reader/metadata is exposed.
pub struct OwnedPreparedParquet<P, O> {
    inner: Arc<OwnedMetadata<P, O>>,
}
impl<P, O> Clone for OwnedPreparedParquet<P, O> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}
/// source_owner retains the covering source owner without creating new source
/// authority or allocation capacity.
/// Preparation/read controls name the same current shared ledger. Arbitrary
/// caller allocations are separate from this helper's reservations.
pub fn prepare_owned<C: PhysicalControl, O>(
    source: Arc<[u8]>,
    source_owner: O,
    limits: PhysicalLimits,
    control: &mut C,
) -> Result<OwnedPreparedParquet<C::Permit, O>, C> {
    let prepared = prepare(source.as_ref(), limits, control)?;
    let owner_bytes = arc_bytes::<OwnedMetadata<C::Permit, O>, C::Error>()?;
    let metadata_allowance = add(prepared.metadata_allowance, owner_bytes)?;
    if metadata_allowance > limits.max_working_bytes {
        return Err(PhysicalError::Limit("owned-metadata-working-bytes"));
    }
    let owner_permit = control
        .reserve(owner_bytes)
        .map_err(PhysicalError::Interrupted)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let PreparedParquet {
        source: _,
        metadata,
        limits,
        metadata_allowance: _,
        _permit: metadata_permit,
    } = prepared;
    let inner = Arc::new(OwnedMetadata {
        source,
        metadata,
        limits,
        metadata_allowance,
        _metadata_permit: metadata_permit,
        _owner_permit: owner_permit,
        _source_owner: source_owner,
    });
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(OwnedPreparedParquet { inner })
}
impl<P, O> OwnedPreparedParquet<P, O> {
    pub fn schema(&self) -> &SchemaDescriptor {
        self.inner.metadata.file_metadata().schema_descr()
    }
    /// Empty physical projections refuse because Arrow would synthesize rows
    /// from metadata. Each batch owns an independently prepaid retention lease.
    pub fn reader<C: PhysicalControl>(
        &self,
        selected: &[usize],
        batch_rows: usize,
        mut control: C,
    ) -> Result<OwnedBatches<C, P, O>, C> {
        if selected.is_empty() {
            return Err(PhysicalError::Unsupported("owned-empty-projection"));
        }
        let view = self.inner.view();
        let mut state = ReadState::new(&view, selected, batch_rows, &mut control)?;
        let ledger_bytes = arc_bytes::<LeaseAccount<C::Permit>, C::Error>()?;
        state.admit_retention::<C>(&view, 0, ledger_bytes)?;
        let permit = control
            .reserve(ledger_bytes)
            .map_err(PhysicalError::Interrupted)?;
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let leases = Arc::new(LeaseAccount {
            live: AtomicU64::new(0),
            _permit: permit,
        });
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let stats = state.stats();
        Ok(OwnedBatches {
            group: None,
            state: Some(state),
            leases,
            prepared: Arc::clone(&self.inner),
            control,
            ledger_bytes,
            group_index: 0,
            row_base: 0,
            stats,
            complete: false,
            stopped: false,
        })
    }
}
struct LeaseAccount<P> {
    live: AtomicU64,
    _permit: P,
}
/// Covers a batch, referenced checked pages and source/metadata owners.
/// Retain it until every corresponding array/buffer clone is dead. Extra
/// caller container allocations still require their own covering admission.
pub struct PhysicalBatchLease<P, M, O> {
    permit: Option<P>,
    account: Arc<LeaseAccount<P>>,
    _owner: Arc<OwnedMetadata<M, O>>,
    bytes: u64,
}
impl<P, M, O> Drop for PhysicalBatchLease<P, M, O> {
    fn drop(&mut self) {
        // Release the real reservation before announcing freed logical bytes.
        drop(self.permit.take());
        self.account.live.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
/// The file-order position ignores declared Row Group ordinals. Private fields
/// ensure ordinary drop releases arrays before their covering lease.
pub struct OwnedPhysicalBatch<P, M, O> {
    batch: RecordBatch,
    first_physical_row: u64,
    lease: PhysicalBatchLease<P, M, O>,
}
impl<P, M, O> OwnedPhysicalBatch<P, M, O> {
    pub fn batch(&self) -> &RecordBatch {
        &self.batch
    }
    pub fn first_physical_row(&self) -> u64 {
        self.first_physical_row
    }
    /// The executor must retain this lease in its current Query owner until
    /// the returned arrays and downstream clones have actually quiesced.
    pub fn into_parts(self) -> (RecordBatch, u64, PhysicalBatchLease<P, M, O>) {
        (self.batch, self.first_physical_row, self.lease)
    }
}
/// Fresh owned decode state, without references into itself. Existing checked
/// Row Group preflight/Arrow handoffs are shared with the borrowed visitor.
pub struct OwnedBatches<C: PhysicalControl, P, O> {
    // Decoder/plans drop before scan admission, metadata and source owner.
    group: Option<GroupState<C::Permit>>,
    state: Option<ReadState<C::Permit>>,
    leases: Arc<LeaseAccount<C::Permit>>,
    prepared: Arc<OwnedMetadata<P, O>>,
    control: C,
    ledger_bytes: u64,
    group_index: usize,
    row_base: u64,
    stats: PhysicalReadStats,
    complete: bool,
    stopped: bool,
}
impl<C: PhysicalControl, P, O> OwnedBatches<C, P, O> {
    pub fn stats(&self) -> PhysicalReadStats {
        self.state.as_ref().map_or(self.stats, ReadState::stats)
    }
    /// Only validated whole-file EOF is complete; errors and early drops are not.
    pub fn is_complete(&self) -> bool {
        self.complete
    }
    fn retained(&self) -> std::result::Result<u64, PhysicalError<C::Error>> {
        add(self.ledger_bytes, self.leases.live.load(Ordering::Acquire))
    }
    fn stop(&mut self) {
        self.stats = self.stats();
        self.group = None;
        self.state = None;
        self.stopped = true;
    }
    fn next_batch(&mut self) -> Result<Option<OwnedPhysicalBatch<C::Permit, P, O>>, C> {
        self.control
            .checkpoint()
            .map_err(PhysicalError::Interrupted)?;
        let prepared = Arc::clone(&self.prepared);
        let view = prepared.view();
        loop {
            if self.group.is_none() {
                if self.group_index == prepared.metadata.num_row_groups() {
                    let state = self
                        .state
                        .as_ref()
                        .ok_or(PhysicalError::Invalid("owned-reader-state"))?;
                    self.stats = state.finish(&view, &mut self.control)?;
                    self.complete = true;
                    self.stop();
                    return Ok(None);
                }
                let retained = self.retained()?;
                let state = self
                    .state
                    .as_mut()
                    .ok_or(PhysicalError::Invalid("owned-reader-state"))?;
                self.group = Some(state.open_group_with(
                    &view,
                    self.group_index,
                    retained,
                    &mut self.control,
                    |chunk, text, limits, control| {
                        pages::scan_column(prepared.source.as_ref(), chunk, text, limits, control)
                    },
                )?);
            }
            let retained = self.retained()?;
            let state = self
                .state
                .as_mut()
                .ok_or(PhysicalError::Invalid("owned-reader-state"))?;
            let group = self
                .group
                .as_mut()
                .ok_or(PhysicalError::Invalid("owned-reader-group"))?;
            // Existing Arrow admission includes one live working batch, not
            // retained outputs. Prepay another full checked envelope before
            // each next() allocation and keep it with the returned batch.
            let output_bytes = add(state.scan_allowance(), group.arrow_allowance())?;
            let outstanding = add(retained, output_bytes)?;
            state.admit_retention::<C>(&view, group.arrow_allowance(), outstanding)?;
            let permit = self
                .control
                .reserve(output_bytes)
                .map_err(PhysicalError::Interrupted)?;
            self.leases
                .live
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |live| {
                    live.checked_add(output_bytes)
                })
                .map_err(|_| PhysicalError::Limit("owned-retained-overflow"))?;
            let lease = PhysicalBatchLease {
                permit: Some(permit),
                account: Arc::clone(&self.leases),
                _owner: Arc::clone(&prepared),
                bytes: output_bytes,
            };
            let first_physical_row = add(self.row_base, group.rows() as u64)?;
            match state.next_in_group(group, &mut self.control)? {
                Some(batch) => {
                    return Ok(Some(OwnedPhysicalBatch {
                        batch,
                        first_physical_row,
                        lease,
                    }));
                }
                None => {
                    drop(lease);
                    self.row_base = add(self.row_base, group.expected_rows() as u64)?;
                    self.group = None;
                    self.group_index += 1;
                }
            }
        }
    }
}
impl<C: PhysicalControl, P, O> Iterator for OwnedBatches<C, P, O> {
    type Item = Result<OwnedPhysicalBatch<C::Permit, P, O>, C>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.stopped {
            return None;
        }
        match self.next_batch() {
            Ok(Some(batch)) => Some(Ok(batch)),
            Ok(None) => None,
            Err(error) => {
                self.stop();
                Some(Err(error))
            }
        }
    }
}
#[cfg(test)]
#[path = "owned_tests.rs"]
mod tests;
