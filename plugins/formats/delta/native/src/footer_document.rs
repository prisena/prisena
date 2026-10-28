//! One finite physical-footer page. All evidence is borrowed before one prior
//! source-P invoice; final bytes belong to the distinct actual LiveRead ledger.
use super::{Request, Section};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    Block, BlockProvenance, DocumentPageResultV1, KeyValueRow, LinkTarget, MAX_TEXT_BYTES,
    OperationRef, Page, PageDescriptor, Value,
};
use prisena_parquet_admission::physical::{FooterColumn, FooterEvidence, FooterSchemaNode};
use serde::Serialize;
use std::{alloc::Layout, fmt, mem::size_of};

pub(super) const WINDOW: usize = 8;
const ENTITY_ROWS: usize = 20;
/// A page's actions (the model's bound): the overview's previous and next held
/// Add, or a section's way back to the footer, the Row Groups a Column Chunk
/// window belongs to, and its previous and next window.
const MAX_ACTIONS: usize = prisena_model::document::MAX_PAGE_TAGS;
const SHORT: &str = "Source value exceeds this text window; full value is not represented here.";
const SCOPE: &str = "Physical Parquet footer declarations from this held active Add. Historical CDF rows and table-member Page detail, Bytes and physical Preview are unavailable in this local plugin. No table-logical rows, DV application or Page boundaries are inferred. Encoding/column/size statistics are NotCaptured.";
const MAX_OPERATION_JSON: usize = 256;

