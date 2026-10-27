//! Explicit bounded complete-column range profile over one immutable source.
//! This source-neutral facade supplies no path, FD, revision or Query authority.
use super::cursor::{self, BatchLease, ColumnLoader, Cursor, CursorBatch, PreparedOwner};
use super::pages::{self, CheckedColumn, ColumnScan};
use super::prepared::{FooterLocation, PreparationWork, prepare_metadata_with_options};
use super::scalar::{ScalarLayout, ScalarPolicy};
use super::{PhysicalControl, PhysicalError, PhysicalLimits, PhysicalReadStats};
use arrow_array::RecordBatch;
use bytes::Bytes;
use parquet::file::metadata::ColumnChunkMetaData;
use parquet::schema::types::SchemaDescriptor;
use std::mem::size_of;
use std::ops::Range;
use std::sync::{Arc, Mutex};

type Result<T, E> = std::result::Result<T, PhysicalError<E>>;
const RAW_CONTROL_BYTES: u64 = 128;
const CALLBACK_CONTROL_BYTES: u64 = 4096;
// Selected Rust 1.98.1 (48a229ceaefd4985c50990b14116b6d856af0985),
// macOS 64-bit: std's pthread Mutex uses OnceBox<pal::Mutex>. Its one
// pthread_mutex_t Box requests Layout(64, 8), outside size_of::<Mutex<Meter>>.
// This exact native owner term is not a general scratch/allocator margin.
const NATIVE_METER_MUTEX_BOX_BYTES: u64 = 64;
#[cfg(test)]
thread_local! { static METER_INITIALIZATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
fn meter_initializations() -> usize {
    METER_INITIALIZATIONS.with(std::cell::Cell::get)
}

/// Labels actual delivered ranges; neither variant is a pruning claim.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RangePurpose {
    FramingAndFooter,
    ColumnChunk,
}

/// Trusted adapter over one exact immutable member, with no path fallback.
///
/// A call must return only its requested complete interval, using the supplied
/// current control for checkpoints and prior reservation. Its entire overlapping
/// returned Bytes/control/scratch must fit scratch_bytes. Every Bytes clone must
/// retain that same original reservation (for example with Bytes::from_owner).
/// The adapter itself must not retain returned aliases after handing them off.
/// Caller aliases continue to own the same original reservation. It must not
/// mint a new allowance on clone, retain unaccounted scratch, or keep
/// a strong back-reference to a Query scope that retains its output leases.
/// Source/witness failures remain the original Error. This trait alone proves
/// no source authority, descriptor identity or final producer/consumer drain.
pub trait ExactRangeSource {
    type Error;
    /// Cached exact observation; this performs no new I/O.
    fn length(&self) -> u64;
    fn read_exact<C: PhysicalControl<Error = Self::Error>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> std::result::Result<Bytes, Self::Error>
    where
        C::Permit: Send + 'static;
}

/// Explicit source limits for the initial complete-column range profile.
/// All decoder/footer/row/value/work/batch/64 MiB limits remain the existing
/// PhysicalLimits defaults. This profile does not reinterpret max_file_bytes:
/// the old captured-member facades still apply that separate 8 MiB fence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RangeLimits {
    pub max_file_extent: u64,
    pub max_request_bytes: usize,
    pub max_column_bytes: usize,
    pub max_callback_scratch_bytes: u64,
    pub max_requested_bytes: u64,
    pub max_requests: usize,
}
impl RangeLimits {
    /// Named opt-in, with no implicit Default or broader decoder profile.
    pub fn bounded_columns() -> Self {
        Self {
            max_file_extent: 64 * 1024 * 1024 * 1024,
            max_request_bytes: 64 * 1024,
            max_column_bytes: 8 * 1024 * 1024,
            max_callback_scratch_bytes: 64 * 1024 + CALLBACK_CONTROL_BYTES,
            max_requested_bytes: 32 * 1024 * 1024,
            max_requests: 1024,
        }
    }
    fn validate<E>(&self) -> Result<(), E> {
        let ceiling = Self::bounded_columns();
        macro_rules! ceilings { ($($field:ident),+) => { $(
            if self.$field > ceiling.$field { return Err(PhysicalError::Limit(stringify!($field))); }
        )+ }; }
        ceilings!(
            max_file_extent,
            max_request_bytes,
            max_column_bytes,
            max_callback_scratch_bytes,
            max_requested_bytes,
            max_requests
        );
        Ok(())
    }
    fn transient_allowance(&self) -> u64 {
        self.max_column_bytes as u64 + RAW_CONTROL_BYTES + self.max_callback_scratch_bytes
    }
}

