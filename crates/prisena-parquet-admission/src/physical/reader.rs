//! Private checked Page plans into the public Arrow RowGroups interface.
use std::mem::{size_of, take};
use std::sync::Arc;

use arrow_array::RecordBatch;
use parquet::arrow::ProjectionMask;
use parquet::arrow::arrow_reader::ParquetRecordBatchReader;
use parquet::arrow::parquet_to_arrow_field_levels;
use parquet::bloom_filter::Sbbf;
use parquet::column::page::{Page, PageMetadata, PageReader};
use parquet::column::reader::ColumnReader;
use parquet::errors::ParquetError;
use parquet::file::metadata::{
    ColumnChunkMetaData, FileMetaData, ParquetMetaData, RowGroupMetaData,
};
use parquet::file::reader::{FileReader, RowGroupReader};
use parquet::record::reader::RowIter;
use parquet::schema::types::Type;

use super::levels::{self, Projection, ShapeSize};
use super::pages::{self, CheckedColumn, CheckedPage};
use super::payload::Work;
use super::prepared::PreparedView;
use super::scalar::{ScalarLayout, ScalarPolicy};
use super::{PhysicalControl, PhysicalError, PhysicalLimits, PreparedParquet};

type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;
#[cfg(test)]
thread_local! { static ARROW_HANDOFFS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
pub(super) fn arrow_handoffs() -> usize {
    ARROW_HANDOFFS.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! { static ARROW_BATCH_HANDOFFS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
pub(super) fn arrow_batch_handoffs() -> usize {
    ARROW_BATCH_HANDOFFS.with(std::cell::Cell::get)
}

/// Factual decoded counts plus the reader's conservative shared-ledger peak.
/// work_steps includes charged scanner work and bounded Arrow-unit allowances;
/// it is not measured CPU instructions. Peak covers held metadata and this read
/// scope, excluding preparation's already-drained transient scope and caller copies.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PhysicalReadStats {
    pub rows: usize,
    pub batches: usize,
    pub row_groups: usize,
    pub column_chunks: usize,
    pub pages: usize,
    pub physical_values: usize,
    pub decoded_bytes: u64,
    pub dictionary_bytes: u64,
    pub expanded_binary_bytes: u64,
    pub work_steps: usize,
    pub peak_working_bytes_upper_bound: u64,
}
fn add<E>(a: u64, b: u64) -> std::result::Result<u64, PhysicalError<E>> {
    a.checked_add(b)
        .ok_or(PhysicalError::Limit("working-size-overflow"))
}
fn mul<E>(a: u64, b: u64) -> std::result::Result<u64, PhysicalError<E>> {
    a.checked_mul(b)
        .ok_or(PhysicalError::Limit("working-size-overflow"))
}
fn number<E>(value: i64, axis: &'static str) -> std::result::Result<usize, PhysicalError<E>> {
    usize::try_from(value).map_err(|_| PhysicalError::Invalid(axis))
}
fn total<E>(
    a: usize,
    b: usize,
    axis: &'static str,
) -> std::result::Result<usize, PhysicalError<E>> {
    a.checked_add(b).ok_or(PhysicalError::Limit(axis))
}
fn joint<E>(
    metadata: u64,
    scan: u64,
    arrow: u64,
    limits: &PhysicalLimits,
) -> std::result::Result<u64, PhysicalError<E>> {
    let sum = add(add(metadata, scan)?, arrow)?;
    if sum > limits.max_working_bytes {
        return Err(PhysicalError::Limit("joint-working-bytes"));
    }
    Ok(sum)
}
struct ScanSize {
    allowance: u64,
    values: usize,
}
/// No Page/projection vectors or Arrow objects are constructed by this pass.
fn scan_size<C: PhysicalControl>(
    prepared: &PreparedView<'_>,
    selected: &[usize],
    shape: ShapeSize,
    work: &mut Work,
    control: &mut C,
) -> Result<ScanSize, C> {
    let mut peak = 0u64;
    let mut file_values = 0usize;
    for group in prepared.metadata.row_groups() {
        let mut decoded = 0u64;
        let mut stored = 0u64;
        let mut values = 0usize;
        for &index in selected {
            work.step(1, control)?;
            let column = group
                .columns()
                .get(index)
                .ok_or(PhysicalError::Invalid("selected-column"))?;
            decoded = add(
                decoded,
                number(column.uncompressed_size(), "column-size")? as u64,
            )?;
            stored = add(
                stored,
                number(column.compressed_size(), "column-size")? as u64,
            )?;
            values = total(
                values,
                number(column.num_values(), "column-values")?,
                "column-values",
            )?;
        }
        file_values = total(file_values, values, "column-values")?;
        if file_values > prepared.limits.max_column_values {
            return Err(PhysicalError::Limit("column-values"));
        }
        // Each Page consumes at least one byte; using the byte count itself is
        // a deliberately loose Page-vector upper bound, not a header-size guess.
        let pages = stored.min(prepared.limits.max_pages as u64);
        let page_slots = mul(
            pages,
            (2 * size_of::<CheckedPage>() + 5 * size_of::<usize>()) as u64,
        )?;
        let column_slots = mul(
            selected.len() as u64,
            (2 * size_of::<CheckedColumn>() + 128) as u64,
        )?;
        let mut scope = add(mul(decoded, 4)?, mul(values as u64, 32)?)?;
        scope = add(scope, page_slots)?;
        scope = add(scope, column_slots)?;
        peak = peak.max(scope);
    }
    let header = crate::page_header_allocation_bytes(prepared.limits.max_header_bytes as u64)
        .map_err(|_| PhysicalError::Limit("header-working-bytes"))? as u64;
    let allowance = add(
        add(add(peak, shape.owned_allowance()?)?, header)?,
        64 * 1024,
    )?;
    Ok(ScanSize {
        allowance,
        values: file_values,
    })
}
fn arrow_size<E>(
    shape: ShapeSize,
    values: usize,
    expanded: u64,
    dictionary_bytes: u64,
    dictionary_values: u64,
) -> std::result::Result<u64, PhysicalError<E>> {
    // Conservative overlapping storage for reader level/value buffers, binary
    // expansion/copies, dictionary state, schema/FieldLevels and one live batch.
    // These logical accounts are checked against independent allocator peaks;
    // they do not purport to measure RSS or allocator implementation metadata.
    let mut size = 64 * 1024;
    size = add(size, mul(values as u64, 512)?)?;
    size = add(size, mul(expanded, 8)?)?;
    size = add(size, mul(dictionary_bytes, 8)?)?;
    size = add(size, mul(dictionary_values, 64)?)?;
    size = add(size, mul(shape.nodes as u64, 4096)?)?;
    add(size, mul(shape.names as u64, 32)?)
}
struct ColumnPages {
    column: usize,
    pages: Arc<Vec<CheckedPage>>,
}
// Parquet provides the public low-level RowGroups implementation for
// Arc<dyn FileReader>. These adapters contain checked pages only: no source
// reader, path, serialized decoder, row iterator or unchecked column route.
struct CheckedGroups {
    metadata: Arc<ParquetMetaData>,
    columns: Vec<ColumnPages>,
}
impl FileReader for CheckedGroups {
    fn metadata(&self) -> &ParquetMetaData {
        self.metadata.as_ref()
    }
    fn num_row_groups(&self) -> usize {
        1
    }
    fn get_row_group(&self, index: usize) -> parquet::errors::Result<Box<dyn RowGroupReader + '_>> {
        if index != 0 {
            return Err(ParquetError::General("unknown checked row group".into()));
        }
        Ok(Box::new(CheckedGroup { owner: self }))
    }
    fn get_row_iter(&self, _: Option<Type>) -> parquet::errors::Result<RowIter<'_>> {
        Err(ParquetError::General(
            "raw row interface is unavailable".into(),
        ))
    }
}
struct CheckedGroup<'a> {
    owner: &'a CheckedGroups,
}
impl RowGroupReader for CheckedGroup<'_> {
    fn metadata(&self) -> &RowGroupMetaData {
        &self.owner.metadata.row_groups()[0]
    }
    fn num_columns(&self) -> usize {
        self.metadata().num_columns()
    }
    fn get_column_page_reader(&self, index: usize) -> parquet::errors::Result<Box<dyn PageReader>> {
        let column = self
            .owner
            .columns
            .iter()
            .find(|column| column.column == index)
            .ok_or_else(|| ParquetError::General("column absent from checked projection".into()))?;
        Ok(Box::new(CheckedPages {
            pages: Arc::clone(&column.pages),
            at: 0,
        }))
    }
    fn get_column_reader(&self, _: usize) -> parquet::errors::Result<ColumnReader> {
        Err(ParquetError::General(
            "unchecked column interface is unavailable".into(),
        ))
    }
    fn get_column_bloom_filter(&self, _: usize) -> Option<&Sbbf> {
        None
    }
    fn get_row_iter(&self, _: Option<Type>) -> parquet::errors::Result<RowIter<'_>> {
        Err(ParquetError::General(
            "raw row interface is unavailable".into(),
        ))
    }
}
struct CheckedPages {
    pages: Arc<Vec<CheckedPage>>,
    at: usize,
}
impl Iterator for CheckedPages {
    type Item = parquet::errors::Result<Page>;
    fn next(&mut self) -> Option<Self::Item> {
        self.get_next_page().transpose()
    }
}
impl PageReader for CheckedPages {
    fn get_next_page(&mut self) -> parquet::errors::Result<Option<Page>> {
        let page = self.pages.get(self.at).map(|page| page.page.clone());
        if page.is_some() {
            self.at += 1;
        }
        Ok(page)
    }
    fn peek_next_page(&mut self) -> parquet::errors::Result<Option<PageMetadata>> {
        Ok(self.pages.get(self.at).map(|page| {
            let dictionary = page.page.is_dictionary_page();
            PageMetadata {
                num_rows: (!dictionary).then_some(page.num_rows as usize),
                num_levels: (!dictionary).then_some(page.page.num_values() as usize),
                is_dict: dictionary,
            }
        }))
    }
    fn skip_next_page(&mut self) -> parquet::errors::Result<()> {
        if self.at < self.pages.len() {
            self.at += 1;
        }
        Ok(())
    }
    fn at_record_boundary(&mut self) -> parquet::errors::Result<bool> {
        // All Data Pages have been fully checked and start at rep=0; the only
        // non-data Page is the initial dictionary. There is no hidden file read.
        Ok(true)
    }
}
fn groups<E>(
    prepared: &PreparedView<'_>,
    index: usize,
    rows: usize,
    projection: &Projection,
    columns: &mut [CheckedColumn],
) -> std::result::Result<Arc<dyn FileReader>, PhysicalError<E>> {
    let mut plans = Vec::new();
    plans
        .try_reserve_exact(columns.len())
        .map_err(|_| PhysicalError::Allocation)?;
    for (leaf, column) in projection.leaves.iter().zip(columns) {
        plans.push(ColumnPages {
            column: leaf.column,
            pages: Arc::new(take(&mut column.pages)),
        });
    }
    // A scope view of the one original RG, not a second footer interpretation.
    // Sharing its admitted schema and cloning its metadata stay under the extra
    // metadata allowance. No embedded Arrow hint enters this interface.
    let mut row_groups = Vec::new();
    row_groups
        .try_reserve_exact(1)
        .map_err(|_| PhysicalError::Allocation)?;
    row_groups.push(prepared.metadata.row_groups()[index].clone());
    let original = prepared.metadata.file_metadata();
    let file = FileMetaData::new(
        original.version(),
        rows as i64,
        None,
        None,
        original.schema_descr_ptr(),
        None,
    );
    let metadata = Arc::new(ParquetMetaData::new(file, row_groups));
    if metadata.memory_size() as u64 > prepared.metadata_allowance {
        return Err(PhysicalError::Limit("row-group-view-capacity"));
    }
    Ok(Arc::new(CheckedGroups {
        metadata,
        columns: plans,
    }))
}
/// Common synchronous decoder state. It owns no source borrow; a caller
/// supplies the same prepared view only while opening a Row Group.
pub(super) struct ReadState<P> {
    work: Work,
    shape: ShapeSize,
    scan: ScanSize,
    projection: Projection,
    stats: PhysicalReadStats,
    dictionary_values: usize,
    batch_rows: usize,
    _scan_permit: P,
}

