//! Retained format evidence in shared Inspection Document blocks.

use super::{AvroSession, reads::BlockDetail};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    BYTE_WINDOW_BYTES, Block, BlockProvenance, BlockTool, Breadcrumb, ByteSegment, ByteTone,
    ByteView, DocumentOverviewV1, InspectionDocumentV1, KeyValueRow, KeyValuesLayout, LinkTarget,
    MAX_CODE_BYTES, MAX_LABEL_BYTES, MAX_TEXT_BYTES, OperationRef, OutlineNode, Page,
    PageDescriptor, TableColumn, TreeTableExpansion, TreeTableRow, Value, ValueKind,
};
use prisena_plugin_sdk::document_support::bounded_utf8;
use serde_json::{Value as Json, json};

const WINDOW: usize = 100;
const FILE: &str = "dataFile";
const AVRO: &str = "avroFile";
const HEADER: &str = "avroHeader";
const BLOCK: &str = "avroBlock";
const SCHEMA: &str = "schema";
const BYTES: &str = "bytes";
const PREVIEW: &str = "preview";

fn operation(function: &str, request: Json) -> OperationRef {
    OperationRef::with_request(format!("avro.{function}"), request)
}
fn key(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}
fn crumb(label: impl Into<String>, icon: &str) -> Breadcrumb {
    Breadcrumb::with_icon(label, icon)
}
fn text(value: &str, bytes: usize) -> Value {
    let mut display = String::with_capacity(value.len().min(bytes));
    for c in value.chars() {
        if display.len() > bytes {
            break;
        }
        if c.is_control() && !matches!(c, '\n' | '\r' | '\t') {
            display.extend(c.escape_debug());
        } else if c == '\\' {
            display.push_str("\\\\");
        } else {
            display.push(c);
        }
    }
    Value::text(bounded_utf8(&display, bytes))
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
fn warning(message: &str, scope: &str) -> Block {
    Block::Warnings {
        items: vec![bounded_utf8(message, MAX_TEXT_BYTES)],
        scope: Some(scope.into()),
        tool: None,
        icon: None,
        tone: None,
        provenance: None,
    }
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
        kind: Some(kind.into()),
        icon: Some(icon.into()),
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
    function: &str,
    request: Json,
) -> PageDescriptor {
    let title = title.into();
    PageDescriptor {
        id: id.into(),
        title: title.clone(),
        kind: Some(kind.into()),
        icon: Some(icon.into()),
        breadcrumbs: vec![crumb(title, icon)],
        load: operation(function, request),
    }
}
fn deferred(d: PageDescriptor) -> Page {
    Page {
        id: d.id,
        title: d.title,
        kind: d.kind,
        icon: d.icon,
        breadcrumbs: d.breadcrumbs,
        tags: Vec::new(),
        actions: Vec::new(),
        blocks: Vec::new(),
        load: Some(d.load),
        detail: None,
    }
}
fn link(d: PageDescriptor) -> Value {
    Value::icon_link(
        d.title.clone(),
        LinkTarget::DeferredPage {
            page: Box::new(d.clone()),
        },
        d.icon.unwrap_or_else(|| FILE.into()),
    )
}
fn block_descriptor(ordinal: u32) -> PageDescriptor {
    let mut descriptor = descriptor(
        format!("block-{ordinal}"),
        format!("Data Block #{ordinal}"),
        "Data Block",
        BLOCK,
        "blocks",
        json!({"block":ordinal}),
    );
    descriptor.breadcrumbs = vec![crumb("Data Blocks", BLOCK), crumb(&descriptor.title, BLOCK)];
    descriptor
}

fn schema_json_descriptor(offset: usize) -> PageDescriptor {
    let mut descriptor = descriptor(
        format!("schema-json-{offset}"),
        format!("Original JSON bytes from {offset}"),
        "Writer Schema JSON",
        SCHEMA,
        "schema",
        json!({"section":"writerJson","jsonOffset":offset}),
    );
    descriptor.breadcrumbs = vec![
        crumb("Writer Schema", SCHEMA),
        crumb(&descriptor.title, SCHEMA),
    ];
    descriptor
}
fn column(id: &str, label: &str, kind: ValueKind) -> TableColumn {
    TableColumn {
        id: id.into(),
        label: label.into(),
        kind,
        tone: None,
        level: None,
    }
}
fn window(offset: u32, total: usize, subject: &'static str) -> Result<usize, AdapterFailure> {
    let offset = offset as usize;
    if offset > total || (offset == total && total != 0) {
        Err(AdapterFailure::new("invalidWindow", subject))
    } else {
        Ok(offset)
    }
}
struct TableWindow {
    offset: usize,
    total: usize,
    function: &'static str,
    request: Json,
    level: Option<&'static str>,
}
fn table(
    title: &str,
    mut columns: Vec<TableColumn>,
    rows: Vec<Vec<Value>>,
    window: TableWindow,
    icon: &str,
) -> Block {
    for column in &mut columns {
        column.level = window.level.map(Into::into);
    }
    let next = window.offset + rows.len();
    let mut previous = window.request.clone();
    previous["offset"] = json!(window.offset.saturating_sub(WINDOW));
    let mut more = window.request;
    more["offset"] = json!(next);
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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn open(session: &AvroSession, overview: &DocumentOverviewV1) -> InspectionDocumentV1 {
    let i = &session.inspection;
    let mut parts = vec![key("Header", Value::bytes_of(i.header_bytes, i.file_size))];
    parts.extend(i.blocks.iter().take(WINDOW).map(|b| {
        let mut row = key(
            &format!("Data Block #{}", b.ordinal),
            Value::bytes_of(b.sync_offset + 16 - b.offset, i.file_size),
        );
        row.link = Some(LinkTarget::DeferredPage {
            page: Box::new(block_descriptor(b.ordinal)),
        });
        row
    }));
    let mut landing = vec![
        facts(
            "Shape",
            vec![
                key("Declared records", Value::count(i.total_rows)),
                key("Data Blocks", Value::count(i.blocks.len() as u64)),
                key("Writer-schema types", Value::count(i.schema.len() as u64)),
                key("File size", Value::bytes(i.file_size)),
            ],
            Some(KeyValuesLayout::Metrics),
            AVRO,
        ),
        facts("Stored parts", parts, Some(KeyValuesLayout::Series), FILE),
        properties(
            "Source",
            vec![
                key("Path", Value::path(&overview.source_path)),
                key("Revision", Value::revision(&overview.source_revision)),
                key(
                    "Modified",
                    Value::timestamp(
                        chrono::DateTime::<chrono::Utc>::from(session.source.modified())
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    ),
                ),
                key("Size", Value::bytes(i.file_size)),
            ],
            FILE,
        ),
        properties(
            "Object Container File",
            vec![
                key("Codec", text(&i.compression, MAX_LABEL_BYTES)),
                key("Header", Value::bytes(i.header_bytes)),
                key("Sync marker", Value::code(hex(&i.sync))),
                key("Metadata/framing bytes read", Value::bytes(i.source_bytes)),
                key("Retained account", Value::bytes(session.retained_bytes())),
            ],
            AVRO,
        ),
        warning(
            "Declared record counts come from validated Data Block framing. Open skips payloads; Preview and Query validate only the payloads they decode. No per-record byte positions are inferred.",
            "Open Attempt",
        ),
    ];
    if i.blocks.len() > WINDOW {
        landing.push(warning("The stored-parts picture shows the Header and first 100 Blocks. The directory pages through every captured Block; the Outline follows its shared Session limit.", "Stored parts"));
    }
    let mut outline = vec![
        OutlineNode {
            id: "overview".into(),
            label: "Overview".into(),
            icon: Some(AVRO.into()),
            page_id: Some("overview".into()),
            ..Default::default()
        },
        OutlineNode {
            id: "header".into(),
            label: "Header".into(),
            icon: Some(HEADER.into()),
            page_id: Some("header".into()),
            count: Some(i.metadata.len() as u64),
            ..Default::default()
        },
        OutlineNode {
            id: "schema".into(),
            label: "Writer Schema".into(),
            icon: Some(SCHEMA.into()),
            page_id: Some("schema".into()),
            count: Some(i.schema.len() as u64),
            ..Default::default()
        },
        OutlineNode {
            id: "blocks".into(),
            label: "Data Blocks".into(),
            icon: Some(BLOCK.into()),
            page_id: Some("blocks".into()),
            count: Some(i.blocks.len() as u64),
            more: (!i.blocks.is_empty()).then(|| operation("blocks", json!({"outline":true}))),
            ..Default::default()
        },
    ];
    let mut pages = vec![
        page(
            "overview",
            "Overview",
            "Avro file",
            AVRO,
            Vec::new(),
            landing,
        ),
        deferred(descriptor(
            "header",
            "Header",
            "Header",
            HEADER,
            "schema",
            json!({"section":"header"}),
        )),
        deferred(descriptor(
            "schema",
            "Writer Schema",
            "Writer Schema",
            SCHEMA,
            "schema",
            json!({}),
        )),
        deferred(descriptor(
            "blocks",
            "Data Blocks",
            "Data Blocks",
            BLOCK,
            "blocks",
            json!({}),
        )),
    ];
    outline.push(OutlineNode {
        id: "sample".into(),
        label: "Sample rows".into(),
        icon: Some(PREVIEW.into()),
        page_id: Some("sample".into()),
        ..Default::default()
    });
    pages.push(page(
        "sample",
        "Sample rows",
        "Sample rows",
        PREVIEW,
        vec![crumb("Sample rows", PREVIEW)],
        match &session.row_schema {
            Ok(_) => vec![Block::Rows {
                title: Some("First rows".into()),
                operation: operation("preview", json!({})),
                columns_hint: None,
                tool: Some(BlockTool::None),
                icon: Some(PREVIEW.into()),
                tone: None,
                provenance: None,
            }],
            Err(message) => {
                let explanation =
                    format!("Record reading is unavailable for this writer schema: {message}");
                vec![warning(&explanation, "Row schema")]
            }
        },
    ));
    InspectionDocumentV1::new(overview.source_name.clone(), outline, pages)
}

pub(super) fn header(session: &AvroSession, offset: u32) -> Result<Page, AdapterFailure> {
    let i = &session.inspection;
    let offset = window(offset, i.metadata.len(), "avro-header")?;
    let rows = i
        .metadata
        .iter()
        .skip(offset)
        .take(WINDOW)
        .map(|m| {
            vec![
                text(&m.key, 512),
                Value::bytes(m.value.len() as u64),
                match std::str::from_utf8(&m.value) {
                    Ok(value) => text(value, MAX_TEXT_BYTES),
                    Err(_) => {
                        Value::text(format!("hex {}", hex(&m.value[..m.value.len().min(256)])))
                    }
                },
            ]
        })
        .collect();
    Ok(page(
        "header",
        "Header",
        "Header",
        HEADER,
        vec![crumb("Header", HEADER)],
        vec![
            facts(
                "Header",
                vec![
                    key("Metadata entries", Value::count(i.metadata.len() as u64)),
                    key("Stored", Value::bytes(i.header_bytes)),
                ],
                Some(KeyValuesLayout::Metrics),
                HEADER,
            ),
            facts(
                "Stored parts",
                vec![
                    key("Magic", Value::bytes_of(4, i.header_bytes)),
                    key(
                        "Metadata and framing",
                        Value::bytes_of(i.header_bytes - 20, i.header_bytes),
                    ),
                    key("Sync", Value::bytes_of(16, i.header_bytes)),
                ],
                Some(KeyValuesLayout::Bars),
                BYTES,
            ),
            table(
                "Metadata",
                vec![
                    column("key", "Key", ValueKind::Text),
                    column("bytes", "Value bytes", ValueKind::Bytes),
                    column("value", "Value representation", ValueKind::Text),
                ],
                rows,
                TableWindow {
                    offset,
                    total: i.metadata.len(),
                    function: "schema",
                    request: json!({"section":"header"}),
                    level: None,
                },
                HEADER,
            ),
            properties(
                "Header evidence",
                vec![
                    key("Magic", Value::code("4f626a01")),
                    key("Sync marker", Value::code(hex(&i.sync))),
                    key("Codec", text(&i.compression, MAX_LABEL_BYTES)),
                ],
                HEADER,
            ),
            warning(
                "Text cells show at most 4096 UTF-8 bytes with controls/backslashes escaped; binary values show at most 256 bytes as hexadecimal. The retained Header keeps original values. Writer Schema pages expose its original JSON in complete bounded windows.",
                "Metadata representation",
            ),
        ],
    ))
}

fn schema_row(session: &AvroSession, id: u32) -> TreeTableRow {
    let n = &session.inspection.schema[id as usize];
    let mut depth = 1u8;
    let mut parent = n.parent;
    while let Some(id) = parent {
        depth += 1;
        parent = session.inspection.schema[id as usize].parent;
    }
    TreeTableRow {
        id: format!("type-{}", n.id),
        parent_id: n.parent.map(|id| format!("type-{id}")),
        depth,
        cells: vec![
            text(&n.name, 512),
            Value::count(n.id as u64),
            text(&n.kind, 256),
            text(&n.path, 1024),
            n.logical_type
                .as_ref()
                .map_or_else(|| Value::absent("not declared"), |v| text(v, 512)),
            Value::boolean(n.nullable),
            n.reference.map_or_else(
                || Value::absent("definition or primitive"),
                |id| Value::count(id as u64),
            ),
        ],
        link: None,
        icon: Some(SCHEMA.into()),
    }
}

pub(super) fn schema(session: &AvroSession, offset: u32) -> Result<Page, AdapterFailure> {
    let i = &session.inspection;
    let offset = window(offset, i.schema.len(), "avro-schema")?;
    let mut ids = Vec::new();
    let mut parent = i.schema.get(offset).and_then(|n| n.parent);
    while let Some(id) = parent {
        ids.push(id);
        parent = i.schema[id as usize].parent;
    }
    ids.reverse();
    let end = (offset + WINDOW).min(i.schema.len());
    ids.extend((offset..end).map(|n| n as u32));
    let (_, json_end, _) = json_window(&i.writer_schema, 0)?;
    let mut page = page(
        "schema",
        "Writer Schema",
        "Writer Schema",
        SCHEMA,
        vec![crumb("Writer Schema", SCHEMA)],
        vec![
            facts(
                "Writer Schema",
                vec![
                    key("Types", Value::count(i.schema.len() as u64)),
                    key("Original JSON", Value::bytes(i.writer_schema.len() as u64)),
                ],
                Some(KeyValuesLayout::Metrics),
                SCHEMA,
            ),
            Block::TreeTable {
                title: Some("Declared types and named references".into()),
                columns: vec![
                    column("name", "Name", ValueKind::Text),
                    column("id", "Type ID", ValueKind::Number),
                    column("type", "Type", ValueKind::Text),
                    column("path", "Path", ValueKind::Text),
                    column("logical", "Logical type", ValueKind::Text),
                    column("nullable", "Allows null", ValueKind::Boolean),
                    column("reference", "Reference ID", ValueKind::Number),
                ],
                rows: ids.into_iter().map(|id| schema_row(session, id)).collect(),
                expanded: TreeTableExpansion::All {},
                filterable: true,
                total: Some(i.schema.len() as u64),
                more: (end < i.schema.len()).then(|| operation("schema", json!({"offset":end}))),
                tool: None,
                icon: Some(SCHEMA.into()),
                tone: None,
                provenance: None,
            },
            Block::Code {
                title: Some(format!("Original JSON bytes 0–{json_end}")),
                language: "json".into(),
                text: i.writer_schema[..json_end].into(),
                tool: None,
                icon: Some(SCHEMA.into()),
                tone: None,
                provenance: Some(BlockProvenance::SourceArtifact),
            },
            properties(
                "Schema evidence",
                vec![
                    key("JSON byte offset", Value::bytes(0)),
                    key("Window bytes", Value::bytes(json_end as u64)),
                    key(
                        "Record reading",
                        match &session.row_schema {
                            Ok(_) => Value::text("admitted checked Arrow mapping"),
                            Err(reason) => text(reason, MAX_TEXT_BYTES),
                        },
                    ),
                ],
                SCHEMA,
            ),
            warning(
                "Named references point to retained definition IDs and are not expanded in this tree. Schema names/paths are bounded display representations; the JSON window preserves original source text. A window can begin or end inside JSON syntax.",
                "Schema representation",
            ),
        ],
    );
    if json_end < i.writer_schema.len() {
        page.actions.push(link(schema_json_descriptor(json_end)));
    }
    Ok(page)
}

/// Admit canonical UTF-8 windows, bounding the possible deferred-page population
/// by the retained Header length rather than permitting one page per byte.
fn json_window(schema: &str, offset: u32) -> Result<(usize, usize, Option<usize>), AdapterFailure> {
    let offset = offset as usize;
    let mut start = 0usize;
    let mut previous = None;
    loop {
        let mut end = start.saturating_add(MAX_CODE_BYTES).min(schema.len());
        while !schema.is_char_boundary(end) {
            end -= 1;
        }
        if start == offset {
            return Ok((start, end, previous));
        }
        if end >= schema.len() || end > offset {
            return Err(AdapterFailure::new("invalidWindow", "avro-schema-json"));
        }
        previous = Some(start);
        start = end;
    }
}

pub(super) fn schema_json(session: &AvroSession, offset: u32) -> Result<Page, AdapterFailure> {
    let schema = &session.inspection.writer_schema;
    let (start, end, previous) = json_window(schema, offset)?;
    let descriptor = schema_json_descriptor(start);
    let mut page = page(
        descriptor.id,
        descriptor.title,
        "Writer Schema JSON",
        SCHEMA,
        descriptor.breadcrumbs,
        vec![
            facts(
                "Original JSON",
                vec![
                    key("Total bytes", Value::bytes(schema.len() as u64)),
                    key("Byte offset", Value::bytes(start as u64)),
                    key("Window bytes", Value::bytes((end - start) as u64)),
                ],
                Some(KeyValuesLayout::Metrics),
                SCHEMA,
            ),
            Block::Code {
                title: Some(format!("Original JSON bytes {start}–{end}")),
                language: "json".into(),
                text: schema[start..end].into(),
                tool: None,
                icon: Some(SCHEMA.into()),
                tone: None,
                provenance: Some(BlockProvenance::SourceArtifact),
            },
            warning(
                "These windows preserve original source text. A window can begin or end inside JSON syntax.",
                "Schema representation",
            ),
        ],
    );
    if end < schema.len() {
        page.actions.push(link(schema_json_descriptor(end)));
    }
    if let Some(previous) = previous {
        page.actions.push(link(schema_json_descriptor(previous)));
    }
    Ok(page)
}

pub(super) fn block_outline(
    session: &AvroSession,
    offset: u32,
) -> Result<(Vec<OutlineNode>, Option<OperationRef>), AdapterFailure> {
    let blocks = &session.inspection.blocks;
    let offset = window(offset, blocks.len(), "avro-blocks")?;
    let nodes = blocks
        .iter()
        .skip(offset)
        .take(WINDOW)
        .map(|b| OutlineNode {
            id: format!("block-{}", b.ordinal),
            label: format!("Data Block #{}", b.ordinal),
            icon: Some(BLOCK.into()),
            deferred_page: Some(block_descriptor(b.ordinal)),
            count: Some(b.record_count),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let next = offset + nodes.len();
    Ok((
        nodes,
        (next < blocks.len()).then(|| operation("blocks", json!({"outline":true,"offset":next}))),
    ))
}

pub(super) fn blocks(session: &AvroSession, offset: u32) -> Result<Page, AdapterFailure> {
    let i = &session.inspection;
    let offset = window(offset, i.blocks.len(), "avro-blocks")?;
    let rows = i
        .blocks
        .iter()
        .skip(offset)
        .take(WINDOW)
        .map(|b| {
            vec![
                link(block_descriptor(b.ordinal)),
                Value::count(b.record_count),
                Value::bytes(b.offset),
                Value::bytes(b.header_bytes),
                Value::bytes(b.stored_bytes),
                Value::bytes(b.sync_offset),
            ]
        })
        .collect();
    Ok(page(
        "blocks",
        "Data Blocks",
        "Data Blocks",
        BLOCK,
        vec![crumb("Data Blocks", BLOCK)],
        vec![
            facts(
                "Data Blocks",
                vec![
                    key("Blocks", Value::count(i.blocks.len() as u64)),
                    key("Declared records", Value::count(i.total_rows)),
                ],
                Some(KeyValuesLayout::Metrics),
                BLOCK,
            ),
            table(
                "Block directory",
                vec![
                    column("block", "Data Block", ValueKind::Link),
                    column("records", "Declared records", ValueKind::Number),
                    column("offset", "File offset", ValueKind::Bytes),
                    column("header", "Framing", ValueKind::Bytes),
                    column("payload", "Stored payload", ValueKind::Bytes),
                    column("sync", "Sync offset", ValueKind::Bytes),
                ],
                rows,
                TableWindow {
                    offset,
                    total: i.blocks.len(),
                    function: "blocks",
                    request: json!({}),
                    level: Some("recordBlock"),
                },
                BLOCK,
            ),
        ],
    ))
}

pub(super) fn block(
    session: &AvroSession,
    ordinal: u32,
    detail: Option<BlockDetail>,
) -> Result<Page, AdapterFailure> {
    let b = session.block(ordinal)?;
    let length = b.sync_offset + 16 - b.offset;
    let mut ranges = vec![ByteSegment::new(
        "Count and size framing",
        0,
        b.header_bytes,
        ByteTone::Header,
    )];
    if b.stored_bytes > 0 {
        ranges.push(ByteSegment::new(
            "Stored record payload",
            b.header_bytes,
            b.stored_bytes,
            ByteTone::Opaque,
        ));
    }
    ranges.push(ByteSegment::new(
        "Sync marker",
        b.header_bytes + b.stored_bytes,
        16,
        ByteTone::Header,
    ));
    let mut views = vec![ByteView {
        label: "On disk".into(),
        offset_label: "Block offset".into(),
        length,
        file_offset: Some(b.offset),
        ranges,
        fields: Vec::new(),
        first_window: detail.as_ref().map(|d| hex(&d.stored_first)),
        read: Some(operation(
            "block-bytes",
            json!({"block":ordinal,"view":"stored"}),
        )),
        unavailable: None,
    }];
    if let Some(BlockDetail {
        decoded: Some(Ok(d)),
        ..
    }) = &detail
    {
        views.push(ByteView {
            label: "Decompressed".into(),
            offset_label: "Payload offset".into(),
            length: d.length,
            file_offset: None,
            ranges: if d.length == 0 {
                Vec::new()
            } else {
                vec![ByteSegment::new(
                    "Decoded record payload",
                    0,
                    d.length,
                    ByteTone::Opaque,
                )]
            },
            fields: Vec::new(),
            first_window: Some(hex(&d.first)),
            read: (d.length > BYTE_WINDOW_BYTES)
                .then(|| operation("block-bytes", json!({"block":ordinal,"view":"decoded"}))),
            unavailable: None,
        });
    }

    let mut page = page(
        format!("block-{ordinal}"),
        format!("Data Block #{ordinal}"),
        "Data Block",
        BLOCK,
        vec![
            crumb("Data Blocks", BLOCK),
            crumb(format!("Data Block #{ordinal}"), BLOCK),
        ],
        vec![
            facts(
                "Data Block",
                vec![
                    key("Declared records", Value::count(b.record_count)),
                    key("Stored payload", Value::bytes(b.stored_bytes)),
                    key("Total stored", Value::bytes(length)),
                ],
                Some(KeyValuesLayout::Metrics),
                BLOCK,
            ),
            facts(
                "Stored parts",
                vec![
                    key("Framing", Value::bytes_of(b.header_bytes, length)),
                    key("Payload", Value::bytes_of(b.stored_bytes, length)),
                    key("Sync", Value::bytes_of(16, length)),
                ],
                Some(KeyValuesLayout::Bars),
                BYTES,
            ),
            properties(
                "Block extent",
                vec![
                    key("File offset", Value::bytes(b.offset)),
                    key("Payload offset", Value::bytes(b.payload_offset)),
                    key("Sync offset", Value::bytes(b.sync_offset)),
                    key(
                        "Codec",
                        text(&session.inspection.compression, MAX_LABEL_BYTES),
                    ),
                    key(
                        "Record positions",
                        Value::absent(
                            "not collected; byte positions are not inferred from Arrow rows",
                        ),
                    ),
                ],
                BLOCK,
            ),
            Block::Bytes {
                title: Some("Block bytes".into()),
                views,
                tool: None,
                icon: Some(BYTES.into()),
                tone: None,
                provenance: Some(BlockProvenance::SourceArtifact),
            },
        ],
    );
    if let Some(BlockDetail {
        decoded: Some(Err(reason)),
        ..
    }) = &detail
    {
        page.blocks.push(warning(
            &format!("Decompressed payload unavailable: {reason}"),
            "Block detail",
        ));
    }
    if detail.is_none() {
        page.detail = Some(operation(
            "block-bytes",
            json!({"block":ordinal,"detail":true}),
        ));
    }
    Ok(page)
}
