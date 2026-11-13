//! Named CURRENT-funded retained Parquet Quick Look construction. Only this
//! private leaf component borrows its sealed capture's Subject; no getter or
//! callback can extract that Subject, metadata/Schema/Field Arc or reader.
use super::*;
use prisena_plugin_parquet_wire::quick_look::funded::{
    FundedQuickLookAccount as WireFundedQuickLookAccount, QuickLookProjectionFailure as Failure,
    QuickLookProjectionFunding,
};
use std::alloc::Layout;

pub struct FundedParquetQuickLook<L> {
    value: WireFundedQuickLookAccount<L>,
    _loans: Vec<L>,
    _backing: Option<L>,
}
impl<L> FundedParquetQuickLook<L> {
    pub fn account(&self) -> &QuickLookAccount {
        self.value.account()
    }
}
type Result<T, E> = std::result::Result<T, Failure<E>>;
fn add<E>(a: usize, b: usize) -> Result<usize, E> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Failure::Arithmetic)
}
fn mul<E>(a: usize, b: usize) -> Result<usize, E> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Failure::Arithmetic)
}
fn array<T, E>(n: usize) -> Result<Layout, E> {
    Layout::array::<T>(n).map_err(|_| Failure::Arithmetic)
}
trait Quote {
    type Error;
    fn pay(&mut self, layout: Layout) -> Result<(), Self::Error>;
    fn live(&self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn text(&mut self, n: usize) -> Result<(), Self::Error> {
        self.pay(array::<u8, _>(n)?)
    }
}
struct Invoice<'a, F: QuickLookProjectionFunding> {
    funding: &'a F,
    loans: Vec<F::Loan>,
    backing: Option<F::Loan>,
}
impl<'a, F: QuickLookProjectionFunding> Invoice<'a, F> {
    fn new(funding: &'a F) -> Self {
        Self {
            funding,
            loans: Vec::new(),
            backing: None,
        }
    }
}
impl<F: QuickLookProjectionFunding> Quote for Invoice<'_, F> {
    type Error = F::Error;
    fn live(&self) -> Result<(), Self::Error> {
        self.funding.check_live().map_err(Failure::Owner)
    }
    fn pay(&mut self, layout: Layout) -> Result<(), Self::Error> {
        if layout.size() == 0 {
            return Ok(());
        }
        self.live()?;
        if self.loans.len() == self.loans.capacity() {
            let capacity = mul(self.loans.capacity().max(4), 2)?;
            let backing = self
                .funding
                .reserve(array::<F::Loan, _>(capacity)?)
                .map_err(Failure::Owner)?;
            self.loans
                .try_reserve_exact(capacity - self.loans.len())
                .map_err(|_| Failure::Allocation)?;
            drop(self.backing.replace(backing));
        }
        self.loans
            .push(self.funding.reserve(layout).map_err(Failure::Owner)?);
        Ok(())
    }
}
fn digits(mut n: usize) -> usize {
    let mut size = 1;
    while n >= 10 {
        n /= 10;
        size += 1;
    }
    size
}
fn vec_growth<T, Q: Quote>(q: &mut Q, n: usize) -> Result<(), Q::Error> {
    if n == 0 {
        return Ok(());
    }
    let mut cap = if std::mem::size_of::<T>() > 1024 {
        1
    } else {
        4
    };
    q.pay(array::<T, _>(cap)?)?;
    while cap < n {
        cap = mul(cap, 2)?;
        q.pay(array::<T, _>(cap)?)?;
    }
    Ok(())
}
struct StringFamily {
    len: usize,
    capacity: usize,
}
impl StringFamily {
    fn new<Q: Quote>(q: &mut Q, capacity: usize) -> Result<Self, Q::Error> {
        q.text(capacity)?;
        Ok(Self { len: 0, capacity })
    }
    fn push<Q: Quote>(&mut self, q: &mut Q, bytes: usize) -> Result<(), Q::Error> {
        let required = add(self.len, bytes)?;
        if required > self.capacity {
            self.capacity = mul(self.capacity, 2)?.max(required).max(8);
            q.text(self.capacity)?;
        }
        self.len = required;
        Ok(())
    }
}
fn formatted<Q: Quote>(
    q: &mut Q,
    literals: usize,
    starts_with_argument: bool,
    fragments: &[usize],
) -> Result<(), Q::Error> {
    let initial = if starts_with_argument && literals < 16 {
        0
    } else {
        mul(literals, 2)?
    };
    let mut out = StringFamily::new(q, initial)?;
    for size in fragments {
        out.push(q, *size)?;
    }
    Ok(())
}
fn number_format<Q: Quote>(q: &mut Q, prefix: &str, n: usize) -> Result<(), Q::Error> {
    formatted(q, prefix.len(), false, &[prefix.len(), digits(n)])
}
fn path_len<E>(parts: &[String]) -> Result<usize, E> {
    parts
        .iter()
        .try_fold(parts.len().saturating_sub(1), |n, p| add(n, p.len()))
}
fn truncated<Q: Quote>(q: &mut Q, raw: usize, parts: &[&str]) -> Result<(), Q::Error> {
    if raw <= QUICK_LOOK_MAX_LABEL_BYTES {
        return Ok(());
    }
    let room = QUICK_LOOK_MAX_LABEL_BYTES - '…'.len_utf8();
    let mut bytes = 0usize;
    'all: for part in parts {
        for c in part.chars() {
            if add(bytes, c.len_utf8())? > room {
                break 'all;
            }
            bytes += c.len_utf8();
        }
    }
    let mut out = StringFamily::new(q, bytes)?;
    out.len = bytes;
    out.push(q, '…'.len_utf8())
}
fn truncated_path<Q: Quote>(q: &mut Q, parts: &[String]) -> Result<(), Q::Error> {
    if path_len::<Q::Error>(parts)? <= QUICK_LOOK_MAX_LABEL_BYTES {
        return Ok(());
    }
    let room = QUICK_LOOK_MAX_LABEL_BYTES - '…'.len_utf8();
    let mut bytes = 0usize;
    'all: for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            if bytes == room {
                break 'all;
            }
            bytes += 1;
        }
        for c in part.chars() {
            if add(bytes, c.len_utf8())? > room {
                break 'all;
            }
            bytes += c.len_utf8();
        }
    }
    let mut out = StringFamily::new(q, bytes)?;
    out.len = bytes;
    out.push(q, '…'.len_utf8())
}
fn plain_head<Q: Quote>(q: &mut Q, path: &str, ordinal: usize) -> Result<(), Q::Error> {
    q.text(path.len())?; // chunk.path.clone -> label
    if path.is_empty() {
        number_format(q, "column ", ordinal)?;
    }
    let suffix = path.rsplit('.').next().unwrap_or(path);
    q.text(suffix.len())?;
    if suffix.is_empty() {
        q.text(if path.is_empty() {
            "column ".len() + digits(ordinal)
        } else {
            path.len()
        })?;
    }
    number_format(q, "column:", ordinal)?;
    truncated(q, path.len(), &[path])?;
    truncated(
        q,
        if suffix.is_empty() {
            path.len()
        } else {
            suffix.len()
        },
        &[if suffix.is_empty() { path } else { suffix }],
    )
}
fn span_push<Q: Quote>(q: &mut Q, count: &mut usize, capacity: &mut usize) -> Result<(), Q::Error> {
    if *count == *capacity {
        *capacity = mul(*capacity, 2)?.max(4);
        q.pay(array::<Span, _>(*capacity)?)?;
    }
    *count = add(*count, 1)?;
    Ok(())
}
fn declared_valid(offset: i64, length: Option<i64>) -> bool {
    let Ok(start) = u64::try_from(offset) else {
        return false;
    };
    length.is_none_or(|length| {
        u64::try_from(length)
            .ok()
            .and_then(|length| start.checked_add(length))
            .is_some()
    })
}
fn negative_span<Q: Quote>(q: &mut Q, row: usize) -> Result<(), Q::Error> {
    formatted(
        q,
        "Row Group  declares a negative offset or length, so the file's layout is not drawn".len(),
        false,
        &[
            "Row Group ".len(),
            digits(row),
            " declares a negative offset or length, so the file's layout is not drawn".len(),
        ],
    )
}
fn layout<Q: Quote>(q: &mut Q, subject: &ParquetSubject) -> Result<(), Q::Error> {
    const UNLAID: &str =
        "The file's size and footer length leave no room for its layout, so it is not drawn";
    let file_bytes = subject.stamp.bytes;
    let Some(footer_bytes) = subject.footer_bytes.checked_sub(TAIL_BYTES) else {
        return q.text(UNLAID.len());
    };
    let Some(tail_start) = file_bytes.checked_sub(TAIL_BYTES) else {
        return q.text(UNLAID.len());
    };
    if tail_start
        .checked_sub(footer_bytes)
        .is_none_or(|n| n < MAGIC_BYTES)
    {
        return q.text(UNLAID.len());
    }
    q.pay(array::<Span, _>(3)?)?;
    let (mut count, mut capacity) = (3, 3);
    for (row, group) in subject.metadata.row_groups().iter().enumerate() {
        q.live()?;
        for chunk in group.columns() {
            let offset = chunk
                .dictionary_page_offset()
                .unwrap_or_else(|| chunk.data_page_offset());
            if !declared_valid(offset, Some(chunk.compressed_size())) {
                return negative_span(q, row);
            }
            span_push(q, &mut count, &mut capacity)?;
            for (offset, length) in [
                (chunk.bloom_filter_offset(), chunk.bloom_filter_length()),
                (chunk.column_index_offset(), chunk.column_index_length()),
                (chunk.offset_index_offset(), chunk.offset_index_length()),
            ] {
                if let Some(offset) = offset {
                    if !declared_valid(offset, length.map(i64::from)) {
                        return negative_span(q, row);
                    }
                    span_push(q, &mut count, &mut capacity)?;
                }
            }
        }
    }
    // Named stable sort family: Rust1.98.1 may request scratch for up to len
    // selected Span values. Regions can emit one gap plus one region per span,
    // plus a final gap. These are bounds of individual constructors, not a new
    // semantic layout allowance; ordinary coalescing/folding stays unchanged.
    q.pay(array::<Span, _>(count)?)?;
    let regions = add(mul(count, 2)?, 1)?;
    vec_growth::<QuickLookRegion, _>(q, regions)?;
    q.text("The footer declares structures that overlap, so the file's layout is not drawn".len())?;
    q.text("The footer declares a structure past the end of the file, so the file's layout is not drawn".len())?;
    // The closed region-kind vocabulary currently has9 variants, so the
    // distinct-total Vec's exact source push family is dominated by9 entries.
    vec_growth::<QuickLookRegionTotal, _>(q, 9)?;
    q.pay(array::<QuickLookRegionTotal, _>(9)?)?;
    if regions > QUICK_LOOK_MAX_LAYOUT_REGIONS {
        vec_growth::<QuickLookRegion, _>(q, regions)?;
        formatted(q,"The file declares  regions, more than the  one layout holds even with its Row Groups folded, so it is not drawn".len(),false,&["The file declares ".len(),digits(regions)," regions, more than the ".len(),digits(QUICK_LOOK_MAX_LAYOUT_REGIONS)," one layout holds even with its Row Groups folded, so it is not drawn".len()])?;
    }
    Ok(())
}
fn target<Q: Quote>(q: &mut Q, subject: &ParquetSubject) -> Result<(), Q::Error> {
    let arena = subject.structure.as_ref();
    q.pay(array::<AxisHead, _>(arena.row_groups.len())?)?;
    for group in &arena.row_groups {
        q.live()?;
        number_format(q, "rowGroup:", group.ordinal)?;
        q.text(digits(group.ordinal))?;
        number_format(q, "rg", group.ordinal)?;
    }
    let columns = subject.metadata.file_metadata().schema_descr().columns();
    q.pay(array::<String, _>(columns.len())?)?;
    for column in columns {
        q.text(path_len::<Q::Error>(column.path().parts())?)?;
    }
    q.pay(array::<AxisHead, _>(columns.len())?)?;
    let mut without = 0usize;
    for (ordinal, column) in columns.iter().enumerate() {
        q.live()?;
        let parts = column.path().parts();
        let path = path_len::<Q::Error>(parts)?;
        if path > 0 && path <= QUICK_LOOK_MAX_LABEL_BYTES {
            q.text(path)?;
        } else {
            without += 1;
        }
        q.text(path)?;
        if path == 0 {
            number_format(q, "column ", ordinal)?;
        }
        let suffix = parts
            .last()
            .map_or("", |p| p.rsplit('.').next().unwrap_or(p));
        q.text(suffix.len())?;
        if suffix.is_empty() {
            q.text(if path == 0 {
                "column ".len() + digits(ordinal)
            } else {
                path
            })?;
        }
        number_format(q, "column:", ordinal)?;
        truncated_path(q, parts)?;
        if suffix.is_empty() {
            truncated_path(q, parts)?;
        } else {
            truncated(q, suffix.len(), &[suffix])?;
        }
    }
    if without > 0 {
        formatted(q," Columns open no Schema field page: a field is addressed by the leaf's whole path, and theirs is empty or longer than  UTF-8 bytes".len(),true,&[digits(without)," Columns open no Schema field page: a field is addressed by the leaf's whole path, and theirs is empty or longer than ".len(),digits(QUICK_LOOK_MAX_LABEL_BYTES)," UTF-8 bytes".len()])?;
    }
    let mut cells = 0usize;
    for (row, chunks) in arena.column_chunks.iter().enumerate() {
        q.live()?;
        for chunk in chunks {
            if chunk.ordinal >= columns.len() {
                continue;
            }
            cells = add(cells, 1)?;
            if page_inventory(subject, row, chunk.ordinal)
                .is_some_and(|pages| pages.page_facts().any(|page| page.dictionary))
            {
                q.pay(array::<QuickLookFlag, _>(1)?)?;
            }
        }
    }
    vec_growth::<SourceCell, _>(q, cells)?;
    layout(q, subject)?;
    // At most one no-destination note and one layout-refusal note are pushed.
    // Both exact possible String constructors are separately inventoried above.
    vec_growth::<String, _>(q, usize::from(without > 0) + 1)
}
fn pages<Q: Quote>(
    q: &mut Q,
    subject: &ParquetSubject,
    row: usize,
    column: Option<usize>,
) -> Result<(), Q::Error> {
    let arena = subject.structure.as_ref();
    let Some(chunks) = arena.column_chunks.get(row) else {
        return formatted(
            q,
            "Row group  does not exist (file has  row groups)".len(),
            false,
            &[
                "Row group ".len(),
                digits(row),
                " does not exist (file has ".len(),
                digits(arena.row_groups.len()),
                " row groups)".len(),
            ],
        );
    };
    let count = if let Some(column) = column {
        if column >= chunks.len() {
            return formatted(
                q,
                "Column chunk  does not exist in row group  (row group has  columns)".len(),
                false,
                &[
                    "Column chunk ".len(),
                    digits(column),
                    " does not exist in row group ".len(),
                    digits(row),
                    " (row group has ".len(),
                    digits(chunks.len()),
                    " columns)".len(),
                ],
            );
        }
        1
    } else {
        chunks.len()
    };
    q.pay(array::<usize, _>(count)?)?;
    q.pay(array::<Option<&ParquetPageInventory>, _>(count)?)?;
    q.pay(array::<AxisHead, _>(count)?)?;
    let (mut cells, mut dictionary, mut positions, mut note) = (0usize, false, 0usize, false);
    let selected = column.map_or(0..chunks.len(), |c| c..c + 1);
    for ordinal in selected {
        q.live()?;
        let chunk = &chunks[ordinal];
        let inventory = page_inventory(subject, row, ordinal);
        let leading = leading_dictionary(inventory);
        dictionary |= leading;
        positions = positions
            .max(inventory.map_or(0, ParquetPageInventory::page_count) - usize::from(leading));
        if let Some(inventory) = inventory {
            for page in inventory.page_facts() {
                cells = add(cells, 1)?;
                if page.dictionary {
                    q.pay(array::<QuickLookFlag, _>(1)?)?;
                }
                if page.num_values.is_none() && page.num_rows.is_some() {
                    q.text("Some physical Pages declare only a row count; that count is their record reading here.".len())?;
                    note = true;
                }
            }
        }
        plain_head(q, &chunk.path, ordinal)?;
    }
    vec_growth::<SourceCell, _>(q, cells)?;
    let positions = add(positions, usize::from(dictionary))?;
    q.pay(array::<AxisHead, _>(positions)?)?;
    if dictionary {
        q.text("dict".len())?;
        formatted(
            q,
            "pagePosition:".len(),
            false,
            &["pagePosition:".len(), "dict".len()],
        )?;
        q.text("dict".len())?;
    }
    let data = positions - usize::from(dictionary);
    for ordinal in 0..data {
        number_format(q, "p", ordinal)?;
        // `pagePosition:{label}` borrows the privately built pN String; its one
        // placeholder is that whole label, rather than a second integer format.
        formatted(
            q,
            "pagePosition:".len(),
            false,
            &["pagePosition:".len(), add(1, digits(ordinal))?],
        )?;
        q.text(add(1, digits(ordinal))?)?;
    }
    if note {
        vec_growth::<String, _>(q, 1)?;
    }
    Ok(())
}
pub(super) fn project<F: QuickLookProjectionFunding>(
    subject: &ParquetSubject,
    request: &QuickLookRequest,
    funding: &F,
) -> Result<FundedParquetQuickLook<F::Loan>, F::Error> {
    let mut invoice = Invoice::new(funding);
    invoice.live()?;
    match request.subject {
        QuickLookSubject::Target { .. } => target(&mut invoice, subject)?,
        QuickLookSubject::ParquetRowGroup { row_group } => {
            pages(&mut invoice, subject, row_group, None)?
        }
        QuickLookSubject::ParquetColumnChunk { row_group, column } => {
            pages(&mut invoice, subject, row_group, Some(column))?
        }
    }
    let (projection, notes) = retained_projection(subject, request).map_err(|error| {
        drop(error);
        Failure::InvalidProjection
    })?;
    let value = projection.finish_funded(request, notes, funding)?;
    invoice.live()?;
    let Invoice {
        funding: _,
        loans,
        backing,
    } = invoice;
    Ok(FundedParquetQuickLook {
        value,
        _loans: loans,
        _backing: backing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_plugin_parquet_wire::quick_look::QuickLookDetail;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    #[derive(Default)]
    struct Demand(usize);
    impl Quote for Demand {
        type Error = ();
        fn pay(&mut self, l: Layout) -> Result<(), ()> {
            self.0 = add(self.0, l.size())?;
            Ok(())
        }
    }
    fn fixture() -> ParquetSubject {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/prisena-demo.parquet");
        crate::inspect_parquet_file(&path, 1).unwrap().0
    }
    fn check(subject: &ParquetSubject, request: &QuickLookRequest) {
        let mut quote = Demand::default();
        match request.subject {
            QuickLookSubject::Target { .. } => target(&mut quote, subject).unwrap(),
            QuickLookSubject::ParquetRowGroup { row_group } => {
                pages(&mut quote, subject, row_group, None).unwrap()
            }
            QuickLookSubject::ParquetColumnChunk { row_group, column } => {
                pages(&mut quote, subject, row_group, Some(column)).unwrap()
            }
        }
        let (actual, _, requested) = crate::funded_allocation_probe::measure_requested(|| {
            retained_projection(subject, request)
        });
        assert!(
            requested <= quote.0,
            "leaf QuickLook requested {requested} > named source {}",
            quote.0
        );
        match actual {
            Ok((projection, notes)) => {
                let paid = projection.finish(request, notes).unwrap();
                let ordinary = quick_look_account(subject, request).unwrap();
                assert_eq!(
                    serde_json::to_value(paid).unwrap(),
                    serde_json::to_value(ordinary).unwrap()
                );
            }
            Err(error) => assert_eq!(quick_look_account(subject, request).unwrap_err(), error),
        }
    }
    #[test]
    fn named_leaf_projection_source_census_preserves_axes_layout_pages_labels_and_refusals() {
        let mut subject = fixture();
        for detail in [QuickLookDetail::Folded, QuickLookDetail::All] {
            check(
                &subject,
                &QuickLookRequest::new(QuickLookSubject::target(), detail),
            );
            for row in 0..subject.structure.row_groups.len() {
                check(
                    &subject,
                    &QuickLookRequest::new(
                        QuickLookSubject::ParquetRowGroup { row_group: row },
                        detail,
                    ),
                );
                for column in 0..subject.structure.column_chunks[row].len() {
                    check(
                        &subject,
                        &QuickLookRequest::new(
                            QuickLookSubject::ParquetColumnChunk {
                                row_group: row,
                                column,
                            },
                            detail,
                        ),
                    );
                }
            }
            check(
                &subject,
                &QuickLookRequest::new(
                    QuickLookSubject::ParquetRowGroup {
                        row_group: usize::MAX,
                    },
                    detail,
                ),
            );
            check(
                &subject,
                &QuickLookRequest::new(
                    QuickLookSubject::ParquetColumnChunk {
                        row_group: 0,
                        column: usize::MAX,
                    },
                    detail,
                ),
            );
        }
        subject.stamp.bytes = 0;
        check(
            &subject,
            &QuickLookRequest::new(QuickLookSubject::target(), QuickLookDetail::All),
        );
        for path in ["", "a.", "水\u{0}", &"水.𐐀.ΟΣ".repeat(100)] {
            let mut quote = Demand::default();
            plain_head(&mut quote, path, usize::MAX).unwrap();
            let path = path.to_string();
            let (_, _, requested) = crate::funded_allocation_probe::measure_requested(|| {
                let mut notes = NoteBook::default();
                let label = non_empty(path.clone(), || format!("column {}", usize::MAX));
                let short = non_empty(trailing_path_segment(&path), || label.clone());
                AxisHead {
                    key: format!("column:{}", usize::MAX),
                    label: notes.bounded(label, 128),
                    short: notes.bounded(short, 128),
                    identity: None,
                }
            });
            assert!(requested <= quote.0);
        }
    }
    struct Ledger {
        used: AtomicUsize,
        maximum: usize,
    }
    struct Loan {
        ledger: Arc<Ledger>,
        bytes: usize,
    }
    impl Drop for Loan {
        fn drop(&mut self) {
            crate::funded_allocation_probe::assert_watched_deallocated();
            assert!(self.ledger.used.fetch_sub(self.bytes, Ordering::SeqCst) >= self.bytes);
        }
    }
    struct FixtureFunding(Arc<Ledger>);
    impl QuickLookProjectionFunding for FixtureFunding {
        type Loan = Loan;
        type Error = ();
        fn check_live(&self) -> std::result::Result<(), ()> {
            Ok(())
        }
        fn reserve(&self, l: Layout) -> std::result::Result<Loan, ()> {
            self.0
                .used
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                    n.checked_add(l.size()).filter(|n| *n <= self.0.maximum)
                })
                .map_err(|_| ())?;
            Ok(Loan {
                ledger: Arc::clone(&self.0),
                bytes: l.size(),
            })
        }
    }
    #[test]
    fn named_funded_quicklook_keeps_payments_through_actual_model_free_and_refuses_before_ctor() {
        let subject = fixture();
        let request = QuickLookRequest::new(QuickLookSubject::target(), QuickLookDetail::All);
        let funding = FixtureFunding(Arc::new(Ledger {
            used: AtomicUsize::new(0),
            maximum: 16 * 1024 * 1024,
        }));
        let value = project(&subject, &request, &funding).unwrap();
        assert!(funding.0.used.load(Ordering::SeqCst) > 0);
        let a = value.account();
        let mut watched = vec![
            a.rows.as_ptr().addr(),
            a.columns.as_ptr().addr(),
            a.cells.as_ptr().addr(),
            a.rows[0].key.as_ptr().addr(),
            a.rows[0].label.as_ptr().addr(),
            a.columns[0].short.as_ptr().addr(),
        ];
        if let Some(layout) = &a.layout {
            if !layout.regions.is_empty() {
                watched.push(layout.regions.as_ptr().addr());
            }
            if !layout.totals.is_empty() {
                watched.push(layout.totals.as_ptr().addr());
            }
        }
        crate::funded_allocation_probe::watch_deallocation(&watched);
        drop(value);
        crate::funded_allocation_probe::assert_watched_deallocated();
        crate::funded_allocation_probe::clear_deallocation_watch();
        assert_eq!(funding.0.used.load(Ordering::SeqCst), 0);
        let zero = FixtureFunding(Arc::new(Ledger {
            used: AtomicUsize::new(0),
            maximum: 0,
        }));
        let (result, calls) =
            crate::funded_allocation_probe::measure(|| project(&subject, &request, &zero));
        assert!(matches!(result, Err(Failure::Owner(()))));
        assert_eq!(calls, 0);
        assert_eq!(zero.0.used.load(Ordering::SeqCst), 0);
    }
}