pub(super) struct GroupState<P> {
    reader: ParquetRecordBatchReader,
    _group_plan: Arc<dyn FileReader>,
    _field_levels: parquet::arrow::FieldLevels,
    _columns: Vec<CheckedColumn>,
    expected_rows: usize,
    rows: usize,
    done: bool,
    arrow_allowance: u64,
    expanded_binary: u64,
    _arrow_permit: P,
}

impl<P> GroupState<P> {
    pub(super) fn rows(&self) -> usize {
        self.rows
    }

    pub(super) fn expected_rows(&self) -> usize {
        self.expected_rows
    }

    pub(super) fn arrow_allowance(&self) -> u64 {
        self.arrow_allowance
    }
}

impl<P> ReadState<P> {
    pub(super) fn new<C: PhysicalControl<Permit = P>>(
        prepared: &PreparedView<'_>,
        selected_leaves: &[usize],
        batch_rows: usize,
        control: &mut C,
    ) -> Result<Self, C> {
        Self::new_with_scalar_policy(
            prepared,
            selected_leaves,
            batch_rows,
            ScalarPolicy::Original,
            control,
        )
    }

    pub(super) fn new_with_scalar_policy<C: PhysicalControl<Permit = P>>(
        prepared: &PreparedView<'_>,
        selected_leaves: &[usize],
        batch_rows: usize,
        scalar_policy: ScalarPolicy,
        control: &mut C,
    ) -> Result<Self, C> {
        Self::new_profile(
            prepared,
            selected_leaves,
            batch_rows,
            control,
            false,
            scalar_policy,
        )
    }
    pub(super) fn new_flat_owned<C: PhysicalControl<Permit = P>>(
        prepared: &PreparedView<'_>,
        selected_leaves: &[usize],
        batch_rows: usize,
        control: &mut C,
    ) -> Result<Self, C> {
        Self::new_profile(
            prepared,
            selected_leaves,
            batch_rows,
            control,
            true,
            ScalarPolicy::Original,
        )
    }
    fn new_profile<C: PhysicalControl<Permit = P>>(
        prepared: &PreparedView<'_>,
        selected_leaves: &[usize],
        batch_rows: usize,
        control: &mut C,
        flat_owned: bool,
        scalar_policy: ScalarPolicy,
    ) -> Result<Self, C> {
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        if batch_rows == 0 || batch_rows > prepared.limits.max_batch_rows {
            return Err(PhysicalError::Limit("batch-rows"));
        }
        let mut work = Work::new(prepared.limits.max_work_steps);
        let estimate = if flat_owned {
            levels::estimate_flat_owned_with_options
        } else {
            levels::estimate_with_options
        };
        let shape = estimate(
            prepared.schema(),
            selected_leaves,
            &prepared.limits,
            scalar_policy,
            &mut work,
            control,
            prepared.options,
        )?;
        let scan = scan_size(prepared, selected_leaves, shape, &mut work, control)?;
        let peak = joint(
            prepared.metadata_allowance,
            scan.allowance,
            0,
            &prepared.limits,
        )?;
        let scan_permit = control
            .reserve(scan.allowance)
            .map_err(PhysicalError::Interrupted)?;
        let build = if flat_owned {
            levels::build_flat_owned_with_options
        } else {
            levels::build_with_options
        };
        let projection = build(
            prepared.schema(),
            selected_leaves,
            shape,
            scalar_policy,
            &mut work,
            control,
            prepared.options,
        )?;
        Ok(Self {
            work,
            shape,
            scan,
            projection,
            stats: PhysicalReadStats {
                peak_working_bytes_upper_bound: peak,
                ..PhysicalReadStats::default()
            },
            dictionary_values: 0,
            batch_rows,
            _scan_permit: scan_permit,
        })
    }