/// Callback requests and actual successfully returned Bytes, cumulative over
/// preparation and every fresh reader/clone of this prepared source. Errors
/// returning no Bytes do not establish partial underlying syscall delivery.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RangeIoStats {
    pub requests: usize,
    pub requested_bytes: u64,
    pub returned_bytes: u64,
    pub framing_and_footer_requests: usize,
    pub column_chunk_requests: usize,
}
struct Meter {
    limits: RangeLimits,
    stats: RangeIoStats,
}
struct RawCapture<P> {
    bytes: Vec<u8>,
    _permit: P,
}
// Called only after the complete owner permit is held, before any Arc is
// published. Eager initialization prevents concurrent first-lock candidates
// from allocating several native Boxes against the single admitted owner term.
fn initialize_meter<E>(value: Meter) -> Result<Mutex<Meter>, E> {
    #[cfg(test)]
    METER_INITIALIZATIONS.with(|count| count.set(count.get() + 1));
    let meter = Mutex::new(value);
    drop(
        meter
            .lock()
            .map_err(|_| PhysicalError::Invalid("range meter poisoned"))?,
    );
    Ok(meter)
}
impl Meter {
    fn capture<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>>(
        &mut self,
        source: &S,
        purpose: RangePurpose,
        range: Range<u64>,
        maximum: usize,
        control: &mut C,
    ) -> Result<RawCapture<C::Permit>, C::Error>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let length = range
            .end
            .checked_sub(range.start)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= maximum)
            .ok_or(PhysicalError::Limit("range capture bytes"))?;
        if self.limits.max_request_bytes == 0 && length != 0 {
            return Err(PhysicalError::Limit("range request bytes"));
        }
        if size_of::<RawCapture<C::Permit>>() as u64 > RAW_CONTROL_BYTES {
            return Err(PhysicalError::Limit("range control storage"));
        }
        let raw_bytes = cursor::add(length as u64, RAW_CONTROL_BYTES)?;
        let peak = cursor::add(raw_bytes, self.limits.max_callback_scratch_bytes)?;
        if peak > PhysicalLimits::default().max_working_bytes {
            return Err(PhysicalError::Limit("range capture joint working bytes"));
        }
        let permit = control
            .reserve(raw_bytes)
            .map_err(PhysicalError::Interrupted)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| PhysicalError::Allocation)?;
        if bytes.capacity() != length {
            return Err(PhysicalError::Allocation);
        }
        let mut at = range.start;
        while at < range.end {
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            let next = at
                .checked_add((range.end - at).min(self.limits.max_request_bytes as u64))
                .ok_or(PhysicalError::Invalid("range request extent"))?;
            let request_bytes = next - at;
            let scratch_bytes = cursor::add(request_bytes, CALLBACK_CONTROL_BYTES)?;
            if scratch_bytes > self.limits.max_callback_scratch_bytes {
                return Err(PhysicalError::Limit("range callback scratch bytes"));
            }
            let requests = self
                .stats
                .requests
                .checked_add(1)
                .filter(|n| *n <= self.limits.max_requests)
                .ok_or(PhysicalError::Limit("range requests"))?;
            let requested = self
                .stats
                .requested_bytes
                .checked_add(request_bytes)
                .filter(|n| *n <= self.limits.max_requested_bytes)
                .ok_or(PhysicalError::Limit("range requested bytes"))?;
            // Charge before every handoff, including a source error or bad response.
            self.stats.requests = requests;
            self.stats.requested_bytes = requested;
            match purpose {
                RangePurpose::FramingAndFooter => self.stats.framing_and_footer_requests += 1,
                RangePurpose::ColumnChunk => self.stats.column_chunk_requests += 1,
            }
            let delivered = source
                .read_exact(purpose, at..next, scratch_bytes, control)
                .map_err(PhysicalError::Interrupted)?;
            self.stats.returned_bytes = self
                .stats
                .returned_bytes
                .checked_add(delivered.len() as u64)
                .ok_or(PhysicalError::Limit("range returned bytes"))?;
            if delivered.len() as u64 != request_bytes {
                return Err(PhysicalError::Invalid("range response length"));
            }
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            bytes.extend_from_slice(&delivered);
            drop(delivered); // Last callback buffer drains before the next request.
            at = next;
        }
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        Ok(RawCapture {
            bytes,
            _permit: permit,
        })
    }
}
struct RangeData<S> {
    source: S,
    meter: Mutex<Meter>,
    length: u64,
    footer_start: u64,
}
impl<S> RangeData<S> {
    fn stats(&self) -> RangeIoStats {
        self.meter
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .stats
    }
}
struct RangeLoader {
    limits: RangeLimits,
    options: super::PhysicalOptions,
}
impl<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>> ColumnLoader<RangeData<S>, C>
    for RangeLoader
