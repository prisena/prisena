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
use parquet::file::metadata::{FileMetaData, ParquetMetaData, RowGroupMetaData};
use parquet::file::reader::{FileReader, RowGroupReader};
use parquet::record::reader::RowIter;
use parquet::schema::types::Type;

use super::levels::{self, Projection, ShapeSize};
use super::pages::{self, CheckedColumn, CheckedPage};
use super::payload::Work;
use super::{PhysicalControl, PhysicalError, PhysicalLimits, PreparedParquet};

type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;
#[cfg(test)]
thread_local! { static ARROW_HANDOFFS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
fn arrow_handoffs() -> usize {
    ARROW_HANDOFFS.with(std::cell::Cell::get)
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
fn scan_size<C: PhysicalControl, P>(
    prepared: &PreparedParquet<'_, P>,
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
fn groups<E, P>(
    prepared: &PreparedParquet<'_, P>,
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
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        if batch_rows == 0 || batch_rows > self.limits.max_batch_rows {
            return Err(PhysicalError::Limit("batch-rows"));
        }
        let mut work = Work::new(self.limits.max_work_steps);
        let shape = levels::estimate(
            self.schema(),
            selected_leaves,
            &self.limits,
            &mut work,
            control,
        )?;
        let scan = scan_size(self, selected_leaves, shape, &mut work, control)?;
        let peak = joint(self.metadata_allowance, scan.allowance, 0, &self.limits)?;
        let scan_permit = control
            .reserve(scan.allowance)
            .map_err(PhysicalError::Interrupted)?;
        let projection = levels::build(self.schema(), selected_leaves, shape, &mut work, control)?;
        let mut stats = PhysicalReadStats {
            peak_working_bytes_upper_bound: peak,
            ..PhysicalReadStats::default()
        };
        let mut dictionary_values = 0usize;
        for (group_index, group) in self.metadata.row_groups().iter().enumerate() {
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            let expected_rows = number(group.num_rows(), "row-group-rows")?;
            let mut columns = Vec::new();
            columns
                .try_reserve_exact(projection.leaves.len())
                .map_err(|_| PhysicalError::Allocation)?;
            let mut owned = projection.owned_bytes();
            let mut group_values = 0usize;
            let mut group_expanded = 0u64;
            let mut group_dictionary_bytes = 0u64;
            let mut group_dictionary_values = 0u64;
            for leaf in &projection.leaves {
                let mut limits = self.limits;
                limits.max_pages = limits
                    .max_pages
                    .checked_sub(stats.pages)
                    .ok_or(PhysicalError::Limit("pages"))?;
                limits.max_decoded_bytes = limits
                    .max_decoded_bytes
                    .checked_sub(stats.decoded_bytes as usize)
                    .ok_or(PhysicalError::Limit("decoded-bytes"))?;
                limits.max_dictionary_bytes = limits
                    .max_dictionary_bytes
                    .checked_sub(stats.dictionary_bytes as usize)
                    .ok_or(PhysicalError::Limit("dictionary-bytes"))?;
                limits.max_dictionary_values = limits
                    .max_dictionary_values
                    .checked_sub(dictionary_values)
                    .ok_or(PhysicalError::Limit("dictionary-values"))?;
                limits.max_expanded_binary_bytes = limits
                    .max_expanded_binary_bytes
                    .checked_sub(stats.expanded_binary_bytes as usize)
                    .ok_or(PhysicalError::Limit("expanded-binary"))?;
                limits.max_work_steps = limits
                    .max_work_steps
                    .checked_sub(work.steps())
                    .ok_or(PhysicalError::Limit("work"))?;
                let chunk = group
                    .columns()
                    .get(leaf.column)
                    .ok_or(PhysicalError::Invalid("selected-column"))?;
                let column = pages::scan_column(self.source, chunk, leaf.text, &limits, control)?;
                work.step(column.work_steps, control)?;
                stats.pages = total(stats.pages, column.pages.len(), "pages")?;
                stats.physical_values = total(
                    stats.physical_values,
                    column.levels.len(),
                    "physical-values",
                )?;
                stats.decoded_bytes = add(stats.decoded_bytes, column.decoded_bytes)?;
                stats.dictionary_bytes = add(stats.dictionary_bytes, column.dictionary_bytes)?;
                stats.expanded_binary_bytes =
                    add(stats.expanded_binary_bytes, column.expanded_binary_bytes)?;
                dictionary_values = total(
                    dictionary_values,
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
            if owned > scan.allowance {
                return Err(PhysicalError::Limit("scan-capacity"));
            }
            levels::align(
                &projection,
                &columns,
                expected_rows,
                &self.limits,
                &mut work,
                control,
            )?;
            let arrow_allowance = add(
                arrow_size(
                    shape,
                    group_values,
                    group_expanded,
                    group_dictionary_bytes,
                    group_dictionary_values,
                )?,
                self.metadata_allowance,
            )?;
            let peak = joint(
                self.metadata_allowance,
                scan.allowance,
                arrow_allowance,
                &self.limits,
            )?;
            stats.peak_working_bytes_upper_bound = stats.peak_working_bytes_upper_bound.max(peak);
            let arrow_permit = control
                .reserve(arrow_allowance)
                .map_err(PhysicalError::Interrupted)?;
            // All three constructors occur only after complete shape + cross-
            // column alignment, under the overlapping scan/Arrow reservations.
            work.step(
                shape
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
                self.schema(),
                ProjectionMask::leaves(
                    self.schema(),
                    projection.leaves.iter().map(|leaf| leaf.column),
                ),
                None,
            )
            .map_err(|_| PhysicalError::Invalid("arrow-field-levels"))?;
            let group_plan = groups(self, group_index, expected_rows, &projection, &mut columns)?;
            let result = ParquetRecordBatchReader::try_new_with_row_groups(
                &field_levels,
                &group_plan,
                batch_rows,
                None,
            );
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            let mut reader = result.map_err(|_| PhysicalError::Invalid("arrow-reader"))?;
            let mut group_rows = 0usize;
            loop {
                control.checkpoint().map_err(PhysicalError::Interrupted)?;
                let next = reader.next();
                control.checkpoint().map_err(PhysicalError::Interrupted)?;
                let Some(batch) = next else {
                    break;
                };
                let batch = batch.map_err(|_| PhysicalError::Invalid("arrow-batch"))?;
                if batch.num_rows() > batch_rows
                    || batch.get_array_memory_size() as u64 > arrow_allowance
                {
                    return Err(PhysicalError::Limit("batch-capacity"));
                }
                group_rows = total(group_rows, batch.num_rows(), "row-count")?;
                if group_rows > expected_rows {
                    return Err(PhysicalError::Invalid("decoded-row-count"));
                }
                work.step(batch.num_rows(), control)?;
                visitor(&batch, control).map_err(PhysicalError::Interrupted)?;
                control.checkpoint().map_err(PhysicalError::Interrupted)?;
                stats.rows = total(stats.rows, batch.num_rows(), "row-count")?;
                stats.batches = total(stats.batches, 1, "batch-count")?;
                drop(batch);
            }
            if group_rows != expected_rows {
                return Err(PhysicalError::Invalid("decoded-row-count"));
            }
            stats.row_groups += 1;
            stats.column_chunks =
                total(stats.column_chunks, projection.leaves.len(), "column-count")?;
            drop(reader);
            drop(group_plan);
            drop(field_levels);
            drop(arrow_permit);
            drop(columns);
        }
        if stats.physical_values != scan.values
            || stats.rows != number(self.metadata.file_metadata().num_rows(), "file-rows")?
        {
            return Err(PhysicalError::Invalid("decoded-file-counts"));
        }
        stats.work_steps = work.steps();
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        drop(projection);
        drop(scan_permit);
        Ok(stats)
    }
}

#[cfg(test)]
#[path = "reader_tests.rs"]
mod tests;
