//! Owned captured-source scans through the checked Page/RowGroups handoff.
//! This finite profile retains its original limits and public ownership API.
use super::cursor::{self, BatchLease, Cursor, CursorBatch, MemoryLoader, PreparedOwner};
use super::{
    PhysicalControl, PhysicalError, PhysicalLimits, PhysicalReadStats, PreparedParquet,
    prepare_with_options,
};
use arrow_array::RecordBatch;
use parquet::schema::types::SchemaDescriptor;
use std::sync::Arc;
type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;
type OwnedMetadata<P, O> = PreparedOwner<Arc<[u8]>, P, O>;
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
    prepare_owned_with_options(
        source,
        source_owner,
        limits,
        super::PhysicalOptions::default(),
        control,
    )
}
/// Same owned source/lease contract, with explicit checked codec opt-in.
pub fn prepare_owned_with_options<C: PhysicalControl, O>(
    source: Arc<[u8]>,
    source_owner: O,
    limits: PhysicalLimits,
    options: super::PhysicalOptions,
    control: &mut C,
) -> Result<OwnedPreparedParquet<C::Permit, O>, C> {
    let prepared = prepare_with_options(source.as_ref(), limits, options, control)?;
    let owner_bytes = cursor::arc_bytes::<OwnedMetadata<C::Permit, O>, C::Error>()?;
    let metadata_allowance = cursor::add(prepared.metadata_allowance, owner_bytes)?;
    if metadata_allowance > limits.max_working_bytes {
        return Err(PhysicalError::Limit("owned-metadata-working-bytes"));
    }
    let owner_permit = control
        .reserve(owner_bytes)
        .map_err(PhysicalError::Interrupted)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let PreparedParquet {
        source: _,
        options,
        metadata,
        limits,
        metadata_allowance: _,
        _permit: metadata_permit,
    } = prepared;
    let inner = Arc::new(PreparedOwner {
        source,
        options,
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
    /// Construct a value-only schema under the supplied original planning control.
    /// The returned Arc retains no prepared metadata or source owner.
    pub fn owned_arrow_schema<C: PhysicalControl>(
        &self,
        control: &mut C,
    ) -> Result<Arc<super::schema::OwnedArrowSchema<C::Permit>>, C> {
        super::schema::construct(self.inner.view(), control)
    }
    /// Decode a nonempty physical projection with independently prepaid output leases.
    pub fn reader<C: PhysicalControl>(
        &self,
        selected: &[usize],
        batch_rows: usize,
        control: C,
    ) -> Result<OwnedBatches<C, P, O>, C> {
        Ok(OwnedBatches {
            inner: Cursor::new(
                Arc::clone(&self.inner),
                selected,
                batch_rows,
                control,
                MemoryLoader {
                    options: self.inner.options,
                },
            )?,
        })
    }
}
/// Retain this covering lease until the batch and all downstream buffer aliases die.
pub struct PhysicalBatchLease<P, M, O> {
    _inner: BatchLease<Arc<[u8]>, P, M, O>,
}
/// Physical positions use file order, never declared Row Group ordinals.
pub struct OwnedPhysicalBatch<P, M, O> {
    inner: CursorBatch<Arc<[u8]>, P, M, O>,
}
impl<P, M, O> OwnedPhysicalBatch<P, M, O> {
    pub fn batch(&self) -> &RecordBatch {
        self.inner.batch()
    }
    pub fn first_physical_row(&self) -> u64 {
        self.inner.first_physical_row()
    }
    pub fn into_parts(self) -> (RecordBatch, u64, PhysicalBatchLease<P, M, O>) {
        let (batch, first_row, lease) = self.inner.into_parts();
        (batch, first_row, PhysicalBatchLease { _inner: lease })
    }
}
/// Fresh owned decode state shares the common checked cursor and EOF validation.
pub struct OwnedBatches<C: PhysicalControl, P, O> {
    inner: Cursor<Arc<[u8]>, C, P, O, MemoryLoader>,
}
impl<C: PhysicalControl, P, O> OwnedBatches<C, P, O> {
    pub fn stats(&self) -> PhysicalReadStats {
        self.inner.stats()
    }
    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }
}
impl<C: PhysicalControl, P, O> Iterator for OwnedBatches<C, P, O> {
    type Item = Result<OwnedPhysicalBatch<C::Permit, P, O>, C>;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner
            .next()
            .map(|result| result.map(|inner| OwnedPhysicalBatch { inner }))
    }
}
#[cfg(test)]
#[path = "owned_tests.rs"]
mod tests;