where
    C::Permit: Send + 'static,
{
    fn transient_allowance(&self) -> u64 {
        self.limits.transient_allowance()
    }
    fn load(
        &mut self,
        source: &RangeData<S>,
        chunk: &ColumnChunkMetaData,
        layout: ScalarLayout,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<CheckedColumn, C::Error> {
        let scan = ColumnScan::new_with_options(chunk, limits, self.options, control)?;
        self.load_checked(source, chunk, layout, limits, control, scan)
    }
    fn load_flat_owned(
        &mut self,
        source: &RangeData<S>,
        chunk: &ColumnChunkMetaData,
        layout: ScalarLayout,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<CheckedColumn, C::Error> {
        let scan = ColumnScan::new_flat_owned_with_options(chunk, limits, self.options, control)?;
        self.load_checked(source, chunk, layout, limits, control, scan)
    }
}
impl RangeLoader {
    fn load_checked<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>>(
        &self,
        source: &RangeData<S>,
        chunk: &ColumnChunkMetaData,
        layout: ScalarLayout,
        limits: &PhysicalLimits,
        control: &mut C,
        scan: ColumnScan,
    ) -> Result<CheckedColumn, C::Error>
    where
        C::Permit: Send + 'static,
    {
        if scan.start < 4 || scan.end > source.footer_start || scan.end > source.length {
            return Err(PhysicalError::Invalid("range column extent"));
        }
        let raw = source
            .meter
            .lock()
            .map_err(|_| PhysicalError::Invalid("range meter poisoned"))?
            .capture(
                &source.source,
                RangePurpose::ColumnChunk,
                scan.start..scan.end,
                self.limits.max_column_bytes,
                control,
            )?;
        // The raw copy and callback scratch have covering current-control
        // permits; the same checked scanner owns every decoded/CRC/level step.
        pages::scan_column_buffer(&raw.bytes, scan.start, scan, chunk, layout, limits, control)
    }
}

/// Opaque admitted metadata/source owner. Clones share all grants and the same
/// cumulative source-request ledger; they do not duplicate its capacity.
///
/// A caller may explicitly select checked flat signed INT8 with the same
/// projection, batch and current-control arguments as the ordinary reader:
///
/// ```no_run
/// use prisena_parquet_admission::physical::{
///     ExactRangeSource, PhysicalControl, RangePreparedParquet,
/// };
///
/// fn read_signed_int8<S, C, P, O>(prepared: &RangePreparedParquet<S, P, O>, control: C)
/// where
///     S: ExactRangeSource,
///     C: PhysicalControl<Error = S::Error>,
///     C::Permit: Send + 'static,
/// {
///     let _ = prepared.reader_with_flat_signed_int8(&[0], 256, control);
/// }
/// ```
pub struct RangePreparedParquet<S, P, O> {
    inner: Arc<PreparedOwner<RangeData<S>, P, O>>,
    limits: RangeLimits,
}
impl<S, P, O> Clone for RangePreparedParquet<S, P, O> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            limits: self.limits,
        }
    }
}

