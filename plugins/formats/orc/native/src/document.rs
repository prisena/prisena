//! Bounded retained projections of the ORC capture. Every range is taken from
//! the parser's validated extent directory; these functions perform no I/O.

use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, ByteFact, ByteSegment, ByteTone, ByteView,
    DocumentOverviewV1, InspectionDocumentV1, KeyValueRow, KeyValuesLayout, LinkTarget,
    MAX_TEXT_BYTES, OperationRef, OutlineNode, Page, PageDescriptor, TableColumn,
    TreeTableExpansion, TreeTableRow, Value, ValueKind,
};
use prisena_orc::{OrcField, OrcStripe};
use prisena_plugin_sdk::document_support::bounded_utf8;
use serde_json::{Value as Json, json};

use super::{ColumnRequest, OrcSession, StreamRequest};

const WINDOW: usize = 100;
const FILE: &str = "dataFile";
const ORC_FILE: &str = "orcFile";
const SCHEMA: &str = "schema";
const COL_SEG: &str = "columnChunk";
const STRIPES: &str = "stripe";
const BYTES: &str = "bytes";
const STREAM: &str = "stream";

fn operation(function: &str, request: Json) -> OperationRef {
    OperationRef::with_request(format!("orc.{function}"), request)
}

fn key(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}

fn facts(
    title: &str,
    rows: Vec<KeyValueRow>,
    layout: Option<KeyValuesLayout>,
    icon: &str,
) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout,
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}

fn properties(title: &str, rows: Vec<KeyValueRow>, icon: &str) -> Block {
    let mut block = facts(title, rows, None, icon);
    if let Block::KeyValues { tool, .. } = &mut block {
        *tool = Some(BlockTool::Properties);
    }
    block
}

fn picture(
    title: &str,
    rows: Vec<KeyValueRow>,
    layout: KeyValuesLayout,
    icon: &str,
    empty: &str,
) -> Block {
    if rows.is_empty() {
        facts(title, vec![key("Parts", Value::absent(empty))], None, icon)
    } else {
        facts(title, rows, Some(layout), icon)
    }
}

fn crumb(label: impl Into<String>, icon: &str) -> Breadcrumb {
    Breadcrumb::with_icon(label, icon)
}

fn page(
    id: impl Into<String>,
    title: impl Into<String>,
    kind: &str,
    icon: &str,
    breadcrumbs: Vec<Breadcrumb>,
    blocks: Vec<Block>,
) -> Page {
    Page {
        id: id.into(),
        title: title.into(),
        icon: Some(icon.into()),
        kind: Some(kind.into()),
        breadcrumbs,
        tags: Vec::new(),
        actions: Vec::new(),
        blocks,
        load: None,
        detail: None,
    }
}

fn descriptor(
    id: impl Into<String>,
    title: impl Into<String>,
    kind: &str,
    icon: &str,
    breadcrumbs: Vec<Breadcrumb>,
    function: &str,
    request: Json,
) -> PageDescriptor {
    PageDescriptor {
        id: id.into(),
        title: title.into(),
        kind: Some(kind.into()),
        icon: Some(icon.into()),
        breadcrumbs,
        load: operation(function, request),
    }
}

fn deferred(descriptor: PageDescriptor) -> Page {
    Page {
        id: descriptor.id,
        title: descriptor.title,
        icon: descriptor.icon,
        kind: descriptor.kind,
        breadcrumbs: descriptor.breadcrumbs,
        load: Some(descriptor.load),
        blocks: Vec::new(),
        tags: Vec::new(),
        actions: Vec::new(),
        detail: None,
    }
}

fn stripe_crumbs(ordinal: u32) -> Vec<Breadcrumb> {
    vec![
        crumb("Stripes", STRIPES),
        crumb(format!("Stripe #{ordinal}"), STRIPES),
    ]
}

fn column_crumbs(stripe: u32, column: u32) -> Vec<Breadcrumb> {
    let mut trail = stripe_crumbs(stripe);
    trail.push(crumb(format!("Column #{column}"), COL_SEG));
    trail
}