    pub(super) fn require_flat<C: PhysicalControl<Permit = P>>(
        &mut self,
        prepared: &PreparedView<'_>,
        control: &mut C,
    ) -> Result<(), C> {
        self.work.step(self.projection.leaves.len(), control)?;
        super::flat_owned::require_flat(prepared.schema(), &self.projection.leaves)
    }

    pub(super) fn flat_output_bytes<C: PhysicalControl>(
        &self,
        prepared: &PreparedView<'_>,
        group: &GroupState<P>,
    ) -> Result<u64, C> {
        super::flat_owned::group_copy_bytes(
            prepared.schema(),
            &self.projection.leaves,
            group.expected_rows,
            self.batch_rows,
            group.expanded_binary,
        )
    }

    pub(super) fn copy_flat_batch<C: PhysicalControl<Permit = P>>(
        &mut self,
        batch: &RecordBatch,
        remaining: usize,
        control: &mut C,
    ) -> Result<RecordBatch, C> {
        if batch.num_rows() != remaining.min(self.batch_rows) || batch.num_rows() == 0 {
            return Err(PhysicalError::Invalid("flat-owned-batch-rows"));
        }
        self.work.step(
            batch
                .num_rows()
                .checked_mul(batch.num_columns())
                .and_then(|n| n.checked_mul(2))
                .ok_or(PhysicalError::Limit("flat-output-work"))?,
            control,
        )?;
        self.work
            .step(super::flat_owned::copy_work(batch)?, control)?;
        super::flat_owned::copy_batch(batch, control)
    }