/// Read exact framing/trailer/footer ranges, then use the same closed metadata
/// constructor. No full-file buffer, offset padding, raw reader or fallback.
/// Preparation, callbacks and every fresh reader name the same current shared
/// ledger; caller-retained arrays keep their explicit leases. The source-neutral
/// helper has no Session identity, namespace-verification or drain authority.
pub fn prepare_ranges<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>, O>(
    source: S,
    source_owner: O,
    limits: RangeLimits,
    control: &mut C,
) -> Result<RangePreparedParquet<S, C::Permit, O>, C::Error>
where
    C::Permit: Send + 'static,
{
    prepare_ranges_with_options(
        source,
        source_owner,
        limits,
        super::PhysicalOptions::default(),
        control,
    )
}
/// Same exact range and lease contract, with explicit checked codec opt-in.
pub fn prepare_ranges_with_options<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>, O>(
    source: S,
    source_owner: O,
    limits: RangeLimits,
    options: super::PhysicalOptions,
    control: &mut C,
) -> Result<RangePreparedParquet<S, C::Permit, O>, C::Error>
where
    C::Permit: Send + 'static,
{
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    limits.validate()?;
    let decode = if options.admits_hudi_v6() {
        PhysicalLimits::hudi_v6_cow()
    } else {
        PhysicalLimits::default()
    };
    let mut work = PreparationWork::new(decode.max_work_steps);
    work.charge(1, control)?;
    let length = source.length();
    if length > limits.max_file_extent {
        return Err(PhysicalError::Limit("range file extent"));
    }
    if length < 12 {
        return Err(PhysicalError::Invalid("plain PAR1 framing required"));
    }
    let mut meter = Meter {
        limits,
        stats: RangeIoStats::default(),
    };
    let magic = meter.capture(&source, RangePurpose::FramingAndFooter, 0..4, 4, control)?;
    if magic.bytes.as_slice() != b"PAR1" {
        return Err(PhysicalError::Invalid("plain PAR1 framing required"));
    }
    drop(magic);
    let trailer = meter.capture(
        &source,
        RangePurpose::FramingAndFooter,
        length - 8..length,
        8,
        control,
    )?;
    if &trailer.bytes[4..] != b"PAR1" {
        return Err(PhysicalError::Invalid("plain PAR1 framing required"));
    }
    let footer_length = u32::from_le_bytes(
        trailer.bytes[..4]
            .try_into()
            .map_err(|_| PhysicalError::Invalid("footer length"))?,
    ) as usize;
    drop(trailer);
    if footer_length == 0 {
        return Err(PhysicalError::Invalid("empty footer"));
    }
    if footer_length > decode.footer.max_input_bytes {
        return Err(PhysicalError::Limit("range footer bytes"));
    }
    let footer_start = (length - 8)
        .checked_sub(footer_length as u64)
        .filter(|start| *start >= 4)
        .ok_or(PhysicalError::Invalid("footer interval"))?;
    let footer = meter.capture(
        &source,
        RangePurpose::FramingAndFooter,
        footer_start..length - 8,
        decode.footer.max_input_bytes,
        control,
    )?;
    let metadata = prepare_metadata_with_options(
        &footer.bytes,
        FooterLocation {
            source_length: length,
            footer_start,
        },
        decode,
        &mut work,
        cursor::add(footer.bytes.len() as u64, RAW_CONTROL_BYTES)?,
        control,
        options,
    )?;
    drop(footer);
    let owner_bytes = cursor::add(
        cursor::arc_bytes::<PreparedOwner<RangeData<S>, C::Permit, O>, C::Error>()?,
        NATIVE_METER_MUTEX_BOX_BYTES,
    )?;
    let metadata_allowance = cursor::add(metadata.metadata_allowance, owner_bytes)?;
    if metadata_allowance > decode.max_working_bytes {
        return Err(PhysicalError::Limit("owned-metadata-working-bytes"));
    }
    let owner_permit = control
        .reserve(owner_bytes)
        .map_err(PhysicalError::Interrupted)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let meter = initialize_meter(meter)?;
    let inner = Arc::new(PreparedOwner {
        options,
        source: RangeData {
            source,
            meter,
            length,
            footer_start,
        },
        metadata: metadata.metadata,
        limits: metadata.limits,
        metadata_allowance,
        _metadata_permit: metadata.permit,
        _owner_permit: owner_permit,
        _source_owner: source_owner,
    });
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(RangePreparedParquet { inner, limits })
}
impl<S, P, O> RangePreparedParquet<S, P, O> {
    /// Borrow footer/schema declarations from this same checked preparation.
    /// No allocation, source read, checkpoint, reservation or owner clone is
    /// performed. Views and all borrowed strings/annotations remain tied to
    /// this borrow; copying them requires the caller's separate prior payment.
    /// Statistics/Page indexes and decoded/table-logical rows are not captured.
    pub fn footer_evidence(&self) -> super::FooterEvidence<'_> {
        super::FooterEvidence::new(
            &self.inner.metadata,
            self.inner.source.length,
            self.inner.source.footer_start,
        )
    }
    pub fn schema(&self) -> &SchemaDescriptor {
        self.inner.metadata.file_metadata().schema_descr()
    }
    /// Construct a value-only schema under the supplied original planning control.
    /// This performs no range I/O and retains no source or prepared metadata.
    pub fn owned_arrow_schema<C: PhysicalControl>(
        &self,
        control: &mut C,
    ) -> Result<Arc<super::schema::OwnedArrowSchema<C::Permit>>, C::Error> {
        super::schema::construct(self.inner.view(), control)
    }
    pub fn io_stats(&self) -> RangeIoStats {
        self.inner.source.stats()
    }
    /// Borrow a finite allocation ceiling from the already checked footer.
    /// This is not decoded-row evidence or permission to allocate/read rows.
    /// Actual complete traversal must still reconcile its emitted rows at EOF.
    pub fn physical_row_allocation_bound(&self) -> Option<u64> {
        let metadata = &self.inner.metadata;
        let declared = u64::try_from(metadata.file_metadata().num_rows()).ok()?;
        let mut total = 0u64;
        for (index, group) in metadata.row_groups().iter().enumerate() {
            // Missing optional ordinals do not define physical positions; the
            // checked reader's actual group/row counters do. A contradictory
            // explicit ordinal, however, cannot strengthen this bound.
            if group
                .ordinal()
                .is_some_and(|ordinal| usize::try_from(ordinal).ok() != Some(index))
            {
                return None;
            }
            total = total.checked_add(u64::try_from(group.num_rows()).ok()?)?;
        }
        (total == declared).then_some(total)
    }
    /// Quote the metadata-only ArrowReaderMetadata constructor from this SAME
    /// checked footer. Original preparation remains independently paid/owned.
    pub fn read_metadata_flat_owned_bytes<C: PhysicalControl>(
        &self,
        control: &mut C,
    ) -> Result<u64, C::Error> {
        super::read_metadata::quote::<C::Permit, Self, C>(&self.inner.view(), control)
    }
    /// Build no reader and perform no source/data read or second footer parse.
    /// A closed consumer must retain the view through all raw metadata/schema/
    /// Field aliases, not only until the producer's stop/join boundary.
    pub fn read_metadata_flat_owned<C: PhysicalControl>(
        &self,
        control: &mut C,
    ) -> Result<super::PhysicalReadMetadata<C::Permit, Self>, C::Error> {
        super::read_metadata::prepare(
            self.inner.view(),
            self.inner.metadata.clone(),
            self.clone(),
            control,
        )
    }
    /// Quote only the admitted schema-only constructor and its owner storage.
    /// It adds no data/decoder/source authority or allowance on clone.
    pub fn schema_only_bytes<C: PhysicalControl>(&self, control: &mut C) -> Result<u64, C::Error> {
        super::schema_only::quote::<C::Permit, Self, C>(&self.inner.view(), control)
    }
    /// Quote the explicit flat-owned schema profile, including plain DOUBLE.
    /// Existing schema_only_bytes keeps its previous scalar admission.
    pub fn schema_only_flat_owned_bytes<C: PhysicalControl>(
        &self,
        control: &mut C,
    ) -> Result<u64, C::Error> {
        super::schema_only::quote_flat_owned::<C::Permit, Self, C>(&self.inner.view(), control)
    }
    /// Explicit flat-owned schema construction under the original reservation.
    /// Its lease has the same mandatory schema-alias lifetime as schema_only.
    pub fn schema_only_flat_owned<C: PhysicalControl>(
        &self,
        control: &mut C,
    ) -> Result<super::PhysicalSchema<C::Permit, Self>, C::Error> {
        super::schema_only::prepare_flat_owned(self.inner.view(), self.clone(), control)
    }
    /// Construct a flat scalar schema under the supplied original control before
    /// any Arrow/schema clone allocation, including a zero-Row-Group file.
    /// Only the source-audited closed consumer may split out its explicit lease.
    pub fn schema_only<C: PhysicalControl>(
        &self,
        control: &mut C,
    ) -> Result<super::PhysicalSchema<C::Permit, Self>, C::Error> {
        super::schema_only::prepare(self.inner.view(), self.clone(), control)
    }
}
impl<S: ExactRangeSource, P, O> RangePreparedParquet<S, P, O> {
    /// Read the original scalar subset plus checked flat signed INT8 leaves.
    /// Only physical INT32 with explicit logical INTEGER(8,true) is added.
    /// All PLAIN values and dictionary entries must fit i8 before Arrow; nested
    /// INT8 and legacy-only INT_8 remain unsupported. Limits and lease duties
    /// are identical to `reader`; this grants no source or table-row authority.
    pub fn reader_with_flat_signed_int8<C: PhysicalControl<Error = S::Error>>(
        &self,
        selected: &[usize],
        batch_rows: usize,
        control: C,
    ) -> Result<RangeBatches<S, C, P, O>, C::Error>
    where
        C::Permit: Send + 'static,
    {
        Ok(RangeBatches {
            inner: Cursor::new_with_scalar_policy(
                Arc::clone(&self.inner),
                selected,
                batch_rows,
                control,
                RangeLoader {
                    limits: self.limits,
                    options: self.inner.options,
                },
                ScalarPolicy::CheckedFlatSignedInt8,
            )?,
        })
    }
    /// Explicit flat copied-output mode. It keeps unchanged checked decoding
    /// and joint ceilings, then prepays one aggregate output envelope per real
    /// Row Group. Each emitted lease shares that original debit through all
    /// retained batches/aliases. Only root Boolean/Int32/Int64/Float64/Utf8/Binary fields
    /// are admitted; no nested or virtual/empty projection is synthesized.
    pub fn reader_flat_owned<C: PhysicalControl<Error = S::Error>>(
        &self,
        selected: &[usize],
        batch_rows: usize,
        control: C,
    ) -> Result<RangeBatches<S, C, P, O>, C::Error>
    where
        C::Permit: Send + 'static,
    {
        Ok(RangeBatches {
            inner: Cursor::new_flat_owned(
                Arc::clone(&self.inner),
                selected,
                batch_rows,
                control,
                RangeLoader {
                    limits: self.limits,
                    options: self.inner.options,
                },
            )?,
        })
    }

