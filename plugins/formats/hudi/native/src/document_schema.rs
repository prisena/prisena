//! Declared logical schema from the ORIGINAL latest captured commit token.
//! No source I/O, Query P, physical schema, rows, defaults or evolution.
//! Caller reserves working_quote under the actual Open C BEFORE this producer;
//! that original guard outlives the resulting model AND bounded encoding.
use super::*;
use crate::{
    cow_capture::{CowScope, mor::FrozenMorCandidate},
    timeline_capture::{self, ActiveTimeline},
};
use prisena_format_worker_runtime::LocalSourceEntryKind;
use prisena_hudi::{
    commit::{self, mor as commit_mor},
    cow_schema::{self, OwnedSchema, PureNodeKind},
    cow_selection::{SchemaSource, TextRange},
};
use prisena_json::{self as json, JsonError, JsonLimits, Kind};
use prisena_model::DataTypeFamily;
use prisena_model::document::{
    MAX_DOCUMENT_PAGES, MAX_OUTLINE_NODES, TreeTableExpansion, TreeTableRow,
};
use prisena_plugin_sdk::local_table::TableMemberId;
use std::{alloc::Layout, convert::Infallible, ops::Range};

const PAGE: &str = "declared-schema";
const TITLE: &str = "Declared logical schema";
const MODEL_WORK: usize = 4 * 1024 * 1024;
const COLUMNS: usize = 4;
const ID_BYTES: usize = 64;