    pub(super) fn scan_allowance(&self) -> u64 {
        self.scan.allowance
    }

    pub(super) fn stats(&self) -> PhysicalReadStats {
        let mut stats = self.stats;
        stats.work_steps = self.work.steps();
        stats
    }

    pub(super) fn admit_retention<C: PhysicalControl>(
        &mut self,
        prepared: &PreparedView<'_>,
        held_arrow: u64,
        retained: u64,
    ) -> Result<(), C> {
        let peak = joint(
            prepared.metadata_allowance,
            self.scan.allowance,
            add(held_arrow, retained)?,
            &prepared.limits,
        )?;
        self.stats.peak_working_bytes_upper_bound =
            self.stats.peak_working_bytes_upper_bound.max(peak);
        Ok(())
    }

    pub(super) fn open_group_with<C: PhysicalControl<Permit = P>>(
        &mut self,
        prepared: &PreparedView<'_>,
        group_index: usize,
        retained: u64,
        control: &mut C,
        mut load_column: impl FnMut(
            &ColumnChunkMetaData,
            ScalarLayout,
            &PhysicalLimits,
            &mut C,
        ) -> Result<CheckedColumn, C>,
    ) -> Result<GroupState<P>, C> {
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        self.admit_retention::<C>(prepared, 0, retained)?;
        let group = prepared
            .metadata
            .row_groups()
            .get(group_index)
            .ok_or(PhysicalError::Invalid("row-group-index"))?;
        let expected_rows = number(group.num_rows(), "row-group-rows")?;
        let mut columns = Vec::new();
        columns
            .try_reserve_exact(self.projection.leaves.len())
            .map_err(|_| PhysicalError::Allocation)?;
        let mut owned = self.projection.owned_bytes();
        let mut group_values = 0usize;
        let mut group_expanded = 0u64;
        let mut group_dictionary_bytes = 0u64;
        let mut group_dictionary_values = 0u64;
        for leaf in &self.projection.leaves {
            let mut limits = prepared.limits;
            limits.max_pages = limits
                .max_pages
                .checked_sub(self.stats.pages)
                .ok_or(PhysicalError::Limit("pages"))?;
            limits.max_decoded_bytes = limits
                .max_decoded_bytes
                .checked_sub(self.stats.decoded_bytes as usize)
                .ok_or(PhysicalError::Limit("decoded-bytes"))?;
            limits.max_dictionary_bytes = limits
                .max_dictionary_bytes
                .checked_sub(self.stats.dictionary_bytes as usize)
                .ok_or(PhysicalError::Limit("dictionary-bytes"))?;
            limits.max_dictionary_values = limits
                .max_dictionary_values
                .checked_sub(self.dictionary_values)
                .ok_or(PhysicalError::Limit("dictionary-values"))?;
            limits.max_expanded_binary_bytes = limits
                .max_expanded_binary_bytes
                .checked_sub(self.stats.expanded_binary_bytes as usize)
                .ok_or(PhysicalError::Limit("expanded-binary"))?;
            limits.max_work_steps = limits
                .max_work_steps
                .checked_sub(self.work.steps())
                .ok_or(PhysicalError::Limit("work"))?;
            let chunk = group
                .columns()
                .get(leaf.column)
                .ok_or(PhysicalError::Invalid("selected-column"))?;
            let column = load_column(chunk, leaf.layout, &limits, control)?;
            self.work.step(column.work_steps, control)?;
            self.stats.pages = total(self.stats.pages, column.pages.len(), "pages")?;
            self.stats.physical_values = total(
                self.stats.physical_values,
                column.levels.len(),
                "physical-values",
            )?;
            self.stats.decoded_bytes = add(self.stats.decoded_bytes, column.decoded_bytes)?;
            self.stats.dictionary_bytes =
                add(self.stats.dictionary_bytes, column.dictionary_bytes)?;
            self.stats.expanded_binary_bytes = add(
                self.stats.expanded_binary_bytes,
                column.expanded_binary_bytes,
            )?;
            self.dictionary_values = total(
                self.dictionary_values,
                column.dictionary_values as usize,
                "dictionary-values",
            )?;
            group_values = total(group_values, column.levels.len(), "physical-values")?;
            group_expanded = add(group_expanded, column.expanded_binary_bytes)?;
            group_dictionary_bytes = add(group_dictionary_bytes, column.dictionary_bytes)?;
            group_dictionary_values = add(group_dictionary_values, column.dictionary_values)?;
            owned = add(owned, column.owned_bytes)?;
            columns.push(column);
        }
        owned = add(
            owned,
            (columns.capacity() * size_of::<CheckedColumn>()) as u64,
        )?;
        if owned > self.scan.allowance {
            return Err(PhysicalError::Limit("scan-capacity"));
        }
        levels::align(
            &self.projection,
            &columns,
            expected_rows,
            &prepared.limits,
            &mut self.work,
            control,
        )?;
        let arrow_allowance = add(
            arrow_size(
                self.shape,
                group_values,
                group_expanded,
                group_dictionary_bytes,
                group_dictionary_values,
            )?,
            prepared.metadata_allowance,
        )?;
        let peak = joint(
            prepared.metadata_allowance,
            self.scan.allowance,
            add(arrow_allowance, retained)?,
            &prepared.limits,
        )?;
        self.stats.peak_working_bytes_upper_bound =
            self.stats.peak_working_bytes_upper_bound.max(peak);
        let arrow_permit = control
            .reserve(arrow_allowance)
            .map_err(PhysicalError::Interrupted)?;
        // All three constructors occur only after complete shape + cross-
        // column alignment, under the overlapping scan/Arrow reservations.
        self.work.step(
            self.shape
                .nodes
                .saturating_mul(64)
                .saturating_add(group_values.saturating_mul(4))
                .saturating_add(group_expanded as usize),
            control,
        )?;
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        #[cfg(test)]
        ARROW_HANDOFFS.with(|count| count.set(count.get() + 1));
        let field_levels = parquet_to_arrow_field_levels(
            prepared.schema(),
            ProjectionMask::leaves(
                prepared.schema(),
                self.projection.leaves.iter().map(|leaf| leaf.column),
            ),
            None,
        )
        .map_err(|_| PhysicalError::Invalid("arrow-field-levels"))?;
        let group_plan = groups(
            prepared,
            group_index,
            expected_rows,
            &self.projection,
            &mut columns,
        )?;
        let result = ParquetRecordBatchReader::try_new_with_row_groups(
            &field_levels,
            &group_plan,
            self.batch_rows,
            None,
        );
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let reader = result.map_err(|_| PhysicalError::Invalid("arrow-reader"))?;
        Ok(GroupState {
            reader,
            _group_plan: group_plan,
            _field_levels: field_levels,
            _columns: columns,
            expected_rows,
            rows: 0,
            done: false,
            arrow_allowance,
            expanded_binary: group_expanded,
            _arrow_permit: arrow_permit,
        })
    }