pub(super) fn refused() -> AdapterFailure {
    AdapterFailure::new("deltaPhysicalFooterRefused", "document")
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b)
        .filter(|v| *v <= isize::MAX as usize)
        .ok_or_else(refused)
}
fn mul(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_mul(b)
        .filter(|v| *v <= isize::MAX as usize)
        .ok_or_else(refused)
}
#[derive(Default)]
struct Count(usize);
impl fmt::Write for Count {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 = self.0.checked_add(text.len()).ok_or(fmt::Error)?;
        Ok(())
    }
}
fn formatted_bytes(value: &dyn fmt::Debug) -> Result<usize, AdapterFailure> {
    let mut count = Count::default();
    fmt::write(&mut count, format_args!("{value:?}")).map_err(|_| refused())?;
    Ok(count.0)
}
fn clean(text: &str) -> bool {
    text.len() <= MAX_TEXT_BYTES
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
fn rendered_bytes(text: &str) -> usize {
    if clean(text) { text.len() } else { SHORT.len() }
}
fn text(text: &str) -> Value {
    if clean(text) {
        Value::text(text)
    } else {
        Value::absent(SHORT)
    }
}
fn formatted(value: &dyn fmt::Debug) -> Result<Value, AdapterFailure> {
    let n = formatted_bytes(value)?;
    if n > MAX_TEXT_BYTES {
        return Ok(Value::absent(SHORT));
    }
    let mut out = String::with_capacity(n);
    fmt::write(&mut out, format_args!("{value:?}")).map_err(|_| refused())?;
    Ok(Value::text(out))
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Load<'a> {
    active_file: u32,
    section: Section,
    offset: u32,
    row_group: Option<u32>,
    revision: &'a str,
}
fn id(r: &Request) -> String {
    // Includes the real member selector/role, section, group and window. It is
    // deliberately independent of a logical table schema's names/positions.
    format!(
        "delta-held-data-{}-{}-rg-{}-window-{}",
        r.active_file,
        r.section.name(),
        r.row_group.unwrap_or(u32::MAX),
        r.offset
    )
}
fn link(
    r: &Request,
    section: Section,
    offset: u32,
    group: Option<u32>,
    label: &str,
) -> Result<Value, AdapterFailure> {
    let target = Request {
        active_file: r.active_file,
        section,
        offset,
        row_group: group,
        revision: String::new(),
    };
    let request = serde_json::to_value(Load {
        active_file: r.active_file,
        section,
        offset,
        row_group: group,
        revision: &r.revision,
    })
    .map_err(|_| refused())?;
    let descriptor = PageDescriptor {
        id: id(&target),
        title: label.to_owned(),
        kind: None,
        icon: Some("dataFile".to_owned()),
        breadcrumbs: Vec::new(),
        load: OperationRef::with_request("delta.physical", request),
    };
    Ok(Value::icon_link(
        label,
        LinkTarget::DeferredPage {
            page: Box::new(descriptor),
        },
        "dataFile",
    ))
}

trait Sink {
    fn begin(&mut self, ordinal: usize) -> Result<(), AdapterFailure>;
    fn text(&mut self, label: &'static str, value: &str) -> Result<(), AdapterFailure>;
    fn debug(&mut self, label: &'static str, value: &dyn fmt::Debug) -> Result<(), AdapterFailure>;
    fn missing(&mut self, label: &'static str) -> Result<(), AdapterFailure> {
        self.text(label, "not declared")
    }
    fn link(
        &mut self,
        label: &'static str,
        r: &Request,
        section: Section,
        group: Option<u32>,
    ) -> Result<(), AdapterFailure>;
}
struct Encodings<'a>(FooterColumn<'a>);
impl fmt::Debug for Encodings<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.encodings()).finish()
    }
}
fn schema_walk<S: Sink>(
    node: FooterSchemaNode<'_>,
    depth: usize,
    ordinal: &mut usize,
    request: &Request,
    sink: &mut S,
) -> Result<(), AdapterFailure> {
    if depth > 32 {
        return Err(refused());
    }
    let current = *ordinal;
    *ordinal = add(*ordinal, 1)?;
    let start = request.offset as usize;
    if current >= start && current < start + WINDOW {
        sink.begin(current)?;
        sink.text("Physical source name", node.name())?;
        sink.debug("Physical schema depth", &depth)?;
        sink.debug("Physical type", &node.physical_type())?;
        match node.field_id() {
            Some(id) => sink.debug("Declared field ID", &id)?,
            None => sink.missing("Declared field ID")?,
        }
        match node.repetition() {
            Some(value) => sink.debug("Repetition", &value)?,
            None => sink.missing("Repetition")?,
        }
        sink.debug("Published converted annotation", &node.converted_type())?;
        match node.logical_type() {
            Some(value) => sink.debug("Published logical annotation", value)?,
            None => sink.missing("Published logical annotation")?,
        }
    }
    for index in 0..node.child_count() {
        schema_walk(
            node.child(index).ok_or_else(refused)?,
            depth + 1,
            ordinal,
            request,
            sink,
        )?;
    }
    Ok(())
}
fn describe<S: Sink>(
    footer: FooterEvidence<'_>,
    request: &Request,
    sink: &mut S,
    delivered: [u64; 2],
) -> Result<usize, AdapterFailure> {
    sink.begin(usize::MAX)?;
    sink.debug("Metadata bytes returned", &delivered[0])?;
    sink.debug("Data bytes returned", &delivered[1])?;
    let start = request.offset as usize;
    let total = match request.section {
        Section::Overview => {
            if start != 0 {
                return Err(refused());
            }
            sink.begin(0)?;
            sink.text("Evidence scope", SCOPE)?;
            sink.debug("Active Add ordinal", &request.active_file)?;
            sink.text("Parent source revision", &request.revision)?;
            sink.debug("Member extent", &footer.source_length())?;
            sink.debug("Framing footer body", &footer.footer_body_range())?;
            sink.debug("Declared Parquet version", &footer.version())?;
            sink.debug("Declared physical rows", &footer.declared_rows())?;
            sink.debug("Footer Row Group records", &footer.row_group_count())?;
            match footer.created_by() {
                Some(value) => sink.text("Created by", value)?,
                None => sink.missing("Created by")?,
            }
            sink.text("Statistics coverage", "NotCaptured")?;
            sink.link("Physical schema", request, Section::Schema, None)?;
            sink.link("Row Groups", request, Section::RowGroups, None)?;
            1
        }
        Section::Schema => {
            let mut count = 0;
            schema_walk(footer.schema(), 0, &mut count, request, sink)?;
            count
        }
        Section::RowGroups => {
            let total = footer.row_group_count();
            for index in start..(start + WINDOW).min(total) {
                let group = footer.row_group(index).ok_or_else(refused)?;
                sink.begin(index)?;
                sink.debug("Declared physical rows", &group.declared_rows())?;
                sink.debug(
                    "Declared uncompressed bytes",
                    &group.declared_uncompressed_bytes(),
                )?;
                sink.debug(
                    "Sum of declared chunk compressed bytes",
                    &group.sum_declared_compressed_bytes(),
                )?;
                match group.ordinal() {
                    Some(value) => sink.debug("Declared ordinal", &value)?,
                    None => sink.missing("Declared ordinal")?,
                }
                match group.declared_file_offset() {
                    Some(value) => sink.debug("Declared file offset", &value)?,
                    None => sink.missing("Declared file offset")?,
                }
                sink.debug("Column Chunk records", &group.column_count())?;
                sink.link(
                    "Column Chunks",
                    request,
                    Section::Columns,
                    Some(index as u32),
                )?;
            }
            total
        }
        Section::Columns => {
            let group = footer
                .row_group(request.row_group.ok_or_else(refused)? as usize)
                .ok_or_else(refused)?;
            let total = group.column_count();
            for index in start..(start + WINDOW).min(total) {
                let column = group.column(index).ok_or_else(refused)?;
                sink.begin(index)?;
                sink.debug("Physical path components (quoted)", &column.path())?;
                sink.debug("Physical type", &column.physical_type())?;
                sink.debug("Declared codec", &column.codec())?;
                sink.debug("Declared encoding set", &Encodings(column))?;
                sink.debug("Declared values", &column.declared_values())?;
                sink.debug(
                    "Declared compressed bytes",
                    &column.declared_compressed_bytes(),
                )?;
                sink.debug(
                    "Declared uncompressed bytes",
                    &column.declared_uncompressed_bytes(),
                )?;
                sink.debug(
                    "Declared Data Page offset",
                    &column.declared_data_page_offset(),
                )?;
                match column.declared_dictionary_page_offset() {
                    Some(value) => sink.debug("Declared dictionary offset", &value)?,
                    None => sink.missing("Declared dictionary offset")?,
                }
                sink.debug(
                    "Deprecated declared metadata offset",
                    &column.declared_metadata_offset(),
                )?;
                sink.debug("Statistics coverage", &column.statistics_coverage())?;
            }
            total
        }
    };
    if start > total || (total != 0 && start == total) || !start.is_multiple_of(WINDOW) {
        return Err(refused());
    }
    Ok(total)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Quote {
    pub model: usize,
    pub encoded: usize,
    pub entities: usize,
}
#[derive(Default)]
struct Budget {
    model: usize,
    json: usize,
    entities: usize,
    rows: usize,
    operations: usize,
}
impl Budget {
    fn storage<T>(&mut self, n: usize) -> Result<(), AdapterFailure> {
        self.model = add(
            self.model,
            Layout::array::<T>(n).map_err(|_| refused())?.size(),
        )?;
        Ok(())
    }
    fn string(&mut self, n: usize) -> Result<(), AdapterFailure> {
        self.model = add(self.model, mul(4, n.max(8))?)?;
        self.json = add(self.json, mul(6, n)?)?;
        Ok(())
    }
    fn operation(&mut self, revision: usize) -> Result<(), AdapterFailure> {
        // One SerializeStruct of5 fields. serde_json's selected Map uses either
        // one BTree leaf or IndexMap with entry Vec5/raw8 buckets. The full
        // BTree internal-node upper also covers the leaf; actual public Json
        // Layout and alignment are used, not a private enum mirror.
        let a = Layout::new::<serde_json::Value>().align().max(8);
        let entry = add(
            add(size_of::<String>(), size_of::<serde_json::Value>())?,
            add(8, 4 * (a - 1))?,
        )?;
        let btree = add(12 + 12 * size_of::<usize>() + 4 * (a - 1), mul(11, entry)?)?;
        let index = add(
            mul(5, entry)?,
            8 * (size_of::<usize>() + 1) + 16 + 2 * (a - 1),
        )?;
        self.model = add(self.model, btree.max(index))?;
        self.storage::<PageDescriptor>(1)?;
        self.string(96)?;
        self.string(64)?;
        self.string(2 * "dataFile".len() + "delta.physical".len())?;
        self.string(64 + revision)?;
        // If this actual Json Number selects arbitrary_precision, the three
        // u32 slots also request decimal Strings (at most10B each). Paying
        // this named branch does not qualify any wider constructor cohort.
        self.string(3 * 10)?;
        // Model OperationRef::validate calls encoded_len -> serde_json::to_vec.
        // Exact private request is <=256B at u32 max/revision<=128; request
        // serializer's geometric sum <=4*256, paid per actual invocation.
        self.model = add(self.model, 4 * MAX_OPERATION_JSON)?;
        self.operations = add(self.operations, 1)?;
        Ok(())
    }
    fn finish(mut self) -> Result<Quote, AdapterFailure> {
        self.storage::<Block>(self.entities)?;
        self.storage::<KeyValueRow>(mul(self.entities, ENTITY_ROWS)?)?;
        self.storage::<Value>(MAX_ACTIONS)?; // exact Page actions capacity
        for n in [96, 128, 32, 16, 32] {
            self.string(n)?;
        }
        // Frame/node punctuation: every private used model node has <=16
        // fields, ASCII keys<=32 bytes and each scalar<=20 decimal bytes.
        let nodes = add(
            add(self.rows, self.entities)?,
            add(mul(self.operations, 8)?, 8)?,
        )?;
        let encoded = add(self.json, mul(nodes, 16 * (32 + 4 + 20) + 2)?)?;
        // One first model/JSON/IO classification, native DTO copy and ErrorImpl
        // Box. No rendered source/SQL or arbitrary error chain is constructed.
        self.model = add(
            self.model,
            size_of::<prisena_model::document::DocumentError>()
                + 4 * (96 + 128 + 32)
                + size_of::<std::io::Error>()
                + size_of::<Box<str>>()
                + size_of::<[usize; 8]>(),
        )?;
        Ok(Quote {
            model: self.model,
            encoded,
            entities: self.entities,
        })
    }
}
impl Sink for Budget {
    fn begin(&mut self, _: usize) -> Result<(), AdapterFailure> {
        self.entities = add(self.entities, 1)?;
        self.string(64)
    }
    fn text(&mut self, label: &'static str, value: &str) -> Result<(), AdapterFailure> {
        self.rows = add(self.rows, 1)?;
        self.string(label.len())?;
        self.string(rendered_bytes(value))
    }
    fn debug(&mut self, label: &'static str, value: &dyn fmt::Debug) -> Result<(), AdapterFailure> {
        self.rows = add(self.rows, 1)?;
        self.string(label.len())?;
        let n = formatted_bytes(value)?;
        self.string(if n > MAX_TEXT_BYTES { SHORT.len() } else { n })
    }
    fn link(
        &mut self,
        label: &'static str,
        r: &Request,
        _: Section,
        _: Option<u32>,
    ) -> Result<(), AdapterFailure> {
        self.rows = add(self.rows, 1)?;
        self.string(label.len())?;
        self.string(label.len())?;
        self.operation(r.revision.len())
    }
}
struct Builder {
    blocks: Vec<Block>,
    rows: Vec<KeyValueRow>,
    ordinal: usize,
}
impl Builder {
    fn flush(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        let rows = std::mem::take(&mut self.rows);
        self.blocks.push(Block::KeyValues {
            title: Some(if self.ordinal == usize::MAX {
                "Source read counters".to_owned()
            } else {
                format!("Footer record #{}", self.ordinal)
            }),
            rows,
            layout: None,
            tool: None,
            icon: None,
            tone: None,
            provenance: Some(if self.ordinal == usize::MAX {
                BlockProvenance::ObservedRead
            } else {
                BlockProvenance::SourceArtifact
            }),
        });
    }
    fn push(&mut self, label: &'static str, value: Value) -> Result<(), AdapterFailure> {
        if self.rows.len() == self.rows.capacity() {
            return Err(refused());
        }
        self.rows.push(KeyValueRow::new(label, value));
        Ok(())
    }
}
impl Sink for Builder {
    fn missing(&mut self, label: &'static str) -> Result<(), AdapterFailure> {
        self.push(label, Value::absent("not declared"))
    }
    fn begin(&mut self, ordinal: usize) -> Result<(), AdapterFailure> {
        self.flush();
        self.ordinal = ordinal;
        self.rows = Vec::with_capacity(ENTITY_ROWS);
        Ok(())
    }
    fn text(&mut self, label: &'static str, value: &str) -> Result<(), AdapterFailure> {
        self.push(label, text(value))
    }
    fn debug(&mut self, label: &'static str, value: &dyn fmt::Debug) -> Result<(), AdapterFailure> {
        self.push(label, formatted(value)?)
    }
    fn link(
        &mut self,
        label: &'static str,
        r: &Request,
        section: Section,
        group: Option<u32>,
    ) -> Result<(), AdapterFailure> {
        self.push(label, link(r, section, 0, group, label)?)
    }
}
pub(super) fn quote(
    footer: FooterEvidence<'_>,
    request: &Request,
    delivered: [u64; 2],
) -> Result<Quote, AdapterFailure> {
    let mut b = Budget::default();
    describe(footer, request, &mut b, delivered)?;
    for _ in 0..MAX_ACTIONS {
        b.operation(request.revision.len())?;
    }
    b.string(2 * request.revision.len())?;
    b.finish()
}
pub(super) fn upper_quote() -> Result<Quote, AdapterFailure> {
    let mut b = Budget::default();
    for index in 0..WINDOW + 1 {
        b.begin(index)?;
    }
    for _ in 0..(WINDOW + 1) * ENTITY_ROWS {
        b.rows = add(b.rows, 1)?;
        b.string(64)?;
        b.string(MAX_TEXT_BYTES)?;
    }
    for _ in 0..WINDOW + MAX_ACTIONS {
        b.operation(128)?;
    }
    b.string(2 * 128)?;
    b.finish()
}
pub(super) fn page(
    footer: FooterEvidence<'_>,
    request: &Request,
    q: Quote,
    members: [Option<u32>; 2],
    delivered: [u64; 2],
) -> Result<DocumentPageResultV1, AdapterFailure> {
    let mut b = Builder {
        blocks: Vec::with_capacity(q.entities),
        rows: Vec::new(),
        ordinal: 0,
    };
    let total = describe(footer, request, &mut b, delivered)?;
    b.flush();
    let mut actions = Vec::with_capacity(MAX_ACTIONS);
    if request.section == Section::Overview {
        // The footer record already links its schema and Row Groups; the bar
        // moves between held Adds.
        for (member, label) in members
            .into_iter()
            .zip(["Previous held Add", "Next held Add"])
        {
            if let Some(active_file) = member {
                let member_request = Request {
                    active_file,
                    section: Section::Overview,
                    offset: 0,
                    row_group: None,
                    revision: request.revision.clone(),
                };
                actions.push(link(&member_request, Section::Overview, 0, None, label)?);
            }
        }
    } else {
        actions.push(link(
            request,
            Section::Overview,
            0,
            None,
            "Physical footer",
        )?);
        if request.section == Section::Columns {
            actions.push(link(request, Section::RowGroups, 0, None, "Row Groups")?);
        }
        if request.offset != 0 {
            actions.push(link(
                request,
                request.section,
                request.offset - WINDOW as u32,
                request.row_group,
                "Previous window",
            )?);
        }
        if request.offset as usize + WINDOW < total {
            actions.push(link(
                request,
                request.section,
                request.offset + WINDOW as u32,
                request.row_group,
                "Next window",
            )?);
        }
    }
    debug_assert!(actions.len() <= MAX_ACTIONS);
    Ok(DocumentPageResultV1::new(Page {
        id: id(request),
        title: format!(
            "Held physical Parquet · Add #{} · {} · #{}",
            request.active_file,
            request.section.name(),
            request.offset
        ),
        kind: Some("Physical footer declarations".to_owned()),
        icon: Some("dataFile".to_owned()),
        breadcrumbs: Vec::new(),
        tags: Vec::new(),
        actions,
        blocks: b.blocks,
        load: None,
        detail: None,
    }))
}

pub(super) fn navigation_bytes(
    revision: &str,
    actions: &[Value],
    capacity: usize,
) -> Result<usize, AdapterFailure> {
    if revision.len() > 128 {
        return Err(refused());
    }
    let mut b = Budget::default();
    b.operation(revision.len())?;
    b.string("Held physical Parquet footer".len())?;
    b.string("Held physical Parquet footer".len())?;
    if actions.len() == capacity {
        b.storage::<Value>(add(actions.len(), 1)?)?;
    }
    Ok(b.model)
}
pub(super) fn navigation(active: u32, revision: &str) -> Result<Value, AdapterFailure> {
    let request = Request {
        active_file: active,
        section: Section::Overview,
        offset: 0,
        row_group: None,
        revision: revision.to_owned(),
    };
    link(
        &request,
        Section::Overview,
        0,
        None,
        "Held physical Parquet footer",
    )
}

#[cfg(test)]
#[path = "footer_document_tests.rs"]
mod tests;