    pub fn reader<C: PhysicalControl<Error = S::Error>>(
        &self,
        selected: &[usize],
        batch_rows: usize,
        control: C,
    ) -> Result<RangeBatches<S, C, P, O>, C::Error>
    where
        C::Permit: Send + 'static,
    {
        Ok(RangeBatches {
            inner: Cursor::new(
                Arc::clone(&self.inner),
                selected,
                batch_rows,
                control,
                RangeLoader {
                    limits: self.limits,
                    options: self.inner.options,
                },
            )?,
        })
    }
}
/// Schema-aware reader of the same checked columns. It retains the original
/// schema product and counts its full prior reservation in every joint helper
/// fence, without changing the ordinary range/captured reader profile.
type SchemaCursor<S, C, P, O, SP> = Cursor<RangeData<S>, C, P, O, SchemaLoader<S, P, O, SP>>;

pub struct SchemaRangeBatches<S, C: PhysicalControl, P, O, SP> {
    inner: SchemaCursor<S, C, P, O, SP>,
}
struct SchemaLoader<S, P, O, SP> {
    base: RangeLoader,
    schema: super::PhysicalSchema<SP, RangePreparedParquet<S, P, O>>,
}
impl<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>, P, O, SP>
    ColumnLoader<RangeData<S>, C> for SchemaLoader<S, P, O, SP>