    pub(super) fn next_in_group<C: PhysicalControl<Permit = P>>(
        &mut self,
        group: &mut GroupState<P>,
        control: &mut C,
    ) -> Result<Option<RecordBatch>, C> {
        if group.done {
            return Ok(None);
        }
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        #[cfg(test)]
        ARROW_BATCH_HANDOFFS.with(|count| count.set(count.get() + 1));
        let next = group.reader.next();
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let Some(batch) = next else {
            if group.rows != group.expected_rows {
                return Err(PhysicalError::Invalid("decoded-row-count"));
            }
            group.done = true;
            self.stats.row_groups += 1;
            self.stats.column_chunks = total(
                self.stats.column_chunks,
                self.projection.leaves.len(),
                "column-count",
            )?;
            return Ok(None);
        };
        let batch = batch.map_err(|_| PhysicalError::Invalid("arrow-batch"))?;
        if batch.num_rows() > self.batch_rows
            || batch.get_array_memory_size() as u64 > group.arrow_allowance
        {
            return Err(PhysicalError::Limit("batch-capacity"));
        }
        group.rows = total(group.rows, batch.num_rows(), "row-count")?;
        if group.rows > group.expected_rows {
            return Err(PhysicalError::Invalid("decoded-row-count"));
        }
        self.work.step(batch.num_rows(), control)?;
        self.stats.rows = total(self.stats.rows, batch.num_rows(), "row-count")?;
        self.stats.batches = total(self.stats.batches, 1, "batch-count")?;
        Ok(Some(batch))
    }

