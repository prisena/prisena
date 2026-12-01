//! Shared owned lifetime/cursor machinery; no source or decoder fallback.
use super::pages::{self, CheckedColumn};
use super::prepared::PreparedView;
use super::reader::{GroupState, ReadState};
use super::scalar::{ScalarLayout, ScalarPolicy};
use super::{PhysicalControl, PhysicalError, PhysicalLimits, PhysicalReadStats};
use arrow_array::RecordBatch;
use parquet::file::metadata::{ColumnChunkMetaData, ParquetMetaData};
use std::mem::{align_of, size_of};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;
type NextBatch<S, C, P, O> =
    Result<Option<CursorBatch<S, <C as PhysicalControl>::Permit, P, O>>, C>;
pub(super) fn add<E>(a: u64, b: u64) -> std::result::Result<u64, PhysicalError<E>> {
    a.checked_add(b)
        .ok_or(PhysicalError::Limit("owned-working-overflow"))
}
pub(super) fn arc_bytes<T, E>() -> std::result::Result<u64, PhysicalError<E>> {
    let size = size_of::<T>()
        .checked_add(2 * size_of::<usize>())
        .and_then(|n| n.checked_add(2 * align_of::<T>()))
        .ok_or(PhysicalError::Limit("owned-control-storage"))?;
    u64::try_from(size).map_err(|_| PhysicalError::Limit("owned-control-storage"))
}
/// Arrow 60 keeps a Field's metadata as an ordered map behind an Arc.
/// Parquet still builds a one-entry HashMap for a field ID, which
/// `From<HashMap>` copies through `BTreeMap::from_iter`: a pair Vec of at
/// least four slots, then one B-tree node, charged as internal (a parent
/// pointer and two u16 counters, eleven keys and values and twelve edges,
/// rounded to eight plus eight), then the Metadata's Arc. The caller prices
/// the HashMap and its Strings.
pub(super) fn field_id_metadata_bytes<E>() -> std::result::Result<u64, PhysicalError<E>> {
    let node = (size_of::<usize>() + 4 + 22 * size_of::<String>() + 12 * size_of::<usize>())
        .next_multiple_of(8)
        + 8;
    let copy = u64::try_from(4 * size_of::<(String, String)>() + node)
        .map_err(|_| PhysicalError::Limit("owned-control-storage"))?;
    add(
        copy,
        arc_bytes::<std::collections::BTreeMap<String, String>, E>()?,
    )
}
pub(super) struct PreparedOwner<S, P, O> {
    // Actual objects precede their guards in drop order.
    pub(super) source: S,
    pub(super) options: super::PhysicalOptions,
    pub(super) metadata: Arc<ParquetMetaData>,
    pub(super) limits: PhysicalLimits,
    pub(super) metadata_allowance: u64,
    pub(super) _metadata_permit: P,
    pub(super) _owner_permit: P,
    pub(super) _source_owner: O,
}
impl<S, P, O> PreparedOwner<S, P, O> {
    pub(super) fn view(&self) -> PreparedView<'_> {
        PreparedView {
            options: self.options,
            metadata: &self.metadata,
            limits: self.limits,
            metadata_allowance: self.metadata_allowance,
        }
    }
}
pub(super) trait ColumnLoader<S, C: PhysicalControl> {
    // Additional held metadata is real overlapping helper storage. Existing
    // routes contribute zero; schema-only readers retain their original permit.
    fn metadata_allowance(&self) -> u64 {
        0
    }
    fn transient_allowance(&self) -> u64 {
        0
    }
    fn load(
        &mut self,
        source: &S,
        chunk: &ColumnChunkMetaData,
        layout: ScalarLayout,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<CheckedColumn, C>;
    fn load_flat_owned(
        &mut self,
        source: &S,
        chunk: &ColumnChunkMetaData,
        layout: ScalarLayout,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<CheckedColumn, C> {
        self.load(source, chunk, layout, limits, control)
    }
}
pub(super) struct MemoryLoader {
    pub(super) options: super::PhysicalOptions,
}
impl<C: PhysicalControl> ColumnLoader<Arc<[u8]>, C> for MemoryLoader {
    fn load(
        &mut self,
        source: &Arc<[u8]>,
        chunk: &ColumnChunkMetaData,
        layout: ScalarLayout,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<CheckedColumn, C> {
        pages::scan_column_with_options(
            source.as_ref(),
            chunk,
            layout,
            limits,
            self.options,
            control,
        )
    }
}
struct LeaseAccount<P> {
    live: AtomicU64,
    _permit: P,
}
// One additional complete output envelope for a real Row Group. The cursor
// holds it while producing; all emitted leases share it beyond group/reader EOF.
struct GroupOutput<P> {
    permit: Option<P>,
    account: Arc<LeaseAccount<P>>,
    bytes: u64,
}
impl<P> Drop for GroupOutput<P> {
    fn drop(&mut self) {
        drop(self.permit.take());
        self.account.live.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
/// Covers a batch, referenced checked pages and source/metadata owners.
/// Retain it until every corresponding array/buffer clone is dead. Extra
/// caller container allocations still require their own covering admission.
pub(super) struct BatchLease<S, P, M, O> {
    permit: Option<P>,
    account: Arc<LeaseAccount<P>>,
    _owner: Arc<PreparedOwner<S, M, O>>,
    bytes: u64,
    _group: Option<Arc<GroupOutput<P>>>,
}
impl<S, P, M, O> Drop for BatchLease<S, P, M, O> {
    fn drop(&mut self) {
        // Release the real reservation before announcing freed logical bytes.
        drop(self.permit.take());
        self.account.live.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
/// The file-order position ignores declared Row Group ordinals. Private fields
/// ensure ordinary drop releases arrays before their covering lease.
pub(super) struct CursorBatch<S, P, M, O> {
    batch: RecordBatch,
    first_physical_row: u64,
    lease: BatchLease<S, P, M, O>,
}
impl<S, P, M, O> CursorBatch<S, P, M, O> {
    pub(super) fn batch(&self) -> &RecordBatch {
        &self.batch
    }
    pub(super) fn first_physical_row(&self) -> u64 {
        self.first_physical_row
    }
    /// The executor must retain this lease in its current Query owner until
    /// the returned arrays and downstream clones have actually quiesced.
    pub(super) fn into_parts(self) -> (RecordBatch, u64, BatchLease<S, P, M, O>) {
        (self.batch, self.first_physical_row, self.lease)
    }
}
/// Fresh owned decode state, without references into itself. Existing checked
/// Row Group preflight/Arrow handoffs are shared with the borrowed visitor.
pub(super) struct Cursor<S, C: PhysicalControl, P, O, L> {
    // Decoder/plans drop before scan admission, metadata and source owner.
    group: Option<GroupState<C::Permit>>,
    group_output: Option<Arc<GroupOutput<C::Permit>>>,
    flat_owned: bool,
    state: Option<ReadState<C::Permit>>,
    leases: Arc<LeaseAccount<C::Permit>>,
    prepared: Arc<PreparedOwner<S, P, O>>,
    control: C,
    loader: L,
    ledger_bytes: u64,
    group_index: usize,
    row_base: u64,
    stats: PhysicalReadStats,
    complete: bool,
    stopped: bool,
}
impl<S, C: PhysicalControl, P, O, L: ColumnLoader<S, C>> Cursor<S, C, P, O, L> {
    pub(super) fn new(
        prepared: Arc<PreparedOwner<S, P, O>>,
        selected: &[usize],
        batch_rows: usize,
        control: C,
        loader: L,
    ) -> Result<Self, C> {
        Self::new_with_scalar_policy(
            prepared,
            selected,
            batch_rows,
            control,
            loader,
            ScalarPolicy::Original,
        )
    }
    pub(super) fn new_with_scalar_policy(
        prepared: Arc<PreparedOwner<S, P, O>>,
        selected: &[usize],
        batch_rows: usize,
        control: C,
        loader: L,
        scalar_policy: ScalarPolicy,
    ) -> Result<Self, C> {
        Self::new_profile(
            prepared,
            selected,
            batch_rows,
            control,
            loader,
            false,
            scalar_policy,
        )
    }
    fn new_profile(
        prepared: Arc<PreparedOwner<S, P, O>>,
        selected: &[usize],
        batch_rows: usize,
        mut control: C,
        loader: L,
        flat_owned: bool,
        scalar_policy: ScalarPolicy,
    ) -> Result<Self, C> {
        if selected.is_empty() {
            return Err(PhysicalError::Unsupported("owned-empty-projection"));
        }
        let mut view = prepared.view();
        view.metadata_allowance = add(view.metadata_allowance, loader.metadata_allowance())?;
        let mut state = if flat_owned {
            ReadState::new_flat_owned(&view, selected, batch_rows, &mut control)?
        } else {
            ReadState::new_with_scalar_policy(
                &view,
                selected,
                batch_rows,
                scalar_policy,
                &mut control,
            )?
        };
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
        Ok(Self {
            group: None,
            group_output: None,
            flat_owned,
            state: Some(state),
            leases,
            prepared,
            control,
            loader,
            ledger_bytes,
            group_index: 0,
            row_base: 0,
            stats,
            complete: false,
            stopped: false,
        })
    }
    pub(super) fn new_flat_owned(
        prepared: Arc<PreparedOwner<S, P, O>>,
        selected: &[usize],
        batch_rows: usize,
        control: C,
        loader: L,
    ) -> Result<Self, C> {
        let mut cursor = Self::new_profile(
            prepared,
            selected,
            batch_rows,
            control,
            loader,
            true,
            ScalarPolicy::Original,
        )?;
        cursor
            .state
            .as_mut()
            .ok_or(PhysicalError::Invalid("owned-reader-state"))?
            .require_flat(&cursor.prepared.view(), &mut cursor.control)?;
        Ok(cursor)
    }
    pub(super) fn source(&self) -> &S {
        &self.prepared.source
    }

    pub(super) fn stats(&self) -> PhysicalReadStats {
        self.state.as_ref().map_or(self.stats, ReadState::stats)
    }
    /// Only validated whole-file EOF is complete; errors and early drops are not.
    pub(super) fn is_complete(&self) -> bool {
        self.complete
    }
    fn retained(&self) -> std::result::Result<u64, PhysicalError<C::Error>> {
        add(self.ledger_bytes, self.leases.live.load(Ordering::Acquire))
    }
    fn stop(&mut self) {
        self.stats = self.stats();
        self.group = None;
        self.group_output = None;
        self.state = None;
        self.stopped = true;
    }
    fn next_batch(&mut self) -> NextBatch<S, C, P, O> {
        self.control
            .checkpoint()
            .map_err(PhysicalError::Interrupted)?;
        let prepared = Arc::clone(&self.prepared);
        let mut view = prepared.view();
        view.metadata_allowance = add(view.metadata_allowance, self.loader.metadata_allowance())?;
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
                let transient = self.loader.transient_allowance();
                if transient != 0 {
                    state.admit_retention::<C>(&view, 0, add(retained, transient)?)?;
                }
                self.group = Some(state.open_group_with(
                    &view,
                    self.group_index,
                    retained,
                    &mut self.control,
                    |chunk, layout, limits, control| {
                        if self.flat_owned {
                            self.loader.load_flat_owned(
                                &prepared.source,
                                chunk,
                                layout,
                                limits,
                                control,
                            )
                        } else {
                            self.loader
                                .load(&prepared.source, chunk, layout, limits, control)
                        }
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
            // Generic outputs keep their existing per-batch envelope. The
            // explicit flat mode prepays copies once per actual Row Group.
            let lease = if self.flat_owned {
                if self.group_output.is_none() {
                    let copies = state.flat_output_bytes::<C>(&view, group)?;
                    let output_bytes = add(
                        add(state.scan_allowance(), group.arrow_allowance())?,
                        add(copies, arc_bytes::<GroupOutput<C::Permit>, C::Error>()?)?,
                    )?;
                    state.admit_retention::<C>(
                        &view,
                        group.arrow_allowance(),
                        add(retained, output_bytes)?,
                    )?;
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
                    self.group_output = Some(Arc::new(GroupOutput {
                        permit: Some(permit),
                        account: Arc::clone(&self.leases),
                        bytes: output_bytes,
                    }));
                }
                BatchLease {
                    permit: None,
                    account: Arc::clone(&self.leases),
                    _owner: Arc::clone(&prepared),
                    bytes: 0,
                    _group: self.group_output.clone(),
                }
            } else {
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
                BatchLease {
                    permit: Some(permit),
                    account: Arc::clone(&self.leases),
                    _owner: Arc::clone(&prepared),
                    bytes: output_bytes,
                    _group: None,
                }
            };
            let first_physical_row = add(self.row_base, group.rows() as u64)?;
            let remaining = group.expected_rows() - group.rows();
            match state.next_in_group(group, &mut self.control)? {
                Some(batch) => {
                    let batch = if self.flat_owned {
                        state.copy_flat_batch(&batch, remaining, &mut self.control)?
                    } else {
                        batch
                    };
                    return Ok(Some(CursorBatch {
                        batch,
                        first_physical_row,
                        lease,
                    }));
                }
                None => {
                    drop(lease);
                    self.row_base = add(self.row_base, group.expected_rows() as u64)?;
                    self.group = None;
                    self.group_output = None;
                    self.group_index += 1;
                }
            }
        }
    }
}
impl<S, C: PhysicalControl, P, O, L: ColumnLoader<S, C>> Iterator for Cursor<S, C, P, O, L> {
    type Item = Result<CursorBatch<S, C::Permit, P, O>, C>;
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