fn limited(axis: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiDocumentLimit", axis)
}
fn mismatch(axis: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiDocumentEvidenceMismatch", axis)
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b).ok_or_else(|| limited("schema-arithmetic"))
}
fn mul(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_mul(b).ok_or_else(|| limited("schema-arithmetic"))
}
fn slots<T>(n: usize) -> Result<usize, AdapterFailure> {
    Layout::array::<T>(n)
        .map(|l| l.size())
        .map_err(|_| limited("schema-layout"))
}
fn reserve<T>(n: usize) -> Result<Vec<T>, AdapterFailure> {
    let mut out = Vec::new();
    out.try_reserve_exact(n)
        .map_err(|_| limited("schema-allocation"))?;
    if out.capacity() != n {
        return Err(limited("schema-capacity"));
    }
    Ok(out)
}
fn schema_limits() -> cow_schema::Limits {
    cow_schema::Limits {
        outer_bytes: timeline_capture::MAX_PAYLOAD_BYTES,
        decoded_bytes: timeline_capture::MAX_PAYLOAD_BYTES,
        ..Default::default()
    }
}
fn token_limits() -> JsonLimits {
    JsonLimits {
        max_input_bytes: timeline_capture::MAX_PAYLOAD_BYTES,
        max_depth: 0,
        max_nodes: 1,
        max_string_bytes: timeline_capture::MAX_PAYLOAD_BYTES,
        max_total_string_bytes: timeline_capture::MAX_PAYLOAD_BYTES,
        max_container_items: 0,
        max_total_container_items: 0,
        max_number_bytes: 0,
        max_work_steps: cow_schema::MAX_WORK_STEPS,
    }
}
fn declaration_limits() -> commit_mor::Limits {
    let mut l = commit_mor::Limits::default();
    l.commit.json.max_input_bytes = timeline_capture::MAX_PAYLOAD_BYTES;
    l.commit.partitions = crate::cow_capture::mor::MAX_GROUPS;
    l.commit.writes = crate::cow_capture::MAX_SELECTED;
    l.logs = crate::cow_capture::MAX_SELECTED;
    l.logs_per_stat = crate::cow_capture::mor::MAX_LOGS;
    l.unadmitted_fields = crate::cow_capture::MAX_SELECTED;
    l
}
/// Source-bound upper for the new TreeTable validation BTreeMap<&str,u8>.
/// Rust 1.98.1 alloc btree/node.rs has B=6, 11 key/value slots and 12 edges.
/// Round EACH field up to pointer alignment; this upper is independent of
/// private repr(Rust) field order. At most one live node per inserted row plus
/// one temporary root is charged. This is requested Layout, never allocator/RSS.
fn tree_validation_quote() -> Result<usize, AdapterFailure> {
    let a = std::mem::align_of::<usize>();
    let align = |n: usize| n.div_ceil(a) * a;
    let per_node = add(
        add(align(size_of::<usize>()), 2 * align(size_of::<u16>()))?,
        add(
            mul(11, align(size_of::<&str>()) + align(size_of::<u8>()))?,
            mul(12, align(size_of::<usize>()))?,
        )?,
    )?;
    mul(cow_schema::MAX_NODES + 1, per_node)
}
/// Independent original-C contribution, including simultaneous metadata Index /
/// declarations, decoded strict arena, new model/append relocation/validation.
/// The common bounded encoder is separately quoted once for the WHOLE result.
/// Existing properties/timeline/COW model and SDK source/error owners remain
/// their actual original components, not credit or authority from this quote.
/// The parse of the chosen declaration: its metadata Index or MOR
/// declarations, and the decoded strict arena.
fn parse_quote() -> Result<(usize, usize), AdapterFailure> {
    let n = timeline_capture::MAX_PAYLOAD_BYTES;
    let source = commit_mor::storage_quote::<Infallible>(n, &declaration_limits())
        .map_err(|_| limited("schema-metadata-quote"))?
        .peak_requested_bytes
        .max(
            json::index_storage_quote::<Infallible>(n, &token_limits())
                .map_err(|_| limited("schema-token-quote"))?,
        );
    // The outer schema quote adds n owned decoded bytes to the exact independent
    // borrowed-inner envelope. No fabricated Text/outer token is constructed.
    let arena = add(
        cow_schema::inner_storage_quote(n, &schema_limits())
            .map_err(|_| limited("schema-arena-quote"))?
            .peak_requested_bytes,
        n,
    )?;
    Ok((source, arena))
}
pub(crate) fn working_quote() -> Result<u64, AdapterFailure> {
    let (source, arena) = parse_quote()?;
    let rows = slots::<TreeTableRow>(cow_schema::MAX_NODES)?;
    let cells = slots::<Value>(cow_schema::MAX_NODES * COLUMNS)?;
    // Names in the arena total <=MAX_NAME_BYTES. Field and definition columns
    // copy that family once each; root/fullname display has one additional copy.
    let names = mul(cow_schema::MAX_NAME_BYTES, 3)?;
    let row_text = mul(cow_schema::MAX_NODES, 3 * ID_BYTES + 64 + 96)?;
    let fixed = 16 * MAX_TEXT_BYTES;
    let shells = size_of::<Page>()
        + size_of::<OutlineNode>()
        + 4 * size_of::<Block>()
        + 16 * size_of::<KeyValueRow>()
        + COLUMNS * size_of::<TableColumn>();
    // Existing vectors can relocate when one page/node/block is appended.
    let append = add(
        slots::<Page>(2 * MAX_DOCUMENT_PAGES)?,
        add(
            slots::<OutlineNode>(2 * MAX_OUTLINE_NODES)?,
            slots::<Block>(2 * MAX_PAGE_BLOCKS)?,
        )?,
    )?;
    // Model linked_pages/values construct temporary borrowed-reference Vecs.
    // Geometric old+new requests are bounded independently of the model cells.
    let validation_refs = slots::<usize>(6 * (COLUMNS + 1) * cow_schema::MAX_NODES)?;
    let total = [
        source,
        arena,
        rows,
        cells,
        names,
        row_text,
        fixed,
        shells,
        append,
        tree_validation_quote()?,
        validation_refs,
        // The schema token, marked in its instant's windows (D25).
        super::timeline::payload_marks_quote(1, "Schema declaration".len())
            .ok_or_else(|| limited("schema-arithmetic"))?,
    ]
    .into_iter()
    .try_fold(0, add)?;
    u64::try_from(total).map_err(|_| limited("schema-arithmetic"))
}