    pub(super) fn finish<C: PhysicalControl>(
        &self,
        prepared: &PreparedView<'_>,
        control: &mut C,
    ) -> Result<PhysicalReadStats, C> {
        if self.stats.physical_values != self.scan.values
            || self.stats.rows != number(prepared.metadata.file_metadata().num_rows(), "file-rows")?
        {
            return Err(PhysicalError::Invalid("decoded-file-counts"));
        }
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        Ok(self.stats())
    }
}

impl<P> PreparedParquet<'_, P> {
    /// Decode the complete requested physical projection, one RG at a time.
    /// The visitor must not retain batch/array/buffer Arcs without an independent
    /// covering caller permit; borrowed RecordBatch alone cannot enforce that.
    /// The current control is available while the batch is alive so semantic
    /// copies can share its reservation ledger and cooperative checkpoints.
    pub fn visit_batches<C: PhysicalControl>(
        &self,
        selected_leaves: &[usize],
        batch_rows: usize,
        control: &mut C,
        mut visitor: impl FnMut(&RecordBatch, &mut C) -> std::result::Result<(), C::Error>,
    ) -> Result<PhysicalReadStats, C> {
        let view = self.view();
        let mut state = ReadState::new(&view, selected_leaves, batch_rows, control)?;
        for group_index in 0..self.metadata.num_row_groups() {
            let mut group = state.open_group_with(
                &view,
                group_index,
                0,
                control,
                |chunk, layout, limits, control| {
                    pages::scan_column_with_options(
                        self.source,
                        chunk,
                        layout,
                        limits,
                        self.options,
                        control,
                    )
                },
            )?;
            while let Some(batch) = state.next_in_group(&mut group, control)? {
                visitor(&batch, control).map_err(PhysicalError::Interrupted)?;
                control.checkpoint().map_err(PhysicalError::Interrupted)?;
            }
        }
        state.finish(&view, control)
    }
}

#[cfg(test)]
#[path = "reader_tests.rs"]
mod tests;