where
    C::Permit: Send + 'static,
{
    fn metadata_allowance(&self) -> u64 {
        self.schema.bytes()
    }
    fn transient_allowance(&self) -> u64 {
        self.base.limits.transient_allowance()
    }
    fn load(
        &mut self,
        source: &RangeData<S>,
        chunk: &ColumnChunkMetaData,
        layout: ScalarLayout,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<CheckedColumn, C::Error> {
        self.base.load(source, chunk, layout, limits, control)
    }
    fn load_flat_owned(
        &mut self,
        source: &RangeData<S>,
        chunk: &ColumnChunkMetaData,
        layout: ScalarLayout,
        limits: &PhysicalLimits,
        control: &mut C,
    ) -> Result<CheckedColumn, C::Error> {
        self.base
            .load_flat_owned(source, chunk, layout, limits, control)
    }
}
impl<S: ExactRangeSource, P, O> RangePreparedParquet<S, P, O> {
    /// Explicit flat copied-output reader using the matching original schema
    /// lease; DOUBLE is admitted only by this named profile. All generic
    /// reader_with_schema calls retain their previous type admission.
    pub fn reader_with_schema_flat_owned<C: PhysicalControl<Error = S::Error>, SP>(
        &self,
        schema: super::PhysicalSchema<SP, Self>,
        selected: &[usize],
        batch_rows: usize,
        control: C,
    ) -> Result<SchemaRangeBatches<S, C, P, O, SP>, C::Error>
    where
        C::Permit: Send + 'static,
    {
        if !schema.is_flat_owned() {
            return Err(PhysicalError::Invalid("schema-only scalar profile"));
        }
        if !Arc::ptr_eq(&self.inner, &schema.source().inner) {
            return Err(PhysicalError::Invalid("schema-only prepared identity"));
        }
        Ok(SchemaRangeBatches {
            inner: Cursor::new_flat_owned(
                self.inner.clone(),
                selected,
                batch_rows,
                control,
                SchemaLoader {
                    base: RangeLoader {
                        limits: self.limits,
                        options: self.inner.options,
                    },
                    schema,
                },
            )?,
        })
    }
    /// Consume the matching original schema owner, accounting its overlap with
    /// Page/decoder state. Another prepared member cannot supply the schema.
    pub fn reader_with_schema<C: PhysicalControl<Error = S::Error>, SP>(
        &self,
        schema: super::PhysicalSchema<SP, Self>,
        selected: &[usize],
        batch_rows: usize,
        control: C,
    ) -> Result<SchemaRangeBatches<S, C, P, O, SP>, C::Error>
    where
        C::Permit: Send + 'static,
    {
        if schema.is_flat_owned() {
            return Err(PhysicalError::Invalid("schema-only scalar profile"));
        }
        if !Arc::ptr_eq(&self.inner, &schema.source().inner) {
            return Err(PhysicalError::Invalid("schema-only prepared identity"));
        }
        Ok(SchemaRangeBatches {
            inner: Cursor::new(
                self.inner.clone(),
                selected,
                batch_rows,
                control,
                SchemaLoader {
                    base: RangeLoader {
                        limits: self.limits,
                        options: self.inner.options,
                    },
                    schema,
                },
            )?,
        })
    }
}
impl<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>, P, O, SP>
    SchemaRangeBatches<S, C, P, O, SP>
where
    C::Permit: Send + 'static,
{
    pub fn stats(&self) -> PhysicalReadStats {
        self.inner.stats()
    }
    pub fn io_stats(&self) -> RangeIoStats {
        self.inner.source().stats()
    }
    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }
}
impl<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>, P, O, SP> Iterator
    for SchemaRangeBatches<S, C, P, O, SP>
