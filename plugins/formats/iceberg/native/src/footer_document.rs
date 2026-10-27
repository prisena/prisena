//! Finite borrowed-footer declarations -> one original-P model -> pure sink.
use super::{Request, Role, Section, source::Scope};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    Block, BlockProvenance, DocumentPageResultV1, KeyValueRow, LinkTarget, OperationRef, Page,
    PageDescriptor, Value,
};
use prisena_parquet_admission::physical::{FooterColumn, FooterEvidence, FooterSchemaNode};
use prisena_plugin_sdk::query_funding::PlanningLease;
use serde::Serialize;
use std::{alloc::Layout, fmt, io, mem::size_of};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Controls,
    TypedVec,
    Text,
    Format,
    Map,
    Validation,
    Box,
    Schema,
}
fn reserve(
    scope: &Scope,
    kind: Kind,
    bytes: usize,
) -> Result<PlanningLease, crate::row_runtime::ranges::RangeError> {
    #[cfg(feature = "test-support")]
    {
        super::observation::reserve(scope.job(), scope.probe(), kind, bytes, || {
            scope.reserve_model(bytes)
        })
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = kind;
        scope.reserve_model(bytes)
    }
}
fn construct<T>(
    scope: &Scope,
    kind: Kind,
    bytes: usize,
    run: impl FnOnce() -> Result<T, AdapterFailure>,
) -> Result<T, AdapterFailure> {
    #[cfg(feature = "test-support")]
    {
        super::observation::constructor(scope.job(), scope.probe(), kind, bytes, run)
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = (scope, kind, bytes);
        run()
    }
}
pub(super) const WINDOW: usize = 8;
const CELL: usize = 512;
const ROWS: usize = 20;
const REQUESTS: usize = 1024; // finite independently paid requests, never byte credit
const OMITTED: &str = "Source value exceeds this 512-byte cell; it is not represented in this page";
const CAVEAT: &str = "Physical Parquet footer declarations only from this held occurrence/entry/role. Logical Preview/SQL remain separate. Table-member Page/Bytes/physical Preview and ORC/Avro child details are unavailable. No applied deletes, observed Page boundaries or indexes are inferred. Column/encoding/size statistics are NotCaptured.";
const MAX_OPERATION_BYTES: usize = 256;
fn refused() -> AdapterFailure {
    super::refused("footer-model")
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or_else(refused)
}
fn mul(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or_else(refused)
}
fn array<T>(n: usize) -> Result<usize, AdapterFailure> {
    Layout::array::<T>(n)
        .map(|v| v.size())
        .map_err(|_| refused())
}
// Seven-field serde SerializeStruct: either one BTree leaf (full internal-node
// upper also covers it) or IndexMap Vec capacity7 plus8 raw index buckets.
fn map_bytes() -> Result<usize, AdapterFailure> {
    let a = Layout::new::<serde_json::Value>()
        .align()
        .max(Layout::new::<String>().align())
        .max(8);
    let entry = add(
        add(size_of::<String>(), size_of::<serde_json::Value>())?,
        add(8, 4 * (a - 1))?,
    )?;
    let tree = add(12 + 12 * size_of::<usize>() + 4 * (a - 1), mul(11, entry)?)?;
    let ordered = add(
        mul(7, entry)?,
        8 * (size_of::<usize>() + 1) + 16 + 2 * (a - 1),
    )?;
    Ok(tree.max(ordered))
}
fn error_bytes() -> usize {
    // One bounded model/serializer/IO cause. Code/subject remain fixed native
    // identifiers; no source String/Debug error chain is rendered into it.
    size_of::<prisena_model::document::DocumentError>()
        + size_of::<io::Error>()
        + size_of::<Box<str>>()
        + size_of::<[usize; 8]>()
        + 4 * (96 + 128 + 32)
}
fn largest_request() -> Result<usize, AdapterFailure> {
    [
        array::<Block>(WINDOW + 1)?,
        array::<KeyValueRow>(ROWS)?,
        array::<Value>(5)?,
        size_of::<PageDescriptor>(),
        add(map_bytes()?, 256)?,
        CELL,
        4 * MAX_OPERATION_BYTES,
    ]
    .into_iter()
    .max()
    .ok_or_else(refused)
}
pub(super) fn upper_bytes() -> Result<usize, AdapterFailure> {
    // A hard finite constructor count × the largest possible ONE request in
    // this closed model is only the P admission ceiling. Each request below
    // still reserves its real Layout/length before constructing anything.
    let largest = largest_request()?;
    add(
        add(array::<PlanningLease>(REQUESTS)?, error_bytes())?,
        mul(REQUESTS, largest)?,
    )
}
#[derive(Default)]
struct Count(usize);
impl fmt::Write for Count {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 = self.0.checked_add(s.len()).ok_or(fmt::Error)?;
        Ok(())
    }
}
struct Fixed<'a>(&'a mut String);
impl fmt::Write for Fixed<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > self.0.capacity() - self.0.len() {
            return Err(fmt::Error);
        }
        self.0.push_str(s);
        Ok(())
    }
}
fn clean(text: &str) -> bool {
    text.len() <= CELL
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
/// Kept outside the model until every owned model/String/serde alias drops.
/// The source-Scope nominal token, rather than a naked P, is the sole issuer.
pub(super) struct Model<'a> {
    scope: &'a Scope,
    payments: Vec<PlanningLease>,
    _controls: PlanningLease,
    validation_bytes: usize,
}
impl<'a> Model<'a> {
    pub(super) fn new(scope: &'a Scope) -> Result<Self, AdapterFailure> {
        let controls = reserve(
            scope,
            Kind::Controls,
            add(array::<PlanningLease>(REQUESTS)?, error_bytes())?,
        )
        .map_err(|e| super::failure(&e))?;
        let payments = construct(
            scope,
            Kind::Controls,
            array::<PlanningLease>(REQUESTS)?,
            || {
                let mut payments = Vec::new();
                payments
                    .try_reserve_exact(REQUESTS)
                    .map_err(|_| refused())?;
                if payments.capacity() != REQUESTS {
                    return Err(refused());
                }
                Ok(payments)
            },
        )?;
        Ok(Self {
            scope,
            payments,
            _controls: controls,
            validation_bytes: 0,
        })
    }
    pub(super) fn checkpoint(&self) -> Result<(), AdapterFailure> {
        self.scope
            .reserve_model(0)
            .map(drop)
            .map_err(|e| super::failure(&e))
    }
    fn pay(&mut self, n: usize, kind: Kind) -> Result<(), AdapterFailure> {
        if self.payments.len() == REQUESTS || n > largest_request()? {
            return Err(refused());
        }
        let p = reserve(self.scope, kind, n).map_err(|e| super::failure(&e))?;
        self.payments.push(p);
        Ok(())
    }
    fn vec<T>(&mut self, n: usize) -> Result<Vec<T>, AdapterFailure> {
        let bytes = array::<T>(n)?;
        self.pay(bytes, Kind::TypedVec)?;
        construct(self.scope, Kind::TypedVec, bytes, || {
            let mut v = Vec::new();
            v.try_reserve_exact(n).map_err(|_| refused())?;
            if size_of::<T>() != 0 && v.capacity() != n {
                return Err(refused());
            }
            Ok(v)
        })
    }
    fn string(&mut self, text: &str) -> Result<String, AdapterFailure> {
        self.pay(text.len(), Kind::Text)?;
        construct(self.scope, Kind::Text, text.len(), || {
            let mut v = String::new();
            v.try_reserve_exact(text.len()).map_err(|_| refused())?;
            if v.capacity() != text.len() {
                return Err(refused());
            }
            v.push_str(text);
            Ok(v)
        })
    }
    fn format(&mut self, args: fmt::Arguments<'_>) -> Result<String, AdapterFailure> {
        let mut n = Count::default();
        fmt::write(&mut n, args).map_err(|_| refused())?;
        self.pay(n.0, Kind::Format)?;
        construct(self.scope, Kind::Format, n.0, || {
            let mut v = String::new();
            v.try_reserve_exact(n.0).map_err(|_| refused())?;
            if v.capacity() != n.0 {
                return Err(refused());
            }
            fmt::write(&mut Fixed(&mut v), args).map_err(|_| refused())?;
            Ok(v)
        })
    }
    pub(super) fn validate(&self, value: &DocumentPageResultV1) -> Result<(), AdapterFailure> {
        construct(self.scope, Kind::Validation, self.validation_bytes, || {
            value
                .validate()
                .map_err(|_| super::refused("document-validation"))
        })
    }
    fn envelope(&mut self, page: Page) -> Result<DocumentPageResultV1, AdapterFailure> {
        let bytes = prisena_model::document::DOCUMENT_PAGE_SCHEMA_V1.len();
        self.pay(bytes, Kind::Schema)?;
        construct(self.scope, Kind::Schema, bytes, || {
            Ok(DocumentPageResultV1::new(page))
        })
    }
    fn text(&mut self, s: &str) -> Result<Value, AdapterFailure> {
        if clean(s) {
            Ok(Value::text(self.string(s)?))
        } else {
            Ok(Value::absent(self.string(OMITTED)?))
        }
    }
    fn debug(&mut self, v: &dyn fmt::Debug) -> Result<Value, AdapterFailure> {
        let mut n = Count::default();
        fmt::write(&mut n, format_args!("{v:?}")).map_err(|_| refused())?;
        if n.0 > CELL {
            return Ok(Value::absent(self.string(OMITTED)?));
        }
        Ok(Value::text(self.format(format_args!("{v:?}"))?))
    }
    fn row(
        &mut self,
        rows: &mut Vec<KeyValueRow>,
        label: &str,
        value: Value,
    ) -> Result<(), AdapterFailure> {
        if rows.len() == ROWS {
            return Err(refused());
        }
        rows.push(KeyValueRow::new(self.string(label)?, value));
        Ok(())
    }
    fn text_row(
        &mut self,
        rows: &mut Vec<KeyValueRow>,
        label: &str,
        value: &str,
    ) -> Result<(), AdapterFailure> {
        let v = self.text(value)?;
        self.row(rows, label, v)
    }
    fn debug_row(
        &mut self,
        rows: &mut Vec<KeyValueRow>,
        label: &str,
        value: &dyn fmt::Debug,
    ) -> Result<(), AdapterFailure> {
        let v = self.debug(value)?;
        self.row(rows, label, v)
    }
    fn operation(
        &mut self,
        r: &Request,
        section: Section,
        offset: u32,
        group: Option<u32>,
        label: &str,
    ) -> Result<Value, AdapterFailure> {
        let load = Load {
            occurrence: r.occurrence,
            entry: r.entry,
            role: r.role,
            section,
            offset,
            row_group: group,
            revision: &r.revision,
        };
        // All seven keys plus the three String values; four optional decimal
        // u32 values have independent arbitrary-precision String branches.
        let strings = [
            "occurrence",
            "entry",
            "role",
            "section",
            "offset",
            "rowGroup",
            "revision",
        ]
        .iter()
        .map(|s| s.len())
        .sum::<usize>()
            + r.role.name().len()
            + section.name().len()
            + r.revision.len()
            + 4 * 10;
        let map_quote = add(map_bytes()?, strings)?;
        self.pay(map_quote, Kind::Map)?;
        // Actual OperationRef validator serializes this exact private request
        // once. u32 max +64B revision encode in<=256B (source test below).
        let validation = 4 * MAX_OPERATION_BYTES;
        self.pay(validation, Kind::Validation)?;
        self.validation_bytes = add(self.validation_bytes, validation)?;
        let request = construct(self.scope, Kind::Map, map_quote, || {
            serde_json::to_value(load).map_err(|_| refused())
        })?;
        let id = self.format(format_args!(
            "iceberg-held-{}-{}-{}-{}-rg-{}-window-{}",
            r.occurrence,
            r.entry,
            r.role.name(),
            section.name(),
            group.unwrap_or(u32::MAX),
            offset
        ))?;
        let title = self.string(label)?;
        let icon = self.string("dataFile")?;
        let function = self.string("iceberg.physical")?;
        self.pay(size_of::<PageDescriptor>(), Kind::Box)?;
        let descriptor = PageDescriptor {
            id,
            title,
            icon: Some(icon),
            kind: None,
            breadcrumbs: Vec::new(),
            load: OperationRef::with_request(function, request),
        };
        let descriptor = construct(self.scope, Kind::Box, size_of::<PageDescriptor>(), || {
            Ok(Box::new(descriptor))
        })?;
        let label = self.string(label)?;
        let icon = self.string("dataFile")?;
        Ok(Value::icon_link(
            label,
            LinkTarget::DeferredPage { page: descriptor },
            icon,
        ))
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Load<'a> {
    occurrence: u32,
    entry: u32,
    role: Role,
    section: Section,
    offset: u32,
    row_group: Option<u32>,
    revision: &'a str,
}
fn identity(r: &Request) -> String {
    format!(
        "iceberg-held-{}-{}-{}-{}-rg-{}-window-{}",
        r.occurrence,
        r.entry,
        r.role.name(),
        r.section.name(),
        r.row_group.unwrap_or(u32::MAX),
        r.offset
    )
}
/// Original Complete Budget::descriptor prepays this one seven-field map,
/// four number strings, two64B revision strings and the same descriptor shell.
/// No read or P/Task is supplied by the resulting deferred navigation.
pub(super) fn navigation(occurrence: u32, entry: u32, role: Role, revision: [u8; 32]) -> Value {
    let request = Request {
        occurrence,
        entry,
        role,
        section: Section::Overview,
        offset: 0,
        row_group: None,
        revision: prisena_model::document::hex_of(&revision),
    };
    let load = serde_json::to_value(Load {
        occurrence,
        entry,
        role,
        section: Section::Overview,
        offset: 0,
        row_group: None,
        revision: &request.revision,
    })
    .expect("closed primitive footer navigation");
    Value::icon_link(
        "Held physical Parquet footer",
        LinkTarget::DeferredPage {
            page: Box::new(PageDescriptor {
                id: identity(&request),
                title: "Held physical Parquet footer".into(),
                icon: Some("dataFile".into()),
                kind: None,
                breadcrumbs: Vec::new(),
                load: OperationRef::with_request("iceberg.physical", load),
            }),
        },
        "dataFile",
    )
}
fn block(
    model: &mut Model<'_>,
    title: fmt::Arguments<'_>,
    rows: Vec<KeyValueRow>,
    observed: bool,
) -> Result<Block, AdapterFailure> {
    Ok(Block::KeyValues {
        title: Some(model.format(title)?),
        rows,
        layout: None,
        tool: None,
        icon: None,
        tone: None,
        provenance: Some(if observed {
            BlockProvenance::ObservedRead
        } else {
            BlockProvenance::SourceArtifact
        }),
    })
}
fn schema_size(
    model: &Model<'_>,
    node: FooterSchemaNode<'_>,
    depth: usize,
) -> Result<usize, AdapterFailure> {
    model.checkpoint()?;
    if depth > 32 {
        return Err(refused());
    }
    let mut n = 1;
    for i in 0..node.child_count() {
        n = add(
            n,
            schema_size(model, node.child(i).ok_or_else(refused)?, depth + 1)?,
        )?;
    }
    Ok(n)
}
fn schema(
    model: &mut Model<'_>,
    node: FooterSchemaNode<'_>,
    depth: usize,
    at: &mut usize,
    r: &Request,
    blocks: &mut Vec<Block>,
) -> Result<(), AdapterFailure> {
    model.checkpoint()?;
    if depth > 32 {
        return Err(refused());
    }
    let ordinal = *at;
    *at = add(*at, 1)?;
    if ordinal >= r.offset as usize && ordinal < r.offset as usize + WINDOW {
        let mut rows = model.vec(ROWS)?;
        model.text_row(&mut rows, "Physical source name", node.name())?;
        model.debug_row(&mut rows, "Schema depth", &depth)?;
        model.debug_row(&mut rows, "Physical type", &node.physical_type())?;
        model.debug_row(&mut rows, "Declared field ID", &node.field_id())?;
        model.debug_row(&mut rows, "Repetition", &node.repetition())?;
        model.debug_row(
            &mut rows,
            "Published converted annotation",
            &node.converted_type(),
        )?;
        model.debug_row(
            &mut rows,
            "Published logical annotation",
            &node.logical_type(),
        )?;
        blocks.push(block(
            model,
            format_args!("Physical schema node #{ordinal}"),
            rows,
            false,
        )?);
    }
    for i in 0..node.child_count() {
        schema(
            model,
            node.child(i).ok_or_else(refused)?,
            depth + 1,
            at,
            r,
            blocks,
        )?;
    }
    Ok(())
}
struct Encodings<'a>(FooterColumn<'a>);
impl fmt::Debug for Encodings<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.encodings()).finish()
    }
}
pub(super) fn page(
    footer: FooterEvidence<'_>,
    r: &Request,
    delivered: [u64; 2],
    model: &mut Model<'_>,
) -> Result<DocumentPageResultV1, AdapterFailure> {
    let total = match r.section {
        Section::Overview => 1,
        Section::Schema => schema_size(model, footer.schema(), 0)?,
        Section::RowGroups => footer.row_group_count(),
        Section::Columns => footer
            .row_group(r.row_group.ok_or_else(refused)? as usize)
            .ok_or_else(refused)?
            .column_count(),
    };
    let start = r.offset as usize;
    if start > total || (total != 0 && start == total) || !start.is_multiple_of(WINDOW) {
        return Err(refused());
    }
    let entities = (total - start).min(WINDOW);
    let mut blocks = model.vec(entities + 1)?;
    let mut rows = model.vec(ROWS)?;
    model.debug_row(&mut rows, "Metadata bytes returned", &delivered[0])?;
    model.debug_row(&mut rows, "Data bytes returned", &delivered[1])?;
    blocks.push(block(
        model,
        format_args!("Source read counters"),
        rows,
        true,
    )?);
    match r.section {
        Section::Overview => {
            let mut rows = model.vec(ROWS)?;
            model.text_row(&mut rows, "Evidence scope", CAVEAT)?;
            model.debug_row(&mut rows, "Manifest occurrence", &r.occurrence)?;
            model.debug_row(&mut rows, "Entry ordinal", &r.entry)?;
            model.text_row(&mut rows, "Held role", r.role.name())?;
            model.text_row(&mut rows, "Parent metadata revision", &r.revision)?;
            model.debug_row(&mut rows, "Observed member extent", &footer.source_length())?;
            model.debug_row(&mut rows, "Footer body range", &footer.footer_body_range())?;
            model.debug_row(&mut rows, "Declared Parquet version", &footer.version())?;
            model.debug_row(&mut rows, "Declared physical rows", &footer.declared_rows())?;
            model.debug_row(
                &mut rows,
                "Footer Row Group records",
                &footer.row_group_count(),
            )?;
            model.debug_row(&mut rows, "Created by", &footer.created_by())?;
            model.text_row(&mut rows, "Statistics coverage", "NotCaptured")?;
            blocks.push(block(
                model,
                format_args!("Held physical footer"),
                rows,
                false,
            )?);
        }
        Section::Schema => {
            let mut at = 0;
            schema(model, footer.schema(), 0, &mut at, r, &mut blocks)?;
        }
        Section::RowGroups => {
            for i in start..(start + WINDOW).min(total) {
                let group = footer.row_group(i).ok_or_else(refused)?;
                let mut rows = model.vec(ROWS)?;
                model.debug_row(&mut rows, "Declared physical rows", &group.declared_rows())?;
                model.debug_row(
                    &mut rows,
                    "Declared uncompressed bytes",
                    &group.declared_uncompressed_bytes(),
                )?;
                model.debug_row(
                    &mut rows,
                    "Sum of declared chunk compressed bytes",
                    &group.sum_declared_compressed_bytes(),
                )?;
                model.debug_row(&mut rows, "Declared ordinal", &group.ordinal())?;
                model.debug_row(
                    &mut rows,
                    "Declared file offset",
                    &group.declared_file_offset(),
                )?;
                model.debug_row(&mut rows, "Column Chunk records", &group.column_count())?;
                let link =
                    model.operation(r, Section::Columns, 0, Some(i as u32), "Column Chunks")?;
                model.row(&mut rows, "Column Chunks", link)?;
                blocks.push(block(model, format_args!("Row Group #{i}"), rows, false)?);
            }
        }
        Section::Columns => {
            let group = footer
                .row_group(r.row_group.ok_or_else(refused)? as usize)
                .ok_or_else(refused)?;
            for i in start..(start + WINDOW).min(total) {
                let column = group.column(i).ok_or_else(refused)?;
                let mut rows = model.vec(ROWS)?;
                model.debug_row(
                    &mut rows,
                    "Physical path components (quoted)",
                    &column.path(),
                )?;
                model.debug_row(&mut rows, "Physical type", &column.physical_type())?;
                model.debug_row(&mut rows, "Declared codec", &column.codec())?;
                model.debug_row(&mut rows, "Declared encoding set", &Encodings(column))?;
                model.debug_row(&mut rows, "Declared values", &column.declared_values())?;
                model.debug_row(
                    &mut rows,
                    "Declared compressed bytes",
                    &column.declared_compressed_bytes(),
                )?;
                model.debug_row(
                    &mut rows,
                    "Declared uncompressed bytes",
                    &column.declared_uncompressed_bytes(),
                )?;
                model.debug_row(
                    &mut rows,
                    "Declared Data Page offset",
                    &column.declared_data_page_offset(),
                )?;
                model.debug_row(
                    &mut rows,
                    "Declared dictionary offset",
                    &column.declared_dictionary_page_offset(),
                )?;
                model.debug_row(
                    &mut rows,
                    "Deprecated declared metadata offset",
                    &column.declared_metadata_offset(),
                )?;
                model.debug_row(
                    &mut rows,
                    "Statistics coverage",
                    &column.statistics_coverage(),
                )?;
                blocks.push(block(
                    model,
                    format_args!("Column Chunk #{i}"),
                    rows,
                    false,
                )?);
            }
        }
    }
    let mut actions = model.vec(5)?;
    for (section, label) in [
        (Section::Overview, "Physical footer"),
        (Section::Schema, "Physical schema"),
        (Section::RowGroups, "Row Groups"),
    ] {
        actions.push(model.operation(r, section, 0, None, label)?);
    }
    if start > 0 {
        actions.push(model.operation(
            r,
            r.section,
            r.offset - WINDOW as u32,
            r.row_group,
            "Previous window",
        )?);
    }
    if start + WINDOW < total {
        actions.push(model.operation(
            r,
            r.section,
            r.offset + WINDOW as u32,
            r.row_group,
            "Next window",
        )?);
    }
    let id = model.format(format_args!(
        "iceberg-held-{}-{}-{}-{}-rg-{}-window-{}",
        r.occurrence,
        r.entry,
        r.role.name(),
        r.section.name(),
        r.row_group.unwrap_or(u32::MAX),
        r.offset
    ))?;
    let title = model.format(format_args!(
        "Held Parquet · occurrence {} · entry {} · {} · {} · window {}",
        r.occurrence,
        r.entry,
        r.role.name(),
        r.section.name(),
        r.offset
    ))?;
    let icon = model.string("dataFile")?;
    let kind = model.string("Physical footer declarations")?;
    let value = model.envelope(Page {
        id,
        title,
        icon: Some(icon),
        kind: Some(kind),
        breadcrumbs: Vec::new(),
        tags: Vec::new(),
        actions,
        blocks,
        load: None,
        detail: None,
    })?;
    Ok(value)
}
pub(super) fn encoded_size(value: &DocumentPageResultV1) -> Result<usize, AdapterFailure> {
    struct Counter(usize);
    impl io::Write for Counter {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_add(b.len())
                .ok_or(io::ErrorKind::FileTooLarge)?;
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut n = Counter(0);
    serde_json::to_writer(&mut n, value).map_err(|_| refused())?;
    Ok(n.0)
}
