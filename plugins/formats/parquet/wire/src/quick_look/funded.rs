//! Named source-free Quick Look assembly payment. This prices only the fixed
//! filter/finish constructors below; it creates no Context, account or source.
use super::*;
use std::alloc::Layout;

pub trait QuickLookProjectionFunding {
    type Loan;
    type Error;
    fn check_live(&self) -> std::result::Result<(), Self::Error>;
    fn reserve(&self, layout: Layout) -> std::result::Result<Self::Loan, Self::Error>;
}
#[derive(Debug)]
pub enum QuickLookProjectionFailure<E> {
    Owner(E),
    Arithmetic,
    Allocation,
    InvalidProjection,
}
pub struct FundedQuickLookAccount<L> {
    value: QuickLookAccount,
    _loans: Vec<L>,
    _backing: Option<L>,
}
impl<L> FundedQuickLookAccount<L> {
    pub fn account(&self) -> &QuickLookAccount {
        &self.value
    }
}
type Result<T, E> = std::result::Result<T, QuickLookProjectionFailure<E>>;
fn add<E>(a: usize, b: usize) -> Result<usize, E> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(QuickLookProjectionFailure::Arithmetic)
}
fn mul<E>(a: usize, b: usize) -> Result<usize, E> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(QuickLookProjectionFailure::Arithmetic)
}
fn array<T, E>(n: usize) -> Result<Layout, E> {
    Layout::array::<T>(n).map_err(|_| QuickLookProjectionFailure::Arithmetic)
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
        self.funding
            .check_live()
            .map_err(QuickLookProjectionFailure::Owner)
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
                .map_err(QuickLookProjectionFailure::Owner)?;
            self.loans
                .try_reserve_exact(capacity - self.loans.len())
                .map_err(|_| QuickLookProjectionFailure::Allocation)?;
            drop(self.backing.replace(backing));
        }
        self.loans.push(
            self.funding
                .reserve(layout)
                .map_err(QuickLookProjectionFailure::Owner)?,
        );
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
fn btree<K, V, E>() -> Result<Layout, E> {
    let align = std::mem::align_of::<K>()
        .max(std::mem::align_of::<V>())
        .max(8);
    let bytes = add(
        add(
            12,
            mul(11, add(std::mem::size_of::<K>(), std::mem::size_of::<V>())?)?,
        )?,
        add(mul(12, std::mem::size_of::<usize>())?, mul(4, align - 1)?)?,
    )?;
    let bytes = add(bytes, align - 1)? & !(align - 1);
    Layout::from_size_align(bytes, align).map_err(|_| QuickLookProjectionFailure::Arithmetic)
}
fn nodes<K, V, Q: Quote>(q: &mut Q, n: usize) -> Result<(), Q::Error> {
    let layout = btree::<K, V, _>()?;
    q.pay(
        Layout::from_size_align(mul(n, layout.size())?, layout.align())
            .map_err(|_| QuickLookProjectionFailure::Arithmetic)?,
    )
}
fn identity<Q: Quote>(q: &mut Q, value: &Option<QuickLookIdentity>) -> Result<(), Q::Error> {
    if let Some(QuickLookIdentity::ParquetColumn { field_id, .. }) = value {
        q.text(field_id.len())?;
    }
    Ok(())
}
fn subject<Q: Quote>(q: &mut Q, value: &QuickLookSubject) -> Result<(), Q::Error> {
    if let QuickLookSubject::Target {
        row_filter: Some(text),
    } = value
    {
        q.text(text.len())?;
    }
    Ok(())
}
fn lowercase<Q: Quote>(q: &mut Q, value: &str) -> Result<(), Q::Error> {
    // Rust1.98.1 alloc/src/str.rs::convert_while_ascii constructs exactly
    // input.len() bytes first. The remaining loop appends char::to_lowercase
    // scalars. Its sole contextual Sigma branch chooses sigma/final-sigma,
    // both2 UTF-8 bytes: matching still uses the unchanged str::to_lowercase.
    let prefix = value.bytes().take_while(u8::is_ascii).count();
    let mut family = StringFamily::new(q, value.len())?;
    family.len = prefix;
    for c in value[prefix..].chars() {
        q.live()?;
        for lowered in c.to_lowercase() {
            family.push(q, lowered.len_utf8())?;
        }
    }
    Ok(())
}
fn filter_invoice<Q: Quote>(
    q: &mut Q,
    projection: &Projection,
    request: &QuickLookRequest,
) -> Result<(), Q::Error> {
    let QuickLookSubject::Target {
        row_filter: Some(text),
    } = &request.subject
    else {
        return Ok(());
    };
    if text.len() > QUICK_LOOK_MAX_ROW_FILTER_BYTES {
        return formatted(
            q,
            "A Quick Look row filter may be at most  UTF-8 bytes, and this one is ".len(),
            false,
            &[
                "A Quick Look row filter may be at most ".len(),
                digits(QUICK_LOOK_MAX_ROW_FILTER_BYTES),
                " UTF-8 bytes, and this one is ".len(),
                digits(text.len()),
            ],
        );
    }
    let filter = text.trim();
    if filter.is_empty() {
        return q.text("A Quick Look row filter that is empty is not a subject; ask for the whole target instead".len());
    }
    let valid = projection
        .cells
        .iter()
        .filter(|c| c.row < projection.rows.len() && c.column < projection.columns.len())
        .count();
    nodes::<(usize, usize), (), _>(q, valid)?;
    lowercase(q, filter)?;
    q.pay(array::<Option<usize>, _>(projection.rows.len())?)?;
    for head in &projection.rows {
        q.live()?;
        lowercase(q, &head.label)?;
    }
    // Rust1.98.1 vec/in_place_collect.rs and core iter/adapters/zip.rs
    // forward SourceIter/InPlaceIterable through this exact same-item
    // into_iter/zip/filter_map pipeline. Same size/alignment keeps the source
    // RawVec capacity without reallocating, including an empty result. The
    // leaf's existing backing payment stays live; there is no second debit.
    q.text(filter.len())
}
fn group(total: usize, limit: usize, index: usize) -> Group {
    if total <= limit {
        Group {
            start: index,
            end: index + 1,
        }
    } else {
        Group {
            start: index * total / limit,
            end: (index + 1) * total / limit,
        }
    }
}
fn bounded_format<Q: Quote>(
    q: &mut Q,
    literals: usize,
    parts: &[&str],
    shortened: &mut usize,
) -> Result<(), Q::Error> {
    let initial = if literals < 16 { 0 } else { mul(literals, 2)? };
    let mut family = StringFamily::new(q, initial)?;
    for part in parts {
        family.push(q, part.len())?;
    }
    if family.len <= QUICK_LOOK_MAX_LABEL_BYTES {
        return Ok(());
    }
    *shortened = add(*shortened, 1)?;
    let room = QUICK_LOOK_MAX_LABEL_BYTES - '…'.len_utf8();
    let mut prefix = 0;
    'outer: for part in parts {
        for c in part.chars() {
            if add(prefix, c.len_utf8())? > room {
                break 'outer;
            }
            prefix += c.len_utf8();
        }
    }
    let mut copy = StringFamily::new(q, prefix)?;
    copy.len = prefix;
    copy.push(q, '…'.len_utf8())
}
fn heads_invoice<Q: Quote>(
    q: &mut Q,
    heads: &[AxisHead],
    limit: usize,
    axis: Axis,
    shortened: &mut usize,
) -> Result<(), Q::Error> {
    let count = heads.len().min(limit);
    q.pay(array::<QuickLookHead, _>(count)?)?;
    for ordinal in 0..count {
        q.live()?;
        let range = group(heads.len(), limit, ordinal);
        let first = &heads[range.start];
        let last = &heads[range.end - 1];
        if range.is_folded() {
            formatted(
                q,
                2,
                true,
                &[
                    axis.word().len(),
                    1,
                    digits(range.start),
                    1,
                    digits(range.end - 1),
                ],
            )?;
            bounded_format(
                q,
                " → ".len(),
                &[&first.label, " → ", &last.label],
                shortened,
            )?;
            bounded_format(q, "–".len(), &[&first.short, "–", &last.short], shortened)?;
        } else {
            q.text(first.key.len())?;
            q.text(first.label.len())?;
            q.text(first.short.len())?;
            identity(q, &first.identity)?;
        }
    }
    // Rust1.98.1 SpecInPlaceCollect reuses each following same-item
    // into_iter/map Vec (publishable) with unchanged capacity/alignment.
    Ok(())
}
fn notebook_growth<Q: Quote>(
    q: &mut Q,
    notes: &NoteBook,
    additional: usize,
) -> Result<(), Q::Error> {
    let mut len = notes.entries.len();
    let mut capacity = notes.entries.capacity();
    for _ in 0..additional {
        if len == capacity {
            capacity = mul(capacity, 2)?.max(4);
            q.pay(array::<String, _>(capacity)?)?;
        }
        len = add(len, 1)?;
    }
    Ok(())
}
fn refusal_invoice<Q: Quote>(
    q: &mut Q,
    request: &QuickLookRequest,
    filter: &Option<QuickLookRowFilter>,
    axis: &str,
) -> Result<(), Q::Error> {
    subject(q, &request.subject)?;
    q.text(axis.len())?;
    if let Some(filter) = filter {
        q.text(filter.text.len())?;
    }
    Ok(())
}
fn finish_invoice<Q: Quote>(
    q: &mut Q,
    p: &Projection,
    request: &QuickLookRequest,
    notes: &NoteBook,
    filter: &Option<QuickLookRowFilter>,
) -> Result<(), Q::Error> {
    let detail = request.detail;
    let row_overflow = detail == QuickLookDetail::All && p.rows.len() > detail.max_rows();
    let column_overflow = detail == QuickLookDetail::All && p.columns.len() > detail.max_columns();
    // Both layouts are constructed before either overflow is selected.
    if !row_overflow {
        q.pay(array::<Group, _>(p.rows.len().min(detail.max_rows()))?)?;
    }
    if !column_overflow {
        q.pay(array::<Group, _>(
            p.columns.len().min(detail.max_columns()),
        )?)?;
    }
    if row_overflow {
        return refusal_invoice(q, request, filter, Axis::Rows.word());
    }
    if column_overflow {
        return refusal_invoice(q, request, filter, Axis::Columns.word());
    }
    let rows = p.rows.len().min(detail.max_rows());
    let columns = p.columns.len().min(detail.max_columns());
    let Some(crossed) = rows.checked_mul(columns) else {
        return q
            .text("A Quick Look Account crossed more cells than this projection can count".len());
    };
    if crossed > detail.max_cells() {
        return refusal_invoice(q, request, filter, CELLS_AXIS);
    }
    let mut additions = 0usize;
    for (total, limit, noun) in [
        (p.rows.len(), detail.max_rows(), p.row_noun),
        (p.columns.len(), detail.max_columns(), p.column_noun),
    ] {
        if total > limit {
            additions += 1;
            formatted(
                q,
                "  folded into  ranges".len(),
                true,
                &[
                    digits(total),
                    1,
                    noun.len(),
                    " folded into ".len(),
                    digits(limit),
                    " ranges".len(),
                ],
            )?;
        }
    }
    q.pay(array::<usize, _>(p.rows.len())?)?;
    q.pay(array::<usize, _>(p.columns.len())?)?;
    q.pay(array::<CellSum, _>(crossed)?)?;
    let present = crossed.min(p.cells.len());
    for cell in &p.cells {
        q.live()?;
        if cell.row >= p.rows.len() || cell.column >= p.columns.len() {
            continue;
        }
        // One possible first exact identity clone into a slot, then its possible
        // clone into the output. Repeated source crossings only reduce constructors.
        identity(q, &cell.identity)?;
        identity(q, &cell.identity)?;
        // The closed Flag enum has one Dictionary variant. BTree dedup means at
        // most one leaf node per source crossing and one output Vec element; billing
        // each input Dictionary dominates aliases/repeated crossings without a set.
        if cell.flags.contains(&QuickLookFlag::Dictionary) {
            nodes::<QuickLookFlag, (), _>(q, 1)?;
            q.pay(array::<QuickLookFlag, _>(1)?)?;
        }
    }
    vec_growth::<QuickLookCell, _>(q, present)?;
    let mut shortened = notes.shortened;
    heads_invoice(q, &p.rows, detail.max_rows(), Axis::Rows, &mut shortened)?;
    heads_invoice(
        q,
        &p.columns,
        detail.max_columns(),
        Axis::Columns,
        &mut shortened,
    )?;
    // publishable visits4 scalar readings for every output head/cell and scale.
    // This bounds ONLY the decimal argument of this one conditional note format;
    // no account is derived from a measured result or a whole-model allowance.
    let readings = mul(add(add(rows, columns)?, add(present, 1)?)?, 4)?;
    formatted(q," readings exceed , the largest count a JSON reader keeps exact, and are published as undeclared counts or bounded sizes".len(),true,&[digits(readings)," readings exceed ".len(),digits(usize::try_from(QUICK_LOOK_MAX_SAFE_READING).map_err(|_|QuickLookProjectionFailure::Arithmetic)?),", the largest count a JSON reader keeps exact, and are published as undeclared counts or bounded sizes".len()])?;
    additions = add(additions, 1)?;
    if shortened > 0 {
        formatted(
            q,
            " head labels were shortened to  UTF-8 bytes".len(),
            true,
            &[
                digits(shortened),
                " head labels were shortened to ".len(),
                digits(QUICK_LOOK_MAX_LABEL_BYTES),
                " UTF-8 bytes".len(),
            ],
        )?;
        additions = add(additions, 1)?;
    }
    notebook_growth(q, notes, additions)?;
    subject(q, &request.subject)
}
impl Projection {
    /// Same ordinary filter/finish assembly with named CURRENT-side payments.
    /// Its source-neutral funding trait grants no native source or account.
    pub fn finish_funded<F: QuickLookProjectionFunding>(
        mut self,
        request: &QuickLookRequest,
        notes: NoteBook,
        funding: &F,
    ) -> Result<FundedQuickLookAccount<F::Loan>, F::Error> {
        let mut invoice = Invoice::new(funding);
        invoice.live()?;
        filter_invoice(&mut invoice, &self, request)?;
        let filter = request.row_filter().map_err(|error| {
            drop(error);
            QuickLookProjectionFailure::InvalidProjection
        })?;
        let (row_filter, scale) = self.apply_row_filter(filter);
        finish_invoice(&mut invoice, &self, request, &notes, &row_filter)?;
        let value = self
            .finish_filtered(request, notes, row_filter, scale)
            .map_err(|error| {
                drop(error);
                QuickLookProjectionFailure::InvalidProjection
            })?;
        invoice.live()?;
        let Invoice {
            funding: _,
            loans,
            backing,
        } = invoice;
        Ok(FundedQuickLookAccount {
            value,
            _loans: loans,
            _backing: backing,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Demand(usize);
    impl Quote for Demand {
        type Error = ();
        fn pay(&mut self, layout: Layout) -> Result<(), ()> {
            self.0 = add(self.0, layout.size())?;
            Ok(())
        }
    }
    fn projection(rows: usize, columns: usize, large: bool) -> Projection {
        Projection {
            row_kind: QuickLookAxisKind::RowGroup,
            column_kind: QuickLookAxisKind::Column,
            rows_native: true,
            columns_native: true,
            leaf_kind: QuickLookLeafKind::Page,
            record_word: QuickLookRecordWord::Values,
            row_noun: "Row Groups",
            column_noun: "Columns",
            rows: (0..rows)
                .map(|i| AxisHead {
                    key: format!("row:{i}"),
                    label: format!("ROW {i} ΟΣ İ水-{}", "X".repeat(95)),
                    short: format!("r{i}"),
                    identity: Some(QuickLookIdentity::ParquetRowGroup { row_group: i }),
                })
                .collect(),
            columns: (0..columns)
                .map(|i| AxisHead {
                    key: format!("column:{i}"),
                    label: format!("COLUMN {i} {}", "水".repeat(35)),
                    short: format!("c{i}"),
                    identity: Some(QuickLookIdentity::ParquetColumn {
                        column: i,
                        field_id: format!("field-{i}"),
                    }),
                })
                .collect(),
            cells: (0..rows)
                .flat_map(|r| {
                    (0..columns).map(move |c| SourceCell {
                        row: r,
                        column: c,
                        load: QuickLookLoad {
                            bytes: if large { u64::MAX } else { 10 },
                            records: Some(if large { u64::MAX } else { 3 }),
                            delete_records: None,
                            leaves: 1,
                        },
                        identity: Some(if r == 0 && c == 0 {
                            QuickLookIdentity::ParquetColumn {
                                column: c,
                                field_id: "cell-field".into(),
                            }
                        } else {
                            QuickLookIdentity::ParquetColumnChunk {
                                row_group: r,
                                column: c,
                            }
                        }),
                        flags: if c == 0 {
                            vec![QuickLookFlag::Dictionary]
                        } else {
                            Vec::new()
                        },
                    })
                })
                .collect(),
            layout: None,
        }
    }
    fn notes() -> NoteBook {
        let mut n = NoteBook::default();
        n.state("Retained evidence".into());
        n.bounded("X".repeat(200), 128);
        n
    }
    fn source_model(
        mut p: Projection,
        r: &QuickLookRequest,
        n: NoteBook,
    ) -> (usize, CommandResult<QuickLookAccount>) {
        let mut q = Demand::default();
        filter_invoice(&mut q, &p, r).unwrap();
        let filter = match r.row_filter() {
            Ok(f) => f,
            Err(error) => return (q.0, Err(error)),
        };
        let (row_filter, scale) = p.apply_row_filter(filter);
        finish_invoice(&mut q, &p, r, &n, &row_filter).unwrap();
        (q.0, p.finish_filtered(r, n, row_filter, scale))
    }
    fn check(
        rows: usize,
        columns: usize,
        detail: QuickLookDetail,
        filter: Option<&str>,
        large: bool,
    ) {
        let request = QuickLookRequest::new(
            QuickLookSubject::Target {
                row_filter: filter.map(Into::into),
            },
            detail,
        );
        let (quote, expected) = source_model(projection(rows, columns, large), &request, notes());
        let p = projection(rows, columns, large);
        let n = notes();
        let (actual, _, requested) =
            crate::funded_allocation_probe::measure_requested(|| p.finish(&request, n));
        assert!(
            requested <= quote,
            "wire Quick Look requested {requested} > named source {quote}, shape{rows}x{columns}"
        );
        match (actual, expected) {
            (Ok(a), Ok(b)) => assert_eq!(
                serde_json::to_value(a).unwrap(),
                serde_json::to_value(b).unwrap()
            ),
            (Err(a), Err(b)) => assert_eq!(a, b),
            _ => panic!("ordinary/funded phase split differs"),
        }
    }
    #[test]
    fn named_finish_source_census_preserves_filter_fold_bounds_identity_flags_and_notes() {
        for (r, c) in [
            (0, 0),
            (1, 1),
            (24, 48),
            (25, 49),
            (320, 12),
            (12, 100),
            (2049, 1),
            (1, 257),
            (2048, 17),
        ] {
            for detail in [QuickLookDetail::Folded, QuickLookDetail::All] {
                check(r, c, detail, None, false);
            }
        }
        for filter in ["ROW 1", "ΟΣ", "ος", "İ", "i\u{307}", "not retained", "   "] {
            check(120, 3, QuickLookDetail::All, Some(filter), false);
        }
        check(4, 3, QuickLookDetail::Folded, Some(&"水".repeat(50)), false);
        check(25, 49, QuickLookDetail::Folded, Some("ROW"), true);
    }
    #[test]
    fn lowercase_and_funded_refusal_follow_selected_source_before_new_allocations() {
        for text in ["", "ASCII", "ΟΣ", "Ο\u{301}Σ", "İ", "ẞ", "水", "𐐀"] {
            let mut q = Demand::default();
            lowercase(&mut q, text).unwrap();
            let (_, _, requested) =
                crate::funded_allocation_probe::measure_requested(|| text.to_lowercase());
            assert!(requested <= q.0);
        }
        struct Closed;
        impl QuickLookProjectionFunding for Closed {
            type Loan = ();
            type Error = ();
            fn check_live(&self) -> std::result::Result<(), ()> {
                Err(())
            }
            fn reserve(&self, _: Layout) -> std::result::Result<(), ()> {
                panic!("closed is checked before reserve")
            }
        }
        let p = projection(1, 1, false);
        let request = QuickLookRequest::new(QuickLookSubject::target(), QuickLookDetail::All);
        let (result, calls) = crate::funded_allocation_probe::measure(|| {
            p.finish_funded(&request, NoteBook::default(), &Closed)
        });
        assert!(matches!(result, Err(QuickLookProjectionFailure::Owner(()))));
        assert_eq!(calls, 0);
        struct Short {
            left: usize,
        }
        impl Quote for Short {
            type Error = ();
            fn pay(&mut self, l: Layout) -> Result<(), ()> {
                self.left = self
                    .left
                    .checked_sub(l.size())
                    .ok_or(QuickLookProjectionFailure::Owner(()))?;
                Ok(())
            }
        }
        let p = projection(25, 49, false);
        let request = QuickLookRequest::new(QuickLookSubject::target(), QuickLookDetail::Folded);
        let n = notes();
        let mut q = Demand::default();
        finish_invoice(&mut q, &p, &request, &n, &None).unwrap();
        let mut short = Short { left: q.0 - 1 };
        let (result, calls) = crate::funded_allocation_probe::measure(|| {
            finish_invoice(&mut short, &p, &request, &n, &None)
        });
        assert!(result.is_err());
        assert_eq!(calls, 0);
    }
}