where
    C::Permit: Send + 'static,
{
    type Item = Result<RangePhysicalBatch<S, C::Permit, P, O>, C::Error>;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner
            .next()
            .map(|result| result.map(|inner| RangePhysicalBatch { inner }))
    }
}

/// Explicit lease for all returned schema/array/buffer aliases, including after EOF
/// and producer drain. It retains the same prepared source and original grants.
pub struct RangeBatchLease<S, P, M, O> {
    _inner: BatchLease<RangeData<S>, P, M, O>,
}
pub struct RangePhysicalBatch<S, P, M, O> {
    inner: CursorBatch<RangeData<S>, P, M, O>,
}
impl<S, P, M, O> RangePhysicalBatch<S, P, M, O> {
    pub fn batch(&self) -> &RecordBatch {
        self.inner.batch()
    }
    pub fn first_physical_row(&self) -> u64 {
        self.inner.first_physical_row()
    }
    pub fn into_parts(self) -> (RecordBatch, u64, RangeBatchLease<S, P, M, O>) {
        let (batch, first_row, lease) = self.inner.into_parts();
        (batch, first_row, RangeBatchLease { _inner: lease })
    }
}
pub struct RangeBatches<S, C: PhysicalControl, P, O> {
    inner: Cursor<RangeData<S>, C, P, O, RangeLoader>,
}
impl<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>, P, O> RangeBatches<S, C, P, O>
where
    C::Permit: Send + 'static,
{
    pub fn stats(&self) -> PhysicalReadStats {
        self.inner.stats()
    }
    pub fn io_stats(&self) -> RangeIoStats {
        self.inner.source().stats()
    }
    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }
}
impl<S: ExactRangeSource, C: PhysicalControl<Error = S::Error>, P, O> Iterator
    for RangeBatches<S, C, P, O>
where
    C::Permit: Send + 'static,
{
    type Item = Result<RangePhysicalBatch<S, C::Permit, P, O>, C::Error>;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner
            .next()
            .map(|result| result.map(|inner| RangePhysicalBatch { inner }))
    }
}

#[cfg(test)]
#[path = "ranges_tests.rs"]
mod tests;