struct Meter<C> {
    used: usize,
    check: C,
}
impl<C: FnMut() -> Result<(), AdapterFailure>> Meter<C> {
    fn step(&mut self, n: usize) -> Result<(), AdapterFailure> {
        self.used = add(self.used, n)?;
        if self.used > MODEL_WORK {
            return Err(limited("schema-model-work"));
        }
        let mut left = n.max(1);
        while left != 0 {
            (self.check)()?;
            left -= left.min(1024);
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
enum Selected {
    Unavailable(&'static str),
    Cow(TextRange),
    CowAbsent(usize),
    Mor(usize),
}
fn choose(
    cow: &CowScope,
    mor: Option<&FrozenMorCandidate>,
    timeline: &ActiveTimeline,
    check: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Selected, AdapterFailure> {
    check()?;
    if timeline.entries.len() > timeline_capture::MAX_ENTRIES {
        return Err(limited("schema-timeline-count"));
    }
    if let Some(candidate) = mor {
        if timeline.profile != Some(prisena_hudi::timeline::TimelineProfile::Table6Layout1) {
            return Err(mismatch("schema-mor-profile"));
        }
        let mut selected = None;
        for (n, entry) in timeline.entries.iter().enumerate() {
            check()?;
            if entry.canonical
                && entry.completed
                && entry.kind == LocalSourceEntryKind::File
                && entry.name.strip_suffix(".deltacommit")
                    == Some(candidate.latest_completed.as_str())
                && selected.replace(n).is_some()
            {
                return Err(mismatch("schema-mor-ambiguous-completion"));
            }
        }
        return selected
            .map(Selected::Mor)
            .ok_or_else(|| mismatch("schema-mor-positive-completion"));
    }
    let CowScope::Frozen(recipe) = cow else {
        return Ok(Selected::Unavailable(
            "latest completed schema was not captured for this metadata-only profile",
        ));
    };
    Ok(match recipe.selection.schema() {
        SchemaSource::NoCompletedWrite { .. } => {
            Selected::Unavailable("no completed write schema; create.schema is not substituted")
        }
        SchemaSource::Commit {
            active_ordinal,
            outer_declaration: None,
        } => Selected::CowAbsent(active_ordinal),
        SchemaSource::Commit {
            active_ordinal,
            outer_declaration: Some(span),
        } => {
            if span.active_ordinal != active_ordinal {
                return Err(mismatch("schema-cow-source-ordinal"));
            }
            Selected::Cow(span)
        }
    })
}
struct Evidence<'a> {
    entry: &'a timeline_capture::Entry,
    directory: &'a str,
    range: Range<usize>,
    decoded: Option<usize>,
    schema_token: bool,
}
enum Interpretation {
    Available(OwnedSchema),
    Unavailable {
        reason: &'static str,
        decoded_offset: Option<usize>,
    },
}
fn unavailable(reason: &'static str) -> Interpretation {
    Interpretation::Unavailable {
        reason,
        decoded_offset: None,
    }
}
fn json_failure(e: JsonError<AdapterFailure>) -> AdapterFailure {
    match e {
        JsonError::Interrupted(original) => original,
        JsonError::Limit { .. } => limited("schema-json-work-or-size"),
        JsonError::Allocation { .. } => limited("schema-json-allocation"),
        _ => mismatch("schema-original-json"),
    }
}
fn semantic(e: cow_schema::Error<AdapterFailure>) -> Result<Interpretation, AdapterFailure> {
    match e {
        cow_schema::Error::Interrupted(original) => Err(original),
        cow_schema::Error::Unsupported { feature, offset } => Ok(Interpretation::Unavailable {
            reason: feature,
            decoded_offset: Some(offset),
        }),
        cow_schema::Error::Invalid { field, offset } => Ok(Interpretation::Unavailable {
            reason: field,
            decoded_offset: Some(offset),
        }),
        cow_schema::Error::Json(JsonError::Syntax { offset, .. }) => {
            Ok(Interpretation::Unavailable {
                reason: "invalid decoded schema JSON",
                decoded_offset: Some(offset),
            })
        }
        cow_schema::Error::Json(e) => Err(json_failure(e)),
        cow_schema::Error::Allocation => Err(limited("schema-arena-allocation")),
        cow_schema::Error::Limit { .. } | cow_schema::Error::Quote(_) => {
            Err(limited("schema-arena-work-or-size"))
        }
    }
}
fn inspect(
    text: json::Text<'_>,
    check: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Interpretation, AdapterFailure> {
    // Recheck the actual token's own quote before ANY strict arena allocation.
    cow_schema::storage_quote(text, &schema_limits()).map_err(|_| limited("schema-arena-quote"))?;
    match cow_schema::inspect(text, &schema_limits(), check) {
        Ok(schema) => Ok(Interpretation::Available(schema)),
        Err(e) => semantic(e),
    }
}
fn primitive(kind: PureNodeKind) -> &'static str {
    match kind {
        PureNodeKind::Boolean => "boolean",
        PureNodeKind::Int => "int",
        PureNodeKind::Long => "long",
        PureNodeKind::Float => "float",
        PureNodeKind::Double => "double",
        PureNodeKind::Bytes => "bytes",
        PureNodeKind::String => "string",
        PureNodeKind::Date => "int / date",
        PureNodeKind::TimestampMicros => "long / timestamp-micros",
        PureNodeKind::Decimal10_5 => "bytes / decimal(10,5)",
        PureNodeKind::Record => "record",
        PureNodeKind::Array => "array",
        PureNodeKind::Map => "map (implicit string keys)",
    }
}
/// A declared Avro type's Data Type family.
fn family(kind: PureNodeKind) -> DataTypeFamily {
    match kind {
        PureNodeKind::Boolean => DataTypeFamily::Boolean,
        PureNodeKind::Int
        | PureNodeKind::Long
        | PureNodeKind::Float
        | PureNodeKind::Double
        | PureNodeKind::Decimal10_5 => DataTypeFamily::Number,
        PureNodeKind::Bytes => DataTypeFamily::Binary,
        PureNodeKind::String => DataTypeFamily::Text,
        PureNodeKind::Date | PureNodeKind::TimestampMicros => DataTypeFamily::Temporal,
        PureNodeKind::Record | PureNodeKind::Array | PureNodeKind::Map => DataTypeFamily::Nested,
    }
}
/// A declared Avro type beside its Data Type family mark.
fn type_value(kind: PureNodeKind) -> Value {
    let family = family(kind);
    Value::data_type(
        primitive(kind),
        family,
        prisena_model::document::TypeLayer::Logical,
    )
}
fn declared_cell(text: &str) -> Value {
    if text.len() <= MAX_TEXT_BYTES && representable(text) {
        Value::text(text)
    } else {
        Value::absent(
            "declaration exceeds the generic cell bound; exact token is in the linked original source",
        )
    }
}
fn row_id(n: usize) -> String {
    format!("declared-type-{n}")
}
fn tree<C: FnMut() -> Result<(), AdapterFailure>>(
    schema: &OwnedSchema,
    source_page: &str,
    meter: &mut Meter<C>,
) -> Result<Block, AdapterFailure> {
    let all = schema.nodes();
    if all.len() > cow_schema::MAX_NODES {
        return Err(limited("schema-nodes"));
    }
    let mut rows = reserve(all.len())?;
    let mut parents = [(0usize, 0usize); cow_schema::MAX_DEPTH + 1];
    let mut depth = 0;
    for (n, node) in all.iter().enumerate() {
        while depth > 0 && n >= parents[depth - 1].1 {
            depth -= 1;
        }
        let parent = (depth != 0).then(|| parents[depth - 1].0);
        if node.next() <= n
            || node.next() > all.len()
            || node.child().is_some_and(|child| child != n + 1)
        {
            return Err(mismatch("schema-arena-shape"));
        }
        let name = schema.field_name(n).unwrap_or(match parent {
            None => "root",
            Some(parent) => match all[parent].kind() {
                PureNodeKind::Array => "items",
                PureNodeKind::Map => "values",
                _ => "type",
            },
        });
        // The leaf lookup scans its bounded definition arena; prepay the
        // complete possible scan before calling, rather than hide that work.
        meter.step(cow_schema::MAX_NODES)?;
        let definition = schema.definition_name(n);
        meter.step(add(
            1 + source_page.len(),
            add(name.len(), definition.map_or(0, str::len))?,
        )?)?;
        rows.push(TreeTableRow {
            id: row_id(n),
            parent_id: parent.map(row_id),
            depth: u8::try_from(depth + 1).map_err(|_| limited("schema-depth"))?,
            cells: vec![
                declared_cell(name),
                type_value(node.kind()),
                Value::boolean(node.nullable()),
                definition.map_or_else(|| Value::absent("not a named record"), declared_cell),
            ],
            link: Some(LinkTarget::Page {
                page_id: source_page.into(),
            }),
            icon: None,
        });
        if node.child().is_some() {
            if depth == parents.len() {
                return Err(limited("schema-depth"));
            }
            parents[depth] = (n, node.next());
            depth += 1;
        }
    }
    Ok(Block::TreeTable {
        title: Some(TITLE.into()),
        columns: vec![
            column("name", "Declared field / component", ValueKind::Text),
            column("type", "Declared logical type", ValueKind::Type),
            column("nullable", "Allows null", ValueKind::Boolean),
            column("definition", "Declared record fullname", ValueKind::Text),
        ],
        rows,
        expanded: TreeTableExpansion::All {},
        filterable: true,
        total: Some(all.len() as u64),
        more: None,
        tool: None,
        icon: Some("schema".into()),
        tone: None,
        provenance: Some(BlockProvenance::DecoderNative),
    })
}
fn render<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &mut InspectionDocumentV1,
    evidence: Option<Evidence<'_>>,
    interpretation: Interpretation,
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    meter.step(1)?;
    if document.pages.len() >= MAX_DOCUMENT_PAGES
        || document.outline.len() >= MAX_OUTLINE_NODES
        || document.pages.iter().any(|p| p.id == PAGE)
        || document.outline.iter().any(|p| p.id == PAGE)
    {
        return Err(limited("schema-document-shape"));
    }
    if document
        .pages
        .first()
        .is_none_or(|p| p.blocks.len() >= MAX_PAGE_BLOCKS)
    {
        return Err(limited("schema-overview-blocks"));
    }
    let mut rows = reserve(10)?;
    let mut raw = None;
    if let Some(e) = &evidence {
        let reference = format!("{}/{}", e.directory, e.entry.name);
        let target = format!(
            "timeline-raw-{}-{}",
            e.entry.ordinal,
            e.range.start / RAW_WINDOW * RAW_WINDOW
        );
        if !document.pages.iter().any(|p| p.id == target) {
            return Err(mismatch("schema-original-page"));
        }
        // The token this page reads, marked where the member's captured
        // bytes show it (D25).
        if e.schema_token {
            super::timeline::mark_payload_tokens(
                document,
                &[super::timeline::PayloadToken {
                    ordinal: e.entry.ordinal,
                    range: e.range.clone(),
                    label: "Schema declaration".into(),
                }],
                &mut meter.check,
            )?;
        }
        rows.push(KeyValueRow::new(
            "Captured completed member",
            cell(&reference),
        ));
        rows.push(KeyValueRow::new(
            if e.schema_token {
                "Original schema token first byte"
            } else {
                "Captured completed member first byte"
            },
            Value::count(e.range.start as u64),
        ));
        rows.push(KeyValueRow::new(
            if e.schema_token {
                "Original schema token end byte"
            } else {
                "Captured completed member end byte"
            },
            Value::count(e.range.end as u64),
        ));
        rows.push(KeyValueRow::new(
            "Decoded schema bytes",
            e.decoded.map_or_else(
                || Value::absent("not a schema string"),
                |n| Value::bytes(n as u64),
            ),
        ));
        rows.push(KeyValueRow::new(
            "Original captured source",
            link(
                target.clone(),
                "Original token window; browse the complete captured member".into(),
            ),
        ));
        raw = Some(target);
    }
    let mut blocks = reserve(3)?;
    // The declaration's figures open its page (D26).
    blocks.push(page_figures(
        TITLE,
        "schema",
        vec![
            KeyValueRow::new(
                "Type nodes",
                match &interpretation {
                    Interpretation::Available(schema) => Value::count(schema.nodes().len() as u64),
                    Interpretation::Unavailable { reason, .. } => Value::absent(*reason),
                },
            )
            .with_icon("schema")
            .with_detail("In the declared schema"),
            KeyValueRow::new(
                "Declared bytes",
                evidence.as_ref().and_then(|e| e.decoded).map_or_else(
                    || Value::absent("not a schema string"),
                    |n| Value::bytes(n as u64),
                ),
            )
            .with_icon("schema")
            .with_detail("Of the decoded declaration"),
        ],
    ));
    match &interpretation {
        Interpretation::Available(schema) => rows.push(KeyValueRow::new(
            "Declaration status",
            Value::text(format!(
                "Strict declared schema: {} type nodes",
                schema.nodes().len()
            )),
        )),
        Interpretation::Unavailable {
            reason,
            decoded_offset,
        } => {
            rows.push(KeyValueRow::new(
                "Declared logical schema",
                Value::absent(*reason),
            ));
            if let Some(offset) = decoded_offset {
                rows.push(KeyValueRow::new(
                    "Decoded schema diagnostic byte",
                    Value::count(*offset as u64),
                ));
            }
        }
    }
    blocks.push(properties_facts(TITLE, rows));
    if let Interpretation::Available(schema) = &interpretation {
        blocks.push(tree(
            schema,
            raw.as_deref()
                .ok_or_else(|| mismatch("schema-original-page"))?,
            meter,
        )?);
    }
    let mut output = page(PAGE.into(), TITLE.into(), blocks);
    output.kind = Some("Declared schema".into());
    document
        .pages
        .try_reserve_exact(1)
        .map_err(|_| limited("schema-page-allocation"))?;
    document
        .outline
        .try_reserve_exact(1)
        .map_err(|_| limited("schema-outline-allocation"))?;
    document.pages[0]
        .blocks
        .try_reserve_exact(1)
        .map_err(|_| limited("schema-navigation-allocation"))?;
    document.outline.push(OutlineNode {
        id: PAGE.into(),
        label: TITLE.into(),
        page_id: Some(PAGE.into()),
        icon: Some("schema".into()),
        ..Default::default()
    });
    document.pages.push(output);
    document.pages[0].blocks.push(facts(
        "Inspect declared schema",
        vec![KeyValueRow::new(TITLE, link(PAGE.into(), TITLE.into()))],
        BlockProvenance::DecoderNative,
    ));
    meter.step(1)
}
/// Payload accessor is the actual still-live TableInputCapture metadata lookup,
/// never a new SDK read. No metadata/source/arena/Job is retained in the Session.
pub(crate) fn append<'a>(
    document: &mut InspectionDocumentV1,
    cow: &CowScope,
    mor: Option<&FrozenMorCandidate>,
    timeline: &ActiveTimeline,
    mut payload: impl FnMut(TableMemberId) -> Result<&'a [u8], AdapterFailure>,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    let selected = choose(cow, mor, timeline, &mut check)?;
    let mut meter = Meter { used: 0, check };
    let ordinal = match selected {
        Selected::Unavailable(reason) => {
            return render(document, None, unavailable(reason), &mut meter);
        }
        Selected::Cow(span) => span.active_ordinal,
        Selected::CowAbsent(n) | Selected::Mor(n) => n,
    };
    let entry = timeline
        .entries
        .get(ordinal)
        .ok_or_else(|| mismatch("schema-source-ordinal"))?;
    if !entry.canonical || !entry.completed || entry.kind != LocalSourceEntryKind::File {
        return Err(mismatch("schema-source-state"));
    }
    let bytes = payload(
        entry
            .payload
            .ok_or_else(|| mismatch("schema-source-payload"))?,
    )?;
    if bytes.len() > timeline_capture::MAX_PAYLOAD_BYTES {
        return Err(limited("schema-source-bytes"));
    }
    match selected {
        Selected::Cow(span) => {
            from_cow(document, entry, timeline.directory, bytes, span, &mut meter)
        }
        Selected::CowAbsent(_) => render(
            document,
            Some(Evidence {
                entry,
                directory: timeline.directory,
                range: 0..bytes.len(),
                decoded: None,
                schema_token: false,
            }),
            unavailable(
                "latest completed commit has no schema string declaration; create.schema is not substituted",
            ),
            &mut meter,
        ),
        Selected::Mor(_) => from_mor(
            document,
            entry,
            timeline.directory,
            bytes,
            &mor.ok_or_else(|| mismatch("schema-mor-candidate"))?
                .latest_completed,
            &mut meter,
        ),
        Selected::Unavailable(_) => Err(mismatch("schema-selected-source")),
    }
}
// Plain captured-byte projections shared by production and component tests.
// These accept no source/SDK/funding token and never publish a Session.
fn from_cow<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &mut InspectionDocumentV1,
    entry: &timeline_capture::Entry,
    directory: &str,
    bytes: &[u8],
    span: TextRange,
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    let encoded = bytes
        .get(span.start..span.end)
        .ok_or_else(|| mismatch("schema-source-span"))?;
    json::index_storage_quote::<AdapterFailure>(encoded.len(), &token_limits())
        .map_err(json_failure)?;
    let index = json::index(encoded, &token_limits(), &mut meter.check).map_err(json_failure)?;
    let text = index
        .text(0)
        .filter(|_| index.node(0).kind == Kind::String)
        .ok_or_else(|| mismatch("schema-source-token"))?;
    if text.decoded_len() != span.decoded_len {
        return Err(mismatch("schema-source-decoded-length"));
    }
    let interpretation = inspect(text, &mut meter.check)?;
    render(
        document,
        Some(Evidence {
            entry,
            directory,
            range: span.start..span.end,
            decoded: Some(span.decoded_len),
            schema_token: true,
        }),
        interpretation,
        meter,
    )
}
fn from_mor<C: FnMut() -> Result<(), AdapterFailure>>(
    document: &mut InspectionDocumentV1,
    entry: &timeline_capture::Entry,
    directory: &str,
    bytes: &[u8],
    latest: &str,
    meter: &mut Meter<C>,
) -> Result<(), AdapterFailure> {
    let limits = declaration_limits();
    commit_mor::storage_quote::<AdapterFailure>(bytes.len(), &limits).map_err(commit_failure)?;
    let declared =
        commit_mor::decode(bytes, latest, limits, &mut meter.check).map_err(commit_failure)?;
    match declared.schema_json {
        commit_mor::Declaration::Value { value, source } => {
            let interpretation = inspect(value, &mut meter.check)?;
            render(
                document,
                Some(Evidence {
                    entry,
                    directory,
                    range: source.range,
                    decoded: Some(value.decoded_len()),
                    schema_token: true,
                }),
                interpretation,
                meter,
            )
        }
        commit_mor::Declaration::Null { source } => render(
            document,
            Some(Evidence {
                entry,
                directory,
                range: source.range,
                decoded: None,
                schema_token: true,
            }),
            unavailable("latest completed schema is explicit JSON null"),
            meter,
        ),
        commit_mor::Declaration::Absent => render(
            document,
            Some(Evidence {
                entry,
                directory,
                range: 0..bytes.len(),
                decoded: None,
                schema_token: false,
            }),
            unavailable(
                "latest completed schema string is absent; create.schema is not substituted",
            ),
            meter,
        ),
    }
}

/// What [`top_level_fields`] requests: the same parse as the schema page and
/// at most every field's name, owned, beside its family.
pub(crate) fn names_working_quote() -> Result<u64, AdapterFailure> {
    let (source, arena) = parse_quote()?;
    let names = add(
        slots::<(String, DataTypeFamily)>(cow_schema::MAX_FIELDS)?,
        cow_schema::MAX_NAME_BYTES,
    )?;
    u64::try_from(add(add(source, arena)?, names)?).map_err(|_| limited("schema-arithmetic"))
}

/// The declared schema's top-level fields, in declared order, each name
/// beside its type's family, for the Open's Query column hints (D15) and its
/// Rows block's (D23): the declaration the schema page reads, parsed again
/// under [`names_working_quote`]. Empty when no schema is available or its
/// root is not a record.
pub(crate) fn top_level_fields<'a>(
    cow: &CowScope,
    mor: Option<&FrozenMorCandidate>,
    timeline: &ActiveTimeline,
    mut payload: impl FnMut(TableMemberId) -> Result<&'a [u8], AdapterFailure>,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Vec<(String, DataTypeFamily)>, AdapterFailure> {
    let selected = choose(cow, mor, timeline, &mut check)?;
    let ordinal = match selected {
        Selected::Cow(span) => span.active_ordinal,
        Selected::Mor(n) => n,
        Selected::CowAbsent(_) | Selected::Unavailable(_) => return Ok(Vec::new()),
    };
    let entry = timeline
        .entries
        .get(ordinal)
        .ok_or_else(|| mismatch("schema-source-ordinal"))?;
    if !entry.canonical || !entry.completed || entry.kind != LocalSourceEntryKind::File {
        return Err(mismatch("schema-source-state"));
    }
    let bytes = payload(
        entry
            .payload
            .ok_or_else(|| mismatch("schema-source-payload"))?,
    )?;
    if bytes.len() > timeline_capture::MAX_PAYLOAD_BYTES {
        return Err(limited("schema-source-bytes"));
    }
    match selected {
        Selected::Cow(span) => cow_fields(bytes, span, &mut check),
        _ => mor_fields(
            bytes,
            &mor.ok_or_else(|| mismatch("schema-mor-candidate"))?
                .latest_completed,
            &mut check,
        ),
    }
}
/// A COW commit's declared top-level fields, from its schema string token.
fn cow_fields(
    bytes: &[u8],
    span: TextRange,
    check: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Vec<(String, DataTypeFamily)>, AdapterFailure> {
    let encoded = bytes
        .get(span.start..span.end)
        .ok_or_else(|| mismatch("schema-source-span"))?;
    json::index_storage_quote::<AdapterFailure>(encoded.len(), &token_limits())
        .map_err(json_failure)?;
    let index = json::index(encoded, &token_limits(), &mut *check).map_err(json_failure)?;
    let text = index
        .text(0)
        .filter(|_| index.node(0).kind == Kind::String)
        .ok_or_else(|| mismatch("schema-source-token"))?;
    if text.decoded_len() != span.decoded_len {
        return Err(mismatch("schema-source-decoded-length"));
    }
    match inspect(text, check)? {
        Interpretation::Available(schema) => fields(&schema),
        Interpretation::Unavailable { .. } => Ok(Vec::new()),
    }
}
/// A MOR commit's declared top-level fields, from its decoded declarations.
fn mor_fields(
    bytes: &[u8],
    latest: &str,
    check: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Vec<(String, DataTypeFamily)>, AdapterFailure> {
    let limits = declaration_limits();
    commit_mor::storage_quote::<AdapterFailure>(bytes.len(), &limits).map_err(commit_failure)?;
    let declared =
        commit_mor::decode(bytes, latest, limits, &mut *check).map_err(commit_failure)?;
    let commit_mor::Declaration::Value { value, .. } = declared.schema_json else {
        return Ok(Vec::new());
    };
    match inspect(value, check)? {
        Interpretation::Available(schema) => fields(&schema),
        Interpretation::Unavailable { .. } => Ok(Vec::new()),
    }
}
/// The root record's direct children in the pre-order arena: each field's
/// subtree ends where its `next` begins.
fn fields(schema: &OwnedSchema) -> Result<Vec<(String, DataTypeFamily)>, AdapterFailure> {
    let nodes = schema.nodes();
    let Some(root) = nodes.first() else {
        return Ok(Vec::new());
    };
    if root.kind() != PureNodeKind::Record || root.child().is_none() {
        return Ok(Vec::new());
    }
    let end = root.next().min(nodes.len());
    let mut fields = 0;
    let mut n = 1;
    while n < end {
        let next = nodes[n].next();
        if next <= n {
            return Err(mismatch("schema-arena-shape"));
        }
        fields += 1;
        n = next;
    }
    if fields > cow_schema::MAX_FIELDS {
        return Err(limited("schema-fields"));
    }
    let mut names = reserve::<(String, DataTypeFamily)>(fields)?;
    let mut n = 1;
    while n < end {
        let name = schema
            .field_name(n)
            .ok_or_else(|| mismatch("schema-field-name"))?;
        let mut owned = String::new();
        owned
            .try_reserve_exact(name.len())
            .map_err(|_| limited("schema-name-allocation"))?;
        owned.push_str(name);
        names.push((owned, family(nodes[n].kind())));
        n = nodes[n].next();
    }
    Ok(names)
}

fn commit_failure(e: commit::Error<AdapterFailure>) -> AdapterFailure {
    match e {
        commit::Error::Interrupted(original)
        | commit::Error::Json(JsonError::Interrupted(original)) => original,
        commit::Error::Limit { .. } | commit::Error::Policy | commit::Error::Allocation { .. } => {
            limited("schema-metadata-work-or-storage")
        }
        commit::Error::Json(e) => json_failure(e),
        _ => mismatch("schema-captured-mor-declaration"),
    }
}
#[cfg(test)]
#[path = "document_schema_tests.rs"]
mod tests;