fn stripe_descriptor(ordinal: u32) -> PageDescriptor {
    descriptor(
        format!("stripe-{ordinal}"),
        format!("Stripe #{ordinal}"),
        "Stripe",
        STRIPES,
        stripe_crumbs(ordinal),
        "stripes",
        json!({"stripe": ordinal}),
    )
}

fn column_descriptor(stripe: u32, column: u32) -> PageDescriptor {
    descriptor(
        format!("column-{stripe}-{column}"),
        format!("Column #{column}"),
        "Column",
        COL_SEG,
        column_crumbs(stripe, column),
        "columns",
        json!({"stripe": stripe, "column": column}),
    )
}

fn stream_descriptor(stripe: u32, stream: u32, column: u32) -> PageDescriptor {
    let mut crumbs = column_crumbs(stripe, column);
    crumbs.push(crumb(format!("Stream #{stream}"), STREAM));
    descriptor(
        format!("stream-{stripe}-{stream}"),
        format!("Stream #{stream}"),
        "Stream",
        STREAM,
        crumbs,
        "streams",
        json!({"stripe": stripe, "stream": stream}),
    )
}

fn link(descriptor: PageDescriptor) -> Value {
    Value::icon_link(
        descriptor.title.clone(),
        LinkTarget::DeferredPage {
            page: Box::new(descriptor.clone()),
        },
        descriptor.icon.unwrap_or_else(|| FILE.into()),
    )
}

fn column_head(id: &str, label: &str, kind: ValueKind) -> TableColumn {
    TableColumn {
        id: id.into(),
        label: label.into(),
        kind,
        level: None,
        tone: None,
    }
}

struct TableWindow {
    offset: usize,
    total: usize,
    function: &'static str,
    request: Json,
    level: &'static str,
}

fn table(
    title: &str,
    mut columns: Vec<TableColumn>,
    rows: Vec<Vec<Value>>,
    window: TableWindow,
    icon: &str,
) -> Block {
    for column in &mut columns {
        column.level = Some(window.level.into());
    }
    let next = window.offset + rows.len();
    let mut more = window.request.clone();
    more["offset"] = json!(next);
    let mut previous = window.request;
    previous["offset"] = json!(window.offset.saturating_sub(WINDOW));
    Block::Table {
        title: Some(title.into()),
        columns,
        rows,
        offset: Some(window.offset as u64),
        total: Some(window.total as u64),
        more: (next < window.total).then(|| operation(window.function, more)),
        previous: (window.offset > 0).then(|| operation(window.function, previous)),
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}

fn window(offset: u32, total: usize) -> Result<usize, AdapterFailure> {
    let offset = offset as usize;
    if offset > total || (offset == total && total != 0) {
        Err(AdapterFailure::new("invalidWindow", "orc-inventory"))
    } else {
        Ok(offset)
    }
}

fn stored(stripe: &OrcStripe) -> u64 {
    stripe.index_length + stripe.data_length + stripe.footer_length
}

pub(super) fn open(session: &OrcSession, overview: &DocumentOverviewV1) -> InspectionDocumentV1 {
    let inspection = &session.inspection;
    let listed = inspection
        .stripes
        .iter()
        .take(WINDOW)
        .map(|stripe| {
            let mut row = key(
                &format!("Stripe #{}", stripe.ordinal),
                Value::bytes_of(stored(stripe), inspection.file_size),
            );
            row.link = Some(LinkTarget::DeferredPage {
                page: Box::new(stripe_descriptor(stripe.ordinal)),
            });
            row
        })
        .collect();
    let mut blocks = vec![
        facts(
            "Shape",
            vec![
                key("Rows", Value::count(inspection.total_rows)),
                key("Stripes", Value::count(inspection.stripes.len() as u64)),
                key("Schema types", Value::count(inspection.schema.len() as u64)),
                key("File size", Value::bytes(inspection.file_size)),
            ],
            Some(KeyValuesLayout::Metrics),
            ORC_FILE,
        ),
        picture(
            "Stored Stripe bytes",
            listed,
            KeyValuesLayout::Series,
            STRIPES,
            "this file has no stripes",
        ),
        properties(
            "Source",
            vec![
                key("Path", Value::path(&overview.source_path)),
                key("Size", Value::bytes(inspection.file_size)),
                key("Revision", Value::revision(&overview.source_revision)),
                key(
                    "Modified",
                    Value::timestamp(
                        chrono::DateTime::<chrono::Utc>::from(session.source.modified())
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    ),
                ),
            ],
            FILE,
        ),
        properties(
            "ORC metadata",
            vec![
                key(
                    "Version",
                    Value::text(
                        inspection
                            .version
                            .iter()
                            .map(u32::to_string)
                            .collect::<Vec<_>>()
                            .join("."),
                    ),
                ),
                key("Compression", Value::text(&inspection.compression)),
                key(
                    "Compression block size",
                    Value::bytes(inspection.compression_block_size),
                ),
                key("Writer", optional_count(inspection.writer)),
                key("Writer version", optional_count(inspection.writer_version)),
                key(
                    "Row index stride",
                    optional_count(inspection.row_index_stride),
                ),
                key(
                    "Metadata source bytes read",
                    Value::bytes(inspection.source_bytes),
                ),
                key("Retained account", Value::bytes(session.retained_bytes())),
            ],
            FILE,
        ),
    ];
    if !overview.warnings.is_empty() {
        blocks.push(Block::Warnings {
            items: overview.warnings.clone(),
            tool: Some(BlockTool::Properties),
            icon: None,
            scope: Some("Open Attempt".into()),
            tone: None,
            provenance: None,
        });
    }
    if inspection.stripes.len() > WINDOW {
        blocks.insert(2, Block::Warnings {
            items: vec!["The Stripe picture shows the first 100 stripes. The Stripe directory pages through every retained stripe; the Outline follows its shared Session limit.".into()],
            tool: None, icon: None, scope: Some("Stripe picture".into()), tone: None, provenance: None,
        });
    }
    if session.binding.is_ok() {
        blocks.push(Block::Rows {
            title: Some("Rows".into()),
            operation: operation("preview", json!({})),
            columns_hint: None,
            tool: Some(BlockTool::Preview),
            icon: Some("preview".into()),
            tone: None,
            provenance: None,
        });
    }
    let schema = descriptor(
        "schema",
        "Schema",
        "Schema",
        SCHEMA,
        vec![crumb("Schema", SCHEMA)],
        "schema",
        json!({}),
    );
    let stripes = descriptor(
        "stripes",
        "Stripes",
        "Stripes",
        STRIPES,
        vec![crumb("Stripes", STRIPES)],
        "stripes",
        json!({}),
    );
    InspectionDocumentV1::new(
        overview.source_name.clone(),
        vec![
            OutlineNode {
                id: "overview".into(),
                label: "Overview".into(),
                icon: Some(ORC_FILE.into()),
                page_id: Some("overview".into()),
                ..OutlineNode::default()
            },
            OutlineNode {
                id: "schema".into(),
                label: "Schema".into(),
                icon: Some(SCHEMA.into()),
                page_id: Some("schema".into()),
                count: Some(inspection.schema.len() as u64),
                ..OutlineNode::default()
            },
            OutlineNode {
                id: "stripes".into(),
                label: "Stripes".into(),
                icon: Some(STRIPES.into()),
                page_id: Some("stripes".into()),
                count: Some(inspection.stripes.len() as u64),
                more: (!inspection.stripes.is_empty())
                    .then(|| operation("stripes", json!({"outline": true}))),
                ..OutlineNode::default()
            },
        ],
        vec![
            page(
                "overview",
                "Overview",
                "ORC file",
                ORC_FILE,
                Vec::new(),
                blocks,
            ),
            deferred(schema),
            deferred(stripes),
        ],
    )
}

fn optional_count(value: Option<u32>) -> Value {
    value.map_or_else(
        || Value::absent("not stored"),
        |value| Value::count(u64::from(value)),
    )
}

fn text(value: &str) -> Value {
    let mut escaped = String::with_capacity(value.len().min(MAX_TEXT_BYTES));
    for character in value.chars() {
        if escaped.len() > MAX_TEXT_BYTES {
            break;
        }
        if character.is_control() && !matches!(character, '\n' | '\r' | '\t') {
            escaped.extend(character.escape_debug());
        } else if character == '\\' {
            escaped.push_str("\\\\");
        } else {
            escaped.push(character);
        }
    }
    Value::text(bounded_utf8(&escaped, MAX_TEXT_BYTES))
}

fn needs_representation(value: &str) -> bool {
    value.len() > MAX_TEXT_BYTES
        || value.chars().any(|character| {
            character == '\\'
                || (character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
        })
}

fn represented(mut page: Page, changed: bool) -> Page {
    if changed {
        page.blocks.push(Block::Warnings {
            items: vec!["Some source text is shown as a display representation. Controls other than line breaks and tabs, and backslashes, are escaped. Cells retain at most 4096 UTF-8 bytes; longer text ends with an ellipsis. The capture retains the original names and paths.".into()],
            tool: None, icon: None, scope: Some("Source text".into()), tone: None, provenance: None,
        });
    }
    page
}

/// DFS follows declared type children rather than assuming column ids encode
/// tree order. A malformed schema never reaches this retained capture.
fn schema_order(fields: &[OrcField], id: u32, output: &mut Vec<u32>) {
    output.push(id);
    for &child in &fields[id as usize].children {
        schema_order(fields, child, output);
    }
}

fn schema_row(fields: &[OrcField], id: u32) -> TreeTableRow {
    let field = &fields[id as usize];
    let mut depth = 1;
    let mut ancestor = field.parent;
    while let Some(parent) = ancestor {
        depth += 1;
        ancestor = fields[parent as usize].parent;
    }
    TreeTableRow {
        id: format!("type-{}", field.id),
        parent_id: field.parent.map(|parent| format!("type-{parent}")),
        depth,
        cells: vec![
            text(&field.name),
            Value::count(u64::from(field.id)),
            text(&field.kind),
            text(&field.path),
        ],
        link: None,
        icon: Some(SCHEMA.into()),
    }
}

pub(super) fn schema(session: &OrcSession, offset: u32) -> Result<Page, AdapterFailure> {
    let fields = &session.inspection.schema;
    let offset = window(offset, fields.len())?;
    let mut order = Vec::with_capacity(fields.len());
    schema_order(fields, 0, &mut order);
    // A contiguous DFS window needs only its first node's ancestors before
    // its own rows. Repeating them preserves real tree identity and depth.
    let mut ids = Vec::new();
    let mut parent = fields[order[offset] as usize].parent;
    while let Some(id) = parent {
        ids.push(id);
        parent = fields[id as usize].parent;
    }
    ids.reverse();
    let end = (offset + WINDOW).min(order.len());
    ids.extend_from_slice(&order[offset..end]);
    let changed = ids.iter().any(|&id| {
        needs_representation(&fields[id as usize].name)
            || needs_representation(&fields[id as usize].path)
    });
    let rows = ids.into_iter().map(|id| schema_row(fields, id)).collect();
    Ok(represented(
        page(
            "schema",
            "Schema",
            "Schema",
            SCHEMA,
            vec![crumb("Schema", SCHEMA)],
            vec![
                facts(
                    "Schema",
                    vec![key("Types", Value::count(fields.len() as u64))],
                    Some(KeyValuesLayout::Metrics),
                    SCHEMA,
                ),
                Block::TreeTable {
                    title: Some("Declared types".into()),
                    columns: vec![
                        column_head("name", "Name", ValueKind::Text),
                        column_head("id", "Column ID", ValueKind::Number),
                        column_head("kind", "Type", ValueKind::Text),
                        column_head("path", "Path", ValueKind::Text),
                    ],
                    rows,
                    expanded: TreeTableExpansion::All {},
                    filterable: true,
                    total: (offset > 0 || end < order.len()).then_some(fields.len() as u64),
                    more: (end < order.len()).then(|| operation("schema", json!({"offset": end}))),
                    tool: None,
                    icon: Some(SCHEMA.into()),
                    tone: None,
                    provenance: None,
                },
                properties(
                    "Schema evidence",
                    vec![
                        key(
                            "Nullability",
                            Value::absent("schema types alone do not establish nullability"),
                        ),
                        key("First type ordinal", Value::count(offset as u64)),
                        key("Window types", Value::count((end - offset) as u64)),
                    ],
                    SCHEMA,
                ),
            ],
        ),
        changed,
    ))
}

pub(super) fn stripe_outline(
    session: &OrcSession,
    offset: u32,
) -> Result<(Vec<OutlineNode>, Option<OperationRef>), AdapterFailure> {
    let stripes = &session.inspection.stripes;
    let offset = window(offset, stripes.len())?;
    let nodes = stripes
        .iter()
        .skip(offset)
        .take(WINDOW)
        .map(|stripe| OutlineNode {
            id: format!("stripe-{}", stripe.ordinal),
            label: format!("Stripe #{}", stripe.ordinal),
            icon: Some(STRIPES.into()),
            deferred_page: Some(stripe_descriptor(stripe.ordinal)),
            count: Some(stripe.rows),
            ..OutlineNode::default()
        })
        .collect::<Vec<_>>();
    let next = offset + nodes.len();
    Ok((
        nodes,
        (next < stripes.len())
            .then(|| operation("stripes", json!({"outline": true, "offset": next}))),
    ))
}

pub(super) fn stripes(session: &OrcSession, offset: u32) -> Result<Page, AdapterFailure> {
    let stripes = &session.inspection.stripes;
    let offset = window(offset, stripes.len())?;
    let rows = stripes
        .iter()
        .skip(offset)
        .take(WINDOW)
        .map(|stripe| {
            vec![
                link(stripe_descriptor(stripe.ordinal)),
                Value::count(stripe.rows),
                Value::bytes(stripe.offset),
                Value::bytes(stripe.index_length),
                Value::bytes(stripe.data_length),
                Value::bytes(stripe.footer_length),
            ]
        })
        .collect();
    Ok(page(
        "stripes",
        "Stripes",
        "Stripes",
        STRIPES,
        vec![crumb("Stripes", STRIPES)],
        vec![
            facts(
                "Stripes",
                vec![
                    key("Stripes", Value::count(stripes.len() as u64)),
                    key("Rows", Value::count(session.inspection.total_rows)),
                ],
                Some(KeyValuesLayout::Metrics),
                STRIPES,
            ),
            table(
                "Stripe directory",
                vec![
                    column_head("stripe", "Stripe", ValueKind::Link),
                    column_head("rows", "Rows", ValueKind::Number),
                    column_head("offset", "File offset", ValueKind::Bytes),
                    column_head("index", "Index", ValueKind::Bytes),
                    column_head("data", "Data", ValueKind::Bytes),
                    column_head("footer", "Footer", ValueKind::Bytes),
                ],
                rows,
                TableWindow {
                    offset,
                    total: stripes.len(),
                    function: "stripes",
                    request: json!({}),
                    level: "physicalGroup",
                },
                STRIPES,
            ),
        ],
    ))
}

fn retained_stripe(session: &OrcSession, ordinal: u32) -> Result<&OrcStripe, AdapterFailure> {
    session
        .inspection
        .stripes
        .get(ordinal as usize)
        .ok_or_else(|| AdapterFailure::new("unknownStripe", "orc"))
}

pub(super) fn stripe(
    session: &OrcSession,
    ordinal: u32,
    offset: u32,
) -> Result<Page, AdapterFailure> {
    let stripe = retained_stripe(session, ordinal)?;
    let fields = &session.inspection.schema;
    let offset = window(offset, fields.len())?;
    let rows = fields
        .iter()
        .skip(offset)
        .take(WINDOW)
        .map(|field| {
            vec![
                link(column_descriptor(ordinal, field.id)),
                text(&field.path),
                text(&field.kind),
                text(&stripe.encodings[field.id as usize]),
                Value::count(
                    stripe
                        .streams
                        .iter()
                        .filter(|stream| stream.column == field.id)
                        .count() as u64,
                ),
            ]
        })
        .collect();
    Ok(page(
        format!("stripe-{ordinal}"),
        format!("Stripe #{ordinal}"),
        "Stripe",
        STRIPES,
        stripe_crumbs(ordinal),
        vec![
            facts(
                "Stripe",
                vec![
                    key("Rows", Value::count(stripe.rows)),
                    key("Columns", Value::count(fields.len() as u64)),
                    key("Streams", Value::count(stripe.streams.len() as u64)),
                    key("Stored", Value::bytes(stored(stripe))),
                ],
                Some(KeyValuesLayout::Metrics),
                STRIPES,
            ),
            facts(
                "Stored parts",
                vec![
                    key(
                        "Index",
                        Value::bytes_of(stripe.index_length, stored(stripe)),
                    ),
                    key("Data", Value::bytes_of(stripe.data_length, stored(stripe))),
                    key(
                        "Footer",
                        Value::bytes_of(stripe.footer_length, stored(stripe)),
                    ),
                ],
                Some(KeyValuesLayout::Bars),
                BYTES,
            ),
            table(
                "Columns",
                vec![
                    column_head("column", "Column", ValueKind::Link),
                    column_head("path", "Path", ValueKind::Text),
                    column_head("type", "Type", ValueKind::Text),
                    column_head("encoding", "Encoding", ValueKind::Text),
                    column_head("streams", "Streams", ValueKind::Number),
                ],
                rows,
                TableWindow {
                    offset,
                    total: fields.len(),
                    function: "stripes",
                    request: json!({"stripe": ordinal}),
                    level: "fieldSegment",
                },
                COL_SEG,
            ),
            properties(
                "Stripe extent",
                vec![
                    key("File offset", Value::bytes(stripe.offset)),
                    key("Index length", Value::bytes(stripe.index_length)),
                    key("Data length", Value::bytes(stripe.data_length)),
                    key("Footer length", Value::bytes(stripe.footer_length)),
                ],
                STRIPES,
            ),
        ],
    ))
}

pub(super) fn column(
    session: &OrcSession,
    request: &ColumnRequest,
) -> Result<Page, AdapterFailure> {
    let stripe = retained_stripe(session, request.stripe)?;
    let field = session
        .inspection
        .schema
        .get(request.column as usize)
        .ok_or_else(|| AdapterFailure::new("unknownColumn", "orc"))?;
    let streams = stripe
        .streams
        .iter()
        .filter(|stream| stream.column == request.column)
        .collect::<Vec<_>>();
    let offset = window(request.offset, streams.len())?;
    let length = streams.iter().map(|stream| stream.length).sum();
    let pictures = streams
        .iter()
        .take(WINDOW)
        .map(|stream| {
            let mut row = key(
                &format!("Stream #{}", stream.ordinal),
                Value::bytes_of(stream.length, length),
            );
            row.link = Some(LinkTarget::DeferredPage {
                page: Box::new(stream_descriptor(
                    request.stripe,
                    stream.ordinal,
                    stream.column,
                )),
            });
            row
        })
        .collect();
    let rows = streams
        .iter()
        .skip(offset)
        .take(WINDOW)
        .map(|stream| {
            vec![
                link(stream_descriptor(
                    request.stripe,
                    stream.ordinal,
                    stream.column,
                )),
                text(&stream.kind),
                Value::bytes(stream.offset),
                Value::bytes(stream.length),
            ]
        })
        .collect();
    Ok(represented(
        page(
            format!("column-{}-{}", request.stripe, request.column),
            format!("Column #{}", request.column),
            "Column",
            COL_SEG,
            column_crumbs(request.stripe, request.column),
            vec![
                facts(
                    "Column",
                    vec![
                        key("Streams", Value::count(streams.len() as u64)),
                        key("Stored", Value::bytes(length)),
                    ],
                    Some(KeyValuesLayout::Metrics),
                    COL_SEG,
                ),
                picture(
                    "Stored Stream bytes",
                    pictures,
                    KeyValuesLayout::Bars,
                    BYTES,
                    "this column has no stored streams",
                ),
                table(
                    "Streams",
                    vec![
                        column_head("stream", "Stream", ValueKind::Link),
                        column_head("kind", "Kind", ValueKind::Text),
                        column_head("offset", "File offset", ValueKind::Bytes),
                        column_head("stored", "Stored", ValueKind::Bytes),
                    ],
                    rows,
                    TableWindow {
                        offset,
                        total: streams.len(),
                        function: "columns",
                        request: json!({"stripe": request.stripe, "column": request.column}),
                        level: "storedPayload",
                    },
                    STREAM,
                ),
                properties(
                    "Column metadata",
                    vec![
                        key("Path", text(&field.path)),
                        key("Type", text(&field.kind)),
                        key("Encoding", text(&stripe.encodings[request.column as usize])),
                    ],
                    COL_SEG,
                ),
            ],
        ),
        needs_representation(&field.path),
    ))
}

pub(super) fn stream(
    session: &OrcSession,
    request: &StreamRequest,
) -> Result<Page, AdapterFailure> {
    let stream = session.stream(request)?;
    let field = &session.inspection.schema[stream.column as usize];
    let descriptor = stream_descriptor(request.stripe, request.stream, stream.column);
    let mut page = represented(
        page(
            descriptor.id,
            descriptor.title,
            "Stream",
            STREAM,
            descriptor.breadcrumbs,
            vec![
                facts(
                    "Stream",
                    vec![
                        key("Stored", Value::bytes(stream.length)),
                        key("Column ID", Value::count(u64::from(stream.column))),
                    ],
                    Some(KeyValuesLayout::Metrics),
                    STREAM,
                ),
                facts(
                    "Stored bytes",
                    vec![key("Stream", Value::bytes_of(stream.length, stream.length))],
                    Some(KeyValuesLayout::Bars),
                    BYTES,
                ),
                properties(
                    "Stream extent",
                    vec![
                        key("Kind", text(&stream.kind)),
                        key("Path", text(&field.path)),
                        key("File offset", Value::bytes(stream.offset)),
                        key("Length", Value::bytes(stream.length)),
                        key("Compression", text(&session.inspection.compression)),
                        key(
                            "Decoded entries",
                            Value::absent("Stream entries are not decoded on this page"),
                        ),
                    ],
                    STREAM,
                ),
                Block::Bytes {
                    title: Some("Stream bytes".into()),
                    views: vec![ByteView {
                        label: "On disk".into(),
                        offset_label: "Stream offset".into(),
                        length: stream.length,
                        file_offset: Some(stream.offset),
                        ranges: if stream.length == 0 {
                            Vec::new()
                        } else {
                            vec![
                                ByteSegment::new(
                                    "Stored Stream",
                                    0,
                                    stream.length,
                                    ByteTone::Opaque,
                                )
                                .with_facts(vec![
                                    ByteFact::new("Kind", text(&stream.kind)),
                                    ByteFact::new(
                                        "Column ID",
                                        Value::count(u64::from(stream.column)),
                                    ),
                                ]),
                            ]
                        },
                        fields: Vec::new(),
                        first_window: None,
                        read: Some(operation(
                            "stream-bytes",
                            json!({"stripe": request.stripe, "stream": request.stream}),
                        )),
                        unavailable: None,
                    }],
                    tool: None,
                    icon: Some(BYTES.into()),
                    tone: None,
                    provenance: Some(BlockProvenance::SourceArtifact),
                },
            ],
        ),
        needs_representation(&field.path),
    );
    page.detail = crate::stream_detail::automatic(request.stripe, request.stream, &stream.kind);
    Ok(page)
}
